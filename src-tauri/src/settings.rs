//! What the user chose on the settings page.

use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

/// What goes through a V2Ray tunnel.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Apps that follow the system proxy. The only one without admin rights.
    #[default]
    Proxy,
    All,
    /// Only `Settings::apps`.
    Only,
    /// All but `Settings::apps`.
    Except,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct App {
    /// How xray recognizes it: a program's file name without `.exe`, or a
    /// folder ending in a slash.
    pub id: String,
    pub name: String,
    /// A small PNG, base64.
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub apps: Vec<App>,
    /// Name servers for the tunnel. Windows only.
    pub dns: Vec<Ipv4Addr>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: Mode::default(),
            apps: Vec::new(),
            dns: vec![Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)],
        }
    }
}
