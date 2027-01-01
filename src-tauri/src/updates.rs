//! Silent background updates for xray-core, OpenVPN (Windows) and Leonida.
//!
//! Checks on start and every 6 hours. A failed check is retried after 2, 4,
//! 12 and 60 minutes. xray is swapped in on the next connect, a new OpenVPN
//! installer waits for the next OpenVPN connect (it needs admin), and Leonida
//! installs when the user clicks, quits, or leaves it idle. A critical
//! Leonida goes its own way: see [`pursue`].

use crate::critical::{self, Critical, Level, Stage};
use crate::{early, engine, openvpn};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// As in tauri.conf.json.
const LATEST: &str = "https://github.com/Parsa3323/Leonida/releases/latest/download/latest.json";
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY_MINUTES: [u64; 4] = [2, 4, 12, 60];
const IDLE_MINUTES: u32 = 5;

pub type Version = (u32, u32, u32);

#[derive(Default)]
pub struct Updates {
    /// How far each running download is, 0 to 1. Empty when there are none.
    downloads: Mutex<Vec<f32>>,
    ready: Mutex<Option<(Update, Got)>>,
    /// Putting a small update together or in place failed, so the whole one it is.
    whole: AtomicBool,
    critical: Mutex<Option<Critical>>,
    /// How far a critical Leonida's own download is.
    critical_progress: Mutex<Option<f32>>,
    /// The person asked to try again now.
    nudge: tokio::sync::Notify,
    /// Look for a new version again now.
    look: tokio::sync::Notify,
}

/// A downloaded Leonida.
enum Got {
    /// What the updater installs: an installer, an archive or an AppImage.
    Whole(Vec<u8>),
    /// The new files wait next to the installed ones, which these were.
    #[cfg(windows)]
    Beside(Vec<String>),
}

#[derive(Clone, PartialEq, Serialize)]
pub struct View {
    /// Average of all running downloads.
    progress: Option<f32>,
    /// A new Leonida is downloaded and can be installed.
    ready: bool,
    /// The new Leonida is one that can't wait.
    critical: Option<Critical>,
}

impl Updates {
    pub fn view(&self) -> View {
        let critical = self.critical.lock().unwrap().clone();
        let d = self.downloads.lock().unwrap();
        View {
            progress: if critical.is_some() {
                *self.critical_progress.lock().unwrap()
            } else {
                (!d.is_empty()).then(|| d.iter().sum::<f32>() / d.len() as f32)
            },
            ready: self.ready.lock().unwrap().is_some(),
            critical,
        }
    }
}

/// Computers download updates by themselves. For a critical one that's
/// waiting to try again, this is now.
pub async fn download(app: &AppHandle) -> Result<(), String> {
    app.state::<Updates>().nudge.notify_waiters();
    Ok(())
}

/// Computers download by themselves, so there's nothing to pause.
pub async fn pause(_: &AppHandle) -> Result<(), String> {
    Ok(())
}

fn emit(app: &AppHandle) {
    let _ = app.emit("update", app.state::<Updates>().view());
}

fn set_progress(app: &AppHandle, slot: usize, value: f32) {
    let updates = app.state::<Updates>();
    let changed = match updates.downloads.lock().unwrap().get_mut(slot) {
        // Whole percents are plenty for a small ring.
        Some(v) if (value * 100.0) as u32 != (*v * 100.0) as u32 => {
            *v = value;
            true
        }
        _ => false,
    };
    if changed {
        emit(app);
    }
}

/// First `a.b.c` in the text.
pub fn parse_version(text: &str) -> Option<Version> {
    text.split(|c: char| !c.is_ascii_digit() && c != '.')
        .find_map(|word| {
            let mut n = word.trim_matches('.').split('.').map(str::parse::<u32>);
            match (n.next(), n.next(), n.next()) {
                (Some(Ok(a)), Some(Ok(b)), Some(Ok(c))) => Some((a, b, c)),
                _ => None,
            }
        })
}

fn client(redirects: bool) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("Leonida/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .redirect(if redirects {
            reqwest::redirect::Policy::default()
        } else {
            reqwest::redirect::Policy::none()
        })
        .build()
        .map_err(|e| e.to_string())
}

/// Where a "latest" link points. Better than the GitHub API, which limits
/// requests per IP and so fails for people who share a VPN server.
async fn redirect_target(url: &str) -> Result<String, String> {
    let res = client(false)?
        .head(url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    res.headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .ok_or_else(|| format!("{url}: HTTP {}", res.status()))
}

async fn fetch(url: &str, mut progress: impl FnMut(f32)) -> Result<Vec<u8>, String> {
    let mut res = client(true)?
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let total = res.content_length();
    let mut out = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        out.extend_from_slice(&chunk);
        if let Some(t) = total.filter(|t| *t > 0) {
            progress(out.len() as f32 / t as f32);
        }
    }
    Ok(out)
}

fn unzip(zip: Vec<u8>, wanted: impl Fn(&str) -> bool) -> Result<Vec<u8>, String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
        if file.name().is_ok_and(|n| wanted(&n)) {
            let mut out = Vec::new();
            file.read_to_end(&mut out).map_err(|e| e.to_string())?;
            return Ok(out);
        }
    }
    Err("File not found in the download".into())
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

// --- xray ---

const XRAY_ASSET: Option<&str> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some("Xray-windows-64.zip")
} else if cfg!(all(windows, target_arch = "aarch64")) {
    Some("Xray-windows-arm64-v8a.zip")
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some("Xray-macos-64.zip")
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("Xray-macos-arm64-v8a.zip")
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("Xray-linux-64.zip")
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some("Xray-linux-arm64-v8a.zip")
} else {
    None
};

async fn check_xray(dir: &Path) -> Result<Option<Version>, String> {
    if XRAY_ASSET.is_none() {
        return Ok(None);
    }
    let to = redirect_target("https://github.com/XTLS/Xray-core/releases/latest").await?;
    let latest = parse_version(&to).ok_or("Unknown xray version")?;
    let dir = dir.to_path_buf();
    let current = blocking(move || Ok(engine::current_version(&dir))).await?;
    Ok((current < Some(latest)).then_some(latest))
}

async fn get_xray(dir: &Path, v: Version, progress: impl FnMut(f32)) -> Result<(), String> {
    let asset = XRAY_ASSET.ok_or("No xray build for this system")?;
    let url = format!(
        "https://github.com/XTLS/Xray-core/releases/download/v{}.{}.{}/{asset}",
        v.0, v.1, v.2
    );
    let zip = fetch(&url, progress).await?;
    let digests = fetch(&format!("{url}.dgst"), |_| {}).await?;
    let digests = String::from_utf8_lossy(&digests).to_lowercase();
    let want = digests
        .lines()
        .find_map(|l| l.strip_prefix("sha2-256="))
        .ok_or("xray has no checksum")?
        .trim()
        .to_string();
    let dir = dir.to_path_buf();
    blocking(move || {
        let got: String = Sha256::digest(&zip)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if got != want {
            return Err("xray checksum mismatch".into());
        }
        let bin = unzip(zip, |n| n == "xray" || n == "xray.exe")?;
        engine::install(&dir, v, &bin)
    })
    .await
}

// --- OpenVPN ---

/// openvpn.net is blocked in some countries, so this uses the Chocolatey
/// package, which carries OpenVPN's own signed installer.
const OPENVPN_PACKAGE: &str = "https://community.chocolatey.org/api/v2/package/openvpn";

async fn check_openvpn(dir: &Path) -> Result<Option<Version>, String> {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Ok(None);
    }
    let dir = dir.to_path_buf();
    let have = blocking(move || {
        let installed = openvpn::installed_version();
        // Not installed yet: the bundled installer comes first.
        Ok(installed.map(|i| openvpn::staged(&dir).map_or(i, |(v, _)| v.max(i))))
    })
    .await?;
    let Some(have) = have else {
        return Ok(None);
    };
    let to = redirect_target(OPENVPN_PACKAGE).await?;
    let file = to.rsplit('/').next().unwrap_or("");
    let latest = file
        .strip_prefix("openvpn.")
        .and_then(parse_version)
        .ok_or("Unknown OpenVPN version")?;
    Ok((latest > have).then_some(latest))
}

async fn get_openvpn(dir: &Path, v: Version, progress: impl FnMut(f32)) -> Result<(), String> {
    let package = fetch(OPENVPN_PACKAGE, progress).await?;
    let dir = dir.to_path_buf();
    blocking(move || {
        let msi = unzip(package, |n| n.ends_with("-amd64.msi"))?;
        openvpn::stage(&dir, v, &msi)
    })
    .await
}

// --- Leonida ---

/// The newest Leonida, if it's newer than this one.
async fn newest(app: &AppHandle) -> Result<Option<Update>, String> {
    // Without a signing key there is nothing to verify an update against.
    let has_key = app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("pubkey"))
        .and_then(|k| k.as_str())
        .is_some_and(|k| !k.is_empty());
    if cfg!(debug_assertions) || !has_key {
        return Ok(None);
    }
    let handle = app.clone();
    let mut builder = app.updater_builder();
    if crate::settings_of(app).early
        && let Some(v) = early::newest(client(true)?).await
        && let Ok(url) = format!("{}/latest.json", early::files(&v)).parse()
        && let Ok(usual) = LATEST.parse()
    {
        // The usual one is next in line, should this one not answer.
        builder = app
            .updater_builder()
            .endpoints(vec![url, usual])
            .map_err(|e| e.to_string())?;
    }
    builder
        .on_before_exit(move || {
            let _ = crate::shutdown(&handle.state::<crate::AppState>(), false);
            let _ = crate::guard::lower(&handle);
        })
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())
}

/// Early releases were turned on or off: what's the newest is another one now.
pub fn early_changed(app: &AppHandle) {
    let updates = app.state::<Updates>();
    if !crate::settings_of(app).early {
        let mut ready = updates.ready.lock().unwrap();
        // Downloaded, but not wanted anymore.
        if ready.as_ref().is_some_and(|(u, _)| u.version.contains('-')) {
            *ready = None;
        }
    }
    emit(app);
    updates.look.notify_one();
    updates.nudge.notify_waiters();
}

/// A critical one is left to [`pursue`].
async fn check_app(app: &AppHandle) -> Result<Option<Update>, String> {
    let found = newest(app).await?;
    Ok(found.filter(|u| critical::needed(&u.raw_json).is_none() && !is_ready(app, &u.version)))
}

fn is_ready(app: &AppHandle, version: &str) -> bool {
    let updates = app.state::<Updates>();
    let ready = updates.ready.lock().unwrap();
    ready.as_ref().is_some_and(|(u, _)| u.version == version)
}

async fn get_app(app: &AppHandle, update: Update, progress: impl FnMut(f32)) -> Result<(), String> {
    tell(
        app,
        &format!("Downloading Leonida {}", update.version),
        "It installs on its own while you're not using Leonida and the VPN is off.",
    );
    fetch_app(app, update, progress).await
}

fn tell(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app.notification().builder().title(title).body(body).show();
}

/// The new release out of what's installed and what changed since. An error
/// here means the whole one is needed.
async fn small(
    app: &AppHandle,
    update: &Update,
    progress: impl FnMut(f32),
) -> Option<Result<Got, String>> {
    if app.state::<Updates>().whole.load(Ordering::SeqCst) {
        return None;
    }
    let delta = crate::delta::find(&update.raw_json, crate::delta::system()?)?;
    // What stopped this download stops the whole one too, and then this is
    // tried again. If only this one is missing, the whole one does it.
    let bytes = fetch(&delta.url, progress).await.ok()?;
    let key = app.config().plugins.0["updater"]["pubkey"]
        .as_str()
        .unwrap_or("")
        .to_string();
    Some(
        blocking(move || {
            crate::delta::check(&bytes, &delta.signature, &key)?;
            let (new, _files) = crate::delta::make(&bytes)?;
            #[cfg(windows)]
            {
                crate::swap::stage(&here()?, &new).map_err(|e| e.to_string())?;
                Ok(Got::Beside(_files))
            }
            #[cfg(target_os = "macos")]
            {
                // The updater unpacks it again, so it's hardly packed.
                let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
                std::io::Write::write_all(&mut gz, &new).map_err(|e| e.to_string())?;
                gz.finish().map(Got::Whole).map_err(|e| e.to_string())
            }
            #[cfg(not(any(windows, target_os = "macos")))]
            Ok(Got::Whole(new))
        })
        .await,
    )
}

/// The folder Leonida is in.
#[cfg(windows)]
fn here() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(exe.parent().ok_or("No folder")?.to_path_buf())
}

/// Download it and keep it, ready to install.
async fn fetch_app(
    app: &AppHandle,
    update: Update,
    mut progress: impl FnMut(f32),
) -> Result<(), String> {
    match small(app, &update, &mut progress).await {
        Some(Ok(got)) => {
            *app.state::<Updates>().ready.lock().unwrap() = Some((update, got));
            return Ok(());
        }
        Some(Err(e)) => {
            eprintln!("Small update: {e}");
            app.state::<Updates>().whole.store(true, Ordering::SeqCst);
        }
        None => {}
    }
    let mut got = 0usize;
    let bytes = update
        .download(
            |n, total| {
                got += n;
                if let Some(t) = total.filter(|t| *t > 0) {
                    progress(got as f32 / t as f32);
                }
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;
    *app.state::<Updates>().ready.lock().unwrap() = Some((update, Got::Whole(bytes)));
    Ok(())
}

/// Install the downloaded Leonida, if there is one. On Windows this ends the
/// process; elsewhere the new version runs from the next start.
pub fn install(app: &AppHandle, restart: bool) -> Result<bool, String> {
    let taken = app.state::<Updates>().ready.lock().unwrap().take();
    let Some((update, got)) = taken else {
        return Ok(false);
    };
    #[cfg(windows)]
    if let Got::Beside(before) = &got {
        let _ = crate::shutdown(&app.state::<crate::AppState>(), false);
        let _ = crate::guard::lower(app);
        crate::close_helper(&app.state::<crate::AppState>());
        let dir = here()?;
        let put = crate::swap::put(&dir, before).map_err(|e| e.to_string());
        if put.is_ok() {
            crate::swap::tell_windows(&dir, &update.version);
        } else {
            // The whole one next, from the start.
            app.state::<Updates>().whole.store(true, Ordering::SeqCst);
            emit(app);
        }
        return put.map(|()| true);
    }
    #[allow(irrefutable_let_patterns)]
    let Got::Whole(bytes) = got else {
        return Ok(false);
    };
    // It runs from the program that's about to be replaced.
    let _ = crate::guard::lower(app);
    crate::close_helper(&app.state::<crate::AppState>());
    let result = update
        .clone()
        .restart_after_install(restart)
        .install(&bytes);
    if result.is_err() {
        // Kept, so trying again doesn't download it again.
        let updates = app.state::<Updates>();
        *updates.ready.lock().unwrap() = Some((update, Got::Whole(bytes)));
        if let Some(c) = updates.critical.lock().unwrap().as_mut() {
            c.stage = Stage::Failed;
        }
    }
    emit(app);
    result.map(|_| true).map_err(|e| e.to_string())
}

/// Install it without being asked, and come back the way Leonida was: in
/// the tray instead of popping up over other work, unless `shown`.
fn install_and_return(app: &AppHandle, shown: bool) {
    let marker = data_dir(app).map(|d| d.join(HIDE));
    if !shown && let Ok(m) = &marker {
        let _ = std::fs::write(m, "");
    }
    match install(app, true) {
        Ok(true) => app.restart(),
        Ok(false) => {}
        Err(e) => eprintln!("Update: {e}"),
    }
    // Only reached when it didn't install.
    if let Ok(m) = marker {
        let _ = std::fs::remove_file(m);
    }
}

// --- critical updates ---

/// How often to look for one, connected or not.
const CRITICAL_EVERY: Duration = Duration::from_secs(60 * 60);
const CRITICAL_RETRY_SECONDS: [u64; 5] = [15, 30, 60, 300, 900];
/// The VPN has to be off this long, so changing servers doesn't count.
const CALM_SECONDS: u32 = 3;
/// Which one was installed already, and how often.
const TRIED: &str = "critical-tried";
/// An install that starts but leaves the old version is tried this often by itself.
const TRIES: usize = 2;

fn set_stage(app: &AppHandle, version: &str, stage: Stage) {
    let now = Some(Critical {
        version: version.to_string(),
        stage,
        level: critical::level(),
    });
    let updates = app.state::<Updates>();
    let changed = {
        let mut c = updates.critical.lock().unwrap();
        let changed = *c != now;
        *c = now;
        changed
    };
    if changed {
        emit(app);
    }
}

/// End the connection, as nothing may use it any more.
async fn end(app: &AppHandle) {
    if let Ok(status) = crate::disconnect(None, app.clone()).await {
        let _ = app.emit("status", status);
    }
    // One that's still being made ends itself.
    tokio::time::sleep(Duration::from_millis(500)).await;
}

fn tries(dir: &Path, version: &str) -> usize {
    std::fs::read_to_string(dir.join(TRIED))
        .map(|t| t.lines().filter(|l| *l == version).count())
        .unwrap_or(0)
}

fn count_try(dir: &Path, version: &str) {
    let text = format!("{version}\n").repeat(tries(dir, version) + 1);
    let _ = std::fs::write(dir.join(TRIED), text);
}

/// Look for a critical Leonida. Once there is one, get it no matter what
/// the VPN does or whether updates are turned off, and install it the
/// moment the VPN is off.
async fn pursue(app: AppHandle) {
    if critical::blocks() {
        app.state::<Updates>().nudge.notify_one();
    }
    // Not when it's blocked already: then there's nothing to wait for.
    let _ = tokio::time::timeout(
        Duration::from_secs(2),
        app.state::<Updates>().nudge.notified(),
    )
    .await;
    let mut failures = 0;
    loop {
        let wait = match chase(&app).await {
            Ok(()) => {
                failures = 0;
                CRITICAL_EVERY
            }
            Err(e) => {
                eprintln!("Critical update: {e}");
                let known = app.state::<Updates>().critical.lock().unwrap().clone();
                // One that's still being looked for hasn't stopped.
                if let Some(c) = known.filter(|c| c.stage != Stage::Looking) {
                    *app.state::<Updates>().critical_progress.lock().unwrap() = None;
                    set_stage(&app, &c.version, Stage::Retrying);
                }
                let last = CRITICAL_RETRY_SECONDS.len() - 1;
                let s = CRITICAL_RETRY_SECONDS[failures.min(last)];
                failures += 1;
                Duration::from_secs(s)
            }
        };
        let updates = app.state::<Updates>();
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = updates.nudge.notified() => {}
        }
    }
}

async fn chase(app: &AppHandle) -> Result<(), String> {
    let dir = data_dir(app)?;
    let updates = app.state::<Updates>();
    let found = newest(app).await?;
    let level = found.as_ref().and_then(|u| critical::needed(&u.raw_json));
    let (Some(update), Some(level)) = (found, level) else {
        let _ = std::fs::remove_file(dir.join(TRIED));
        critical::keep(&dir, None);
        // It was, and isn't any more.
        if updates.critical.lock().unwrap().take().is_some() {
            emit(app);
            crate::tray::sync(app);
        }
        return Ok(());
    };
    let version = update.version.clone();
    critical::keep(&dir, Some((level, &version)));
    crate::tray::sync(app);
    if level == Level::Quarantine {
        end(app).await;
    }
    if !is_ready(app, &version) {
        let first = updates.critical.lock().unwrap().is_none();
        *updates.critical_progress.lock().unwrap() = Some(0.0);
        set_stage(app, &version, Stage::Downloading);
        if first {
            tell(
                app,
                &format!("Critical update: Leonida {version}"),
                match level {
                    Level::Install => {
                        "It's downloading now, and installs by itself as soon as the VPN is off."
                    }
                    Level::Block => {
                        "You can connect again once it's installed, which happens by itself."
                    }
                    Level::Quarantine => {
                        "Leonida is offline until it's installed, which happens by itself."
                    }
                },
            );
        }
        let mut shown = 0;
        fetch_app(app, update, |p| {
            let percent = (p * 100.0) as u32;
            if percent != shown {
                shown = percent;
                *app.state::<Updates>().critical_progress.lock().unwrap() = Some(p);
                emit(app);
            }
        })
        .await?;
        *updates.critical_progress.lock().unwrap() = None;
    }
    if tries(&dir, &version) >= TRIES {
        // It installed twice and this is still the old one: only by hand now.
        set_stage(app, &version, Stage::Failed);
        return Ok(());
    }
    let mut calm = 0;
    while is_ready(app, &version) {
        if crate::is_busy(&app.state::<crate::AppState>()) {
            calm = 0;
            set_stage(app, &version, Stage::Waiting);
            if level >= Level::Block {
                end(app).await;
                continue;
            }
        } else {
            set_stage(app, &version, Stage::Installing);
            calm += 1;
            if calm > CALM_SECONDS {
                count_try(&dir, &version);
                let shown = app
                    .get_webview_window("main")
                    .is_some_and(|w| w.is_visible().unwrap_or(true));
                install_and_return(app, shown);
                // Only reached when it didn't install.
                if !is_ready(app, &version) {
                    return Err("The small update couldn't be put in place".into());
                }
                return Ok(());
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Ok(())
}

// --- schedule ---

/// Check everything, then download whatever is new at the same time.
async fn run(app: &AppHandle) -> Result<(), String> {
    let dir = data_dir(app)?;
    let (xray, ovpn, leonida) = tokio::join!(check_xray(&dir), check_openvpn(&dir), check_app(app));

    let mut errors = Vec::new();
    let mut slots = 0;
    let a = slots;
    let xray = found(xray, &mut errors, &mut slots);
    let b = slots;
    let ovpn = found(ovpn, &mut errors, &mut slots);
    let c = slots;
    let leonida = found(leonida, &mut errors, &mut slots);

    if slots > 0 {
        *app.state::<Updates>().downloads.lock().unwrap() = vec![0.0; slots];
        emit(app);
        let downloads = async {
            tokio::join!(
                async {
                    match xray {
                        Some(v) => get_xray(&dir, v, |p| set_progress(app, a, p)).await,
                        None => Ok(()),
                    }
                },
                async {
                    match ovpn {
                        Some(v) => get_openvpn(&dir, v, |p| set_progress(app, b, p)).await,
                        None => Ok(()),
                    }
                },
                async {
                    match leonida {
                        Some(u) => get_app(app, u, |p| set_progress(app, c, p)).await,
                        None => Ok(()),
                    }
                },
            )
        };
        // Connecting stops the downloads, so they never go through a VPN
        // that doesn't allow them. They start over once it's off.
        let held = async {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                if crate::holds_downloads(&app.state::<crate::AppState>()) {
                    break;
                }
            }
        };
        let results = tokio::select! {
            r = downloads => Some(r),
            () = held => None,
        };
        app.state::<Updates>().downloads.lock().unwrap().clear();
        emit(app);
        let Some(results) = results else {
            return Err(HELD.into());
        };
        errors.extend(
            [results.0, results.1, results.2]
                .into_iter()
                .filter_map(Result::err),
        );
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// Note a failed check, and count the ones that found something.
fn found<T>(
    check: Result<Option<T>, String>,
    errors: &mut Vec<String>,
    slots: &mut usize,
) -> Option<T> {
    let job = check.unwrap_or_else(|e| {
        errors.push(e);
        None
    });
    *slots += usize::from(job.is_some());
    job
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

/// The user wants updates.
fn auto(app: &AppHandle) -> bool {
    crate::settings_of(app).auto_update
}

pub fn spawn(app: &AppHandle) {
    if let Ok(dir) = data_dir(app)
        && let Some(version) = critical::load(&dir)
    {
        set_stage(app, &version, Stage::Looking);
    }
    #[cfg(windows)]
    if !cfg!(debug_assertions)
        && let Ok(dir) = here()
    {
        // Before anything is downloaded, which goes there too.
        crate::swap::clean_new(&dir);
        std::thread::spawn(move || {
            // The one it took over from may still be closing.
            std::thread::sleep(Duration::from_secs(10));
            crate::swap::clean_old(&dir);
        });
    }
    tauri::async_runtime::spawn(pursue(app.clone()));

    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        // Let the window open first.
        tokio::time::sleep(Duration::from_secs(5)).await;
        loop {
            // Downloads wait for the VPN to be off, so they never go
            // through it or slow it down.
            if !auto(&a)
                || critical::quarantined()
                || crate::holds_downloads(&a.state::<crate::AppState>())
            {
                tokio::time::sleep(Duration::from_secs(60)).await;
                continue;
            }
            let mut retries = RETRY_MINUTES.iter();
            let mut held = false;
            while let Err(e) = run(&a).await {
                if e == HELD {
                    held = true;
                    break;
                }
                eprintln!("Update check: {e}");
                let Some(minutes) = retries.next() else { break };
                tokio::time::sleep(Duration::from_secs(minutes * 60)).await;
            }
            // Stopped by a connection: try again as soon as it ends.
            if !held {
                let updates = a.state::<Updates>();
                let _ = tokio::time::timeout(EVERY, updates.look.notified()).await;
            }
        }
    });

    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut idle = 0;
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            // On Windows one that started hidden can have the focus too.
            let focused = a
                .get_webview_window("main")
                .is_some_and(|w| w.is_visible().unwrap_or(true) && w.is_focused().unwrap_or(true));
            let busy = focused || crate::is_busy(&a.state::<crate::AppState>());
            idle = if busy { 0 } else { idle + 1 };
            let view = a.state::<Updates>().view();
            if idle >= IDLE_MINUTES && auto(&a) && view.ready && view.critical.is_none() {
                idle = 0;
                install_and_return(&a, false);
            }
        }
    });
}

const HIDE: &str = "start-hidden";

/// Why downloads stopped: a VPN came on that doesn't allow them.
const HELD: &str = "held while connected";

/// After an update that nobody asked for, start out of the way.
pub fn updated_quietly(app: &AppHandle) -> bool {
    data_dir(app).is_ok_and(|dir| std::fs::remove_file(dir.join(HIDE)).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        let tag = "https://github.com/XTLS/Xray-core/releases/tag/v26.11.9";
        assert_eq!(parse_version(tag), Some((26, 11, 9)));
        assert_eq!(
            parse_version("Xray 26.11.9 (Xray) go1.27.3"),
            Some((26, 11, 9))
        );
        assert_eq!(parse_version("2.7.10.1.nupkg"), Some((2, 7, 10)));
        assert_eq!(
            parse_version("OpenVPN 2.7.9 [git:v2.7.9/7b]"),
            Some((2, 7, 9))
        );
        assert_eq!(parse_version("nothing here"), None);
        assert!((26, 12, 0) > (26, 11, 9));
    }

    #[test]
    fn counts_installs_of_one_version() {
        let dir = std::env::temp_dir().join(format!("leonida-tried-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(tries(&dir, "0.9.0"), 0);
        count_try(&dir, "0.9.0");
        count_try(&dir, "0.9.0");
        assert_eq!(tries(&dir, "0.9.0"), 2);
        assert_eq!(tries(&dir, "0.9.1"), 0);
        count_try(&dir, "0.9.1");
        assert_eq!((tries(&dir, "0.9.0"), tries(&dir, "0.9.1")), (0, 1));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn averages_downloads() {
        let u = Updates::default();
        assert_eq!(u.view().progress, None);
        *u.downloads.lock().unwrap() = vec![1.0, 0.5, 0.0];
        assert_eq!(u.view().progress, Some(0.5));
    }

    /// Talks to the real servers: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    #[allow(deprecated)]
    fn downloads_for_real() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let dir = std::env::temp_dir().join("leonida-update-test");
        tauri::async_runtime::block_on(async {
            let x = redirect_target("https://github.com/XTLS/Xray-core/releases/latest")
                .await
                .unwrap();
            let v = parse_version(&x).unwrap();
            get_xray(&dir, v, |_| {}).await.unwrap();
            assert_eq!(engine::current_version(&dir), Some(v));
            if cfg!(windows) {
                let o = redirect_target(OPENVPN_PACKAGE).await.unwrap();
                let v = parse_version(o.rsplit('/').next().unwrap()).unwrap();
                get_openvpn(&dir, v, |_| {}).await.unwrap();
                assert_eq!(openvpn::staged(&dir).unwrap().0, v);
            }
        });
        let _ = std::fs::remove_dir_all(dir);
    }
}
