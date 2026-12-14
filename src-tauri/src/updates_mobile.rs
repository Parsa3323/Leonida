//! Updates on phones. Leonida looks for a newer release now and then, and
//! shows it at the top. Nothing more happens until it's tapped: once to
//! download the new APK, once more to hand it to Android's installer.

use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub type Version = (u32, u32, u32);

const LATEST: &str = "https://github.com/Parsa3323/Leonida/releases/latest";

#[derive(Default)]
pub struct Updates {
    found: Mutex<Option<Version>>,
    progress: Mutex<Option<f32>>,
    ready: Mutex<Option<PathBuf>>,
}

#[derive(Clone, PartialEq, Serialize)]
pub struct View {
    progress: Option<f32>,
    ready: bool,
    /// A newer Leonida that hasn't been downloaded yet.
    version: Option<String>,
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
        loop {
            if let Ok(Some(v)) = check().await {
                let updates = app.state::<Updates>();
                let known = *updates.found.lock().unwrap() == Some(v);
                if !known {
                    *updates.found.lock().unwrap() = Some(v);
                    *updates.ready.lock().unwrap() = None;
                    emit(&app);
                }
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

/// Download the APK of the release found. Only when asked.
pub async fn download(app: &AppHandle) -> Result<(), String> {
    let updates = app.state::<Updates>();
    let Some((a, b, c)) = *updates.found.lock().unwrap() else {
        return Ok(());
    };
    if updates.progress.lock().unwrap().is_some() {
        return Ok(());
    }
    *updates.progress.lock().unwrap() = Some(0.0);
    emit(app);
    let result = fetch(app, &format!("{a}.{b}.{c}")).await;
    *updates.progress.lock().unwrap() = None;
    if let Ok(path) = &result {
        *updates.ready.lock().unwrap() = Some(path.clone());
    }
    emit(app);
    result.map(drop)
}

async fn fetch(app: &AppHandle, v: &str) -> Result<PathBuf, String> {
    let url = format!(
        "https://github.com/Parsa3323/Leonida/releases/download/v{v}/Leonida-{v}-android.apk"
    );
    let mut res = client(true)?
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let total = res.content_length().filter(|t| *t > 0);
    let mut out = Vec::new();
    let mut shown = 0;
    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        out.extend_from_slice(&chunk);
        if let Some(t) = total {
            let p = out.len() as f32 / t as f32;
            if (p * 100.0) as u32 != shown {
                shown = (p * 100.0) as u32;
                *app.state::<Updates>().progress.lock().unwrap() = Some(p);
                emit(app);
            }
        }
    }
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("Leonida-{v}.apk"));
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path)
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
