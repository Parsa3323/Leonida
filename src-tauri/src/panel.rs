//! Accounts on a Leonida Panel. The owner hands out a username and password;
//! signing in gives a token, kept in the system's password store, that
//! fetches the servers the owner chose for this account.

use keyring::Entry;
use serde::Deserialize;
use std::time::Duration;

pub enum Failed {
    /// The token no longer works: signed out, turned off or expired.
    SignIn(String),
    Other(String),
}

impl From<Failed> for String {
    fn from(f: Failed) -> String {
        match f {
            Failed::SignIn(e) | Failed::Other(e) => e,
        }
    }
}

fn allowed() -> bool {
    true
}

#[derive(Deserialize)]
pub struct Server {
    /// Left out by panels without data limits.
    #[serde(default)]
    pub id: Option<i64>,
    pub name: String,
    pub config: String,
    /// The OpenVPN login the owner set, so it isn't asked for.
    #[serde(default)]
    pub login: Option<crate::credentials::Credentials>,
    /// Leonida may download updates while connected through it.
    #[serde(default)]
    pub updates: bool,
    /// The connection may be shared with paired devices and the network.
    /// Panels from before this setting allow it.
    #[serde(default = "allowed")]
    pub share: bool,
    /// What to show beside it: "flag:de" or a symbol's name.
    #[serde(default)]
    pub icon: Option<String>,
}

/// A smart server, with the servers its flow picks from.
#[derive(Deserialize)]
pub struct SmartServer {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub updates: bool,
    #[serde(default = "allowed")]
    pub share: bool,
    pub flow: crate::flow::Flow,
    pub servers: Vec<Server>,
}

#[derive(Deserialize)]
pub struct Account {
    /// The panel's name, shown as the list's name.
    pub name: String,
    /// Unix seconds.
    pub expire: Option<u64>,
    pub servers: Vec<Server>,
    /// Servers that follow a flow, each a [`SmartServer`] unless a newer panel
    /// put something in it this version doesn't know. Older ones leave it out.
    #[serde(default)]
    pub smart: Vec<serde_json::Value>,
    /// Bytes used, and the most this account may use.
    #[serde(default)]
    pub used: Option<u64>,
    #[serde(default)]
    pub limit: Option<u64>,
    /// Why there are no servers, like a used-up data limit.
    #[serde(default)]
    pub blocked: Option<String>,
    /// The panel may have a question for this account.
    #[serde(default)]
    pub watch: bool,
}

/// The panel's answer to a usage report.
#[derive(Deserialize, Default)]
pub struct Reported {
    /// Servers this account may no longer use.
    #[serde(default)]
    pub stop: Vec<i64>,
    #[serde(default)]
    pub blocked: Option<String>,
    /// The panel has a question for this account now.
    #[serde(default)]
    pub ask: bool,
}

/// A question from the panel: whether to install its critical update.
#[derive(Deserialize)]
pub struct Notice {
    pub id: String,
    pub version: String,
    #[serde(default)]
    pub panel: String,
}

#[derive(Deserialize)]
struct Notices {
    ask: Option<Notice>,
}

#[derive(Deserialize)]
struct Answer {
    token: Option<String>,
    error: Option<String>,
}

/// `vpn.example.com` becomes `https://vpn.example.com`. No path, no slash.
pub fn address(input: &str) -> Result<String, String> {
    let a = input.trim().trim_end_matches('/');
    let a = if a.contains("://") {
        a.to_string()
    } else {
        format!("https://{a}")
    };
    let rest = a
        .strip_prefix("https://")
        .or_else(|| a.strip_prefix("http://"))
        .ok_or("The panel address starts with https:// or http://")?;
    if rest.is_empty() || rest.contains(['/', '?', '#', ' ']) {
        return Err("Enter the panel's address, like https://vpn.example.com".into());
    }
    Ok(a)
}

fn client() -> Result<reqwest::Client, String> {
    crate::trusting(reqwest::Client::builder())
        .user_agent(concat!("Leonida/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())
}

fn unreachable(e: reqwest::Error) -> String {
    format!("Could not reach the panel: {e}")
}

pub async fn login(address: &str, username: &str, password: &str) -> Result<String, String> {
    let body = serde_json::json!({ "username": username, "password": password }).to_string();
    let res = client()?
        .post(format!("{address}/api/client/login"))
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(unreachable)?;
    let status = res.status();
    let answer: Answer = serde_json::from_str(&res.text().await.map_err(|e| e.to_string())?)
        .map_err(|_| "That address isn't a Leonida Panel".to_string())?;
    match (answer.token, answer.error) {
        (Some(t), _) if status.is_success() => Ok(t),
        (_, Some(e)) => Err(e),
        _ => Err(format!("The panel answered {status}")),
    }
}

pub async fn account(address: &str, token: &str) -> Result<Account, Failed> {
    let res = client()
        .map_err(Failed::Other)?
        .get(format!("{address}/api/client/servers"))
        // What this version knows, so the panel can say to update for the rest.
        .header("x-leonida-can", "smart, disguise")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| Failed::Other(unreachable(e)))?;
    let status = res.status();
    let text = res.text().await.map_err(|e| Failed::Other(e.to_string()))?;
    if status.is_success() {
        return serde_json::from_str(&text)
            .map_err(|_| Failed::Other("The panel sent something Leonida can't read".into()));
    }
    let error = serde_json::from_str::<Answer>(&text)
        .ok()
        .and_then(|a| a.error)
        .unwrap_or_else(|| format!("The panel answered {status}"));
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        Err(Failed::SignIn(error))
    } else {
        Err(Failed::Other(error))
    }
}

/// Changes this account's password on the panel. The session stays.
pub async fn change_password(
    address: &str,
    token: &str,
    current: &str,
    password: &str,
) -> Result<(), String> {
    let body = serde_json::json!({ "current": current, "password": password }).to_string();
    let res = client()?
        .post(format!("{address}/api/client/password"))
        .bearer_auth(token)
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(unreachable)?;
    let status = res.status();
    if status.is_success() {
        return Ok(());
    }
    if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::METHOD_NOT_ALLOWED
    {
        return Err("This panel is too old to change passwords from Leonida. Ask its owner".into());
    }
    let text = res.text().await.unwrap_or_default();
    Err(serde_json::from_str::<Answer>(&text)
        .ok()
        .and_then(|a| a.error)
        .unwrap_or_else(|| format!("The panel answered {status}")))
}

/// Tell the panel how many bytes were used on each of its servers.
pub async fn report(address: &str, token: &str, used: &[(i64, u64)]) -> Result<Reported, Failed> {
    let used: Vec<_> = used
        .iter()
        .map(|(server, bytes)| serde_json::json!({ "server": server, "bytes": bytes }))
        .collect();
    let res = client()
        .map_err(Failed::Other)?
        .post(format!("{address}/api/client/usage"))
        .bearer_auth(token)
        .header("content-type", "application/json")
        .body(serde_json::json!({ "used": used }).to_string())
        .send()
        .await
        .map_err(|e| Failed::Other(unreachable(e)))?;
    let status = res.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(Failed::SignIn("Signed out".into()));
    }
    if !status.is_success() {
        return Err(Failed::Other(format!("The panel answered {status}")));
    }
    Ok(res.json().await.unwrap_or_default())
}

/// The panel's open question for this account, if there is one.
pub async fn notice(address: &str, token: &str) -> Result<Option<Notice>, Failed> {
    let res = client()
        .map_err(Failed::Other)?
        .get(format!("{address}/api/client/notice"))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| Failed::Other(unreachable(e)))?;
    match res.status().as_u16() {
        200 => {
            let text = res.text().await.map_err(|e| Failed::Other(e.to_string()))?;
            serde_json::from_str::<Notices>(&text)
                .map(|n| n.ask)
                .map_err(|e| Failed::Other(e.to_string()))
        }
        401 | 403 => Err(Failed::SignIn("Signed out".into())),
        n => Err(Failed::Other(format!("The panel answered {n}"))),
    }
}

/// Answers it, or says that it shows on this device. Gives false when it was
/// answered already.
pub async fn reply(
    address: &str,
    token: &str,
    id: &str,
    update: Option<bool>,
) -> Result<bool, String> {
    let body = match update {
        Some(update) => serde_json::json!({ "id": id, "update": update }),
        None => serde_json::json!({ "id": id, "shown": true }),
    };
    let res = client()?
        .post(format!("{address}/api/client/notice"))
        .bearer_auth(token)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(unreachable)?;
    match res.status().as_u16() {
        200 => Ok(true),
        409 => Ok(false),
        401 | 403 => Err("Sign in to this panel again".into()),
        n => Err(format!("The panel answered {n}")),
    }
}

/// Tells the panel which of its servers this device could reach, so it can
/// replace one that's blocked. Best effort, and through the connection at
/// `proxy` when the panel can't be reached without it.
pub async fn reach(address: &str, token: &str, tried: &[(i64, Option<u32>)], proxy: Option<u16>) {
    let tried: Vec<_> = tried
        .iter()
        .map(|(server, ms)| serde_json::json!({ "server": server, "ms": ms }))
        .collect();
    let body = serde_json::json!({ "tried": tried }).to_string();
    let through = proxy
        .and_then(|p| reqwest::Proxy::all(format!("http://127.0.0.1:{p}")).ok())
        .and_then(|p| {
            crate::trusting(reqwest::Client::builder())
                .proxy(p)
                .timeout(Duration::from_secs(20))
                .build()
                .ok()
        });
    for c in [client().ok(), through].into_iter().flatten() {
        let sent = c
            .post(format!("{address}/api/client/reach"))
            .bearer_auth(token)
            .header("content-type", "application/json")
            .body(body.clone())
            .send()
            .await;
        if sent.is_ok() {
            return;
        }
    }
}

/// Ends the session on the panel too. Best effort: the token is forgotten
/// here either way.
pub async fn logout(address: &str, token: &str) {
    if let Ok(c) = client() {
        let _ = c
            .post(format!("{address}/api/client/logout"))
            .bearer_auth(token)
            .send()
            .await;
    }
}

fn entry(id: &str) -> Option<Entry> {
    Entry::new("Leonida", &format!("panel:{id}")).ok()
}

pub fn save_token(id: &str, token: &str) -> Result<(), String> {
    entry(id)
        .ok_or("No password store")?
        .set_password(token)
        .map_err(|e| e.to_string())
}

pub fn token(id: &str) -> Option<String> {
    entry(id)?.get_password().ok()
}

pub fn forget_token(id: &str) {
    if let Some(e) = entry(id) {
        let _ = e.delete_credential();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_addresses() {
        assert_eq!(
            address("vpn.example.com").unwrap(),
            "https://vpn.example.com"
        );
        assert_eq!(
            address(" http://1.2.3.4:8080/ ").unwrap(),
            "http://1.2.3.4:8080"
        );
        assert!(address("ftp://x").is_err());
        assert!(address("https://x/y").is_err());
        assert!(address("").is_err());
    }
}
