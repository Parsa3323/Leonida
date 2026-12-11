//! Runs xray-core as a child process.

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

pub struct Running {
    child: Child,
}

impl Running {
    pub fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Start xray with the given config file. Waits briefly so a bad config
/// fails here, with xray's own message, rather than silently.
pub fn start(config: &Path, log: &Path) -> Result<Running, String> {
    let bin = xray_path()?;
    let log_file = File::create(log).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(&bin);
    cmd.arg("run")
        .arg("-c")
        .arg(config)
        .current_dir(bin.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(log_file.try_clone().map_err(|e| e.to_string())?)
        .stderr(log_file);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start xray: {e}"))?;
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
