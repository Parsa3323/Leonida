//! Start with the computer, out of the way in the tray.

/// How Leonida knows it was started this way.
pub const HIDDEN: &str = "--hidden";

#[cfg(windows)]
pub fn set(on: bool) -> Result<(), String> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .map_err(|e| e.to_string())?;
    let result = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        key.set_value("Leonida", &format!("\"{}\" {HIDDEN}", exe.display()))
    } else {
        key.delete_value("Leonida")
    };
    match result {
        Err(e) if on || e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

#[cfg(unix)]
pub fn set(on: bool) -> Result<(), String> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("No home folder")?);
    let file = if cfg!(target_os = "macos") {
        home.join("Library/LaunchAgents/com.leonida.app.plist")
    } else {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map_or_else(|| home.join(".config"), std::path::PathBuf::from);
        config.join("autostart/leonida.desktop")
    };
    if !on {
        return match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    // An AppImage runs from a place that's gone after it closes.
    let exe = match std::env::var_os("APPIMAGE") {
        Some(image) => image.into(),
        None => std::env::current_exe().map_err(|e| e.to_string())?,
    };
    let exe = exe.display();
    let text = if cfg!(target_os = "macos") {
        let exe = exe.to_string().replace('&', "&amp;").replace('<', "&lt;");
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>com.leonida.app</string>
<key>ProgramArguments</key><array><string>{exe}</string><string>{HIDDEN}</string></array>
<key>RunAtLoad</key><true/>
</dict></plist>
"#
        )
    } else {
        format!("[Desktop Entry]\nType=Application\nName=Leonida\nExec=\"{exe}\" {HIDDEN}\n")
    };
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(file, text).map_err(|e| e.to_string())
}
