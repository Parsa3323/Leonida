//! Subscription links: a URL that returns a list of share links, plus
//! usage info in the `subscription-userinfo` header.

use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subscription {
    pub id: String,
    pub name: String,
    pub url: String,
    /// Bytes.
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    /// Unix seconds. `None` or 0 means no expiry.
    pub expire: Option<u64>,
    /// Unix milliseconds.
    pub updated_at: u128,
    /// The username, when this is an account on a Leonida Panel. Its token
    /// is in the system's password store.
    #[serde(default)]
    pub panel: Option<String>,
    /// Why the panel gives no servers right now, like a used-up data limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
    /// The panel may have a question for this account (see `notice`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub watch: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Usage {
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    pub expire: Option<u64>,
}

/// Parse `upload=123; download=456; total=789; expire=1700000000`.
pub fn parse_userinfo(header: &str) -> Usage {
    let mut u = Usage::default();
    for part in header.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        // Some panels send floats, e.g. "total=1.073741824e+10"
        let v = v.trim();
        let n = v
            .parse::<u64>()
            .ok()
            .or_else(|| v.parse::<f64>().ok().map(|f| f as u64));
        match k.trim().to_ascii_lowercase().as_str() {
            "upload" => u.upload = n,
            "download" => u.download = n,
            "total" => u.total = n,
            "expire" => u.expire = n,
            _ => {}
        }
    }
    u
}

pub struct Fetched {
    pub body: String,
    pub usage: Usage,
    pub title: Option<String>,
}

/// A subscription's address rather than a server's own link.
pub fn is_link(config: &str) -> bool {
    let c = config.trim().to_ascii_lowercase();
    (c.starts_with("https://") || c.starts_with("http://")) && !c.contains(char::is_whitespace)
}

pub async fn fetch(url: &str, user_agent: &str) -> Result<Fetched, String> {
    let client = crate::trusting(reqwest::Client::builder())
        // Panels key their response format off the client name; v2rayN's
        // is the most widely supported.
        .user_agent(if user_agent.is_empty() {
            concat!("v2rayN/7.0 Leonida/", env!("CARGO_PKG_VERSION"))
        } else {
            user_agent
        })
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let res = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Could not reach subscription: {e}"))?;
    if !res.status().is_success() {
        return Err(format!("Subscription returned {}", res.status()));
    }
    let header = |name: &str| {
        res.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let usage = header("subscription-userinfo")
        .map(|h| parse_userinfo(&h))
        .unwrap_or_default();
    let title = header("profile-title").map(|t| match t.strip_prefix("base64:") {
        Some(b) => crate::profile::decode_b64(b)
            .and_then(|v| String::from_utf8(v).ok())
            .unwrap_or(t.clone()),
        None => t,
    });
    let body = res.text().await.map_err(|e| e.to_string())?;
    Ok(Fetched { body, usage, title })
}

/// A readable default name: the URL's host.
pub fn name_from_url(url: &str) -> String {
    url.split("://")
        .nth(1)
        .and_then(|r| r.split(['/', '?', '#']).next())
        .map(|h| h.rsplit('@').next().unwrap_or(h).to_string())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "Subscription".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_userinfo() {
        let u = parse_userinfo("upload=100; download=200; total=1000; expire=1767225600");
        assert_eq!(
            u,
            Usage {
                upload: Some(100),
                download: Some(200),
                total: Some(1000),
                expire: Some(1767225600)
            }
        );
        assert_eq!(parse_userinfo("total=1.5e3").total, Some(1500));
    }

    #[test]
    fn names_from_url() {
        assert_eq!(
            name_from_url("https://sub.example.com/abc?x=1"),
            "sub.example.com"
        );
    }
}
