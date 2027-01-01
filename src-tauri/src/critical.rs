//! Critical updates: releases that everyone older should have right away.
//!
//! The release's `latest.json` names the critical versions and how critical
//! each is. Any older Leonida downloads the newest release straight away, also
//! while connected, and installs it as soon as the VPN is off. The strictest
//! level of all the critical versions it's behind counts, so whoever skipped
//! one still gets it.

use crate::early::version as parse_version;
use serde::Serialize;
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};

/// What the page shows about one.
#[derive(Clone, PartialEq, Serialize)]
pub struct Critical {
    pub version: String,
    pub stage: Stage,
    pub level: Level,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// It installs by itself, and nothing else changes.
    Install = 1,
    /// Until then Leonida can't connect. A connection that's on carries the
    /// download, and ends once that's done.
    Block = 2,
    /// Until then Leonida ends the connection and uses the internet for
    /// nothing but the update.
    Quarantine = 3,
}

impl Level {
    fn named(name: &str) -> Self {
        match name {
            "block" => Level::Block,
            "quarantine" => Level::Quarantine,
            // Also one this version doesn't know.
            _ => Level::Install,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Level::Install => "install",
            Level::Block => "block",
            Level::Quarantine => "quarantine",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    /// Known from before Leonida last closed, and being looked for again.
    Looking,
    Downloading,
    /// The download stopped, and goes on by itself in a moment.
    Retrying,
    /// Downloaded. It installs once the VPN is off.
    Waiting,
    Installing,
    /// Phones: Android has to be told first that Leonida may install apps.
    #[cfg_attr(desktop, allow(dead_code))]
    Allow,
    /// Phones: Android asks before it installs this one.
    #[cfg_attr(desktop, allow(dead_code))]
    Tap,
    /// It didn't install, and waits for a click.
    Failed,
}

/// How critical `latest` is for this Leonida, if it is.
pub fn needed(latest: &serde_json::Value) -> Option<Level> {
    level_for(env!("CARGO_PKG_VERSION"), latest)
}

fn level_for(current: &str, latest: &serde_json::Value) -> Option<Level> {
    let current = parse_version(current);
    latest["critical"]
        .as_object()?
        .iter()
        .filter(|(v, _)| parse_version(v).is_some_and(|v| current < Some(v)))
        .map(|(_, l)| Level::named(l.as_str().unwrap_or_default()))
        .max()
}

/// The level in force, 0 for none.
static NOW: AtomicU8 = AtomicU8::new(0);

pub fn level() -> Level {
    match NOW.load(Ordering::SeqCst) {
        3 => Level::Quarantine,
        2 => Level::Block,
        _ => Level::Install,
    }
}

/// Leonida can't connect until it's updated.
pub fn blocks() -> bool {
    level() >= Level::Block
}

/// Only the update may use the internet.
pub fn quarantined() -> bool {
    level() == Level::Quarantine
}

pub const BLOCKED: &str = "Leonida has to update before it can connect";
pub const OFFLINE: &str = "Leonida is offline until it's updated";

/// What needs the internet or another device, and so doesn't work in quarantine.
const ONLINE: [&str; 13] = [
    "connect",
    "ping_all",
    "add_subscription",
    "refresh_subscription",
    "panel_login",
    "panel_password",
    "find_countries",
    "exit_country",
    "open_pairing",
    "pair_device",
    "find_devices",
    "through_device",
    "find_phone",
];

pub fn refuses(command: &str) -> bool {
    quarantined() && ONLINE.contains(&command)
}

/// The level is kept, so opening Leonida again or being offline doesn't lift it.
const FILE: &str = "critical-level";

/// Put a level in force for the update to `version`, or none.
pub fn keep(dir: &Path, critical: Option<(Level, &str)>) {
    NOW.store(critical.map_or(0, |(l, _)| l as u8), Ordering::SeqCst);
    let file = dir.join(FILE);
    match critical {
        Some((l, version)) if l >= Level::Block => {
            let text = format!("{} {version}", l.name());
            if std::fs::read_to_string(&file).ok().as_ref() != Some(&text) {
                let _ = std::fs::write(file, text);
            }
        }
        _ => {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// The level from before Leonida last closed, unless it was updated since.
/// Gives the version to update to.
pub fn load(dir: &Path) -> Option<String> {
    let (level, version) = read(dir, env!("CARGO_PKG_VERSION"))?;
    NOW.store(level as u8, Ordering::SeqCst);
    Some(version)
}

fn read(dir: &Path, current: &str) -> Option<(Level, String)> {
    let text = std::fs::read_to_string(dir.join(FILE)).ok()?;
    let (level, version) = text.split_once(' ')?;
    (parse_version(current) < Some(parse_version(version)?))
        .then(|| (Level::named(level), version.to_string()))
}

/// Held by tests that change the level, and by those that use the internet,
/// which a quarantine would stop halfway.
#[cfg(test)]
pub static ALONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strictest_one_that_is_newer_counts() {
        let latest = serde_json::json!({ "version": "0.9.3", "critical": {
            "0.9.2": "install", "0.9.0": "quarantine", "0.8.9": "block", "0.8.5": "something new"
        } });
        assert_eq!(level_for("0.8.4", &latest), Some(Level::Quarantine));
        assert_eq!(level_for("0.9.2-dev.3", &latest), Some(Level::Install));
        assert_eq!(level_for("0.9.3-dev.1", &latest), None);
        assert_eq!(level_for("0.9.0", &latest), Some(Level::Install));
        assert_eq!(level_for("0.9.2", &latest), None);
        assert_eq!(level_for("0.9.3", &latest), None);
        let odd = serde_json::json!({ "critical": { "0.8.5": "something new", "soon": "block" } });
        assert_eq!(level_for("0.8.4", &odd), Some(Level::Install));
        assert_eq!(level_for("0.8.4", &serde_json::json!({})), None);
    }

    #[test]
    fn a_level_lasts_until_the_update() {
        let _alone = ALONE.blocking_lock();
        let dir = std::env::temp_dir().join(format!("leonida-level-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        keep(&dir, Some((Level::Block, "0.9.0")));
        assert!(blocks() && !quarantined() && !refuses("connect"));
        assert_eq!(read(&dir, "0.8.9"), Some((Level::Block, "0.9.0".into())));
        assert_eq!(read(&dir, "0.9.0"), None);
        keep(&dir, Some((Level::Quarantine, "0.9.0")));
        assert!(blocks() && refuses("ping_all") && !refuses("update_state"));
        keep(&dir, None);
        assert!(!blocks() && read(&dir, "0.8.9").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
