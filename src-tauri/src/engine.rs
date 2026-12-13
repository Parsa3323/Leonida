//! Runs xray-core as a child process.

use crate::child;
use crate::updates::{Version, parse_version};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// xray is bundled next to the app executable (Tauri `externalBin`).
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

/// Where xray's lists of countries and sites are: bundled, but not in the same
/// place on each system.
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
pub fn take_bytes(port: u16) -> Option<u64> {
    let mut cmd = Command::new(xray_path().ok()?);
    cmd.args([
        "api",
        "statsquery",
        &format!("--server=127.0.0.1:{port}"),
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

fn start_with(bin: &Path, config: &Path, log: &Path) -> Result<Running, String> {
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
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start xray: {e}"))?;
    child::tie(&child);
    std::thread::sleep(Duration::from_millis(600));
    if let Ok(Some(status)) = child.try_wait() {
        let out = std::fs::read_to_string(log).unwrap_or_default();
        let last = out
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        return Err(format!("xray exited ({status}): {last}"));
    }
    Ok(Running { child })
}
