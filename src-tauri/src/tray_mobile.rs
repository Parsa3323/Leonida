//! Phones have no tray: the app is always one tap away.

use tauri::AppHandle;

pub fn create(_: &AppHandle) -> tauri::Result<()> {
    Err(tauri::Error::AssetNotFound("tray".into()))
}

pub fn exists(_: &AppHandle) -> bool {
    false
}

pub fn show(_: &AppHandle) {}

pub fn sync(_: &AppHandle) {}

pub fn say_its_running(_: &AppHandle) {}
