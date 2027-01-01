//! Runs xray-core as a child process.

use crate::child;
use crate::updates::{Version, parse_version};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// The tunnel Android's VPN made, for the next xray started, or -1.
#[cfg(target_os = "android")]
pub static TUN_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

/// Where Android unpacked the app's native libraries. xray is one of them,
/// as `libxray.so`, since apps may only run programs from there.
#[cfg(target_os = "android")]
pub fn native_dir() -> Option<PathBuf> {
    let maps = std::fs::read_to_string("/proc/self/maps").ok()?;
    let lib = maps
        .lines()
        .filter_map(|l| l.split_whitespace().nth(5))
        .find(|p| p.ends_with("/libleonida_lib.so"))?;
    Some(Path::new(lib).parent()?.to_path_buf())
}

/// On Android, xray is one of the app's native libraries.
#[cfg(target_os = "android")]
pub fn xray_path() -> Result<PathBuf, String> {
    native_dir()
        .map(|d| d.join("libxray.so"))
        .filter(|p| p.exists())
        .ok_or_else(|| "xray-core is missing from this build of Leonida".into())
}

/// xray is bundled next to the app executable (Tauri `externalBin`).
#[cfg(not(target_os = "android"))]
pub fn xray_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("No executable directory")?;
    let name = if cfg!(windows) { "xray.exe" } else { "xray" };
    let p = dir.join(name);
    if p.exists() {
        Ok(p)
    } else {
        Err(format!(
            "xray-core was not found at {}. Run `npm run fetch-xray` and start the app again",
            p.display()
        ))
    }
}

/// Where xray's lists of countries and sites are. Android packs them as
/// libraries too, so they're linked under their own names in the data folder.
#[cfg(target_os = "android")]
pub fn lists_dir() -> Option<PathBuf> {
    let native = native_dir()?;
    let dir = DATA.get()?.join("lists");
    std::fs::create_dir_all(&dir).ok()?;
    for name in ["geoip", "geosite"] {
        let link = dir.join(format!("{name}.dat"));
        let target = native.join(format!("lib{name}.so"));
        if std::fs::read_link(&link).ok().as_deref() != Some(target.as_path()) {
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&target, &link).ok()?;
        }
    }
    Some(dir)
}

/// The app's data folder, for what xray needs on Android.
#[cfg(target_os = "android")]
pub static DATA: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Where xray's lists of countries and sites are: bundled, but not in the same
/// place on each system.
#[cfg(not(target_os = "android"))]
pub fn lists_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    ["", "../Resources", "../lib/Leonida", "../lib/leonida"]
        .iter()
        .map(|d| dir.join(d))
        .find(|d| d.join("geoip.dat").exists())
}

fn version_of(bin: &Path) -> Option<Version> {
    let mut cmd = Command::new(bin);
    cmd.arg("version").stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    parse_version(&String::from_utf8_lossy(&out.stdout))
}

/// Bytes through the server since the last call, from an xray started with
/// [`crate::xray::count`].
pub fn take_bytes(at: &str) -> Option<u64> {
    let mut cmd = Command::new(xray_path().ok()?);
    cmd.args([
        "api",
        "statsquery",
        &format!("--server={at}"),
        "-pattern",
        "outbound>>>proxy>>>traffic",
        "-reset",
    ])
    .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let stats = json["stat"].as_array()?;
    // A counter at zero has no value.
    Some(stats.iter().filter_map(|s| s["value"].as_u64()).sum())
}

/// Replace the rules of a running xray, started with an adjustable
/// [`crate::xray::count`] at `port`. Connections already open stay as they are.
#[cfg(desktop)]
pub fn set_rules(port: u16, rules: &[serde_json::Value], dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let file = dir.join("rules.json");
    let json = serde_json::json!({ "routing": { "rules": rules } });
    std::fs::write(&file, json.to_string()).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(xray_path()?);
    cmd.args(["api", "adrules", &format!("--server=127.0.0.1:{port}")])
        .arg(&file)
        .stdin(Stdio::null());
    if let Some(lists) = lists_dir() {
        cmd.env("XRAY_LOCATION_ASSET", lists);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&file);
    let out = out?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// The newest xray the updater downloaded, as `bin/xray-1.2.3`.
fn updated(data: &Path) -> Option<(Version, PathBuf)> {
    std::fs::read_dir(data.join("bin"))
        .ok()?
        .filter_map(|e| {
            let path = e.ok()?.path();
            let name = path.file_name()?.to_str()?.strip_prefix("xray-")?;
            Some((parse_version(name.trim_end_matches(".exe"))?, path))
        })
        .max()
}

/// Version of the xray a connect would use.
pub fn current_version(data: &Path) -> Option<Version> {
    let bundled = xray_path().ok().and_then(|p| version_of(&p));
    updated(data).map(|(v, _)| v).max(bundled)
}

/// Keep a downloaded xray for the next connect, once it's known to run.
pub fn install(data: &Path, v: Version, bin: &[u8]) -> Result<(), String> {
    let dir = data.join("bin");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let part = dir.join(format!("new-xray{ext}"));
    std::fs::write(&part, bin).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    if version_of(&part) != Some(v) {
        let _ = std::fs::remove_file(&part);
        return Err("The new xray doesn't run on this computer".into());
    }
    let old = updated(data);
    let dest = dir.join(format!("xray-{}.{}.{}{ext}", v.0, v.1, v.2));
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    // Fails while it's in use, and goes with a later update.
    if let Some((_, path)) = old.filter(|(o, _)| *o != v) {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

pub struct Running {
    child: Child,
}

impl Running {
    pub fn has_ended(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    pub fn stop(mut self) {
        let _ = self.child.kill();
        child::ended(&mut self.child, 5);
    }
}

/// End what a Leonida that crashed left running. Windows does that by itself.
#[cfg(all(unix, desktop))]
pub fn end_leftover(data: &Path) {
    for config in [data.join("xray.json"), data.join("paired.json")] {
        let file = config.with_extension("pid");
        let Ok(pid) = std::fs::read_to_string(&file) else {
            continue;
        };
        let _ = std::fs::remove_file(&file);
        // The number may be another program's by now.
        let ours = pid.parse::<u32>().is_ok()
            && Command::new("ps")
                .args(["-p", &pid, "-o", "args="])
                .output()
                .is_ok_and(|o| {
                    String::from_utf8_lossy(&o.stdout).contains(&*config.to_string_lossy())
                });
        if ours {
            let _ = Command::new("kill").arg(&pid).status();
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

/// Start xray with the given config file. Waits briefly so a bad config
/// fails here, with xray's own message, rather than silently.
pub fn start(config: &Path, log: &Path, data: &Path) -> Result<Running, String> {
    let bundled = xray_path()?;
    if let Some((v, bin)) = updated(data)
        && Some(v) > version_of(&bundled)
        && let Ok(running) = start_with(&bin, config, log)
    {
        return Ok(running);
    }
    start_with(&bundled, config, log)
}

/// Removes the sockets an xray that was stopped left behind: with one still
/// there, the next xray with the same config ends right away.
fn clear_sockets(config: &Path) {
    let read = std::fs::read(config).unwrap_or_default();
    let config: serde_json::Value = serde_json::from_slice(&read).unwrap_or_default();
    for inbound in config["inbounds"].as_array().into_iter().flatten() {
        if let Some(file) = inbound["listen"].as_str()
            && file.ends_with(".sock")
        {
            let _ = std::fs::remove_file(file);
        }
    }
}

fn start_with(bin: &Path, config: &Path, log: &Path) -> Result<Running, String> {
    clear_sockets(config);
    let log_file = File::create(log).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(bin);
    cmd.arg("run")
        .arg("-c")
        .arg(config)
        .current_dir(bin.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(log_file.try_clone().map_err(|e| e.to_string())?)
        .stderr(log_file);
    if let Some(lists) = lists_dir() {
        cmd.env("XRAY_LOCATION_ASSET", lists);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    // xray reads the VPN's tunnel from a descriptor it inherits. Android's
    // own is closed in new programs, so it gets a copy that isn't.
    #[cfg(target_os = "android")]
    let tun = match TUN_FD.load(std::sync::atomic::Ordering::SeqCst) {
        fd if fd >= 0 => {
            let copy = unsafe { libc::dup(fd) };
            if copy < 0 {
                return Err("Leonida couldn't start the connection on the VPN".into());
            }
            cmd.env("XRAY_TUN_FD", copy.to_string());
            Some(copy)
        }
        _ => None,
    };
    let spawned = cmd
        .spawn()
        .map_err(|e| format!("Leonida couldn't start the connection: {e}"));
    #[cfg(target_os = "android")]
    if let Some(copy) = tun {
        unsafe { libc::close(copy) };
    }
    let mut child = spawned?;
    child::tie(&child);
    #[cfg(all(unix, desktop))]
    let _ = std::fs::write(config.with_extension("pid"), child.id().to_string());
    // It says when it's ready, unless its log is set to say less. What's wrong
    // with a config shows within this time too.
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(20));
        let ended = matches!(child.try_wait(), Ok(Some(_)));
        if ended || std::fs::read_to_string(log).is_ok_and(|l| up(&l)) {
            break;
        }
    }
    if let Ok(Some(status)) = child.try_wait() {
        let out = std::fs::read_to_string(log).unwrap_or_default();
        let last = out
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        // The log keeps the details; say what it means.
        let _ = status;
        return Err(plain(last));
    }
    Ok(Running { child })
}

/// Whether xray's log says that it's running.
fn up(log: &str) -> bool {
    log.lines()
        .any(|l| l.contains("core: Xray ") && l.trim_end().ends_with(" started"))
}

/// What xray's last words mean for the person connecting.
fn plain(last: &str) -> String {
    let l = last.to_lowercase();
    if l.contains("address already in use") || l.contains("only one usage of each socket") {
        "Another app is using one of Leonida's ports. Close it, or pick other ports in Settings"
            .into()
    } else if l.contains("failed to load config")
        || l.contains("infra/conf")
        || l.contains("invalid")
    {
        "This server's settings can't be used. Check the link, or ask your provider for a new one"
            .into()
    } else if l.contains("permission denied") || l.contains("operation not permitted") {
        "The system didn't let Leonida start the connection".into()
    } else {
        "The connection couldn't start. Try another server, or check that the link is right".into()
    }
}

/// What the widgets and the tile need to connect again without the app: the
/// last connection, saved each time one starts.
#[cfg(target_os = "android")]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Quick {
    pub profile: String,
    /// The server a smart server picked, by its id in there.
    #[serde(default)]
    pub via: Option<String>,
    #[serde(default)]
    pub protocol: String,
    pub name: String,
    pub mtu: u32,
    pub dns: Vec<String>,
    pub mode: String,
    pub apps: Vec<String>,
    pub config: PathBuf,
    pub log: PathBuf,
    pub data: PathBuf,
    #[serde(default)]
    pub stats: Option<String>,
    /// Which apps it takes in can change while connected.
    #[serde(default)]
    pub live: bool,
}

/// Starts xray on a tunnel the widget or tile opened, from the saved
/// connection. Returns its process id.
#[cfg(target_os = "android")]
pub fn start_quick(dir: &Path, fd: i32) -> Result<u32, String> {
    let raw = std::fs::read(dir.join("quick.json")).map_err(|e| e.to_string())?;
    let quick: Quick = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    let _ = DATA.set(quick.data.clone());
    TUN_FD.store(fd, std::sync::atomic::Ordering::SeqCst);
    let started = start(&quick.config, &quick.log, &quick.data);
    TUN_FD.store(-1, std::sync::atomic::Ordering::SeqCst);
    let running = started?;
    let pid = running.child.id();
    // It runs on its own from here; the VPN service stops it.
    std::mem::forget(running);
    Ok(pid)
}

/// Called by the VPN service for a widget or the tile: starts xray on the
/// tunnel `fd`, from the connection saved in `dir`. The process id, or -1.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_leonida_app_LeonidaVpn_startXray(
    mut env: jni::JNIEnv,
    _: jni::objects::JObject,
    fd: jni::sys::jint,
    dir: jni::objects::JString,
) -> jni::sys::jint {
    let Ok(dir) = env.get_string(&dir).map(String::from) else {
        return -1;
    };
    start_quick(Path::new(&dir), fd).map_or(-1, |pid| pid as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_socket_left_behind_is_cleared() {
        let dir = std::env::temp_dir().join(format!("leonida-sockets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (left, other) = (dir.join("stats.sock"), dir.join("state.json"));
        std::fs::write(&left, "").unwrap();
        std::fs::write(&other, "").unwrap();
        // As Leonida itself writes it on a phone.
        let mut config = serde_json::json!({
            "inbounds": [{ "listen": "127.0.0.1" }, { "listen": other }],
            "outbounds": [{ "tag": "proxy" }],
        });
        crate::xray::count(&mut config, &format!("unix://{}", left.display()), false);
        let file = dir.join("xray.json");
        std::fs::write(&file, config.to_string()).unwrap();
        clear_sockets(&file);
        assert!(!left.exists() && other.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn xray_says_when_it_is_up() {
        assert!(!up("Xray 26.1.1 (Xray, Penetrates Everything.)"));
        assert!(up(
            "2027/01/01 12:00:00 [Warning] core: Xray 26.1.1 started\n"
        ));
    }
}
