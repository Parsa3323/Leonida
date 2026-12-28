//! Small updates: a release also has files with only what changed since each
//! of the last few versions. See the `delta` folder for how those work.

use base64::Engine;

/// The one that starts from this version.
#[derive(Clone, Debug, PartialEq)]
pub struct Delta {
    pub url: String,
    pub signature: String,
}

/// Look in a release's `latest.json`.
pub fn find(latest: &serde_json::Value, system: &str) -> Option<Delta> {
    let d = &latest["deltas"][system][env!("CARGO_PKG_VERSION")];
    Some(Delta {
        url: d["url"].as_str()?.to_string(),
        signature: d["signature"].as_str()?.to_string(),
    })
}

/// Whether Leonida's own key signed it.
pub fn check(delta: &[u8], signature: &str, key: &str) -> Result<(), String> {
    let text = |b64: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or("The update's signature can't be read")
    };
    let key = minisign_verify::PublicKey::decode(&text(key)?).map_err(|e| e.to_string())?;
    let signature =
        minisign_verify::Signature::decode(&text(signature)?).map_err(|e| e.to_string())?;
    key.verify(delta, &signature, true)
        .map_err(|e| e.to_string())
}

/// Turn the installed APK `old` into the new one at `out`, with `temp` for
/// what's in the old one.
#[cfg(target_os = "android")]
fn patch(old: &str, delta: &str, signature: &str, out: &str, temp: &str) -> Result<(), String> {
    let conf: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).map_err(|e| e.to_string())?;
    let key = conf["plugins"]["updater"]["pubkey"].as_str().unwrap_or("");
    let delta = std::fs::read(delta).map_err(|e| e.to_string())?;
    check(&delta, signature, key)?;
    let made = (|| {
        let (header, patch) = leonida_delta::open(&delta)?;
        // From files, as it's more than a small phone has memory for.
        let old = map(&std::fs::File::open(old)?)?;
        let plain = std::io::BufWriter::new(std::fs::File::create(temp)?);
        leonida_delta::plain(&old, plain)?;
        let plain = map(&std::fs::File::open(temp)?)?;
        let file = std::fs::File::create(out)?;
        leonida_delta::apply(&header, patch, &plain, std::io::BufWriter::new(&file))?;
        file.sync_all()
    })();
    let _ = std::fs::remove_file(temp);
    if made.is_err() {
        let _ = std::fs::remove_file(out);
    }
    made.map_err(|e| e.to_string())
}

#[cfg(target_os = "android")]
fn map(file: &std::fs::File) -> std::io::Result<memmap2::Mmap> {
    // SAFETY: Nothing changes these while they're read: one is the installed
    // app, and the other was just written here, under a name of its own.
    unsafe { memmap2::Mmap::map(file) }
}

/// Called by UpdateDownload.kt, on a thread of its own.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_leonida_app_Native_patch(
    mut env: jni::JNIEnv,
    _: jni::objects::JObject,
    old: jni::objects::JString,
    delta: jni::objects::JString,
    signature: jni::objects::JString,
    out: jni::objects::JString,
    temp: jni::objects::JString,
) -> jni::sys::jboolean {
    let mut text = |s| env.get_string(&s).map(String::from).unwrap_or_default();
    let (old, delta, signature, out, temp) = (
        text(old),
        text(delta),
        text(signature),
        text(out),
        text(temp),
    );
    let made = patch(&old, &delta, &signature, &out, &temp);
    if let Err(e) = &made {
        eprintln!("Small update: {e}");
    }
    made.is_ok().into()
}

#[cfg(desktop)]
pub use here::{make, system};

#[cfg(desktop)]
mod here {
    use leonida_delta::{Kind, apply, joined, open};
    use std::path::PathBuf;

    /// What `latest.json` calls this system, if small updates work on it.
    pub fn system() -> Option<&'static str> {
        if cfg!(all(windows, target_arch = "x86_64")) {
            Some("windows")
        } else if cfg!(target_os = "macos") {
            Some("macos")
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            // The .deb and .rpm aren't kept after they're installed.
            std::env::var_os("APPIMAGE").map(|_| "linux")
        } else {
            None
        }
    }

    /// Where Leonida is installed: the folder, the .app or the AppImage.
    fn installed() -> Result<PathBuf, String> {
        if let Some(image) = std::env::var_os("APPIMAGE").filter(|_| cfg!(target_os = "linux")) {
            return Ok(image.into());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let up = if cfg!(target_os = "macos") { 3 } else { 1 };
        let dir = exe.ancestors().nth(up).ok_or("No folder")?;
        Ok(dir.to_path_buf())
    }

    /// The new release, made of the installed files and a delta: a tar, or
    /// the AppImage. Also gives the files it started from.
    pub fn make(delta: &[u8]) -> Result<(Vec<u8>, Vec<String>), String> {
        let from = installed()?;
        (|| {
            let (header, patch) = open(delta)?;
            let old = match header.kind {
                Kind::Files => joined(&from, &header.files)?,
                _ => std::fs::read(&from)?,
            };
            let mut new = Vec::with_capacity(old.len());
            apply(&header, patch, &old, &mut new)?;
            Ok::<_, std::io::Error>((new, header.files))
        })()
        .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_one_for_this_version() {
        let one = serde_json::json!({ "url": "https://x/a", "signature": "s" });
        let latest = serde_json::json!({ "deltas": { "android": { env!("CARGO_PKG_VERSION"): one, "0.0.1": {} } } });
        assert_eq!(find(&latest, "android").unwrap().url, "https://x/a");
        assert_eq!(find(&latest, "windows"), None);
        assert_eq!(find(&serde_json::json!({}), "android"), None);
    }

    #[test]
    fn refuses_what_leonida_did_not_sign() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let key = conf["plugins"]["updater"]["pubkey"].as_str().unwrap();
        assert!(check(b"anything", "", key).is_err());
        assert!(check(b"anything", "bm90IGEgc2lnbmF0dXJl", key).is_err());
    }
}
