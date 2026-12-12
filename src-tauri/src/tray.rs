//! The tray icon. Leonida lives here while its window is closed. The icon
//! is green while connected.

use crate::{AppState, Status, theme};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry, include_image};

// On a light or dark taskbar.
const ON_LIGHT: Image<'_> = include_image!("icons/tray-on-light.png");
const OFF_LIGHT: Image<'_> = include_image!("icons/tray-off-light.png");
const ON_DARK: Image<'_> = include_image!("icons/tray-on-dark.png");
const OFF_DARK: Image<'_> = include_image!("icons/tray-off-dark.png");
const ID: &str = "main";

struct DisconnectItem(MenuItem<Wry>);

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Leonida", true, None::<&str>)?;
    let off = MenuItem::with_id(app, "disconnect", "Disconnect", false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    TrayIconBuilder::with_id(ID)
        .icon(if theme::is_light(app) {
            OFF_LIGHT
        } else {
            OFF_DARK
        })
        .tooltip("Leonida")
        .menu(&Menu::with_items(app, &[&open, &off, &quit])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show(app),
            "disconnect" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(status) = crate::disconnect(app.clone()).await {
                        let _ = app.emit("status", status);
                    }
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                show(tray.app_handle());
            }
        })
        .build(app)?;
    app.manage(DisconnectItem(off));
    Ok(())
}

pub fn exists(app: &AppHandle) -> bool {
    app.tray_by_id(ID).is_some()
}

/// Bring the window back.
pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Match the icon to the connection.
pub fn sync(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(ID) else {
        return;
    };
    let on = !matches!(
        *app.state::<AppState>().status.lock().unwrap(),
        Status::Disconnected
    );
    let _ = tray.set_icon(Some(match (on, theme::is_light(app)) {
        (true, true) => ON_LIGHT,
        (true, false) => ON_DARK,
        (false, true) => OFF_LIGHT,
        (false, false) => OFF_DARK,
    }));
    let _ = tray.set_tooltip(Some(if on { "Leonida: connected" } else { "Leonida" }));
    if let Some(item) = app.try_state::<DisconnectItem>() {
        let _ = item.0.set_enabled(on);
    }
}

/// Tell the user Leonida is still running in the tray, the first time its
/// window goes away after each start of the computer.
pub fn say_its_running(app: &AppHandle) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use tauri_plugin_notification::NotificationExt;
    static SAID: AtomicBool = AtomicBool::new(false);
    if SAID.swap(true, Ordering::SeqCst) {
        return;
    }
    let (Some(boot), Ok(dir)) = (booted_at(), app.path().app_data_dir()) else {
        return;
    };
    let file = dir.join("notified-boot");
    let last: Option<u64> = std::fs::read_to_string(&file)
        .ok()
        .and_then(|s| s.trim().parse().ok());
    // The boot time worked out from the uptime moves by a second or two.
    if last.is_some_and(|l| l.abs_diff(boot) < 120) {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&file, boot.to_string());
    let _ = app
        .notification()
        .builder()
        .title("Leonida is still running")
        .body("It's in the tray. Click its icon to open it, or right-click to quit.")
        .show();
}

/// When the computer started, in seconds since 1970.
#[cfg(target_os = "macos")]
fn booted_at() -> Option<u64> {
    // "{ sec = 1700000000, usec = 0 } ..."
    let out = std::process::Command::new("sysctl")
        .args(["-n", "kern.boottime"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let sec = text.split("sec = ").nth(1)?.split(',').next()?;
    sec.trim().parse().ok()
}

/// When the computer started, in seconds since 1970.
#[cfg(not(target_os = "macos"))]
fn booted_at() -> Option<u64> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    #[cfg(windows)]
    let up = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() } / 1000;
    #[cfg(not(windows))]
    let up = std::fs::read_to_string("/proc/uptime")
        .ok()?
        .split('.')
        .next()?
        .parse::<u64>()
        .ok()?;
    Some(now.saturating_sub(up))
}
