//! OpenVPN profiles run through the OpenVPN installed on the system. The
//! Windows installer brings it along; if it's missing we install it on connect.
//! It needs admin rights to create the tunnel, so we start it elevated
//! (UAC on Windows, the admin password dialog on macOS, pkexec on Linux)
//! and control it through its management port.
//!
//! On phones, Leonida brings its own OpenVPN and the Kotlin side runs it, so
//! only the config parts here are used there.
#![cfg_attr(mobile, allow(dead_code))]

use crate::credentials::Credentials;
use crate::settings::{Mode, Settings};
use crate::updates::{Version, parse_version};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{IpAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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

/// The installed OpenVPN, if there is one.
#[cfg(windows)]
pub fn program() -> Option<PathBuf> {
    find_binary().ok()
}

fn find_binary() -> Result<PathBuf, String> {
    // The Mac app carries its own, next to Leonida itself.
    #[cfg(target_os = "macos")]
    if let Some(own) = std::env::current_exe()
        .ok()
        .and_then(|e| Some(e.parent()?.join("openvpn")))
        .filter(|p| p.exists())
    {
        return Ok(own);
    }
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
            if cfg!(target_os = "macos") {
                "OpenVPN isn't installed. Install it with Homebrew: brew install openvpn".into()
            } else {
                "OpenVPN isn't installed".into()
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

/// Find OpenVPN, installing it first where it's missing: the bundled
/// installer on Windows, Homebrew on macOS, and the package manager on
/// Linux, each behind the system's own password prompt.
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
            eprintln!(
                "brew install openvpn: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
            return Err("Couldn't install OpenVPN".into());
        }
    } else {
        install_linux(missing)?;
    }
    find_binary()
}

/// Install the distribution's `openvpn` package, for the AppImage and for
/// packages that only recommend it.
fn install_linux(missing: String) -> Result<(), String> {
    const MANAGERS: [(&str, &[&str]); 4] = [
        ("/usr/bin/apt-get", &["install", "-y", "openvpn"]),
        ("/usr/bin/dnf", &["install", "-y", "openvpn"]),
        (
            "/usr/bin/zypper",
            &["--non-interactive", "install", "openvpn"],
        ),
        (
            "/usr/bin/pacman",
            &["-S", "--noconfirm", "--needed", "openvpn"],
        ),
    ];
    let Some((manager, args)) = MANAGERS.iter().find(|(m, _)| Path::new(m).exists()) else {
        return Err(missing);
    };
    let out = cmd("pkexec")
        .arg(manager)
        .args(*args)
        .output()
        .map_err(|_| missing)?;
    match out.status.code() {
        Some(0) => Ok(()),
        // The password prompt was closed.
        Some(126 | 127) => Err("OpenVPN needs to be installed first".into()),
        _ => {
            eprintln!(
                "{manager} install openvpn: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
            Err("Couldn't install OpenVPN".into())
        }
    }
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
fn runnable(config: &str, routes: Routes) -> String {
    let config = &if routes == Routes::Leonida {
        without_routes(config)
    } else {
        config.to_string()
    };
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

/// Who decides what goes through the tunnel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Routes {
    /// The profile and its server.
    Profile,
    /// Everything does.
    All,
    /// Nothing does by itself. Leonida sends things into it.
    Leonida,
}

/// Options that say which addresses go through.
const WHERE: &[&str] = &[
    "redirect-gateway",
    "redirect-private",
    "route",
    "route-ipv6",
];

/// A profile without its own say in what goes through.
fn without_routes(config: &str) -> String {
    const NAMES: &[&str] = &["block-outside-dns", "dhcp-option", "dns", "register-dns"];
    without(&without(config, NAMES), WHERE)
}

fn without(config: &str, options: &[&str]) -> String {
    let keep = |l: &&str| {
        let mut words = l.split_whitespace();
        let mut option = words.next().unwrap_or("");
        while option == "setenv" && words.next() == Some("opt") {
            option = words.next().unwrap_or("");
        }
        !options.contains(&option.trim_start_matches("--"))
    };
    config
        .lines()
        .filter(keep)
        .fold(String::new(), |out, l| out + l + "\n")
}

/// The whole config for OpenVPN on a phone: the profile, the user's
/// settings, and what old servers need. Android's VPN decides which apps go
/// through, so all of the phone's traffic is sent into the tunnel, unless
/// profiles may choose.
#[cfg(any(mobile, test))]
pub fn for_phone(config: &str, s: &Settings) -> Result<String, String> {
    let routes = if s.ovpn_routes {
        Routes::Profile
    } else {
        Routes::All
    };
    let mut out = runnable(config, Routes::Profile);
    if crate::ranges::chosen(s) {
        out = without(&out, WHERE);
    }
    // A profile whose last line has no line break would run into ours.
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&quick_options(config, s));
    out.push_str(&options(s, routes)?);
    let mut legacy = legacy_args(config).into_iter();
    while let Some(name) = legacy.next() {
        let name = name.trim_start_matches("--").to_string();
        match name.as_str() {
            "disable-dco" => out.push_str("disable-dco\n"),
            _ => out.push_str(&format!("{name} {}\n", legacy.next().unwrap_or_default())),
        }
    }
    Ok(out)
}

/// An address for the tunnel's IPv6, until the server sends its own. Ahead of
/// the profile, so one in there counts instead.
const OWN_IPV6: &str = "ifconfig-ipv6 fd4c:454f:4e49::2/64 fd4c:454f:4e49::1\n";

/// Whether this computer can have IPv6 on a tunnel. Where it's turned off,
/// nothing leaks and OpenVPN would fail to set it.
fn has_ipv6() -> bool {
    #[cfg(windows)]
    {
        use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
        let off: u32 = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(r"SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters")
            .and_then(|k| k.get_value("DisabledComponents"))
            .unwrap_or(0);
        // Off on network adapters, or on tunnels.
        off & 0x11 == 0
    }
    #[cfg(target_os = "linux")]
    {
        ["all", "default"].iter().all(|which| {
            std::fs::read_to_string(format!("/proc/sys/net/ipv6/conf/{which}/disable_ipv6"))
                .is_ok_and(|v| v.trim() == "0")
        })
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        cfg!(target_os = "macos")
    }
}

/// OpenVPN has a Mac use the tunnel's name servers by itself since 2.7.
#[cfg(target_os = "macos")]
fn sets_dns() -> bool {
    installed_version().is_some_and(|v| (v.0, v.1) >= (2, 7))
}

/// Whether nobody named a name server for the tunnel, so the system would go
/// on asking its own around it.
fn no_dns(config: &str, log: &str) -> bool {
    let names = |options: Vec<&str>| {
        options.iter().any(|o| {
            let words: Vec<&str> = o.split_whitespace().collect();
            matches!(
                words.as_slice(),
                ["dhcp-option", "DNS" | "DNS6", ..] | ["dns", "server", ..]
            )
        })
    };
    // A long list comes in more than one message.
    let pushed = log
        .lines()
        .filter_map(|l| l.split_once("PUSH_REPLY,"))
        .flat_map(|(_, o)| o.trim_end().trim_end_matches('\'').split(','));
    !names(config.lines().collect()) && !names(pushed.collect())
}

/// The user's settings as OpenVPN options.
pub fn options(s: &Settings, routes: Routes) -> Result<String, String> {
    let mut o: Vec<String> = Vec::new();
    match routes {
        // Only the chosen addresses, instead of what the profile and its
        // server say.
        Routes::Profile | Routes::All
            if crate::ranges::chosen(s) && !(cfg!(desktop) && s.ovpn_routes) =>
        {
            o.extend(
                [
                    "redirect-gateway",
                    "redirect-private",
                    "route ",
                    "route-ipv6 ",
                ]
                .map(|w| format!("pull-filter ignore \"{w}\"")),
            );
            o.extend(crate::ranges::openvpn_routes(s));
        }
        Routes::Profile => {}
        Routes::All if has_ipv6() => {
            // To a server without IPv6 it ends there, rather than going
            // around the tunnel.
            o.push("redirect-gateway def1 ipv6".into());
            if !s.ovpn_ipv6 {
                o.push("block-ipv6".into());
            }
        }
        // Android keeps in what the tunnel has no addresses for.
        Routes::All => o.push("redirect-gateway def1".into()),
        Routes::Leonida => o.extend([
            "route-nopull".into(),
            // Last in line for this computer's traffic, but there for what's
            // sent out through the adapter.
            "route 0.0.0.0 0.0.0.0 vpn_gateway 9000".into(),
            // Its own connection can't go into a tunnel inside itself.
            "route remote_host 255.255.255.255 net_gateway".into(),
        ]),
    }
    let mut word = |name: &str, value: &str, allowed: &[&str]| {
        if allowed.contains(&value) {
            o.push(format!("{name} {value}"));
        }
    };
    word("proto-force", &s.ovpn_protocol, &["udp", "tcp"]);
    word("tls-version-min", &s.ovpn_tls, &["1.0", "1.2", "1.3"]);
    word(
        "allow-compression",
        &s.ovpn_compress,
        &["no", "asym", "yes"],
    );
    if routes != Routes::Leonida {
        if s.ovpn_dns {
            o.push("pull-filter ignore \"dhcp-option DNS\"".into());
            o.push("pull-filter ignore \"dns \"".into());
            o.extend(s.dns.iter().map(|ip| format!("dhcp-option DNS {ip}")));
        }
        if routes == Routes::All && s.ovpn_only_dns && cfg!(windows) {
            o.push("block-outside-dns".into());
        }
    }
    if !s.ovpn_ipv6 {
        o.push("pull-filter ignore ifconfig-ipv6".into());
        o.push("pull-filter ignore route-ipv6".into());
    }
    if s.ovpn_old_ciphers {
        o.push(
            "data-ciphers AES-256-GCM:AES-128-GCM:CHACHA20-POLY1305:AES-256-CBC:AES-128-CBC".into(),
        );
        o.push("data-ciphers-fallback AES-256-CBC".into());
    }
    if s.ovpn_old_certs {
        o.push("tls-cert-profile insecure".into());
    }
    if !s.ovpn_dco || s.ovpn_old_ciphers {
        o.push("disable-dco".into());
    }
    if s.ovpn_ping > 0 || s.ovpn_ping_restart > 0 {
        // Both of the server's, as they start the same.
        o.push("pull-filter ignore ping".into());
    }
    let ping = match (s.ovpn_ping, s.ovpn_ping_restart) {
        (0, 1..) => 10,
        (p, _) => p,
    };
    let restart = match (s.ovpn_ping, s.ovpn_ping_restart) {
        (1.., 0) => (s.ovpn_ping.saturating_mul(4)).max(60),
        (_, r) => r,
    };
    for (name, value) in [
        ("tun-mtu", s.ovpn_mtu),
        ("mssfix", s.ovpn_mss),
        ("ping", ping),
        ("ping-restart", restart),
        ("reneg-sec", s.ovpn_renew),
        ("verb", s.ovpn_verb.clamp(3, 6)),
    ] {
        if value > 0 {
            o.push(format!("{name} {value}"));
        }
    }
    if !s.ovpn_proxy.is_empty() {
        let wrong = "The OpenVPN proxy should look like socks5://127.0.0.1:1080";
        let u = url::Url::parse(&s.ovpn_proxy).map_err(|_| wrong)?;
        let name = match u.scheme() {
            "http" => "http-proxy",
            "socks" | "socks5" => "socks-proxy",
            _ => return Err(wrong.into()),
        };
        let host = u.host_str().ok_or(wrong)?;
        let fine = |c: char| c.is_ascii_alphanumeric() || ".-:[]".contains(c);
        if !host.chars().all(fine) {
            return Err(wrong.into());
        }
        let port = u.port_or_known_default().ok_or(wrong)?;
        o.push(format!("{name} {} {port}", host.trim_matches(['[', ']'])));
    }
    if let Some(option) = unsafe_option(&s.ovpn_extra) {
        return Err(format!(
            "The extra OpenVPN options can't include \"{option}\", as it could run programs or change files as admin"
        ));
    }
    o.extend(s.ovpn_extra.lines().map(String::from));
    Ok(o.join("\n") + "\n")
}

/// The adapter OpenVPN made, from its log.
fn adapter_in(log: &str) -> Option<String> {
    log.lines().rev().find_map(|l| {
        let l = l.trim_end();
        let l = match l.strip_suffix(" opened") {
            Some(l) => l,
            None if l.contains("Opened utun device ") => l,
            None => return None,
        };
        if let Some((_, rest)) = l.split_once(" device [") {
            return rest.strip_suffix(']').map(String::from);
        }
        let (_, name) = l.rsplit_once(" device ")?;
        (!name.contains(' ')).then(|| name.to_string())
    })
}

/// What the server sent, from OpenVPN's log.
fn pushed_in(log: &str) -> &str {
    log.lines()
        .rev()
        .find_map(|l| l.split_once("PUSH_REPLY,"))
        .map_or("", |(_, options)| options.trim_end().trim_end_matches('\''))
}

/// The name servers among pushed options.
fn dns_in(pushed: &str) -> Vec<String> {
    pushed
        .split(',')
        .filter_map(|o| {
            let words: Vec<&str> = o.split_whitespace().collect();
            match words.as_slice() {
                ["dhcp-option", "DNS", ip] => Some(*ip),
                ["dns", "server", _, "address", ip, ..] => Some(*ip),
                _ => None,
            }
        })
        .filter(|ip| ip.parse::<std::net::Ipv4Addr>().is_ok())
        .map(String::from)
        .collect()
}

/// The networks among options, as `address/length`.
fn networks_in<'a>(options: impl Iterator<Item = &'a str>) -> Vec<String> {
    use std::net::Ipv4Addr;
    options
        .filter_map(|o| {
            let words: Vec<&str> = o.split_whitespace().collect();
            let (address, mask) = match words.as_slice() {
                ["route", a] => (*a, "255.255.255.255"),
                ["route" | "ifconfig", a, m, ..] => (*a, *m),
                _ => return None,
            };
            let address: u32 = address.parse::<Ipv4Addr>().ok()?.into();
            let mask: u32 = mask.parse::<Ipv4Addr>().ok()?.into();
            let length = mask.leading_ones();
            // Not a mask, or all of the internet.
            if mask.count_ones() != length || length < 8 {
                return None;
            }
            Some(format!("{}/{length}", Ipv4Addr::from(address & mask)))
        })
        .collect()
}

/// A tunnel that's up and leaves the routes to Leonida.
#[derive(Debug, Default)]
pub struct Tunnel {
    /// Its network adapter.
    pub adapter: String,
    pub dns: Vec<String>,
    /// Networks that only exist inside it, like an office's.
    pub networks: Vec<String>,
}

/// The running tunnel, from its profile and OpenVPN's log.
pub fn tunnel(config: &str, data: &Path) -> Result<Tunnel, String> {
    let log = std::fs::read(data.join("openvpn.log")).unwrap_or_default();
    let log = String::from_utf8_lossy(&log);
    let pushed = pushed_in(&log);
    Ok(Tunnel {
        adapter: adapter_in(&log).ok_or("Couldn't find OpenVPN's network adapter")?,
        dns: dns_in(pushed),
        networks: networks_in(pushed.split(',').chain(config.lines())),
    })
}

/// Who should decide what goes through. On a Mac, traffic can't be sent into
/// OpenVPN's adapter from outside, so there it's all or the profile's choice.
/// Elsewhere Leonida decides from the start if the apps may change later, as
/// OpenVPN only sets its routes when it connects.
pub fn routes(s: &Settings) -> Routes {
    match s.mode {
        _ if s.ovpn_routes => Routes::Profile,
        // Leonida sorts the addresses itself where it can.
        _ if crate::ranges::chosen(s) && !cfg!(target_os = "macos") => Routes::Leonida,
        // OpenVPN alone doesn't keep every name inside there, see `names`.
        Mode::All if cfg!(target_os = "linux") => Routes::Leonida,
        Mode::All if !s.live_changes || cfg!(target_os = "macos") => Routes::All,
        _ if cfg!(target_os = "macos") => Routes::Profile,
        _ => Routes::Leonida,
    }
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
    match unsafe_option(config) {
        None => Ok(()),
        Some(option) => Err(format!(
            "This profile was blocked because it uses \"{option}\", which could run programs or change files as admin. Remove that line and import it again"
        )),
    }
}

fn unsafe_option(config: &str) -> Option<String> {
    for line in config.lines() {
        // OpenVPN drops quotes, backslashes and a leading `--`.
        let line = line
            .trim_start_matches('\u{feff}')
            .replace(['"', '\'', '\\', '\0'], "");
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
            return Some(option.to_string());
        }
    }
    None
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
    // Windows takes two seconds to say that nobody listens on a port. Whether
    // it's free to take is known at once.
    std::net::TcpListener::bind(("127.0.0.1", MGMT_PORT)).is_err() && mgmt("state").is_ok()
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

/// Start OpenVPN as admin. `all`: all traffic goes through it, and so should
/// name lookups.
fn spawn_elevated(bin: &Path, args: &[String], all: bool) -> Result<(), String> {
    #[cfg(not(target_os = "macos"))]
    let _ = all;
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
        let line = if all && sets_dns() {
            format!("{} && {line} {UPDOWN_ARGS}", updown_setup())
        } else {
            line
        };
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
            .arg(bin)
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

/// OpenVPN's own script that has a Mac use the tunnel's name servers. The
/// OpenVPN in the app was built without a place for it, so it's put where only
/// admins can change it.
#[cfg(target_os = "macos")]
const UPDOWN_ARGS: &str = "--script-security 2 --dns-updown /var/run/leonida/dns-updown";

#[cfg(target_os = "macos")]
fn updown_setup() -> String {
    use base64::Engine;
    let script = base64::engine::general_purpose::STANDARD
        .encode(include_str!("dns-updown-macos.sh").replace('\r', ""));
    format!(
        "umask 022 && mkdir -p /var/run/leonida && echo {script} | base64 -D > /var/run/leonida/dns-updown && chmod 755 /var/run/leonida/dns-updown"
    )
}

/// A running tunnel. Its management connection stays open so OpenVPN can ask
/// for the password again when it renews its keys.
pub struct Session {
    control: TcpStream,
    alive: Arc<AtomicBool>,
    /// Bytes in and out since it connected, and how many of them were taken.
    bytes: Arc<AtomicU64>,
    taken: AtomicU64,
    /// Its own address inside the VPN.
    #[cfg_attr(mobile, allow(dead_code))]
    pub address: Option<IpAddr>,
}

impl Session {
    /// Bytes used since the last call.
    pub fn take_bytes(&self) -> u64 {
        let now = self.bytes.load(Ordering::SeqCst);
        now.saturating_sub(self.taken.swap(now, Ordering::SeqCst))
    }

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

/// Shorter waits than OpenVPN's own, where the profile doesn't set them.
fn quick_options(config: &str, s: &Settings) -> String {
    let words = |l: &str| -> Option<String> {
        Some(l.split_whitespace().next()?.trim_start_matches("--").into())
    };
    let used: Vec<String> = config.lines().filter_map(words).collect();
    let has = |names: &[&str]| used.iter().any(|w| names.contains(&w.as_str()));
    let mut out = String::new();
    // A lost packet is sent again after a second, not two.
    if !has(&["tls-timeout"]) {
        out += "tls-timeout 1\n";
    }
    // On to the next server when one doesn't answer at all, not after two
    // minutes. A phone tries a single one again too, from a new port.
    let servers = used.iter().filter(|w| *w == "remote").count();
    if !has(&["connect-timeout", "server-poll-timeout"]) {
        if servers > 1 {
            out += "connect-timeout 6\n";
        } else if cfg!(mobile) {
            out += "connect-timeout 10\n";
        }
    }
    // Without its fast kernel path, OpenVPN on Windows waits 5 seconds for
    // the adapter's address. This looks at once and then every second, and
    // goes on when it's there. The fast path has no such wait, so it's left alone.
    let slow_path = !s.ovpn_dco
        || s.ovpn_old_ciphers
        || !s.ovpn_proxy.is_empty()
        || !legacy_args(config).is_empty()
        || has(&[
            "disable-dco",
            "comp-lzo",
            "compress",
            "fragment",
            "http-proxy",
            "socks-proxy",
        ]);
    if cfg!(windows) && slow_path && !has(&["route-delay", "ip-win32"]) {
        out += "route-delay 0 30\n";
    }
    out
}

/// One `remote` line of a profile: its host, port, and whether it's TCP.
fn remote(line: &str, port: u16, tcp: bool) -> Option<(String, u16, bool)> {
    let mut words = line.split_whitespace().skip(1);
    let host = words.next()?.to_string();
    let port = words.next().map_or(Some(port), |p| p.parse().ok())?;
    Some((
        host,
        port,
        words.next().map_or(tcp, |p| p.starts_with("tcp")),
    ))
}

/// The profile with the server that answers first at the top of its list. One
/// that's down or blocked otherwise costs seconds before the next gets its
/// turn. As it was where that can't be told, or when none answers.
pub fn quickest_first(config: &str) -> String {
    let same = || config.to_string();
    let word = |l: &str| l.split_whitespace().next().unwrap_or("").to_string();
    let value = |name: &str| {
        let line = config.lines().find(|l| word(l) == name)?;
        line.split_whitespace().nth(1)
    };
    let own = |names: &[&str]| config.lines().any(|l| names.contains(&word(l).as_str()));
    // Its own order, or ways to the servers that this doesn't know.
    if own(&[
        "<connection>",
        "remote-random",
        "remote-random-hostname",
        "http-proxy",
        "socks-proxy",
        "local",
    ]) {
        return same();
    }
    let port = value("port").or(value("rport"));
    let port = port.and_then(|p| p.parse().ok()).unwrap_or(1194);
    let tcp = value("proto").is_some_and(|p| p.starts_with("tcp"));
    // Servers with these don't answer strangers.
    let hidden = own(&[
        "tls-auth",
        "<tls-auth>",
        "tls-crypt",
        "<tls-crypt>",
        "tls-crypt-v2",
        "<tls-crypt-v2>",
        "secret",
        "<secret>",
    ]);
    let lines: Vec<&str> = config.lines().collect();
    let places: Vec<usize> = (0..lines.len())
        .filter(|i| word(lines[*i]) == "remote")
        .collect();
    let servers: Option<Vec<_>> = places
        .iter()
        .map(|i| remote(lines[*i], port, tcp))
        .collect();
    let Some(servers) = servers.filter(|s| s.len() > 1) else {
        return same();
    };
    if hidden && servers.iter().any(|s| !s.2) {
        return same();
    }
    let (tell, told) = std::sync::mpsc::channel();
    for (i, (host, port, tcp)) in servers.into_iter().enumerate() {
        let tell = tell.clone();
        std::thread::spawn(move || {
            if answers(&host, port, tcp).is_some() {
                let _ = tell.send(i);
            }
        });
    }
    drop(tell);
    let Ok(first) = told.recv_timeout(Duration::from_millis(1500)) else {
        return same();
    };
    let mut order = places.clone();
    let best = order.remove(first);
    order.insert(0, best);
    let mut sorted = lines.clone();
    for (to, from) in places.iter().zip(order) {
        sorted[*to] = lines[from];
    }
    sorted.join("\n") + "\n"
}

/// The options that name a host OpenVPN connects to from here.
#[cfg(desktop)]
const HOSTS: [&str; 3] = ["remote", "http-proxy", "socks-proxy"];

/// The hosts a profile connects to.
#[cfg(desktop)]
pub fn servers(config: &str) -> Vec<String> {
    let host = |l: &str| {
        let mut words = l.split_whitespace();
        let option = words.next().filter(|o| HOSTS.contains(o));
        option.and(words.next()).map(bare)
    };
    config.lines().filter_map(host).collect()
}

#[cfg(desktop)]
fn bare(host: &str) -> String {
    host.trim_matches(['"', '\'']).to_string()
}

/// The profile with addresses in place of names, for while names can't be
/// looked up. Servers without one are left out. None when that's all of them.
#[cfg(desktop)]
pub fn pinned(config: &str, known: impl Fn(&str) -> Option<IpAddr>) -> Option<String> {
    let mut found = false;
    let mut out = String::new();
    for line in config.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.first() {
            // It would put a random name in front.
            Some(&"remote-random-hostname") => continue,
            Some(option) if HOSTS.contains(option) && words.len() > 1 => {
                let Some(ip) = known(&bare(words[1])) else {
                    continue;
                };
                found |= *option == "remote";
                out += &format!("{option} {ip} {}\n", words[2..].join(" "));
            }
            _ => out += &format!("{line}\n"),
        }
    }
    // Its adapter stays while it connects again, as that's what may be used.
    out += "persist-tun\n";
    found.then_some(out)
}

/// Whether a server answers a first packet, like OpenVPN's own.
fn answers(host: &str, port: u16, tcp: bool) -> Option<()> {
    use std::net::{ToSocketAddrs, UdpSocket};
    const WAIT: Duration = Duration::from_millis(1400);
    let addr = (host, port).to_socket_addrs().ok()?.next()?;
    if tcp {
        return TcpStream::connect_timeout(&addr, WAIT).ok().map(|_| ());
    }
    let from = if addr.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let socket = UdpSocket::bind(from).ok()?;
    socket.connect(addr).ok()?;
    // P_CONTROL_HARD_RESET_CLIENT_V2: a session's number, nothing to
    // acknowledge, and the first packet's number.
    let mut packet = [0u8; 14];
    packet[0] = 7 << 3;
    getrandom::fill(&mut packet[1..9]).ok()?;
    let mut answer = [0u8; 128];
    for wait in [600, 800] {
        socket.send(&packet).ok()?;
        socket
            .set_read_timeout(Some(Duration::from_millis(wait)))
            .ok()?;
        if socket.recv(&mut answer).is_ok_and(|n| n > 0) {
            return Some(());
        }
    }
    None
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
    routes: Routes,
    settings: &Settings,
    on_exit: impl FnOnce() + Send + 'static,
) -> Result<Session, StartError> {
    let options = options(settings, routes)?;
    apply_staged(data);
    let bin = ensure_installed()?;
    if is_running() {
        stop_leftover();
    }
    std::fs::create_dir_all(data).map_err(|e| e.to_string())?;
    let config_path = data.join("profile.ovpn");
    let mut config = config.to_string();
    if routes == Routes::All && crate::ranges::chosen(settings) {
        config = without(&config, WHERE);
    }
    let config = config.as_str();
    let mut text = runnable(config, routes) + "\n" + &quick_options(config, settings) + &options;
    if routes == Routes::All && has_ipv6() {
        text = format!("{OWN_IPV6}{}", text.trim_start_matches('\u{feff}'));
    }
    std::fs::write(&config_path, &text).map_err(|e| e.to_string())?;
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
    if !settings.ovpn_old_ciphers {
        args.extend(legacy_args(config));
    }
    spawn_elevated(&bin, &args, routes == Routes::All)?;

    // OpenVPN opens its management port within a moment of starting.
    let opened = Instant::now();
    let stream = loop {
        let addr = ([127, 0, 0, 1], MGMT_PORT).into();
        match TcpStream::connect_timeout(&addr, Duration::from_millis(250)) {
            Ok(s) => break s,
            Err(_) if opened.elapsed() < Duration::from_secs(15) => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return Err(failed("OpenVPN couldn't start", &log)),
        }
    };
    let servers = config
        .lines()
        .filter(|l| l.split_whitespace().next() == Some("remote"))
        .count();
    // Without a name server from the server, it starts over with the user's.
    let with_dns = || {
        let said = std::fs::read(&log).unwrap_or_default();
        if routes != Routes::All || !no_dns(&text, &String::from_utf8_lossy(&said)) {
            return false;
        }
        let defaults = Settings::default().dns;
        let dns = if settings.dns.is_empty() {
            &defaults
        } else {
            &settings.dns
        };
        let lines: String = dns
            .iter()
            .map(|ip| format!("dhcp-option DNS {ip}\n"))
            .collect();
        std::fs::write(&config_path, format!("{text}{lines}")).is_ok()
    };
    let mark = data.join(RUNNING);
    let _ = std::fs::write(&mark, "");
    let ended = {
        let mark = mark.clone();
        move || {
            let _ = std::fs::remove_file(mark);
            on_exit();
        }
    };
    let session = handshake(
        stream,
        creds,
        servers,
        settings.ovpn_timeout,
        &log,
        with_dns,
        ended,
    );
    if session.is_err() {
        let _ = std::fs::remove_file(&mark);
    }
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
    secs: u64,
    log: &Path,
    start_over: impl FnOnce() -> bool,
    on_exit: impl FnOnce() + Send + 'static,
) -> Result<Session, StartError> {
    let mut start_over = Some(start_over);
    let mut address;
    stream
        .set_read_timeout(Some(Duration::from_millis(250)))
        .map_err(|e| e.to_string())?;
    let mut control = stream.try_clone().map_err(|e| e.to_string())?;
    let mut lines = Lines {
        reader: BufReader::new(stream),
        buf: Vec::new(),
    };
    control
        .write_all(b"state on\nstate\n")
        .map_err(|e| e.to_string())?;

    let mut deadline = Instant::now() + Duration::from_secs(secs.max(5));
    let mut tries = 0;
    let mut answered = false;
    let mut heard = Instant::now();
    loop {
        // OpenVPN sometimes never sends its first question. Answer it anyway:
        // when it isn't waiting for this, it only says so and carries on.
        if !answered && heard.elapsed() > Duration::from_millis(500) {
            heard = Instant::now();
            if let Some(reply) = answer(">PASSWORD:Need 'Private Key' password", &creds) {
                let _ = control.write_all(reply.as_bytes());
            }
            let _ = control.write_all(b"state\n");
        }
        if Instant::now() > deadline {
            let _ = control.write_all(b"signal SIGTERM\n");
            let msg = format!("OpenVPN didn't connect within {secs} seconds");
            return Err(failed(&msg, log));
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
        } else if line.contains(",RECONNECTING,SIGHUP,") {
            // Asked to, below.
        } else if line.starts_with(">STATE:") && line.contains(",RECONNECTING,") {
            // With more servers listed in the profile, let it try the next.
            tries += 1;
            if tries >= servers {
                let _ = control.write_all(b"signal SIGTERM\n");
                return Err(StartError::Other(retry_reason(&line).into()));
            }
        } else if line.contains(",CONNECTED,") {
            // Its IPv4 address there, and as the ninth word its IPv6 one.
            let mut words = line.trim().split(',').skip(3).step_by(5);
            address = words.find_map(|w| w.parse().ok());
            if start_over.take().is_some_and(|f| f()) {
                // Reads its config again, and keeps this connection.
                let _ = control.write_all(b"signal SIGHUP\n");
                deadline = Instant::now() + Duration::from_secs(secs.max(5));
                continue;
            }
            break;
        }
    }

    let alive = Arc::new(AtomicBool::new(true));
    let bytes = Arc::new(AtomicU64::new(0));
    let session = Session {
        control: control.try_clone().map_err(|e| e.to_string())?,
        alive: alive.clone(),
        bytes: bytes.clone(),
        taken: AtomicU64::new(0),
        address,
    };
    // OpenVPN tells the bytes in and out every few seconds.
    let _ = control.write_all(b"bytecount 5\n");
    std::thread::spawn(move || {
        loop {
            match lines.next() {
                Next::Wait => {}
                Next::Closed => break,
                Next::Line(l) if l.starts_with(">BYTECOUNT:") => {
                    let total: u64 = l[">BYTECOUNT:".len()..]
                        .split(',')
                        .filter_map(|n| n.trim().parse::<u64>().ok())
                        .sum();
                    bytes.store(total, Ordering::SeqCst);
                }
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

/// There while OpenVPN runs for this Leonida.
const RUNNING: &str = "openvpn.on";

/// A Leonida that crashed leaves OpenVPN connected, with nothing to show it or
/// turn it off.
pub fn end_leftover(data: &Path) {
    let mark = data.join(RUNNING);
    if mark.exists() {
        if is_running() {
            stop_leftover();
        }
        let _ = std::fs::remove_file(mark);
    }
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
    fn a_server_that_answers_goes_first() {
        let up = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let (a, b) = (
            up.local_addr().unwrap().port(),
            udp.local_addr().unwrap().port(),
        );
        // Nothing listens on these.
        let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let down = gone.local_addr().unwrap().port();
        drop(gone);
        let list = format!("client\nproto tcp\nremote 127.0.0.1 {down}\nremote 127.0.0.1 {a}\n");
        let sorted = format!("client\nproto tcp\nremote 127.0.0.1 {a}\nremote 127.0.0.1 {down}\n");
        assert_eq!(quickest_first(&list), sorted);
        // Over UDP, it's asked like OpenVPN would.
        std::thread::spawn(move || {
            let mut packet = [0u8; 64];
            let (n, from) = udp.recv_from(&mut packet).unwrap();
            assert_eq!((n, packet[0]), (14, 0x38));
            udp.send_to(&[0x40], from).unwrap();
        });
        let list = format!("remote 127.0.0.1 {down} udp\nremote 127.0.0.1 {b} udp\n");
        assert!(quickest_first(&list).starts_with(&format!("remote 127.0.0.1 {b} udp\n")));
        // Left alone: one server, its own order, and servers that hide.
        for same in [
            "remote a 1\n",
            "remote-random\nremote a 1\nremote b 1\n",
            "tls-auth ta.key 1\nremote a 1\nremote b 1\n",
        ] {
            assert_eq!(quickest_first(same), same);
        }
    }

    #[test]
    fn waits_less_unless_the_profile_says_how_long() {
        let s = Settings::default();
        let old = quick_options("client\nremote a 1194\ncipher AES-256-CBC\n", &s);
        assert!(old.contains("tls-timeout 1\n"));
        assert!(!old.contains("connect-timeout"));
        assert_eq!(old.contains("route-delay 0 30\n"), cfg!(windows));
        let own =
            "remote a 1\nremote b 1\ncomp-lzo\ntls-timeout 4\nroute-delay 3\nconnect-timeout 7\n";
        assert_eq!(quick_options(own, &s), "");
        let two = quick_options("remote a 1\nremote b 1\n", &s);
        assert!(two.contains("connect-timeout 6\n"));
        assert_eq!(two.contains("route-delay"), cfg!(windows) && !s.ovpn_dco);
    }

    #[test]
    fn phone_config_sends_everything_and_asks_for_the_login() {
        let profile = "client\nremote vpn.example.com 1194\ncipher AES-128-CBC\n<auth-user-pass>\nsara\n</auth-user-pass>\n";
        let ends_bare = for_phone("client\nauth-nocache", &Settings::default()).unwrap();
        assert!(ends_bare.lines().any(|l| l == "auth-nocache"));
        let out = for_phone(profile, &Settings::default()).unwrap();
        assert!(out.contains("redirect-gateway def1"));
        assert!(out.lines().any(|l| l == "auth-user-pass"));
        assert!(!out.contains("<auth-user-pass>"));
        assert!(out.contains("data-ciphers-fallback AES-128-CBC"));
        assert!(out.lines().any(|l| l == "disable-dco"));
    }

    #[test]
    fn only_chosen_ranges() {
        let s = Settings {
            ranges_mode: "only".into(),
            ranges: vec!["10.0.0.0/8".into()],
            ..Default::default()
        };
        let profile = "client\nremote vpn.example.com 1194\nredirect-gateway def1\nroute 192.0.2.0 255.255.255.0\nroute-delay 2\n";
        let out = for_phone(profile, &s).unwrap();
        let has = |line: &str| out.lines().any(|l| l == line);
        assert!(has("route 10.0.0.0 255.0.0.0 vpn_gateway"));
        assert!(has("pull-filter ignore \"redirect-gateway\""));
        assert!(has("route-delay 2"));
        assert!(!has("redirect-gateway def1") && !has("route 192.0.2.0 255.255.255.0"));
        if !cfg!(target_os = "macos") {
            assert_eq!(routes(&s), Routes::Leonida);
        }
    }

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
        let c = runnable(
            "client\n<auth-user-pass>\nsam\n</auth-user-pass>\ndev tun\n",
            Routes::Profile,
        );
        assert_eq!(c, "client\ndev tun\nauth-user-pass\n");
        let full = "<auth-user-pass>\nsam\nsecret\n</auth-user-pass>\n";
        assert_eq!(runnable(full, Routes::Profile), full);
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
        let session = handshake(client, creds, 1, 60, Path::new("none"), || false, || {});
        assert!(session.is_ok());
        drop(session);
        drop(fake);
    }

    #[test]
    fn apps_can_change_later() {
        let mut s = Settings {
            mode: Mode::All,
            ..Settings::default()
        };
        let first = if cfg!(target_os = "linux") {
            Routes::Leonida
        } else {
            Routes::All
        };
        assert!(routes(&s) == first);
        s.live_changes = true;
        let later = if cfg!(target_os = "macos") {
            Routes::All
        } else {
            Routes::Leonida
        };
        assert!(routes(&s) == later);
        s.ovpn_routes = true;
        assert!(routes(&s) == Routes::Profile);
    }

    #[test]
    fn takes_over_the_routes() {
        let c = "client\ndev tun\nredirect-gateway def1\nroute 10.0.0.0 255.0.0.0\n\
                 setenv opt block-outside-dns\nroute-delay 2\n<ca>\nMIIB\n</ca>\n";
        assert_eq!(
            runnable(c, Routes::Leonida),
            "client\ndev tun\nroute-delay 2\n<ca>\nMIIB\n</ca>\n"
        );
        let d = Settings::default();
        assert!(
            options(&d, Routes::Leonida)
                .unwrap()
                .starts_with("route-nopull\n")
        );
        assert_eq!(options(&d, Routes::Profile).unwrap(), "verb 3\n");
    }

    #[test]
    fn extra_options_stay_safe() {
        let with = |extra: &str, proxy: &str| {
            let s = Settings {
                ovpn_extra: extra.into(),
                ovpn_proxy: proxy.into(),
                ..Default::default()
            };
            options(&s, Routes::All)
        };
        assert!(with("up evil.bat", "").is_err());
        assert!(with("sndbuf 0\rup evil", "").is_ok_and(|o| !o.contains("\nup")));
        assert!(with("", "socks5://h x:1").is_err());
        assert!(with("", "ftp://h:1").is_err());
        let o = with("sndbuf 0\n", "socks5://127.0.0.1:1080").unwrap();
        assert!(
            o.contains("\nsocks-proxy 127.0.0.1 1080\nsndbuf 0\n"),
            "{o}"
        );
    }

    #[test]
    fn reads_the_log() {
        let log = "x PUSH: Received control message: 'PUSH_REPLY,dhcp-option DNS 10.1.0.1,ping 20,ifconfig 10.1.0.5 255.255.255.0'\r\n\
                   x tap-windows6 device [OpenVPN TAP-Windows6] opened\r\nx do_ifconfig, ipv4=1\r\n";
        assert_eq!(adapter_in(log).unwrap(), "OpenVPN TAP-Windows6");
        assert_eq!(dns_in(pushed_in(log)), ["10.1.0.1"]);
        let options = "ifconfig 10.1.0.5 255.255.255.0,route 10.9.0.0 255.255.0.0,route 192.168.7.9,route 0.0.0.0 128.0.0.0,ping 5";
        assert_eq!(
            networks_in(options.split(',')),
            ["10.1.0.0/24", "10.9.0.0/16", "192.168.7.9/32"]
        );
        assert_eq!(
            adapter_in("x TUN/TAP device tun0 opened\n").unwrap(),
            "tun0"
        );
        assert_eq!(adapter_in("x Opened utun device utun4\n").unwrap(), "utun4");
        assert_eq!(adapter_in("nothing\n"), None);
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

    #[test]
    fn all_of_it_stays_in() {
        let s = Settings::default();
        let all = options(&s, Routes::All).unwrap();
        assert_eq!(all.contains("redirect-gateway def1 ipv6"), has_ipv6());
        assert_eq!(all.contains("block-outside-dns"), cfg!(windows));
        for routes in [Routes::Profile, Routes::Leonida] {
            let o = options(&s, routes).unwrap();
            assert!(!o.contains("redirect-gateway") && !o.contains("block-outside-dns"));
        }
        let push = |o: &str| format!("x PUSH: Received control message: 'PUSH_REPLY,{o}'\r\n");
        assert!(no_dns("client\n", &push("ping 20,dhcp-option DOMAIN a.b")));
        assert!(!no_dns("client\n", &push("dhcp-option DNS 10.1.0.1")));
        assert!(!no_dns("client\n", &push("dns server 0 address 10.1.0.1")));
        assert!(!no_dns("dhcp-option DNS 9.9.9.9\n", &push("ping 20")));
        // In the first of two messages.
        let two = push("dhcp-option DNS 10.1.0.1,push-continuation 2") + &push("ping 20");
        assert!(!no_dns("client\n", &two));
    }

    /// OpenVPN itself reads every option, and only misses the certificate.
    #[test]
    #[ignore = "needs OpenVPN installed"]
    fn openvpn_accepts_the_options() {
        let all = Settings {
            ovpn_dns: true,
            ovpn_only_dns: true,
            ovpn_ipv6: false,
            ovpn_old_ciphers: true,
            ovpn_old_certs: true,
            ovpn_mtu: 1400,
            ovpn_mss: 1360,
            ovpn_ping: 10,
            ovpn_renew: 3600,
            ovpn_extra: "sndbuf 0\n# a comment".into(),
            ..Default::default()
        };
        let mut cases = vec![Settings::default(), all.clone()];
        for (protocol, tls, compress, proxy) in [
            ("udp", "1.0", "no", ""),
            ("tcp", "1.2", "asym", "socks5://127.0.0.1:1080"),
            ("tcp", "1.3", "yes", "http://127.0.0.1:8080"),
        ] {
            cases.push(Settings {
                ovpn_protocol: protocol.into(),
                ovpn_tls: tls.into(),
                ovpn_compress: compress.into(),
                ovpn_proxy: proxy.into(),
                ..all.clone()
            });
        }
        let file = std::env::temp_dir().join("leonida-test.ovpn");
        for settings in cases {
            for routes in [Routes::Profile, Routes::All, Routes::Leonida] {
                let o = options(&settings, routes).unwrap();
                let proto = if settings.ovpn_protocol == "tcp" {
                    "tcp"
                } else {
                    "udp"
                };
                let c = format!("client\ndev tun\nremote 192.0.2.1 1194 {proto}\n{o}");
                std::fs::write(&file, &c).unwrap();
                let out = cmd(find_binary().unwrap().to_str().unwrap())
                    .arg("--config")
                    .arg(&file)
                    .output()
                    .unwrap();
                let out = String::from_utf8_lossy(&out.stdout);
                assert!(out.contains("You must define CA file"), "{c}\n{out}");
            }
        }
    }

    /// A real client and server that make no network adapter, so without admin.
    /// The server names no name server. LEONIDA_TEST_VPN is a folder with their
    /// `s.ovpn` and `c.ovpn`.
    #[test]
    #[ignore]
    fn starts_over_with_dns() {
        let dir = PathBuf::from(std::env::var("LEONIDA_TEST_VPN").unwrap());
        let log = dir.join("test.log");
        let _ = std::fs::remove_file(&log);
        let run = |args: &[&str]| {
            cmd(find_binary().unwrap().to_str().unwrap())
                .current_dir(&dir)
                .args(args)
                .spawn()
                .unwrap()
        };
        let own = std::fs::read_to_string(dir.join("c.ovpn")).unwrap();
        std::fs::write(dir.join("test.ovpn"), &own).unwrap();
        let mut server = run(&["--config", "s.ovpn"]);
        std::thread::sleep(Duration::from_secs(1));
        let mut client = run(&[
            "--config",
            "test.ovpn",
            "--management",
            "127.0.0.1",
            "7598",
            "--management-query-passwords",
            "--log",
            "test.log",
        ]);
        std::thread::sleep(Duration::from_secs(1));
        let said = || String::from_utf8_lossy(&std::fs::read(&log).unwrap()).into_owned();
        let session = handshake(
            TcpStream::connect("127.0.0.1:7598").unwrap(),
            Credentials::default(),
            1,
            30,
            &log,
            || {
                assert!(no_dns(&own, &said()));
                let more = format!("{own}\ndhcp-option DNS 1.1.1.1\n");
                std::fs::write(dir.join("test.ovpn"), more).is_ok()
            },
            || {},
        );
        let up = said().matches("Initialization Sequence Completed").count();
        let alive = session.as_ref().is_ok_and(|s| s.is_alive());
        if let Ok(s) = session {
            s.stop();
        }
        let ended = matches!(client.wait(), Ok(s) if s.success());
        let _ = server.kill();
        let _ = server.wait();
        assert!(
            alive && ended && up == 2,
            "{alive} {ended} {up}\n{}",
            said()
        );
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
            let result = handshake(stream, creds, 1, 60, &log, || false, || {});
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

    #[cfg(desktop)]
    #[test]
    fn connects_by_address() {
        let config = "client\r\nremote vpn.example.com 1194 udp\nremote gone.example.com 443 tcp\nremote-random-hostname\n<connection>\nremote 203.0.113.9 1194\n</connection>\nhttp-proxy proxy.example.com 8080\n";
        assert_eq!(
            servers(config),
            [
                "vpn.example.com",
                "gone.example.com",
                "203.0.113.9",
                "proxy.example.com"
            ]
        );
        let known = |h: &str| match h {
            "vpn.example.com" => "198.51.100.4".parse().ok(),
            "proxy.example.com" => "198.51.100.5".parse().ok(),
            h => h.parse().ok(),
        };
        let p = pinned(config, known).unwrap();
        assert!(p.contains("remote 198.51.100.4 1194 udp\n"));
        assert!(p.contains("remote 203.0.113.9 1194\n"));
        assert!(p.contains("http-proxy 198.51.100.5 8080\n"));
        assert!(!p.contains("example.com") && !p.contains("random-hostname"));
        assert!(p.ends_with("persist-tun\n"));
        assert_eq!(pinned("remote gone.example.com 1194\n", known), None);
    }
}
