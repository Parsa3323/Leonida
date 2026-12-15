//! The panel's own xray, like Marzban's: the owner makes inbounds here, the
//! panel writes xray's config, runs it, and gives each person a key of their
//! own on every inbound they were given. Each inbound is also a server on the
//! Servers page, so users get it like any other.
//!
//! People are added and removed through xray's API by the counting in
//! `counting.rs`, so changing who has a server never restarts xray. Only a
//! change to the inbounds does.
//!
//! Settings from the environment:
//! - `PANEL_XRAY`, the xray program (found in `<data>/xray/`, then on PATH)
//! - `PANEL_XRAY_API`, where xray's API listens (127.0.0.1:10185)

use crate::db::OwnInbound;
use crate::{Error, Owner, Result, Shared, fail, valid_name};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::Notify;

/// The key in a server's link before it's given to someone, who gets their own.
const PLACEHOLDER: &str = "00000000-0000-4000-8000-000000000000";

/// The kinds of inbound the panel makes: (id, name for people).
pub const KINDS: [(&str, &str); 4] = [
    ("vless-reality", "VLESS with Reality"),
    ("trojan-reality", "Trojan with Reality"),
    ("vless-ws", "VLESS over WebSocket"),
    ("vmess-ws", "VMess over WebSocket"),
];

/// The site Reality inbounds look like, unless the owner picks another.
const SNI: &str = "www.microsoft.com";

pub fn tag(inbound: i64) -> String {
    format!("leonida-own-{inbound}")
}

pub fn api_address() -> String {
    std::env::var("PANEL_XRAY_API").unwrap_or_else(|_| "127.0.0.1:10185".into())
}

#[derive(Default)]
pub struct OwnState {
    pub wake: Notify,
    status: Mutex<Status>,
}

#[derive(Default, Clone)]
struct Status {
    version: Option<String>,
    running: bool,
    error: Option<String>,
}

// Links and config

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn host_in_link(host: &str) -> String {
    if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

/// The share link for an inbound, with a placeholder key each person's
/// own key replaces.
pub fn link(i: &OwnInbound, name: &str, host: &str) -> String {
    let at = format!("{}:{}", host_in_link(host), i.port);
    let reality = format!(
        "security=reality&sni={}&fp=chrome&pbk={}&sid={}&type=tcp",
        encode(&i.sni),
        i.public_key,
        i.short_id
    );
    match i.kind.as_str() {
        "vless-reality" => format!(
            "vless://{PLACEHOLDER}@{at}?encryption=none&flow=xtls-rprx-vision&{reality}#{}",
            encode(name)
        ),
        "trojan-reality" => format!("trojan://{PLACEHOLDER}@{at}?{reality}#{}", encode(name)),
        "vless-ws" => format!(
            "vless://{PLACEHOLDER}@{at}?encryption=none&security=none&type=ws&path={}#{}",
            encode(&i.path),
            encode(name)
        ),
        _ => {
            let v = json!({
                "v": "2", "ps": name, "add": host, "port": i.port.to_string(),
                "id": PLACEHOLDER, "aid": "0", "scy": "auto", "net": "ws",
                "type": "none", "host": "", "path": i.path, "tls": "",
            });
            format!("vmess://{}", STANDARD.encode(v.to_string()))
        }
    }
}

fn inbound_config(i: &OwnInbound) -> Value {
    let reality = json!({
        "network": "tcp",
        "security": "reality",
        "realitySettings": {
            "dest": format!("{}:443", i.sni),
            "serverNames": [i.sni],
            "privateKey": i.private_key,
            "shortIds": [i.short_id],
        },
    });
    let ws = json!({ "network": "ws", "wsSettings": { "path": i.path } });
    let (protocol, settings, stream) = match i.kind.as_str() {
        "vless-reality" => (
            "vless",
            json!({ "clients": [], "decryption": "none" }),
            reality,
        ),
        "trojan-reality" => ("trojan", json!({ "clients": [] }), reality),
        "vless-ws" => ("vless", json!({ "clients": [], "decryption": "none" }), ws),
        _ => ("vmess", json!({ "clients": [] }), ws),
    };
    json!({
        "tag": tag(i.id),
        "listen": "0.0.0.0",
        "port": i.port,
        "protocol": protocol,
        "settings": settings,
        "streamSettings": stream,
        "sniffing": { "enabled": true, "destOverride": ["http", "tls", "quic"] },
    })
}

/// xray's whole config. People aren't in it: they are added through the API.
pub fn config(inbounds: &[OwnInbound]) -> Value {
    json!({
        "log": { "loglevel": "warning" },
        "api": { "tag": "api", "listen": api_address(), "services": ["HandlerService", "StatsService"] },
        "stats": {},
        "policy": { "levels": { "0": { "statsUserUplink": true, "statsUserDownlink": true } } },
        "inbounds": inbounds.iter().map(inbound_config).collect::<Vec<_>>(),
        "outbounds": [
            { "protocol": "freedom", "tag": "direct" },
            { "protocol": "blackhole", "tag": "block" },
        ],
        // People can't reach the panel, its xray API or anything else on the
        // server's own networks through it.
        "routing": { "rules": [{
            "type": "field",
            "ip": ["0.0.0.0/8", "10.0.0.0/8", "100.64.0.0/10", "127.0.0.0/8", "169.254.0.0/16",
                   "172.16.0.0/12", "192.168.0.0/16", "::1/128", "fc00::/7", "fe80::/10"],
            "outboundTag": "block",
        }] },
    })
}

/// A Reality key pair, as xray writes them.
fn reality_keys() -> (String, String) {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("no randomness");
    let secret = x25519_dalek::StaticSecret::from(b);
    let public = x25519_dalek::PublicKey::from(&secret);
    (
        URL_SAFE_NO_PAD.encode(secret.to_bytes()),
        URL_SAFE_NO_PAD.encode(public.as_bytes()),
    )
}

// Running xray

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("PANEL_DATA").unwrap_or_else(|_| "data".into())).join("xray")
}

/// The xray program: PANEL_XRAY, one in the data folder, or one on PATH.
fn program() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("PANEL_XRAY") {
        return Some(PathBuf::from(p));
    }
    let name = if cfg!(windows) { "xray.exe" } else { "xray" };
    let local = data_dir().join(name);
    if local.exists() {
        return Some(local);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| p.exists())
}

async fn version(program: &PathBuf) -> Option<String> {
    let out = tokio::process::Command::new(program)
        .arg("version")
        .output()
        .await
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // "Xray 26.11.9 (Xray, Penetrates Everything.) ..."
    text.split_whitespace().nth(1).map(str::to_string)
}

/// The end of what xray printed, for the owner to read.
fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(3)..].join("\n")
}

/// Keeps xray running with the inbounds in the database, for as long as the
/// panel runs. Nothing runs while there are none.
pub async fn run(app: Shared) {
    let dir = data_dir();
    let file = dir.join("config.json");
    let log = dir.join("xray.log");
    let mut child: Option<(tokio::process::Child, String)> = None;
    let mut failed: Option<String> = None;
    loop {
        let inbounds = app.db.lock().unwrap().own_inbounds().unwrap_or_default();
        let want = (!inbounds.is_empty())
            .then(|| serde_json::to_string_pretty(&config(&inbounds)).unwrap_or_default());
        // It stopped by itself.
        if let Some((c, text)) = &mut child
            && let Ok(Some(_)) = c.try_wait()
        {
            let said = std::fs::read_to_string(&log).unwrap_or_default();
            let mut s = app.own.status.lock().unwrap();
            s.running = false;
            s.error = Some(format!("xray stopped: {}", tail(&said)));
            failed = Some(text.clone());
            child = None;
        }
        if child.as_ref().map(|(_, t)| t) != want.as_ref() && (want != failed || want.is_none()) {
            if let Some((mut c, _)) = child.take() {
                let _ = c.kill().await;
            }
            let program = program();
            let version = match &program {
                Some(p) => version(p).await,
                None => None,
            };
            {
                let mut s = app.own.status.lock().unwrap();
                s.version = version.clone();
                s.running = false;
                s.error = None;
            }
            if let Some(text) = &want {
                match start(program, version.is_some(), &dir, &file, &log, text).await {
                    Ok(c) => {
                        child = Some((c, text.clone()));
                        failed = None;
                        app.own.status.lock().unwrap().running = true;
                        // Its people come back once the API listens.
                        let app = app.clone();
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_secs(1)).await;
                            app.wake.notify_one();
                        });
                    }
                    Err(e) => {
                        app.own.status.lock().unwrap().error = Some(e);
                        failed = Some(text.clone());
                    }
                }
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(5)) => {}
            _ = app.own.wake.notified() => {
                // Asked to look again, so a config that failed is tried again.
                failed = None;
            }
        }
    }
}

async fn start(
    program: Option<PathBuf>,
    found: bool,
    dir: &PathBuf,
    file: &PathBuf,
    log: &PathBuf,
    text: &str,
) -> std::result::Result<tokio::process::Child, String> {
    let program = program
        .filter(|_| found)
        .ok_or("xray isn't installed. The panel's Docker image has it; elsewhere, put it in the data folder's xray folder or set PANEL_XRAY")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(file, text).map_err(|e| e.to_string())?;
    let test = tokio::process::Command::new(&program)
        .args(["run", "-test", "-c"])
        .arg(file)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !test.status.success() {
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&test.stdout),
            String::from_utf8_lossy(&test.stderr)
        );
        return Err(format!("xray won't take the config: {}", tail(&said)));
    }
    let out = std::fs::File::create(log).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    tokio::process::Command::new(&program)
        .args(["run", "-c"])
        .arg(file)
        .stdout(out)
        .stderr(err)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("xray didn't start: {e}"))
}

/// Writes each inbound's link into its server, with the server's name and
/// the address people reach it at.
pub fn sync_links(app: &crate::App) -> std::result::Result<(), Error> {
    let db = app.db.lock().unwrap();
    let host = db.settings().own_host;
    let names = db.server_names()?;
    let api = api_address();
    for i in db.own_inbounds()? {
        let name = names.get(&i.server_id).cloned().unwrap_or_default();
        db.set_own_server(i.server_id, &link(&i, &name, &host), &api, &tag(i.id))?;
    }
    Ok(())
}

// The owner's page

pub async fn get(State(app): State<Shared>, _: Owner) -> Result<Json<Value>> {
    let db = app.db.lock().unwrap();
    let names = db.server_names()?;
    let inbounds: Vec<Value> = db
        .own_inbounds()?
        .into_iter()
        .map(|i| {
            let mut v = json!(i);
            v["name"] = json!(names.get(&i.server_id));
            v
        })
        .collect();
    let s = app.own.status.lock().unwrap().clone();
    Ok(Json(json!({
        "host": db.settings().own_host,
        "xray": { "version": s.version, "running": s.running, "error": s.error },
        "kinds": KINDS.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>(),
        "inbounds": inbounds,
    })))
}

#[derive(Deserialize)]
pub struct HostInput {
    host: String,
}

fn check_host(host: &str) -> Result<String> {
    let h = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let ok = !h.is_empty()
        && h.len() <= 253
        && h.chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c));
    if !ok {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "Write a domain or an IP address, like vpn.example.com, without https://",
        ));
    }
    Ok(h)
}

pub async fn set_host(
    State(app): State<Shared>,
    _: Owner,
    Json(h): Json<HostInput>,
) -> Result<Json<Value>> {
    let host = check_host(&h.host)?;
    app.db.lock().unwrap().set_own_host(&host)?;
    sync_links(&app)?;
    Ok(Json(json!({ "host": host })))
}

#[derive(Deserialize)]
pub struct InboundInput {
    #[serde(default)]
    name: String,
    kind: String,
    port: u16,
    #[serde(default)]
    sni: String,
}

pub async fn add(
    State(app): State<Shared>,
    _: Owner,
    Json(x): Json<InboundInput>,
) -> Result<Json<Value>> {
    let kind = KINDS
        .iter()
        .find(|(id, _)| *id == x.kind)
        .ok_or_else(|| fail(StatusCode::BAD_REQUEST, "Choose a kind of inbound"))?;
    let name = if x.name.trim().is_empty() {
        format!("{} {}", kind.1, x.port)
    } else {
        x.name.trim().to_string()
    };
    if !valid_name(&name) {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "Give the server a shorter name",
        ));
    }
    if app.db.lock().unwrap().settings().own_host.is_empty() {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "Set the address people reach this server at first",
        ));
    }
    let panel_port: u16 = std::env::var("PANEL_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let api_port = api_address()
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok());
    if x.port == 0 || x.port == panel_port || Some(x.port) == api_port {
        return Err(fail(StatusCode::BAD_REQUEST, "Choose another port"));
    }
    let taken = app
        .db
        .lock()
        .unwrap()
        .own_inbounds()?
        .iter()
        .any(|i| i.port == x.port);
    if taken {
        return Err(fail(StatusCode::CONFLICT, "Another inbound has that port"));
    }
    // Something else on this machine already listening there.
    if tokio::net::TcpListener::bind(("0.0.0.0", x.port))
        .await
        .is_err()
    {
        return Err(fail(
            StatusCode::CONFLICT,
            &format!("Port {} is in use on this machine. Choose another", x.port),
        ));
    }
    let reality = x.kind.ends_with("-reality");
    let sni = x.sni.trim().to_ascii_lowercase();
    let sni = if sni.is_empty() { SNI.to_string() } else { sni };
    if reality && check_host(&sni).is_err() {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "Write the site to look like as a domain, like www.microsoft.com",
        ));
    }
    let (private_key, public_key) = if reality {
        reality_keys()
    } else {
        Default::default()
    };
    let i = OwnInbound {
        id: 0,
        server_id: 0,
        kind: x.kind.clone(),
        port: x.port,
        sni: if reality { sni } else { String::new() },
        private_key,
        public_key,
        short_id: if reality {
            crate::random_hex(4)
        } else {
            String::new()
        },
        path: if reality {
            String::new()
        } else {
            format!("/{}", crate::random_hex(6))
        },
    };
    let server = app
        .db
        .lock()
        .unwrap()
        .add_own_inbound(&name, &api_address(), &i)?;
    sync_links(&app)?;
    app.own.wake.notify_one();
    app.changed();
    Ok(Json(json!({ "id": server })))
}

/// Takes an inbound away, with its server.
pub async fn remove(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    let server = app
        .db
        .lock()
        .unwrap()
        .own_inbounds()?
        .into_iter()
        .find(|i| i.id == id)
        .map(|i| i.server_id)
        .ok_or_else(|| fail(StatusCode::NOT_FOUND, "That inbound is gone"))?;
    app.db.lock().unwrap().remove_server(server)?;
    app.own.wake.notify_one();
    app.changed();
    Ok(Json(json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inbound(kind: &str) -> OwnInbound {
        let (private_key, public_key) = reality_keys();
        OwnInbound {
            id: 3,
            server_id: 7,
            kind: kind.into(),
            port: 20443,
            sni: SNI.into(),
            private_key,
            public_key,
            short_id: "a1b2c3d4".into(),
            path: "/abc".into(),
        }
    }

    #[test]
    fn links_take_each_persons_key() {
        for (kind, _) in KINDS {
            let l = link(&inbound(kind), "Frankfurt 1", "vpn.example.com");
            let mine = crate::xray::with_key(&l, "11111111-2222-4333-8444-555555555555").unwrap();
            assert!(
                mine.contains("11111111-2222-4333-8444-555555555555") || kind == "vmess-ws",
                "{kind}: {mine}"
            );
            assert_eq!(crate::xray::link_port_flow(&l).unwrap().0, 20443, "{kind}");
        }
        let l = link(&inbound("vless-reality"), "A", "vpn.example.com");
        assert_eq!(
            crate::xray::link_port_flow(&l).unwrap().1,
            "xtls-rprx-vision"
        );
    }

    #[test]
    fn reality_keys_are_xrays_length() {
        let (a, b) = reality_keys();
        assert_eq!((a.len(), b.len()), (43, 43));
    }

    #[test]
    fn ipv6_hosts_are_bracketed() {
        let l = link(&inbound("vless-ws"), "A", "2001:db8::1");
        assert!(l.contains("@[2001:db8::1]:20443"));
    }
}
