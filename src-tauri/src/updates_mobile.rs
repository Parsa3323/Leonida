//! Phones get Leonida from its APK or a store, so there's nothing to update
//! from inside it.

use serde::Serialize;
use tauri::AppHandle;

pub type Version = (u32, u32, u32);

#[derive(Default)]
pub struct Updates;

#[derive(Clone, PartialEq, Serialize)]
pub struct View {
    progress: Option<f32>,
    ready: bool,
}

impl Updates {
    pub fn view(&self) -> View {
        View {
            progress: None,
            ready: false,
        }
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

pub fn install(_: &AppHandle, _: bool) -> Result<bool, String> {
    Ok(false)
}

pub fn spawn(_: &AppHandle) {}

pub fn updated_quietly(_: &AppHandle) -> bool {
    false
}
