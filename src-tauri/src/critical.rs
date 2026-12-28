//! Critical updates: releases that everyone older should have right away.
//!
//! The release's `latest.json` names the newest critical version. Any older
//! Leonida downloads the newest release straight away, also while connected,
//! and installs it as soon as the VPN is off. It holds for later releases
//! too, so whoever skipped the critical one still gets it.

use crate::updates::parse_version;
use serde::Serialize;

/// What the page shows about one.
#[derive(Clone, PartialEq, Serialize)]
pub struct Critical {
    pub version: String,
    pub stage: Stage,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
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

/// Whether this Leonida is older than the critical version in `latest`.
pub fn needed(latest: &serde_json::Value) -> bool {
    older(env!("CARGO_PKG_VERSION"), latest)
}

fn older(current: &str, latest: &serde_json::Value) -> bool {
    let critical = latest["critical"].as_str().and_then(parse_version);
    critical.is_some() && parse_version(current) < critical
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_versions_before_the_critical_one() {
        let latest = serde_json::json!({ "version": "0.9.1", "critical": "0.9.0" });
        assert!(older("0.8.9", &latest));
        assert!(!older("0.9.0", &latest));
        assert!(!older("0.9.1", &latest));
        assert!(!older("0.8.9", &serde_json::json!({ "version": "0.9.1" })));
        assert!(!older("0.8.9", &serde_json::json!({ "critical": "soon" })));
    }
}
