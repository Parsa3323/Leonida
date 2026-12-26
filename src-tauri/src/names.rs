//! On a Mac or Linux the system asks its own name servers, often the router,
//! which is reached around the tunnel. While Leonida's tunnel is up, its admin
//! helper has the system ask one inside it instead. Windows does this with its
//! network adapters, and OpenVPN's own tunnels by themselves.

use std::process::{Command, Stdio};

/// In the tunnel, where xray answers names whatever address was asked.
#[cfg(target_os = "linux")]
const INSIDE: &str = "172.19.83.2";
/// Goes into the tunnel like everything else. Were it ever left behind, names
/// would still work without one.
const PUBLIC: &str = "1.1.1.1";

fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        Ok(said)
    } else {
        let why = String::from_utf8_lossy(&out.stderr);
        Err(format!("{program}: {}", why.trim()))
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{INSIDE, PUBLIC, run};

    /// As `xray::tunnel` names it.
    const ADAPTER: &str = "leonida0";
    const FILE: &str = "/etc/resolv.conf";
    const MARK: &str = "# From Leonida, while it's connected\n";

    /// systemd-resolved, which forgets this when the adapter goes.
    fn resolved() -> Result<(), String> {
        run("resolvectl", &["dns", ADAPTER, INSIDE])?;
        run("resolvectl", &["domain", ADAPTER, "~."])?;
        run("resolvectl", &["default-route", ADAPTER, "true"])?;
        let _ = run("resolvectl", &["flush-caches"]);
        Ok(())
    }

    /// Whether programs that read the file end up at systemd-resolved.
    fn reads_resolved() -> bool {
        let text = std::fs::read_to_string(FILE).unwrap_or_default();
        let servers: Vec<_> = text
            .lines()
            .filter_map(|l| l.trim().strip_prefix("nameserver"))
            .map(str::trim)
            .collect();
        !servers.is_empty()
            && servers
                .iter()
                .all(|s| ["127.0.0.53", "127.0.0.54"].contains(s))
    }

    pub fn point() -> Result<(), String> {
        if resolved().is_ok() && reads_resolved() {
            return Ok(());
        }
        // Laid over the file rather than written into it, so whatever manages
        // it can't change it meanwhile, and a restart takes it away.
        let dir = std::path::Path::new("/run/leonida");
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let ours = dir.join("resolv.conf");
        std::fs::write(&ours, format!("{MARK}nameserver {PUBLIC}\n")).map_err(|e| e.to_string())?;
        let ours = ours.display().to_string();
        let _ = run("chcon", &["--reference", FILE, &ours]);
        run("mount", &["--bind", &ours, FILE]).map(|_| ())
    }

    pub fn back() {
        for _ in 0..5 {
            let ours = std::fs::read_to_string(FILE).is_ok_and(|t| t.starts_with(MARK));
            if !ours || run("umount", &["-l", FILE]).is_err() {
                break;
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{PUBLIC, run};

    /// What each network service had before, for a helper that couldn't put
    /// it back itself.
    const SAVED: &str = "/var/db/leonida-names.json";

    pub fn point() -> Result<(), String> {
        let list = run("networksetup", &["-listallnetworkservices"])?;
        let mut before = Vec::new();
        // The first line is a note, and services that are off start with '*'.
        for service in list
            .lines()
            .skip(1)
            .filter(|l| !l.is_empty() && !l.starts_with('*'))
        {
            let had = run("networksetup", &["-getdnsservers", service])?;
            // A sentence when there are none.
            let had: Vec<String> = had
                .lines()
                .map(str::trim)
                .filter(|l| l.parse::<std::net::IpAddr>().is_ok())
                .map(String::from)
                .collect();
            before.push((service.to_string(), had));
        }
        // Written down first, so it can be undone however this ends.
        let json = serde_json::to_vec(&before).map_err(|e| e.to_string())?;
        std::fs::write(SAVED, json).map_err(|e| e.to_string())?;
        for (service, _) in &before {
            run("networksetup", &["-setdnsservers", service, PUBLIC])?;
        }
        flush();
        Ok(())
    }

    pub fn back() {
        let Some(before) = std::fs::read(SAVED)
            .ok()
            .and_then(|raw| serde_json::from_slice::<Vec<(String, Vec<String>)>>(&raw).ok())
        else {
            return;
        };
        for (service, had) in &before {
            // Changed by someone else since: theirs stays.
            let now = run("networksetup", &["-getdnsservers", service]).unwrap_or_default();
            if now.trim() != PUBLIC {
                continue;
            }
            let mut args = vec!["-setdnsservers", service.as_str()];
            args.extend(had.iter().map(String::as_str));
            if had.is_empty() {
                args.push("Empty");
            }
            let _ = run("networksetup", &args);
        }
        let _ = std::fs::remove_file(SAVED);
        flush();
    }

    fn flush() {
        let _ = run("dscacheutil", &["-flushcache"]);
        let _ = run("killall", &["-HUP", "mDNSResponder"]);
    }
}

pub use imp::{back, point};
