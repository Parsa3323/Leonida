//! Point the OS at the local xray proxy, and restore it afterwards.

use std::process::Command;

/// Run a helper command without flashing a console window on Windows.
fn cmd(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let out = cmd(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!(
            "{program} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

#[cfg(windows)]
mod imp {
    use super::run;

    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";

    #[link(name = "wininet")]
    unsafe extern "system" {
        fn InternetSetOptionW(
            h: *mut core::ffi::c_void,
            opt: u32,
            buf: *mut core::ffi::c_void,
            len: u32,
        ) -> i32;
    }

    /// Tell running apps (browsers etc.) the proxy settings changed.
    fn notify() {
        const SETTINGS_CHANGED: u32 = 39;
        const REFRESH: u32 = 37;
        unsafe {
            InternetSetOptionW(
                core::ptr::null_mut(),
                SETTINGS_CHANGED,
                core::ptr::null_mut(),
                0,
            );
            InternetSetOptionW(core::ptr::null_mut(), REFRESH, core::ptr::null_mut(), 0);
        }
    }

    fn set(name: &str, kind: &str, value: &str) -> Result<(), String> {
        run(
            "reg",
            &["add", KEY, "/v", name, "/t", kind, "/d", value, "/f"],
        )
        .map(|_| ())
    }

    pub fn enable(http_port: u16, _socks_port: u16, bypass: &[String]) -> Result<(), String> {
        set("ProxyServer", "REG_SZ", &format!("127.0.0.1:{http_port}"))?;
        set(
            "ProxyOverride",
            "REG_SZ",
            &format!("{};<local>", bypass.join(";")),
        )?;
        set("ProxyEnable", "REG_DWORD", "1")?;
        notify();
        Ok(())
    }

    pub fn disable() -> Result<(), String> {
        set("ProxyEnable", "REG_DWORD", "0")?;
        notify();
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::run;

    fn services() -> Result<Vec<String>, String> {
        let out = run("networksetup", &["-listallnetworkservices"])?;
        // First line is a note; disabled services start with '*'.
        Ok(out
            .lines()
            .skip(1)
            .filter(|l| !l.trim().is_empty() && !l.starts_with('*'))
            .map(str::to_string)
            .collect())
    }

    pub fn enable(http_port: u16, socks_port: u16, bypass: &[String]) -> Result<(), String> {
        let (h, s) = (http_port.to_string(), socks_port.to_string());
        for svc in services()? {
            run("networksetup", &["-setwebproxy", &svc, "127.0.0.1", &h])?;
            run(
                "networksetup",
                &["-setsecurewebproxy", &svc, "127.0.0.1", &h],
            )?;
            run(
                "networksetup",
                &["-setsocksfirewallproxy", &svc, "127.0.0.1", &s],
            )?;
            let mut args = vec!["-setproxybypassdomains", svc.as_str()];
            args.extend(bypass.iter().map(String::as_str));
            if bypass.is_empty() {
                args.push("Empty");
            }
            run("networksetup", &args)?;
        }
        Ok(())
    }

    pub fn disable() -> Result<(), String> {
        for svc in services()? {
            for flag in [
                "-setwebproxystate",
                "-setsecurewebproxystate",
                "-setsocksfirewallproxystate",
            ] {
                run("networksetup", &[flag, &svc, "off"])?;
            }
        }
        Ok(())
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::run;

    fn gnome(args: &[&str]) -> Result<(), String> {
        run("gsettings", args).map(|_| ())
    }

    fn kde(args: &[&str]) -> bool {
        ["kwriteconfig6", "kwriteconfig5"]
            .iter()
            .any(|bin| run(bin, args).is_ok())
    }

    pub fn enable(http_port: u16, socks_port: u16, bypass: &[String]) -> Result<(), String> {
        let (h, s) = (http_port.to_string(), socks_port.to_string());
        // GNOME wants whole networks where the others take a star.
        let hosts: Vec<String> = bypass
            .iter()
            .filter(|b| !b.contains(['\'', '\\']))
            .map(|b| match b.as_str() {
                "127.*" => "'127.0.0.0/8'".into(),
                "10.*" => "'10.0.0.0/8'".into(),
                "172.16.*" => "'172.16.0.0/12'".into(),
                "192.168.*" => "'192.168.0.0/16'".into(),
                other => format!("'{other}'"),
            })
            .collect();
        let g = (|| {
            for scheme in ["http", "https"] {
                let schema = format!("org.gnome.system.proxy.{scheme}");
                gnome(&["set", &schema, "host", "127.0.0.1"])?;
                gnome(&["set", &schema, "port", &h])?;
            }
            gnome(&["set", "org.gnome.system.proxy.socks", "host", "127.0.0.1"])?;
            gnome(&["set", "org.gnome.system.proxy.socks", "port", &s])?;
            gnome(&[
                "set",
                "org.gnome.system.proxy",
                "ignore-hosts",
                &format!("[{}]", hosts.join(", ")),
            ])?;
            gnome(&["set", "org.gnome.system.proxy", "mode", "manual"])
        })();
        let file = ["--file", "kioslaverc", "--group", "Proxy Settings", "--key"];
        let k = kde(&[&file[..], &["httpProxy", &format!("http://127.0.0.1 {h}")]].concat())
            && kde(&[&file[..], &["httpsProxy", &format!("http://127.0.0.1 {h}")]].concat())
            && kde(&[
                &file[..],
                &["socksProxy", &format!("socks://127.0.0.1 {s}")],
            ]
            .concat())
            && kde(&[&file[..], &["ProxyType", "1"]].concat());
        if g.is_err() && !k {
            return Err(format!(
                "Couldn't set the system proxy on this desktop. Point apps at SOCKS 127.0.0.1:{s} or HTTP 127.0.0.1:{h}"
            ));
        }
        Ok(())
    }

    pub fn disable() -> Result<(), String> {
        let _ = gnome(&["set", "org.gnome.system.proxy", "mode", "none"]);
        kde(&[
            "--file",
            "kioslaverc",
            "--group",
            "Proxy Settings",
            "--key",
            "ProxyType",
            "0",
        ]);
        Ok(())
    }
}

pub use imp::{disable, enable};

/// A Leonida that was killed, or a PC that shut off while connected, leaves
/// the system proxy on, and browsers without internet. Turn it off if it's
/// ours and nothing is behind it. `ours` says Leonida noted it turned it on.
pub fn clean_up(http_port: u16, ours: bool) {
    #[cfg(windows)]
    {
        // The registry says whether the proxy is Leonida's.
        let _ = ours;
        use winreg::{RegKey, enums::HKEY_CURRENT_USER};
        let Ok(key) = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        else {
            return;
        };
        let on = matches!(key.get_value::<u32, _>("ProxyEnable"), Ok(1));
        let server: String = key.get_value("ProxyServer").unwrap_or_default();
        if on
            && server == format!("127.0.0.1:{http_port}")
            && std::net::TcpListener::bind(("127.0.0.1", http_port)).is_ok()
        {
            let _ = disable();
        }
    }
    #[cfg(not(windows))]
    if ours && std::net::TcpListener::bind(("127.0.0.1", http_port)).is_ok() {
        let _ = disable();
    }
}
