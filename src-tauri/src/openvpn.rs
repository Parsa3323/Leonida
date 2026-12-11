//! OpenVPN profiles run through the OpenVPN installed on the system. The
//! Windows installer brings it along; if it's missing we install it on connect.
//! It needs admin rights to create the tunnel, so we start it elevated
//! (UAC on Windows, the admin password dialog on macOS, pkexec on Linux)
//! and control it through its management port.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub const MGMT_PORT: u16 = 7505;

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

pub fn find_binary() -> Result<PathBuf, String> {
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

/// Find OpenVPN, installing it first where we can: the bundled installer on
/// Windows, Homebrew on macOS. Linux packages depend on it instead.
fn ensure_installed() -> Result<PathBuf, String> {
    let missing = match find_binary() {
        Ok(bin) => return Ok(bin),
        Err(e) => e,
    };
    if cfg!(windows) {
        let Some(msi) = bundled_installer() else {
            return Err(missing);
        };
        let ps = format!(
            "try {{ $p = Start-Process msiexec.exe -ArgumentList '/i \"{}\" /qn /norestart ADDLOCAL=OpenVPN,Drivers,Drivers.OvpnDco,Drivers.TAPWindows6' \
             -Verb RunAs -Wait -PassThru -ErrorAction Stop; exit $p.ExitCode }} catch {{ exit 1223 }}",
            msi.display().to_string().replace('\'', "''")
        );
        let out = cmd("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .output()
            .map_err(|e| e.to_string())?;
        match out.status.code() {
            // Only the program and its drivers, as in windows/hooks.nsh.
            // 3010: installed, restart recommended
            Some(0 | 3010) => {}
            Some(1223 | 1602) => {
                return Err("OpenVPN needs to be installed first. The prompt was declined".into());
            }
            code => {
                return Err(format!(
                    "Couldn't install OpenVPN (error {})",
                    code.unwrap_or(-1)
                ));
            }
        }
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

pub fn is_running() -> bool {
    mgmt("state").is_ok()
}

fn quote_sh(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Start OpenVPN elevated and wait until the tunnel is up.
pub fn start(config: &Path, log: &Path) -> Result<(), String> {
    let bin = ensure_installed()?;
    if is_running() {
        stop();
    }
    let _ = std::fs::remove_file(log);
    let args: Vec<String> = vec![
        "--config".into(),
        config.display().to_string(),
        "--management".into(),
        "127.0.0.1".into(),
        MGMT_PORT.to_string(),
        "--log".into(),
        log.display().to_string(),
        "--auth-nocache".into(),
    ];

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
            .args(&args)
            .arg("--daemon")
            .output()
            .map_err(|e| format!("pkexec: {e}"))?;
        if !out.status.success() {
            return Err("OpenVPN needs admin rights. The prompt was cancelled".into());
        }
    }
    let _ = quote_sh; // only used on macOS

    // Wait for CONNECTED, or report why it failed.
    let deadline = Instant::now() + Duration::from_secs(45);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(700));
        if let Ok(lines) = mgmt("state")
            && lines.iter().any(|l| l.contains(",CONNECTED,"))
        {
            return Ok(());
        }
        let text = std::fs::read_to_string(log).unwrap_or_default();
        for (needle, msg) in [
            (
                "AUTH_FAILED",
                "The server rejected the username or password",
            ),
            (
                "auth-user-pass",
                "This profile needs a username and password, which isn't supported yet",
            ),
            ("Options error", "OpenVPN couldn't read this profile"),
            (
                "Exiting due to fatal error",
                "OpenVPN stopped with an error",
            ),
        ] {
            if text.contains(needle) {
                stop();
                let detail = text
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("");
                return Err(format!("{msg}. {detail}"));
            }
        }
    }
    stop();
    Err("OpenVPN didn't connect within 45 seconds".into())
}

pub fn stop() {
    let _ = mgmt("signal SIGTERM");
    // Give it a moment to tear the tunnel down.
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
}
