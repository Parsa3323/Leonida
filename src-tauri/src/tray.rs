//! The tray icon. Leonida lives here while its window is closed. The icon
//! is green while connected.

use crate::{AppState, Status, theme};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry, include_image};

// On a light or dark taskbar.
const ON_LIGHT: Image<'_> = include_image!("icons/tray-on-light.png");
const OFF_LIGHT: Image<'_> = include_image!("icons/tray-off-light.png");
const ON_DARK: Image<'_> = include_image!("icons/tray-on-dark.png");
const OFF_DARK: Image<'_> = include_image!("icons/tray-off-dark.png");
const ID: &str = "main";

/// The items that follow the connection.
struct Items {
    status: MenuItem<Wry>,
    connect: MenuItem<Wry>,
    disconnect: MenuItem<Wry>,
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str, on: bool| MenuItem::with_id(app, id, text, on, None::<&str>);
    let status = item("status", "Not connected", false)?;
    let connect = item("connect", "Connect", true)?;
    let disconnect = item("disconnect", "Disconnect", false)?;
    let test = item("test", "Test servers", true)?;
    let refresh = item("refresh", "Update subscriptions", true)?;
    let open = item("open", "Open Leonida", true)?;
    let settings = item("settings", "Settings", true)?;
    let quit = item("quit", "Quit", true)?;
    let line = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(
        app,
        &[
            &status,
            &connect,
            &disconnect,
            &line()?,
            &test,
            &refresh,
            &line()?,
            &open,
            &settings,
            &line()?,
            &quit,
        ],
    )?;
    TrayIconBuilder::with_id(ID)
        .icon(if theme::is_light(app) {
            OFF_LIGHT
        } else {
            OFF_DARK
        })
        .tooltip("Leonida")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show(app),
            "disconnect" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(status) = crate::disconnect(None, app.clone()).await {
                        let _ = app.emit("status", status);
                    }
                });
            }
            // The page does these, as if clicked there. Connecting to the
            // last server opens the window only if it needs a login.
            "connect" => {
                let _ = app.emit("tray", "connect");
            }
            "test" => {
                let _ = app.emit("tray", "test");
            }
            "refresh" => {
                let _ = app.emit("tray", "refresh");
            }
            "settings" => {
                show(app);
                let _ = app.emit("tray", "settings");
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
    app.manage(Items {
        status,
        connect,
        disconnect,
    });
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
    let state = app.state::<AppState>();
    let connected = match &*state.status.lock().unwrap() {
        Status::Connected { profile_id, .. } => Some(profile_id.clone()),
        Status::Disconnected => None,
    };
    let on = connected.is_some();
    let name = connected.and_then(|id| {
        let d = state.data.lock().unwrap();
        d.profiles
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.clone())
    });
    let _ = tray.set_icon(Some(match (on, theme::is_light(app)) {
        (true, true) => ON_LIGHT,
        (true, false) => ON_DARK,
        (false, true) => OFF_LIGHT,
        (false, false) => OFF_DARK,
    }));
    let _ = tray.set_tooltip(Some(if on { "Leonida: connected" } else { "Leonida" }));
    if let Some(items) = app.try_state::<Items>() {
        let _ = items.status.set_text(match (&name, on) {
            (Some(n), _) if !n.is_empty() => format!("Connected to {n}"),
            (_, true) => "Connected".into(),
            _ if crate::critical::blocks() => "Update needed".into(),
            _ if crate::barrier::up() => "Internet blocked until you connect".into(),
            _ => "Not connected".into(),
        });
        let _ = items.connect.set_enabled(!on && !crate::critical::blocks());
        let _ = items.disconnect.set_enabled(on);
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
