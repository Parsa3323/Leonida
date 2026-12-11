mod credentials;
mod engine;
mod openvpn;
pub mod profile;
pub mod subscription;
mod sysproxy;
mod theme;
mod tray;
mod updates;
pub mod xray;

use credentials::Credentials;
use profile::Profile;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use subscription::Subscription;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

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
    ovpn: Mutex<Option<openvpn::Session>>,
    /// A connect is under way.
    connecting: AtomicBool,
    /// Start in the tray, without showing the window.
    start_hidden: AtomicBool,
    /// The window has been shown.
    shown: AtomicBool,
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
    credentials::forget(&id);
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
/// With a subscription, only its profiles.
#[tauri::command]
async fn ping_all(
    on_ping: Channel<Ping>,
    subscription: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let targets: Vec<(String, Option<String>, Option<u16>)> = state
        .data
        .lock()
        .unwrap()
        .profiles
        .iter()
        .filter(|p| subscription.is_none() || p.subscription_id == subscription)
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
    let session = state.ovpn.lock().unwrap().take();
    if let Some(s) = session {
        s.stop();
    }
    *state.status.lock().unwrap() = Status::Disconnected;
}

/// True when an update shouldn't interrupt.
fn is_busy(state: &AppState) -> bool {
    state.connecting.load(Ordering::SeqCst)
        || !matches!(*state.status.lock().unwrap(), Status::Disconnected)
}

#[derive(Serialize)]
#[serde(untagged)]
enum ConnectError {
    /// The UI should ask for these and connect again.
    Login {
        login: bool,
        key: bool,
        username: String,
        message: Option<String>,
    },
    Other(String),
}

impl From<String> for ConnectError {
    fn from(e: String) -> Self {
        ConnectError::Other(e)
    }
}

impl From<&str> for ConnectError {
    fn from(e: &str) -> Self {
        ConnectError::Other(e.into())
    }
}

#[tauri::command]
async fn connect(
    id: String,
    credentials: Option<Credentials>,
    save: bool,
    app: AppHandle,
) -> Result<Status, ConnectError> {
    let state = app.state::<AppState>();
    state.connecting.store(true, Ordering::SeqCst);
    let result = connect_inner(id, credentials, save, &app).await;
    state.connecting.store(false, Ordering::SeqCst);
    tray::sync(&app);
    result
}

/// `given` is what the user just typed; otherwise the saved login is used.
async fn connect_openvpn(
    profile: Profile,
    given: Option<Credentials>,
    save: bool,
    dir: PathBuf,
    app: &AppHandle,
) -> Result<Status, ConnectError> {
    openvpn::check_safe(&profile.raw)?;
    let handle = app.clone();
    // All of it blocks, the password store included.
    tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<AppState>();
        let needs = openvpn::needs(&profile.raw);
        let id = profile.id;
        let typed = given.is_some();
        let creds = given.or_else(|| credentials::load(&id)).unwrap_or_default();
        let ask = |message: Option<String>| ConnectError::Login {
            // If OpenVPN wants something the profile didn't show, offer both.
            login: needs.login || !needs.key,
            key: needs.key || !needs.login,
            username: if creds.username.is_empty() {
                needs.username.clone()
            } else {
                creds.username.clone()
            },
            message,
        };
        if (needs.login && (creds.username.is_empty() || creds.password.is_empty()))
            || (needs.key && creds.key_password.is_empty())
        {
            return Err(ask(None));
        }
        let h = handle.clone();
        let session = openvpn::start(&profile.raw, &dir, creds.clone(), move || {
            let state = h.state::<AppState>();
            // Already taken when Leonida stopped it itself.
            let ended = state.ovpn.lock().unwrap().take().is_some();
            if ended {
                *state.status.lock().unwrap() = Status::Disconnected;
                let _ = h.emit("status", Status::Disconnected);
                tray::sync(&h);
            }
        })
        .map_err(|e| match e {
            openvpn::StartError::Login(m) => ask(Some(m)),
            openvpn::StartError::Other(m) => ConnectError::Other(m),
        })?;

        let mut warning = None;
        if typed && save {
            warning = credentials::save(&id, &creds)
                .err()
                .map(|e| format!("Connected, but the login couldn't be saved: {e}"));
        } else if typed {
            credentials::forget(&id);
        }
        let status = Status::Connected {
            profile_id: id,
            since: now_ms(),
            warning,
        };
        let mut slot = state.ovpn.lock().unwrap();
        if !session.is_alive() {
            return Err("OpenVPN stopped right after connecting".into());
        }
        *slot = Some(session);
        *state.status.lock().unwrap() = status.clone();
        Ok(status)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The page is drawn, so the window can appear without flashing.
#[tauri::command]
fn ready(app: AppHandle) {
    if !app.state::<AppState>().start_hidden.load(Ordering::SeqCst) {
        app.state::<AppState>().shown.store(true, Ordering::SeqCst);
        tray::show(&app);
    }
}

/// Drop the saved login for a profile.
#[tauri::command]
async fn forget_login(id: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || credentials::forget(&id)).await;
}

#[tauri::command]
fn update_state(updates: State<updates::Updates>) -> updates::View {
    updates.view()
}

/// Install the downloaded Leonida now and come back.
#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    if updates::install(&app, true)? {
        app.restart();
    }
    Ok(())
}

async fn connect_inner(
    id: String,
    credentials: Option<Credentials>,
    save: bool,
    app: &AppHandle,
) -> Result<Status, ConnectError> {
    let state = app.state::<AppState>();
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
        return connect_openvpn(profile, credentials, save, dir, app).await;
    }

    let config = xray::config(&profile.raw)?;

    let (running, warning) = tauri::async_runtime::spawn_blocking(move || {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let config_path = dir.join("xray.json");
        std::fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap())
            .map_err(|e| e.to_string())?;
        let running = engine::start(&config_path, &dir.join("xray.log"), &dir)?;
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
async fn disconnect(app: AppHandle) -> Result<Status, String> {
    let state = app.state::<AppState>();
    let running = state.core.lock().unwrap().take();
    let ovpn = state.ovpn.lock().unwrap().take();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(r) = running {
            let _ = sysproxy::disable();
            r.stop();
        }
        if let Some(s) = ovpn {
            s.stop();
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    *state.status.lock().unwrap() = Status::Disconnected;
    tray::sync(&app);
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

    let mut builder = tauri::Builder::default();
    // Opening Leonida again brings back the running one. Not in development,
    // so it can run next to an installed Leonida. Has to be the first plugin.
    if !cfg!(debug_assertions) {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show(app);
        }));
    }
    builder
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::default())
        .manage(updates::Updates::default())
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
                std::thread::spawn(move || openvpn::install_on_start(&dir));
            }
            if let Err(e) = tray::create(app.handle()) {
                eprintln!("No tray icon: {e}");
            } else if updates::updated_quietly(app.handle()) {
                state.start_hidden.store(true, Ordering::SeqCst);
            }
            // In case the page never says it's ready.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(5));
                let hidden = handle
                    .get_webview_window("main")
                    .is_some_and(|w| !w.is_visible().unwrap_or(true));
                if hidden && !handle.state::<AppState>().shown.load(Ordering::SeqCst) {
                    ready(handle);
                }
            });
            theme::watch(app.handle());
            updates::spawn(app.handle());
            Ok(())
        })
        // While the VPN is on, closing the window keeps it running in the tray.
        .on_window_event(|window, event| {
            let app = window.app_handle();
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && is_busy(&app.state::<AppState>())
                && tray::exists(app)
            {
                api.prevent_close();
                let _ = window.hide();
            }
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
            forget_login,
            ready,
            update_state,
            install_update,
            disconnect,
            status
        ])
        .build(tauri::generate_context!())
        .expect("error while building Leonida")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                tray::show(app);
            }
            // Never leave the system proxy pointing at a dead port.
            if let tauri::RunEvent::Exit = event {
                shutdown(&app.state::<AppState>());
                // Nobody's using it now, so it's a good time to update.
                if let Err(e) = updates::install(app, false) {
                    eprintln!("Update: {e}");
                }
            }
        });
}
