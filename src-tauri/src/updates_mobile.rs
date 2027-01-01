//! Updates on phones. Leonida looks for a newer release now and then, and
//! shows it at the top. Nothing more happens until it's tapped: once to
//! download the new APK, once more to hand it to Android's installer.
//!
//! Android downloads it, in a notification of its own, so it goes on after
//! Leonida closes and can be paused for as long as you like. Leonida reads
//! where it is from there, also after it opens again.
//!
//! A critical release doesn't wait for a tap. It downloads as soon as it's
//! found, and Android's side, in Critical.kt, installs it once the VPN is off.

use crate::critical::{self, Critical, Level, Stage};
use crate::early;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub type Version = (u32, u32, u32);

const RELEASES: &str = "https://github.com/Parsa3323/Leonida/releases";
/// How often to look, connected or not, so a critical one isn't late.
const EVERY: Duration = Duration::from_secs(3600);

#[derive(Default)]
pub struct Updates {
    found: Mutex<Option<semver::Version>>,
    progress: Mutex<Option<f32>>,
    /// Paused, or stopped by a failure, until it's tapped again.
    paused: Mutex<bool>,
    failed: Mutex<bool>,
    ready: Mutex<Option<PathBuf>>,
    watching: AtomicBool,
    critical: Mutex<Option<Stage>>,
    pursuing: AtomicBool,
    /// What the newest release says about itself.
    latest: Mutex<serde_json::Value>,
}

#[derive(Clone, PartialEq, Serialize)]
pub struct View {
    progress: Option<f32>,
    ready: bool,
    /// A newer Leonida that hasn't been downloaded yet.
    version: Option<String>,
    paused: bool,
    failed: bool,
    /// It's one that can't wait.
    critical: Option<Critical>,
}

impl Updates {
    pub fn view(&self) -> View {
        let ready = self.ready.lock().unwrap().is_some();
        let found = self.found.lock().unwrap().clone();
        let stage = *self.critical.lock().unwrap();
        View {
            progress: *self.progress.lock().unwrap(),
            ready,
            version: found.as_ref().filter(|_| !ready).map(|v| v.to_string()),
            critical: found.zip(stage).map(|(v, stage)| Critical {
                version: v.to_string(),
                stage,
                level: critical::level(),
            }),
            paused: *self.paused.lock().unwrap(),
            failed: *self.failed.lock().unwrap(),
        }
    }
}

fn emit(app: &AppHandle) {
    let _ = app.emit("update", app.state::<Updates>().view());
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
    crate::certificates(reqwest::Client::builder())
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

/// The newest release for this phone, if it's newer than this one.
async fn check(early: bool) -> Result<Option<semver::Version>, String> {
    if early && let Some(v) = early::newest(client(true)?).await {
        return Ok(Some(v));
    }
    let res = client(false)?
        .head(format!("{RELEASES}/latest"))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let to = res
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .ok_or("No release")?;
    let latest = to.rsplit('/').next().and_then(early::version);
    let latest = latest.ok_or("Unknown version")?;
    Ok((early::current() < latest).then_some(latest))
}

/// What a release says about itself.
async fn latest(v: &semver::Version) -> Result<serde_json::Value, String> {
    let text = client(true)?
        .get(format!("{}/latest.json", early::files(v)))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// Put how critical it is in force, or lift it.
fn keep(app: &AppHandle, level: Option<Level>, version: &str) {
    if let Ok(dir) = app.path().app_data_dir() {
        critical::keep(&dir, level.map(|l| (l, version)));
    }
    crate::mobile::update_level(level.map_or(0, |l| l as u8), version);
}

fn small(app: &AppHandle, v: &str) -> Option<crate::delta::Delta> {
    let updates = app.state::<Updates>();
    let latest = updates.latest.lock().unwrap();
    // A release that came out in between has its own.
    crate::delta::find(&latest, "android").filter(|_| latest["version"] == v)
}

/// Early releases were turned on or off: what's the newest is another one now.
pub fn early_changed(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move { look(&app).await });
}

/// Look for a newer release once, and show it if there is one.
pub async fn look(app: &AppHandle) {
    let updates = app.state::<Updates>();
    let wanted = crate::settings_of(app).early;
    let v = match check(wanted).await {
        Ok(Some(v)) => v,
        Ok(None) => {
            keep(app, None, "");
            let critical = updates.critical.lock().unwrap().take().is_some();
            let early = updates.found.lock().unwrap().clone();
            let early = early.is_some_and(|v| !v.pre.is_empty());
            if early {
                let _ = crate::mobile::update_do("updateClear");
            }
            if critical || early {
                *updates.found.lock().unwrap() = None;
                *updates.ready.lock().unwrap() = None;
                *updates.progress.lock().unwrap() = None;
                emit(app);
            }
            return;
        }
        Err(e) => return eprintln!("Update check: {e}"),
    };
    if updates.found.lock().unwrap().replace(v.clone()) != Some(v.clone()) {
        *updates.ready.lock().unwrap() = None;
        *updates.progress.lock().unwrap() = None;
        *updates.paused.lock().unwrap() = false;
        *updates.failed.lock().unwrap() = false;
        *updates.critical.lock().unwrap() = None;
        emit(app);
    }
    let level = match latest(&v).await {
        Ok(latest) => {
            let level = critical::needed(&latest);
            *updates.latest.lock().unwrap() = latest;
            level
        }
        Err(e) => return eprintln!("Update check: {e}"),
    };
    keep(app, level, &v.to_string());
    if level.is_none() {
        // It was, and isn't any more: it waits for a tap like any other.
        if updates.critical.lock().unwrap().take().is_some() {
            emit(app);
        }
        return;
    }
    {
        let mut stage = updates.critical.lock().unwrap();
        if matches!(*stage, None | Some(Stage::Looking)) {
            *stage = Some(Stage::Downloading);
        }
    }
    emit(app);
    pursue(app);
}

/// Get a critical release, whatever the VPN does: start its download, and
/// go on with it a while after it stopped, until it's there.
fn pursue(app: &AppHandle) {
    let updates = app.state::<Updates>();
    if updates.pursuing.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let updates = app.state::<Updates>();
        loop {
            let Some(v) = updates
                .found
                .lock()
                .unwrap()
                .as_ref()
                .map(|v| v.to_string())
            else {
                break;
            };
            let st = crate::mobile::update_status();
            let now = st.filter(|s| s.version == v && s.critical);
            match now.as_ref().map(|s| s.state.as_str()) {
                Some("done") => break,
                Some("downloading") => {}
                _ => {
                    if let Err(e) =
                        crate::mobile::update_start(&apk(&v), &v, true, small(&app, &v).as_ref())
                    {
                        eprintln!("Critical update: {e}");
                    }
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
            }
            watch(&app);
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
        updates.pursuing.store(false, Ordering::SeqCst);
        refresh(&app);
    });
}

/// Show where a critical one is now: Android's side got a step further.
pub fn refresh(app: &AppHandle) {
    sync(app);
    emit(app);
}

fn apk(v: &str) -> String {
    format!("{RELEASES}/download/v{v}/Leonida-{v}-android.apk")
}

/// Look now, and every few hours while Leonida stays open.
pub fn spawn(app: &AppHandle) {
    if let Ok(dir) = app.path().app_data_dir()
        && let Some(version) = critical::load(&dir)
    {
        let updates = app.state::<Updates>();
        *updates.found.lock().unwrap() = early::version(&version);
        *updates.critical.lock().unwrap() = Some(Stage::Looking);
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // A download from before Leonida last closed: carry on showing it.
        if sync(&app).as_deref() == Some("downloading") {
            watch(&app);
        }
        emit(&app);
        loop {
            look(&app).await;
            // Blocked and not found yet, like without internet: sooner.
            let looking = *app.state::<Updates>().critical.lock().unwrap() == Some(Stage::Looking);
            tokio::time::sleep(if looking { EVERY / 120 } else { EVERY }).await;
        }
    });
}

/// Read where Android's download is, and show that. Gives its state.
fn sync(app: &AppHandle) -> Option<String> {
    let st = crate::mobile::update_status()?;
    if st.state.is_empty() {
        return None;
    }
    let updates = app.state::<Updates>();
    let v = early::version(&st.version);
    // Downloaded before, and installed since: nothing left to do.
    if v.is_none() || v <= Some(early::current()) {
        let _ = crate::mobile::update_do("updateClear");
        return None;
    }
    // A newer release was found since: that one is downloaded instead.
    let found = updates.found.lock().unwrap().clone();
    if found.is_some_and(|f| Some(f) != v) {
        return None;
    }
    *updates.found.lock().unwrap() = v;
    let progress = Some(st.progress.max(0.0));
    let (progress, paused, failed, ready) = match st.state.as_str() {
        "downloading" => (progress, false, false, None),
        "paused" => (progress, true, false, None),
        "failed" => (progress, true, true, None),
        "done" => (None, false, false, Some(PathBuf::from(&st.path))),
        _ => (None, false, false, None),
    };
    *updates.progress.lock().unwrap() = progress;
    *updates.paused.lock().unwrap() = paused;
    *updates.failed.lock().unwrap() = failed;
    *updates.ready.lock().unwrap() = ready;
    if st.critical {
        let stage = match (st.state.as_str(), st.stage.as_str()) {
            ("downloading", _) => Stage::Downloading,
            ("done", "installing") => Stage::Installing,
            ("done", "allow") => Stage::Allow,
            ("done", "tap") => Stage::Tap,
            ("done", "failed") => Stage::Failed,
            ("done", _) => Stage::Waiting,
            _ => Stage::Retrying,
        };
        *updates.critical.lock().unwrap() = Some(stage);
    }
    Some(st.state)
}

/// Follow the download while it runs, for the pill at the top.
fn watch(app: &AppHandle) {
    let updates = app.state::<Updates>();
    if updates.watching.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut last = None;
        loop {
            let state = sync(&app);
            let view = app.state::<Updates>().view();
            if last.as_ref() != Some(&view) {
                emit(&app);
                last = Some(view);
            }
            if state.as_deref() != Some("downloading") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        app.state::<Updates>()
            .watching
            .store(false, Ordering::SeqCst);
    });
}

/// Download the APK of the release found, or go on with one that's paused.
/// Only when asked.
pub async fn download(app: &AppHandle) -> Result<(), String> {
    let updates = app.state::<Updates>();
    let Some(v) = updates
        .found
        .lock()
        .unwrap()
        .as_ref()
        .map(|v| v.to_string())
    else {
        return Ok(());
    };
    let paused = *updates.paused.lock().unwrap();
    if paused {
        crate::mobile::update_do("updateResume")?;
    } else {
        crate::mobile::update_start(&apk(&v), &v, false, small(app, &v).as_ref())?;
    }
    let progress = updates.progress.lock().unwrap().unwrap_or(0.0);
    *updates.progress.lock().unwrap() = Some(progress);
    *updates.paused.lock().unwrap() = false;
    *updates.failed.lock().unwrap() = false;
    emit(app);
    // Android's service takes a moment to start; then it's followed.
    tokio::time::sleep(Duration::from_millis(300)).await;
    watch(app);
    Ok(())
}

/// Pause the download. It stays paused, also after Leonida closes, until
/// it's tapped again here or in its notification.
pub async fn pause(app: &AppHandle) -> Result<(), String> {
    crate::mobile::update_do("updatePause")?;
    tokio::time::sleep(Duration::from_millis(200)).await;
    *app.state::<Updates>().paused.lock().unwrap() = true;
    sync(app);
    emit(app);
    Ok(())
}

/// Open Android's installer on the downloaded APK. Leonida keeps running;
/// Android replaces it once the person agrees there. A critical one goes on
/// from where it's waiting for them.
pub fn install(app: &AppHandle, _: bool) -> Result<bool, String> {
    if app.state::<Updates>().critical.lock().unwrap().is_some() {
        crate::mobile::update_do("updateNow")?;
        return Ok(false);
    }
    let ready = app.state::<Updates>().ready.lock().unwrap().clone();
    if let Some(path) = ready {
        crate::mobile::install(&path)?;
    }
    Ok(false)
}

pub fn updated_quietly(_: &AppHandle) -> bool {
    false
}
