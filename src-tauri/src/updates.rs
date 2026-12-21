//! Silent background updates for xray-core, OpenVPN (Windows) and Leonida.
//!
//! Checks on start and every 6 hours. A failed check is retried after 2, 4,
//! 12 and 60 minutes. xray is swapped in on the next connect, a new OpenVPN
//! installer waits for the next OpenVPN connect (it needs admin), and Leonida
//! installs when the user clicks, quits, or leaves it idle.

use crate::{engine, openvpn};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY_MINUTES: [u64; 4] = [2, 4, 12, 60];
const IDLE_MINUTES: u32 = 5;

pub type Version = (u32, u32, u32);

#[derive(Default)]
pub struct Updates {
    /// How far each running download is, 0 to 1. Empty when there are none.
    downloads: Mutex<Vec<f32>>,
    ready: Mutex<Option<(Update, Vec<u8>)>>,
}

#[derive(Clone, PartialEq, Serialize)]
pub struct View {
    /// Average of all running downloads.
    progress: Option<f32>,
    /// A new Leonida is downloaded and can be installed.
    ready: bool,
}

impl Updates {
    pub fn view(&self) -> View {
        let d = self.downloads.lock().unwrap();
        View {
            progress: (!d.is_empty()).then(|| d.iter().sum::<f32>() / d.len() as f32),
            ready: self.ready.lock().unwrap().is_some(),
        }
    }
}

/// Computers download updates by themselves.
pub async fn download(_: &AppHandle) -> Result<(), String> {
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

async fn check_app(app: &AppHandle) -> Result<Option<Update>, String> {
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
    let found = app
        .updater_builder()
        .on_before_exit(move || drop(crate::shutdown(&handle.state::<crate::AppState>(), false)))
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?;
    let updates = app.state::<Updates>();
    let ready = updates.ready.lock().unwrap();
    let ready_version = ready.as_ref().map(|(u, _)| u.version.clone());
    Ok(found.filter(|u| Some(&u.version) != ready_version.as_ref()))
}

async fn get_app(
    app: &AppHandle,
    update: Update,
    mut progress: impl FnMut(f32),
) -> Result<(), String> {
    {
        use tauri_plugin_notification::NotificationExt;
        let _ = app
            .notification()
            .builder()
            .title(format!("Downloading Leonida {}", update.version))
            .body("It installs on its own while you're not using Leonida and the VPN is off.")
            .show();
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
    *app.state::<Updates>().ready.lock().unwrap() = Some((update, bytes));
    Ok(())
}

/// Install the downloaded Leonida, if there is one. On Windows this ends the
/// process; elsewhere the new version runs from the next start.
pub fn install(app: &AppHandle, restart: bool) -> Result<bool, String> {
    let taken = app.state::<Updates>().ready.lock().unwrap().take();
    let Some((update, bytes)) = taken else {
        return Ok(false);
    };
    // It runs from the program that's about to be replaced.
    crate::close_helper(&app.state::<crate::AppState>());
    let result = update.restart_after_install(restart).install(bytes);
    emit(app);
    result.map(|_| true).map_err(|e| e.to_string())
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
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        // Let the window open first.
        tokio::time::sleep(Duration::from_secs(5)).await;
        loop {
            // Downloads wait for the VPN to be off, so they never go
            // through it or slow it down.
            if !auto(&a) || crate::holds_downloads(&a.state::<crate::AppState>()) {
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
                tokio::time::sleep(EVERY).await;
            }
        }
    });

    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut idle = 0;
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let focused = a
                .get_webview_window("main")
                .is_some_and(|w| w.is_focused().unwrap_or(true));
            let busy = focused || crate::is_busy(&a.state::<crate::AppState>());
            idle = if busy { 0 } else { idle + 1 };
            if idle >= IDLE_MINUTES && auto(&a) && a.state::<Updates>().view().ready {
                idle = 0;
                // Come back in the tray instead of popping up over other work.
                let marker = data_dir(&a).map(|d| d.join(HIDE));
                if let Ok(m) = &marker {
                    let _ = std::fs::write(m, "");
                }
                match install(&a, true) {
                    Ok(true) => a.restart(),
                    Ok(false) => {}
                    Err(e) => eprintln!("Update: {e}"),
                }
                // Only reached when it didn't install.
                if let Ok(m) = marker {
                    let _ = std::fs::remove_file(m);
                }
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
