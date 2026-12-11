//! The tray icon. Leonida lives here while the VPN is on and its window is
//! closed. The icon is green while connected.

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
