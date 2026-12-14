//! Finds the apps on this computer, to pick which ones to tunnel.

use crate::settings::App;

#[cfg(windows)]
pub fn list() -> Vec<App> {
    let out = crate::openvpn::powershell(include_str!("apps.ps1")).output();
    out.ok()
        .and_then(|o| serde_json::from_slice(&o.stdout).ok())
        .unwrap_or_default()
}

/// An app is a folder here, which also covers its helper programs.
#[cfg(target_os = "macos")]
pub fn list() -> Vec<App> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut apps: Vec<App> = [
        "/Applications".to_string(),
        "/System/Applications".to_string(),
        format!("{home}/Applications"),
    ]
    .iter()
    .filter_map(|d| std::fs::read_dir(d).ok())
    .flatten()
    .filter_map(|e| {
        let path = e.ok()?.path();
        (path.extension()? == "app").then_some(())?;
        Some(App {
            id: format!("{}/", path.display()),
            name: path.file_stem()?.to_str()?.to_string(),
            icon: None,
        })
    })
    .collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
pub fn list() -> Vec<App> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut apps: Vec<App> = [
        "/usr/share/applications".to_string(),
        "/usr/local/share/applications".to_string(),
        format!("{home}/.local/share/applications"),
    ]
    .iter()
    .filter_map(|d| std::fs::read_dir(d).ok())
    .flatten()
    .filter_map(|e| desktop_entry(&std::fs::read_to_string(e.ok()?.path()).ok()?))
    .collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.dedup_by(|a, b| a.id == b.id);
    apps
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
fn desktop_entry(text: &str) -> Option<App> {
    let main = text.split("\n[").next()?;
    let get = |k: &str| {
        main.lines()
            .find_map(|l| l.strip_prefix(k)?.strip_prefix('='))
    };
    if get("NoDisplay") == Some("true") || get("Type") != Some("Application") {
        return None;
    }
    let program = get("Exec")?.split_whitespace().next()?.trim_matches('"');
    // What's behind a link is what the running program is called.
    let path = ["/usr/bin", "/usr/local/bin"]
        .iter()
        .map(|d| std::path::Path::new(d).join(program))
        .find_map(|p| std::fs::canonicalize(p).ok());
    let id = match &path {
        Some(p) => p.file_name()?.to_str()?,
        None => program.rsplit('/').next()?,
    };
    Some(App {
        id: id.to_string(),
        name: get("Name")?.to_string(),
        icon: None,
    })
}

/// The phone's apps that can use the internet.
#[cfg(target_os = "android")]
pub fn list() -> Vec<App> {
    crate::mobile::apps()
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    #[ignore = "reads the apps on this computer"]
    fn finds_apps() {
        let apps = super::list();
        for a in &apps {
            let icon = a.icon.as_ref().map_or(0, |i| i.len());
            println!("{} = {} {icon}", a.name, a.id);
        }
        assert!(!apps.is_empty());
    }
}
