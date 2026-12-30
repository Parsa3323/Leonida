//! Proxy Chain: one server through another, up to five. The first is the only
//! one that sees this device, and sites only see the last.
//!
//! `chain://` and the servers' links in base64, one per line, first to last.

use crate::profile::decode_b64;
use base64::Engine;

pub const MOST: usize = 5;

pub fn is_link(raw: &str) -> bool {
    raw.get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("chain://"))
}

pub fn to_link(links: &[String]) -> String {
    let all = links.join("\n");
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(all);
    format!("chain://{b64}")
}

/// The links in it, first to last.
pub fn parse(raw: &str) -> Result<Vec<String>, String> {
    const BAD: &str = "Not a proxy chain";
    let body = raw.trim().get(8..).ok_or(BAD)?;
    let body = body.split(['#', '?']).next().unwrap_or(body);
    let text = decode_b64(body)
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or(BAD)?;
    let links: Vec<String> = text
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    check(&links)?;
    Ok(links)
}

pub fn check(links: &[String]) -> Result<(), String> {
    if links.len() < 2 {
        return Err("A proxy chain needs at least two servers".into());
    }
    if links.len() > MOST {
        return Err(format!("A proxy chain can have {MOST} servers at most"));
    }
    for (i, link) in links.iter().enumerate() {
        if is_link(link) {
            return Err("A proxy chain can't have another one in it".into());
        }
        if !link.contains("://") {
            return Err("OpenVPN servers can't be in a proxy chain".into());
        }
        if i > 0 && super::is_link(link) {
            return Err("An SSH server can only be the first in a proxy chain".into());
        }
    }
    Ok(())
}
