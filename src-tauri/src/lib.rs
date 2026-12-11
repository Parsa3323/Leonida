mod profile;

use profile::Profile;
use serde::Serialize;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::State;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Status {
    #[default]
    Disconnected,
    Connected {
        profile_id: String,
        /// Unix time in milliseconds.
        since: u128,
    },
}

#[derive(Default)]
struct AppState {
    profiles: Mutex<Vec<Profile>>,
    status: Mutex<Status>,
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default()
}

#[tauri::command]
fn list_profiles(state: State<AppState>) -> Vec<Profile> {
    state.profiles.lock().unwrap().clone()
}

#[tauri::command]
fn import_profile(input: String, state: State<AppState>) -> Result<Profile, String> {
    let profile = profile::parse(&input, format!("p{}", now_ms()))?;
    state.profiles.lock().unwrap().push(profile.clone());
    Ok(profile)
}

#[tauri::command]
fn remove_profile(id: String, state: State<AppState>) -> Result<(), String> {
    if let Status::Connected { profile_id, .. } = &*state.status.lock().unwrap()
        && *profile_id == id
    {
        return Err("Disconnect before removing this profile".into());
    }
    state.profiles.lock().unwrap().retain(|p| p.id != id);
    Ok(())
}

/// TODO: start the V2Ray (xray-core) or OpenVPN process for the profile.
/// For now this only records the state so the UI can be built against it.
#[tauri::command]
fn connect(id: String, state: State<AppState>) -> Result<Status, String> {
    if !state.profiles.lock().unwrap().iter().any(|p| p.id == id) {
        return Err("Profile not found".into());
    }
    let status = Status::Connected {
        profile_id: id,
        since: now_ms(),
    };
    *state.status.lock().unwrap() = status.clone();
    Ok(status)
}

#[tauri::command]
fn disconnect(state: State<AppState>) -> Status {
    *state.status.lock().unwrap() = Status::Disconnected;
    Status::Disconnected
}

#[tauri::command]
fn status(state: State<AppState>) -> Status {
    state.status.lock().unwrap().clone()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            list_profiles,
            import_profile,
            remove_profile,
            connect,
            disconnect,
            status
        ])
        .run(tauri::generate_context!())
        .expect("error while running Leonida");
}
