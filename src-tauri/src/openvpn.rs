//! OpenVPN profiles run through the OpenVPN installed on the system. The
//! Windows installer brings it along; if it's missing we install it on connect.
//! It needs admin rights to create the tunnel, so we start it elevated
//! (UAC on Windows, the admin password dialog on macOS, pkexec on Linux)
//! and control it through its management port.

use crate::credentials::Credentials;
use crate::updates::{Version, parse_version};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MGMT_PORT: u16 = 7505;

fn cmd(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn find_binary() -> Result<PathBuf, String> {
    let candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Program Files\OpenVPN\bin\openvpn.exe",
            r"C:\Program Files (x86)\OpenVPN\bin\openvpn.exe",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/opt/homebrew/sbin/openvpn",
            "/usr/local/sbin/openvpn",
            "/usr/local/opt/openvpn/sbin/openvpn",
            "/Applications/Tunnelblick.app/Contents/Resources/openvpn/default",
        ]
    } else {
        &[
            "/usr/sbin/openvpn",
            "/usr/bin/openvpn",
            "/usr/local/sbin/openvpn",
        ]
    };
    candidates
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
        .ok_or_else(|| {
            if cfg!(windows) {
                "OpenVPN isn't installed. Get it from openvpn.net/community-downloads, then try again".into()
            } else if cfg!(target_os = "macos") {
                "OpenVPN isn't installed. Run `brew install openvpn`, then try again".into()
            } else {
                "OpenVPN isn't installed. Install the `openvpn` package, then try again".into()
            }
        })
}

/// The official OpenVPN installer, bundled next to the app on Windows.
fn bundled_installer() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let msi = exe.parent()?.join("openvpn").join("openvpn.msi");
    msi.exists().then_some(msi)
}

/// Run an OpenVPN installer. Windows asks for admin.
fn run_installer(msi: &Path) -> Result<(), String> {
    // Only the program and its drivers, as in windows/hooks.nsh.
    let ps = format!(
        "try {{ $p = Start-Process msiexec.exe -ArgumentList '/i \"{}\" /qn /norestart ADDLOCAL=OpenVPN,Drivers,Drivers.OvpnDco,Drivers.TAPWindows6' \
         -Verb RunAs -Wait -PassThru -ErrorAction Stop; exit $p.ExitCode }} catch {{ exit 1223 }}",
        msi.display().to_string().replace('\'', "''")
    );
    let out = powershell(&ps).output().map_err(|e| e.to_string())?;
    match out.status.code() {
        // 3010: installed, restart recommended
        Some(0 | 3010) => Ok(()),
        Some(1223 | 1602) => {
            Err("OpenVPN needs to be installed first. The prompt was declined".into())
        }
        code => Err(format!(
            "Couldn't install OpenVPN (error {})",
            code.unwrap_or(-1)
        )),
    }
}

pub fn powershell(script: &str) -> Command {
    let mut c = cmd("powershell");
    // Inherited from PowerShell 7, this stops Windows PowerShell finding its
    // own modules.
    c.env_remove("PSModulePath")
        .args(["-NoProfile", "-NonInteractive", "-Command", script]);
    c
}

/// Install the bundled OpenVPN if this PC has none. Called when Leonida
/// starts. Asks once: if it's declined, the next ask is on connect.
pub fn install_on_start(data: &Path) {
    if find_binary().is_ok() {
        return;
    }
    let asked = data.join("openvpn-asked");
    let Some(msi) = bundled_installer().filter(|_| !asked.exists()) else {
        return;
    };
    let _ = std::fs::create_dir_all(data);
    let _ = std::fs::write(&asked, "");
    if let Err(e) = run_installer(&msi) {
        eprintln!("{e}");
    }
}

pub fn installed_version() -> Option<Version> {
    let out = cmd(find_binary().ok()?.to_str()?)
        .arg("--version")
        .output()
        .ok()?;
    parse_version(&String::from_utf8_lossy(&out.stdout))
}

/// A newer installer the updater left for the next connect.
pub fn staged(data: &Path) -> Option<(Version, PathBuf)> {
    std::fs::read_dir(data.join("updates"))
        .ok()?
        .filter_map(|e| {
            let path = e.ok()?.path();
            let v = path.file_name()?.to_str()?.strip_prefix("openvpn-")?;
            Some((parse_version(v.strip_suffix(".msi")?)?, path))
        })
        .max()
}

/// Keep a downloaded installer, after checking OpenVPN signed it.
pub fn stage(data: &Path, v: Version, msi: &[u8]) -> Result<(), String> {
    let dir = data.join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let part = dir.join("new-openvpn.msi");
    std::fs::write(&part, msi).map_err(|e| e.to_string())?;
    if !signed_by_openvpn(&part) {
        let _ = std::fs::remove_file(&part);
        return Err("The OpenVPN update isn't signed by OpenVPN".into());
    }
    if let Some((_, old)) = staged(data) {
        let _ = std::fs::remove_file(old);
    }
    let dest = dir.join(format!("openvpn-{}.{}.{}.msi", v.0, v.1, v.2));
    std::fs::rename(part, dest).map_err(|e| e.to_string())
}

fn signed_by_openvpn(file: &Path) -> bool {
    let ps = format!(
        "$s = Get-AuthenticodeSignature -LiteralPath '{}'; \
         if ($s.Status -ne 'Valid' -or $s.SignerCertificate.Subject -notmatch '(^|, )O=.?OpenVPN,? Inc') {{ exit 1 }}",
        file.display().to_string().replace('\'', "''")
    );
    powershell(&ps).status().is_ok_and(|s| s.success())
}

/// Install a waiting update. Windows asks for admin, so this asks at most
/// once per run, and the connect goes ahead with the old one if declined.
fn apply_staged(data: &Path) {
    static ASKED: AtomicBool = AtomicBool::new(false);
    let Some((v, msi)) = staged(data) else { return };
    let done = installed_version().is_some_and(|i| i >= v)
        || (!ASKED.swap(true, Ordering::Relaxed) && run_installer(&msi).is_ok());
    if done {
        let _ = std::fs::remove_file(msi);
    }
}

/// Find OpenVPN, installing it first where we can: the bundled installer on
/// Windows, Homebrew on macOS. Linux packages depend on it instead.
fn ensure_installed() -> Result<PathBuf, String> {
    let missing = match find_binary() {
        Ok(bin) => return Ok(bin),
        Err(e) => e,
    };
    if cfg!(windows) {
        run_installer(&bundled_installer().ok_or(missing)?)?;
    } else if cfg!(target_os = "macos") {
        let Some(brew) = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
            .into_iter()
            .find(|p| Path::new(p).exists())
        else {
            return Err(missing);
        };
        let out = cmd(brew)
            .args(["install", "openvpn"])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!(
                "Couldn't install OpenVPN: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
    }
    find_binary()
}

/// What a profile asks for before it can connect.
#[derive(Debug, Default, PartialEq)]
pub struct Needs {
    pub login: bool,
    pub key: bool,
    /// From the profile, when it only lacks the password.
    pub username: String,
}

/// Lines of an inline `<tag>` block.
fn block<'a>(config: &'a str, tag: &str) -> Option<Vec<&'a str>> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut lines = config.lines().map(str::trim);
    lines.find(|l| *l == open)?;
    Some(
        lines
            .take_while(|l| *l != close)
            .filter(|l| !l.is_empty())
            .collect(),
    )
}

pub fn needs(config: &str) -> Needs {
    let bare = config.lines().any(|l| l.trim() == "auth-user-pass");
    let inline = block(config, "auth-user-pass");
    Needs {
        login: bare || inline.as_ref().is_some_and(|l| l.len() < 2),
        key: block(config, "key").is_some_and(|l| l.iter().any(|l| l.contains("ENCRYPTED"))),
        username: inline
            .and_then(|l| l.first().map(|u| u.to_string()))
            .unwrap_or_default(),
    }
}

/// The config to run. When Leonida asks for the login, an incomplete one in
/// the profile has to go, so OpenVPN asks for all of it.
fn runnable(config: &str) -> String {
    if !needs(config).login {
        return config.to_string();
    }
    let mut out = String::new();
    let mut inside = false;
    for line in config.lines() {
        match line.trim() {
            "<auth-user-pass>" => inside = true,
            "</auth-user-pass>" => inside = false,
            "auth-user-pass" => {}
            _ if inside => {}
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out + "auth-user-pass\n"
}

/// Options that run programs, load libraries or write files. OpenVPN runs as
/// admin, so a profile from a stranger must not be able to use them.
const UNSAFE_OPTIONS: &[&str] = &[
    "askpass",
    "auth-gen-token-secret",
    "auth-user-pass-verify",
    "cd",
    "chroot",
    "client-config-dir",
    "client-connect",
    "client-crresponse",
    "client-disconnect",
    "config",
    "daemon",
    "dns-updown",
    "down",
    "engine",
    "genkey",
    "ifconfig-pool-persist",
    "ipchange",
    "iproute",
    "learn-address",
    "log",
    "log-append",
    "management",
    "management-client",
    "pkcs11-providers",
    "plugin",
    "providers",
    "replay-persist",
    "route-pre-down",
    "route-up",
    "status",
    "tls-crypt-v2-verify",
    "tls-export-cert",
    "tls-verify",
    "tmp-dir",
    "up",
    "writepid",
];

/// Refuse profiles that use any of `UNSAFE_OPTIONS`. Every line is checked,
/// inline blocks included, so this can't disagree with OpenVPN's own parser
/// about where a block ends.
pub fn check_safe(config: &str) -> Result<(), String> {
    if config.contains('\0') {
        return Err("OpenVPN couldn't read this profile".into());
    }
    for line in config.lines() {
        // OpenVPN drops quotes, backslashes and a leading `--`.
        let line = line
            .trim_start_matches('\u{feff}')
            .replace(['"', '\'', '\\'], "");
        let mut words = line.split_whitespace();
        let mut option = words.next().unwrap_or("");
        // `setenv opt X` is read as option X.
        while option.trim_start_matches("--") == "setenv" && words.next() == Some("opt") {
            option = words.next().unwrap_or("");
        }
        let option = option
            .trim_start_matches("--")
            .trim_matches(|c| c == '<' || c == '>');
        if UNSAFE_OPTIONS.contains(&option) {
            return Err(format!(
                "This profile was blocked because it uses \"{option}\", which could run programs or change files as admin. Remove that line and import it again"
            ));
        }
    }
    Ok(())
}

/// Send one management command and read the reply lines until `END` or
/// a `SUCCESS:`/`ERROR:` line.
fn mgmt(command: &str) -> Result<Vec<String>, String> {
    let mut s =
        TcpStream::connect_timeout(&([127, 0, 0, 1], MGMT_PORT).into(), Duration::from_secs(2))
            .map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok();
    writeln!(s, "{command}").map_err(|e| e.to_string())?;
    let mut lines = Vec::new();
    for line in BufReader::new(s).lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.starts_with(">INFO") {
            continue;
        }
        let done = line == "END" || line.starts_with("SUCCESS:") || line.starts_with("ERROR:");
        lines.push(line);
        if done {
            break;
        }
    }
    Ok(lines)
}

fn is_running() -> bool {
    mgmt("state").is_ok()
}

fn quote_sh(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

pub enum StartError {
    /// The login or key password is missing or wrong.
    Login(String),
    Other(String),
}

impl From<String> for StartError {
    fn from(e: String) -> Self {
        StartError::Other(e)
    }
}

/// Start OpenVPN as admin.
fn spawn_elevated(bin: &Path, args: &[String]) -> Result<(), String> {
    #[cfg(windows)]
    {
        let list = args
            .iter()
            .map(|a| format!("'\"{}\"'", a.replace('\'', "''")))
            .collect::<Vec<_>>()
            .join(",");
        let ps = format!(
            "Start-Process -FilePath '{}' -ArgumentList {list} -Verb RunAs -WindowStyle Hidden",
            bin.display().to_string().replace('\'', "''")
        );
        let out = cmd("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err("OpenVPN needs admin rights. The prompt was declined".into());
        }
    }
    #[cfg(target_os = "macos")]
    {
        let line = std::iter::once(quote_sh(&bin.display().to_string()))
            .chain(args.iter().map(|a| quote_sh(a)))
            .chain(["--daemon".to_string()])
            .collect::<Vec<_>>()
            .join(" ");
        let script = format!(
            "do shell script \"{}\" with administrator privileges",
            line.replace('\\', "\\\\").replace('"', "\\\"")
        );
        let out = cmd("osascript")
            .args(["-e", &script])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err("OpenVPN needs admin rights. The prompt was cancelled".into());
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let out = cmd("pkexec")
            .arg(&bin)
            .args(args)
            .arg("--daemon")
            .output()
            .map_err(|e| format!("pkexec: {e}"))?;
        if !out.status.success() {
            return Err("OpenVPN needs admin rights. The prompt was cancelled".into());
        }
    }
    let _ = quote_sh; // only used on macOS
    Ok(())
}

/// A running tunnel. Its management connection stays open so OpenVPN can ask
/// for the password again when it renews its keys.
pub struct Session {
    control: TcpStream,
    alive: Arc<AtomicBool>,
}

impl Session {
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// Ask OpenVPN to quit and give it a moment to tear the tunnel down.
    pub fn stop(mut self) {
        let _ = self.control.write_all(b"signal SIGTERM\n");
        for _ in 0..25 {
            if !self.is_alive() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

fn quote_mgmt(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Which secret a `>PASSWORD:` line is about.
enum Asks {
    Key,
    Login,
}

fn asks(line: &str) -> Asks {
    if line.contains("'Private Key'") {
        Asks::Key
    } else {
        Asks::Login
    }
}

/// Answer a `>PASSWORD:Need ...` line, or `None` when we don't have it.
fn answer(line: &str, c: &Credentials) -> Option<String> {
    let given = [&c.username, &c.password, &c.key_password];
    if given.iter().any(|s| s.contains(['\r', '\n'])) {
        return None;
    }
    match asks(line) {
        Asks::Key if c.key_password.is_empty() => None,
        Asks::Key => Some(format!(
            "password \"Private Key\" {}\n",
            quote_mgmt(&c.key_password)
        )),
        Asks::Login if c.password.is_empty() => None,
        Asks::Login => {
            let pass = format!("password \"Auth\" {}\n", quote_mgmt(&c.password));
            Some(if line.contains("username/") {
                format!("username \"Auth\" {}\n{pass}", quote_mgmt(&c.username))
            } else {
                pass
            })
        }
    }
}

/// Reads management lines, with a timeout that doesn't lose half a line.
struct Lines {
    reader: BufReader<TcpStream>,
    buf: Vec<u8>,
}

enum Next {
    Line(String),
    Wait,
    Closed,
}

impl Lines {
    fn next(&mut self) -> Next {
        match self.reader.read_until(b'\n', &mut self.buf) {
            Ok(_) if self.buf.ends_with(b"\n") => {
                let line = String::from_utf8_lossy(&self.buf).trim().to_string();
                self.buf.clear();
                Next::Line(line)
            }
            Ok(_) => Next::Closed,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Next::Wait,
            Err(_) => Next::Closed,
        }
    }
}

/// Extra options for servers older than OpenVPN 2.4, or MikroTik routers.
/// They can't negotiate a cipher, so OpenVPN 2.7 needs the profile's own one
/// allowed, and its fast kernel path (DCO) can't talk to them at all.
fn legacy_args(config: &str) -> Vec<String> {
    let option = |name: &str| {
        config.lines().find_map(|l| {
            let mut words = l.split_whitespace();
            (words.next() == Some(name)).then(|| words.next().unwrap_or("").to_uppercase())
        })
    };
    let Some(cipher) = option("cipher").filter(|c| c.ends_with("-CBC")) else {
        return Vec::new();
    };
    // Profiles written for current versions say so themselves.
    if option("data-ciphers").is_some() || option("ncp-ciphers").is_some() {
        return Vec::new();
    }
    vec![
        "--disable-dco".into(),
        "--data-ciphers".into(),
        format!("AES-256-GCM:AES-128-GCM:CHACHA20-POLY1305:{cipher}"),
        "--data-ciphers-fallback".into(),
        cipher,
    ]
}

/// Why OpenVPN gave up on a try, from its `>STATE:` line.
fn retry_reason(line: &str) -> &'static str {
    if line.contains("tls-error") {
        "The server stopped answering while setting up a secure connection"
    } else if line.contains("connection-reset") {
        "The server closed the connection"
    } else {
        "OpenVPN couldn't connect to the server"
    }
}

/// An error plus the last thing OpenVPN's log says went wrong.
fn failed(msg: &str, log: &Path) -> StartError {
    let text = std::fs::read(log).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let detail = text.lines().rev().find(|l| {
        let l = l.to_lowercase();
        // The line before this one says why.
        !l.contains("exiting due to fatal error")
            && ["error", "failed", "cannot", "could not"]
                .iter()
                .any(|w| l.contains(w))
    });
    StartError::Other(match detail {
        // Drop the date, time and microseconds.
        Some(l) => {
            let words = l
                .split_whitespace()
                .skip_while(|w| w.starts_with(|c: char| c.is_ascii_digit()) || w.starts_with("us="))
                .collect::<Vec<_>>();
            format!("{msg}. {}", words.join(" "))
        }
        None => msg.to_string(),
    })
}

/// Start OpenVPN and wait until the tunnel is up. `on_exit` runs if the
/// tunnel ends later.
pub fn start(
    config: &str,
    data: &Path,
    creds: Credentials,
    on_exit: impl FnOnce() + Send + 'static,
) -> Result<Session, StartError> {
    apply_staged(data);
    let bin = ensure_installed()?;
    if is_running() {
        stop_leftover();
    }
    std::fs::create_dir_all(data).map_err(|e| e.to_string())?;
    let config_path = data.join("profile.ovpn");
    std::fs::write(&config_path, runnable(config)).map_err(|e| e.to_string())?;
    let log = data.join("openvpn.log");
    let _ = std::fs::remove_file(&log);
    let mut args: Vec<String> = vec![
        "--config".into(),
        config_path.display().to_string(),
        "--management".into(),
        "127.0.0.1".into(),
        MGMT_PORT.to_string(),
        "--management-query-passwords".into(),
        "--log".into(),
        log.display().to_string(),
        // Give up on a stalled handshake before our own time runs out.
        "--hand-window".into(),
        "30".into(),
    ];
    args.extend(legacy_args(config));
    spawn_elevated(&bin, &args)?;

    // OpenVPN opens its management port within a moment of starting.
    let opened = Instant::now();
    let stream = loop {
        let addr = ([127, 0, 0, 1], MGMT_PORT).into();
        match TcpStream::connect_timeout(&addr, Duration::from_secs(1)) {
            Ok(s) => break s,
            Err(_) if opened.elapsed() < Duration::from_secs(15) => {
                std::thread::sleep(Duration::from_millis(300));
            }
            Err(_) => return Err(failed("OpenVPN couldn't start", &log)),
        }
    };
    let servers = config
        .lines()
        .filter(|l| l.split_whitespace().next() == Some("remote"))
        .count();
    let session = handshake(stream, creds, servers, &log, on_exit);
    // It holds the private key, and OpenVPN has read it by now.
    let _ = std::fs::remove_file(&config_path);
    session
}

/// Answer OpenVPN's questions over its management connection until the
/// tunnel is up, then keep answering in the background.
fn handshake(
    stream: TcpStream,
    creds: Credentials,
    servers: usize,
    log: &Path,
    on_exit: impl FnOnce() + Send + 'static,
) -> Result<Session, StartError> {
    stream
        .set_read_timeout(Some(Duration::from_millis(500)))
        .map_err(|e| e.to_string())?;
    let mut control = stream.try_clone().map_err(|e| e.to_string())?;
    let mut lines = Lines {
        reader: BufReader::new(stream),
        buf: Vec::new(),
    };
    control
        .write_all(b"state on\nstate\n")
        .map_err(|e| e.to_string())?;

    let deadline = Instant::now() + Duration::from_secs(60);
    let mut tries = 0;
    let mut answered = false;
    let mut heard = Instant::now();
    loop {
        // OpenVPN sometimes never sends its first question. Answer it anyway:
        // when it isn't waiting for this, it only says so and carries on.
        if !answered && heard.elapsed() > Duration::from_secs(2) {
            heard = Instant::now();
            if let Some(reply) = answer(">PASSWORD:Need 'Private Key' password", &creds) {
                let _ = control.write_all(reply.as_bytes());
            }
            let _ = control.write_all(b"state\n");
        }
        if Instant::now() > deadline {
            let _ = control.write_all(b"signal SIGTERM\n");
            return Err(failed("OpenVPN didn't connect within a minute", log));
        }
        let line = match lines.next() {
            Next::Line(l) => l,
            Next::Wait => continue,
            Next::Closed => return Err(failed("OpenVPN stopped before it connected", log)),
        };
        heard = Instant::now();
        if line.starts_with(">PASSWORD:Verification Failed") {
            let _ = control.write_all(b"signal SIGTERM\n");
            return Err(StartError::Login(match asks(&line) {
                Asks::Key => "The key password is wrong".into(),
                Asks::Login => "The username or password is wrong".into(),
            }));
        }
        if line.starts_with(">PASSWORD:Need") {
            answered = true;
            let Some(reply) = answer(&line, &creds) else {
                let _ = control.write_all(b"signal SIGTERM\n");
                return Err(StartError::Login(match asks(&line) {
                    Asks::Key => "This profile needs its key password".into(),
                    Asks::Login => "This profile needs a username and password".into(),
                }));
            };
            control
                .write_all(reply.as_bytes())
                .map_err(|e| e.to_string())?;
        } else if line.starts_with(">HOLD") {
            let _ = control.write_all(b"hold release\n");
        } else if line.starts_with(">FATAL:") {
            return Err(failed("OpenVPN stopped with an error", log));
        } else if line.contains("password entered, but not yet verified") {
            answered = true;
        } else if line.starts_with(">STATE:") && line.contains(",RECONNECTING,") {
            // With more servers listed in the profile, let it try the next.
            tries += 1;
            if tries >= servers {
                let _ = control.write_all(b"signal SIGTERM\n");
                return Err(StartError::Other(retry_reason(&line).into()));
            }
        } else if line.contains(",CONNECTED,") {
            break;
        }
    }

    let alive = Arc::new(AtomicBool::new(true));
    let session = Session {
        control: control.try_clone().map_err(|e| e.to_string())?,
        alive: alive.clone(),
    };
    std::thread::spawn(move || {
        loop {
            match lines.next() {
                Next::Wait => {}
                Next::Closed => break,
                Next::Line(l) if l.starts_with(">PASSWORD:Need") => {
                    if let Some(reply) = answer(&l, &creds) {
                        let _ = control.write_all(reply.as_bytes());
                    }
                }
                Next::Line(l) if l.starts_with(">HOLD") => {
                    let _ = control.write_all(b"hold release\n");
                }
                Next::Line(_) => {}
            }
        }
        alive.store(false, Ordering::SeqCst);
        on_exit();
    });
    Ok(session)
}

/// Stop an OpenVPN left over from a run that crashed.
fn stop_leftover() {
    let _ = mgmt("signal SIGTERM");
    for _ in 0..10 {
        if !is_running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_normal_profiles() {
        let p = "client\ndev tun\nremote vpn.example.com 1194\nscript-security 2\n\
                 # up in a comment\n;plugin x\nsetenv opt block-outside-dns\n\
                 <ca>\n-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n</ca>\n";
        assert!(check_safe(p).is_ok());
    }

    #[test]
    fn blocks_profiles_that_run_code() {
        for bad in [
            "up evil.bat",
            "  plugin evil.dll",
            "--up evil",
            "\"up\" evil",
            "u\\p evil",
            "setenv opt up evil",
            "\u{feff}up evil",
            "<up>\nevil\n</up>",
            "<ca>\n</ca>\nroute-up evil\r",
            "dns-updown evil",
            "log C:\\Windows\\x",
        ] {
            assert!(check_safe(&format!("client\n{bad}\n")).is_err(), "{bad:?}");
        }
    }

    const KEY: &str = "<key>\n-----BEGIN ENCRYPTED PRIVATE KEY-----\nAAAA\n-----END ENCRYPTED PRIVATE KEY-----\n</key>\n";

    #[test]
    fn knows_what_a_profile_needs() {
        assert_eq!(needs("client\ndev tun\n"), Needs::default());
        assert!(needs("client\r\nauth-user-pass\r\n").login);
        assert!(needs(KEY).key);
        let p = needs("<auth-user-pass>\nsam\n</auth-user-pass>\n");
        assert!(p.login && p.username == "sam");
        assert!(!needs("<auth-user-pass>\nsam\nsecret\n</auth-user-pass>\n").login);
    }

    #[test]
    fn replaces_an_incomplete_login() {
        let c = runnable("client\n<auth-user-pass>\nsam\n</auth-user-pass>\ndev tun\n");
        assert_eq!(c, "client\ndev tun\nauth-user-pass\n");
        let full = "<auth-user-pass>\nsam\nsecret\n</auth-user-pass>\n";
        assert_eq!(runnable(full), full);
    }

    #[test]
    fn answers_a_question_openvpn_never_sent() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(server.local_addr().unwrap()).unwrap();
        let fake = std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let lines = BufReader::new(s.try_clone().unwrap()).lines();
            for line in lines.map_while(Result::ok) {
                if line.starts_with("password \"Private Key\"") {
                    s.write_all(b">STATE:1,CONNECTED,SUCCESS,,,,\r\n").unwrap();
                }
            }
        });
        let creds = Credentials {
            key_password: "k".into(),
            ..Default::default()
        };
        let session = handshake(client, creds, 1, Path::new("none"), || {});
        assert!(session.is_ok());
        drop(session);
        drop(fake);
    }

    #[test]
    fn helps_old_servers() {
        assert!(legacy_args("client\ncipher AES-256-GCM\n").is_empty());
        assert!(legacy_args("cipher AES-256-CBC\ndata-ciphers AES-256-CBC\n").is_empty());
        let args = legacy_args("client\r\ncipher aes-256-cbc\r\n");
        assert_eq!(args[0], "--disable-dco");
        assert_eq!(args[4], "AES-256-CBC");
    }

    #[test]
    fn answers_password_prompts() {
        let c = Credentials {
            username: "sam".into(),
            password: r#"a"b\c"#.into(),
            key_password: "k".into(),
        };
        assert_eq!(
            answer(">PASSWORD:Need 'Auth' username/password", &c).unwrap(),
            "username \"Auth\" \"sam\"\npassword \"Auth\" \"a\\\"b\\\\c\"\n"
        );
        assert_eq!(
            answer(">PASSWORD:Need 'Private Key' password", &c).unwrap(),
            "password \"Private Key\" \"k\"\n"
        );
        assert!(answer(">PASSWORD:Need 'Auth' password", &Credentials::default()).is_none());
        let sneaky = Credentials {
            password: "x\nsignal SIGTERM".into(),
            ..c
        };
        assert!(answer(">PASSWORD:Need 'Auth' password", &sneaky).is_none());
    }

    /// Runs the real OpenVPN against an encrypted key, without admin:
    /// `cargo test -- --ignored`, with the path in LEONIDA_TEST_OVPN.
    #[test]
    #[ignore]
    fn real_openvpn_asks_for_the_key_password() {
        let dir = PathBuf::from(std::env::var("LEONIDA_TEST_OVPN").unwrap());
        let attempt = |key_password: &str| {
            let log = dir.join("test.log");
            let mut child = cmd(find_binary().unwrap().to_str().unwrap())
                .arg("--config")
                .arg(dir.join("test.ovpn"))
                .args(["--management", "127.0.0.1", "7599"])
                .arg("--management-query-passwords")
                .arg("--log")
                .arg(&log)
                .spawn()
                .unwrap();
            std::thread::sleep(Duration::from_secs(2));
            let stream = TcpStream::connect("127.0.0.1:7599").unwrap();
            let creds = Credentials {
                key_password: key_password.into(),
                ..Default::default()
            };
            let result = handshake(stream, creds, 1, &log, || {});
            let _ = child.kill();
            let _ = child.wait();
            match result {
                Ok(_) => "connected".to_string(),
                Err(StartError::Login(m)) => format!("login: {m}"),
                Err(StartError::Other(m)) => format!("other: {m}"),
            }
        };
        assert_eq!(attempt(""), "login: This profile needs its key password");
        assert_eq!(attempt("wrong"), "login: The key password is wrong");
        // The right one gets past the key, then finds no server.
        let right = attempt("test-key-password");
        assert!(right.starts_with("other:"), "{right}");
    }
}
