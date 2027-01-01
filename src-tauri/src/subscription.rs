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
    /// What else its panel says.
    #[serde(default, flatten)]
    pub about: About,
}

/// What a panel sends along with the servers, for the person to see.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct About {
    /// A message from who runs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub announce: Option<String>,
    /// Where to get help.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support: Option<String>,
    /// The subscription's own page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// How often it asks to be refreshed, in hours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<u32>,
}

/// The longest message shown.
const ANNOUNCE: usize = 300;

impl About {
    fn read(header: impl Fn(&str) -> Option<String>) -> Self {
        let text = |name: &str| {
            let t = plain(header(name)?);
            let t = t.trim();
            (!t.is_empty()).then(|| t.to_string())
        };
        // Only what opens a page or a chat.
        let link = |name: &str| {
            text(name).filter(|l| {
                let l = l.to_ascii_lowercase();
                ["https://", "http://", "tg://"]
                    .iter()
                    .any(|s| l.starts_with(s))
            })
        };
        About {
            announce: text("announce").map(|a| a.chars().take(ANNOUNCE).collect()),
            support: link("support-url"),
            page: link("profile-web-page-url"),
            every: text("profile-update-interval")
                .and_then(|h| h.parse::<f64>().ok())
                .filter(|h| *h > 0.0)
                .map(|h| (h.ceil() as u32).clamp(1, 720)),
        }
    }
}

/// Headers can't have every letter, so panels may write them in base64.
fn plain(text: String) -> String {
    match text.strip_prefix("base64:") {
        Some(b) => crate::profile::decode_b64(b)
            .and_then(|v| String::from_utf8(v).ok())
            .unwrap_or(text),
        None => text,
    }
}

/// What this device is called at one panel that limits how many devices use a
/// subscription. Made up, the same each time there, and another elsewhere.
pub fn device(key: &str, url: &str) -> String {
    use sha2::{Digest, Sha256};
    let host = name_from_url(url);
    let hash = Sha256::digest(format!("leonida device {key} {host}"));
    hash[..16].iter().map(|b| format!("{b:02x}")).collect()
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
    pub about: About,
}

/// A subscription's address rather than a server's own link.
pub fn is_link(config: &str) -> bool {
    let c = config.trim().to_ascii_lowercase();
    (c.starts_with("https://") || c.starts_with("http://")) && !c.contains(char::is_whitespace)
}

/// `key` is this device's, for [`device`].
pub async fn fetch(url: &str, user_agent: &str, key: &str) -> Result<Fetched, String> {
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
    let ask = |device: Option<String>| {
        let mut r = client.get(url);
        if let Some(d) = device {
            r = r.header("x-hwid", d);
        }
        async {
            r.send()
                .await
                .map_err(|e| format!("Could not reach subscription: {e}"))
        }
    };
    let says = |res: &reqwest::Response, name: &str| {
        let v = res.headers().get(name).and_then(|v| v.to_str().ok());
        v.is_some_and(|v| v.eq_ignore_ascii_case("true"))
    };
    let mut res = ask(None).await?;
    // Only a panel that counts devices gets to know one from another.
    if says(&res, "x-hwid-not-supported") && !key.is_empty() {
        res = ask(Some(device(key, url))).await?;
    }
    if says(&res, "x-hwid-max-devices-reached") {
        return Err("This subscription is on as many devices as it allows".into());
    }
    if !res.status().is_success() {
        return Err(format!("Subscription returned {}", res.status()));
    }
    let header = |name: &str| {
        res.headers()
            .get(name)
            .and_then(|v| std::str::from_utf8(v.as_bytes()).ok())
            .map(str::to_string)
    };
    let usage = header("subscription-userinfo")
        .map(|h| parse_userinfo(&h))
        .unwrap_or_default();
    let title = header("profile-title").map(plain);
    let about = About::read(header);
    let body = res.text().await.map_err(|e| e.to_string())?;
    Ok(Fetched {
        body,
        usage,
        title,
        about,
    })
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
    fn a_panel_can_say_more() {
        let about = About::read(|name| {
            let v = match name {
                "announce" => "base64:2LPZhNin2YU=",
                "support-url" => "https://t.me/help",
                "profile-web-page-url" => "javascript:alert(1)",
                "profile-update-interval" => "12",
                _ => return None,
            };
            Some(v.to_string())
        });
        assert_eq!(about.announce.as_deref(), Some("سلام"));
        assert_eq!(about.support.as_deref(), Some("https://t.me/help"));
        assert_eq!((about.page, about.every), (None, Some(12)));
    }

    #[test]
    fn each_panel_knows_this_device_by_another_name() {
        let a = device("k", "https://a.example/sub/1");
        assert_eq!(a, device("k", "https://a.example/sub/2"));
        assert_ne!(a, device("k", "https://b.example/sub/1"));
        assert!((10..=64).contains(&a.len()));
    }

    /// As Remnawave does it: nothing without a device, and only so many of them.
    #[tokio::test]
    async fn a_panel_that_counts_devices_gets_one() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/sub", l.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let mut asked = Vec::new();
            for _ in 0..2 {
                let (mut s, _) = l.accept().await.unwrap();
                let mut b = vec![0; 4096];
                let n = s.read(&mut b).await.unwrap();
                let text = String::from_utf8_lossy(&b[..n]).to_string();
                let has = text.contains("x-hwid: ");
                asked.push(has);
                let answer = if has {
                    "HTTP/1.1 200 OK\r\nannounce: hi\r\nconnection: close\r\ncontent-length: 2\r\n\r\nok"
                } else {
                    "HTTP/1.1 404 Not Found\r\nx-hwid-not-supported: true\r\nconnection: close\r\ncontent-length: 0\r\n\r\n"
                };
                s.write_all(answer.as_bytes()).await.unwrap();
            }
            asked
        });
        let got = fetch(&url, "", "key").await.unwrap();
        assert_eq!(
            (got.body.as_str(), got.about.announce.as_deref()),
            ("ok", Some("hi"))
        );
        assert_eq!(server.await.unwrap(), [false, true]);
    }

    #[test]
    fn names_from_url() {
        assert_eq!(
            name_from_url("https://sub.example.com/abc?x=1"),
            "sub.example.com"
        );
    }
}
