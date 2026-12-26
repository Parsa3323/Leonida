#![cfg_attr(not(windows), allow(dead_code, unused_imports))]
//! Keeps Leonida's icons readable in light and dark mode.

use crate::{openvpn, tray};
use std::path::Path;
use std::time::Duration;
use tauri::image::Image;
use tauri::{AppHandle, Manager, include_image};

const FOR_LIGHT: Image<'_> = include_image!("icons/app-for-light.png");
const FOR_DARK: Image<'_> = include_image!("icons/app-for-dark.png");
/// Next to the program. The icon inside it is the one for dark mode.
const LIGHT_ICO: &str = "icon-light.ico";

/// Whether the taskbar and Start menu are light.
pub fn is_light(app: &AppHandle) -> bool {
    #[cfg(windows)]
    {
        let _ = app;
        winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme"))
            .is_ok_and(|v| v == 1)
    }
    #[cfg(not(windows))]
    {
        app.get_webview_window("main")
            .is_some_and(|w| matches!(w.theme(), Ok(tauri::Theme::Light)))
    }
}

/// Switch the icons whenever the system theme changes.
pub fn watch(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut last = None;
        loop {
            let light = is_light(&app);
            if last != Some(light) {
                last = Some(light);
                tray::sync(&app);
                // macOS and Linux take the icon from the app bundle.
                #[cfg(windows)]
                {
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.set_icon(if light { FOR_LIGHT } else { FOR_DARK });
                    }
                    if !cfg!(debug_assertions) {
                        update_shortcuts(&app, light);
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

#[cfg(windows)]
/// The Start menu and desktop show the shortcut's icon, not the window's.
fn update_shortcuts(app: &AppHandle, light: bool) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let ico = exe.with_file_name(LIGHT_ICO);
    if !ico.exists() {
        return;
    }
    let menu = app.path().data_dir().map(|d| {
        d.join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
    });
    for dir in [menu, app.path().desktop_dir()].into_iter().flatten() {
        let shortcut = dir.join("Leonida.lnk");
        if std::fs::read(&shortcut).is_ok_and(|lnk| mentions(&lnk, LIGHT_ICO) != light) {
            set_icon(&shortcut, &exe, if light { &ico } else { &exe });
        }
    }
}

#[cfg(windows)]
/// Whether a shortcut file has this text in it, as UTF-16.
fn mentions(lnk: &[u8], text: &str) -> bool {
    let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    lnk.windows(wide.len()).any(|w| w == wide)
}

#[cfg(windows)]
fn set_icon(shortcut: &Path, exe: &Path, icon: &Path) {
    // Only Leonida's own shortcut.
    let script = "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:LEONIDA_LNK); \
        if ($s.TargetPath -eq $env:LEONIDA_EXE) { $s.IconLocation = \"$env:LEONIDA_ICON,0\"; $s.Save() }";
    let _ = openvpn::powershell(script)
        .env("LEONIDA_LNK", shortcut)
        .env("LEONIDA_EXE", exe)
        .env("LEONIDA_ICON", icon)
        .status();
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn finds_the_icon_in_a_shortcut() {
        let lnk: Vec<u8> = "C:\\App\\icon-light.ico"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(mentions(&lnk, LIGHT_ICO));
        assert!(!mentions(b"icon-light.ico", LIGHT_ICO));
    }

    /// Changes a copy of a real shortcut: `cargo test -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn changes_a_real_shortcut() {
        let lnk = std::path::PathBuf::from(std::env::var("LEONIDA_TEST_LNK").unwrap());
        let exe = std::path::PathBuf::from(std::env::var("LEONIDA_TEST_EXE").unwrap());
        let has = || mentions(&std::fs::read(&lnk).unwrap(), LIGHT_ICO);
        assert!(!has());
        set_icon(&lnk, &exe, &exe.with_file_name(LIGHT_ICO));
        assert!(has());
        set_icon(&lnk, &exe, &exe);
        assert!(!has());
    }
}
