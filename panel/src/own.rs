//! The panel's own xray, like Marzban's: the owner makes inbounds here, the
//! panel writes xray's config, runs it, and gives each person a key of their
//! own on every inbound they were given. Each inbound is also a server on the
//! Servers page, so users get it like any other.
//!
//! An inbound is any of VLESS, VMess, Trojan, Shadowsocks and Hysteria 2,
//! over raw TCP, WebSocket, gRPC, HTTPUpgrade, XHTTP or mKCP, with no
//! security, TLS or Reality. Anything the form doesn't cover goes in the
//! inbound's own JSON, merged over what the panel writes, and the rest of
//! xray's config (outbounds, routing, DNS) is the owner's to write too.
//!
//! People are added and removed through xray's API by the counting in
//! `counting.rs`, so changing who has a server never restarts xray. Only a
//! change to the inbounds or the core settings does.
//!
//! Settings from the environment:
//! - `PANEL_XRAY`, the xray program (found in `<data>/xray/`, then on PATH)
//! - `PANEL_XRAY_API`, where xray's API listens (127.0.0.1:10185)

use crate::db::OwnInbound;
use crate::{Error, Owner, Result, Shared, fail, random_hex, valid_name};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::Notify;

/// The key in a server's link before it's given to someone, who gets their own.
const PLACEHOLDER: &str = "00000000-0000-4000-8000-000000000000";

/// The site Reality inbounds look like, unless the owner picks another.
const SNI: &str = "www.microsoft.com";

pub const PROTOCOLS: [&str; 5] = ["vless", "vmess", "trojan", "shadowsocks", "hysteria2"];
pub const TRANSPORTS: [&str; 6] = ["raw", "ws", "grpc", "httpupgrade", "xhttp", "kcp"];
pub const SECURITIES: [&str; 3] = ["none", "tls", "reality"];
pub const SS_METHODS: [&str; 6] = [
    "2022-blake3-aes-128-gcm",
    "2022-blake3-aes-256-gcm",
    "aes-128-gcm",
    "aes-256-gcm",
    "chacha20-ietf-poly1305",
    "xchacha20-ietf-poly1305",
];
pub const KCP_HEADERS: [&str; 7] = [
    "none",
    "srtp",
    "utp",
    "wechat-video",
    "dtls",
    "wireguard",
    "dns",
];
pub const XHTTP_MODES: [&str; 4] = ["auto", "packet-up", "stream-up", "stream-one"];
pub const FINGERPRINTS: [&str; 10] = [
    "chrome",
    "firefox",
    "safari",
    "ios",
    "android",
    "edge",
    "360",
    "qq",
    "random",
    "randomized",
];

/// Everything about an inbound. Fields that don't apply to its protocol,
/// transport or security are left empty and ignored.
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Spec {
    pub protocol: String,
    pub transport: String,
    pub security: String,
    /// VLESS: "" or "xtls-rprx-vision".
    pub flow: String,
    /// Shadowsocks: the method, and for 2022 methods, the server's key.
    pub method: String,
    pub server_key: String,
    /// Shadowsocks 2022: the key of the one person xray needs to start
    /// with, whom no one is. Never shown or put in a link.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub nobody_key: String,
    /// Raw: "none" or "http". mKCP: one of KCP_HEADERS.
    pub header: String,
    /// WebSocket, HTTPUpgrade, XHTTP, and raw with an HTTP header.
    pub path: String,
    pub host: String,
    /// gRPC.
    pub service_name: String,
    pub multi_mode: bool,
    /// XHTTP: one of XHTTP_MODES.
    pub xhttp_mode: String,
    /// mKCP's obfuscation password, or empty.
    pub seed: String,
    /// TLS: the server's name; Reality: the site it looks like.
    pub sni: String,
    /// Comma separated, like "h2,http/1.1".
    pub alpn: String,
    /// The browser people's apps sound like, for TLS and Reality.
    pub fingerprint: String,
    /// TLS certificate, pasted as PEM or as a file on this machine.
    pub cert: String,
    pub key: String,
    pub cert_file: String,
    pub key_file: String,
    /// People's apps trust the certificate by its fingerprint instead of a
    /// certificate authority, for a self-signed one.
    pub pin: bool,
    /// Reality: where visitors who aren't people go, like "www.microsoft.com:443".
    pub target: String,
    /// Reality: comma separated names it answers to; the first goes in links.
    pub server_names: String,
    pub private_key: String,
    pub public_key: String,
    /// Reality: comma separated; the first goes in links.
    pub short_ids: String,
    pub spider_x: String,
    /// Hysteria 2: Salamander obfuscation's password, or empty.
    pub obfs_password: String,
    /// Hysteria 2: a site shown to visitors who aren't people.
    pub masquerade: String,
    pub sniffing: bool,
    pub proxy_protocol: bool,
    /// What goes in people's links instead of the panel's own, Marzban's
    /// host settings: an address (like a CDN's), a port, SNI and Host.
    pub link_address: String,
    pub link_port: Option<u16>,
    pub link_sni: String,
    pub link_host: String,
    /// JSON merged over the inbound the panel writes, for anything else.
    pub extra: String,
}

impl Spec {
    /// The settings of an inbound made before they were all kept, from its kind.
    pub fn from_kind(
        kind: &str,
        sni: String,
        private_key: String,
        public_key: String,
        short_id: String,
        path: String,
    ) -> Spec {
        let (protocol, rest) = kind.split_once('-').unwrap_or((kind, ""));
        let reality = rest == "reality";
        Spec {
            protocol: protocol.into(),
            transport: if reality { "raw" } else { "ws" }.into(),
            security: if reality { "reality" } else { "none" }.into(),
            flow: if reality && protocol == "vless" {
                "xtls-rprx-vision".into()
            } else {
                String::new()
            },
            target: if reality {
                format!("{sni}:443")
            } else {
                String::new()
            },
            server_names: if reality { sni.clone() } else { String::new() },
            sni,
            private_key,
            public_key,
            short_ids: short_id,
            path,
            fingerprint: "chrome".into(),
            sniffing: true,
            ..Default::default()
        }
    }

    fn transport(&self) -> &str {
        if self.protocol == "hysteria2" {
            "hysteria"
        } else if self.protocol == "shadowsocks" {
            "raw"
        } else {
            &self.transport
        }
    }

    fn security(&self) -> &str {
        match self.protocol.as_str() {
            "hysteria2" => "tls",
            "shadowsocks" => "none",
            _ => &self.security,
        }
    }

    /// Uses UDP, not TCP.
    fn udp(&self) -> bool {
        matches!(self.transport(), "kcp" | "hysteria")
    }
}

fn list(s: &str) -> Vec<String> {
    s.split(',')
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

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

impl OwnState {
    pub fn running(&self) -> bool {
        self.status.lock().unwrap().running
    }
}

#[derive(Default, Clone)]
struct Status {
    version: Option<String>,
    running: bool,
    error: Option<String>,
}

// Links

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

pub fn host_in_link(host: &str) -> String {
    if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

/// The certificate's SHA-256, for apps to pin it, from its PEM.
fn cert_hash(i: &Spec) -> Option<String> {
    let pem = if i.cert.trim().is_empty() {
        std::fs::read_to_string(&i.cert_file).ok()?
    } else {
        i.cert.clone()
    };
    let body: String = pem
        .lines()
        .skip_while(|l| !l.starts_with("-----BEGIN CERTIFICATE"))
        .skip(1)
        .take_while(|l| !l.starts_with("-----END"))
        .collect();
    let der = STANDARD.decode(body.trim()).ok()?;
    Some(
        Sha256::digest(&der)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}

/// How an inbound's traffic is disguised, as xray's last layer around it.
/// It's made from the panel's own secret, so it differs from panel to panel
/// and there's no one look to block. None for what can't have one: what other
/// machines on the way have to read, and protocols without this layer.
pub fn disguise(i: &Spec, seed: &str, id: i64) -> Option<Value> {
    let theirs = serde_json::from_str::<Value>(&i.extra)
        .is_ok_and(|e| !e["streamSettings"]["finalmask"].is_null());
    if theirs || i.proxy_protocol {
        return None;
    }
    let r = Sha256::digest(format!("{seed}:{id}"));
    let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let password = hex(&r[..16]);
    let from = |n: usize, lowest: u32, span: u32| lowest + u32::from(r[n]) % span;
    if i.protocol == "hysteria2" {
        let size = from(16, 400, 200);
        // Its first bytes, then some that change with every packet.
        let start = |n: usize| {
            json!([
                { "type": "hex", "packet": hex(&r[n..n + 3]) },
                { "rand": from(n + 3, 3, 6) },
            ])
        };
        return Some(json!({ "udp": [
            { "type": "salamander", "settings": {
                "password": password,
                "packetSize": format!("{size}-{}", size + from(17, 300, 300)),
            }},
            { "type": "header-custom", "settings": { "client": start(18), "server": start(22) } },
        ]}));
    }
    let direct = i.link_address.trim().is_empty() || i.security() == "reality";
    let fits = matches!(i.protocol.as_str(), "vless" | "vmess" | "trojan")
        && matches!(
            i.transport(),
            "raw" | "ws" | "httpupgrade" | "grpc" | "xhttp"
        )
        && !list(&i.alpn).iter().any(|a| a == "h3");
    // Xray's own header mask would stop a server with Reality.
    (direct && fits).then(|| {
        let least = from(26, 2, 5);
        json!({ "tcp": [{ "type": "sudoku", "settings": {
            "password": password,
            "ascii": "prefer_ascii",
            "paddingMin": least,
            "paddingMax": least + from(27, 3, 6),
        }}]})
    })
}

/// The share link for an inbound, with a placeholder key each person's
/// own key replaces.
pub fn link(port: u16, i: &Spec, name: &str, host: &str, disguise: Option<&Value>) -> String {
    let address = if i.link_address.trim().is_empty() {
        host
    } else {
        i.link_address.trim()
    };
    let port = i.link_port.unwrap_or(port);
    let at = format!("{}:{port}", host_in_link(address));
    let security = i.security();
    let sni = [&i.link_sni, &i.sni]
        .into_iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .unwrap_or("");
    let host_header = if i.link_host.trim().is_empty() {
        i.host.trim()
    } else {
        i.link_host.trim()
    };
    let fp = if i.fingerprint.is_empty() {
        "chrome"
    } else {
        &i.fingerprint
    };
    let pin = if security == "tls" && i.pin {
        cert_hash(i)
    } else {
        None
    };

    if i.protocol == "shadowsocks" {
        let password = if i.method.starts_with("2022-") {
            format!(
                "{}:{}",
                i.server_key,
                crate::xray::ss_password(&i.method, PLACEHOLDER)
            )
        } else {
            PLACEHOLDER.to_string()
        };
        let info = URL_SAFE_NO_PAD.encode(format!("{}:{password}", i.method));
        return format!("ss://{info}@{at}#{}", encode(name));
    }
    if i.protocol == "hysteria2" {
        let mut q = vec![];
        if !sni.is_empty() {
            q.push(format!("sni={}", encode(sni)));
        }
        if let Some(h) = &pin {
            q.push("insecure=1".into());
            q.push(format!("pinSHA256={h}"));
        }
        if let Some(d) = disguise {
            q.push(format!("fm={}", encode(&d.to_string())));
        } else if !i.obfs_password.is_empty() {
            q.push("obfs=salamander".into());
            q.push(format!("obfs-password={}", encode(&i.obfs_password)));
        }
        return format!(
            "hysteria2://{PLACEHOLDER}@{at}/?{}#{}",
            q.join("&"),
            encode(name)
        );
    }

    let network = match i.transport() {
        "raw" => "tcp",
        t => t,
    };
    if i.protocol == "vmess" {
        let mut v = json!({
            "v": "2", "ps": name, "add": address, "port": port.to_string(),
            "id": PLACEHOLDER, "aid": "0", "scy": "auto", "net": network,
            "type": "none", "host": host_header, "path": "",
            "tls": if security == "tls" { "tls" } else { "" },
        });
        match network {
            "ws" | "httpupgrade" | "xhttp" => v["path"] = json!(i.path),
            "grpc" => {
                v["path"] = json!(i.service_name);
                v["type"] = json!(if i.multi_mode { "multi" } else { "gun" });
            }
            "kcp" => {
                v["type"] = json!(if i.header.is_empty() {
                    "none"
                } else {
                    &i.header
                });
                v["path"] = json!(i.seed);
            }
            "tcp" if i.header == "http" => {
                v["type"] = json!("http");
                v["path"] = json!(i.path);
            }
            _ => {}
        }
        if network == "xhttp" {
            v["type"] = json!(if i.xhttp_mode.is_empty() {
                "auto"
            } else {
                &i.xhttp_mode
            });
        }
        if security == "tls" {
            v["sni"] = json!(sni);
            v["alpn"] = json!(i.alpn);
            v["fp"] = json!(fp);
            if let Some(h) = &pin {
                v["pcs"] = json!(h);
            }
        }
        if let Some(d) = disguise {
            v["fm"] = json!(d.to_string());
        }
        return format!("vmess://{}", STANDARD.encode(v.to_string()));
    }

    // VLESS and Trojan
    let mut q: Vec<String> = vec![];
    if i.protocol == "vless" {
        q.push("encryption=none".into());
        if !i.flow.is_empty() {
            q.push(format!("flow={}", i.flow));
        }
    }
    q.push(format!("type={network}"));
    q.push(format!("security={security}"));
    match security {
        "tls" => {
            if !sni.is_empty() {
                q.push(format!("sni={}", encode(sni)));
            }
            if !i.alpn.trim().is_empty() {
                q.push(format!("alpn={}", encode(i.alpn.trim())));
            }
            q.push(format!("fp={fp}"));
            if let Some(h) = &pin {
                q.push(format!("pcs={h}"));
            }
        }
        "reality" => {
            let name = list(&i.server_names)
                .into_iter()
                .next()
                .unwrap_or(i.sni.clone());
            q.push(format!("sni={}", encode(&name)));
            q.push(format!("fp={fp}"));
            q.push(format!("pbk={}", i.public_key));
            q.push(format!(
                "sid={}",
                list(&i.short_ids).into_iter().next().unwrap_or_default()
            ));
            if !i.spider_x.is_empty() {
                q.push(format!("spx={}", encode(&i.spider_x)));
            }
        }
        _ => {}
    }
    match network {
        "ws" | "httpupgrade" | "xhttp" => {
            q.push(format!("path={}", encode(&i.path)));
            if !host_header.is_empty() {
                q.push(format!("host={}", encode(host_header)));
            }
            if network == "xhttp" {
                q.push(format!(
                    "mode={}",
                    if i.xhttp_mode.is_empty() {
                        "auto"
                    } else {
                        &i.xhttp_mode
                    }
                ));
            }
        }
        "grpc" => {
            q.push(format!("serviceName={}", encode(&i.service_name)));
            q.push(format!(
                "mode={}",
                if i.multi_mode { "multi" } else { "gun" }
            ));
            if !host_header.is_empty() {
                q.push(format!("authority={}", encode(host_header)));
            }
        }
        "kcp" => {
            q.push(format!(
                "headerType={}",
                if i.header.is_empty() {
                    "none"
                } else {
                    &i.header
                }
            ));
            if !i.seed.is_empty() {
                q.push(format!("seed={}", encode(&i.seed)));
            }
        }
        "tcp" if i.header == "http" => {
            q.push("headerType=http".into());
            q.push(format!(
                "path={}",
                encode(if i.path.is_empty() { "/" } else { &i.path })
            ));
            if !host_header.is_empty() {
                q.push(format!("host={}", encode(host_header)));
            }
        }
        _ => {}
    }
    if let Some(d) = disguise {
        q.push(format!("fm={}", encode(&d.to_string())));
    }
    format!(
        "{}://{PLACEHOLDER}@{at}?{}#{}",
        i.protocol,
        q.join("&"),
        encode(name)
    )
}

// xray's config

/// Splits PEM into the lines xray takes.
fn pem_lines(pem: &str) -> Vec<String> {
    pem.lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn inbound_config(id: i64, port: u16, i: &Spec, disguise: Option<&Value>) -> Value {
    let settings = match i.protocol.as_str() {
        "vless" => json!({ "clients": [], "decryption": "none" }),
        "vmess" => json!({ "clients": [] }),
        "trojan" => json!({ "clients": [] }),
        "shadowsocks" if i.method.starts_with("2022-") => json!({
            "method": i.method,
            "password": i.server_key,
            // Many people need one to start with; no one has this key.
            "clients": [{ "password": i.nobody_key, "email": "leonida-nobody" }],
            "network": "tcp,udp",
        }),
        "shadowsocks" => json!({ "clients": [], "network": "tcp,udp" }),
        _ => json!({ "version": 2, "clients": [] }),
    };
    let protocol = if i.protocol == "hysteria2" {
        "hysteria"
    } else {
        &i.protocol
    };
    let transport = i.transport();
    let mut stream = json!({ "network": transport, "security": i.security() });
    match transport {
        "raw" => {
            let mut raw = json!({});
            if i.header == "http" {
                raw["header"] = json!({ "type": "http", "request": {
                    "path": [if i.path.is_empty() { "/" } else { &i.path }],
                    "headers": { "Host": list(&i.host) },
                }});
            }
            if i.proxy_protocol {
                raw["acceptProxyProtocol"] = json!(true);
            }
            stream["rawSettings"] = raw;
        }
        "ws" | "httpupgrade" => {
            let key = if transport == "ws" {
                "wsSettings"
            } else {
                "httpupgradeSettings"
            };
            stream[key] =
                json!({ "path": i.path, "host": i.host, "acceptProxyProtocol": i.proxy_protocol });
        }
        "xhttp" => {
            stream["xhttpSettings"] = json!({
                "path": i.path, "host": i.host,
                "mode": if i.xhttp_mode.is_empty() { "auto" } else { &i.xhttp_mode },
            });
        }
        "grpc" => {
            stream["grpcSettings"] =
                json!({ "serviceName": i.service_name, "multiMode": i.multi_mode });
        }
        "kcp" => {
            let mut kcp = json!({ "header": { "type": if i.header.is_empty() { "none" } else { &i.header } } });
            if !i.seed.is_empty() {
                kcp["seed"] = json!(i.seed);
            }
            stream["kcpSettings"] = kcp;
        }
        "hysteria" => {
            let mut h = json!({ "version": 2 });
            if !i.masquerade.trim().is_empty() {
                h["masquerade"] =
                    json!({ "type": "proxy", "url": i.masquerade.trim(), "rewriteHost": true });
            }
            stream["hysteriaSettings"] = h;
            if !i.obfs_password.is_empty() {
                stream["finalmask"] = json!({ "udp": [{ "type": "salamander", "settings": { "password": i.obfs_password } }] });
            }
        }
        _ => {}
    }
    match i.security() {
        "tls" => {
            let cert = if i.cert.trim().is_empty() {
                json!({ "certificateFile": i.cert_file, "keyFile": i.key_file })
            } else {
                json!({ "certificate": pem_lines(&i.cert), "key": pem_lines(&i.key) })
            };
            let mut tls = json!({ "certificates": [cert] });
            if !i.alpn.trim().is_empty() {
                tls["alpn"] = json!(list(&i.alpn));
            } else if transport == "hysteria" {
                tls["alpn"] = json!(["h3"]);
            }
            if !i.sni.trim().is_empty() {
                tls["serverName"] = json!(i.sni.trim());
            }
            stream["tlsSettings"] = tls;
        }
        "reality" => {
            let names = list(&i.server_names);
            stream["realitySettings"] = json!({
                "target": if i.target.trim().is_empty() { format!("{}:443", i.sni) } else { i.target.trim().to_string() },
                "serverNames": if names.is_empty() { vec![i.sni.clone()] } else { names },
                "privateKey": i.private_key,
                "shortIds": list(&i.short_ids),
            });
        }
        _ => {}
    }
    if let Some(d) = disguise {
        stream["finalmask"] = d.clone();
    }
    let mut inbound = json!({
        "tag": tag(id),
        "listen": "0.0.0.0",
        "port": port,
        "protocol": protocol,
        "settings": settings,
        "streamSettings": stream,
        "sniffing": { "enabled": i.sniffing, "destOverride": ["http", "tls", "quic"] },
    });
    if let Ok(extra) = serde_json::from_str::<Value>(&i.extra)
        && extra.is_object()
    {
        merge(&mut inbound, &extra);
        // The panel's to keep: what the API finds it by, and its people.
        inbound["tag"] = json!(tag(id));
        inbound["port"] = json!(port);
    }
    inbound
}

/// Merges `b` into `a`, objects key by key, anything else replaced.
fn merge(a: &mut Value, b: &Value) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (a, b) => *a = b.clone(),
    }
}

/// What the owner writes around the inbounds when they haven't yet: logs,
/// outbounds and routing. People can't reach the panel, its xray API or
/// anything else on the server's own networks through it.
pub fn default_core() -> Value {
    json!({
        "log": { "loglevel": "warning" },
        "outbounds": [
            { "protocol": "freedom", "tag": "direct" },
            { "protocol": "blackhole", "tag": "block" },
        ],
        "routing": {
            "domainStrategy": "AsIs",
            "rules": [{
                "type": "field",
                "ip": ["0.0.0.0/8", "10.0.0.0/8", "100.64.0.0/10", "127.0.0.0/8", "169.254.0.0/16",
                       "172.16.0.0/12", "192.168.0.0/16", "::1/128", "fc00::/7", "fe80::/10"],
                "outboundTag": "block",
            }],
        },
    })
}

fn core_of(text: &str) -> Value {
    serde_json::from_str::<Value>(text)
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(default_core)
}

/// xray's whole config: the owner's core settings, with the panel's
/// inbounds first, and its API and counting. People aren't in it: they are
/// added through the API.
pub fn config(inbounds: &[OwnInbound], core: &str) -> Value {
    let mut c = core_of(core);
    c["api"] = json!({ "tag": "api", "listen": api_address(), "services": ["HandlerService", "StatsService"] });
    c["stats"] = json!({});
    let mut policy = c.get("policy").cloned().unwrap_or(json!({}));
    merge(
        &mut policy,
        &json!({ "levels": { "0": { "statsUserUplink": true, "statsUserDownlink": true } } }),
    );
    c["policy"] = policy;
    let theirs: Vec<Value> = c
        .get("inbounds")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut all: Vec<Value> = inbounds
        .iter()
        .map(|i| inbound_config(i.id, i.port, &i.spec, i.disguise.as_ref()))
        .collect();
    all.extend(theirs);
    c["inbounds"] = json!(all);
    if c.get("outbounds")
        .and_then(Value::as_array)
        .is_none_or(|o| o.is_empty())
    {
        c["outbounds"] = default_core()["outbounds"].clone();
    }
    c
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

fn random_b64(len: usize) -> String {
    let mut b = vec![0u8; len];
    getrandom::fill(&mut b).expect("no randomness");
    STANDARD.encode(b)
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

/// The end of what xray printed, for the owner to read: its last error,
/// without warnings or the chain of where it came from.
fn tail(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.contains("[Warning]") && !l.contains("[Info]"))
        .collect();
    let Some(last) = lines.last() else {
        return "it said nothing".into();
    };
    last.rsplit(" > ")
        .next()
        .unwrap_or(last)
        .trim_start_matches("infra/conf: ")
        .trim()
        .to_string()
}

/// Asks xray whether it takes a config, without running it. Ok when xray
/// isn't installed, since nothing can be checked then.
async fn test(text: &str) -> std::result::Result<(), String> {
    let Some(program) = program() else {
        return Ok(());
    };
    if version(&program).await.is_none() {
        return Ok(());
    }
    let dir = data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("check-{}.json", random_hex(4)));
    std::fs::write(&file, text).map_err(|e| e.to_string())?;
    let out = tokio::process::Command::new(&program)
        .args(["run", "-test", "-c"])
        .arg(&file)
        .output()
        .await;
    let _ = std::fs::remove_file(&file);
    let out = out.map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Err(format!("xray won't take it: {}", tail(&said)))
}

/// Keeps xray running with the inbounds in the database, for as long as the
/// panel runs. Nothing runs while there are none.
pub async fn run(app: Shared) {
    let dir = data_dir();
    let file = dir.join("config.json");
    let log = dir.join("xray.log");
    stop_left_over(&dir).await;
    let mut child: Option<(tokio::process::Child, String)> = None;
    let mut failed: Option<String> = None;
    let mut failed_at = std::time::Instant::now();
    loop {
        // Something it needed may be free now, like a port another
        // program held, so a config that failed is tried again now and then.
        if failed.is_some() && failed_at.elapsed() > Duration::from_secs(30) {
            failed = None;
        }
        let (inbounds, core) = {
            let db = app.db.lock().unwrap();
            (db.own_inbounds().unwrap_or_default(), db.own_core())
        };
        let want = (!inbounds.is_empty())
            .then(|| serde_json::to_string_pretty(&config(&inbounds, &core)).unwrap_or_default());
        // It stopped by itself.
        if let Some((c, text)) = &mut child
            && let Ok(Some(_)) = c.try_wait()
        {
            let said = std::fs::read_to_string(&log).unwrap_or_default();
            let mut s = app.own.status.lock().unwrap();
            s.running = false;
            s.error = Some(format!("xray stopped: {}", tail(&said)));
            failed = Some(text.clone());
            failed_at = std::time::Instant::now();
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
                        failed_at = std::time::Instant::now();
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

/// Stops the xray a panel that ended without stopping it left running, which
/// would keep its ports from the new one.
async fn stop_left_over(dir: &std::path::Path) {
    let Some(pid) = std::fs::read_to_string(dir.join("xray.pid"))
        .ok()
        .and_then(|p| p.trim().parse::<u32>().ok())
    else {
        return;
    };
    let _ = std::fs::remove_file(dir.join("xray.pid"));
    // Only if that process is still an xray, since its number may be reused.
    let ours = if cfg!(windows) {
        tokio::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .await
            .is_ok_and(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .to_ascii_lowercase()
                    .contains("xray")
            })
    } else {
        std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.contains("xray"))
    };
    if !ours {
        return;
    }
    let _ = if cfg!(windows) {
        tokio::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .output()
            .await
    } else {
        tokio::process::Command::new("kill")
            .arg(pid.to_string())
            .output()
            .await
    };
    tokio::time::sleep(Duration::from_millis(500)).await;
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
    test(text).await?;
    let out = std::fs::File::create(log).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let child = tokio::process::Command::new(&program)
        .args(["run", "-c"])
        .arg(file)
        .stdout(out)
        .stderr(err)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("xray didn't start: {e}"))?;
    if let Some(pid) = child.id() {
        let _ = std::fs::write(dir.join("xray.pid"), pid.to_string());
    }
    Ok(child)
}

/// Writes each inbound's link into its server, with the server's name and
/// the address people reach it at.
pub fn sync_links(app: &crate::App) -> std::result::Result<(), Error> {
    let db = app.db.lock().unwrap();
    let host = db.settings().host();
    let names = db.server_names()?;
    let api = api_address();
    for i in db.own_inbounds()? {
        let name = names.get(&i.server_id).cloned().unwrap_or_default();
        db.set_own_server(
            i.server_id,
            &link(i.port, &i.spec, &name, &host, i.disguise.as_ref()),
            &api,
            &tag(i.id),
        )?;
    }
    Ok(())
}

// The owner's page

/// An inbound as the page sees it: secrets it doesn't need to show are left
/// out, and kept when it sends the inbound back without them.
fn shown(i: &OwnInbound, name: Option<&String>, host: &str) -> Value {
    let mut spec = i.spec.clone();
    spec.private_key = String::new();
    spec.key = String::new();
    spec.nobody_key = String::new();
    json!({
        "id": i.id,
        "server_id": i.server_id,
        "port": i.port,
        "name": name,
        "spec": spec,
        "has_private_key": !i.spec.private_key.is_empty(),
        "has_key": !i.spec.key.is_empty(),
        "link": link(i.port, &i.spec, name.map_or("", |n| n), host, i.disguise.as_ref()),
    })
}

pub async fn get(State(app): State<Shared>, _: Owner) -> Result<Json<Value>> {
    let db = app.db.lock().unwrap();
    let names = db.server_names()?;
    let host = db.settings().host();
    let inbounds: Vec<Value> = db
        .own_inbounds()?
        .iter()
        .map(|i| shown(i, names.get(&i.server_id), &host))
        .collect();
    let s = app.own.status.lock().unwrap().clone();
    Ok(Json(json!({
        "host": host,
        "xray": { "version": s.version, "running": s.running, "error": s.error },
        "options": {
            "protocols": PROTOCOLS, "transports": TRANSPORTS, "securities": SECURITIES,
            "ss_methods": SS_METHODS, "kcp_headers": KCP_HEADERS, "xhttp_modes": XHTTP_MODES,
            "fingerprints": FINGERPRINTS,
        },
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
    crate::tunnels::sync_templates(&app)?;
    Ok(Json(json!({ "host": host })))
}

#[derive(Deserialize)]
pub struct InboundInput {
    #[serde(default)]
    name: String,
    port: u16,
    spec: Spec,
}

fn bad(text: &str) -> Error {
    fail(StatusCode::BAD_REQUEST, text)
}

fn one_of(value: &str, list: &[&str], what: &str) -> Result<()> {
    if list.contains(&value) {
        Ok(())
    } else {
        Err(bad(&format!("Choose a {what}")))
    }
}

fn plain(s: &str, what: &str) -> Result<()> {
    if s.len() > 2048 || s.chars().any(|c| c.is_control()) {
        return Err(bad(&format!("{what} has characters it can't have")));
    }
    Ok(())
}

/// Checks an inbound's settings, fills in what's left to the panel (keys,
/// paths, a certificate), and keeps secrets the page didn't send back from
/// `old`.
async fn prepare(mut s: Spec, old: Option<&Spec>) -> Result<Spec> {
    one_of(&s.protocol, &PROTOCOLS, "protocol")?;
    if s.protocol == "shadowsocks" {
        s.transport = "raw".into();
        s.security = "none".into();
        s.header = "none".into();
    } else if s.protocol == "hysteria2" {
        s.transport = "raw".into();
        s.security = "tls".into();
    }
    one_of(&s.transport, &TRANSPORTS, "transport")?;
    one_of(&s.security, &SECURITIES, "security")?;
    for (v, what) in [
        (&s.path, "The path"),
        (&s.host, "The host"),
        (&s.service_name, "The service name"),
        (&s.seed, "The seed"),
        (&s.sni, "The SNI"),
        (&s.alpn, "ALPN"),
        (&s.target, "The target"),
        (&s.server_names, "The server names"),
        (&s.short_ids, "The short IDs"),
        (&s.spider_x, "The spider path"),
        (&s.obfs_password, "The obfuscation password"),
        (&s.masquerade, "The masquerade address"),
        (&s.link_address, "The link address"),
        (&s.link_sni, "The link SNI"),
        (&s.link_host, "The link host"),
        (&s.cert_file, "The certificate file"),
        (&s.key_file, "The key file"),
    ] {
        plain(v, what)?;
    }
    if !s.fingerprint.is_empty() {
        one_of(&s.fingerprint, &FINGERPRINTS, "fingerprint")?;
    }
    if !s.link_address.trim().is_empty() {
        s.link_address = check_host(&s.link_address)?;
    }
    if s.security == "reality" {
        if !matches!(s.protocol.as_str(), "vless" | "trojan") {
            return Err(bad("Reality works with VLESS and Trojan"));
        }
        if !matches!(s.transport.as_str(), "raw" | "xhttp" | "grpc") {
            return Err(bad("Reality works over raw TCP, XHTTP and gRPC"));
        }
    }
    if !s.flow.is_empty() {
        if s.flow != "xtls-rprx-vision" {
            return Err(bad("The flow can only be xtls-rprx-vision"));
        }
        if s.protocol != "vless" || s.transport != "raw" || s.security == "none" {
            return Err(bad("Vision needs VLESS over raw TCP, with TLS or Reality"));
        }
    }
    match s.transport.as_str() {
        "ws" | "httpupgrade" | "xhttp" if s.protocol != "shadowsocks" => {
            if s.path.is_empty() {
                s.path = format!("/{}", random_hex(6));
            }
            if !s.path.starts_with('/') {
                s.path.insert(0, '/');
            }
            if s.transport == "xhttp" && !s.xhttp_mode.is_empty() {
                one_of(&s.xhttp_mode, &XHTTP_MODES, "XHTTP mode")?;
            }
        }
        "grpc" if s.service_name.is_empty() => s.service_name = random_hex(6),
        "kcp" => {
            if s.header.is_empty() {
                s.header = "none".into();
            }
            one_of(&s.header, &KCP_HEADERS, "mKCP header")?;
        }
        "raw" if !s.header.is_empty() => one_of(&s.header, &["none", "http"], "header")?,
        _ => {}
    }
    if s.protocol == "shadowsocks" {
        if s.method.is_empty() {
            s.method = SS_METHODS[0].into();
        }
        one_of(&s.method, &SS_METHODS, "Shadowsocks method")?;
        let len = if s.method.contains("128") { 16 } else { 32 };
        let kept = old
            .filter(|o| o.method == s.method)
            .map(|o| o.server_key.clone());
        if s.method.starts_with("2022-") {
            let fits = STANDARD
                .decode(s.server_key.trim())
                .is_ok_and(|k| k.len() == len);
            if !fits {
                s.server_key = kept.unwrap_or_else(|| random_b64(len));
            }
            s.nobody_key = old
                .filter(|o| o.method == s.method && !o.nobody_key.is_empty())
                .map(|o| o.nobody_key.clone())
                .unwrap_or_else(|| random_b64(len));
        } else {
            s.server_key = String::new();
            s.nobody_key = String::new();
        }
    }
    let effective_security = match s.protocol.as_str() {
        "hysteria2" => "tls",
        "shadowsocks" => "none",
        _ => s.security.as_str(),
    }
    .to_string();
    if effective_security == "reality" {
        if s.sni.trim().is_empty() {
            s.sni = SNI.into();
        }
        s.sni = s.sni.trim().to_ascii_lowercase();
        check_host(&s.sni)
            .map_err(|_| bad("Write the site to look like as a domain, like www.microsoft.com"))?;
        if s.target.trim().is_empty() {
            s.target = format!("{}:443", s.sni);
        }
        if s.server_names.trim().is_empty() {
            s.server_names = s.sni.clone();
        }
        if s.private_key.is_empty()
            && let Some(o) = old.filter(|o| !o.private_key.is_empty())
        {
            s.private_key = o.private_key.clone();
            s.public_key = o.public_key.clone();
        }
        if s.private_key.is_empty() {
            (s.private_key, s.public_key) = reality_keys();
        } else if let Some(public) = public_of(&s.private_key) {
            s.public_key = public;
        } else {
            return Err(bad("The Reality private key isn't one xray made"));
        }
        if list(&s.short_ids).is_empty() {
            s.short_ids = random_hex(4);
        }
        if list(&s.short_ids)
            .iter()
            .any(|i| i.len() > 16 || i.len() % 2 == 1 || !i.chars().all(|c| c.is_ascii_hexdigit()))
        {
            return Err(bad(
                "Short IDs are hex, up to 16 characters, an even number of them",
            ));
        }
    }
    if effective_security == "tls" {
        if s.key.trim().is_empty()
            && !s.cert.trim().is_empty()
            && let Some(o) = old.filter(|o| o.cert.trim() == s.cert.trim())
        {
            s.key = o.key.clone();
        }
        let pasted = !s.cert.trim().is_empty();
        let files = !s.cert_file.trim().is_empty();
        if pasted && s.key.trim().is_empty() {
            return Err(bad("Paste the certificate's key too"));
        }
        if files && s.key_file.trim().is_empty() {
            return Err(bad("Write where the certificate's key file is too"));
        }
        if !pasted && !files {
            // A certificate of its own, trusted by its fingerprint.
            let name = if s.sni.trim().is_empty() {
                "leonida".to_string()
            } else {
                s.sni.trim().to_string()
            };
            let (cert, key) = self_signed(&name).await?;
            s.cert = cert;
            s.key = key;
            s.pin = true;
        }
    }
    if !s.extra.trim().is_empty() {
        let v: Value = serde_json::from_str(&s.extra)
            .map_err(|e| bad(&format!("The extra JSON doesn't read: {e}")))?;
        if !v.is_object() {
            return Err(bad("The extra JSON must be an object, in { }"));
        }
    }
    Ok(s)
}

/// A Reality private key's public key.
fn public_of(private: &str) -> Option<String> {
    let b: [u8; 32] = URL_SAFE_NO_PAD
        .decode(private.trim().trim_end_matches('='))
        .ok()?
        .try_into()
        .ok()?;
    let secret = x25519_dalek::StaticSecret::from(b);
    Some(URL_SAFE_NO_PAD.encode(x25519_dalek::PublicKey::from(&secret).as_bytes()))
}

/// A self-signed certificate for `name`, good for ten years, from xray.
async fn self_signed(name: &str) -> Result<(String, String)> {
    let program = program().ok_or_else(|| {
        bad("xray isn't installed, so it can't make a certificate. Paste one instead")
    })?;
    let out = tokio::process::Command::new(program)
        .args(["tls", "cert", "--expire=87600h"])
        .arg(format!("--domain={name}"))
        .output()
        .await
        .map_err(|e| bad(&e.to_string()))?;
    let v: Value = serde_json::from_slice(&out.stdout)
        .map_err(|_| bad("xray didn't make a certificate. Paste one instead"))?;
    let join = |k: &str| {
        v[k].as_array()
            .map(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default()
    };
    Ok((join("certificate"), join("key")))
}

/// Makes an inbound on a free port of `ports`, for a smart server.
pub async fn create(
    app: &crate::App,
    name: &str,
    ports: std::ops::RangeInclusive<u16>,
    spec: Spec,
) -> Result<i64> {
    if app.db.lock().unwrap().settings().host().is_empty() {
        return Err(bad("Write the panel's address in Settings first"));
    }
    let spec = prepare(spec, None).await?;
    let taken: Vec<u16> = {
        let db = app.db.lock().unwrap();
        db.tunnels()?.iter().map(|t| t.port).collect()
    };
    let (from, count) = (*ports.start(), u32::from(ports.end() - ports.start()) + 1);
    for _ in 0..40 {
        let mut r = [0; 4];
        let _ = getrandom::fill(&mut r);
        let port = from + (u32::from_le_bytes(r) % count) as u16;
        if taken.contains(&port) || check_port(app, port, &spec, None).await.is_err() {
            continue;
        }
        test_with(app, i64::MAX, port, &spec).await?;
        let server =
            app.db
                .lock()
                .unwrap()
                .add_own_inbound(name.trim(), &api_address(), port, &spec)?;
        sync_links(app)?;
        app.own.wake.notify_one();
        return Ok(server);
    }
    Err(bad(
        "Every port tried is in use. Give it more to choose from",
    ))
}

async fn check_port(app: &crate::App, port: u16, spec: &Spec, own: Option<i64>) -> Result<()> {
    let panel_port: u16 = std::env::var("PANEL_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let api_port = api_address()
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok());
    if port == 0 || port == panel_port || Some(port) == api_port {
        return Err(bad("Choose another port"));
    }
    let taken = app
        .db
        .lock()
        .unwrap()
        .own_inbounds()?
        .iter()
        // TCP and UDP can have the same port.
        .any(|i| i.port == port && i.spec.udp() == spec.udp() && Some(i.id) != own);
    if taken {
        return Err(fail(StatusCode::CONFLICT, "Another inbound has that port"));
    }
    let same = own.is_some_and(|id| {
        app.db
            .lock()
            .unwrap()
            .own_inbounds()
            .unwrap_or_default()
            .iter()
            .any(|i| i.id == id && i.port == port)
    });
    // Something else on this machine already listening there.
    let free = same
        || if spec.udp() {
            tokio::net::UdpSocket::bind(("0.0.0.0", port)).await.is_ok()
        } else {
            tokio::net::TcpListener::bind(("0.0.0.0", port))
                .await
                .is_ok()
        };
    if !free {
        return Err(fail(
            StatusCode::CONFLICT,
            &format!("Port {port} is in use on this machine. Choose another"),
        ));
    }
    Ok(())
}

/// Asks xray whether it takes the inbounds with this one added or changed.
async fn test_with(app: &crate::App, id: i64, port: u16, spec: &Spec) -> Result<()> {
    let (mut inbounds, core) = {
        let db = app.db.lock().unwrap();
        (db.own_inbounds()?, db.own_core())
    };
    inbounds.retain(|i| i.id != id);
    inbounds.push(OwnInbound {
        id,
        server_id: 0,
        port,
        disguise: None,
        spec: spec.clone(),
    });
    let text = serde_json::to_string_pretty(&config(&inbounds, &core)).unwrap_or_default();
    test(&text).await.map_err(|e| bad(&e))
}

fn check_name(name: &str, spec: &Spec, port: u16) -> Result<String> {
    let name = if name.trim().is_empty() {
        format!("{} {port}", spec.protocol.to_uppercase())
    } else {
        name.trim().to_string()
    };
    if !valid_name(&name) {
        return Err(bad("Give the server a shorter name"));
    }
    Ok(name)
}

pub async fn add(
    State(app): State<Shared>,
    _: Owner,
    Json(x): Json<InboundInput>,
) -> Result<Json<Value>> {
    if app.db.lock().unwrap().settings().host().is_empty() {
        return Err(bad(
            "Write the panel's address in Settings, or a server address here, first",
        ));
    }
    let spec = prepare(x.spec, None).await?;
    let name = check_name(&x.name, &spec, x.port)?;
    check_port(&app, x.port, &spec, None).await?;
    test_with(&app, i64::MAX, x.port, &spec).await?;
    let server = app
        .db
        .lock()
        .unwrap()
        .add_own_inbound(&name, &api_address(), x.port, &spec)?;
    sync_links(&app)?;
    app.own.wake.notify_one();
    app.changed();
    Ok(Json(json!({ "id": server })))
}

/// Changes an inbound. People keep their keys; their apps get the new link
/// the next time they refresh.
pub async fn update(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
    Json(x): Json<InboundInput>,
) -> Result<Json<Value>> {
    let old = app
        .db
        .lock()
        .unwrap()
        .own_inbounds()?
        .into_iter()
        .find(|i| i.id == id)
        .ok_or_else(|| fail(StatusCode::NOT_FOUND, "That inbound is gone"))?;
    let spec = prepare(x.spec, Some(&old.spec)).await?;
    let name = check_name(&x.name, &spec, x.port)?;
    check_port(&app, x.port, &spec, Some(id)).await?;
    test_with(&app, id, x.port, &spec).await?;
    app.db
        .lock()
        .unwrap()
        .update_own_inbound(id, &name, x.port, &spec)?;
    sync_links(&app)?;
    app.own.wake.notify_one();
    app.changed();
    Ok(Json(json!({})))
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

/// The end of xray's log, newest last, for the Logs window.
pub async fn logs(_: Owner) -> Result<Json<Value>> {
    let text = tokio::fs::read(data_dir().join("xray.log"))
        .await
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = &lines[lines.len().saturating_sub(500)..];
    Ok(Json(json!({ "lines": tail })))
}

/// The core settings: everything in xray's config but the panel's
/// inbounds and API, as the owner wrote it or the panel's own.
pub async fn get_core(State(app): State<Shared>, _: Owner) -> Result<Json<Value>> {
    let core = app.db.lock().unwrap().own_core();
    let default = serde_json::to_string_pretty(&default_core()).unwrap_or_default();
    Ok(Json(json!({
        "core": if core.trim().is_empty() { default.clone() } else { core },
        "default": default,
    })))
}

#[derive(Deserialize)]
pub struct CoreInput {
    core: String,
}

pub async fn set_core(
    State(app): State<Shared>,
    _: Owner,
    Json(c): Json<CoreInput>,
) -> Result<Json<Value>> {
    let text = c.core.trim();
    let v: Value =
        serde_json::from_str(text).map_err(|e| bad(&format!("The JSON doesn't read: {e}")))?;
    if !v.is_object() {
        return Err(bad("The core settings must be an object, in { }"));
    }
    if v.get("api").is_some() || v.get("stats").is_some() {
        return Err(bad(
            "Leave out api and stats: the panel writes them, to count people",
        ));
    }
    let tags: Vec<String> = app
        .db
        .lock()
        .unwrap()
        .own_inbounds()?
        .iter()
        .map(|i| tag(i.id))
        .collect();
    let clash = v
        .get("inbounds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|i| i["tag"].as_str())
        .any(|t| t.starts_with("leonida-own-") || tags.iter().any(|x| x == t));
    if clash {
        return Err(bad(
            "Inbounds here can't use tags starting with leonida-own-",
        ));
    }
    let inbounds = app.db.lock().unwrap().own_inbounds()?;
    let pretty = serde_json::to_string_pretty(&v).unwrap_or_default();
    let full = serde_json::to_string_pretty(&config(&inbounds, &pretty)).unwrap_or_default();
    test(&full).await.map_err(|e| bad(&e))?;
    let default = serde_json::to_string_pretty(&default_core()).unwrap_or_default();
    let save = if pretty == default { "" } else { &pretty };
    app.db.lock().unwrap().set_own_core(save)?;
    app.own.wake.notify_one();
    Ok(Json(json!({ "core": pretty })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(protocol: &str, transport: &str, security: &str) -> Spec {
        let (private_key, public_key) = reality_keys();
        Spec {
            protocol: protocol.into(),
            transport: transport.into(),
            security: security.into(),
            sni: SNI.into(),
            private_key,
            public_key,
            short_ids: "a1b2c3d4".into(),
            path: "/abc".into(),
            service_name: "svc".into(),
            method: "aes-128-gcm".into(),
            fingerprint: "chrome".into(),
            sniffing: true,
            ..Default::default()
        }
    }

    #[test]
    fn links_take_each_persons_key() {
        let key = "11111111-2222-4333-8444-555555555555";
        for p in PROTOCOLS {
            for t in TRANSPORTS {
                let l = link(
                    20443,
                    &spec(p, t, "none"),
                    "Frankfurt 1",
                    "vpn.example.com",
                    None,
                );
                let mine = crate::xray::with_key(&l, key).unwrap();
                assert!(!mine.contains(PLACEHOLDER), "{p} {t}: {mine}");
                assert_eq!(crate::xray::link_port_flow(&l).unwrap().0, 20443, "{p} {t}");
            }
        }
        let mut v = spec("vless", "raw", "reality");
        v.flow = "xtls-rprx-vision".into();
        let l = link(1, &v, "A", "vpn.example.com", None);
        assert_eq!(
            crate::xray::link_port_flow(&l).unwrap().1,
            "xtls-rprx-vision"
        );
        assert!(l.contains("pbk=") && l.contains("sid=a1b2c3d4"));
    }

    #[test]
    /// Nothing about one panel's disguise helps to find another's.
    fn disguises_differ() {
        let reality = Spec {
            protocol: "vless".into(),
            transport: "raw".into(),
            security: "reality".into(),
            ..Default::default()
        };
        let hysteria = Spec {
            protocol: "hysteria2".into(),
            ..Default::default()
        };
        for s in [&reality, &hysteria] {
            let one = disguise(s, "a", 1).unwrap();
            assert_eq!(disguise(s, "a", 1).unwrap(), one);
            assert_ne!(disguise(s, "b", 1).unwrap(), one);
            assert!(link(443, s, "A", "h.example", Some(&one)).contains("fm=%7B"));
            assert_eq!(
                inbound_config(1, 443, s, Some(&one))["streamSettings"]["finalmask"],
                one
            );
        }
        // A web server in between has to read these.
        let cdn = Spec {
            transport: "ws".into(),
            security: "tls".into(),
            link_address: "cdn.example.com".into(),
            ..reality
        };
        assert!(disguise(&cdn, "a", 1).is_none());
    }

    #[test]
    fn links_use_host_settings() {
        let mut v = spec("vless", "ws", "tls");
        v.link_address = "cdn.example.net".into();
        v.link_port = Some(443);
        v.link_host = "vpn.example.com".into();
        let l = link(20000, &v, "A", "1.2.3.4", None);
        assert!(l.contains("@cdn.example.net:443?"), "{l}");
        assert!(l.contains("host=vpn.example.com"), "{l}");
    }

    #[test]
    fn reality_keys_are_xrays_length() {
        let (a, b) = reality_keys();
        assert_eq!((a.len(), b.len()), (43, 43));
        assert_eq!(public_of(&a).unwrap(), b);
    }

    #[test]
    fn ipv6_hosts_are_bracketed() {
        let l = link(
            20443,
            &spec("vless", "ws", "none"),
            "A",
            "2001:db8::1",
            None,
        );
        assert!(l.contains("@[2001:db8::1]:20443"));
    }

    #[test]
    fn extra_json_is_merged_but_the_tag_kept() {
        let mut v = spec("vless", "ws", "none");
        v.extra = r#"{"tag":"mine","listen":"127.0.0.1","streamSettings":{"sockopt":{"tcpFastOpen":true}}}"#.into();
        let c = inbound_config(4, 1000, &v, None);
        assert_eq!(c["tag"], "leonida-own-4");
        assert_eq!(c["listen"], "127.0.0.1");
        assert_eq!(c["streamSettings"]["sockopt"]["tcpFastOpen"], true);
        assert_eq!(c["streamSettings"]["wsSettings"]["path"], "/abc");
    }
}
