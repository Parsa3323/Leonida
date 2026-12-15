//! Servers that are other panels: another Leonida Panel, Marzban,
//! PasarGuard, Marzneshin, 3x-ui, x-ui, Hiddify and s-ui. For each person given one, the panel makes an
//! account there, keeps it in step with theirs here, reads the data it used,
//! and hands Leonida that account's subscription.

use crate::{App, Shared};
use reqwest::{Method, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::Duration;

/// The kinds of panel, as (id, name people know it by).
pub const KINDS: [(&str, &str); 8] = [
    ("leonida", "Leonida Panel"),
    ("marzban", "Marzban"),
    ("pasarguard", "PasarGuard"),
    ("marzneshin", "Marzneshin"),
    ("3x-ui", "3x-ui"),
    ("x-ui", "x-ui"),
    ("hiddify", "Hiddify"),
    ("s-ui", "s-ui"),
];

pub fn kind_name(kind: &str) -> Option<&'static str> {
    KINDS.iter().find(|(k, _)| *k == kind).map(|(_, n)| *n)
}

/// How the panel reaches another panel. Kept with the server.
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Conf {
    pub kind: String,
    pub address: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub token: String,
    /// Inbounds, groups or services people get there, by name or id, comma
    /// separated. Empty for all of them.
    #[serde(default)]
    pub inbounds: String,
    /// Where people's subscriptions are, for panels whose API doesn't say.
    #[serde(default)]
    pub sub: String,
    /// Accept a certificate the system doesn't trust, like a self-signed one.
    #[serde(default)]
    pub insecure: bool,
}

/// A connection as the owner's page sees it: no secrets.
#[derive(Serialize)]
pub struct View {
    pub kind: String,
    pub address: String,
    pub username: String,
    pub has_password: bool,
    pub has_token: bool,
    pub inbounds: String,
    pub sub: String,
    pub insecure: bool,
}

impl Conf {
    pub fn view(&self) -> View {
        View {
            kind: self.kind.clone(),
            address: self.address.clone(),
            username: self.username.clone(),
            has_password: !self.password.is_empty(),
            has_token: !self.token.is_empty(),
            inbounds: self.inbounds.clone(),
            sub: self.sub.clone(),
            insecure: self.insecure,
        }
    }
}

/// A connection as the owner sends it. A password or token left out stays.
#[derive(Deserialize)]
pub struct Input {
    pub kind: String,
    pub address: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub inbounds: String,
    #[serde(default)]
    pub sub: String,
    #[serde(default)]
    pub insecure: bool,
}

impl Input {
    /// The new connection, keeping the secrets of `old` that weren't sent.
    pub fn into_conf(self, old: Option<&Conf>) -> Result<Conf, String> {
        if kind_name(&self.kind).is_none() {
            return Err("Choose which panel it is".into());
        }
        let address = self.address.trim().to_string();
        if !address.starts_with("https://") && !address.starts_with("http://") {
            return Err("Write the panel's address with https:// or http://".into());
        }
        let sub = self.sub.trim().to_string();
        if !sub.is_empty() && !sub.starts_with("https://") && !sub.starts_with("http://") {
            return Err("Write the subscription address with https:// or http://".into());
        }
        Ok(Conf {
            kind: self.kind,
            address,
            username: self.username.trim().to_string(),
            password: self
                .password
                .or_else(|| old.map(|o| o.password.clone()))
                .unwrap_or_default(),
            token: self
                .token
                .map(|t| t.trim().to_string())
                .or_else(|| old.map(|o| o.token.clone()))
                .unwrap_or_default(),
            inbounds: self.inbounds.trim().to_string(),
            sub,
            insecure: self.insecure,
        })
    }
}

/// What a person should have on the other panel.
#[derive(Clone)]
pub struct Want {
    pub name: String,
    pub active: bool,
    /// Unix seconds, or none for no end.
    pub expire: Option<i64>,
    pub note: String,
}

impl Want {
    /// Changes when the account there must be changed.
    pub fn state(&self) -> String {
        format!("{}|{}|{}", self.active, self.expire.unwrap_or(0), self.note)
    }
}

/// A person's account on the other panel.
#[derive(Clone)]
pub struct Account {
    pub name: String,
    /// What the other panel knows it by, besides its name.
    pub reference: String,
    pub sub: String,
}

/// The name a person gets on the other panel: letters, digits and _, which
/// every one of them takes, and their id here so two never meet.
pub fn remote_name(user: i64, username: &str) -> String {
    let clean: String = username
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let end = format!("_{user}");
    let room = 32 - end.len();
    let head = if clean.is_empty() { "user" } else { &clean };
    format!("{}{end}", &head[..head.len().min(room)])
}

fn random(len: usize) -> String {
    let chars = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut b = vec![0u8; len];
    getrandom::fill(&mut b).expect("no randomness");
    b.iter()
        .map(|x| chars[*x as usize % chars.len()] as char)
        .collect()
}

fn base64_key(bytes: usize) -> String {
    use base64::Engine;
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).expect("no randomness");
    base64::engine::general_purpose::STANDARD.encode(b)
}

const GB: f64 = 1_073_741_824.0;

/// Days from now until `expire`, at least one, or ten years for no end.
fn days_left(expire: Option<i64>) -> i64 {
    match expire {
        Some(e) => ((e - crate::db::now()) as f64 / 86_400.0).ceil().max(1.0) as i64,
        None => 3650,
    }
}

/// A date as YYYY-MM-DD, or with the time, in UTC.
fn date(unix: i64, with_time: bool) -> String {
    let t =
        time::OffsetDateTime::from_unix_timestamp(unix).unwrap_or(time::OffsetDateTime::UNIX_EPOCH);
    let d = format!("{:04}-{:02}-{:02}", t.year(), t.month() as u8, t.day());
    if with_time {
        format!("{d}T{:02}:{:02}:{:02}", t.hour(), t.minute(), t.second())
    } else {
        d
    }
}

/// The names or ids the owner wrote, to choose inbounds, groups or services.
fn chosen(list: &str) -> Vec<String> {
    list.split([',', '\n'])
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Whether an inbound, group or service is one of those chosen, by any of
/// its names.
fn is_chosen(wanted: &[String], names: &[String]) -> bool {
    wanted.is_empty()
        || names
            .iter()
            .any(|n| wanted.contains(&n.trim().to_ascii_lowercase()))
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

/// The first value under `key` anywhere in `v`.
fn find<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(key).or_else(|| m.values().find_map(|x| find(x, key))),
        Value::Array(a) => a.iter().find_map(|x| find(x, key)),
        _ => None,
    }
}

/// Why a call failed: the other panel's own words where it gave them.
struct Fail {
    status: u16,
    message: String,
}

impl Fail {
    fn missing(&self) -> bool {
        self.status == 404
    }
}

enum Body {
    None,
    Json(Value),
    Form(Vec<(String, String)>),
}

/// A signed-in connection to another panel.
pub struct Remote {
    http: reqwest::Client,
    kind: String,
    /// The address API paths hang off.
    base: String,
    headers: Vec<(&'static str, String)>,
    /// What people get there: Marzban's proxies and inbounds, PasarGuard's
    /// groups, Marzneshin's services, or inbounds as (id, protocol).
    plan: Value,
    /// 3x-ui before its clients API, and x-ui: each person goes on one inbound.
    old: bool,
    /// Where subscriptions are, for panels whose API doesn't say.
    sub_base: String,
    /// Another Leonida Panel's users, read once when signing in, so each
    /// round costs it a few requests and not one for each person.
    users: Vec<Value>,
}

impl Remote {
    async fn call(&self, method: Method, path: &str, body: Body) -> Result<Value, Fail> {
        let url = format!("{}{path}", self.base);
        let mut r = self.http.request(method, &url);
        for (k, v) in &self.headers {
            r = r.header(*k, v);
        }
        r = match body {
            Body::None => r,
            Body::Json(v) => r.json(&v),
            Body::Form(f) => r.form(&f),
        };
        let res = r.send().await.map_err(|e| Fail {
            status: 0,
            message: if e.is_timeout() {
                "The panel didn't answer in time".into()
            } else if e.is_connect() {
                "Can't reach the panel. Check its address".into()
            } else {
                format!("Can't reach the panel: {e}")
            },
        })?;
        let status = res.status().as_u16();
        let body = res.text().await.unwrap_or_default();
        let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        if !(200..300).contains(&status) {
            let said = ["detail", "msg", "message", "error"]
                .iter()
                .find_map(|k| v.get(*k).map(text))
                .filter(|s| !s.is_empty() && s.len() < 300);
            return Err(Fail {
                status,
                message: match (status, said) {
                    (401 | 403, _) => {
                        "The panel refused the sign-in. Check the username, password or token"
                            .into()
                    }
                    (_, Some(s)) => format!("The panel said: {s}"),
                    (404, None) => "The panel has no such page. Check its address".into(),
                    _ => format!("The panel answered {status}"),
                },
            });
        }
        // x-ui and s-ui answer 200 with success false.
        if v.get("success") == Some(&Value::Bool(false)) {
            let msg = v.get("msg").map(text).unwrap_or_default();
            let gone = msg.to_ascii_lowercase();
            let missing = gone.contains("not found")
                || gone.contains("not exist")
                || gone.contains("record not found")
                || gone.contains("no client");
            return Err(Fail {
                status: if missing { 404 } else { 400 },
                message: if msg.is_empty() {
                    "The panel turned that down".into()
                } else {
                    format!("The panel said: {msg}")
                },
            });
        }
        Ok(v)
    }

    async fn get(&self, path: &str) -> Result<Value, String> {
        self.call(Method::GET, path, Body::None)
            .await
            .map_err(|f| f.message)
    }

    /// Signs in and learns what people get there.
    pub async fn open(conf: &Conf) -> Result<Remote, String> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .cookie_store(true)
            .danger_accept_invalid_certs(conf.insecure)
            .user_agent("Leonida Panel")
            .build()
            .map_err(|e| e.to_string())?;
        let address = conf.address.trim().trim_end_matches('/').to_string();
        let mut r = Remote {
            http,
            kind: conf.kind.clone(),
            base: address.clone(),
            headers: Vec::new(),
            plan: Value::Null,
            old: false,
            sub_base: String::new(),
            users: Vec::new(),
        };
        let wanted = chosen(&conf.inbounds);
        match conf.kind.as_str() {
            "marzban" | "pasarguard" | "marzneshin" => {
                let token_path = if conf.kind == "marzneshin" {
                    "/api/admins/token"
                } else {
                    "/api/admin/token"
                };
                r.sign_in_token(conf, token_path).await?;
                r.plan = match conf.kind.as_str() {
                    "marzban" => r.marzban_plan(&wanted).await?,
                    "pasarguard" => {
                        r.list_plan("/api/groups", "groups", &wanted, "a group")
                            .await?
                    }
                    _ => {
                        r.list_plan("/api/services?size=100", "items", &wanted, "a service")
                            .await?
                    }
                };
            }
            "3x-ui" | "x-ui" => {
                r.sign_in_xui(conf).await?;
                r.xui_plan(&wanted).await?;
                r.sub_base = r.sub_address(conf).await?;
            }
            "hiddify" => {
                r.sign_in_hiddify(conf)?;
                r.get("/me/").await?;
                r.sub_base = r.hiddify_sub(conf).await?;
            }
            "leonida" => {
                if !conf.token.starts_with("lp_") {
                    return Err("Make an API key that can change things on that panel, in its Settings, and paste it here".into());
                }
                r.base = format!("{address}/api");
                r.headers
                    .push(("Authorization", format!("Bearer {}", conf.token)));
                r.leonida_plan(&wanted).await?;
                r.users = r
                    .get("/users")
                    .await?
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                r.sub_base = conf.sub.trim().trim_end_matches('/').to_string();
            }
            "s-ui" => {
                if conf.token.is_empty() {
                    return Err(
                        "Make an API token in s-ui (Admins, then API tokens) and paste it here"
                            .into(),
                    );
                }
                r.base = format!("{address}/apiv2");
                r.headers.push(("Token", conf.token.clone()));
                r.sui_plan(&wanted).await?;
                r.sub_base = r.sub_address(conf).await?;
            }
            _ => return Err("Choose which panel it is".into()),
        }
        Ok(r)
    }

    /// Marzban and its forks hand out a token for the admin's username and
    /// password. A token the owner pasted is used as it is.
    async fn sign_in_token(&mut self, conf: &Conf, path: &str) -> Result<(), String> {
        let token = if !conf.token.is_empty() {
            conf.token.clone()
        } else {
            if conf.username.is_empty() || conf.password.is_empty() {
                return Err("Write the panel's admin username and password".into());
            }
            let v = self
                .call(
                    Method::POST,
                    path,
                    Body::Form(vec![
                        ("username".into(), conf.username.clone()),
                        ("password".into(), conf.password.clone()),
                    ]),
                )
                .await
                .map_err(|f| f.message)?;
            v.get("access_token")
                .and_then(Value::as_str)
                .ok_or("The panel didn't give a sign-in token. Is it the right kind of panel?")?
                .to_string()
        };
        self.headers
            .push(("Authorization", format!("Bearer {token}")));
        Ok(())
    }

    /// Every protocol with a chosen inbound, as Marzban takes them.
    async fn marzban_plan(&self, wanted: &[String]) -> Result<Value, String> {
        let all = self.get("/api/inbounds").await?;
        let mut proxies = serde_json::Map::new();
        let mut inbounds = serde_json::Map::new();
        for (proto, list) in all.as_object().into_iter().flatten() {
            let tags: Vec<Value> = list
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|i| i.get("tag").and_then(Value::as_str))
                .filter(|t| is_chosen(wanted, &[t.to_string()]))
                .map(|t| json!(t))
                .collect();
            if !tags.is_empty() {
                proxies.insert(proto.clone(), json!({}));
                inbounds.insert(proto.clone(), json!(tags));
            }
        }
        if proxies.is_empty() {
            return Err(if wanted.is_empty() {
                "The panel has no inbounds yet".into()
            } else {
                "None of those inbounds are on the panel".into()
            });
        }
        Ok(json!({ "proxies": proxies, "inbounds": inbounds }))
    }

    /// The ids of the chosen groups or services.
    async fn list_plan(
        &self,
        path: &str,
        key: &str,
        wanted: &[String],
        what: &str,
    ) -> Result<Value, String> {
        let v = self.get(path).await?;
        let ids: Vec<Value> = v
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|g| g.get("is_disabled") != Some(&Value::Bool(true)))
            .filter(|g| {
                is_chosen(
                    wanted,
                    &[
                        g.get("name").map(text).unwrap_or_default(),
                        g.get("id").map(text).unwrap_or_default(),
                    ],
                )
            })
            .filter_map(|g| g.get("id").cloned())
            .collect();
        if ids.is_empty() {
            return Err(if wanted.is_empty() {
                format!("Make {what} on the panel first: people get their inbounds from it")
            } else {
                format!("None of those names match {what} on the panel")
            });
        }
        Ok(json!(ids))
    }

    async fn sign_in_xui(&mut self, conf: &Conf) -> Result<(), String> {
        if !conf.token.is_empty() {
            // 3x-ui's API tokens skip the session and its CSRF check.
            self.headers
                .push(("Authorization", format!("Bearer {}", conf.token)));
        } else {
            if conf.username.is_empty() || conf.password.is_empty() {
                return Err("Write the panel's admin username and password".into());
            }
            self.call(
                Method::POST,
                "/login",
                Body::Json(json!({ "username": conf.username, "password": conf.password })),
            )
            .await
            .map_err(|f| {
                if f.status == 400 {
                    "The panel refused the sign-in. Check the username and password".into()
                } else {
                    f.message
                }
            })?;
            // Newer 3x-ui wants this token back on every change.
            if let Ok(v) = self.get("/csrf-token").await
                && let Some(t) = v.get("obj").and_then(Value::as_str)
            {
                self.headers.push(("X-CSRF-Token", t.to_string()));
            }
        }
        Ok(())
    }

    /// Where the inbound routes of this 3x-ui or x-ui are.
    fn inbounds_path(&self) -> &'static str {
        if self.kind == "x-ui" {
            "/xui/API/inbounds"
        } else {
            "/panel/api/inbounds"
        }
    }

    async fn xui_plan(&mut self, wanted: &[String]) -> Result<(), String> {
        let list = if self.kind == "x-ui" {
            self.get("/xui/API/inbounds/").await?
        } else {
            self.get("/panel/api/inbounds/list").await?
        };
        self.old = self.kind == "x-ui"
            || matches!(
                self.call(Method::GET, "/panel/api/clients/list", Body::None).await,
                Err(f) if f.missing()
            );
        let protocols: &[&str] = if self.old {
            &["vless", "vmess", "trojan"]
        } else {
            &["vless", "vmess", "trojan", "shadowsocks"]
        };
        let mut picked: Vec<Value> = list
            .get("obj")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|i| i.get("enable") != Some(&Value::Bool(false)))
            .filter(|i| {
                let p = i.get("protocol").map(text).unwrap_or_default();
                protocols.contains(&p.as_str())
            })
            .filter(|i| {
                is_chosen(
                    wanted,
                    &[
                        i.get("id").map(text).unwrap_or_default(),
                        i.get("remark").map(text).unwrap_or_default(),
                        i.get("tag").map(text).unwrap_or_default(),
                    ],
                )
            })
            .map(|i| json!({ "id": i.get("id").cloned().unwrap_or(Value::Null), "protocol": i.get("protocol").map(text).unwrap_or_default() }))
            .collect();
        if picked.is_empty() {
            return Err(if wanted.is_empty() {
                "Add a VLESS, VMess or Trojan inbound on the panel first".into()
            } else {
                "None of those inbounds are on the panel, or they're turned off".into()
            });
        }
        // An email is one client on these, so a person gets one inbound.
        if self.old {
            picked.truncate(1);
        }
        self.plan = json!(picked);
        Ok(())
    }

    /// The subscription address the owner wrote, or the one in the panel's
    /// own settings.
    async fn sub_address(&self, conf: &Conf) -> Result<String, String> {
        let mut sub = conf.sub.trim().to_string();
        if sub.is_empty() {
            let settings = match self.kind.as_str() {
                "3x-ui" => {
                    self.call(Method::POST, "/panel/setting/all", Body::None)
                        .await
                }
                "x-ui" => {
                    self.call(Method::POST, "/xui/setting/all", Body::None)
                        .await
                }
                _ => self.call(Method::GET, "/settings", Body::None).await,
            };
            if let Ok(v) = settings {
                sub = sub_from_settings(&v, &conf.address).unwrap_or_default();
            }
        }
        if sub.is_empty() {
            return Err(format!(
                "Write where {}'s subscriptions are, like https://example.com:2096/sub/",
                kind_name(&self.kind).unwrap_or("the panel")
            ));
        }
        if !sub.ends_with('/') {
            sub.push('/');
        }
        Ok(sub)
    }

    fn sign_in_hiddify(&mut self, conf: &Conf) -> Result<(), String> {
        let url = Url::parse(conf.address.trim()).map_err(|_| "That isn't a web address")?;
        let parts: Vec<&str> = url
            .path_segments()
            .map(|s| s.filter(|p| !p.is_empty()).collect())
            .unwrap_or_default();
        let is_uuid = |s: &str| s.len() == 36 && s.chars().filter(|c| *c == '-').count() == 4;
        let key = parts
            .iter()
            .find(|p| is_uuid(p))
            .map(|s| s.to_string())
            .or_else(|| (!conf.token.is_empty()).then(|| conf.token.clone()))
            .ok_or("Paste the admin link Hiddify gives you, with its secret code in it")?;
        let path = parts.first().filter(|p| !is_uuid(p)).ok_or(
            "Paste the admin link Hiddify gives you, like https://example.com/path/secret-code/",
        )?;
        let origin = url.origin().ascii_serialization();
        self.base = format!("{origin}/{path}/api/v2/admin");
        self.headers.push(("Hiddify-API-Key", key));
        Ok(())
    }

    /// Where Hiddify's user pages are: the address the owner wrote, or the
    /// one its users page reports.
    async fn hiddify_sub(&self, conf: &Conf) -> Result<String, String> {
        let mut sub = conf.sub.trim().to_string();
        if sub.is_empty()
            && let Ok(v) = self.get("/users/").await
            && let Some(base) = find(&v, "link_domains")
                .and_then(Value::as_array)
                .and_then(|d| d.first())
                .and_then(|d| d.get("base"))
                .and_then(Value::as_str)
        {
            sub = base.to_string();
        }
        if sub.is_empty() {
            return Err(
                "Write where Hiddify's user links are, like https://example.com/client-path/"
                    .into(),
            );
        }
        if !sub.ends_with('/') {
            sub.push('/');
        }
        Ok(sub)
    }

    /// Another Leonida Panel's servers people get there.
    async fn leonida_plan(&mut self, wanted: &[String]) -> Result<(), String> {
        let v = self.get("/servers").await?;
        let ids: Vec<Value> = v
            .as_array()
            .into_iter()
            .flatten()
            // Its own connected panels would be a panel inside a panel.
            .filter(|s| s.get("remote").is_none_or(Value::is_null))
            .filter(|s| {
                is_chosen(
                    wanted,
                    &[
                        s.get("id").map(text).unwrap_or_default(),
                        s.get("name").map(text).unwrap_or_default(),
                    ],
                )
            })
            .filter_map(|s| s.get("id").cloned())
            .collect();
        if ids.is_empty() {
            return Err(if wanted.is_empty() {
                "Add a server on that panel first, like an inbound on its Xray page".into()
            } else {
                "None of those servers are on that panel".into()
            });
        }
        self.plan = json!(ids);
        Ok(())
    }

    fn leonida_user(&self, name: &str) -> Option<&Value> {
        self.users
            .iter()
            .find(|u| u["username"].as_str() == Some(name))
    }

    fn leonida_body(&self, w: &Want) -> Value {
        json!({
            "username": w.name,
            "note": w.note,
            "enabled": w.active,
            "expire": w.expire,
            "servers": self.plan,
            "data_limit": null,
        })
    }

    /// A person's subscription on another Leonida Panel, at the address
    /// this panel reaches it by, or the one the owner wrote.
    async fn leonida_sub(&self, id: &str, address: &str) -> Result<String, String> {
        let v = self.get(&format!("/users/{id}/sub")).await?;
        let path = text(&v["path"]);
        if path.is_empty() {
            return Err("That panel didn't give a subscription link".into());
        }
        Ok(if self.sub_base.is_empty() {
            format!("{}{path}", address.trim().trim_end_matches('/'))
        } else {
            let token = path.rsplit('/').next().unwrap_or_default();
            format!("{}/{token}", self.sub_base)
        })
    }

    async fn sui_plan(&mut self, wanted: &[String]) -> Result<(), String> {
        let v = self.get("/inbounds").await?;
        let known = [
            "vless",
            "vmess",
            "trojan",
            "shadowsocks",
            "hysteria2",
            "hysteria",
            "tuic",
            "anytls",
            "naive",
            "shadowtls",
            "mixed",
            "socks",
            "http",
        ];
        let ids: Vec<Value> = v
            .get("obj")
            .and_then(|o| o.get("inbounds"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|i| known.contains(&i.get("type").map(text).unwrap_or_default().as_str()))
            .filter(|i| {
                is_chosen(
                    wanted,
                    &[
                        i.get("id").map(text).unwrap_or_default(),
                        i.get("tag").map(text).unwrap_or_default(),
                    ],
                )
            })
            .filter_map(|i| i.get("id").cloned())
            .collect();
        if ids.is_empty() {
            return Err(if wanted.is_empty() {
                "Add an inbound on the panel first".into()
            } else {
                "None of those inbounds are on the panel".into()
            });
        }
        self.plan = json!(ids);
        Ok(())
    }

    /// A subscription link the panel gave, made whole if it's only a path.
    fn whole(&self, sub: &str, address: &str) -> String {
        if sub.starts_with('/') {
            let origin = Url::parse(address)
                .map(|u| u.origin().ascii_serialization())
                .unwrap_or_default();
            format!("{origin}{sub}")
        } else {
            sub.to_string()
        }
    }

    /// Makes a person's account. One that's already there with their name is
    /// taken over, so an account made before a crash isn't made twice.
    pub async fn create(&self, w: &Want, address: &str) -> Result<Account, String> {
        let name = w.name.clone();
        match self.kind.as_str() {
            "marzban" | "pasarguard" => {
                let mut body = json!({
                    "username": name,
                    "expire": w.expire,
                    "data_limit": 0,
                    "data_limit_reset_strategy": "no_reset",
                    "status": "active",
                    "note": w.note,
                });
                if self.kind == "marzban" {
                    body["proxies"] = self.plan["proxies"].clone();
                    body["inbounds"] = self.plan["inbounds"].clone();
                } else {
                    body["group_ids"] = self.plan.clone();
                }
                let v = match self.call(Method::POST, "/api/user", Body::Json(body)).await {
                    Ok(v) => v,
                    Err(f) if f.status == 409 => self.get(&format!("/api/user/{name}")).await?,
                    Err(f) => return Err(f.message),
                };
                let a = Account {
                    sub: self.whole(&text(&v["subscription_url"]), address),
                    reference: name.clone(),
                    name,
                };
                self.update(&a, w).await?;
                Ok(a)
            }
            "marzneshin" => {
                let body = self.marzneshin_body(w);
                let v = match self
                    .call(Method::POST, "/api/users", Body::Json(body))
                    .await
                {
                    Ok(v) => v,
                    Err(f) if f.status == 409 => self.get(&format!("/api/users/{name}")).await?,
                    Err(f) => return Err(f.message),
                };
                let a = Account {
                    sub: self.whole(&text(&v["subscription_url"]), address),
                    reference: name.clone(),
                    name,
                };
                self.update(&a, w).await?;
                Ok(a)
            }
            "3x-ui" | "x-ui" if !self.old => {
                let sub_id = random(16);
                let ids: Vec<Value> = self
                    .plan
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|i| i["id"].clone())
                    .collect();
                let body = json!({
                    "client": {
                        "email": name, "subId": sub_id, "enable": w.active,
                        "expiryTime": w.expire.map_or(0, |e| e * 1000),
                        "totalGB": 0, "limitIp": 0, "tgId": 0, "comment": w.note,
                    },
                    "inboundIds": ids,
                });
                let sub_id = match self
                    .call(Method::POST, "/panel/api/clients/add", Body::Json(body))
                    .await
                {
                    Ok(_) => sub_id,
                    Err(f) => {
                        // Already there from an earlier try: take it over.
                        let there = self
                            .get(&format!("/panel/api/clients/get/{name}"))
                            .await
                            .map_err(|_| f.message.clone())?;
                        let id = find(&there, "subId").map(text).unwrap_or_default();
                        if id.is_empty() {
                            return Err(f.message);
                        }
                        id
                    }
                };
                let a = Account {
                    sub: format!("{}{sub_id}", self.sub_base),
                    reference: sub_id,
                    name,
                };
                self.update(&a, w).await?;
                Ok(a)
            }
            "3x-ui" | "x-ui" => {
                let inbound = &self.plan[0];
                let id = crate::db::new_key();
                let sub_id = random(16);
                let reference = format!(
                    "{}|{id}|{}|{sub_id}",
                    text(&inbound["id"]),
                    text(&inbound["protocol"])
                );
                let a = Account {
                    sub: format!("{}{sub_id}", self.sub_base),
                    reference,
                    name,
                };
                let path = format!("{}/addClient", self.inbounds_path());
                self.call(Method::POST, &path, Body::Json(self.old_client(&a, w)))
                    .await
                    .map_err(|f| f.message)?;
                Ok(a)
            }
            "hiddify" => {
                let mut body = self.hiddify_body(w);
                body["name"] = json!(name);
                body["usage_limit_GB"] = json!(100_000);
                body["mode"] = json!("no_reset");
                let v = self
                    .call(Method::POST, "/user/", Body::Json(body))
                    .await
                    .map_err(|f| f.message)?;
                let uuid = text(&v["uuid"]);
                if uuid.is_empty() {
                    return Err("Hiddify didn't say which account it made".into());
                }
                Ok(Account {
                    sub: format!("{}{uuid}/sub/", self.sub_base),
                    reference: uuid,
                    name,
                })
            }
            "leonida" => {
                let id = match self.leonida_user(&name) {
                    Some(u) => {
                        let id = text(&u["id"]);
                        self.call(
                            Method::PUT,
                            &format!("/users/{id}"),
                            Body::Json(self.leonida_body(w)),
                        )
                        .await
                        .map_err(|f| f.message)?;
                        id
                    }
                    None => {
                        let mut body = self.leonida_body(w);
                        // No one signs in with it: Leonida gets the subscription.
                        body["password"] = json!(random(24));
                        let v = self
                            .call(Method::POST, "/users", Body::Json(body))
                            .await
                            .map_err(|f| f.message)?;
                        text(&v["id"])
                    }
                };
                if id.is_empty() {
                    return Err("That panel didn't say which account it made".into());
                }
                Ok(Account {
                    sub: self.leonida_sub(&id, address).await?,
                    reference: id,
                    name,
                })
            }
            "s-ui" => {
                let id = match self.sui_find(&name).await? {
                    Some(c) => text(&c["id"]),
                    None => {
                        let client = json!({
                            "enable": w.active,
                            "name": name,
                            "config": sui_configs(&name),
                            "inbounds": self.plan,
                            "links": [],
                            "volume": 0,
                            "expiry": w.expire.unwrap_or(0),
                            "up": 0,
                            "down": 0,
                            "desc": w.note,
                            "group": "",
                        });
                        self.sui_save("new", &client).await?;
                        self.sui_find(&name)
                            .await?
                            .map(|c| text(&c["id"]))
                            .ok_or("s-ui didn't keep the new account")?
                    }
                };
                let a = Account {
                    sub: format!("{}{name}", self.sub_base),
                    reference: id,
                    name,
                };
                self.update(&a, w).await?;
                Ok(a)
            }
            _ => Err("Unknown panel".into()),
        }
    }

    fn marzneshin_body(&self, w: &Want) -> Value {
        json!({
            "username": w.name,
            "service_ids": self.plan,
            "expire_strategy": if w.expire.is_some() { "fixed_date" } else { "never" },
            "expire_date": w.expire.map(|e| date(e, true)),
            "data_limit": null,
            "data_limit_reset_strategy": "no_reset",
            "note": w.note,
        })
    }

    fn hiddify_body(&self, w: &Want) -> Value {
        json!({
            "enable": w.active,
            "package_days": days_left(w.expire),
            "start_date": date(crate::db::now(), false),
            "comment": w.note,
        })
    }

    /// A client on one inbound, as 3x-ui before its clients API and x-ui
    /// take it.
    fn old_client(&self, a: &Account, w: &Want) -> Value {
        let mut parts = a.reference.split('|');
        let inbound: i64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let id = parts.next().unwrap_or_default();
        let _protocol = parts.next();
        let sub_id = parts.next().unwrap_or_default();
        let client = json!({
            "id": id, "password": id, "email": a.name, "enable": w.active,
            "expiryTime": w.expire.map_or(0, |e| e * 1000), "totalGB": 0,
            "limitIp": 0, "subId": sub_id, "flow": "", "tgId": "", "reset": 0,
        });
        json!({ "id": inbound, "settings": json!({ "clients": [client] }).to_string() })
    }

    async fn sui_save(&self, action: &str, data: &Value) -> Result<(), String> {
        self.call(
            Method::POST,
            "/save",
            Body::Form(vec![
                ("object".into(), "clients".into()),
                ("action".into(), action.into()),
                ("data".into(), data.to_string()),
            ]),
        )
        .await
        .map(|_| ())
        .map_err(|f| f.message)
    }

    async fn sui_find(&self, name: &str) -> Result<Option<Value>, String> {
        let v = self.get("/clients").await?;
        Ok(v["obj"]["clients"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|c| c["name"].as_str() == Some(name))
            .cloned())
    }

    async fn sui_get(&self, id: &str) -> Result<Option<Value>, Fail> {
        let v = self
            .call(Method::GET, &format!("/clients?id={id}"), Body::None)
            .await?;
        Ok(v["obj"]["clients"]
            .as_array()
            .and_then(|a| a.first())
            .cloned())
    }

    /// Brings an account in step: on or off, and when it ends.
    pub async fn update(&self, a: &Account, w: &Want) -> Result<(), String> {
        let name = &a.name;
        let r = match self.kind.as_str() {
            "marzban" | "pasarguard" => {
                let body = json!({
                    "status": if w.active { "active" } else { "disabled" },
                    "expire": w.expire.unwrap_or(0),
                    "note": w.note,
                });
                self.call(Method::PUT, &format!("/api/user/{name}"), Body::Json(body))
                    .await
                    .map(|_| ())
            }
            "marzneshin" => {
                let body = self.marzneshin_body(w);
                match self
                    .call(Method::PUT, &format!("/api/users/{name}"), Body::Json(body))
                    .await
                {
                    Ok(_) => {
                        let what = if w.active { "enable" } else { "disable" };
                        self.call(
                            Method::POST,
                            &format!("/api/users/{name}/{what}"),
                            Body::None,
                        )
                        .await
                        .map(|_| ())
                    }
                    Err(f) => Err(f),
                }
            }
            "3x-ui" | "x-ui" if !self.old => {
                let body = json!({
                    "email": name, "enable": w.active, "subId": a.reference,
                    "expiryTime": w.expire.map_or(0, |e| e * 1000), "comment": w.note,
                });
                self.call(
                    Method::POST,
                    &format!("/panel/api/clients/update/{name}"),
                    Body::Json(body),
                )
                .await
                .map(|_| ())
            }
            "3x-ui" | "x-ui" => {
                let id = a.reference.split('|').nth(1).unwrap_or_default();
                let path = format!("{}/updateClient/{id}", self.inbounds_path());
                self.call(Method::POST, &path, Body::Json(self.old_client(a, w)))
                    .await
                    .map(|_| ())
            }
            "hiddify" => self
                .call(
                    Method::PATCH,
                    &format!("/user/{}/", a.reference),
                    Body::Json(self.hiddify_body(w)),
                )
                .await
                .map(|_| ()),
            "leonida" => {
                if !self.users.iter().any(|u| text(&u["id"]) == a.reference) {
                    return Err("Gone from that panel".into());
                }
                self.call(
                    Method::PUT,
                    &format!("/users/{}", a.reference),
                    Body::Json(self.leonida_body(w)),
                )
                .await
                .map(|_| ())
            }
            "s-ui" => match self.sui_get(&a.reference).await {
                Ok(Some(mut c)) => {
                    c["enable"] = json!(w.active);
                    c["expiry"] = json!(w.expire.unwrap_or(0));
                    c["desc"] = json!(w.note);
                    return self.sui_save("edit", &c).await;
                }
                Ok(None) => Err(Fail {
                    status: 404,
                    message: "Gone".into(),
                }),
                Err(f) => Err(f),
            },
            _ => Ok(()),
        };
        r.map_err(|f| f.message)
    }

    /// Takes an account away. One that's already gone is fine.
    pub async fn remove(&self, a: &Account) -> Result<(), String> {
        let name = &a.name;
        let r = match self.kind.as_str() {
            "marzban" | "pasarguard" => {
                self.call(Method::DELETE, &format!("/api/user/{name}"), Body::None)
                    .await
            }
            "marzneshin" => {
                self.call(Method::DELETE, &format!("/api/users/{name}"), Body::None)
                    .await
            }
            "3x-ui" | "x-ui" if !self.old => {
                self.call(
                    Method::POST,
                    &format!("/panel/api/clients/del/{name}"),
                    Body::None,
                )
                .await
            }
            "3x-ui" | "x-ui" => {
                let mut p = a.reference.split('|');
                let (inbound, id) = (p.next().unwrap_or_default(), p.next().unwrap_or_default());
                let path = format!("{}/{inbound}/delClient/{id}", self.inbounds_path());
                self.call(Method::POST, &path, Body::None).await
            }
            "hiddify" => {
                self.call(
                    Method::DELETE,
                    &format!("/user/{}/", a.reference),
                    Body::None,
                )
                .await
            }
            "leonida" => {
                if !self.users.iter().any(|u| text(&u["id"]) == a.reference) {
                    return Ok(());
                }
                self.call(
                    Method::DELETE,
                    &format!("/users/{}", a.reference),
                    Body::None,
                )
                .await
            }
            "s-ui" => {
                let id: i64 = a.reference.parse().unwrap_or(0);
                return match self.sui_save("del", &json!(id)).await {
                    Err(e) if !e.to_ascii_lowercase().contains("not found") => Err(e),
                    _ => Ok(()),
                };
            }
            _ => Ok(Value::Null),
        };
        match r {
            Ok(_) => Ok(()),
            Err(f) if f.missing() => Ok(()),
            Err(f) => Err(f.message),
        }
    }

    /// Bytes the account used so far, or none if it's gone.
    pub async fn used(&self, a: &Account) -> Result<Option<i64>, String> {
        let name = &a.name;
        let r = match self.kind.as_str() {
            "marzban" | "pasarguard" => self
                .call(Method::GET, &format!("/api/user/{name}"), Body::None)
                .await
                .map(|v| v["used_traffic"].as_f64()),
            "marzneshin" => self
                .call(Method::GET, &format!("/api/users/{name}"), Body::None)
                .await
                .map(|v| v["used_traffic"].as_f64()),
            "3x-ui" | "x-ui" => {
                let path = if self.old {
                    format!("{}/getClientTraffics/{name}", self.inbounds_path())
                } else {
                    format!("/panel/api/clients/traffic/{name}")
                };
                self.call(Method::GET, &path, Body::None)
                    .await
                    .and_then(|v| {
                        let o = &v["obj"];
                        if o.is_null() {
                            return Err(Fail {
                                status: 404,
                                message: "Gone".into(),
                            });
                        }
                        Ok(Some(
                            o["up"].as_f64().unwrap_or(0.0) + o["down"].as_f64().unwrap_or(0.0),
                        ))
                    })
            }
            "hiddify" => self
                .call(Method::GET, &format!("/user/{}/", a.reference), Body::None)
                .await
                .map(|v| v["current_usage_GB"].as_f64().map(|g| g * GB)),
            "leonida" => match self.users.iter().find(|u| text(&u["id"]) == a.reference) {
                Some(u) => Ok(u["used"].as_f64()),
                None => Err(Fail {
                    status: 404,
                    message: "Gone".into(),
                }),
            },
            "s-ui" => match self.sui_get(&a.reference).await {
                Ok(Some(c)) => Ok(Some(
                    c["up"].as_f64().unwrap_or(0.0) + c["down"].as_f64().unwrap_or(0.0),
                )),
                Ok(None) => Err(Fail {
                    status: 404,
                    message: "Gone".into(),
                }),
                Err(f) => Err(f),
            },
            _ => Ok(None),
        };
        match r {
            Ok(n) => Ok(Some(n.unwrap_or(0.0).max(0.0) as i64)),
            Err(f) if f.missing() => Ok(None),
            Err(f) => Err(f.message),
        }
    }
}

/// A subscription address from x-ui's or s-ui's own settings.
fn sub_from_settings(v: &Value, address: &str) -> Option<String> {
    let s = v.get("obj").filter(|o| o.is_object()).unwrap_or(v);
    let s = s.get("settings").filter(|o| o.is_object()).unwrap_or(s);
    let get = |k: &str| s.get(k).map(text).unwrap_or_default();
    let uri = get("subURI");
    if !uri.is_empty() {
        return Some(uri);
    }
    if get("subEnable") == "false" {
        return None;
    }
    let port = get("subPort");
    let path = get("subPath");
    if port.is_empty() || path.is_empty() {
        return None;
    }
    let host = match get("subDomain") {
        d if !d.is_empty() => d,
        _ => Url::parse(address).ok()?.host_str()?.to_string(),
    };
    let scheme = if get("subKeyFile").is_empty() && get("subCertFile").is_empty() {
        "http"
    } else {
        "https"
    };
    let path = if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    };
    Some(format!("{scheme}://{host}:{port}{path}"))
}

/// A person's keys for every protocol s-ui serves, as its own page makes them.
fn sui_configs(name: &str) -> Value {
    let password = random(10);
    let uuid = crate::db::new_key();
    let ss32 = base64_key(32);
    json!({
        "mixed": { "username": name, "password": password },
        "socks": { "username": name, "password": password },
        "http": { "username": name, "password": password },
        "shadowsocks": { "name": name, "password": ss32 },
        "shadowsocks16": { "name": name, "password": base64_key(16) },
        "shadowtls": { "name": name, "password": ss32 },
        "vmess": { "name": name, "uuid": uuid, "alterId": 0 },
        "vless": { "name": name, "uuid": uuid, "flow": "xtls-rprx-vision" },
        "anytls": { "name": name, "password": password },
        "trojan": { "name": name, "password": password },
        "naive": { "username": name, "password": password },
        "hysteria": { "name": name, "auth_str": password },
        "tuic": { "name": name, "uuid": uuid, "password": password },
        "hysteria2": { "name": name, "password": password },
    })
}

/// How each connected panel went last time, by server.
pub type Status = crate::counting::Status;

pub async fn run(app: Shared) {
    loop {
        sync(&app).await;
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(60)) => {}
            _ = app.remote_wake.notified() => {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }
    }
}

async fn sync(app: &App) {
    let servers = match app.db.lock().unwrap().remote_servers() {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut status: HashMap<i64, Status> = HashMap::new();
    for (server, conf) in servers {
        let s = match sync_one(app, server, &conf).await {
            Ok(n) => Status::Counting(n),
            Err(e) => Status::Failed(e),
        };
        status.insert(server, s);
    }
    *app.remote.lock().unwrap() = status;
}

/// Reads what each account used, then makes, changes and removes accounts
/// so they match who has the server here. The number of accounts there.
async fn sync_one(app: &App, server: i64, conf: &Conf) -> Result<usize, String> {
    let r = Remote::open(conf).await?;
    let mut problem: Option<String> = None;
    // Data first, so nothing is lost when someone is let go.
    let accounts = app
        .db
        .lock()
        .unwrap()
        .remote_accounts(server)
        .unwrap_or_default();
    let mut used = Vec::new();
    for acc in &accounts {
        match r.used(&acc.account).await {
            Ok(Some(n)) => {
                let delta = if n >= acc.used { n - acc.used } else { n };
                if delta > 0 || n != acc.used {
                    used.push((acc.user, server, delta, n));
                }
            }
            Ok(None) => {
                // Removed on the other panel: made again below if still wanted.
                let _ = app.db.lock().unwrap().drop_remote_account(server, acc.user);
            }
            Err(e) => {
                problem.get_or_insert(e);
            }
        }
    }
    if !used.is_empty() {
        let _ = app.db.lock().unwrap().add_remote_used(&used);
    }
    let (wants, accounts) = {
        let db = app.db.lock().unwrap();
        (
            db.remote_wants(server).unwrap_or_default(),
            db.remote_accounts(server).unwrap_or_default(),
        )
    };
    for (user, want) in &wants {
        let state = want.state();
        match accounts.iter().find(|a| a.user == *user) {
            None => match r.create(want, &conf.address).await {
                Ok(a) => {
                    let _ = app
                        .db
                        .lock()
                        .unwrap()
                        .save_remote_account(server, *user, &a, &state);
                }
                Err(e) => {
                    problem.get_or_insert(e);
                }
            },
            Some(a) if a.state != state => match r.update(&a.account, want).await {
                Ok(()) => {
                    let _ = app
                        .db
                        .lock()
                        .unwrap()
                        .save_remote_account(server, *user, &a.account, &state);
                }
                Err(e) => {
                    problem.get_or_insert(e);
                }
            },
            Some(_) => {}
        }
    }
    for a in accounts
        .iter()
        .filter(|a| !wants.iter().any(|(u, _)| *u == a.user))
    {
        match r.remove(&a.account).await {
            Ok(()) => {
                let _ = app.db.lock().unwrap().drop_remote_account(server, a.user);
            }
            Err(e) => {
                problem.get_or_insert(e);
            }
        }
    }
    match problem {
        Some(e) => Err(e),
        None => Ok(wants.len()),
    }
}

/// Takes everyone the panel made off a connected panel that was removed.
pub async fn forget(conf: Conf, accounts: Vec<Account>) {
    if let Ok(r) = Remote::open(&conf).await {
        for a in accounts {
            let _ = r.remove(&a).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit_every_panel() {
        assert_eq!(remote_name(5, "Sara.K"), "sarak_5");
        assert_eq!(remote_name(12, "علی"), "user_12");
        let long = remote_name(123, &"a".repeat(60));
        assert_eq!(long.len(), 32);
        assert!(long.ends_with("_123"));
    }

    #[test]
    fn subscription_address_from_settings() {
        let v = json!({ "success": true, "obj": { "subEnable": true, "subPort": 2096, "subPath": "/sub/", "subDomain": "", "subKeyFile": "", "subURI": "" } });
        assert_eq!(
            sub_from_settings(&v, "https://panel.example.com:2053/x").as_deref(),
            Some("http://panel.example.com:2096/sub/")
        );
        let v = json!({ "obj": { "subURI": "https://s.example.com/feed/" } });
        assert_eq!(
            sub_from_settings(&v, "https://a.example.com").as_deref(),
            Some("https://s.example.com/feed/")
        );
    }
}
