#![cfg_attr(
    mobile,
    allow(
        dead_code,
        clippy::default_constructed_unit_structs,
        clippy::needless_borrows_for_generic_args
    )
)]
mod apps;
mod autostart;
#[cfg_attr(mobile, allow(dead_code))]
mod barrier;
mod child;
mod credentials;
mod critical;
mod delta;
mod early;
mod engine;
#[path = "../../panel/src/flow.rs"]
#[allow(dead_code)]
mod flow;
#[cfg(desktop)]
mod guard;
#[cfg(any(target_os = "android", test))]
mod inside;
mod leo;
mod lesson;
mod live;
#[cfg(mobile)]
mod mobile;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod names;
mod nearby;
mod notice;
mod openvpn;
mod pairing;
mod panel;
mod place;
pub mod profile;
#[cfg(target_os = "android")]
mod quick;
mod ranges;
mod rank;
#[cfg(target_os = "android")]
mod relay;
mod safety;
mod settings;
mod smart;
pub mod subscription;
#[cfg(any(windows, test))]
mod swap;
mod sysproxy;
mod theme;
mod through;
#[cfg(desktop)]
mod tray;
#[cfg(mobile)]
#[path = "tray_mobile.rs"]
mod tray;
mod tunnel;
#[cfg(desktop)]
mod updates;
#[cfg(mobile)]
#[path = "updates_mobile.rs"]
mod updates;
mod usage;
mod vault;
mod ways;
mod whole;
mod wireguard;
pub mod xray;

use credentials::Credentials;
use profile::Profile;
use serde::{Deserialize, Serialize};
use settings::{Mode, OnClose, Settings};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use subscription::Subscription;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

/// Which certificates sites are checked against. The system's own, except
/// on phones, whose system store the Rust side can't reach: there it's the
/// same list browsers start from.
pub fn trusting(b: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    // Leads nowhere. What starts a request is refused already, and this is
    // for whatever that misses. Only the updater doesn't come through here.
    if critical::quarantined()
        && let Ok(nowhere) = reqwest::Proxy::all("http://127.0.0.1:9")
    {
        return certificates(b.proxy(nowhere));
    }
    certificates(b)
}

pub fn certificates(b: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    #[cfg(mobile)]
    {
        static ROOTS: std::sync::OnceLock<Vec<reqwest::Certificate>> = std::sync::OnceLock::new();
        let roots = ROOTS.get_or_init(|| {
            webpki_root_certs::TLS_SERVER_ROOT_CERTS
                .iter()
                .filter_map(|c| reqwest::Certificate::from_der(c.as_ref()).ok())
                .collect()
        });
        return b.tls_certs_only(roots.clone());
    }
    #[allow(unreachable_code)]
    b
}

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
        /// All of this computer's traffic passes xray.
        tunnel: bool,
        /// The server a smart server picked, by name.
        via: Option<String>,
    },
}

/// What gets saved to disk between runs.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    profiles: Vec<Profile>,
    subscriptions: Vec<Subscription>,
    #[serde(default)]
    settings: Settings,
    /// This device and the devices paired with it.
    #[serde(default)]
    pairing: pairing::Pairing,
    /// The port the system proxy points at while Leonida has it on, so a PC
    /// that shuts off while connected gets its internet back on the next start.
    #[serde(default)]
    proxy_port: Option<u16>,
}

/// The xray behind a connection.
enum Core {
    /// Run by Leonida itself.
    Proxy {
        running: engine::Running,
        /// The system proxy points at it.
        system_proxy: bool,
    },
    /// Run by the helper.
    Tunnel,
}

#[derive(Default)]
struct AppState {
    data: Mutex<Saved>,
    status: Mutex<Status>,
    /// The server in use when a smart server picked it.
    via: Mutex<Option<Profile>>,
    path: Mutex<Option<PathBuf>>,
    core: Mutex<Option<Core>>,
    helper: Mutex<Option<tunnel::Helper>>,
    ovpn: Mutex<Option<openvpn::Session>>,
    /// A connect is under way.
    connecting: AtomicBool,
    /// Start in the tray, without showing the window.
    start_hidden: AtomicBool,
    /// An installer is about to replace Leonida.
    replacing: AtomicBool,
    /// The window has been shown.
    shown: AtomicBool,
    /// A `leonida://login` link that opened Leonida, for the page to read.
    link: Mutex<Option<String>>,
    /// Where xray tells how many bytes went through the server.
    stats: Mutex<Option<String>>,
    /// xray's HTTP proxy for this device, on localhost.
    http_port: Mutex<Option<u16>>,
    /// For `safety` and chosen ranges: a way in that always goes through the
    /// server, and one that never does.
    check_ports: Mutex<Option<(u16, u16)>>,
    /// For changing the connection in use. Taken before any other lock.
    live: Mutex<Option<live::Live>>,
    /// Bytes used on each panel account's servers that the panel hasn't
    /// heard of yet, by account and server.
    pending: Mutex<std::collections::HashMap<(String, i64), u64>>,
    /// The port paired devices reach this one's connection at, while they can.
    sharing: Mutex<Option<u16>>,
    /// xray for paired devices while OpenVPN sets the routes itself.
    #[cfg(desktop)]
    share_core: Mutex<Option<engine::Running>>,
    /// The helper runs a tunnel that leads into the proxy, see `live`.
    #[cfg(desktop)]
    beside: AtomicBool,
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
            if let Err(e) = write_safely(&path, &json) {
                eprintln!("Could not save state: {e}");
            }
        }
    }
}

/// Writes a file so that a PC shutting off halfway never leaves it cut
/// short: the new one is written beside it, and the old one is kept as .bak
/// until the new one is in place.
fn write_safely(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("json.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    if path.exists() {
        let _ = std::fs::copy(path, path.with_extension("json.bak"));
    }
    std::fs::rename(&tmp, path)
}

/// The saved state: the file, or the copy kept beside it if a PC that shut
/// off left the file broken.
fn read_saved(path: &std::path::Path) -> Option<Saved> {
    [
        path.to_path_buf(),
        path.with_extension("json.bak"),
        path.with_extension("json.tmp"),
    ]
    .iter()
    .find_map(|p| serde_json::from_slice(&std::fs::read(p).ok()?).ok())
    .map(|mut saved: Saved| {
        saved.settings.raise_mtu();
        saved
    })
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

fn settings_of(app: &AppHandle) -> Settings {
    app.state::<AppState>()
        .data
        .lock()
        .unwrap()
        .settings
        .clone()
}

#[tauri::command]
fn get_state(state: State<AppState>) -> Snapshot {
    snapshot(&state)
}

/// Import pasted text or file contents: one or many share links, a base64
/// list of them, or a single `.ovpn` config.
#[tauri::command]
fn import_text(
    input: String,
    name: Option<String>,
    state: State<AppState>,
) -> Result<Vec<Profile>, String> {
    let mut added = profile::parse_many(&input, id_gen("p"))?;
    // A WireGuard or OpenVPN file rarely names itself; its file's name does.
    // Some apps hand over a file with only a number for a name.
    let name = name.filter(|n| n.chars().any(char::is_alphabetic));
    if let ([p], Some(name)) = (added.as_mut_slice(), name)
        && match p.protocol.as_str() {
            "wireguard" => wireguard::parse_link(&p.raw).is_ok_and(|w| w.name.is_none()),
            "openvpn" => profile::openvpn_name(&p.raw).is_none(),
            _ => false,
        }
    {
        p.name = name.trim().to_string();
    }
    state.data.lock().unwrap().profiles.extend(added.clone());
    state.save();
    Ok(added)
}

/// Makes a proxy chain of these servers, first to last. It keeps their links
/// as they are now.
#[tauri::command]
fn add_chain(ids: Vec<String>, name: String, state: State<AppState>) -> Result<Profile, String> {
    let mut chain = {
        let d = state.data.lock().unwrap();
        let of: Vec<&Profile> = ids
            .iter()
            .filter_map(|id| d.profiles.iter().find(|p| p.id == *id))
            .collect();
        if of.len() != ids.len() || of.iter().any(|p| p.smart.is_some()) {
            return Err("One of these servers isn't in Leonida anymore".into());
        }
        let links: Vec<String> = of.iter().map(|p| p.raw.trim().to_string()).collect();
        ways::chain::check(&links)?;
        let mut chain = profile::parse(&ways::chain::to_link(&links), id_gen("p")())?;
        // Its link has theirs in it.
        chain.panel_no_share = of.iter().any(|p| p.panel_no_share);
        chain
    };
    if !name.trim().is_empty() {
        chain.name = name.trim().into();
    }
    let fragment =
        percent_encoding::utf8_percent_encode(&chain.name, percent_encoding::NON_ALPHANUMERIC);
    chain.raw = format!("{}#{fragment}", chain.raw);
    state.data.lock().unwrap().profiles.push(chain.clone());
    state.save();
    Ok(chain)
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

/// What a subscription or a panel account holds right now.
struct Latest {
    profiles: Vec<Profile>,
    /// OpenVPN logins a panel set, by the profile's raw config.
    logins: Vec<(String, Credentials)>,
    usage: subscription::Usage,
    title: Option<String>,
    /// Why a panel gives no servers right now.
    blocked: Option<String>,
    /// The panel may have a question for this account.
    watch: bool,
    about: subscription::About,
}

/// What Leonida calls itself at subscriptions, and this device's key.
fn asks_as(state: &AppState) -> (String, String) {
    let d = state.data.lock().unwrap();
    (d.settings.user_agent.clone(), d.pairing.key.clone())
}

async fn fetch_subscription(state: &AppState, url: &str) -> Result<Latest, String> {
    let (user_agent, key) = asks_as(state);
    let fetched = subscription::fetch(url, user_agent.trim(), &key).await?;
    let profiles = profile::parse_many(&fetched.body, id_gen("s"))
        .map_err(|_| "The subscription returned no usable profiles".to_string())?;
    Ok(Latest {
        profiles,
        logins: Vec::new(),
        usage: fetched.usage,
        title: fetched.title,
        blocked: None,
        watch: false,
        about: fetched.about,
    })
}

/// The profiles a panel's server stands for: one, or every server in a
/// subscription link, like one Marzban makes for each user.
async fn panel_profiles(
    s: panel::Server,
    (user_agent, key): (&str, &str),
    mut next: impl FnMut() -> String,
    logins: &mut Vec<(String, Credentials)>,
) -> Result<Vec<Profile>, String> {
    // Every server in it shows, and counts toward this panel server.
    if subscription::is_link(&s.config) {
        let fetched = subscription::fetch(s.config.trim(), user_agent.trim(), key)
            .await
            .map_err(|e| format!("{}: {e}", s.name))?;
        let mut found = profile::parse_many(&fetched.body, next).unwrap_or_default();
        for p in &mut found {
            p.panel_server = s.id;
            p.panel_updates = s.updates;
            p.panel_no_share = !s.share;
            p.panel_icon = s.icon.clone();
        }
        return Ok(found);
    }
    let Ok(mut p) = profile::parse(&s.config, next()) else {
        return Ok(Vec::new());
    };
    p.name = s.name;
    p.panel_server = s.id;
    p.panel_updates = s.updates;
    p.panel_no_share = !s.share;
    p.panel_icon = s.icon;
    if let Some(login) = s.login {
        logins.push((p.raw.clone(), login));
    }
    Ok(vec![p])
}

async fn fetch_panel(state: &AppState, id: &str, address: &str) -> Result<Latest, String> {
    let token = panel::token(id).ok_or("Sign in to this panel again")?;
    let account = panel::account(address, &token).await.map_err(|e| match e {
        panel::Failed::SignIn(why) => format!("{why}. Sign in to this panel again"),
        panel::Failed::Other(why) => why,
    })?;
    let (user_agent, key) = asks_as(state);
    let mut next = id_gen("s");
    let mut logins = Vec::new();
    let mut profiles: Vec<Profile> = Vec::new();
    let mut failed = None;
    for s in account.servers {
        match panel_profiles(s, (&user_agent, &key), &mut next, &mut logins).await {
            Ok(found) => profiles.extend(found),
            Err(e) => failed = Some(e),
        }
    }
    for given in account.smart {
        let read = serde_json::from_value::<panel::SmartServer>(given.clone());
        let Some(s) = read.ok().filter(|s| s.flow.known()) else {
            // It shows, and says to update when someone connects to it.
            let text = |key: &str| given[key].as_str().map(str::to_string);
            profiles.push(Profile {
                id: next(),
                name: text("name").unwrap_or_else(|| "New server".into()),
                kind: profile::Kind::V2ray,
                protocol: NEWER.into(),
                host: None,
                port: None,
                subscription_id: None,
                raw: format!("smart://{}", given["id"]),
                panel_server: None,
                panel_updates: false,
                panel_icon: text("icon"),
                panel_no_share: true,
                paired_device: None,
                smart: None,
            });
            continue;
        };
        let mut members = Vec::new();
        for m in s.servers {
            match panel_profiles(m, (&user_agent, &key), &mut next, &mut logins).await {
                Ok(found) => members.extend(found),
                Err(e) => failed = Some(e),
            }
        }
        // The same each time, as an OpenVPN login is saved under it.
        let mut seen = std::collections::HashMap::new();
        for m in &mut members {
            let server = m.panel_server.unwrap_or_default();
            let n = seen.entry(server).or_insert(0);
            m.id = format!("{id}-{server}-{n}");
            m.subscription_id = Some(id.to_string());
            *n += 1;
        }
        profiles.push(Profile {
            id: next(),
            name: s.name,
            kind: profile::Kind::V2ray,
            protocol: "smart".into(),
            host: None,
            port: None,
            subscription_id: None,
            raw: format!("smart://{}", s.id),
            panel_server: None,
            panel_updates: s.updates,
            panel_icon: s.icon,
            panel_no_share: !s.share,
            paired_device: None,
            smart: Some(Box::new(smart::Smart {
                flow: s.flow,
                members,
            })),
        });
    }
    // Keep the last list rather than empty it when a subscription is down.
    if let (true, Some(why)) = (profiles.is_empty(), failed) {
        return Err(why);
    }
    Ok(Latest {
        profiles,
        logins,
        usage: subscription::Usage {
            expire: account.expire,
            download: account.used,
            total: account.limit,
            ..Default::default()
        },
        title: Some(account.name),
        blocked: account.blocked,
        watch: account.watch,
        about: Default::default(),
    })
}

/// Gives the servers of a new list the ids they had. Some providers change
/// their links each time, so what has no exact match goes by its name and
/// protocol. Not OpenVPN, as a login is saved for the id.
fn keep_ids(mut old: Vec<&Profile>, new: &mut [Profile]) {
    let mut left = Vec::new();
    for p in new {
        match old.iter().position(|o| o.raw == p.raw) {
            Some(i) => p.id.clone_from(&old.remove(i).id),
            None => left.push(p),
        }
    }
    for p in left {
        let same = |o: &&Profile| {
            o.kind != profile::Kind::Openvpn
                && o.kind == p.kind
                && o.protocol == p.protocol
                && o.name == p.name
        };
        if let Some(i) = old.iter().position(same) {
            p.id.clone_from(&old.remove(i).id);
        }
    }
}

/// Fetch a subscription or panel account and replace its profiles. Adds it
/// if `id` is new.
async fn sync_subscription(
    state: &AppState,
    id: String,
    url: String,
    panel_user: Option<String>,
) -> Result<Snapshot, String> {
    let fetched = match &panel_user {
        Some(_) => fetch_panel(state, &id, &url).await?,
        None => fetch_subscription(state, &url).await?,
    };
    let mut profiles = fetched.profiles;
    for p in &mut profiles {
        p.subscription_id = Some(id.clone());
    }
    let mut logins = Vec::new();
    {
        let connected = match &*state.status.lock().unwrap() {
            Status::Connected { profile_id, .. } => Some(profile_id.clone()),
            Status::Disconnected => None,
        };
        let mut d = state.data.lock().unwrap();
        // The same server keeps its id, so it stays selected.
        let old = d
            .profiles
            .iter()
            .filter(|p| p.subscription_id.as_deref() == Some(&id));
        keep_ids(old.collect(), &mut profiles);
        // The servers a config picks from are known by the one they're in.
        if panel_user.is_none() {
            for p in &mut profiles {
                let Some(smart) = &mut p.smart else { continue };
                for (n, m) in smart.members.iter_mut().enumerate() {
                    m.id = format!("{}-{n}", p.id);
                    m.subscription_id = Some(id.clone());
                }
            }
        }
        // Keep the profile you're connected through, so the UI doesn't lose it.
        d.profiles.retain(|p| {
            p.subscription_id.as_deref() != Some(&id)
                || (Some(&p.id) == connected.as_ref() && !profiles.iter().any(|n| n.id == p.id))
        });
        let inside = profiles
            .iter()
            .filter_map(|p| p.smart.as_ref())
            .flat_map(|s| &s.members);
        for p in profiles.iter().chain(inside) {
            if let Some((_, c)) = fetched.logins.iter().find(|(raw, _)| *raw == p.raw) {
                logins.push((p.id.clone(), c.clone()));
            }
        }
        d.profiles.extend(profiles);
        let u = fetched.usage;
        let existing = d.subscriptions.iter().position(|s| s.id == id);
        // A panel's owner names it; a subscription keeps the name it got first.
        let name = (if panel_user.is_some() { None } else { existing })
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
            panel: panel_user,
            blocked: fetched.blocked,
            watch: fetched.watch,
            about: fetched.about,
        };
        match existing {
            Some(i) => d.subscriptions[i] = sub,
            None => d.subscriptions.push(sub),
        }
    }
    state.save();
    // Kept with the other logins, in the system's password store.
    if !logins.is_empty() {
        let _ = tauri::async_runtime::spawn_blocking(move || {
            for (id, c) in logins {
                if credentials::load(&id).is_none_or(|old| {
                    (old.username, old.password, old.key_password)
                        != (
                            c.username.clone(),
                            c.password.clone(),
                            c.key_password.clone(),
                        )
                }) {
                    let _ = credentials::save(&id, &c);
                }
            }
        })
        .await;
    }
    Ok(snapshot(state))
}

#[tauri::command]
async fn add_subscription(url: String, state: State<'_, AppState>) -> Result<Snapshot, String> {
    let url = url.trim().to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Subscription link must start with http:// or https://".into());
    }
    sync_subscription(&state, format!("sub{}", now_ms()), url, None).await
}

/// Sign in to a Leonida Panel. With `id`, signs that account in again.
/// Changes the password of a panel account you're signed in to.
#[tauri::command]
async fn panel_password(
    id: String,
    current: String,
    password: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if password.chars().count() < 8 {
        return Err("The new password needs at least 8 characters".into());
    }
    let address = {
        let d = state.data.lock().unwrap();
        d.subscriptions
            .iter()
            .find(|s| s.id == id && s.panel.is_some())
            .map(|s| s.url.clone())
            .ok_or("That panel account is gone")?
    };
    let token = panel::token(&id).ok_or("Sign in to this panel again")?;
    panel::change_password(&address, &token, &current, &password).await
}

#[tauri::command]
async fn panel_login(
    address: String,
    username: String,
    password: String,
    id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Snapshot, String> {
    let address = panel::address(&address)?;
    let username = username.trim().to_string();
    if username.is_empty() || password.is_empty() {
        return Err("Enter your username and password".into());
    }
    let id = id.unwrap_or_else(|| format!("panel{}", now_ms()));
    {
        // One account per panel and username.
        let d = state.data.lock().unwrap();
        if d.subscriptions.iter().any(|s| {
            s.id != id
                && s.url == address
                && s.panel
                    .as_deref()
                    .is_some_and(|u| u.eq_ignore_ascii_case(&username))
        }) {
            return Err("You're already signed in to this panel as that user".into());
        }
    }
    let token = panel::login(&address, &username, &password).await?;
    let old = panel::token(&id);
    panel::save_token(&id, &token)?;
    let synced = sync_subscription(&state, id.clone(), address.clone(), Some(username)).await;
    match (&synced, old) {
        (Err(_), Some(old)) => {
            let _ = panel::save_token(&id, &old);
        }
        (Err(_), None) => panel::forget_token(&id),
        (Ok(_), Some(old)) => panel::logout(&address, &old).await,
        (Ok(_), None) => {}
    }
    synced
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
        .map(|s| (s.url.clone(), s.panel.clone()))
        .ok_or("Subscription not found")?;
    sync_subscription(&state, id, url.0, url.1).await
}

#[tauri::command]
async fn remove_subscription(id: String, state: State<'_, AppState>) -> Result<Snapshot, String> {
    let account = {
        let mut d = state.data.lock().unwrap();
        if let Status::Connected { profile_id, .. } = &*state.status.lock().unwrap()
            && d.profiles
                .iter()
                .any(|p| &p.id == profile_id && p.subscription_id.as_deref() == Some(&id))
        {
            return Err("Disconnect before removing this subscription".into());
        }
        let account = d
            .subscriptions
            .iter()
            .find(|s| s.id == id && s.panel.is_some())
            .map(|s| s.url.clone());
        d.subscriptions.retain(|s| s.id != id);
        d.profiles
            .retain(|p| p.subscription_id.as_deref() != Some(&id));
        account
    };
    state.save();
    // Signing out of a panel ends the session there too.
    if let Some(address) = account {
        if let Some(token) = panel::token(&id) {
            panel::logout(&address, &token).await;
        }
        panel::forget_token(&id);
    }
    Ok(snapshot(&state))
}

/// All of this computer's traffic passes xray, or is about to.
fn tunneling(state: &AppState) -> bool {
    let status = state.status.lock().unwrap().clone();
    match status {
        Status::Connected { tunnel, .. } => tunnel,
        Status::Disconnected => {
            state.connecting.load(Ordering::SeqCst)
                && state.data.lock().unwrap().settings.mode != Mode::Proxy
        }
    }
}

/// Measure TCP connect time to every profile's server, all at once. Sends
/// each result as soon as it's in.
/// With a subscription, only its profiles.
/// A haptic on phones. Computers have nothing to feel.
#[tauri::command]
fn feel(kind: String) {
    #[cfg(mobile)]
    mobile::feel(&kind);
    #[cfg(not(mobile))]
    let _ = kind;
}

#[tauri::command]
async fn ping_all(
    on_ping: Channel<Ping>,
    subscription: Option<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
    // The tunnel answers every connect by itself, so the times would be wrong.
    if tunneling(&state) {
        return Ok(());
    }
    // And here nothing would answer, which says nothing about the servers.
    #[cfg(desktop)]
    if barrier::up() {
        return Ok(());
    }
    let mut set = ping_set(&state, subscription.as_deref());
    let mut seen = Vec::new();
    while let Some(r) = set.join_next().await {
        // A tunnel came up meanwhile.
        if tunneling(&state) {
            break;
        }
        if let Ok(p) = r {
            seen.push(pinged(&p));
            let _ = on_ping.send(p);
        }
    }
    tested(&state, &seen);
    // Nobody waits for these: the list shows its times already, and sorts
    // itself again when they're in.
    tauri::async_runtime::spawn(use_later(app.clone(), seen, subscription.is_none()));
    Ok(())
}

/// [`use_them`], one after another. Every server being tested again makes the
/// ones that still wait pointless.
async fn use_later(app: AppHandle, seen: Vec<(String, rank::Seen)>, every: bool) {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    static EVERY: AtomicUsize = AtomicUsize::new(0);
    let mine = if every {
        EVERY.fetch_add(1, Ordering::SeqCst) + 1
    } else {
        EVERY.load(Ordering::SeqCst)
    };
    let _one = ONE.lock().await;
    if EVERY.load(Ordering::SeqCst) != mine {
        return;
    }
    use_them(&app, &seen).await;
    let _ = app.emit("ranked", ());
}

/// For advanced sorting: whether servers that answered let anything through.
async fn use_them(app: &AppHandle, seen: &[(String, rank::Seen)]) {
    let state: &AppState = &app.state::<AppState>();
    let Ok(dir) = data_dir(state) else { return };
    let (settings, mut servers): (_, Vec<_>) = {
        let d = state.data.lock().unwrap();
        let time = |p: &Profile| {
            seen.iter().find_map(|(id, s)| match s {
                rank::Seen::Ping(ms) if *id == p.id => Some(*ms),
                // Says nothing about one that wouldn't answer anyway.
                rank::Seen::Timeout if *id == p.id && smart::over_udp(p) => Some(u32::MAX),
                _ => None,
            })
        };
        let some = d.profiles.iter().filter(|p| through::can(p));
        let some = some.filter_map(|p| Some((time(p)?, p.clone())));
        (d.settings.clone(), some.collect())
    };
    if !settings.intelligent() || leo::best().usable(&dir).is_none() {
        return;
    }
    // The top of the list first, if there's no time for all.
    servers.sort_by_key(|(ms, _)| *ms);
    let servers: Vec<_> = servers.into_iter().map(|(_, p)| p).collect();
    if servers.is_empty() {
        return;
    }
    // The subscriptions the model is looking at, until "ranked".
    let of: std::collections::HashSet<_> = servers
        .iter()
        .filter_map(|p| p.subscription_id.as_deref())
        .collect();
    let _ = app.emit("ranking", of);
    // A tunnel that comes up would carry the tests too.
    let found = through::test(servers, &settings, &dir, || {
        state.connecting.load(Ordering::SeqCst) || tunneling(state)
    });
    let found = found.await.into_iter().map(|(id, ms)| {
        let seen = ms.map_or(rank::Seen::Useless, rank::Seen::Useful);
        (id, seen)
    });
    rank::saw(state, &found.collect::<Vec<_>>());
}

/// All of them failing is this device's connection, not the servers.
fn tested(state: &AppState, seen: &[(String, rank::Seen)]) {
    if seen.iter().any(|(_, s)| *s != rank::Seen::Timeout) {
        rank::saw(state, seen);
    }
}

fn pinged(p: &Ping) -> (String, rank::Seen) {
    let seen = p.ms.map_or(rank::Seen::Timeout, rank::Seen::Ping);
    (p.id.clone(), seen)
}

/// Starts measuring every server, or one subscription's.
fn ping_set(state: &AppState, subscription: Option<&str>) -> tokio::task::JoinSet<Ping> {
    let targets: Vec<Profile> = state
        .data
        .lock()
        .unwrap()
        .profiles
        .iter()
        // "" is the local profiles, the ones in no subscription.
        .filter(|p| match subscription {
            None => true,
            Some("") => p.subscription_id.is_none(),
            Some(_) => p.subscription_id.as_deref() == subscription,
        })
        .cloned()
        .collect();
    let wait = Duration::from_secs(state.data.lock().unwrap().settings.ping_secs.clamp(1, 30));
    let mut set = tokio::task::JoinSet::new();
    for p in targets {
        set.spawn(async move {
            let ms = match &p.smart {
                // The best of the servers it picks from.
                Some(smart) => {
                    let mut all = tokio::task::JoinSet::new();
                    for m in smart.members.clone() {
                        all.spawn(async move { ping_one(&m, wait).await });
                    }
                    all.join_all().await.into_iter().flatten().min()
                }
                None => ping_one(&p, wait).await,
            };
            Ping { id: p.id, ms }
        });
    }
    set
}

/// Where to connect to a server: its address while everything is blocked, as
/// the system can't look its name up then.
fn reach(host: &str) -> String {
    #[cfg(desktop)]
    if barrier::up()
        && let Some(ip) = barrier::known(host)
    {
        return ip.to_string();
    }
    host.to_string()
}

/// How long a server takes to answer, in milliseconds.
async fn ping_one(p: &Profile, wait: Duration) -> Option<u32> {
    // A chain's first server is the one that answers here.
    let first = ways::chain::parse(&p.raw).ok().map(|mut l| l.remove(0));
    let raw = first.as_deref().unwrap_or(&p.raw);
    // UDP, so a handshake rather than a connect.
    if wireguard::is_link(raw)
        && let Ok(mut wg) = wireguard::parse_link(raw)
    {
        wg.host = reach(&wg.host);
        return wireguard::ping(&wg, wait).await;
    }
    let (host, port) = (reach(p.host.as_deref()?), p.port?);
    let start = Instant::now();
    let conn = tokio::net::TcpStream::connect((host.as_str(), port));
    match tokio::time::timeout(wait, conn).await {
        Ok(Ok(_)) => Some(start.elapsed().as_millis().min(u32::MAX as u128) as u32),
        _ => None,
    }
}

/// An error means the tunnel may still be up. `hold` as for [`shutdown`].
fn stop_core(state: &AppState, core: Core, hold: bool) -> Result<(), String> {
    #[cfg(not(mobile))]
    let _ = hold;
    match core {
        Core::Proxy {
            running,
            system_proxy,
        } => {
            if system_proxy {
                let _ = sysproxy::disable();
                state.data.lock().unwrap().proxy_port = None;
                state.save();
            }
            // First what leads into it, which has nowhere to go without it.
            #[cfg(desktop)]
            let stopped = if state.beside.swap(false, Ordering::SeqCst) {
                stop_tunnel(state)
            } else {
                Ok(())
            };
            running.stop();
            #[cfg(desktop)]
            stopped?;
            #[cfg(mobile)]
            {
                engine::TUN_FD.store(-1, Ordering::SeqCst);
                mobile::stop(hold);
            }
        }
        Core::Tunnel => {
            // On when it was changed to browsers only while connected.
            if state.data.lock().unwrap().proxy_port.is_some() {
                let _ = sysproxy::disable();
                state.data.lock().unwrap().proxy_port = None;
                state.save();
            }
            stop_tunnel(state)?;
        }
    }
    Ok(())
}

/// Have the helper end its xray.
fn stop_tunnel(state: &AppState) -> Result<(), String> {
    let mut slot = state.helper.lock().unwrap();
    let stopped = slot.as_mut().map(|h| h.stop());
    match stopped {
        Some(Err(tunnel::Failed::Refused(e))) => {
            *slot = None;
            return Err(e);
        }
        Some(Err(tunnel::Failed::Stuck)) => {
            *slot = None;
            return Err(STILL_CLOSING.into());
        }
        Some(Err(tunnel::Failed::Gone)) => *slot = None,
        Some(Ok(())) | None => {}
    }
    Ok(())
}

const STILL_CLOSING: &str = "The last tunnel is still closing. Try again in a moment";

/// End the admin copy of Leonida, if it's running.
fn close_helper(state: &AppState) {
    let helper = state.helper.lock().unwrap().take();
    if let Some(h) = helper {
        h.close();
    }
}

/// Have the helper run xray, starting the helper first if needed. Blocks.
#[cfg_attr(mobile, allow(dead_code))]
fn start_tunnel(app: &AppHandle, config: &serde_json::Value) -> Result<(), String> {
    on_helper(app, |h| h.start(config))
}

/// Ask the admin helper for something, starting it first if needed. Blocks.
fn on_helper<T>(
    app: &AppHandle,
    ask: impl Fn(&mut tunnel::Helper) -> Result<T, tunnel::Failed>,
) -> Result<T, String> {
    const STUCK: &str = "The tunnel took too long to start";
    let state = app.state::<AppState>();
    let mut slot = state.helper.lock().unwrap();
    if let Some(h) = slot.as_mut() {
        match ask(h) {
            Ok(done) => return Ok(done),
            Err(tunnel::Failed::Refused(e)) => return Err(e),
            Err(tunnel::Failed::Gone) => *slot = None,
            Err(tunnel::Failed::Stuck) => {
                *slot = None;
                return Err(STUCK.into());
            }
        }
    }
    let handle = app.clone();
    let mut helper = tunnel::Helper::launch(move |what| {
        let state = handle.state::<AppState>();
        let ended = state
            .core
            .lock()
            .unwrap()
            .take_if(|c| matches!(c, Core::Tunnel))
            .is_some();
        // Without the one beside a proxy, apps would go around the server.
        #[cfg(desktop)]
        let ended = ended || state.beside.swap(false, Ordering::SeqCst);
        if ended {
            let why = match what {
                tunnel::Ended::Xray(why) if !why.is_empty() => format!("The tunnel stopped: {why}"),
                tunnel::Ended::Xray(_) => "The tunnel stopped on its own".into(),
                tunnel::Ended::Helper => {
                    // Make sure it's gone, and its tunnel with it.
                    drop(state.helper.lock().unwrap().take());
                    "Leonida's admin helper stopped".into()
                }
            };
            dropped(&handle, &why);
        }
    })?;
    let done = ask(&mut helper);
    if matches!(done, Ok(_) | Err(tunnel::Failed::Refused(_))) {
        *slot = Some(helper);
    }
    done.map_err(|e| match e {
        tunnel::Failed::Refused(e) => e,
        tunnel::Failed::Gone => "Leonida's tunnel didn't start".into(),
        tunnel::Failed::Stuck => STUCK.into(),
    })
}

/// Android's VPN ended without Leonida asking. `why` is empty when it was
/// the notification's Disconnect button.
#[cfg(mobile)]
pub fn vpn_ended(app: &AppHandle, why: &str) {
    let state = app.state::<AppState>();
    if matches!(*state.status.lock().unwrap(), Status::Disconnected) {
        return;
    }
    #[cfg(mobile)]
    mobile::ENDED.store(true, Ordering::SeqCst);
    if why.is_empty() {
        let _ = shutdown(&state, false);
        let _ = app.emit("status", Status::Disconnected);
    } else {
        dropped(app, why);
    }
    #[cfg(mobile)]
    mobile::ENDED.store(false, Ordering::SeqCst);
}

/// A widget or the tile connected without the app: the app takes the
/// connection as its own, so it shows and can end it.
#[cfg(target_os = "android")]
pub fn adopt_quick(app: &AppHandle, dir: &Path) {
    let state = app.state::<AppState>();
    if !matches!(*state.status.lock().unwrap(), Status::Disconnected) {
        return;
    }
    let Some(quick) = std::fs::read(dir.join("quick.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<engine::Quick>(&raw).ok())
    else {
        return;
    };
    *state.stats.lock().unwrap() = quick.stats.clone();
    // Only these say which apps it takes in, so the rest can be the saved ones.
    let mut settings = settings_of(app);
    settings.mtu = quick.mtu;
    settings.mode = match quick.mode.as_str() {
        "only" => Mode::Only,
        "except" => Mode::Except,
        _ => Mode::All,
    };
    settings.apps = quick
        .apps
        .iter()
        .map(|id| settings::App {
            id: id.clone(),
            name: String::new(),
            icon: None,
        })
        .collect();
    *state.live.lock().unwrap() = Some(live::Live {
        dir: dir.to_path_buf(),
        settings,
        name: quick.name.clone(),
        dns: quick.dns.clone(),
        openvpn: false,
    });
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let via = quick.via.and_then(|id| {
        let d = state.data.lock().unwrap();
        let smart = d.profiles.iter().find(|p| p.id == quick.profile)?;
        let members = &smart.smart.as_ref()?.members;
        members.iter().find(|m| m.id == id).cloned()
    });
    *state.via.lock().unwrap() = via.clone();
    let status = Status::Connected {
        profile_id: quick.profile,
        since,
        warning: None,
        tunnel: true,
        via: via.map(|p| p.name),
    };
    *state.status.lock().unwrap() = status.clone();
    let _ = app.emit("status", status);
    tray::sync(app);
}

/// Starts xray again on the tunnel that's open, so it reaches the server from
/// the network the phone is on now. Apps notice and connect again at once,
/// where they'd otherwise wait for answers that can't come.
#[cfg(mobile)]
pub fn renew(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.connecting.load(Ordering::SeqCst) {
        return;
    }
    let Ok(dir) = data_dir(&state) else { return };
    ways::renew();
    let mut core = state.core.lock().unwrap();
    match core.take() {
        Some(Core::Proxy {
            running,
            system_proxy,
        }) => {
            running.stop();
            match engine::start(&dir.join("xray.json"), &dir.join("xray.log"), &dir) {
                Ok(running) => {
                    *core = Some(Core::Proxy {
                        running,
                        system_proxy,
                    });
                }
                Err(_) => {
                    drop(core);
                    engine::TUN_FD.store(-1, Ordering::SeqCst);
                    mobile::stop(true);
                    dropped(app, "The connection stopped");
                }
            }
        }
        other => *core = other,
    }
}

/// The connection ended on its own: clean up what's left of it.
fn dropped(app: &AppHandle, why: &str) {
    let state = app.state::<AppState>();
    let now = state.status.lock().unwrap().clone();
    let online = online();
    if let Status::Connected { profile_id, .. } = now
        && online
    {
        rank::saw(&state, &[(profile_id, rank::Seen::Dropped)]);
    }
    lesson::LOST.store(if online { 1 } else { 3 }, Ordering::SeqCst);
    // On a phone Leonida is usually out of sight, so say so.
    #[cfg(mobile)]
    mobile::notify(
        "Disconnected",
        &format!("{why}. Open Leonida to connect again."),
    );
    let _ = shutdown(&app.state::<AppState>(), true);
    let _ = app.emit("status", Status::Disconnected);
    let _ = app.emit("dropped", why);
    tray::sync(app);
}

fn app_blocks() -> bool {
    #[cfg(desktop)]
    return barrier::up();
    #[cfg(mobile)]
    false
}

/// OpenVPN can lose its server, where xray keeps trying. Say so out loud:
/// a notification, and the window brought up with the news.
fn openvpn_dropped(app: &AppHandle) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app
        .notification()
        .builder()
        .title("OpenVPN disconnected")
        .body(if app_blocks() {
            "The internet is blocked until you connect again or unblock it in Leonida."
        } else {
            "Your connection is no longer protected. Open Leonida to connect again."
        })
        .show();
    app.state::<AppState>().shown.store(true, Ordering::SeqCst);
    tray::show(app);
    let _ = app.emit("openvpn-dropped", ());
}

/// Notice when xray ends on its own. The other ways to connect tell.
fn watch_core(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let state = app.state::<AppState>();
            let mut core = state.core.lock().unwrap();
            if let Some(Core::Proxy { running, .. }) = core.as_mut()
                && running.has_ended()
            {
                drop(core);
                dropped(&app, "The connection stopped");
            }
        }
    });
}

/// Run xray as the settings say, with `server` as its server's address.
/// Blocks. Returns a warning, and whether all traffic passes xray.
fn start_core(
    app: &AppHandle,
    dir: &Path,
    mut config: serde_json::Value,
    settings: &Settings,
    server: Option<&str>,
    profile: Option<&Profile>,
) -> Result<(Option<String>, bool), String> {
    let state = app.state::<AppState>();
    let ports = xray::free_ports(settings);
    xray::listen(&mut config, ports);
    *state.http_port.lock().unwrap() = Some(ports.1);
    let checks = (settings.checks_safety() || ranges::chosen(settings))
        .then(|| xray::check_ports(&mut config))
        .flatten();
    *state.check_ports.lock().unwrap() = checks;
    // Counted for panels with data limits.
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stats = xray::counter(dir);
    if let Some(at) = &stats {
        xray::count(&mut config, at, cfg!(desktop) && settings.live_changes);
    }
    state.stats.lock().unwrap().clone_from(&stats);
    // A phone always passes everything through Android's VPN.
    #[cfg(mobile)]
    {
        xray::tunnel(&mut config, settings, server);
        #[cfg(target_os = "android")]
        if settings.both {
            let smart = settings
                .both_smart
                .then(|| rank::mixer(data_dir(&state).ok().as_deref(), leo::best()))
                .flatten();
            let joined = ways::both::join(&mut config, smart);
            tauri::async_runtime::block_on(joined)?;
        }
        let defaults = Settings::default().dns;
        let dns = if settings.dns.is_empty() {
            &defaults
        } else {
            &settings.dns
        };
        let name = profile.map(|p| p.name.clone()).unwrap_or_default();
        let dns: Vec<String> = dns.iter().map(ToString::to_string).collect();
        let mode = match settings.mode {
            Mode::Only => "only",
            Mode::Except => "except",
            _ => "all",
        };
        let apps: Vec<String> = settings.apps.iter().map(|a| a.id.clone()).collect();
        if mode == "only" && apps.is_empty() {
            return Err("Pick at least one app in Settings".into());
        }
        let fd = mobile::start(
            &name,
            settings.mtu,
            &dns,
            mode,
            &apps,
            settings.live_changes,
        )?;
        engine::TUN_FD.store(fd, Ordering::SeqCst);
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let config_path = dir.join("xray.json");
        std::fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap())
            .map_err(|e| e.to_string())?;
        let running = engine::start(&config_path, &dir.join("xray.log"), dir)
            .inspect_err(|_| mobile::stop(true))?;
        // Saved for the widgets and the tile, which connect without the app.
        #[cfg(target_os = "android")]
        {
            let quick = engine::Quick {
                profile: profile.map(|p| p.id.clone()).unwrap_or_default(),
                via: state.via.lock().unwrap().as_ref().map(|p| p.id.clone()),
                protocol: profile.map(|p| p.protocol.clone()).unwrap_or_default(),
                name: name.clone(),
                mtu: settings.mtu,
                dns: dns.clone(),
                mode: mode.into(),
                apps: apps.clone(),
                config: config_path.clone(),
                log: dir.join("xray.log"),
                data: engine::DATA
                    .get()
                    .cloned()
                    .unwrap_or_else(|| dir.to_path_buf()),
                stats: state.stats.lock().unwrap().clone(),
                live: settings.live_changes,
            };
            if let Ok(json) = serde_json::to_vec(&quick)
                && std::fs::write(dir.join("quick.json"), json).is_ok()
            {
                mobile::remember(dir);
            }
        }
        *state.core.lock().unwrap() = Some(Core::Proxy {
            running,
            system_proxy: false,
        });
        *state.live.lock().unwrap() = Some(live::Live {
            dir: dir.to_path_buf(),
            settings: settings.clone(),
            name,
            dns,
            openvpn: false,
        });
        return Ok((None, true));
    }
    #[cfg(desktop)]
    let mix = |config: &mut serde_json::Value, server: Option<&str>| {
        if !settings.both {
            return Ok(());
        }
        let smart = settings
            .both_smart
            .then(|| rank::mixer(data_dir(&state).ok().as_deref(), leo::best()))
            .flatten();
        tauri::async_runtime::block_on(ways::both::join(config, smart, server))
    };
    #[cfg(desktop)]
    let live = |rules: Vec<serde_json::Value>| live::Live {
        dir: dir.to_path_buf(),
        settings: settings.clone(),
        ports,
        api: stats
            .filter(|_| settings.live_changes)
            .and_then(|at| at.rsplit(':').next()?.parse().ok()),
        rules,
        door: None,
        dns: serde_json::Value::Null,
        servers: match server {
            Some(ip) => vec![ip.to_string()],
            None => profile
                .and_then(|p| xray::server(&p.raw).ok())
                .map(|(host, _)| vec![host])
                .unwrap_or_default(),
        },
        networks: Vec::new(),
    };
    #[allow(unreachable_code)]
    if settings.mode != Mode::Proxy {
        xray::tunnel(&mut config, settings, server);
        #[cfg(desktop)]
        mix(&mut config, server)?;
        #[cfg(desktop)]
        // It can still be turned on when apps change while connected.
        if settings.blocks_outside() || settings.live_changes {
            barrier::mark(&mut config);
        }
        start_tunnel(app, &config)?;
        *state.core.lock().unwrap() = Some(Core::Tunnel);
        #[cfg(desktop)]
        {
            let mut rules = config["routing"]["rules"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            rules.truncate(rules.len().saturating_sub(xray::app_rules(settings).len()));
            *state.live.lock().unwrap() = Some(live(rules));
        }
        return Ok((None, true));
    }
    #[cfg(desktop)]
    mix(&mut config, None)?;
    #[cfg(desktop)]
    let door = settings
        .live_changes
        .then(|| xray::door(&mut config))
        .flatten();
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let config_path = dir.join("xray.json");
    std::fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap())
        .map_err(|e| e.to_string())?;
    let running = engine::start(&config_path, &dir.join("xray.log"), dir)?;
    let warning = if settings.system_proxy {
        state.data.lock().unwrap().proxy_port = Some(ports.1);
        state.save();
        sysproxy::enable(ports.1, ports.0, &settings.bypass).err()
    } else {
        None
    };
    *state.core.lock().unwrap() = Some(Core::Proxy {
        running,
        system_proxy: settings.system_proxy,
    });
    #[cfg(desktop)]
    {
        *state.live.lock().unwrap() = Some(live::Live {
            door,
            dns: config["dns"]["servers"].clone(),
            ..live(Vec::new())
        });
    }
    Ok((warning, false))
}

/// Stop the core and restore the system proxy. `hold` when the user didn't ask
/// for it or another connection follows: a phone that blocks connections
/// without the VPN goes on blocking them.
fn shutdown(state: &AppState, hold: bool) -> Result<(), String> {
    // Waits for a change under way to finish.
    *state.live.lock().unwrap() = None;
    *state.check_ports.lock().unwrap() = None;
    // The counts end with the connection.
    let counted = usage::collect(state, true);
    lesson::ended(state, hold, counted);
    #[cfg(mobile)]
    {
        let now = state.status.lock().unwrap().clone();
        if let (Some(best), Status::Connected { profile_id, .. }) = (rank::speed::take(), now) {
            rank::saw(state, &[(profile_id, rank::Seen::Speed(best))]);
        }
    }
    *state.via.lock().unwrap() = None;
    *state.stats.lock().unwrap() = None;
    let core = state.core.lock().unwrap().take();
    let stopped = core.map_or(Ok(()), |core| stop_core(state, core, hold));
    ways::close();
    // OpenVPN on a phone runs inside Android's VPN, without a core here.
    #[cfg(mobile)]
    mobile::stop(hold);
    let session = state.ovpn.lock().unwrap().take();
    if let Some(s) = session {
        s.stop();
    }
    *state.sharing.lock().unwrap() = None;
    #[cfg(mobile)]
    {
        *mobile::SHARED.lock().unwrap() = None;
    }
    #[cfg(desktop)]
    if let Some(core) = state.share_core.lock().unwrap().take() {
        core.stop();
    }
    *state.status.lock().unwrap() = Status::Disconnected;
    stopped
}

/// True when an update may not be downloaded now: while connected, unless
/// a panel allows it for the server in use.
fn holds_downloads(state: &AppState) -> bool {
    if state.connecting.load(Ordering::SeqCst) {
        return true;
    }
    let profile_id = match &*state.status.lock().unwrap() {
        Status::Connected { profile_id, .. } => profile_id.clone(),
        Status::Disconnected => return false,
    };
    let d = state.data.lock().unwrap();
    !d.profiles
        .iter()
        .any(|p| p.id == profile_id && p.panel_updates)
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

/// In quarantine, what the page asks for that needs the internet is refused.
fn guarded(
    handler: impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    move |invoke| {
        if critical::refuses(invoke.message.command()) {
            invoke.resolver.reject(critical::OFFLINE);
            return true;
        }
        handler(invoke)
    }
}

#[tauri::command]
async fn connect(
    id: String,
    credentials: Option<Credentials>,
    save: bool,
    app: AppHandle,
) -> Result<Status, ConnectError> {
    if critical::blocks() {
        return Err(critical::BLOCKED.into());
    }
    let state = app.state::<AppState>();
    state.connecting.store(true, Ordering::SeqCst);
    let began = Instant::now();
    let mut result = connect_inner(id.clone(), credentials, save, &app).await;
    // The others are watched until something comes through.
    let openvpn = {
        let d = state.data.lock().unwrap();
        d.profiles
            .iter()
            .any(|p| p.id == id && p.kind == profile::Kind::Openvpn)
    };
    if openvpn {
        let took = began.elapsed().as_millis() as u32;
        match &result {
            Ok(_) => rank::saw(&state, &[(id, rank::Seen::Connected(took))]),
            Err(ConnectError::Other(_)) if online() => {
                rank::saw(&state, &[(id, rank::Seen::Failed)]);
            }
            Err(_) => {}
        }
    }
    // An update that can't wait came in between.
    if result.is_ok() && critical::quarantined() {
        let handle = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let _ = shutdown(&handle.state::<AppState>(), false);
            #[cfg(desktop)]
            let _ = guard::lower(&handle);
        })
        .await;
        result = Err(critical::BLOCKED.into());
    }
    #[cfg(mobile)]
    if result.is_err() {
        let _ = tauri::async_runtime::spawn_blocking(|| mobile::stop(true)).await;
    }
    state.connecting.store(false, Ordering::SeqCst);
    tray::sync(&app);
    result
}

/// OpenVPN on a phone, run by the Kotlin side inside Android's VPN.
#[cfg(mobile)]
async fn connect_openvpn_phone(
    profile: Profile,
    given: Option<Credentials>,
    save: bool,
    settings: Settings,
    app: &AppHandle,
) -> Result<Status, ConnectError> {
    openvpn::check_safe(&profile.raw)?;
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<AppState>();
        let needs = openvpn::needs(&profile.raw);
        let id = profile.id;
        let typed = given.is_some();
        let creds = given.or_else(|| credentials::load(&id)).unwrap_or_default();
        let ask = |key: bool, message: Option<String>| ConnectError::Login {
            login: needs.login || !key,
            key: needs.key || key,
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
            return Err(ask(needs.key && !needs.login, None));
        }
        let mode = match settings.mode {
            Mode::Only => "only",
            Mode::Except => "except",
            _ => "all",
        };
        let apps: Vec<String> = settings.apps.iter().map(|a| a.id.clone()).collect();
        if mode == "only" && apps.is_empty() {
            return Err("Pick at least one app in Settings".into());
        }
        let config = openvpn::for_phone(&in_order(&profile.raw, &settings), &settings)?;
        let dns: Vec<String> = settings.dns.iter().map(ToString::to_string).collect();
        mobile::openvpn(&config, &profile.name, &creds, &dns, mode, &apps, &settings).map_err(
            |e| match e {
                mobile::OpenvpnError::Login { key, message } => ask(key, Some(message)),
                mobile::OpenvpnError::Other(m) => ConnectError::Other(m),
            },
        )?;
        if settings.live_changes
            && let Ok(dir) = handle.path().app_data_dir()
        {
            *state.live.lock().unwrap() = Some(live::Live {
                dir,
                settings,
                name: profile.name,
                dns,
                openvpn: true,
            });
        }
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
            tunnel: true,
            via: None,
        };
        *state.status.lock().unwrap() = status.clone();
        Ok(status)
    })
    .await
    .map_err(|e| ConnectError::Other(e.to_string()))?
}

/// The profile with the quickest of its servers first. A proxy reaches them its
/// own way, so then it stays as it is.
fn in_order(config: &str, settings: &Settings) -> String {
    if settings.ovpn_proxy.is_empty() {
        openvpn::quickest_first(config)
    } else {
        config.to_string()
    }
}

/// `given` is what the user just typed; otherwise the saved login is used.
#[cfg(desktop)]
async fn connect_openvpn(
    profile: Profile,
    given: Option<Credentials>,
    save: bool,
    dir: PathBuf,
    settings: Settings,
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
        let routes = openvpn::routes(&settings);
        let h = handle.clone();
        let on_exit = move || {
            // Already taken when Leonida stopped it itself.
            let ended = h.state::<AppState>().ovpn.lock().unwrap().take().is_some();
            if ended {
                dropped(&h, "OpenVPN stopped on its own");
                openvpn_dropped(&h);
            }
        };
        // From here on, nothing gets out around the tunnel. OpenVPN gets its
        // servers' addresses, as it couldn't look them up.
        let blocks = settings.blocks_outside();
        let own = settings.clone();
        let (mut raw, mut settings) = (profile.raw.clone(), settings);
        let mut hosts = openvpn::servers(&raw);
        if blocks {
            let proxy = url::Url::parse(&settings.ovpn_proxy).ok();
            hosts.extend(proxy.iter().filter_map(|u| Some(u.host_str()?.to_string())));
            guard::raise(&handle, &settings, &hosts)?;
            raw = openvpn::pinned(&raw, barrier::known).ok_or("Couldn't find the server")?;
            if let Some(mut u) = proxy
                && let Some(ip) = u.host_str().and_then(barrier::known)
                && u.set_host(Some(&ip.to_string())).is_ok()
            {
                settings.ovpn_proxy = u.to_string().trim_end_matches('/').to_string();
            }
        }
        let session = openvpn::start(
            &in_order(&raw, &settings),
            &dir,
            creds.clone(),
            routes,
            &settings,
            on_exit,
        )
        .map_err(|e| match e {
            openvpn::StartError::Login(m) => ask(Some(m)),
            openvpn::StartError::Other(m) => ConnectError::Other(m),
        })?;
        let address = session.address;

        let mut warning = None;
        if typed && save {
            warning = credentials::save(&id, &creds)
                .err()
                .map(|e| format!("Connected, but the login couldn't be saved: {e}"));
        } else if typed {
            credentials::forget(&id);
        }
        {
            let mut slot = state.ovpn.lock().unwrap();
            if !session.is_alive() {
                return Err("OpenVPN stopped right after connecting".into());
            }
            *slot = Some(session);
        }
        let mut tunnel = false;
        let mut settings = own.clone();
        let shared = share_with(&state, profile.panel_no_share, &mut settings);
        if routes != openvpn::Routes::Leonida
            && let Some(share) = settings.paired.clone()
        {
            // No xray of its own, so paired devices get one that sends
            // their traffic out the way OpenVPN set.
            let config = serde_json::json!({
                "log": { "loglevel": "warning" },
                "inbounds": [pairing::inbound(&share)],
                "outbounds": [{ "protocol": "freedom" }],
            });
            let path = dir.join("paired.json");
            let started = std::fs::write(&path, config.to_string())
                .map_err(|e| e.to_string())
                .and_then(|()| engine::start(&path, &dir.join("paired.log"), &dir));
            match started {
                Ok(core) => *state.share_core.lock().unwrap() = Some(core),
                Err(e) => eprintln!("Couldn't share with paired devices: {e}"),
            }
        }
        if routes == openvpn::Routes::Leonida {
            let started = openvpn::tunnel(&profile.raw, &dir).and_then(|vpn| {
                let mut settings = settings;
                // Inside the VPN, so browsers have to come through it.
                settings.bypass = live::outside(&settings.bypass, &vpn.networks);
                let config = xray::over(&vpn, &settings);
                let started = start_core(&handle, &dir, config, &settings, None, None)?;
                if let Some(live) = state.live.lock().unwrap().as_mut() {
                    live.networks = vpn.networks;
                    live.servers = hosts.clone();
                }
                Ok(started)
            });
            let problem;
            (problem, tunnel) = started.inspect_err(|_| {
                let _ = shutdown(&state, true);
            })?;
            warning = problem.or(warning);
        }
        if blocks {
            let settled = match address {
                Some(ip) => {
                    let mut tunnels = vec![ip];
                    tunnels.extend(tunnel.then_some(barrier::OWN));
                    guard::settle(&handle, &own, &hosts, tunnels)
                }
                None => Err("OpenVPN didn't say which network adapter it uses".into()),
            };
            settled.inspect_err(|_| {
                let _ = shutdown(&state, true);
            })?;
        }
        // It may have ended while that started.
        if state.ovpn.lock().unwrap().is_none() {
            let _ = shutdown(&state, true);
            return Err("OpenVPN stopped right after connecting".into());
        }
        *state.sharing.lock().unwrap() = shared;
        let status = Status::Connected {
            profile_id: id,
            since: now_ms(),
            warning,
            tunnel,
            via: None,
        };
        *state.status.lock().unwrap() = status.clone();
        Ok(status)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A sign-in link from a panel: show it in the window.
fn open_link(app: &AppHandle, url: &str) {
    if !url.starts_with("leonida://login") {
        return;
    }
    *app.state::<AppState>().link.lock().unwrap() = Some(url.to_string());
    app.state::<AppState>().shown.store(true, Ordering::SeqCst);
    tray::show(app);
    let _ = app.emit("link", url);
}

/// The sign-in link Leonida was opened with, once.
#[tauri::command]
fn take_link(state: State<AppState>) -> Option<String> {
    state.link.lock().unwrap().take()
}

/// The page is drawn, so the window can appear without flashing.
#[tauri::command]
fn ready(app: AppHandle) {
    // Phones keep their splash screen up until now.
    #[cfg(mobile)]
    mobile::ready();
    if !app.state::<AppState>().start_hidden.load(Ordering::SeqCst) {
        app.state::<AppState>().shown.store(true, Ordering::SeqCst);
        tray::show(&app);
    } else {
        tray::say_its_running(&app);
    }
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.data.lock().unwrap().settings.clone()
}

/// Those a computer could use together. A phone knows its own.
#[tauri::command]
async fn networks() -> Vec<String> {
    #[cfg(desktop)]
    {
        let all = tauri::async_runtime::spawn_blocking(ways::nets::list).await;
        all.unwrap_or_default()
            .into_iter()
            .map(|n| n.name)
            .collect()
    }
    #[cfg(mobile)]
    Vec::new()
}

/// For the next connect.
#[tauri::command]
fn set_settings(
    mut settings: Settings,
    state: State<AppState>,
    app: AppHandle,
) -> Result<(), String> {
    // Says what's wrong now rather than on the next connect.
    openvpn::options(&settings, openvpn::Routes::All)?;
    ranges::check(&settings)?;
    let launch = settings.launch;
    let before = {
        let now = &mut state.data.lock().unwrap().settings;
        // The page may not know yet.
        settings.leo_came |= now.leo_came;
        settings.mtu_raised = true;
        std::mem::replace(now, settings)
    };
    state.save();
    let (remembers, safety, trains, train_ai, share, early) = {
        let s = &state.data.lock().unwrap().settings;
        (
            s.remembers(),
            s.checks_safety(),
            lesson::allowed(s),
            s.train_ai,
            s.share,
            s.early,
        )
    };
    if cfg!(mobile) && share {
        answer_devices(&app);
    }
    if before.remembers() && !remembers {
        rank::forget(&state);
    }
    if lesson::allowed(&before) && !trains {
        lesson::forget(&state);
    } else if !before.train_ai && train_ai {
        tauri::async_runtime::spawn(train_now(app.clone()));
    }
    if before.checks_safety() && !safety {
        safety::forget(&state);
    }
    #[cfg(mobile)]
    {
        let on = state.data.lock().unwrap().settings.battery_saver;
        if on != before.battery_saver {
            std::thread::spawn(move || mobile::battery_saver(on));
        }
        let on = state.data.lock().unwrap().settings.blocks_outside();
        if on != before.blocks_outside() {
            std::thread::spawn(move || mobile::block(on, None));
        }
    }
    #[cfg(desktop)]
    guard::changed(&app);
    if early != before.early {
        updates::early_changed(&app);
    }
    if launch != before.launch
        && let Err(e) = autostart::set(launch)
    {
        state.data.lock().unwrap().settings.launch = !launch;
        state.save();
        return Err(format!(
            "Couldn't change whether Leonida starts with the computer: {e}"
        ));
    }
    Ok(())
}

/// Just turned on: it doesn't wait for the next connection.
async fn train_now(app: AppHandle) {
    let (openvpn, settings) = {
        let state = app.state::<AppState>();
        let Status::Connected { profile_id, .. } = state.status.lock().unwrap().clone() else {
            return;
        };
        let d = state.data.lock().unwrap();
        let p = d.profiles.iter().find(|p| p.id == profile_id);
        (
            p.is_some_and(|p| p.kind == profile::Kind::Openvpn),
            d.settings.clone(),
        )
    };
    if let Some(client) = way_in(&app, openvpn, &settings).await {
        lesson::send(app, client, false).await;
    }
}

/// Put a changed app choice or system proxy into effect on the connection in
/// use. False when that needs connecting again.
#[tauri::command]
async fn apply_live(app: AppHandle) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || live::apply(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn default_settings(state: State<AppState>) -> Settings {
    // What Leo-v1.5 turned on is the usual once it was here.
    let came = state.data.lock().unwrap().settings.leo_came;
    Settings {
        leo_came: came,
        sort_smart: came,
        both_smart: came,
        ..Settings::default()
    }
}

/// Open the folder with the logs.
#[tauri::command]
fn open_logs(app: AppHandle) -> Result<(), String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    open_with_system(dir.as_os_str())
}

/// Opens the help or the page that a subscription's panel gave, in the browser
/// or the app it's for. Nothing else can be opened this way.
#[tauri::command]
fn open_page_of(url: String, state: State<AppState>) -> Result<(), String> {
    let given = |s: &Subscription| [&s.about.support, &s.about.page].contains(&&Some(url.clone()));
    if !state.data.lock().unwrap().subscriptions.iter().any(given) {
        return Err("This page isn't one of your subscriptions'".into());
    }
    let url = url::Url::parse(&url).map_err(|_| "This address isn't right")?;
    if !matches!(url.scheme(), "https" | "http" | "tg") {
        return Err("Leonida can't open this address".into());
    }
    #[cfg(mobile)]
    return mobile::open_page(url.as_str());
    #[cfg(windows)]
    return std::process::Command::new("rundll32")
        .arg("url.dll,FileProtocolHandler")
        .arg(url.as_str())
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string());
    #[cfg(not(any(mobile, windows)))]
    open_with_system(url.as_str().as_ref())
}

fn open_with_system(what: &std::ffi::OsStr) -> Result<(), String> {
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(what)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

/// The apps on this computer.
#[tauri::command]
async fn list_apps() -> Vec<settings::App> {
    tauri::async_runtime::spawn_blocking(apps::list)
        .await
        .unwrap_or_default()
}

/// Phones: the countries of these servers, by where their addresses are.
#[cfg(mobile)]
#[tauri::command]
async fn find_countries(
    ids: Vec<String>,
    state: State<'_, AppState>,
) -> Result<std::collections::HashMap<String, String>, String> {
    let hosts: Vec<(String, String)> = {
        let data = state.data.lock().unwrap();
        data.profiles
            .iter()
            .filter(|p| ids.contains(&p.id))
            .filter_map(|p| Some((p.id.clone(), p.host.clone()?)))
            .collect()
    };
    let mut set = tokio::task::JoinSet::new();
    for (id, host) in hosts {
        set.spawn(async move {
            let host = host.trim_matches(['[', ']']);
            let found =
                tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((host, 443)));
            let ip = found.await.ok()?.ok()?.find_map(|a| match a.ip() {
                std::net::IpAddr::V4(v4) => Some(v4),
                std::net::IpAddr::V6(_) => None,
            })?;
            Some((id, place::country(ip)?))
        });
    }
    let mut countries = std::collections::HashMap::new();
    while let Some(found) = set.join_next().await {
        countries.extend(found.ok().flatten());
    }
    Ok(countries)
}

/// Phones: the country this connection comes out in, asked through it.
/// OpenVPN has no way in for Leonida's own traffic, so not there.
#[cfg(mobile)]
#[tauri::command]
async fn exit_country(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let Some(port) = *state.http_port.lock().unwrap() else {
        return Ok(None);
    };
    let Some(through) = xray::way_in(port) else {
        return Ok(None);
    };
    let client = trusting(reqwest::Client::builder())
        .proxy(through)
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let page = client
        .get("https://www.cloudflare.com/cdn-cgi/trace")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    Ok(place::in_trace(&page))
}

/// Drop the saved login for a profile.
#[tauri::command]
async fn forget_login(id: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || credentials::forget(&id)).await;
}

/// Phones: pulling the profiles down looks for a new Leonida too. Computers
/// look by themselves.
#[tauri::command]
async fn check_update(app: AppHandle) {
    #[cfg(mobile)]
    updates::look(&app).await;
    #[cfg(desktop)]
    let _ = updates::download(&app).await;
}

#[tauri::command]
fn update_state(updates: State<updates::Updates>) -> updates::View {
    updates.view()
}

/// The phone's address on its own hotspot, for devices that share its
/// connection. Computers have none.
#[tauri::command]
async fn hotspot_address() -> Option<String> {
    #[cfg(mobile)]
    return tauri::async_runtime::spawn_blocking(mobile::hotspot)
        .await
        .ok()
        .flatten();
    #[cfg(not(mobile))]
    None
}

/// Everything is blocked now, as the VPN isn't on.
#[tauri::command]
fn held() -> bool {
    #[cfg(mobile)]
    return mobile::HELD.load(Ordering::SeqCst);
    #[cfg(desktop)]
    barrier::up()
}

/// Phones: the battery in words while Leonida saves it, or "".
#[tauri::command]
fn saving() -> String {
    #[cfg(mobile)]
    return mobile::SAVING.lock().unwrap().clone();
    #[cfg(not(mobile))]
    String::new()
}

/// Phones: how much the connection has carried, for its speed.
#[cfg(mobile)]
#[tauri::command]
async fn traffic() -> Option<mobile::Traffic> {
    let t = tauri::async_runtime::spawn_blocking(mobile::traffic)
        .await
        .ok()
        .flatten();
    if let Some(t) = &t {
        rank::speed::note(t.down.max(0) as u64);
    }
    t
}

/// Phones: what it had carried over the last two minutes.
#[cfg(mobile)]
#[tauri::command]
async fn trail() -> Vec<mobile::Note> {
    tauri::async_runtime::spawn_blocking(mobile::trail)
        .await
        .unwrap_or_default()
}

/// Phones: what a QR code says, once the camera sees one.
#[cfg(mobile)]
#[tauri::command]
async fn scan_qr() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(mobile::scan)
        .await
        .map_err(|e| e.to_string())?
}

/// Phones: what a QR code in a picture from the gallery says.
#[cfg(mobile)]
#[tauri::command]
async fn scan_image() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(mobile::scan_image)
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(mobile)]
#[tauri::command]
async fn stop_scan() {
    let _ = tauri::async_runtime::spawn_blocking(mobile::stop_scan).await;
}

/// Phones: the file opened with Leonida from another app, once.
#[cfg(mobile)]
#[tauri::command]
async fn opened_file() -> Result<mobile::Opened, String> {
    tauri::async_runtime::spawn_blocking(mobile::opened_file)
        .await
        .map_err(|e| e.to_string())?
}

/// Phones: shares a server with the phone held against this one. Returns how NFC is.
#[tauri::command]
async fn leo_share(what: String, name: String, text: String) -> Result<String, String> {
    #[cfg(mobile)]
    return tauri::async_runtime::spawn_blocking(move || mobile::leo_share(&what, &name, &text))
        .await
        .map_err(|e| e.to_string())?;
    #[cfg(not(mobile))]
    {
        let _ = (what, name, text);
        Ok("none".into())
    }
}

/// Whether Leonida may reach devices on the same network: "on" or "off".
/// Newer phones ask the person first, with "ask". "settings" opens where to
/// allow it after saying no.
#[tauri::command]
async fn near_devices(what: String) -> Result<String, String> {
    #[cfg(mobile)]
    return tauri::async_runtime::spawn_blocking(move || mobile::near(&what))
        .await
        .map_err(|e| e.to_string())?;
    #[cfg(not(mobile))]
    {
        let _ = what;
        Ok("on".into())
    }
}

/// Phones: the server picked in the app, for the widgets and the tile.
#[tauri::command]
async fn pick_server(id: String) {
    #[cfg(mobile)]
    let _ = tauri::async_runtime::spawn_blocking(move || mobile::pick(&id)).await;
    #[cfg(not(mobile))]
    let _ = id;
}

/// Phones: the server picked in the servers widget.
#[tauri::command]
async fn picked_server() -> Option<String> {
    #[cfg(mobile)]
    return tauri::async_runtime::spawn_blocking(mobile::picked)
        .await
        .ok()
        .flatten();
    #[cfg(not(mobile))]
    None
}

/// Phones: the shortcut Leonida was opened with from its icon, once.
#[tauri::command]
async fn take_shortcut() -> Option<String> {
    #[cfg(mobile)]
    return tauri::async_runtime::spawn_blocking(mobile::shortcut)
        .await
        .ok()
        .flatten();
    #[cfg(not(mobile))]
    None
}

/// A phone on this network sharing Leonida's connection, if there is one.
#[tauri::command]
async fn find_phone() -> Option<nearby::Phone> {
    #[cfg(desktop)]
    return tauri::async_runtime::spawn_blocking(|| {
        nearby::find(std::time::Duration::from_millis(900))
    })
    .await
    .ok()
    .flatten();
    #[cfg(mobile)]
    None
}

/// Answers devices on the network that ask: computers on a phone's hotspot,
/// and paired devices looking for each other.
fn answer_devices(app: &AppHandle) {
    tell_using(app);
    let phone = app.clone();
    #[cfg(mobile)]
    let device = nearby::device();
    let paired = app.clone();
    nearby::answer(
        move || {
            #[cfg(desktop)]
            {
                let _ = &phone;
                None
            }
            #[cfg(mobile)]
            {
                let state = phone.state::<AppState>();
                let Status::Connected { profile_id, .. } = state.status.lock().unwrap().clone()
                else {
                    return None;
                };
                // Only xray shares the connection. OpenVPN on a phone has
                // nothing listening for the computer.
                if !matches!(*state.core.lock().unwrap(), Some(Core::Proxy { .. })) {
                    return None;
                }
                let data = state.data.lock().unwrap();
                let s = &data.settings;
                let profile = data.profiles.iter().find(|p| p.id == profile_id);
                if !s.share || profile.is_some_and(|p| p.panel_no_share) {
                    return None;
                }
                Some(nearby::Phone {
                    address: String::new(),
                    port: s.share_port,
                    device: device.clone(),
                    server: profile.map(|p| p.name.clone()).unwrap_or_default(),
                    auth: !s.share_user.is_empty(),
                })
            }
        },
        move |asker| {
            let state = paired.state::<AppState>();
            let pairing = pairing::open_port();
            let data = state.data.lock().unwrap();
            if pairing.is_none() && data.pairing.device(asker).is_none() {
                return None;
            }
            let port = *state.sharing.lock().unwrap();
            let server = match (&*state.status.lock().unwrap(), port) {
                (Status::Connected { profile_id, .. }, Some(_)) => data
                    .profiles
                    .iter()
                    .find(|p| p.id == *profile_id)
                    .map(|p| p.name.clone()),
                _ => None,
            };
            Some(pairing::Nearby {
                id: data.pairing.id.clone(),
                name: data.pairing.name.clone(),
                address: String::new(),
                port: port.filter(|_| server.is_some()),
                server,
                pairing,
                paired: false,
            })
        },
    );
}

/// While connected through a paired device, tells it so every few seconds,
/// so it can show that its connection is in use.
fn tell_using(app: &AppHandle) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let state = app.state::<AppState>();
            let Status::Connected { profile_id, .. } = state.status.lock().unwrap().clone() else {
                continue;
            };
            let (me, through) = {
                let data = state.data.lock().unwrap();
                let through = data
                    .profiles
                    .iter()
                    .find(|p| p.id == profile_id)
                    .and_then(|p| p.paired_device.clone());
                (data.pairing.id.clone(), through)
            };
            if let Some(through) = through {
                pairing::tell_using(&me, &through);
            }
        }
    });
}

/// Paired devices using this one's connection now.
#[tauri::command]
fn devices_using(app: AppHandle) -> Vec<PairedDevice> {
    let state = app.state::<AppState>();
    if state.sharing.lock().unwrap().is_none() {
        return Vec::new();
    }
    let data = state.data.lock().unwrap();
    pairing::users(&data.pairing.id)
        .iter()
        .filter_map(|id| data.pairing.device(id))
        .map(|d| PairedDevice {
            id: d.id.clone(),
            name: d.name.clone(),
            added: d.added,
        })
        .collect()
}

/// Stops sharing with a paired device until Leonida restarts. The page
/// connects again for it to take effect.
#[tauri::command]
fn stop_sharing_with(id: String) {
    pairing::stop_sharing_with(&id);
}

#[derive(Clone, Serialize)]
struct PairedDevice {
    id: String,
    name: String,
    added: u64,
}

#[derive(Clone, Serialize)]
struct PairingView {
    /// This device's name.
    name: String,
    devices: Vec<PairedDevice>,
}

fn pairing_view(state: &AppState) -> PairingView {
    let data = state.data.lock().unwrap();
    PairingView {
        name: data.pairing.name.clone(),
        devices: data
            .pairing
            .devices
            .iter()
            .map(|d| PairedDevice {
                id: d.id.clone(),
                name: d.name.clone(),
                added: d.added,
            })
            .collect(),
    }
}

#[tauri::command]
fn get_pairing(state: State<AppState>) -> PairingView {
    pairing_view(&state)
}

/// Shows a code for another device to type, and waits for it.
#[tauri::command]
fn open_pairing(app: AppHandle) -> Result<String, String> {
    answer_devices(&app);
    #[cfg(mobile)]
    let _ = mobile::near("hold");
    let me = app.clone();
    let done = app.clone();
    pairing::open(
        move || {
            let data = me.state::<AppState>().data.lock().unwrap().pairing.clone();
            (data.id, data.name, data.key)
        },
        move |device| {
            let state = done.state::<AppState>();
            state.data.lock().unwrap().pairing.add(device);
            state.save();
            let _ = done.emit("paired", pairing_view(&state));
        },
    )
}

#[derive(Serialize)]
struct PairingStatus {
    /// The code to show, while pairing is open.
    code: Option<String>,
    /// The device that paired.
    paired: Option<String>,
}

#[tauri::command]
fn pairing_status() -> PairingStatus {
    let (code, paired) = pairing::status();
    PairingStatus {
        code,
        paired: paired.map(|d| d.name),
    }
}

#[tauri::command]
fn close_pairing() {
    pairing::close();
    #[cfg(mobile)]
    let _ = mobile::near("drop");
}

/// Pairs with a device showing a code.
#[tauri::command]
async fn pair_device(
    address: String,
    port: u16,
    code: String,
    app: AppHandle,
) -> Result<PairingView, String> {
    let ip: std::net::IpAddr = address
        .parse()
        .map_err(|_| "That device's address is wrong")?;
    let me = app.state::<AppState>().data.lock().unwrap().pairing.clone();
    let device = tauri::async_runtime::spawn_blocking(move || {
        pairing::pair(ip, port, &code, &me.id, &me.name, &me.key)
    })
    .await
    .map_err(|e| e.to_string())??;
    let state = app.state::<AppState>();
    state.data.lock().unwrap().pairing.add(device);
    state.save();
    answer_devices(&app);
    Ok(pairing_view(&state))
}

#[tauri::command]
fn forget_device(id: String, state: State<AppState>) -> PairingView {
    state
        .data
        .lock()
        .unwrap()
        .pairing
        .devices
        .retain(|d| d.id != id);
    state.save();
    pairing_view(&state)
}

#[tauri::command]
fn rename_device(name: String, state: State<AppState>) -> Result<PairingView, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 48 {
        return Err("Give this device a name of up to 48 characters".into());
    }
    state.data.lock().unwrap().pairing.name = name.to_string();
    state.save();
    Ok(pairing_view(&state))
}

/// Leonida on other devices on this network: paired ones, and ones showing
/// a code.
#[tauri::command]
async fn find_devices(app: AppHandle, paired_only: bool) -> Vec<pairing::Nearby> {
    let state = app.state::<AppState>();
    let (me, paired) = {
        let data = state.data.lock().unwrap();
        let ids: Vec<String> = data.pairing.devices.iter().map(|d| d.id.clone()).collect();
        (data.pairing.id.clone(), ids)
    };
    // Asking the network uses the battery, and nobody would be found.
    if paired_only && paired.is_empty() {
        return Vec::new();
    }
    // Address by address only now and then: while pairing, and for paired
    // devices that don't show up.
    static ALL: Mutex<Option<Instant>> = Mutex::new(None);
    static MISSING: AtomicBool = AtomicBool::new(true);
    let all = {
        let mut last = ALL.lock().unwrap();
        let rest = Duration::from_secs(if paired_only { 300 } else { 8 });
        let due = (!paired_only || MISSING.load(Ordering::SeqCst))
            && last.is_none_or(|l| l.elapsed() > rest);
        if due {
            *last = Some(Instant::now());
        }
        due
    };
    let found = tauri::async_runtime::spawn_blocking(move || {
        pairing::find(
            &me,
            Duration::from_millis(if all { 1500 } else { 900 }),
            all,
        )
    })
    .await
    .unwrap_or_default();
    let missing = paired.iter().any(|id| found.iter().all(|d| d.id != *id));
    MISSING.store(missing, Ordering::SeqCst);
    found
        .into_iter()
        .map(|mut d| {
            d.paired = paired.contains(&d.id);
            d
        })
        .filter(|d| d.paired || d.pairing.is_some())
        .collect()
}

/// A profile that goes through a paired device's connection, made or kept
/// up to date, for the page to connect to.
#[tauri::command]
fn through_device(
    id: String,
    address: String,
    port: u16,
    server: String,
    state: State<AppState>,
) -> Result<Profile, String> {
    let profile = {
        let mut data = state.data.lock().unwrap();
        let device = data
            .pairing
            .device(&id)
            .cloned()
            .ok_or("This device isn't paired anymore")?;
        let link = pairing::link(
            &device,
            &address,
            port,
            &format!("{server} via {}", device.name),
        );
        // One profile for each paired device, where it is now.
        let old = data
            .profiles
            .iter()
            .position(|p| p.paired_device.as_deref() == Some(id.as_str()));
        let mut p = profile::parse(
            &link,
            old.map_or_else(|| id_gen("p")(), |i| data.profiles[i].id.clone()),
        )?;
        p.paired_device = Some(id);
        match old {
            Some(i) => data.profiles[i] = p.clone(),
            None => data.profiles.push(p.clone()),
        }
        p
    };
    state.save();
    Ok(profile)
}

/// Download the update found. Phones wait to be asked; computers download
/// by themselves.
#[tauri::command]
async fn download_update(app: AppHandle) -> Result<(), String> {
    updates::download(&app).await
}

/// Bring the window back, like when something from the tray needs it.
#[tauri::command]
fn show_window(app: AppHandle) {
    tray::show(&app);
}

/// Phones: pause the update's download until it's tapped again.
#[tauri::command]
async fn pause_update(app: AppHandle) -> Result<(), String> {
    updates::pause(&app).await
}

/// Install the downloaded Leonida now and come back.
#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    if updates::install(&app, true)? {
        app.restart();
    }
    Ok(())
}

/// The protocol of a panel's server that this version can't use yet.
const NEWER: &str = "newer";
const NEEDS_UPDATE: &str = "This server needs a newer version of Leonida. Update the app to use it";

/// What a smart server says when it ran out of servers to try.
const NONE_WORK: &str = "None of its servers work right now. Try again in a few minutes";

/// Bytes left on an account, or none without a limit.
fn left_of(s: &Subscription) -> Option<u64> {
    let total = s.total.filter(|t| *t > 0)?;
    Some(total.saturating_sub(s.upload.unwrap_or(0) + s.download.unwrap_or(0)))
}

/// The server a smart server picked, under the smart server's name.
fn shown_as(member: Profile, smart: &Profile) -> Profile {
    Profile {
        id: smart.id.clone(),
        name: smart.name.clone(),
        panel_no_share: member.panel_no_share || smart.panel_no_share,
        ..member
    }
}

async fn connect_inner(
    id: String,
    credentials: Option<Credentials>,
    save: bool,
    app: &AppHandle,
) -> Result<Status, ConnectError> {
    let state = app.state::<AppState>();
    let find = || {
        let d = state.data.lock().unwrap();
        d.profiles.iter().find(|p| p.id == id).cloned()
    };
    let mut profile = find().ok_or("Profile not found")?;
    if profile.protocol == NEWER {
        return Err(NEEDS_UPDATE.into());
    }
    #[cfg(desktop)]
    guard::begin();
    if profile.smart.is_none() {
        return connect_profile(profile, None, credentials, save, app).await;
    }
    make_way(app, &profile.name).await?;
    let dir = data_dir(&state)?;
    let mut again = true;
    let mut dead = std::collections::HashSet::new();
    loop {
        let Some(smart) = profile.smart.clone() else {
            return Err(NONE_WORK.into());
        };
        // Each of them may be tried.
        #[cfg(desktop)]
        {
            let hosts: Vec<String> = smart.members.iter().flat_map(servers_of).collect();
            let (handle, settings) = (app.clone(), settings_of(app));
            tauri::async_runtime::spawn_blocking(move || guard::raise(&handle, &settings, &hosts))
                .await
                .map_err(|e| e.to_string())??;
        }
        let account = {
            let d = state.data.lock().unwrap();
            d.subscriptions
                .iter()
                .find(|s| profile.subscription_id.as_ref() == Some(&s.id))
                .cloned()
        };
        let mut run = smart::Run::new(
            &smart,
            settings_of(app),
            dir.clone(),
            account.as_ref().and_then(left_of),
            Some(app),
            Duration::from_secs(120),
        );
        run.dead = std::mem::take(&mut dead);
        let done = run.go().await;
        dead = done.dead;
        let result = match done.chosen {
            Some(smart::Chosen {
                member,
                status: Some(mut status),
            }) => {
                if let Status::Connected {
                    profile_id, via, ..
                } = &mut status
                {
                    *profile_id = profile.id.clone();
                    *via = Some(member.name.clone());
                }
                *state.via.lock().unwrap() = Some(member);
                *state.status.lock().unwrap() = status.clone();
                Some(Ok(status))
            }
            Some(smart::Chosen { member, .. }) => {
                let shown = shown_as(member.clone(), &profile);
                let connected = connect_profile(shown, Some(member), None, false, app).await;
                #[cfg(desktop)]
                if let Ok(status) = &connected {
                    tauri::async_runtime::spawn(keep_working(app.clone(), status.clone()));
                }
                Some(connected)
            }
            None => None,
        };
        if let Some(a) = &account
            && !done.reach.is_empty()
        {
            let (id, url) = (a.id.clone(), a.url.clone());
            let proxy = result
                .is_some()
                .then(|| *state.http_port.lock().unwrap())
                .flatten();
            let tell = async move {
                if let Some(token) = panel::token(&id) {
                    panel::reach(&url, &token, &done.reach, proxy).await;
                }
            };
            tauri::async_runtime::spawn(tell);
        }
        if let Some(result) = result {
            return result;
        }
        // The panel may have made a new server since this list came.
        let before = serde_json::to_string(&smart).unwrap_or_default();
        if again && let Some(a) = account {
            again = false;
            let news = sync_subscription(&state, a.id, a.url, a.panel);
            let _ = tokio::time::timeout(Duration::from_secs(10), news).await;
            if let Some(p) = find()
                && serde_json::to_string(&p.smart).unwrap_or_default() != before
            {
                profile = p;
                continue;
            }
        }
        return Err(done.told.unwrap_or_else(|| NONE_WORK.into()).into());
    }
}

/// The hosts a profile connects to from here.
#[cfg(desktop)]
fn servers_of(p: &Profile) -> Vec<String> {
    if p.kind == profile::Kind::Openvpn {
        return openvpn::servers(&p.raw);
    }
    let first = xray::server(&p.raw).map(|s| s.0);
    first.into_iter().chain(xray::second(&p.raw)).collect()
}

/// Watches the server a smart server picked, and moves on once it stops
/// answering. A phone hears from its VPN instead, which costs no battery.
#[cfg(desktop)]
async fn keep_working(app: AppHandle, start: Status) {
    let Status::Connected { since: began, .. } = start else {
        return;
    };
    let state = app.state::<AppState>();
    let Some(client) = (*state.http_port.lock().unwrap())
        .and_then(xray::way_in)
        .and_then(|p| {
            trusting(reqwest::Client::builder())
                .proxy(p)
                .timeout(Duration::from_secs(8))
                .build()
                .ok()
        })
    else {
        return;
    };
    let mut missed = 0;
    loop {
        // Sooner once it missed one, and later when nothing else worked.
        let wait = [30, 5, 5][usize::min(missed, 2)];
        tokio::time::sleep(Duration::from_secs(if missed > 3 { 120 } else { wait })).await;
        let same = |s: &Status| matches!(s, Status::Connected { since, .. } if *since == began);
        if !same(&state.status.lock().unwrap()) {
            return;
        }
        if !state.data.lock().unwrap().settings.check_server {
            continue;
        }
        let mut works = false;
        for page in PAGES {
            works = works
                || client
                    .get(page)
                    .send()
                    .await
                    .is_ok_and(|r| r.status().as_u16() == 204);
        }
        missed = if works { 0 } else { missed + 1 };
        if missed >= 3 && online() {
            move_on(&app).await;
        }
    }
}

/// Moves a smart server's connection to another of its servers, when the one
/// it picked stopped answering. What's connected stays until another one is
/// known to work.
async fn move_on(app: &AppHandle) {
    static MOVING: AtomicBool = AtomicBool::new(false);
    let state = app.state::<AppState>();
    // Everything goes into a computer's tunnel, trying another server too.
    let settings = settings_of(app);
    if cfg!(desktop) && settings.mode != Mode::Proxy {
        return;
    }
    if state.connecting.load(Ordering::SeqCst) || MOVING.swap(true, Ordering::SeqCst) {
        return;
    }
    let moved = async {
        let now = || match &*state.status.lock().unwrap() {
            Status::Connected {
                profile_id, since, ..
            } => Some((profile_id.clone(), *since)),
            Status::Disconnected => None,
        };
        let was = now()?;
        let old = state.via.lock().unwrap().clone()?;
        let (profile, left) = {
            let d = state.data.lock().unwrap();
            let p = d.profiles.iter().find(|p| p.id == was.0)?.clone();
            let mut subs = d.subscriptions.iter();
            let sub = subs.find(|s| p.subscription_id.as_ref() == Some(&s.id));
            let left = sub.and_then(left_of);
            (p, left)
        };
        let smart = profile.smart.clone()?;
        let dir = data_dir(&state).ok()?;
        let longest = Duration::from_secs(60);
        // Without the app, as trying OpenVPN would end what's connected.
        let mut run = smart::Run::new(&smart, settings, dir, left, None, longest);
        run.dead.insert(old.raw);
        let member = run.go().await.chosen?.member;
        // Changed or turned off meanwhile.
        if now()? != was || state.connecting.swap(true, Ordering::SeqCst) {
            return None;
        }
        let shown = shown_as(member.clone(), &profile);
        let done = connect_profile(shown, Some(member), None, false, app).await;
        state.connecting.store(false, Ordering::SeqCst);
        Some(done)
    }
    .await;
    MOVING.store(false, Ordering::SeqCst);
    match moved {
        Some(Ok(status)) => {
            #[cfg(desktop)]
            tauri::async_runtime::spawn(again(app.clone(), status.clone()));
            let _ = app.emit("status", status);
            tray::sync(app);
        }
        Some(Err(_)) => dropped(app, "The server stopped answering"),
        None => {}
    }
}

/// Goes on watching after a move. Boxed, as the two call each other.
#[cfg(desktop)]
fn again(app: AppHandle, status: Status) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(keep_working(app, status))
}

fn data_dir(state: &AppState) -> Result<PathBuf, ConnectError> {
    let path = state.path.lock().unwrap();
    path.as_ref()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .ok_or("App data folder is unavailable".into())
}

/// Ends the connection in use, for another to `name`, and checks there's
/// internet to make it with.
async fn make_way(app: &AppHandle, name: &str) -> Result<(), ConnectError> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || shutdown(&handle.state::<AppState>(), true))
        .await
        .map_err(|e| e.to_string())??;
    // From here, not only once the server's address is found.
    #[cfg(mobile)]
    {
        let on = settings_of(app).blocks_outside();
        let name = name.to_string();
        let _ = tauri::async_runtime::spawn_blocking(move || mobile::block(on, Some(&name))).await;
    }
    #[cfg(desktop)]
    {
        let _ = name;
        // Turned off while something was still blocked.
        if !settings_of(app).blocks_outside() {
            let handle = app.clone();
            tauri::async_runtime::spawn_blocking(move || guard::lower(&handle))
                .await
                .map_err(|e| e.to_string())??;
        }
    }
    if !online() {
        return Err("No internet connection. Check Wi-Fi or mobile data and try again".into());
    }
    Ok(())
}

/// Connects to a server. `via` is the one a smart server picked, when
/// `profile` is that one under the smart server's name.
async fn connect_profile(
    profile: Profile,
    via: Option<Profile>,
    credentials: Option<Credentials>,
    save: bool,
    app: &AppHandle,
) -> Result<Status, ConnectError> {
    let state = app.state::<AppState>();
    let id = profile.id.clone();
    let dir = data_dir(&state)?;
    make_way(app, &profile.name).await?;
    *state.via.lock().unwrap() = via.clone();
    let settings = settings_of(app);
    if cfg!(desktop)
        && settings.mode == Mode::Only
        && settings.apps.is_empty()
        && (profile.kind != profile::Kind::Openvpn
            || openvpn::routes(&settings) == openvpn::Routes::Leonida)
    {
        return Err("Choose at least one app to tunnel in settings".into());
    }
    if profile.kind == profile::Kind::Openvpn {
        #[cfg(mobile)]
        let connected = connect_openvpn_phone(profile, credentials, save, settings, app).await;
        #[cfg(desktop)]
        let connected = connect_openvpn(profile, credentials, save, dir, settings, app).await;
        if let Ok(status) = &connected {
            tauri::async_runtime::spawn(watch_answers(app.clone(), status.clone()));
        }
        return connected;
    }

    let mut settings = settings;
    if settings.wg_dns
        && let Ok(wg) = wireguard::parse_link(&profile.raw)
        && !wireguard::dns_v4(&wg).is_empty()
    {
        settings.dns = wireguard::dns_v4(&wg);
    }
    let shared = share_with(&state, profile.panel_no_share, &mut settings);
    #[cfg(mobile)]
    let hotspot = settings.share;
    let mut server = None;
    if settings.mode != Mode::Proxy {
        let (host, port) = xray::server(&profile.raw)?;
        // Names can fail for a moment after another tunnel closed.
        for attempt in 0..3 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            #[cfg(desktop)]
            if settings.blocks_outside() {
                let (handle, settings, host) = (app.clone(), settings.clone(), host.clone());
                server = tauri::async_runtime::spawn_blocking(move || {
                    guard::find(&handle, &settings, std::slice::from_ref(&host))
                        .map(|()| barrier::known(&host).map(|ip| ip.to_string()))
                })
                .await
                .map_err(|e| e.to_string())??;
                if server.is_some() {
                    break;
                }
                continue;
            }
            server = tokio::net::lookup_host((host.as_str(), port))
                .await
                .ok()
                .and_then(|mut a| a.find(|a| a.is_ipv4()))
                .map(|a| a.ip().to_string());
            if server.is_some() {
                break;
            }
        }
        if server.is_none() {
            return Err(format!("Couldn't find the server {host}").into());
        }
    }
    // From here on, nothing gets out around the tunnel.
    #[cfg(desktop)]
    if let Some(server) = server.clone() {
        let (handle, settings) = (app.clone(), settings.clone());
        tauri::async_runtime::spawn_blocking(move || guard::raise(&handle, &settings, &[server]))
            .await
            .map_err(|e| e.to_string())??;
    }
    let raw = ways::ready(&profile.raw, server.as_deref(), &dir).await?;
    let config = xray::config(&raw, &settings).inspect_err(|_| ways::close())?;
    let handle = app.clone();
    let (warning, tunnel) = tauri::async_runtime::spawn_blocking(move || {
        let started = start_core(
            &handle,
            &dir,
            config,
            &settings,
            server.as_deref(),
            Some(&profile),
        )?;
        #[cfg(desktop)]
        if let Some(server) = server {
            guard::settle(&handle, &settings, &[server], vec![barrier::OWN]).inspect_err(|_| {
                let _ = shutdown(&handle.state::<AppState>(), true);
            })?;
        }
        Ok::<_, String>(started)
    })
    .await
    .map_err(|e| e.to_string())
    .flatten()
    .inspect_err(|_| ways::close())?;
    #[cfg(mobile)]
    {
        let me = state.data.lock().unwrap().pairing.id.clone();
        *mobile::SHARED.lock().unwrap() = Some((hotspot, me));
    }
    *state.sharing.lock().unwrap() = shared;
    let status = Status::Connected {
        profile_id: id,
        since: now_ms(),
        warning,
        tunnel,
        via: via.map(|p| p.name),
    };
    *state.status.lock().unwrap() = status.clone();
    tauri::async_runtime::spawn(watch_answers(app.clone(), status.clone()));
    Ok(status)
}

/// What the page says while nothing gets through.
const SILENT: &str = "Nothing gets through this server";

/// Small pages that answer 204, to see whether a server works.
const PAGES: [&str; 2] = [
    "http://cp.cloudflare.com/generate_204",
    "http://www.gstatic.com/generate_204",
];

/// Loads pages through the server in use. None where Leonida has no way in,
/// or not everything goes through.
async fn way_in(app: &AppHandle, openvpn: bool, settings: &Settings) -> Option<reqwest::Client> {
    let b = trusting(reqwest::Client::builder()).timeout(Duration::from_secs(10));
    let port = {
        let state = app.state::<AppState>();
        // OpenVPN on its own has no xray, and the port is from the last one.
        let xray = !openvpn || state.core.lock().unwrap().is_some();
        let sure = state.check_ports.lock().unwrap().map(|p| p.0);
        xray.then(|| sure.or(*state.http_port.lock().unwrap()))
            .flatten()
    };
    if let Some(port) = port.filter(|_| cfg!(desktop) || !openvpn) {
        return b.proxy(xray::way_in(port)?).build().ok();
    }
    // A profile that decides what goes through may not carry this page.
    if !openvpn || settings.ovpn_routes {
        return None;
    }
    #[cfg(target_os = "android")]
    return into_tun(b.no_proxy(), settings).await?.build().ok();
    #[cfg(not(target_os = "android"))]
    {
        let whole = openvpn::routes(settings) == openvpn::Routes::All && !ranges::chosen(settings);
        whole.then(|| b.no_proxy().build().ok()).flatten()
    }
}

/// Into the tunnel that OpenVPN has on a phone.
#[cfg(target_os = "android")]
async fn into_tun(
    b: reqwest::ClientBuilder,
    settings: &Settings,
) -> Option<reqwest::ClientBuilder> {
    let tun = tauri::async_runtime::spawn_blocking(mobile::tun)
        .await
        .ok()??;
    let dns = if settings.dns.is_empty() {
        Settings::default().dns
    } else {
        settings.dns.clone()
    };
    Some(inside::enter(b, &tun.name, dns))
}

/// Packets that went into OpenVPN's tunnel, and that came out.
#[cfg(mobile)]
async fn packets(openvpn: bool) -> Option<(i64, i64)> {
    if !openvpn {
        return None;
    }
    let tun = tauri::async_runtime::spawn_blocking(mobile::tun)
        .await
        .ok()??;
    Some((tun.sent, tun.got))
}

/// xray starts whether or not the server works, so a dead one or a wrong
/// config looks connected. Load something small through it, and say so if
/// nothing comes back. Once it works, the note goes and the watching ends.
async fn watch_answers(app: AppHandle, start: Status) {
    let Status::Connected {
        since: began,
        profile_id,
        ..
    } = start
    else {
        return;
    };
    let started = Instant::now();
    let (openvpn, settings) = {
        let state = app.state::<AppState>();
        lesson::began(&state, &profile_id);
        let d = state.data.lock().unwrap();
        let p = d.profiles.iter().find(|p| p.id == profile_id);
        (
            p.is_some_and(|p| p.kind == profile::Kind::Openvpn),
            d.settings.clone(),
        )
    };
    let Some(client) = way_in(&app, openvpn, &settings).await else {
        return;
    };
    // Counted on phones, where a page that doesn't load isn't proof enough.
    #[cfg(mobile)]
    let before = packets(openvpn).await;
    let mut told = false;
    for turn in 0..20 {
        if turn > 0 {
            tokio::time::sleep(Duration::from_secs(if told { 15 } else { 1 })).await;
        }
        let state = app.state::<AppState>();
        // Turned off in Settings, maybe just now: what it said goes too.
        let wanted = state.data.lock().unwrap().settings.check_server;
        if !wanted && !told {
            return;
        }
        // Both have to fail: a rule or the server can block one of them.
        let mut works = !wanted;
        for page in PAGES {
            if works {
                break;
            }
            works |= client
                .get(page)
                .send()
                .await
                .is_ok_and(|r| r.status().as_u16() == 204);
        }
        #[cfg(mobile)]
        if !works && openvpn {
            let now = packets(true).await;
            let Some(((sent, got), (sent_before, got_before))) = now.zip(before) else {
                return;
            };
            if got > got_before {
                // Something did come back, for this page or for an app.
                works = true;
            } else if sent < sent_before + 5 {
                // Nothing went in, so nothing can be told yet.
                continue;
            }
        }
        if !works {
            // Disconnecting cuts the page off too, and that's no fault of the
            // server: give it a moment to show.
            tokio::time::sleep(Duration::from_secs(1)).await;
            if !openvpn && state.core.lock().unwrap().is_none() {
                return;
            }
        }
        let changed = {
            let mut now = state.status.lock().unwrap();
            let Status::Connected { since, warning, .. } = &mut *now else {
                return;
            };
            if *since != began {
                return;
            }
            let before = warning.clone();
            if works && before.as_deref() == Some(SILENT) {
                *warning = None;
            } else if !works && before.is_none() {
                *warning = Some(SILENT.into());
            }
            (*warning != before).then(|| now.clone())
        };
        // Once for each connection.
        // For OpenVPN connecting itself already said so.
        if works && wanted && !told && !openvpn {
            let took = started.elapsed().as_millis() as u32;
            rank::saw(&state, &[(profile_id.clone(), rank::Seen::Connected(took))]);
        } else if !works && !told && online() {
            rank::saw(&state, &[(profile_id.clone(), rank::Seen::Failed)]);
        }
        if works && !told {
            tauri::async_runtime::spawn(lesson::send(app.clone(), client.clone(), true));
        }
        if let Some(status) = changed {
            let _ = app.emit("status", status);
            #[cfg(mobile)]
            let _ = tauri::async_runtime::spawn_blocking(move || mobile::silent(!works)).await;
        }
        if works {
            return;
        }
        told = true;
    }
}

/// Lets paired devices use this connection, if there are any and the
/// connection may be shared, giving the port they reach it at.
fn share_with(state: &AppState, no_share: bool, settings: &mut Settings) -> Option<u16> {
    if no_share {
        // A panel that doesn't allow sharing: the network's proxy neither.
        settings.share = false;
        return None;
    }
    if !settings.share_paired {
        return None;
    }
    let mut share = state.data.lock().unwrap().pairing.share(0)?;
    share.clients.retain(|(id, _)| !pairing::stopped(id));
    if share.clients.is_empty() {
        return None;
    }
    let port = free_share_port()?;
    settings.paired = Some(pairing::Share { port, ..share });
    Some(port)
}

/// The usual port for paired devices, or another when a program has it.
fn free_share_port() -> Option<u16> {
    use std::net::{TcpListener, UdpSocket};
    let free = |p: u16| {
        let tcp = TcpListener::bind(("0.0.0.0", p)).ok()?;
        let port = tcp.local_addr().ok()?.port();
        UdpSocket::bind(("0.0.0.0", port)).ok()?;
        Some(port)
    };
    free(pairing::SHARE_PORT).or_else(|| (0..5).find_map(|_| free(0)))
}

/// Whether the system has a way out to the internet at all: a route that
/// could reach a public address. Sends nothing, so it answers at once, where
/// a connection attempt without a network would wait out its timeout.
fn online() -> bool {
    use std::net::UdpSocket;
    let v4 = UdpSocket::bind(("0.0.0.0", 0)).and_then(|s| s.connect(("1.1.1.1", 53)));
    let v6 = UdpSocket::bind(("::", 0)).and_then(|s| s.connect(("2606:4700:4700::1111", 53)));
    v4.is_ok() || v6.is_ok()
}

#[tauri::command]
async fn disconnect(hold: Option<bool>, app: AppHandle) -> Result<Status, String> {
    let handle = app.clone();
    let stopped = tauri::async_runtime::spawn_blocking(move || {
        let hold = hold.unwrap_or(false);
        let stopped = shutdown(&handle.state::<AppState>(), hold);
        #[cfg(desktop)]
        if !hold {
            return stopped.and(guard::lower(&handle));
        }
        stopped
    })
    .await
    .map_err(|e| e.to_string())?;
    tray::sync(&app);
    let h = app.clone();
    tauri::async_runtime::spawn(async move { usage::report(&h).await });
    if let Err(e) = stopped {
        let _ = app.emit("status", Status::Disconnected);
        return Err(e);
    }
    Ok(Status::Disconnected)
}

#[tauri::command]
fn status(state: State<AppState>) -> Status {
    state.status.lock().unwrap().clone()
}

/// How an installer asks a running Leonida to quit.
const QUIT: &str = "--quit";

/// The window that's waiting for the old one to close, by its activity.
#[cfg(target_os = "android")]
static NEXT_ACTIVITY: Mutex<Option<i32>> = Mutex::new(None);

/// Whether the old window's page is cleaned up. Both pages have the same name,
/// so cleaning up later would take the new one's files away.
#[cfg(target_os = "android")]
static CLEANED: AtomicBool = AtomicBool::new(false);

/// For [`Java_com_leonida_app_MainActivity_closed`], which has no app to ask.
#[cfg(target_os = "android")]
static CLOSING: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

/// MainActivity calls this once a closed window's page is cleaned up.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_leonida_app_MainActivity_closed(
    _env: *mut std::ffi::c_void,
    _activity: *mut std::ffi::c_void,
) {
    CLEANED.store(true, Ordering::SeqCst);
    if let Some(app) = CLOSING.get() {
        let next = app.clone();
        let _ = app.run_on_main_thread(move || open_next(&next));
    }
}

/// Fills the waiting window, once nothing is left of the old one.
#[cfg(target_os = "android")]
fn open_next(app: &AppHandle) {
    if app.get_webview_window("main").is_some() || !CLEANED.load(Ordering::SeqCst) {
        return;
    }
    let next = NEXT_ACTIVITY.lock().ok().and_then(|mut n| n.take());
    if let Some(id) = next {
        open_page(app, id);
    }
}

/// Puts Leonida's page in a window Android opened.
#[cfg(target_os = "android")]
fn open_page(app: &AppHandle, activity: i32) {
    let Some(config) = app.config().app.windows.first() else {
        return;
    };
    CLEANED.store(false, Ordering::SeqCst);
    let built = tauri::WebviewWindowBuilder::from_config(app, config)
        .map(|b| b.activity_id(activity))
        .and_then(|b| b.build());
    if let Err(e) = built {
        eprintln!("Couldn't open Leonida again: {e}");
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if tunnel::run_helper() {
        return;
    }
    // ring rather than aws-lc-rs: aws-lc-rs needs CMake and NASM to build on Windows.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    // Opening Leonida again brings back the running one, and hands it any
    // sign-in link it was opened with. Has to be the first plugin.
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if args.iter().any(|a| a == QUIT) {
                app.state::<AppState>()
                    .replacing
                    .store(true, Ordering::SeqCst);
                app.exit(0);
            } else {
                tray::show(app);
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(mobile)]
    let builder = builder
        .plugin(mobile::init())
        .plugin(tauri_plugin_barcode_scanner::init());
    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        .manage(AppState::default())
        .manage(updates::Updates::default())
        .setup(|app| {
            if std::env::args().any(|a| a == QUIT) {
                // There's no other one to quit.
                std::process::exit(0);
            }
            {
                use tauri_plugin_deep_link::DeepLinkExt;
                // Installers register leonida:// too; this covers copies
                // that weren't installed.
                #[cfg(any(windows, target_os = "linux"))]
                let _ = app.deep_link().register_all();
                // A development build is a console program; started through
                // a hidden console, a link doesn't flash a terminal.
                #[cfg(all(windows, debug_assertions))]
                if let Ok(exe) = std::env::current_exe() {
                    use std::os::windows::process::CommandExt;
                    let _ = std::process::Command::new("reg")
                        .args([
                            "add",
                            r"HKCU\Software\Classes\leonida\shell\open\command",
                            "/ve",
                            "/f",
                            "/d",
                            &format!("conhost.exe --headless \"{}\" \"%1\"", exe.display()),
                        ])
                        .creation_flags(0x0800_0000)
                        .status();
                }
                let h = app.handle().clone();
                app.deep_link().on_open_url(move |e| {
                    for u in e.urls() {
                        open_link(&h, u.as_str());
                    }
                });
                if let Ok(Some(urls)) = app.deep_link().get_current()
                    && let Some(u) = urls.first()
                {
                    *app.state::<AppState>().link.lock().unwrap() = Some(u.to_string());
                }
            }
            #[cfg(target_os = "android")]
            quick::app_runs(app.handle());
            let state = app.state::<AppState>();
            if let Ok(dir) = app.path().app_data_dir() {
                let path = dir.join("state.json");
                if let Some(mut saved) = read_saved(&path) {
                    // Added before Leonida read an OpenVPN profile's own name.
                    for p in &mut saved.profiles {
                        if p.kind == profile::Kind::Openvpn
                            && p.subscription_id.is_none()
                            && p.host.as_ref() == Some(&p.name)
                            && let Some(name) = profile::openvpn_name(&p.raw)
                        {
                            p.name = name;
                        }
                    }
                    *state.data.lock().unwrap() = saved;
                }
                *state.path.lock().unwrap() = Some(path);
                if state.data.lock().unwrap().pairing.ensure() {
                    state.save();
                }
                // Left on by a Leonida that stopped without turning it off,
                // like on a PC that shut off while connected.
                let (left, http) = {
                    let mut d = state.data.lock().unwrap();
                    (d.proxy_port.take(), d.settings.http_port)
                };
                if left.is_some() {
                    state.save();
                }
                std::thread::spawn(move || {
                    // First, as an xray still behind the proxy keeps it on.
                    #[cfg(all(unix, desktop))]
                    engine::end_leftover(&dir);
                    sysproxy::clean_up(left.unwrap_or(http), left.is_some());
                    openvpn::end_leftover(&dir);
                    openvpn::install_on_start(&dir)
                });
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
            if std::env::args().any(|a| a == autostart::HIDDEN) && tray::exists(app.handle()) {
                state.start_hidden.store(true, Ordering::SeqCst);
            }
            watch_core(app.handle().clone());
            #[cfg(desktop)]
            guard::adopt(app.handle());
            theme::watch(app.handle());
            updates::spawn(app.handle());
            leo::start(app.handle());
            // Only once there's something to answer: a computer's firewall
            // would ask about Leonida for nothing, and on a phone the port
            // tells other apps that it's here.
            let answers = {
                let d = state.data.lock().unwrap();
                (cfg!(mobile) && d.settings.share) || !d.pairing.devices.is_empty()
            };
            if answers {
                answer_devices(app.handle());
            }
            usage::spawn(app.handle().clone());
            #[cfg(desktop)]
            notice::spawn(app.handle().clone());
            Ok(())
        })
        // Closing the window can keep Leonida running in the tray.
        .on_window_event(|window, event| {
            let app = window.app_handle();
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && tray::exists(app)
                && match settings_of(app).on_close {
                    OnClose::Tray => true,
                    OnClose::Quit => false,
                }
            {
                api.prevent_close();
                let _ = window.hide();
                tray::say_its_running(app);
            }
        })
        .invoke_handler(guarded(tauri::generate_handler![
            get_pairing,
            open_pairing,
            pairing_status,
            close_pairing,
            pair_device,
            forget_device,
            notice::panel_asks,
            notice::panel_answer,
            rename_device,
            find_devices,
            devices_using,
            stop_sharing_with,
            through_device,
            feel,
            hotspot_address,
            saving,
            #[cfg(mobile)]
            traffic,
            #[cfg(mobile)]
            trail,
            held,
            take_shortcut,
            rank::rank_servers,
            leo::model_state,
            networks,
            leo::get_model,
            #[cfg(mobile)]
            scan_qr,
            #[cfg(mobile)]
            scan_image,
            #[cfg(mobile)]
            stop_scan,
            #[cfg(mobile)]
            find_countries,
            #[cfg(mobile)]
            exit_country,
            #[cfg(mobile)]
            opened_file,
            pick_server,
            leo_share,
            near_devices,
            picked_server,
            find_phone,
            download_update,
            pause_update,
            show_window,
            get_state,
            import_text,
            vault::export_profiles,
            vault::import_file,
            remove_profile,
            add_chain,
            add_subscription,
            panel_login,
            panel_password,
            take_link,
            refresh_subscription,
            remove_subscription,
            ping_all,
            connect,
            forget_login,
            get_settings,
            set_settings,
            safety::check_safety,
            safety::safety_reports,
            apply_live,
            default_settings,
            open_logs,
            open_page_of,
            list_apps,
            ready,
            update_state,
            check_update,
            install_update,
            disconnect,
            status
        ]))
        .build(tauri::generate_context!())
        .expect("error while building Leonida")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                tray::show(app);
            }
            // On a phone, swiping Leonida away from recent apps closes its
            // only window. The VPN's notification keeps the app running, so
            // keep going, and open the page again when Leonida is opened.
            #[cfg(target_os = "android")]
            match &event {
                tauri::RunEvent::ExitRequested {
                    code: None, api, ..
                } => {
                    api.prevent_exit();
                    open_next(app);
                }
                tauri::RunEvent::ActivityRequested { activity_id, .. } => {
                    // Android can open a new window before the old one is gone,
                    // or right as it goes, like after an update.
                    if let Ok(mut next) = NEXT_ACTIVITY.lock() {
                        *next = Some(*activity_id);
                    }
                    let _ = CLOSING.set(app.clone());
                    open_next(app);
                }
                _ => {}
            }
            // Never leave the system proxy pointing at a dead port.
            if let tauri::RunEvent::Exit = event {
                let _ = shutdown(&app.state::<AppState>(), false);
                #[cfg(desktop)]
                let _ = guard::lower(app);
                close_helper(&app.state::<AppState>());
                // Nobody's using it now, so it's a good time to update.
                if !app.state::<AppState>().replacing.load(Ordering::SeqCst)
                    && let Err(e) = updates::install(app, false)
                {
                    eprintln!("Update: {e}");
                }
            }
        });
}

#[cfg(test)]
mod saving {
    use super::*;

    #[test]
    fn survives_a_cut_short_file() {
        let dir = std::env::temp_dir().join(format!("leonida-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        let mut s = Saved {
            proxy_port: Some(10809),
            ..Default::default()
        };
        write_safely(&path, &serde_json::to_vec(&s).unwrap()).unwrap();
        s.proxy_port = Some(10810);
        write_safely(&path, &serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(read_saved(&path).unwrap().proxy_port, Some(10810));
        // Power lost halfway through a write that didn't go through the
        // safe way: the copy beside it is read.
        std::fs::write(&path, b"{\"profiles\": [").unwrap();
        assert_eq!(read_saved(&path).unwrap().proxy_port, Some(10809));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
