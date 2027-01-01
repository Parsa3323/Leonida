//! Android's VPN, run by the app's Kotlin side (`VpnPlugin`). It makes the
//! tunnel and hands its descriptor here, and xray reads and writes it.

use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{Manager, Wry};

static VPN: OnceLock<PluginHandle<Wry>> = OnceLock::new();

/// Set while cleaning up after the VPN ended on Android's side, so the
/// clean-up doesn't stop it again.
pub static ENDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("leonida")
        .setup(|app, api| {
            if let Ok(dir) = app.path().app_data_dir() {
                let _ = std::fs::create_dir_all(&dir);
                keyring::set_default_credential_builder(Box::new(secrets::Store(dir.clone())));
                let _ = crate::engine::DATA.set(dir);
            }
            #[cfg(target_os = "android")]
            {
                let handle = api.register_android_plugin("com.leonida.app", "VpnPlugin")?;
                let _ = VPN.set(handle);
                let app = app.clone();
                // Off the main thread, which the Kotlin side answers on.
                std::thread::spawn(move || watch(app));
            }
            #[cfg(not(target_os = "android"))]
            let _ = api;
            Ok(())
        })
        .build()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Start<'a> {
    name: &'a str,
    mtu: u32,
    dns: &'a [String],
    /// "all", "only" or "except", for `apps`.
    mode: &'a str,
    apps: &'a [String],
    /// An OpenVPN profile to run instead, with its login.
    #[serde(skip_serializing_if = "str::is_empty")]
    openvpn: &'a str,
    username: &'a str,
    password: &'a str,
    key_password: &'a str,
    /// Seconds to wait for OpenVPN to connect.
    timeout: u64,
    /// OpenVPN's apps can change while it's connected.
    live: bool,
}

/// Why OpenVPN on the phone didn't connect.
pub enum OpenvpnError {
    /// It needs the login, or the key's password, or got a wrong one.
    Login {
        key: bool,
        message: String,
    },
    Other(String),
}

/// Run an OpenVPN profile through Android's VPN. Blocks until it's connected.
pub fn openvpn(
    config: &str,
    name: &str,
    creds: &crate::credentials::Credentials,
    dns: &[String],
    mode: &str,
    apps: &[String],
    settings: &crate::settings::Settings,
) -> Result<(), OpenvpnError> {
    let vpn = VPN
        .get()
        .ok_or_else(|| OpenvpnError::Other("This phone can't make a VPN".into()))?;
    vpn.run_mobile_plugin::<Started>(
        "start",
        Start {
            name,
            mtu: 1500,
            dns,
            mode,
            apps,
            openvpn: config,
            username: &creds.username,
            password: &creds.password,
            key_password: &creds.key_password,
            timeout: settings.ovpn_timeout,
            live: settings.live_changes,
        },
    )
    .map(|_| ())
    .map_err(|e| match e {
        tauri::plugin::mobile::PluginInvokeError::InvokeRejected(r) => {
            let message = r.message.unwrap_or_else(|| "OpenVPN didn't connect".into());
            match r.code.as_deref() {
                Some("login") => OpenvpnError::Login {
                    key: false,
                    message,
                },
                Some("key") => OpenvpnError::Login { key: true, message },
                _ => OpenvpnError::Other(message),
            }
        }
        e => OpenvpnError::Other(e.to_string()),
    })
}

#[derive(Deserialize)]
struct Started {
    fd: i32,
}

/// Ask Android for the VPN, asking the user first if they haven't allowed
/// it yet. Blocks. Returns the tunnel's descriptor, or with `live` one that
/// stays when the tunnel changes.
pub fn start(
    name: &str,
    mtu: u32,
    dns: &[String],
    mode: &str,
    apps: &[String],
    live: bool,
) -> Result<i32, String> {
    let vpn = VPN.get().ok_or("This phone can't make a VPN")?;
    vpn.run_mobile_plugin::<Started>(
        "start",
        Start {
            name,
            mtu,
            dns,
            mode,
            apps,
            openvpn: "",
            username: "",
            password: "",
            key_password: "",
            timeout: 0,
            live,
        },
    )
    .map(|s| s.fd)
    .map_err(|e| match e {
        tauri::plugin::mobile::PluginInvokeError::InvokeRejected(r) => {
            r.message.unwrap_or_else(|| "The VPN didn't start".into())
        }
        e => e.to_string(),
    })
}

/// Open the VPN's tunnel again with other apps in it, while it stays up.
/// Blocks. Returns a descriptor for xray to start again on, or -1 when it goes on
/// with what it has.
pub fn reopen(
    name: &str,
    mtu: u32,
    dns: &[String],
    mode: &str,
    apps: &[String],
) -> Result<i32, String> {
    #[derive(Serialize)]
    struct Reopen<'a> {
        name: &'a str,
        mtu: u32,
        dns: &'a [String],
        mode: &'a str,
        apps: &'a [String],
    }
    let vpn = VPN.get().ok_or("This phone can't make a VPN")?;
    vpn.run_mobile_plugin::<Started>(
        "reopen",
        Reopen {
            name,
            mtu,
            dns,
            mode,
            apps,
        },
    )
    .map(|s| s.fd)
    .map_err(|e| match e {
        tauri::plugin::mobile::PluginInvokeError::InvokeRejected(r) => r
            .message
            .unwrap_or_else(|| "Android didn't change the VPN".into()),
        e => e.to_string(),
    })
}

/// Other apps in OpenVPN's tunnel, while OpenVPN keeps running. Blocks.
pub fn change_openvpn(mode: &str, apps: &[String]) -> Result<(), String> {
    #[derive(Serialize)]
    struct Change<'a> {
        mode: &'a str,
        apps: &'a [String],
    }
    let vpn = VPN.get().ok_or("This phone can't make a VPN")?;
    vpn.run_mobile_plugin::<Started>("change", Change { mode, apps })
        .map(drop)
        .map_err(|e| match e {
            tauri::plugin::mobile::PluginInvokeError::InvokeRejected(r) => r
                .message
                .unwrap_or_else(|| "Android didn't change the VPN".into()),
            e => e.to_string(),
        })
}

/// Bytes received and sent, only ever growing.
#[derive(Serialize, Deserialize, Default)]
pub struct Traffic {
    pub down: i64,
    up: i64,
}

/// What Leonida has carried so far. Blocks.
pub fn traffic() -> Option<Traffic> {
    VPN.get()?.run_mobile_plugin("traffic", ()).ok()
}

/// What it had carried a while ago: how long ago in ms, and the bytes then.
#[derive(Serialize, Deserialize)]
pub struct Note {
    ago: i64,
    down: i64,
    up: i64,
}

/// The last two minutes of the connection, oldest first. Blocks.
pub fn trail() -> Vec<Note> {
    #[derive(Deserialize)]
    struct Trail {
        notes: Vec<Note>,
    }
    VPN.get()
        .and_then(|vpn| vpn.run_mobile_plugin::<Trail>("trail", ()).ok())
        .map(|t| t.notes)
        .unwrap_or_default()
}

/// The battery saver, on or off.
pub fn battery_saver(on: bool) {
    #[derive(Serialize)]
    struct Battery {
        on: bool,
    }
    if let Some(vpn) = VPN.get() {
        let _ = vpn.run_mobile_plugin::<serde_json::Value>("battery", Battery { on });
    }
}

/// Whether apps may only use the internet through the VPN. With a server's
/// name, connecting to it starts, so they're blocked from now on. Blocks.
pub fn block(on: bool, name: Option<&str>) {
    #[derive(Serialize)]
    struct Block<'a> {
        on: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<&'a str>,
    }
    if let Some(vpn) = VPN.get() {
        let _ = vpn.run_mobile_plugin::<serde_json::Value>("block", Block { on, name });
    }
}

/// Everything is blocked now, as the VPN isn't on.
pub static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The battery in words while Leonida saves it, or "".
pub static SAVING: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// How the connection is shared: whether the hotspot may use it, and this
/// device's id, which paired devices name when they use it.
pub static SHARED: std::sync::Mutex<Option<(bool, String)>> = std::sync::Mutex::new(None);

/// For the connection's notification: twice the paired devices using the
/// connection, plus one when it's offered on the hotspot.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_leonida_app_Native_sharing(
    _: jni::JNIEnv,
    _: jni::objects::JObject,
) -> jni::sys::jint {
    let shared = SHARED.lock().unwrap().clone();
    shared.map_or(0, |(hotspot, me)| {
        crate::pairing::users(&me).len() as jni::sys::jint * 2 + jni::sys::jint::from(hotspot)
    })
}

/// Hear when the VPN ends without Leonida asking: the notification's
/// Disconnect button, or another VPN taking over.
fn watch(app: tauri::AppHandle) {
    #[derive(Serialize)]
    struct Watch {
        handler: tauri::ipc::Channel<serde_json::Value>,
    }
    #[derive(Deserialize, Default)]
    struct Stopped {
        #[serde(default)]
        why: String,
        /// Set instead when a widget or the tile connected without the app:
        /// the folder with the saved connection.
        #[serde(default)]
        quick: Option<String>,
        /// Set instead when it starts or stops saving battery.
        #[serde(default)]
        saving: Option<String>,
        /// Set instead when it starts or stops blocking everything.
        #[serde(default)]
        held: Option<bool>,
        /// Set instead when things go out but nothing comes back.
        #[serde(default)]
        stuck: bool,
        /// Set instead when xray has to reach the server again.
        #[serde(default)]
        renew: bool,
        /// Set instead when a critical update's install got a step further.
        #[serde(default)]
        critical: bool,
    }
    let handler = tauri::ipc::Channel::new(move |body| {
        let said = match body {
            tauri::ipc::InvokeResponseBody::Json(s) => {
                serde_json::from_str::<Stopped>(&s).unwrap_or_default()
            }
            _ => Stopped::default(),
        };
        // This runs on Android's main thread, which stopping the VPN waits
        // on, so the clean-up goes elsewhere.
        let app = app.clone();
        if let Some(words) = said.saving {
            SAVING.lock().unwrap().clone_from(&words);
            let _ = tauri::Emitter::emit(&app, "saving", words);
            return Ok(());
        }
        if let Some(on) = said.held {
            HELD.store(on, std::sync::atomic::Ordering::SeqCst);
            let _ = tauri::Emitter::emit(&app, "held", on);
            return Ok(());
        }
        if said.renew {
            std::thread::spawn(move || crate::renew(&app));
            return Ok(());
        }
        if said.critical {
            std::thread::spawn(move || crate::updates::refresh(&app));
            return Ok(());
        }
        if said.stuck {
            tauri::async_runtime::spawn(async move { crate::move_on(&app).await });
            return Ok(());
        }
        std::thread::spawn(move || match said.quick {
            Some(dir) => crate::adopt_quick(&app, std::path::Path::new(&dir)),
            None => crate::vpn_ended(&app, &said.why),
        });
        Ok(())
    });
    if let Some(vpn) = VPN.get() {
        let _ = vpn.run_mobile_plugin::<serde_json::Value>("watch", Watch { handler });
    }
    // So the tile's server box finds the saved servers before a connection.
    if let Some(dir) = crate::engine::DATA.get() {
        remember(dir);
    }
}

/// Tells the Kotlin side where the saved connection is, for the widgets and
/// the tile.
pub fn remember(dir: &std::path::Path) {
    #[derive(Serialize)]
    struct Remember<'a> {
        dir: &'a str,
    }
    if let Some(vpn) = VPN.get() {
        let _ = vpn.run_mobile_plugin::<serde_json::Value>(
            "remember",
            Remember {
                dir: &dir.to_string_lossy(),
            },
        );
    }
}

/// The phone's apps that use the internet, to pick for the tunnel.
pub fn apps() -> Vec<crate::settings::App> {
    #[derive(Deserialize)]
    struct Apps {
        apps: Vec<crate::settings::App>,
    }
    VPN.get()
        .and_then(|vpn| vpn.run_mobile_plugin::<Apps>("apps", ()).ok())
        .map(|a| a.apps)
        .unwrap_or_default()
}

/// The shortcut Leonida was opened with from its icon, once.
pub fn shortcut() -> Option<String> {
    #[derive(Deserialize)]
    struct Shortcut {
        what: String,
    }
    VPN.get()
        .and_then(|vpn| vpn.run_mobile_plugin::<Shortcut>("shortcut", ()).ok())
        .map(|s| s.what)
        .filter(|w| !w.is_empty())
}

fn said(e: tauri::plugin::mobile::PluginInvokeError) -> String {
    match e {
        tauri::plugin::mobile::PluginInvokeError::InvokeRejected(r) => {
            r.message.unwrap_or_default()
        }
        e => e.to_string(),
    }
}

/// What a QR code says, once the camera sees one. Blocks until then, or
/// until [`stop_scan`].
pub fn scan() -> Result<String, String> {
    read_code("scan")
}

/// What a QR code in a picture says, once one is picked, or "" when none is.
pub fn scan_image() -> Result<String, String> {
    read_code("scanImage")
}

fn read_code(how: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Found {
        what: String,
    }
    let vpn = VPN.get().ok_or("Leonida couldn't open the camera")?;
    vpn.run_mobile_plugin::<Found>(how, ())
        .map(|f| f.what)
        .map_err(said)
}

pub fn stop_scan() {
    if let Some(vpn) = VPN.get() {
        let _ = vpn.run_mobile_plugin::<serde_json::Value>("scanStop", ());
    }
}

/// A file opened with Leonida from another app.
#[derive(Serialize, Deserialize)]
pub struct Opened {
    name: String,
    text: String,
    /// A `.leonida` file's bytes, as base64.
    #[serde(default)]
    data: String,
}

/// Saves a file to the phone's Downloads. Returns where.
pub fn save_file(name: &str, data: &str) -> Result<String, String> {
    #[derive(Serialize)]
    struct File<'a> {
        name: &'a str,
        data: &'a str,
    }
    #[derive(Deserialize)]
    struct Saved {
        what: String,
    }
    let vpn = VPN.get().ok_or("The file couldn't be saved")?;
    vpn.run_mobile_plugin::<Saved>("saveFile", File { name, data })
        .map(|s| s.what)
        .map_err(said)
}

pub fn opened_file() -> Result<Opened, String> {
    let vpn = VPN.get().ok_or("Leonida couldn't read this file")?;
    vpn.run_mobile_plugin::<Opened>("openedFile", ())
        .map_err(said)
}

/// The server picked in the app, for the widgets and the tile.
pub fn pick(id: &str) {
    #[derive(Serialize)]
    struct Pick<'a> {
        id: &'a str,
    }
    if let Some(vpn) = VPN.get() {
        let _ = vpn.run_mobile_plugin::<serde_json::Value>("pick", Pick { id });
    }
}

/// The server picked in the servers widget, or in the app before.
pub fn picked() -> Option<String> {
    #[derive(Deserialize)]
    struct Picked {
        what: String,
    }
    VPN.get()
        .and_then(|vpn| vpn.run_mobile_plugin::<Picked>("picked", ()).ok())
        .map(|s| s.what)
        .filter(|w| !w.is_empty())
}

/// The page has drawn its first frame: let the splash screen go.
pub fn ready() {
    // Off the calling thread, which may be the one Android answers on.
    std::thread::spawn(|| {
        if let Some(vpn) = VPN.get() {
            let _ = vpn.run_mobile_plugin::<serde_json::Value>("ready", ());
        }
    });
}

/// The VPN's interface, and the packets that went in and came out of it.
#[derive(Deserialize)]
pub struct Tun {
    pub name: String,
    pub sent: i64,
    pub got: i64,
}

/// Blocks.
pub fn tun() -> Option<Tun> {
    VPN.get()?.run_mobile_plugin("tun", ()).ok()
}

/// "vpn" or "mobile" while the phone's internet is one of these.
pub fn network() -> Option<&'static str> {
    #[derive(Deserialize)]
    struct Network {
        vpn: bool,
        mobile: bool,
    }
    let now = VPN
        .get()?
        .run_mobile_plugin::<Network>("network", ())
        .ok()?;
    if now.vpn {
        Some("vpn")
    } else {
        now.mobile.then_some("mobile")
    }
}

/// The phone's address on its hotspot, if it's on.
pub fn hotspot() -> Option<String> {
    #[derive(Deserialize)]
    struct Hotspot {
        address: Option<String>,
    }
    VPN.get()?
        .run_mobile_plugin::<Hotspot>("hotspot", ())
        .ok()?
        .address
}

/// A notification that nothing gets through, or takes it away again.
pub fn silent(on: bool) {
    #[derive(Serialize)]
    struct Silent {
        on: bool,
    }
    if let Some(vpn) = VPN.get() {
        let _ = vpn.run_mobile_plugin::<serde_json::Value>("silent", Silent { on });
    }
}

/// A notification that opens Leonida.
pub fn notify(title: &str, body: &str) {
    #[derive(Serialize)]
    struct Notify<'a> {
        title: &'a str,
        body: &'a str,
    }
    if let Some(vpn) = VPN.get() {
        let _ = vpn.run_mobile_plugin::<serde_json::Value>("notify", Notify { title, body });
    }
}

/// Hands over what panels ask, and the accounts to look for more with while
/// Leonida is closed. Says whether the phone shows them.
pub fn panel_asks(
    accounts: &[(String, String, String)],
    asks: &[crate::notice::Ask],
    dir: &std::path::Path,
) -> bool {
    #[derive(Serialize)]
    struct Asks {
        accounts: String,
        asks: String,
        dir: String,
    }
    #[derive(Deserialize)]
    struct Shown {
        shown: bool,
    }
    let accounts: Vec<_> = accounts
        .iter()
        .map(|(sub, url, _)| serde_json::json!({ "sub": sub, "url": url }))
        .collect();
    let given = Asks {
        accounts: serde_json::json!(accounts).to_string(),
        asks: serde_json::json!(asks).to_string(),
        dir: dir.to_string_lossy().into_owned(),
    };
    VPN.get()
        .and_then(|vpn| vpn.run_mobile_plugin::<Shown>("panelAsks", given).ok())
        .is_some_and(|s| s.shown)
}

/// Where an update's download is, kept by Android across restarts.
#[derive(Deserialize)]
pub struct UpdateStatus {
    pub version: String,
    /// downloading, paused, done or failed; empty when there's none.
    pub state: String,
    /// 0 to 1, or below 0 while the size isn't known yet.
    pub progress: f32,
    pub path: String,
    /// One that can't wait: it installs by itself.
    #[serde(default)]
    pub critical: bool,
    /// How far installing a critical one is: waiting, installing, allow,
    /// tap or failed.
    #[serde(default)]
    pub stage: String,
}

/// Start downloading an update in its own notification, which goes on after
/// Leonida closes.
/// A small update is tried first, if there is one.
pub fn update_start(
    url: &str,
    version: &str,
    critical: bool,
    small: Option<&crate::delta::Delta>,
) -> Result<(), String> {
    #[derive(Serialize)]
    struct Start<'a> {
        url: &'a str,
        version: &'a str,
        critical: bool,
        delta: &'a str,
        signature: &'a str,
    }
    let vpn = VPN.get().ok_or("This phone can't download updates")?;
    vpn.run_mobile_plugin::<serde_json::Value>(
        "updateStart",
        Start {
            url,
            version,
            critical,
            delta: small.map_or("", |d| &d.url),
            signature: small.map_or("", |d| &d.signature),
        },
    )
    .map(drop)
    .map_err(|e| e.to_string())
}

/// Pause, resume, forget or, for a critical one, install the update.
pub fn update_do(what: &str) -> Result<(), String> {
    let vpn = VPN.get().ok_or("This phone can't download updates")?;
    vpn.run_mobile_plugin::<serde_json::Value>(what, ())
        .map(drop)
        .map_err(|e| e.to_string())
}

/// How critical the update to `version` is, 0 for not at all. The widgets and
/// the tile keep to it too, also without Leonida's page.
pub fn update_level(level: u8, version: &str) {
    #[derive(Serialize)]
    struct Now<'a> {
        level: u8,
        version: &'a str,
    }
    if let Some(vpn) = VPN.get() {
        let _ = vpn.run_mobile_plugin::<serde_json::Value>("updateLevel", Now { level, version });
    }
}

pub fn update_status() -> Option<UpdateStatus> {
    VPN.get()?
        .run_mobile_plugin::<UpdateStatus>("updateStatus", ())
        .ok()
}

/// Hand a downloaded APK to Android's installer.
pub fn install(path: &std::path::Path) -> Result<(), String> {
    #[derive(Serialize)]
    struct Install<'a> {
        path: &'a str,
    }
    let vpn = VPN.get().ok_or("This phone can't install updates")?;
    vpn.run_mobile_plugin::<serde_json::Value>(
        "install",
        Install {
            path: &path.to_string_lossy(),
        },
    )
    .map(|_| ())
    .map_err(|e| match e {
        tauri::plugin::mobile::PluginInvokeError::InvokeRejected(r) => {
            r.message.unwrap_or_else(|| "The update didn't open".into())
        }
        e => e.to_string(),
    })
}

/// Close the VPN. Fine if it isn't open. `hold` when the user didn't ask for
/// it or another connection follows, so blocked connections stay blocked.
pub fn stop(hold: bool) {
    #[derive(Serialize)]
    struct Stop {
        hold: bool,
    }
    // Android already ended it, and a new connection may be starting there.
    if ENDED.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    if let Some(vpn) = VPN.get() {
        let _ = vpn.run_mobile_plugin::<serde_json::Value>("stop", Stop { hold });
    }
}

/// A haptic the phone plays: tick, press, thud, success, failure or shake.
pub fn feel(kind: &str) {
    if let Some(vpn) = VPN.get() {
        #[derive(serde::Serialize)]
        struct Feel<'a> {
            kind: &'a str,
        }
        let _ = vpn.run_mobile_plugin::<serde_json::Value>("feel", Feel { kind });
    }
}

/// LeoShare over NFC: "offer", "stop", "settings", a "shot" of the page, "fast" and "calm" for the screen, or only how NFC is: "none", "off" or "on".
pub fn leo_share(what: &str, name: &str, text: &str) -> Result<String, String> {
    #[derive(Serialize)]
    struct Ask<'a> {
        what: &'a str,
        name: &'a str,
        text: &'a str,
    }
    #[derive(Deserialize)]
    struct Answer {
        state: String,
    }
    let vpn = VPN.get().ok_or("This phone has no NFC")?;
    vpn.run_mobile_plugin::<Answer>("leo", Ask { what, name, text })
        .map(|a| a.state)
        .map_err(said)
}

/// Other devices on the same network: "ask" the person to allow it, where
/// the phone needs that, "hold" to hear broadcasts and "drop" to stop, or
/// "settings". Returns "on" or "off": whether it's allowed.
pub fn near(what: &str) -> Result<String, String> {
    #[derive(Serialize)]
    struct Ask<'a> {
        what: &'a str,
    }
    #[derive(Deserialize)]
    struct Answer {
        state: String,
    }
    let vpn = VPN.get().ok_or("Leonida isn't ready yet")?;
    vpn.run_mobile_plugin::<Answer>("near", Ask { what })
        .map(|a| a.state)
        .map_err(said)
}

/// Android has no password store that other code can reach, so sign-ins and
/// OpenVPN logins are kept in a file in the app's own folder, which no other
/// app can read.
mod secrets {
    use keyring::credential::{Credential, CredentialApi, CredentialBuilderApi};
    use keyring::{Error, Result};
    use std::any::Any;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Mutex;

    static LOCK: Mutex<()> = Mutex::new(());

    pub struct Store(pub PathBuf);

    struct Secret {
        file: PathBuf,
        key: String,
    }

    fn read(file: &PathBuf) -> BTreeMap<String, String> {
        std::fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn write(file: &PathBuf, all: &BTreeMap<String, String>) -> Result<()> {
        let bytes = serde_json::to_vec(all).map_err(|e| Error::PlatformFailure(Box::new(e)))?;
        let part = file.with_extension("part");
        std::fs::write(&part, bytes)
            .and_then(|()| std::fs::rename(&part, file))
            .map_err(|e| Error::PlatformFailure(Box::new(e)))
    }

    impl CredentialApi for Secret {
        fn set_secret(&self, secret: &[u8]) -> Result<()> {
            let _l = LOCK.lock().unwrap();
            let mut all = read(&self.file);
            let text = String::from_utf8(secret.to_vec())
                .map_err(|e| Error::BadEncoding(e.into_bytes()))?;
            all.insert(self.key.clone(), text);
            write(&self.file, &all)
        }

        fn get_secret(&self) -> Result<Vec<u8>> {
            let _l = LOCK.lock().unwrap();
            read(&self.file)
                .remove(&self.key)
                .map(String::into_bytes)
                .ok_or(Error::NoEntry)
        }

        fn delete_credential(&self) -> Result<()> {
            let _l = LOCK.lock().unwrap();
            let mut all = read(&self.file);
            all.remove(&self.key).ok_or(Error::NoEntry)?;
            write(&self.file, &all)
        }

        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    impl CredentialBuilderApi for Store {
        fn build(&self, _: Option<&str>, service: &str, user: &str) -> Result<Box<Credential>> {
            Ok(Box::new(Secret {
                file: self.0.join("secrets.json"),
                key: format!("{service}/{user}"),
            }))
        }

        fn as_any(&self) -> &dyn Any {
            self
        }
    }
}

/// Opens a page in the browser, or in the app that's for it.
pub fn open_page(url: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Page<'a> {
        url: &'a str,
    }
    let vpn = VPN.get().ok_or("This phone can't open pages")?;
    vpn.run_mobile_plugin::<()>("page", Page { url })
        .map_err(|e| e.to_string())
}
