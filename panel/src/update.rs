//! The panel updates itself from its Docker image on GitHub's registry.
//!
//! It reads the version of the newest image. When the owner asks, it takes
//! the panel's program out of that image, checks it against the digest the
//! registry gives and keeps it ready in the data folder. When they ask again,
//! it runs it in its place. Only critical updates can download or install on
//! their own, when the settings say so (see `ask`). The data folder survives the container, so a restarted container runs the
//! newer program kept there until its own image catches up.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

/// This build's version, set when the image is built, or "dev".
pub const VERSION: &str = match option_env!("PANEL_VERSION") {
    Some(v) if !v.is_empty() => v,
    _ => "dev",
};

/// Where the images are, set when the image is built.
const IMAGE: &str = match option_env!("PANEL_IMAGE") {
    Some(i) if !i.is_empty() => i,
    _ => "parsa3323/leonida-panel",
};

const REGISTRY: &str = "https://ghcr.io";
/// Where the program sits in the image.
const PROGRAM: &str = "usr/local/bin/leonida-panel";
/// Set on the program the panel hands over to, so it doesn't hand over again.
const HANDOFF: &str = "PANEL_HANDOFF";
/// Often enough that a critical update isn't found a day late.
const CHECK_EVERY: Duration = Duration::from_secs(3600);
/// The image's label with the critical versions, like `0.150.0,0.162.0`.
const CRITICAL: &str = "com.leonida.panel.critical";

/// Lets a development build act as if this critical version were out, to try
/// what the panel does then. Released panels don't have it.
#[cfg(debug_assertions)]
fn pretend() -> Option<String> {
    std::env::var("PANEL_PRETEND_CRITICAL").ok()
}
#[cfg(not(debug_assertions))]
fn pretend() -> Option<String> {
    None
}

#[derive(Default, Clone)]
pub struct State {
    pub latest: Option<String>,
    /// The versions that fixed something nobody should go without.
    pub critical: Vec<String>,
    /// The version downloaded and ready to install.
    pub ready: Option<String>,
    pub busy: bool,
    pub error: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State {
    latest: None,
    critical: Vec::new(),
    ready: None,
    busy: false,
    error: None,
});

pub fn state() -> State {
    STATE.lock().unwrap().clone()
}

/// The image's name for this machine, where the panel can update itself.
fn arch() -> Option<&'static str> {
    if !cfg!(target_os = "linux") || VERSION == "dev" {
        return None;
    }
    match std::env::consts::ARCH {
        "x86_64" => Some("amd64"),
        "aarch64" => Some("arm64"),
        _ => None,
    }
}

pub fn supported() -> bool {
    arch().is_some() || pretend().is_some()
}

/// The version this one counts as.
pub fn here() -> &'static str {
    if pretend().is_some() {
        "0.0.1"
    } else {
        VERSION
    }
}

/// The newest version, when this one is missing something critical.
pub fn critical() -> Option<String> {
    let s = state();
    let latest = s.latest?;
    missing(here(), &latest, &s.critical).then_some(latest)
}

/// Whether one of the critical versions came after `here`, and is in `latest`.
fn missing(here: &str, latest: &str, critical: &[String]) -> bool {
    newer(latest, here) && critical.iter().any(|c| newer(c, here) && !newer(c, latest))
}

/// Whether version a is newer than b, like 1.10.0 over 1.9.2.
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Option<Vec<u64>> {
        v.trim_start_matches('v')
            .split('.')
            .map(|p| p.parse().ok())
            .collect()
    };
    match (parts(a), parts(b)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// The panel's data folder, where an update is kept.
static DATA: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The installed update, run in place of the image's own program.
fn kept(data: &Path) -> PathBuf {
    data.join("bin").join("leonida-panel")
}

/// A downloaded update, waiting for the owner to install it.
fn ready(data: &Path) -> PathBuf {
    data.join("bin").join("leonida-panel.ready")
}

/// The version a program says it is.
fn version_of(path: &Path) -> Option<String> {
    std::process::Command::new(path)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// At start: run the newer program kept in the data folder instead, if there
/// is one. One that isn't newer is left from before the image was updated,
/// so it goes.
pub fn hand_over(data: &Path) {
    let _ = DATA.set(data.to_path_buf());
    if !supported() {
        return;
    }
    // A download from before the restart is still ready to install.
    let waiting = ready(data);
    if waiting.exists() {
        match version_of(&waiting) {
            Some(v) if newer(&v, VERSION) => STATE.lock().unwrap().ready = Some(v),
            _ => {
                let _ = std::fs::remove_file(&waiting);
            }
        }
    }
    if std::env::var_os(HANDOFF).is_some() {
        return;
    }
    let path = kept(data);
    if !path.exists() {
        return;
    }
    match version_of(&path) {
        Some(v) if newer(&v, VERSION) => run_instead(&path),
        _ => {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(unix)]
fn run_instead(path: &Path) {
    use std::os::unix::process::CommandExt;
    let e = std::process::Command::new(path)
        .args(std::env::args_os().skip(1))
        .env(HANDOFF, "1")
        .exec();
    eprintln!("Couldn't start the updated panel: {e}");
}

#[cfg(not(unix))]
fn run_instead(_: &Path) {}

fn client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("leonida-panel/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(120))
        .build()
}

struct Registry {
    http: reqwest::Client,
    token: String,
    image: String,
}

const MANIFESTS: &str = "application/vnd.oci.image.index.v1+json, \
    application/vnd.docker.distribution.manifest.list.v2+json, \
    application/vnd.oci.image.manifest.v1+json, \
    application/vnd.docker.distribution.manifest.v2+json";

impl Registry {
    async fn open(image: &str) -> Result<Self, String> {
        let http = client().map_err(|e| e.to_string())?;
        let v: Value = http
            .get(format!("{REGISTRY}/token?scope=repository:{image}:pull"))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("Couldn't reach GitHub's registry: {e}"))?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let token = v["token"].as_str().unwrap_or_default().to_string();
        Ok(Self {
            http,
            token,
            image: image.to_string(),
        })
    }

    async fn get(&self, path: &str, accept: &str) -> Result<reqwest::Response, String> {
        let mut tries = 0;
        loop {
            let r = self
                .http
                .get(format!("{REGISTRY}/v2/{}/{path}", self.image))
                .bearer_auth(&self.token)
                .header("accept", accept)
                .send()
                .await
                .map_err(|e| format!("Couldn't read the panel's image: {e}"))?;
            // The registry slows down quick requests now and then.
            if r.status() == reqwest::StatusCode::TOO_MANY_REQUESTS && tries < 3 {
                tries += 1;
                tokio::time::sleep(Duration::from_secs(5 * tries)).await;
                continue;
            }
            return r
                .error_for_status()
                .map_err(|e| format!("Couldn't read the panel's image: {e}"));
        }
    }

    /// A blob, checked against its digest.
    async fn blob(&self, digest: &str, limit: usize) -> Result<Vec<u8>, String> {
        let mut r = self.get(&format!("blobs/{digest}"), "*/*").await?;
        let mut body = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(|e| e.to_string())? {
            body.extend_from_slice(&chunk);
            if body.len() > limit {
                return Err("The image is larger than expected".into());
            }
        }
        let got = format!("sha256:{}", hex::encode(Sha256::digest(&body)));
        if got != digest {
            return Err("The download was damaged. Try again".into());
        }
        Ok(body)
    }

    /// The newest image's manifest for this machine.
    async fn manifest(&self, arch: &str) -> Result<Value, String> {
        let top: Value = self
            .get("manifests/latest", MANIFESTS)
            .await?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let Some(list) = top["manifests"].as_array() else {
            return Ok(top);
        };
        let digest = list
            .iter()
            .find(|m| m["platform"]["os"] == "linux" && m["platform"]["architecture"] == arch)
            .and_then(|m| m["digest"].as_str())
            .ok_or("There's no image for this machine")?;
        self.get(&format!("manifests/{digest}"), MANIFESTS)
            .await?
            .json()
            .await
            .map_err(|e| e.to_string())
    }

    /// The image's version, and the critical ones up to it.
    async fn version(&self, manifest: &Value) -> Result<(String, Vec<String>), String> {
        let digest = manifest["config"]["digest"].as_str().unwrap_or_default();
        let config: Value = serde_json::from_slice(&self.blob(digest, 1 << 20).await?)
            .map_err(|e| e.to_string())?;
        let labels = &config["config"]["Labels"];
        let critical = labels[CRITICAL].as_str().unwrap_or_default();
        let critical = critical.split(',').map(str::trim);
        let version = labels["org.opencontainers.image.version"]
            .as_str()
            .ok_or("The image doesn't say its version")?;
        Ok((
            version.to_string(),
            critical
                .filter(|c| !c.is_empty())
                .map(str::to_string)
                .collect(),
        ))
    }
}

/// Reads the newest version, and keeps it for the owner to see.
pub async fn check() -> Result<String, String> {
    if let Some(v) = pretend() {
        let mut s = STATE.lock().unwrap();
        s.latest = Some(v.clone());
        s.critical = vec![v.clone()];
        return Ok(v);
    }
    let arch = arch().ok_or("This panel can't update itself")?;
    let result = async {
        let reg = Registry::open(IMAGE).await?;
        reg.version(&reg.manifest(arch).await?).await
    }
    .await;
    let mut s = STATE.lock().unwrap();
    match &result {
        Ok((v, critical)) => {
            s.latest = Some(v.clone());
            s.critical = critical.clone();
            s.error = None;
        }
        Err(e) => s.error = Some(e.clone()),
    }
    result.map(|(v, _)| v)
}

pub async fn run() {
    if !supported() {
        return;
    }
    tokio::time::sleep(Duration::from_secs(20)).await;
    loop {
        let _ = check().await;
        tokio::time::sleep(CHECK_EVERY).await;
    }
}

/// The program's bytes from an image layer, if it's in it.
fn program_in(layer: &[u8]) -> Result<Option<Vec<u8>>, String> {
    use std::io::Read;
    let gz = flate2::read::GzDecoder::new(layer);
    let mut tar = tar::Archive::new(gz);
    for entry in tar.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        if path.to_string_lossy().trim_start_matches("./") == PROGRAM {
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

/// Fetches the newest program and keeps it ready in the data folder.
pub async fn download() -> Result<String, String> {
    if let Some(v) = pretend() {
        tokio::time::sleep(Duration::from_secs(2)).await;
        STATE.lock().unwrap().ready = Some(v.clone());
        return Ok(v);
    }
    let data = DATA.get().ok_or("The panel can't update itself")?;
    let arch = arch().ok_or("This panel can't update itself")?;
    {
        let mut s = STATE.lock().unwrap();
        if s.busy {
            return Err("Already updating".into());
        }
        s.busy = true;
    }
    let result = fetch(data, arch).await;
    let mut s = STATE.lock().unwrap();
    s.busy = false;
    match &result {
        Ok(v) => {
            s.ready = Some(v.clone());
            s.error = None;
        }
        Err(e) => s.error = Some(e.clone()),
    }
    result
}

/// Puts the downloaded program in place. The caller then hands over to it
/// with [`restart`].
pub fn install() -> Result<String, String> {
    let data = DATA.get().ok_or("The panel can't update itself")?;
    let version = STATE
        .lock()
        .unwrap()
        .ready
        .clone()
        .ok_or("Download the update first")?;
    if pretend().is_some() {
        println!("Pretending to install {version}");
        let mut s = STATE.lock().unwrap();
        (s.latest, s.ready) = (None, None);
        return Ok(version);
    }
    std::fs::rename(ready(data), kept(data))
        .map_err(|e| format!("Couldn't install the update: {e}"))?;
    Ok(version)
}

async fn fetch(data: &Path, arch: &str) -> Result<String, String> {
    let reg = Registry::open(IMAGE).await?;
    let manifest = reg.manifest(arch).await?;
    let (version, _) = reg.version(&manifest).await?;
    if !newer(&version, VERSION) {
        return Err("This is already the newest panel".into());
    }
    let layers = manifest["layers"].as_array().cloned().unwrap_or_default();
    // The program is copied in last, so its layer is near the end.
    let mut program = None;
    for layer in layers.iter().rev() {
        let digest = layer["digest"].as_str().unwrap_or_default();
        let blob = reg.blob(digest, 200 << 20).await?;
        if let Some(p) = tokio::task::spawn_blocking(move || program_in(&blob))
            .await
            .map_err(|e| e.to_string())??
        {
            program = Some(p);
            break;
        }
    }
    let program = program.ok_or("The panel isn't in its image")?;

    let path = ready(data);
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let temp = kept(data).with_extension("new");
    std::fs::write(&temp, &program).map_err(|e| format!("Couldn't save the update: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    // It has to run here, and say the version the image said.
    let says = std::process::Command::new(&temp)
        .arg("--version")
        .output()
        .map_err(|e| format!("The update doesn't run here: {e}"))?;
    if String::from_utf8_lossy(&says.stdout).trim() != version {
        let _ = std::fs::remove_file(&temp);
        return Err("The update isn't the version it should be".into());
    }
    std::fs::rename(&temp, ready(data)).map_err(|e| e.to_string())?;
    Ok(version)
}

/// Runs the kept program in this one's place, a moment from now so the
/// owner's request gets its answer first.
pub fn restart() {
    let Some(data) = DATA.get() else { return };
    if pretend().is_some() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        run_instead(&kept(data));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("1.10.0", "1.9.2"));
        assert!(newer("v2.0.0", "1.99.99"));
        assert!(!newer("1.2.3", "1.2.3"));
        assert!(!newer("1.2.3", "dev"));
        assert!(!newer("dev", "1.0.0"));
    }

    #[test]
    fn knows_what_is_missing() {
        let c = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(missing("0.10.0", "0.12.0", &c(&["0.11.0"])));
        assert!(missing("0.10.0", "0.12.0", &c(&["0.3.0", "0.12.0"])));
        // It has them all, or there are none.
        assert!(!missing("0.11.0", "0.12.0", &c(&["0.11.0"])));
        assert!(!missing("0.10.0", "0.12.0", &c(&[])));
        // One that isn't out here yet, or isn't a version.
        assert!(!missing("0.10.0", "0.12.0", &c(&["0.13.0", "x"])));
        assert!(!missing("dev", "0.12.0", &c(&["0.12.0"])));
        assert!(!missing("0.12.0", "0.12.0", &c(&["0.12.0"])));
    }

    #[test]
    fn finds_the_program_in_a_layer() {
        let mut tar = tar::Builder::new(Vec::new());
        for (path, body) in [("etc/hostname", &b"x"[..]), (PROGRAM, &b"program"[..])] {
            let mut h = tar::Header::new_gnu();
            h.set_size(body.len() as u64);
            h.set_mode(0o755);
            h.set_cksum();
            tar.append_data(&mut h, path, body).unwrap();
        }
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &tar.into_inner().unwrap()).unwrap();
        let layer = gz.finish().unwrap();
        assert_eq!(
            program_in(&layer).unwrap().as_deref(),
            Some(&b"program"[..])
        );
    }

    /// Reads a real multi-arch image's version label from GitHub's registry.
    #[tokio::test]
    #[ignore = "needs the internet"]
    async fn reads_an_image() {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let reg = Registry::open("linuxserver/syncthing").await.unwrap();
        let m = reg.manifest("amd64").await.unwrap();
        let (v, _) = reg.version(&m).await.unwrap();
        assert!(!v.is_empty(), "{v}");
        let small = m["layers"].as_array().unwrap().last().unwrap();
        if small["size"].as_u64().unwrap() < 20 << 20 {
            reg.blob(small["digest"].as_str().unwrap(), 20 << 20)
                .await
                .unwrap();
        }
    }

    /// Finds the newest published panel's version and program, the way the
    /// owner's Download does, without running it.
    #[tokio::test]
    #[ignore = "needs the internet"]
    async fn finds_the_published_panel() {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let reg = Registry::open(IMAGE).await.unwrap();
        for arch in ["amd64", "arm64"] {
            let m = reg.manifest(arch).await.unwrap();
            let (v, _) = reg.version(&m).await.unwrap();
            let mut found = false;
            for layer in m["layers"].as_array().unwrap().iter().rev() {
                let blob = reg
                    .blob(layer["digest"].as_str().unwrap(), 200 << 20)
                    .await
                    .unwrap();
                if let Some(p) = program_in(&blob).unwrap() {
                    assert!(p.len() > 1 << 20, "{arch}: {} bytes", p.len());
                    found = true;
                    break;
                }
            }
            assert!(found, "{arch}: no program in {v}");
            println!("{arch}: {v}");
        }
    }
}
