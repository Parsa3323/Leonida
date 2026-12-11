mod engine;
mod openvpn;
pub mod profile;
pub mod subscription;
mod sysproxy;
pub mod xray;

use profile::Profile;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use subscription::Subscription;
use tauri::ipc::Channel;
use tauri::{Manager, State};

#[derive(Debug, Clone, Serialize, Default)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Status {
    #[default]
    Disconnected,
    Connected {
        profile_id: String,
        /// Unix time in milliseconds.
        since: u128,
        /// Set when the tunnel is up but the system proxy couldn't be set.
        warning: Option<String>,
    },
}

/// What gets saved to disk between runs.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    profiles: Vec<Profile>,
    subscriptions: Vec<Subscription>,
}

#[derive(Default)]
struct AppState {
    data: Mutex<Saved>,
    status: Mutex<Status>,
    path: Mutex<Option<PathBuf>>,
    core: Mutex<Option<engine::Running>>,
    openvpn_up: Mutex<bool>,
}

impl AppState {
    fn save(&self) {
        let Some(path) = self.path.lock().unwrap().clone() else {
            return;
        };
        let json = serde_json::to_vec_pretty(&*self.data.lock().unwrap());
        if let Ok(json) = json {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = std::fs::write(&path, json) {
                eprintln!("Could not save state: {e}");
            }
        }
    }
}

#[derive(Serialize)]
struct Snapshot {
    profiles: Vec<Profile>,
    subscriptions: Vec<Subscription>,
}

#[derive(Clone, Serialize)]
struct Ping {
    id: String,
    /// Round-trip of a TCP connect in milliseconds, `None` on timeout or error.
    ms: Option<u32>,
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default()
}

fn id_gen(prefix: &'static str) -> impl FnMut() -> String {
    let base = now_ms();
    let mut n = 0u32;
    move || {
        n += 1;
        format!("{prefix}{base}-{n}")
    }
}

fn snapshot(state: &AppState) -> Snapshot {
    let d = state.data.lock().unwrap();
    Snapshot {
        profiles: d.profiles.clone(),
        subscriptions: d.subscriptions.clone(),
    }
}

#[tauri::command]
fn get_state(state: State<AppState>) -> Snapshot {
    snapshot(&state)
}

/// Import pasted text or file contents: one or many share links, a base64
/// list of them, or a single `.ovpn` config.
#[tauri::command]
fn import_text(input: String, state: State<AppState>) -> Result<Vec<Profile>, String> {
    let added = profile::parse_many(&input, id_gen("p"))?;
    state.data.lock().unwrap().profiles.extend(added.clone());
    state.save();
    Ok(added)
}

#[tauri::command]
fn remove_profile(id: String, state: State<AppState>) -> Result<(), String> {
    if let Status::Connected { profile_id, .. } = &*state.status.lock().unwrap()
        && *profile_id == id
    {
        return Err("Disconnect before removing this profile".into());
    }
    state.data.lock().unwrap().profiles.retain(|p| p.id != id);
    state.save();
    Ok(())
}

/// Fetch a subscription and replace its profiles. Adds it if `id` is new.
async fn sync_subscription(state: &AppState, id: String, url: String) -> Result<Snapshot, String> {
    let fetched = subscription::fetch(&url).await?;
    let mut profiles = profile::parse_many(&fetched.body, id_gen("s"))
        .map_err(|_| "The subscription returned no usable profiles".to_string())?;
    for p in &mut profiles {
        p.subscription_id = Some(id.clone());
    }
    {
        let connected = match &*state.status.lock().unwrap() {
            Status::Connected { profile_id, .. } => Some(profile_id.clone()),
            Status::Disconnected => None,
        };
        let mut d = state.data.lock().unwrap();
        // Keep the profile you're connected through, so the UI doesn't lose it.
        d.profiles.retain(|p| {
            p.subscription_id.as_deref() != Some(&id) || Some(&p.id) == connected.as_ref()
        });
        d.profiles.extend(profiles);
        let u = fetched.usage;
        let existing = d.subscriptions.iter().position(|s| s.id == id);
        let name = existing
            .map(|i| d.subscriptions[i].name.clone())
            .or(fetched.title)
            .unwrap_or_else(|| subscription::name_from_url(&url));
        let sub = Subscription {
            id: id.clone(),
            name,
            url,
            upload: u.upload,
            download: u.download,
            total: u.total,
            expire: u.expire,
            updated_at: now_ms(),
        };
        match existing {
            Some(i) => d.subscriptions[i] = sub,
            None => d.subscriptions.push(sub),
        }
    }
    state.save();
    Ok(snapshot(state))
}

#[tauri::command]
async fn add_subscription(url: String, state: State<'_, AppState>) -> Result<Snapshot, String> {
    let url = url.trim().to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Subscription link must start with http:// or https://".into());
    }
    sync_subscription(&state, format!("sub{}", now_ms()), url).await
}

#[tauri::command]
async fn refresh_subscription(id: String, state: State<'_, AppState>) -> Result<Snapshot, String> {
    let url = state
        .data
        .lock()
        .unwrap()
        .subscriptions
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.url.clone())
        .ok_or("Subscription not found")?;
    sync_subscription(&state, id, url).await
}

#[tauri::command]
fn remove_subscription(id: String, state: State<AppState>) -> Result<Snapshot, String> {
    {
        let mut d = state.data.lock().unwrap();
        if let Status::Connected { profile_id, .. } = &*state.status.lock().unwrap()
            && d.profiles
                .iter()
                .any(|p| &p.id == profile_id && p.subscription_id.as_deref() == Some(&id))
        {
            return Err("Disconnect before removing this subscription".into());
        }
        d.subscriptions.retain(|s| s.id != id);
        d.profiles
            .retain(|p| p.subscription_id.as_deref() != Some(&id));
    }
    state.save();
    Ok(snapshot(&state))
}

/// Measure TCP connect time to every profile's server, all at once. Sends
/// each result as soon as it's in.
#[tauri::command]
async fn ping_all(on_ping: Channel<Ping>, state: State<'_, AppState>) -> Result<(), String> {
    let targets: Vec<(String, Option<String>, Option<u16>)> = state
        .data
        .lock()
        .unwrap()
        .profiles
        .iter()
        .map(|p| (p.id.clone(), p.host.clone(), p.port))
        .collect();
    let mut set = tokio::task::JoinSet::new();
    for (id, host, port) in targets {
        set.spawn(async move {
            let ms = match (host, port) {
                (Some(h), Some(p)) => {
                    let start = Instant::now();
                    let conn = tokio::net::TcpStream::connect((h.as_str(), p));
                    match tokio::time::timeout(Duration::from_secs(3), conn).await {
                        Ok(Ok(_)) => Some(start.elapsed().as_millis().min(u32::MAX as u128) as u32),
                        _ => None,
                    }
                }
                _ => None,
            };
            Ping { id, ms }
        });
    }
    while let Some(r) = set.join_next().await {
        if let Ok(p) = r {
            let _ = on_ping.send(p);
        }
    }
    Ok(())
}

/// Stop the core and restore the system proxy.
fn shutdown(state: &AppState) {
    if let Some(running) = state.core.lock().unwrap().take() {
        let _ = sysproxy::disable();
        running.stop();
    }
    if std::mem::take(&mut *state.openvpn_up.lock().unwrap()) {
        openvpn::stop();
    }
    *state.status.lock().unwrap() = Status::Disconnected;
}

#[tauri::command]
async fn connect(id: String, state: State<'_, AppState>) -> Result<Status, String> {
    let profile = state
        .data
        .lock()
        .unwrap()
        .profiles
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or("Profile not found")?;
    let dir = state
        .path
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .ok_or("App data folder is unavailable")?;
    shutdown(&state);

    if profile.kind == profile::Kind::Openvpn {
        openvpn::check_safe(&profile.raw)?;
        let needs_login = profile.raw.lines().any(|l| {
            let mut w = l.split_whitespace();
            w.next() == Some("auth-user-pass") && w.next().is_none()
        });
        if needs_login {
            return Err(
                "This OpenVPN profile needs a username and password, which isn't supported yet"
                    .into(),
            );
        }
        let raw = profile.raw.clone();
        tauri::async_runtime::spawn_blocking(move || {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let config_path = dir.join("profile.ovpn");
            std::fs::write(&config_path, raw).map_err(|e| e.to_string())?;
            openvpn::start(&config_path, &dir.join("openvpn.log"))
        })
        .await
        .map_err(|e| e.to_string())??;
        *state.openvpn_up.lock().unwrap() = true;
        let status = Status::Connected {
            profile_id: id,
            since: now_ms(),
            warning: None,
        };
        *state.status.lock().unwrap() = status.clone();
        return Ok(status);
    }

    let config = xray::config(&profile.raw)?;

    let (running, warning) = tauri::async_runtime::spawn_blocking(move || {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let config_path = dir.join("xray.json");
        std::fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap())
            .map_err(|e| e.to_string())?;
        let running = engine::start(&config_path, &dir.join("xray.log"))?;
        let warning = sysproxy::enable(xray::HTTP_PORT, xray::SOCKS_PORT).err();
        Ok::<_, String>((running, warning))
    })
    .await
    .map_err(|e| e.to_string())??;

    *state.core.lock().unwrap() = Some(running);
    let status = Status::Connected {
        profile_id: id,
        since: now_ms(),
        warning,
    };
    *state.status.lock().unwrap() = status.clone();
    Ok(status)
}

#[tauri::command]
async fn disconnect(state: State<'_, AppState>) -> Result<Status, String> {
    let running = state.core.lock().unwrap().take();
    let ovpn = std::mem::take(&mut *state.openvpn_up.lock().unwrap());
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(r) = running {
            let _ = sysproxy::disable();
            r.stop();
        }
        if ovpn {
            openvpn::stop();
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    *state.status.lock().unwrap() = Status::Disconnected;
    Ok(Status::Disconnected)
}

#[tauri::command]
fn status(state: State<AppState>) -> Status {
    state.status.lock().unwrap().clone()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // ring rather than aws-lc-rs: aws-lc-rs needs CMake and NASM to build on Windows.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(AppState::default())
        .setup(|app| {
            let state = app.state::<AppState>();
            if let Ok(dir) = app.path().app_data_dir() {
                let path = dir.join("state.json");
                if let Ok(bytes) = std::fs::read(&path)
                    && let Ok(saved) = serde_json::from_slice::<Saved>(&bytes)
                {
                    *state.data.lock().unwrap() = saved;
                }
                *state.path.lock().unwrap() = Some(path);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            import_text,
            remove_profile,
            add_subscription,
            refresh_subscription,
            remove_subscription,
            ping_all,
            connect,
            disconnect,
            status
        ])
        .build(tauri::generate_context!())
        .expect("error while building Leonida")
        .run(|app, event| {
            // Never leave the system proxy pointing at a dead port.
            if let tauri::RunEvent::Exit = event {
                shutdown(&app.state::<AppState>());
            }
        });
}
