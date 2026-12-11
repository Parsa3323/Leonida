//! OpenVPN profiles run through the OpenVPN installed on the system.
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
    let bin = find_binary()?;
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
