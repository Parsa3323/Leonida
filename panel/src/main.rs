//! Leonida Panel: an owner adds servers and users here, and Leonida signs
//! users in to get the servers they were given.
//!
//! Settings come from the environment:
//! - `PANEL_PORT`, where to listen (8080)
//! - `PANEL_DATA`, the folder for the database (`./data`)
//! - `PANEL_TRUST_PROXY=1`, behind a reverse proxy such as Caddy
//! - `PANEL_XRAY` and `PANEL_XRAY_API`, for the panel's own xray (see own.rs)
//!
//! Everything the owner's page does is also an API: send an API key made in
//! Settings as `Authorization: Bearer <key>` instead of signing in.
//!
//! `leonida-panel reset-owner` forgets the owner's account, so a new one can
//! be made with a fresh setup code.

mod ask;
mod counting;
mod db;
mod flow;
mod own;
mod push;
mod relay;
mod remote;
mod smart;
mod tunnels;
mod update;
mod xray;

use axum::{
    Json, Router,
    extract::{ConnectInfo, Path, State},
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use db::{Db, PackInput, ServerExtra, Settings, Table, UserInput, Who};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const COOKIE: &str = "panel_session";

#[derive(rust_embed::Embed)]
#[folder = "ui/dist"]
struct Ui;

struct App {
    db: Mutex<Db>,
    /// The code that lets the first visitor become the owner.
    setup_code: Mutex<Option<String>>,
    /// Failed sign-ins, by address, to slow down guessing.
    failures: Mutex<HashMap<IpAddr, (u32, Instant)>>,
    /// Behind a reverse proxy, the visitor's address is in X-Forwarded-For.
    trust_proxy: bool,
    /// Wakes the counting on servers after a change.
    wake: tokio::sync::Notify,
    /// How counting went on each server, last time.
    counting: Mutex<HashMap<i64, counting::Status>>,
    /// Wakes the work on other panels after a change.
    remote_wake: tokio::sync::Notify,
    /// How each server that is another panel went, last time.
    remote: Mutex<HashMap<i64, counting::Status>>,
    /// The panel's own xray.
    own: own::OwnState,
    /// The panel's own WireGuard and OpenVPN servers.
    tunnels: tunnels::TunnelState,
    /// The servers people reach through the panel.
    relay: relay::RelayState,
    /// Smart servers' timed parts.
    smart: smart::SmartState,
    /// Asking about the panel's critical updates.
    ask: ask::AskState,
    /// Requests made with each API key this minute, to keep a runaway script
    /// from swamping the panel.
    key_hits: Mutex<HashMap<i64, (u32, Instant)>>,
}

impl App {
    /// Something people have changed: bring the servers in step.
    fn changed(&self) {
        self.wake.notify_one();
        self.remote_wake.notify_one();
        self.relay.wake.notify_one();
    }
}

/// Who is asking, for counting wrong passwords.
fn visitor(app: &App, headers: &HeaderMap, addr: SocketAddr) -> IpAddr {
    if app.trust_proxy
        && let Some(ip) = headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next_back())
            .and_then(|v| v.trim().parse().ok())
    {
        return ip;
    }
    addr.ip()
}

type Shared = Arc<App>;

struct Error(StatusCode, String);

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        eprintln!("database: {e}");
        Error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Something went wrong. Try again".into(),
        )
    }
}

fn fail(status: StatusCode, msg: &str) -> Error {
    Error(status, msg.into())
}

type Result<T> = std::result::Result<T, Error>;

fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).expect("no randomness");
    hex::encode(b)
}

fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

async fn hash_password(password: String) -> Result<String> {
    tokio::task::spawn_blocking(move || {
        use argon2::password_hash::PasswordHasher;
        argon2::Argon2::default()
            .hash_password(password.as_bytes())
            .map(|h| h.to_string())
            .map_err(|e| e.to_string())
    })
    .await
    .ok()
    .and_then(|r| r.ok())
    .ok_or_else(|| {
        fail(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Couldn't save the password",
        )
    })
}

async fn password_matches(password: String, hash: String) -> bool {
    tokio::task::spawn_blocking(move || {
        use argon2::password_hash::{PasswordVerifier, phc::PasswordHash};
        PasswordHash::new(&hash).is_ok_and(|h| {
            argon2::Argon2::default()
                .verify_password(password.as_bytes(), &h)
                .is_ok()
        })
    })
    .await
    .unwrap_or(false)
}

/// Ten wrong passwords from one address lock it out for 15 minutes.
fn check_failures(app: &App, ip: IpAddr) -> Result<()> {
    let mut f = app.failures.lock().unwrap();
    f.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(15 * 60));
    if f.get(&ip).is_some_and(|(n, _)| *n >= 10) {
        return Err(fail(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many wrong passwords. Try again in 15 minutes",
        ));
    }
    Ok(())
}

fn note_failure(app: &App, ip: IpAddr) {
    let mut f = app.failures.lock().unwrap();
    let e = f.entry(ip).or_insert((0, Instant::now()));
    e.0 += 1;
}

fn valid_name(s: &str) -> bool {
    let s = s.trim();
    !s.is_empty() && s.len() <= 64 && !s.chars().any(char::is_control)
}

/// A data limit is a positive number of bytes, or none.
fn check_limit(limit: Option<i64>) -> Result<Option<i64>> {
    match limit {
        Some(l) if l <= 0 => Err(fail(
            StatusCode::BAD_REQUEST,
            "A data limit is more than nothing. Leave it empty for no limit",
        )),
        l => Ok(l),
    }
}

/// A server's icon: a country's flag as "flag:" and its two-letter code,
/// one of the symbols Leonida draws, or empty for the flag its name suggests.
fn check_icon(icon: &str) -> Result<String> {
    const SYMBOLS: [&str; 20] = [
        "globe",
        "shield",
        "zap",
        "rocket",
        "star",
        "heart",
        "home",
        "briefcase",
        "building",
        "gamepad",
        "film",
        "music",
        "graduation",
        "cloud",
        "server",
        "lock",
        "wifi",
        "crown",
        "flame",
        "leaf",
    ];
    let icon = icon.trim().to_ascii_lowercase();
    let flag = icon
        .strip_prefix("flag:")
        .is_some_and(|c| c.len() == 2 && c.chars().all(|c| c.is_ascii_lowercase()));
    if icon.is_empty() || flag || SYMBOLS.contains(&icon.as_str()) {
        Ok(icon)
    } else {
        Err(fail(StatusCode::BAD_REQUEST, "Choose one of the icons"))
    }
}

fn check_password(p: &str) -> Result<()> {
    if p.chars().count() < 8 {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "Use at least 8 characters for the password",
        ));
    }
    Ok(())
}

/// A server is a share link or an OpenVPN profile. Leonida checks the rest
/// when it imports it.
/// A subscription link, like the one Marzban makes for each user. Leonida
/// fetches it itself and shows every server in it.
fn is_subscription(config: &str) -> bool {
    let c = config.trim();
    let lower = c.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && c.len() > "https://x".len()
        && !c.contains(char::is_whitespace)
}

fn check_config(config: &str) -> Result<()> {
    let c = config.trim();
    let link = [
        "vless://",
        "vmess://",
        "trojan://",
        "ss://",
        "wireguard://",
        "wg://",
    ]
    .iter()
    .any(|p| c.to_ascii_lowercase().starts_with(p))
        && !c.contains(char::is_whitespace);
    let ovpn = c.lines().any(|l| l.trim_start().starts_with("remote "));
    let lower = c.to_ascii_lowercase();
    let wireguard = lower.contains("[interface]") && lower.contains("[peer]");
    if c.is_empty() || c.len() > 64 * 1024 || !(link || ovpn || wireguard || is_subscription(c)) {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "Paste one share link (vless://, vmess://, trojan://, ss://, wireguard://), a subscription link, an OpenVPN profile or a WireGuard file",
        ));
    }
    Ok(())
}

// Owner

fn owner(app: &App, jar: &CookieJar) -> Result<()> {
    let token = jar
        .get(COOKIE)
        .map(|c| c.value().to_string())
        .ok_or_else(|| fail(StatusCode::UNAUTHORIZED, "Sign in again"))?;
    match app.db.lock().unwrap().session(&hash_token(&token)) {
        Some(Who::Owner) => Ok(()),
        _ => Err(fail(StatusCode::UNAUTHORIZED, "Sign in again")),
    }
}

/// Requests an API key may make in a minute.
const KEY_PER_MINUTE: u32 = 300;

/// The owner, signed in on the page or asking with an API key. A key that
/// may only read can only make GET requests.
struct Owner;

impl axum::extract::FromRequestParts<Shared> for Owner {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut http::request::Parts, app: &Shared) -> Result<Self> {
        let given = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::trim);
        let Some(key) = given else {
            owner(app, &CookieJar::from_headers(&parts.headers))?;
            return Ok(Owner);
        };
        let (id, can_write) = app
            .db
            .lock()
            .unwrap()
            .api_key(&hash_token(key))
            .ok_or_else(|| fail(StatusCode::UNAUTHORIZED, "That API key isn't valid"))?;
        if parts.method != http::Method::GET && !can_write {
            return Err(fail(StatusCode::FORBIDDEN, "This API key may only read"));
        }
        let mut hits = app.key_hits.lock().unwrap();
        let (n, since) = hits.entry(id).or_insert((0, Instant::now()));
        if since.elapsed() > Duration::from_secs(60) {
            *n = 0;
            *since = Instant::now();
        }
        *n += 1;
        if *n > KEY_PER_MINUTE {
            return Err(fail(
                StatusCode::TOO_MANY_REQUESTS,
                "Too many requests with this key. Wait a minute",
            ));
        }
        Ok(Owner)
    }
}

fn session_cookie(token: String, secure: bool) -> Cookie<'static> {
    let mut c = Cookie::new(COOKIE, token);
    c.set_http_only(true);
    c.set_same_site(SameSite::Strict);
    c.set_path("/");
    c.set_secure(secure);
    c.set_max_age(time_days(30));
    c
}

fn time_days(days: i64) -> time::Duration {
    time::Duration::days(days)
}

/// Behind a proxy that speaks HTTPS, cookies should only travel over it.
fn is_https(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("https"))
}

async fn status(State(app): State<Shared>, jar: CookieJar) -> Json<Value> {
    let setup = !app.db.lock().unwrap().has_owner();
    let signed_in = !setup && owner(&app, &jar).is_ok();
    let settings = app.db.lock().unwrap().settings();
    Json(json!({ "setup": setup, "signed_in": signed_in, "name": settings.name }))
}

#[derive(Deserialize)]
struct Setup {
    code: String,
    username: String,
    password: String,
    /// The panel's name and address, from the first-run steps.
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    address: Option<String>,
    /// What the panel is for, from the first-run steps.
    #[serde(default)]
    mode: Option<String>,
}

#[derive(Deserialize)]
struct SetupCode {
    code: String,
}

/// The first step of setting up: is this the code from the log? Wrong
/// guesses count toward the same limit as wrong passwords.
async fn check_setup_code(
    State(app): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(s): Json<SetupCode>,
) -> Result<Json<Value>> {
    let ip = visitor(&app, &headers, addr);
    check_failures(&app, ip)?;
    if app.db.lock().unwrap().has_owner() {
        return Err(fail(StatusCode::CONFLICT, "The panel already has an owner"));
    }
    let expected = app.setup_code.lock().unwrap().clone().unwrap_or_default();
    if expected.is_empty() || s.code.trim() != expected {
        note_failure(&app, ip);
        return Err(fail(
            StatusCode::FORBIDDEN,
            "That setup code is wrong. It's printed in the panel's log",
        ));
    }
    Ok(Json(json!({})))
}

fn check_mode(mode: &str) -> Result<String> {
    if ["host", "middle", "both"].contains(&mode) {
        Ok(mode.to_string())
    } else {
        Err(fail(
            StatusCode::BAD_REQUEST,
            "Choose host, middleman or both",
        ))
    }
}

/// The name and address from setup, checked like the settings page does.
fn clean_settings(
    name: &str,
    address: &str,
    data_limit: Option<i64>,
    counting: &str,
) -> Result<Settings> {
    let s = Settings {
        name: name.trim().to_string(),
        address: address.trim().trim_end_matches('/').to_string(),
        data_limit: check_limit(data_limit)?,
        used: 0,
        counting: if counting == "server" {
            "server"
        } else {
            "client"
        }
        .to_string(),
        // Set on the Xray page, not here.
        own_host: String::new(),
        sharing: true,
        relay_all: false,
        mode: "both".into(),
        critical: "warn".into(),
        critical_download: false,
    };
    if !valid_name(&s.name) {
        return Err(fail(StatusCode::BAD_REQUEST, "Give the panel a name"));
    }
    if !s.address.is_empty()
        && !(s.address.starts_with("https://") || s.address.starts_with("http://"))
    {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "The address starts with https:// or http://",
        ));
    }
    Ok(s)
}

async fn setup(
    State(app): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(s): Json<Setup>,
) -> Result<(CookieJar, Json<Value>)> {
    let ip = visitor(&app, &headers, addr);
    check_failures(&app, ip)?;
    if app.db.lock().unwrap().has_owner() {
        return Err(fail(StatusCode::CONFLICT, "The panel already has an owner"));
    }
    let expected = app.setup_code.lock().unwrap().clone().unwrap_or_default();
    if expected.is_empty() || s.code.trim() != expected {
        note_failure(&app, ip);
        return Err(fail(
            StatusCode::FORBIDDEN,
            "That setup code is wrong. It's printed in the panel's log",
        ));
    }
    if !valid_name(&s.username) {
        return Err(fail(StatusCode::BAD_REQUEST, "Choose a username"));
    }
    check_password(&s.password)?;
    let settings = match (&s.name, &s.address) {
        (None, None) => None,
        (name, address) => {
            let mut c = clean_settings(
                name.as_deref().unwrap_or("Leonida Panel"),
                address.as_deref().unwrap_or(""),
                None,
                "client",
            )?;
            c.mode = check_mode(s.mode.as_deref().unwrap_or("both"))?;
            // A middleman sends everything through itself from the start.
            c.relay_all = c.mode == "middle" && !c.address.is_empty();
            Some(c)
        }
    };
    let hash = hash_password(s.password).await?;
    let token = random_hex(32);
    {
        let db = app.db.lock().unwrap();
        if let Some(settings) = &settings {
            db.set_settings(settings)?;
        }
        db.set_owner(s.username.trim(), &hash)?;
        db.add_session(&hash_token(&token), None)?;
    }
    *app.setup_code.lock().unwrap() = None;
    Ok((
        jar.add(session_cookie(token, is_https(&headers))),
        Json(json!({})),
    ))
}

#[derive(Deserialize)]
struct Login {
    username: String,
    password: String,
}

async fn login(
    State(app): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(l): Json<Login>,
) -> Result<(CookieJar, Json<Value>)> {
    let ip = visitor(&app, &headers, addr);
    check_failures(&app, ip)?;
    let stored = app.db.lock().unwrap().owner();
    let ok = match stored {
        Some((user, hash)) => {
            user.eq_ignore_ascii_case(l.username.trim()) && password_matches(l.password, hash).await
        }
        None => false,
    };
    if !ok {
        note_failure(&app, ip);
        return Err(fail(StatusCode::UNAUTHORIZED, "Wrong username or password"));
    }
    let token = random_hex(32);
    app.db
        .lock()
        .unwrap()
        .add_session(&hash_token(&token), None)?;
    Ok((
        jar.add(session_cookie(token, is_https(&headers))),
        Json(json!({})),
    ))
}

async fn logout(State(app): State<Shared>, jar: CookieJar) -> CookieJar {
    if let Some(c) = jar.get(COOKIE) {
        app.db.lock().unwrap().end_session(&hash_token(c.value()));
    }
    jar.remove(Cookie::build(COOKIE).path("/"))
}

#[derive(Deserialize)]
struct NewPassword {
    current: String,
    password: String,
}

async fn change_password(
    State(app): State<Shared>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(p): Json<NewPassword>,
) -> Result<(CookieJar, Json<Value>)> {
    owner(&app, &jar)?;
    let (user, hash) = app
        .db
        .lock()
        .unwrap()
        .owner()
        .ok_or_else(|| fail(StatusCode::UNAUTHORIZED, "Sign in again"))?;
    if !password_matches(p.current, hash).await {
        return Err(fail(
            StatusCode::FORBIDDEN,
            "Your current password is wrong",
        ));
    }
    check_password(&p.password)?;
    let hash = hash_password(p.password).await?;
    let token = random_hex(32);
    {
        let db = app.db.lock().unwrap();
        db.set_owner(&user, &hash)?;
        db.add_session(&hash_token(&token), None)?;
    }
    Ok((
        jar.add(session_cookie(token, is_https(&headers))),
        Json(json!({})),
    ))
}

async fn get_settings(State(app): State<Shared>, _: Owner) -> Result<Json<Settings>> {
    Ok(Json(app.db.lock().unwrap().settings()))
}

async fn put_settings(
    State(app): State<Shared>,
    jar: CookieJar,
    Json(raw): Json<Value>,
) -> Result<Json<Settings>> {
    owner(&app, &jar)?;
    let s: Settings = serde_json::from_value(raw.clone())
        .map_err(|e| fail(StatusCode::BAD_REQUEST, &e.to_string()))?;
    let mut s = clean_settings(&s.name, &s.address, s.data_limit, &s.counting)?;
    let db = app.db.lock().unwrap();
    // Left out by scripts from before this setting: keep what it is.
    s.sharing = raw
        .get("sharing")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| db.settings().sharing);
    s.own_host = db.settings().own_host;
    s.mode = match raw.get("mode").and_then(Value::as_str) {
        Some(m) => check_mode(m)?,
        None => db.settings().mode,
    };
    s.relay_all = raw
        .get("relay_all")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| db.settings().relay_all);
    s.critical = match raw.get("critical").and_then(Value::as_str) {
        Some(c) if ["install", "warn", "ignore"].contains(&c) => c.to_string(),
        Some(_) => {
            return Err(fail(
                StatusCode::BAD_REQUEST,
                "Choose install, warn or ignore",
            ));
        }
        None => db.settings().critical,
    };
    s.critical_download = raw
        .get("critical_download")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| db.settings().critical_download);
    // A panel that only hosts has nothing to pass on.
    if s.mode == "host" {
        s.relay_all = false;
    }
    if s.relay_all && s.address.is_empty() {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "Write the panel's address above first",
        ));
    }
    db.set_settings(&s)?;
    if !s.relay_all {
        db.clear_unused_relay_ports()?;
    }
    app.relay.wake.notify_one();
    app.ask.wake.notify_one();
    app.changed();
    Ok(Json(db.settings()))
}

#[derive(Deserialize)]
struct ServerInput {
    name: String,
    #[serde(default)]
    config: String,
    /// Another panel the server is, instead of a config.
    #[serde(default)]
    remote: Option<remote::Input>,
    #[serde(flatten)]
    extra: ServerExtra,
}

async fn list_servers(State(app): State<Shared>, _: Owner) -> Result<Json<Value>> {
    let servers = app.db.lock().unwrap().servers()?;
    let mut status = app.counting.lock().unwrap().clone();
    status.extend(app.remote.lock().unwrap().clone());
    let list: Vec<Value> = servers
        .into_iter()
        .map(|s| {
            let id = s.id;
            let mut v = json!(s);
            v["counting"] = match status.get(&id) {
                Some(counting::Status::Counting(n)) => json!({ "ok": true, "people": n }),
                Some(counting::Status::Failed(e)) => json!({ "ok": false, "error": e }),
                None => Value::Null,
            };
            v
        })
        .collect();
    Ok(Json(json!(list)))
}

async fn add_server(
    State(app): State<Shared>,
    _: Owner,
    Json(s): Json<ServerInput>,
) -> Result<Json<Value>> {
    if app.db.lock().unwrap().settings().mode == "host" {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "This panel only hosts. Add servers on its Xray and WireGuard & OpenVPN pages, or switch it to Middleman or Both in Settings",
        ));
    }
    if !valid_name(&s.name) {
        return Err(fail(StatusCode::BAD_REQUEST, "Give the server a name"));
    }
    if let Some(input) = s.remote {
        let conf = input
            .into_conf(None)
            .map_err(|e| fail(StatusCode::BAD_REQUEST, &e))?;
        // Signing in now says at once if something's wrong.
        remote::Remote::open(&conf)
            .await
            .map_err(|e| fail(StatusCode::BAD_REQUEST, &e))?;
        let id = app
            .db
            .lock()
            .unwrap()
            .add_server(s.name.trim(), "", false, Some(&conf))?;
        app.changed();
        return Ok(Json(json!({ "id": id })));
    }
    check_config(&s.config)?;
    // A WireGuard file carries one person's key, and a subscription link is
    // usually made for one user, so both are for one person.
    let lower = s.config.to_ascii_lowercase();
    let wireguard = (lower.contains("[interface]") && lower.contains("[peer]"))
        || lower.trim_start().starts_with("wireguard://")
        || lower.trim_start().starts_with("wg://");
    let id = app.db.lock().unwrap().add_server(
        s.name.trim(),
        s.config.trim(),
        s.extra.single || wireguard || is_subscription(&s.config),
        None,
    )?;
    app.relay.wake.notify_one();
    Ok(Json(json!({ "id": id })))
}

async fn update_server(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
    Json(mut s): Json<ServerInput>,
) -> Result<Json<Value>> {
    if !valid_name(&s.name) {
        return Err(fail(StatusCode::BAD_REQUEST, "Give the server a name"));
    }
    let old = app.db.lock().unwrap().server_remote(id);
    if let Some(old) = old {
        return update_remote(&app, id, s, old).await;
    }
    // A smart server is its flow, which its own page changes.
    if app.db.lock().unwrap().flow(id).is_some() {
        let mut x = ServerExtra {
            icon: check_icon(&s.extra.icon)?,
            updates: s.extra.updates,
            ..Default::default()
        };
        let db = app.db.lock().unwrap();
        x.single = db.servers()?.iter().any(|v| v.id == id && v.single);
        db.update_server(id, s.name.trim(), "", &x)?;
        return Ok(Json(json!({})));
    }
    // The panel's own xray runs it: its link and API are the panel's to set.
    let own = app
        .db
        .lock()
        .unwrap()
        .servers()?
        .into_iter()
        .find(|v| v.id == id && (v.own.is_some() || v.tunnel.is_some()));
    if let Some(v) = &own {
        s.config = v.config.clone();
        s.extra.api = v.api.clone();
        s.extra.inbound = v.inbound.clone();
    }
    // The panel's WireGuard and OpenVPN servers give each person their own
    // key or login.
    let tunnel = own.as_ref().is_some_and(|v| v.tunnel.is_some());
    if tunnel {
        s.extra.single = false;
        s.extra.ask_login = false;
        s.extra.login_username = String::new();
        s.extra.login_password = Some(String::new());
        s.extra.key_password = Some(String::new());
    }
    check_config(&s.config)?;
    let mut x = s.extra;
    x.data_limit = check_limit(x.data_limit)?;
    x.login_username = x.login_username.trim().to_string();
    x.icon = check_icon(&x.icon)?;
    // Only OpenVPN profiles sign in with a username and password.
    x.ask_login &= s
        .config
        .lines()
        .any(|l| l.trim_start().starts_with("remote "));
    if x.single {
        let users = app
            .db
            .lock()
            .unwrap()
            .servers()?
            .into_iter()
            .find(|v| v.id == id)
            .map_or(0, |v| v.users);
        if users > 1 {
            return Err(fail(
                StatusCode::CONFLICT,
                &format!("{users} people have this server. Take it from all but one first"),
            ));
        }
    }
    x.api = x.api.trim().to_string();
    x.inbound = x.inbound.trim().to_string();
    if !x.api.is_empty() {
        let port = x
            .api
            .rsplit_once(':')
            .and_then(|(_, p)| p.parse::<u16>().ok());
        if port.is_none() || x.api.contains("://") || x.api.contains(char::is_whitespace) {
            return Err(fail(
                StatusCode::BAD_REQUEST,
                "Write the API address as host:port, like 127.0.0.1:10085",
            ));
        }
        if own.is_none() && !xray::countable_anywhere(&s.config) {
            return Err(fail(
                StatusCode::BAD_REQUEST,
                "Only VLESS, VMess and Trojan servers can be counted on the server",
            ));
        }
    }
    if x.relay {
        if own.is_some() {
            return Err(fail(
                StatusCode::BAD_REQUEST,
                "Servers the panel runs are reached on the panel already",
            ));
        }
        let sub = is_subscription(&s.config);
        if relay::target(&s.config).is_none() && !sub {
            return Err(fail(
                StatusCode::BAD_REQUEST,
                "The panel can't find this server's address to pass traffic on to",
            ));
        }
        check_relay(&app, sub)?;
    }
    if !app
        .db
        .lock()
        .unwrap()
        .update_server(id, s.name.trim(), s.config.trim(), &x)?
    {
        return Err(fail(StatusCode::NOT_FOUND, "That server is gone"));
    }
    set_relay(&app, id, x.relay, &s.config).await?;
    if own.is_some() {
        // Its new name goes into its link.
        own::sync_links(&app)?;
        tunnels::sync_templates(&app)?;
        app.tunnels.wake.notify_one();
    }
    app.changed();
    Ok(Json(json!({})))
}

/// A server that is another panel: its name, limit and connection change.
async fn update_remote(
    app: &App,
    id: i64,
    s: ServerInput,
    old: remote::Conf,
) -> Result<Json<Value>> {
    let mut x = s.extra;
    x.data_limit = check_limit(x.data_limit)?;
    x.login_username = String::new();
    x.login_password = None;
    x.key_password = None;
    x.api = String::new();
    x.inbound = String::new();
    x.single = false;
    x.ask_login = false;
    x.icon = check_icon(&x.icon)?;
    if x.relay {
        check_relay(app, true)?;
    }
    app.db.lock().unwrap().set_relay(id, x.relay)?;
    app.relay.wake.notify_one();
    if let Some(input) = s.remote {
        let conf = input
            .into_conf(Some(&old))
            .map_err(|e| fail(StatusCode::BAD_REQUEST, &e))?;
        let same = serde_json::to_string(&conf).ok() == serde_json::to_string(&old).ok();
        if !same {
            remote::Remote::open(&conf)
                .await
                .map_err(|e| fail(StatusCode::BAD_REQUEST, &e))?;
            app.db.lock().unwrap().set_server_remote(id, &conf)?;
        }
    }
    if !app
        .db
        .lock()
        .unwrap()
        .update_server(id, s.name.trim(), "", &x)?
    {
        return Err(fail(StatusCode::NOT_FOUND, "That server is gone"));
    }
    app.changed();
    Ok(Json(json!({})))
}

async fn remove_server(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    drop_server(&app, id).await?;
    Ok(Json(json!({})))
}

/// Takes a server away, with what the panel set up for it elsewhere.
async fn drop_server(app: &App, id: i64) -> Result<()> {
    let (gone, other) = {
        let db = app.db.lock().unwrap();
        let gone = db.servers()?.into_iter().find(|s| s.id == id);
        let other = db.server_remote(id).map(|c| {
            let accounts = db.remote_accounts(id).unwrap_or_default();
            (c, accounts.into_iter().map(|a| a.account).collect())
        });
        db.remove_server(id)?;
        (gone, other)
    };
    // Take the accounts the panel made off the other panel.
    if let Some((conf, accounts)) = other {
        tokio::spawn(remote::forget(conf, accounts));
    }
    if gone.as_ref().is_some_and(|s| s.only) {
        // Its servers aren't disguised anymore.
        smart::refresh(app)?;
    }
    if gone.as_ref().is_some_and(|s| s.own.is_some()) {
        app.own.wake.notify_one();
    }
    if gone.as_ref().is_some_and(|s| s.tunnel.is_some()) {
        app.tunnels.wake.notify_one();
    }
    // Take the people the panel added off its xray.
    if let Some(s) = gone.filter(|s| !s.api.is_empty()) {
        tokio::spawn(counting::forget(s.api, s.config, s.inbound, s.id));
    }
    Ok(())
}

/// Count a user's or server's data from nothing again.
async fn reset_usage(
    State(app): State<Shared>,
    _: Owner,
    Path((kind, id)): Path<(String, i64)>,
) -> Result<Json<Value>> {
    let table = match kind.as_str() {
        "users" => Table::Users,
        "servers" => Table::Servers,
        _ => return Err(fail(StatusCode::NOT_FOUND, "Nothing to reset")),
    };
    if !app.db.lock().unwrap().reset_usage(table, id)? {
        return Err(fail(StatusCode::NOT_FOUND, "That's gone"));
    }
    app.changed();
    Ok(Json(json!({})))
}

async fn list_users(State(app): State<Shared>, _: Owner) -> Result<Json<Value>> {
    Ok(Json(json!(app.db.lock().unwrap().users()?)))
}

async fn save_user(app: &App, id: Option<i64>, mut u: UserInput) -> Result<Json<Value>> {
    u.username = u.username.trim().to_string();
    u.data_limit = check_limit(u.data_limit)?;
    if u.role
        .as_deref()
        .is_some_and(|r| !["user", "admin"].contains(&r))
    {
        return Err(fail(StatusCode::BAD_REQUEST, "Choose user or admin"));
    }
    if !valid_name(&u.username) || u.username.contains(char::is_whitespace) {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "Choose a username without spaces",
        ));
    }
    let hash = match u.password.take().filter(|p| !p.is_empty()) {
        Some(p) => {
            check_password(&p)?;
            Some(hash_password(p).await?)
        }
        None if id.is_none() => {
            return Err(fail(StatusCode::BAD_REQUEST, "Give the user a password"));
        }
        None => None,
    };
    let taken = {
        let db = app.db.lock().unwrap();
        let mut all = u.servers.clone();
        all.extend(db.in_packs(id, u.packs.as_deref())?);
        db.single_taken(id, &all)?
    };
    if let Some((server, who)) = taken {
        return Err(fail(
            StatusCode::CONFLICT,
            &format!("{server} is for one person, and {who} has it"),
        ));
    }
    let saved = app.db.lock().unwrap().save_user(id, &u, hash.as_deref());
    match saved {
        Ok(id) => {
            app.changed();
            Ok(Json(json!({ "id": id })))
        }
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            Err(fail(
                StatusCode::CONFLICT,
                "Someone already has that username",
            ))
        }
        Err(e) => Err(e.into()),
    }
}

/// Only the owner on the page gives out roles. An API key can't make an admin,
/// nor get in as one by changing their password.
fn check_role(app: &App, jar: &CookieJar, id: Option<i64>, u: &UserInput) -> Result<()> {
    if owner(app, jar).is_ok() {
        return Ok(());
    }
    let is = id.is_some_and(|id| app.db.lock().unwrap().is_admin(id));
    let same = u
        .role
        .as_deref()
        .is_none_or(|r| r == if is { "admin" } else { "user" });
    let password = u.password.as_deref().is_some_and(|p| !p.is_empty());
    if !same || (is && password) {
        return Err(fail(
            StatusCode::FORBIDDEN,
            "An API key can't change roles, or an admin's password. Do it on the panel's page",
        ));
    }
    Ok(())
}

async fn add_user(
    State(app): State<Shared>,
    _: Owner,
    jar: CookieJar,
    Json(u): Json<UserInput>,
) -> Result<Json<Value>> {
    check_role(&app, &jar, None, &u)?;
    save_user(&app, None, u).await
}

async fn update_user(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
    jar: CookieJar,
    Json(u): Json<UserInput>,
) -> Result<Json<Value>> {
    check_role(&app, &jar, Some(id), &u)?;
    save_user(&app, Some(id), u).await
}

async fn remove_user(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    app.db.lock().unwrap().remove_user(id)?;
    app.changed();
    Ok(Json(json!({})))
}

// Packs

async fn list_packs(State(app): State<Shared>, _: Owner) -> Result<Json<Value>> {
    Ok(Json(json!(app.db.lock().unwrap().packs()?)))
}

fn save_pack(app: &App, id: Option<i64>, mut p: PackInput) -> Result<Json<Value>> {
    if !valid_name(&p.name) {
        return Err(fail(StatusCode::BAD_REQUEST, "Give the pack a name"));
    }
    p.name = p.name.trim().to_string();
    p.icon = check_icon(&p.icon)?;
    let mut db = app.db.lock().unwrap();
    if let Some(server) = db.single_among(&p.servers)? {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            &format!("{server} is for one person, so it can't be in a pack"),
        ));
    }
    let Some(id) = db.save_pack(id, &p)? else {
        return Err(fail(StatusCode::NOT_FOUND, "That pack is gone"));
    };
    drop(db);
    app.changed();
    Ok(Json(json!({ "id": id })))
}

async fn add_pack(
    State(app): State<Shared>,
    _: Owner,
    Json(p): Json<PackInput>,
) -> Result<Json<Value>> {
    save_pack(&app, None, p)
}

async fn update_pack(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
    Json(p): Json<PackInput>,
) -> Result<Json<Value>> {
    save_pack(&app, Some(id), p)
}

async fn remove_pack(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    app.db.lock().unwrap().remove_pack(id)?;
    app.changed();
    Ok(Json(json!({})))
}

// API keys, made and taken away only by the owner signed in on the page

async fn list_keys(State(app): State<Shared>, jar: CookieJar) -> Result<Json<Value>> {
    owner(&app, &jar)?;
    Ok(Json(json!(app.db.lock().unwrap().api_keys()?)))
}

#[derive(Deserialize)]
struct KeyInput {
    name: String,
    #[serde(default)]
    can_write: bool,
}

/// Makes a key. It's shown this once: only its hash is kept.
async fn add_key(
    State(app): State<Shared>,
    jar: CookieJar,
    Json(k): Json<KeyInput>,
) -> Result<Json<Value>> {
    owner(&app, &jar)?;
    if !valid_name(&k.name) {
        return Err(fail(StatusCode::BAD_REQUEST, "Give the key a name"));
    }
    let key = format!("lp_{}", random_hex(32));
    let id = app.db.lock().unwrap().add_api_key(
        k.name.trim(),
        &hash_token(&key),
        &key[key.len() - 4..],
        k.can_write,
    )?;
    Ok(Json(json!({ "id": id, "key": key })))
}

async fn remove_key(
    State(app): State<Shared>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    owner(&app, &jar)?;
    app.db.lock().unwrap().remove_api_key(id)?;
    app.key_hits.lock().unwrap().remove(&id);
    Ok(Json(json!({})))
}

// Subscription links, for V2Ray apps other than Leonida

/// Where a user's subscription link is, made the first time.
async fn user_sub(State(app): State<Shared>, _: Owner, Path(id): Path<i64>) -> Result<Json<Value>> {
    sub_link(&app, id, false)
}

/// A new subscription link for a user. The old one stops working.
async fn renew_sub(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    sub_link(&app, id, true)
}

fn sub_link(app: &App, id: i64, renew: bool) -> Result<Json<Value>> {
    let db = app.db.lock().unwrap();
    let token = db
        .user_sub(id, renew)?
        .ok_or_else(|| fail(StatusCode::NOT_FOUND, "That user is gone"))?;
    let address = db.settings().address;
    Ok(Json(
        json!({ "path": format!("/sub/{token}"), "url": format!("{address}/sub/{token}") }),
    ))
}

/// The share links in other panels' subscriptions, read at once, so a
/// person's link carries those servers too. One that doesn't answer in a few
/// seconds is left out this time.
/// A subscription's text, as it answers V2Ray apps.
async fn remote_text(url: &str) -> Option<String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent("v2rayN/7.0")
        .build()
        .ok()?;
    let r = http.get(url).send().await.ok()?;
    if !r.status().is_success() {
        return None;
    }
    r.text().await.ok()
}

async fn remote_links(subs: Vec<String>) -> Vec<String> {
    use base64::Engine;
    use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
    let urls: Vec<String> = subs
        .into_iter()
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .collect();
    if urls.is_empty() {
        return Vec::new();
    }
    let Ok(http) = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        // Panels give plain share links to apps like this one.
        .user_agent("v2rayN/7.0")
        .build()
    else {
        return Vec::new();
    };
    let mut set = tokio::task::JoinSet::new();
    for (i, url) in urls.into_iter().enumerate() {
        let http = http.clone();
        set.spawn(async move {
            let text = match http.get(&url).send().await {
                Ok(r) if r.status().is_success() => r.text().await.unwrap_or_default(),
                _ => String::new(),
            };
            (i, text)
        });
    }
    let mut got = set.join_all().await;
    got.sort_by_key(|(i, _)| *i);
    let mut out = Vec::new();
    for (_, text) in got {
        let compact: String = text.split_whitespace().collect();
        let decoded = [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD]
            .iter()
            .find_map(|e| e.decode(&compact).ok())
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or(text);
        out.extend(
            decoded
                .lines()
                .map(str::trim)
                .filter(|l| is_share_link(l))
                .map(str::to_string),
        );
    }
    out
}

/// The share links a subscription can carry. OpenVPN profiles, WireGuard
/// files and other subscriptions only work in Leonida.
/// A person's own config for a server the panel runs as WireGuard or
/// OpenVPN, with the login Leonida signs in with, if it's one.
fn personal(
    db: &Db,
    server: i64,
    user: i64,
    name: &str,
) -> Option<(String, Option<(String, String)>)> {
    let t = db.tunnel_of(server)?;
    let (_, len) = tunnels::parse_net(&t.spec.address)?;
    let peer = db.peer(t.id, user, &t.kind).ok()?;
    if peer.n > tunnels::room(len) {
        return None;
    }
    let username = db.username(user).ok()?;
    Some(tunnels::for_person(
        &t,
        &peer,
        &username,
        &db.settings().host(),
        name,
    ))
}

fn is_share_link(config: &str) -> bool {
    let c = config.trim().to_ascii_lowercase();
    [
        "vless://",
        "vmess://",
        "trojan://",
        "ss://",
        "hysteria2://",
        "hy2://",
        "tuic://",
        "wireguard://",
    ]
    .iter()
    .any(|p| c.starts_with(p))
        && !c.contains(char::is_whitespace)
}

/// The address people's apps reach the panel's relays at.
fn relay_host(s: &Settings) -> String {
    s.host()
}

/// What going through the panel needs: the panel's address in Settings,
/// which people's apps reach it at and Leonida reads subscriptions from.
fn check_relay(app: &App, _sub: bool) -> Result<()> {
    let settings = app.db.lock().unwrap().settings();
    if relay_host(&settings).is_empty() || settings.address.is_empty() {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "Write the panel's address in Settings first",
        ));
    }
    Ok(())
}

/// Turns going through the panel on or off for a server. A server with one
/// address gets its port now; a subscription's servers get theirs when
/// they're first read.
async fn set_relay(app: &App, id: i64, on: bool, config: &str) -> Result<()> {
    let to = relay::target(config);
    {
        let db = app.db.lock().unwrap();
        db.set_relay(id, on)?;
        // Its address changed: the old port is given back.
        if let Some(to) = &to
            && db.relay_port(id, &relay::key(to)).is_none()
        {
            db.clear_relay_ports(id)?;
        }
    }
    if on && let Some(to) = to {
        relay::assign(app, id, &to).await.ok_or_else(|| {
            fail(
                StatusCode::CONFLICT,
                "Ports 20000 to 20099 are all in use. Free one first",
            )
        })?;
    }
    app.relay.wake.notify_one();
    Ok(())
}

/// A server's config with the panel's address, when people reach it
/// through the panel and it already has its port.
fn through_panel(db: &Db, id: i64, config: String, host: &str) -> String {
    let Some(to) = relay::target(&config) else {
        return config;
    };
    match db.relay_port(id, &relay::key(&to)) {
        Some(port) if !host.is_empty() => relay::through(&config, host, port).unwrap_or(config),
        _ => config,
    }
}

/// A subscription that goes through the panel, for Leonida: its servers,
/// each moved to a port of the panel's.
async fn relay_sub(
    State(app): State<Shared>,
    Path((token, server)): Path<(String, i64)>,
) -> Response {
    use base64::Engine;
    let gone = || (StatusCode::NOT_FOUND, "Not found").into_response();
    let (url, host) = {
        let db = app.db.lock().unwrap();
        let Some(user) = db.sub_user(&token) else {
            return gone();
        };
        if db.active_user(user).is_none() {
            return gone();
        }
        let Some(s) = db
            .servers_of(user)
            .unwrap_or_default()
            .into_iter()
            .find(|s| s.id == server && s.relay)
        else {
            return gone();
        };
        (s.config, relay_host(&db.settings()))
    };
    let Some(text) = remote_text(&url).await else {
        return (StatusCode::BAD_GATEWAY, "The subscription didn't answer").into_response();
    };
    let links = relay::through_all(&app, server, &host, &text).await;
    let mut r = base64::engine::general_purpose::STANDARD
        .encode(links.join("\n"))
        .into_response();
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        http::HeaderValue::from_static("no-store"),
    );
    r
}

/// A subscription link, by who opens it: apps get the list, and browsers,
/// which ask for a page, get one with the files that apps can't use.
async fn open_sub(
    state: State<Shared>,
    path: Path<String>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let accept = headers.get(header::ACCEPT).and_then(|v| v.to_str().ok());
    let mut r = if accept.is_some_and(|a| a.contains("text/html")) {
        ui(uri).await
    } else {
        subscription(state, path).await
    };
    r.headers_mut()
        .insert(header::VARY, http::HeaderValue::from_static("accept"));
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        http::HeaderValue::from_static("no-store"),
    );
    r
}

/// What a subscription link's page shows.
async fn sub_page(State(app): State<Shared>, Path(token): Path<String>) -> Result<Response> {
    let db = app.db.lock().unwrap();
    let user = Some(&token)
        .filter(|t| t.len() == 36 && t.chars().all(|c| c.is_ascii_hexdigit()))
        .and_then(|t| db.sub_user(t));
    let Some(id) = user else {
        return Err(fail(
            StatusCode::NOT_FOUND,
            "This link doesn't work anymore. Ask for a new one",
        ));
    };
    let allowance = db.allowance(id)?;
    let settings = db.settings();
    let host = relay_host(&settings);
    let off = match db.active_user(id) {
        None => Some("This account has ended or is turned off. Ask whoever gave you this link"),
        Some(_) => allowance.blocked,
    };
    let mut servers = Vec::new();
    let only = only_in_leonida(&db)?;
    for s in if off.is_some() {
        Vec::new()
    } else {
        db.servers_of(id)?
    } {
        // The servers in a smart server are in the list themselves, unless
        // it only works in Leonida.
        if s.flow.is_some() {
            if s.only {
                servers.push(json!({ "name": s.name, "icon": s.icon, "way": "leonida" }));
            }
            continue;
        }
        if let Some(disguised) = only.get(&s.id)
            && (*disguised || !s.direct)
        {
            if s.direct {
                servers.push(json!({ "name": s.name, "icon": s.icon, "way": "leonida" }));
            }
            continue;
        }
        let mut v = json!({ "name": s.name, "icon": s.icon, "way": "link" });
        let own = personal(&db, s.id, id, &s.name);
        let config = own.as_ref().map_or(&s.config, |(c, _)| c);
        if db.is_remote(s.id) || is_share_link(config) {
            servers.push(v);
            continue;
        }
        if is_subscription(config) {
            v["way"] = json!("leonida");
            servers.push(v);
            continue;
        }
        let login = match own.as_ref() {
            Some((_, l)) => l.clone().map(|(u, p)| (u, p, String::new())),
            None => s.login.clone(),
        };
        let ovpn = !config.contains("[Interface]");
        let config = if s.relay {
            through_panel(&db, s.id, config.clone(), &host)
        } else {
            config.clone()
        };
        v["way"] = json!("file");
        v["asks"] = json!(ovpn && login.is_none() && wants_login(&config));
        v["file"] = json!({ "ext": if ovpn { "ovpn" } else { "conf" }, "text": config });
        if let Some((username, password, key_password)) = login {
            v["login"] =
                json!({ "username": username, "password": password, "key_password": key_password });
        }
        servers.push(v);
    }
    let expire: Option<i64> = db.user_expire(id)?;
    let body = Json(json!({
        "panel": settings.name,
        "username": db.username(id)?,
        "off": off,
        "used": allowance.used,
        "limit": allowance.limit,
        "expire": expire,
        "servers": servers,
    }));
    Ok(([(header::CACHE_CONTROL, "no-store")], body).into_response())
}

/// The servers in smart servers that only work in Leonida, and whether each
/// is disguised, so that no other app can use it.
fn only_in_leonida(db: &Db) -> Result<HashMap<i64, bool>> {
    let disguised: HashSet<i64> = db
        .own_inbounds()?
        .into_iter()
        .filter(|i| i.disguise.is_some())
        .map(|i| i.server_id)
        .collect();
    let only = db.only_members()?.into_iter();
    Ok(only.map(|id| (id, disguised.contains(&id))).collect())
}

/// Whether an OpenVPN profile asks for a login, with none written in it.
fn wants_login(config: &str) -> bool {
    config
        .lines()
        .any(|l| l.split('#').next().unwrap_or("").trim() == "auth-user-pass")
}

/// A user's servers as a subscription, like Marzban's: base64 of one share
/// link a line, with their data and end date in the headers V2Ray apps read.
async fn subscription(State(app): State<Shared>, Path(token): Path<String>) -> Response {
    use base64::Engine;
    let gone = || (StatusCode::NOT_FOUND, "Not found").into_response();
    if token.len() != 36 || !token.chars().all(|c| c.is_ascii_hexdigit()) {
        return gone();
    }
    let mut links = Vec::new();
    // Other panels' servers: the person's own subscription there.
    let mut theirs = Vec::new();
    // And those that go through the panel.
    let mut moved = Vec::new();
    let (settings, allowance, active) = {
        let db = app.db.lock().unwrap();
        let Some(id) = db.sub_user(&token) else {
            return gone();
        };
        let (Ok(allowance), Ok(counted)) = (db.allowance(id), db.counted_ids()) else {
            return gone();
        };
        let active = db.active_user(id);
        let key = db.user_key(id).unwrap_or_default();
        let host = relay_host(&db.settings());
        if active.is_some() && allowance.blocked.is_none() {
            let Ok(only) = only_in_leonida(&db) else {
                return gone();
            };
            for s in db.servers_of(id).unwrap_or_default() {
                if only.get(&s.id).is_some_and(|d| *d || !s.direct) {
                    continue;
                }
                // Other apps can't follow a flow, so they get its servers.
                if s.flow.is_some() {
                    continue;
                }
                if db.is_remote(s.id) {
                    if s.relay {
                        moved.push((s.id, s.config));
                    } else {
                        theirs.push(s.config);
                    }
                    continue;
                }
                // WireGuard from the panel goes as the person's own link.
                // OpenVPN has no link, so only Leonida gets it.
                if let Some((config, _)) = personal(&db, s.id, id, &s.name) {
                    if is_share_link(&config) {
                        links.push(config);
                    }
                    continue;
                }
                if !is_share_link(&s.config) {
                    continue;
                }
                let config = if counted.contains(&s.id) {
                    xray::with_key(&s.config, &key).unwrap_or(s.config)
                } else {
                    s.config
                };
                let config = if s.relay {
                    through_panel(&db, s.id, config, &host)
                } else {
                    config
                };
                links.push(config.trim().to_string());
            }
        }
        (db.settings(), allowance, active)
    };
    links.extend(remote_links(theirs).await);
    for (server, url) in moved {
        if let Some(text) = remote_text(&url).await {
            links.extend(relay::through_all(&app, server, &relay_host(&settings), &text).await);
        }
    }
    let expire = active.and_then(|(_, e)| e).unwrap_or(0);
    let info = format!(
        "upload=0; download={}; total={}; expire={}",
        allowance.used,
        allowance.limit.unwrap_or(0),
        expire
    );
    let title = format!(
        "base64:{}",
        base64::engine::general_purpose::STANDARD.encode(settings.name.as_bytes())
    );
    let body = base64::engine::general_purpose::STANDARD.encode(links.join("\n"));
    let mut r = body.into_response();
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        http::HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    h.insert(
        header::CACHE_CONTROL,
        http::HeaderValue::from_static("no-store"),
    );
    for (name, value) in [
        ("subscription-userinfo", info),
        ("profile-title", title),
        ("profile-update-interval", "12".to_string()),
    ] {
        if let Ok(v) = http::HeaderValue::from_str(&value) {
            h.insert(name, v);
        }
    }
    r
}

// Users, signing in from Leonida

async fn client_login(
    State(app): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(l): Json<Login>,
) -> Result<Json<Value>> {
    let ip = visitor(&app, &headers, addr);
    check_failures(&app, ip)?;
    let found = app.db.lock().unwrap().user_login(l.username.trim());
    let Some((id, hash, enabled, expire)) = found else {
        note_failure(&app, ip);
        return Err(fail(StatusCode::UNAUTHORIZED, "Wrong username or password"));
    };
    if !password_matches(l.password, hash).await {
        note_failure(&app, ip);
        return Err(fail(StatusCode::UNAUTHORIZED, "Wrong username or password"));
    }
    if !enabled {
        return Err(fail(StatusCode::FORBIDDEN, "This account is turned off"));
    }
    if expire.is_some_and(|e| e <= db::now()) {
        return Err(fail(StatusCode::FORBIDDEN, "This account has expired"));
    }
    let token = random_hex(32);
    {
        let db = app.db.lock().unwrap();
        db.add_session(&hash_token(&token), Some(id))?;
        db.end_other_sessions(id, &hash_token(&token))?;
    }
    Ok(Json(json!({ "token": token })))
}

fn client(app: &App, headers: &HeaderMap) -> Result<(i64, String, Option<i64>)> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| fail(StatusCode::UNAUTHORIZED, "Sign in again"))?;
    let db = app.db.lock().unwrap();
    let Some(Who::User(id)) = db.session(&hash_token(token)) else {
        return Err(fail(
            StatusCode::UNAUTHORIZED,
            "This account was signed in on another device, or signed out",
        ));
    };
    let (name, expire) = db.active_user(id).ok_or_else(|| {
        fail(
            StatusCode::FORBIDDEN,
            "This account has expired or is turned off",
        )
    })?;
    Ok((id, name, expire))
}

async fn client_servers(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    let (id, username, expire) = client(&app, &headers)?;
    let db = app.db.lock().unwrap();
    let allowance = db.allowance(id)?;
    let share = db.settings().sharing;
    let settings = db.settings();
    let host = relay_host(&settings);
    // A subscription that goes through the panel is read from the panel.
    let sub_token = db.user_sub(id, false)?.unwrap_or_default();
    // Servers that count give each person a key of their own.
    let counted = db.counted_ids()?;
    let key = if counted.is_empty() {
        String::new()
    } else {
        db.user_key(id)?
    };
    // Used up: no servers until the owner gives more.
    let theirs = if allowance.blocked.is_some() {
        Vec::new()
    } else {
        db.servers_of(id)?
    };
    let mut flows = Vec::new();
    let mut all: Vec<(bool, Value)> = theirs
            .into_iter()
            .filter_map(|mut s| {
                if let Some(flow) = s.flow.take() {
                    flows.push((flow, s));
                    return None;
                }
                let direct = s.direct;
                let own = personal(&db, s.id, id, &s.name);
                let config = if let Some((c, _)) = &own {
                    c.clone()
                } else if counted.contains(&s.id) {
                    xray::with_key(&s.config, &key).unwrap_or(s.config)
                } else {
                    s.config
                };
                let config = if !s.relay {
                    config
                } else if is_subscription(&config) {
                    format!("{}/sub/{sub_token}/relay/{}", settings.address, s.id)
                } else {
                    through_panel(&db, s.id, config, &host)
                };
                let mut v = json!({ "id": s.id, "name": s.name, "config": config, "updates": s.updates, "share": share });
                if !s.icon.is_empty() {
                    v["icon"] = json!(s.icon);
                }
                if let Some((username, password, key_password)) = s.login {
                    v["login"] = json!({ "username": username, "password": password, "key_password": key_password });
                }
                // The panel's OpenVPN signs each person in with their own login.
                if let Some((_, Some((username, password)))) = own {
                    v["login"] = json!({ "username": username, "password": password, "key_password": "" });
                }
                Some((direct, v))
            })
            .collect();
    // Versions of Leonida from before a feature don't say they know it. Those
    // show a server at this address as a note, so it tells them to update.
    let knows = |what: &str| {
        let can = headers.get("x-leonida-can").and_then(|v| v.to_str().ok());
        can.is_some_and(|c| c.split(',').any(|c| c.trim() == what))
    };
    let note = |id: i64, name: &str| {
        json!({
            "id": id,
            "name": format!("Update Leonida to use {name}"),
            "config": "vless://00000000-0000-0000-0000-000000000000@1.1.1.1:443?security=none&type=tcp#Update",
            "updates": false,
            "share": false,
        })
    };
    let mut notes = Vec::new();
    if !knows("smart") {
        notes.extend(flows.drain(..).map(|(_, s)| note(s.id, &s.name)));
    }
    if !knows("disguise") {
        let mut hidden = only_in_leonida(&db)?;
        hidden.retain(|_, disguised| *disguised);
        flows.retain(|(_, s)| {
            if s.only {
                notes.push(note(s.id, &s.name));
            }
            !s.only
        });
        // Given by itself as well, or in another smart server.
        all.retain(|(direct, v)| {
            let hide = v["id"].as_i64().is_some_and(|i| hidden.contains_key(&i));
            if hide && *direct {
                notes.push(note(
                    v["id"].as_i64().unwrap_or_default(),
                    v["name"].as_str().unwrap_or_default(),
                ));
            }
            !hide
        });
    }
    // A smart server brings the servers in its flow with it. They're only in
    // the person's own list when they were given them as well.
    let smart: Vec<Value> = flows
        .into_iter()
        .map(|(flow, s)| {
            let made = db.made(s.id).unwrap_or_default().into_iter().map(|(n, (m, _))| (n, m)).collect();
            let flow = flow.for_apps(&made);
            let used: Vec<i64> = flow
                .nodes
                .iter()
                .flat_map(|n| n.kind.servers())
                .filter_map(|r| flow::resolve(&r, &made))
                .collect();
            let inside: Vec<&Value> = all
                .iter()
                .map(|(_, v)| v)
                .filter(|v| v["id"].as_i64().is_some_and(|i| used.contains(&i)))
                .collect();
            json!({ "id": s.id, "name": s.name, "icon": s.icon, "updates": s.updates, "share": share, "flow": flow, "servers": inside })
        })
        .collect();
    let servers: Vec<&Value> = all
        .iter()
        .filter(|(direct, _)| *direct)
        .map(|(_, v)| v)
        .chain(&notes)
        .collect();
    Ok(Json(json!({
        "name": db.settings().name,
        "username": username,
        "expire": expire,
        "servers": servers,
        "smart": smart,
        "used": allowance.used,
        "limit": allowance.limit,
        "blocked": allowance.blocked,
        // Whether this account's Leonida looks for questions from the panel.
        "watch": db.is_admin(id),
    })))
}

#[derive(Deserialize)]
struct Used {
    server: i64,
    bytes: i64,
}

#[derive(Deserialize)]
struct Report {
    used: Vec<Used>,
}

/// The fastest a connection could plausibly be, in bytes a second (10 Gbit/s).
/// More than that since the last report isn't believed.
const MOST_PER_SECOND: i64 = 1_250_000_000;

/// Leonida reports the data it used on this account's servers. The answer
/// says which servers it must stop using.
async fn client_usage(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(r): Json<Report>,
) -> Result<Json<Value>> {
    let (id, _, _) = client(&app, &headers)?;
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(hash_token)
        .unwrap_or_default();
    let mut db = app.db.lock().unwrap();
    let theirs: Vec<i64> = db.servers_of(id)?.into_iter().map(|s| s.id).collect();
    // Only their own servers, used up or not, so one account can't use up
    // another's.
    let all = db.assigned(id)?;
    // Servers that count their own data aren't taken from Leonida, nor
    // other panels, which count it there.
    let mut counted = db.counted_ids()?;
    counted.extend(db.remote_ids()?);
    let since = db.last_report(&token).unwrap_or_else(db::now);
    let mut room = (db::now() - since).clamp(60, 86_400) * MOST_PER_SECOND;
    let mut used = Vec::new();
    for u in r.used {
        if u.bytes <= 0 || !all.contains(&u.server) || counted.contains(&u.server) {
            continue;
        }
        let bytes = u.bytes.min(room);
        room -= bytes;
        used.push((u.server, bytes));
    }
    db.add_usage(id, &token, &used)?;
    let asks = db.is_admin(id) && ask::private(&db.settings().address) && app.ask.open();
    let allowance = db.allowance(id)?;
    let left: Vec<i64> = db.servers_of(id)?.into_iter().map(|s| s.id).collect();
    let stop: Vec<i64> = if allowance.blocked.is_some() {
        theirs
    } else {
        theirs.into_iter().filter(|s| !left.contains(s)).collect()
    };
    Ok(Json(json!({
        "stop": stop,
        "ask": asks,
        "blocked": allowance.blocked,
        "used": allowance.used,
        "limit": allowance.limit,
    })))
}

/// Someone signed in from Leonida changes their own password.
async fn client_password(
    State(app): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(p): Json<NewPassword>,
) -> Result<Json<Value>> {
    let ip = visitor(&app, &headers, addr);
    check_failures(&app, ip)?;
    let (id, _, _) = client(&app, &headers)?;
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default()
        .to_string();
    let hash = app
        .db
        .lock()
        .unwrap()
        .user_password(id)
        .ok_or_else(|| fail(StatusCode::UNAUTHORIZED, "Sign in again"))?;
    if !password_matches(p.current, hash).await {
        note_failure(&app, ip);
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "Your current password is wrong",
        ));
    }
    check_password(&p.password)?;
    let hash = hash_password(p.password).await?;
    app.db
        .lock()
        .unwrap()
        .set_user_password(id, &hash, &hash_token(&token))?;
    Ok(Json(json!({})))
}

async fn client_logout(State(app): State<Shared>, headers: HeaderMap) -> Json<Value> {
    if let Some(t) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
    {
        app.db.lock().unwrap().end_session(&hash_token(t));
    }
    Json(json!({}))
}

// The interface

async fn ui(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let (file, path) = match Ui::get(path) {
        Some(f) if !path.is_empty() => (f, path),
        _ => match Ui::get("index.html") {
            Some(f) => (f, "index.html"),
            None => return (StatusCode::NOT_FOUND, "The interface wasn't built").into_response(),
        },
    };
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        [
            (header::CONTENT_TYPE, mime.as_ref().to_string()),
            (header::CACHE_CONTROL, cache.to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            (header::X_FRAME_OPTIONS, "DENY".to_string()),
            (header::REFERRER_POLICY, "no-referrer".to_string()),
        ],
        file.data,
    )
        .into_response()
}

/// The panel's version, and whether a newer one can be installed.
async fn get_update(State(app): State<Shared>, jar: CookieJar) -> Result<Json<Value>> {
    owner(&app, &jar)?;
    let s = update::state();
    Ok(Json(json!({
        "version": update::VERSION,
        "supported": update::supported(),
        "latest": s.latest,
        "available": s.latest.as_deref().is_some_and(|l| update::newer(l, update::here())),
        "ready": s.ready.as_deref().is_some_and(|r| update::newer(r, update::here())),
        "busy": s.busy,
        "error": s.error,
        "care": ask::view(&app),
    })))
}

/// Fetches the newest panel, ready to install.
async fn download_update(State(app): State<Shared>, jar: CookieJar) -> Result<Json<Value>> {
    owner(&app, &jar)?;
    let version = update::download()
        .await
        .map_err(|e| fail(StatusCode::BAD_GATEWAY, &e))?;
    Ok(Json(json!({ "version": version })))
}

/// Installs the downloaded panel and restarts into it.
async fn install_update(State(app): State<Shared>, jar: CookieJar) -> Result<Json<Value>> {
    owner(&app, &jar)?;
    let version = update::install().map_err(|e| fail(StatusCode::CONFLICT, &e))?;
    update::restart();
    Ok(Json(json!({ "version": version })))
}

#[tokio::main]
async fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("{}", update::VERSION);
        return;
    }
    // For reaching other panels. ring rather than aws-lc-rs, which needs
    // CMake and NASM to build on Windows.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let data = std::env::var("PANEL_DATA").unwrap_or_else(|_| "data".into());
    let port: u16 = std::env::var("PANEL_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    std::fs::create_dir_all(&data).expect("can't make the data folder");
    // A newer panel kept from an update runs instead of this one.
    update::hand_over(std::path::Path::new(&data));
    let db =
        Db::open(&std::path::Path::new(&data).join("panel.db")).expect("can't open the database");

    if std::env::args().nth(1).as_deref() == Some("reset-owner") {
        db.remove_owner().expect("can't reset the owner");
        println!("The owner's account is gone. Start the panel to make a new one.");
        return;
    }

    let setup_code = (!db.has_owner()).then(|| random_hex(4));
    if let Some(code) = &setup_code {
        println!();
        println!("  Leonida Panel has no owner yet.");
        println!("  Open it in a browser and enter this setup code: {code}");
        println!();
    }
    let app = Arc::new(App {
        db: Mutex::new(db),
        setup_code: Mutex::new(setup_code),
        failures: Mutex::new(HashMap::new()),
        trust_proxy: std::env::var("PANEL_TRUST_PROXY").is_ok_and(|v| v == "1" || v == "true"),
        wake: tokio::sync::Notify::new(),
        counting: Mutex::new(HashMap::new()),
        remote_wake: tokio::sync::Notify::new(),
        remote: Mutex::new(HashMap::new()),
        own: own::OwnState::default(),
        tunnels: tunnels::TunnelState::default(),
        relay: relay::RelayState::default(),
        smart: smart::SmartState::default(),
        ask: ask::AskState::default(),
        key_hits: Mutex::new(HashMap::new()),
    });
    tokio::spawn(counting::run(app.clone()));
    tokio::spawn(remote::run(app.clone()));
    tokio::spawn(update::run());
    tokio::spawn(ask::run(app.clone()));
    tokio::spawn(own::run(app.clone()));
    tokio::spawn(tunnels::run(app.clone()));
    tokio::spawn(relay::run(app.clone()));
    tokio::spawn(smart::run(app.clone()));

    let api = Router::new()
        .route("/status", get(status))
        .route("/setup", post(setup))
        .route("/setup/code", post(check_setup_code))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/password", post(change_password))
        .route("/settings", get(get_settings).put(put_settings))
        .route("/update", get(get_update))
        .route("/update/download", post(download_update))
        .route("/update/install", post(install_update))
        .route("/update/answer", post(ask::owner_reply))
        .route("/push", get(ask::push_key).post(ask::push_add))
        .route("/push/try", post(ask::push_try))
        .route("/servers", get(list_servers).post(add_server))
        .route("/servers/{id}", put(update_server).delete(remove_server))
        .route("/users", get(list_users).post(add_user))
        .route("/users/{id}", put(update_user).delete(remove_user))
        .route("/packs", get(list_packs).post(add_pack))
        .route("/packs/{id}", put(update_pack).delete(remove_pack))
        .route("/sub/{token}", get(sub_page))
        .route("/client/login", post(client_login))
        .route("/client/servers", get(client_servers))
        .route("/client/password", post(client_password))
        .route("/client/usage", post(client_usage))
        .route("/{kind}/{id}/reset", post(reset_usage))
        .route("/client/logout", post(client_logout))
        .route("/client/notice", get(ask::notice).post(ask::reply))
        .route("/client/reach", post(smart::report))
        .route("/smart", post(smart::add))
        .route("/smart/{id}", get(smart::get).put(smart::update))
        .route("/smart/{id}/run", post(smart::try_now))
        .route("/smart/{id}/only", put(smart::set_only))
        .route("/users/{id}/sub", get(user_sub))
        .route("/users/{id}/sub/renew", post(renew_sub))
        .route("/keys", get(list_keys).post(add_key))
        .route("/keys/{id}", axum::routing::delete(remove_key))
        .route("/own", get(own::get))
        .route("/own/host", put(own::set_host))
        .route("/own/inbounds", post(own::add))
        .route("/own/inbounds/{id}", put(own::update).delete(own::remove))
        .route("/own/core", get(own::get_core).put(own::set_core))
        .route("/own/logs", get(own::logs))
        .route("/tunnels", get(tunnels::get).post(tunnels::add))
        .route(
            "/tunnels/{id}",
            put(tunnels::update).delete(tunnels::remove),
        )
        .route("/tunnels/{id}/logs", get(tunnels::logs));

    let router = Router::new()
        .nest("/api", api)
        .route("/sub/{token}", get(open_sub))
        .route("/sub/{token}/relay/{server}", get(relay_sub))
        .fallback(ui)
        .with_state(app);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("can't listen on the port");
    println!("Leonida Panel is listening on port {port}");
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(stopped())
    .await
    .expect("the server stopped");
}

/// Ctrl+C, or `docker stop`.
async fn stopped() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate()).expect("can't watch for SIGTERM");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_where_relays_are_reached() {
        let mut s = Settings {
            name: String::new(),
            address: "https://vpn.example.com:8443/panel".into(),
            data_limit: None,
            used: 0,
            counting: String::new(),
            own_host: String::new(),
            sharing: true,
            relay_all: false,
            mode: "both".into(),
            critical: "warn".into(),
            critical_download: false,
        };
        assert_eq!(relay_host(&s), "vpn.example.com");
        s.address = "http://[2001:db8::1]:8080".into();
        assert_eq!(relay_host(&s), "2001:db8::1");
        s.own_host = "1.2.3.4".into();
        assert_eq!(relay_host(&s), "1.2.3.4");
    }
}
