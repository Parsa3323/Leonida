//! Updates on phones. Leonida looks for a newer release now and then, and
//! shows it at the top. Nothing more happens until it's tapped: once to
//! download the new APK, once more to hand it to Android's installer.
//!
//! Android downloads it, in a notification of its own, so it goes on after
//! Leonida closes and can be paused for as long as you like. Leonida reads
//! where it is from there, also after it opens again.

use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub type Version = (u32, u32, u32);

const LATEST: &str = "https://github.com/Parsa3323/Leonida/releases/latest";

#[derive(Default)]
pub struct Updates {
    found: Mutex<Option<Version>>,
    progress: Mutex<Option<f32>>,
    /// Paused, or stopped by a failure, until it's tapped again.
    paused: Mutex<bool>,
    failed: Mutex<bool>,
    ready: Mutex<Option<PathBuf>>,
    watching: AtomicBool,
}

#[derive(Clone, PartialEq, Serialize)]
pub struct View {
    progress: Option<f32>,
    ready: bool,
    /// A newer Leonida that hasn't been downloaded yet.
    version: Option<String>,
    paused: bool,
    failed: bool,
}

impl Updates {
    pub fn view(&self) -> View {
        let ready = self.ready.lock().unwrap().is_some();
        View {
            progress: *self.progress.lock().unwrap(),
            ready,
            version: self
                .found
                .lock()
                .unwrap()
                .filter(|_| !ready)
                .map(|(a, b, c)| format!("{a}.{b}.{c}")),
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
    crate::trusting(reqwest::Client::builder())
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

/// The newest release, if it's newer than this one.
async fn check() -> Result<Option<Version>, String> {
    let res = client(false)?
        .head(LATEST)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let to = res
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .ok_or("No release")?;
    let latest = parse_version(to).ok_or("Unknown version")?;
    let current = parse_version(env!("CARGO_PKG_VERSION"));
    Ok((current < Some(latest)).then_some(latest))
}

/// Look now, and every few hours while Leonida stays open.
pub fn spawn(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // A download from before Leonida last closed: carry on showing it.
        if sync(&app).as_deref() == Some("downloading") {
            watch(&app);
        }
        emit(&app);
        loop {
            if let Ok(Some(v)) = check().await {
                let updates = app.state::<Updates>();
                let known = *updates.found.lock().unwrap() == Some(v);
                if !known {
                    *updates.found.lock().unwrap() = Some(v);
                    *updates.ready.lock().unwrap() = None;
                    *updates.progress.lock().unwrap() = None;
                    *updates.paused.lock().unwrap() = false;
                    *updates.failed.lock().unwrap() = false;
                    emit(&app);
                }
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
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
    let v = parse_version(&st.version);
    let current = parse_version(env!("CARGO_PKG_VERSION"));
    // Downloaded before, and installed since: nothing left to do.
    if v.is_none() || v <= current {
        let _ = crate::mobile::update_do("updateClear");
        return None;
    }
    // A newer release was found since: that one is downloaded instead.
    let found = *updates.found.lock().unwrap();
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
    let Some((a, b, c)) = *updates.found.lock().unwrap() else {
        return Ok(());
    };
    let v = format!("{a}.{b}.{c}");
    let paused = *updates.paused.lock().unwrap();
    if paused {
        crate::mobile::update_do("updateResume")?;
    } else {
        let url = format!(
            "https://github.com/Parsa3323/Leonida/releases/download/v{v}/Leonida-{v}-android.apk"
        );
        crate::mobile::update_start(&url, &v)?;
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
/// Android replaces it once the person agrees there.
pub fn install(app: &AppHandle, _: bool) -> Result<bool, String> {
    let ready = app.state::<Updates>().ready.lock().unwrap().clone();
    if let Some(path) = ready {
        crate::mobile::install(&path)?;
    }
    Ok(false)
}

pub fn updated_quietly(_: &AppHandle) -> bool {
    false
}
