//! The panel's own WireGuard and OpenVPN servers, next to its xray. Each one
//! is a server on the Servers page too, so it's given to users like any other,
//! and each person gets a key or login of their own, counted and cut off with
//! their account.
//!
//! - WireGuard: the panel keeps one interface per server, `lwg<id>`, in the
//!   kernel or with wireguard-go, and lists only the people who may use it
//!   now as its peers. Each peer's data is read from `wg show`.
//! - OpenVPN: the panel runs one `openvpn` per server, with certificates it
//!   made itself. People sign in with their panel username and a password
//!   the panel made for them, which Leonida fills in, and the panel answers
//!   each sign-in and reads each person's data through OpenVPN's management
//!   socket, so it can also send someone off the moment their account ends.
//!
//! Both change the machine's network, so they need the panel's container to
//! be allowed to (see `rights`). Without that, nothing runs, and the page says
//! what to add. The programs come from `PANEL_NET_TOOLS` (/usr/libexec/leonida
//! in the Docker image, where they're given the right to manage the network),
//! or from PATH.

// Most of the running part is only built on Linux.
#![cfg_attr(not(unix), allow(dead_code))]

use crate::{Error, Owner, Result, Shared, fail, valid_name};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::Mutex;
use tokio::sync::Notify;

pub const KINDS: [&str; 2] = ["wireguard", "openvpn"];
pub const OVPN_CIPHERS: [&str; 4] = [
    "AES-256-GCM",
    "AES-128-GCM",
    "CHACHA20-POLY1305",
    "AES-256-CBC",
];
pub const OVPN_AUTHS: [&str; 3] = ["SHA256", "SHA384", "SHA512"];
pub const OVPN_TLS: [&str; 3] = ["tls-crypt", "tls-auth", "none"];

/// Every setting of one server. Empty or missing means the usual.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Spec {
    // Both.
    /// The network people get addresses in, like 10.66.1.0/24. The server
    /// takes the first address.
    pub address: String,
    /// Name servers people use, comma separated.
    pub dns: String,
    pub mtu: Option<u16>,
    /// Send all of a person's traffic through it, or only `routes`.
    pub full_tunnel: bool,
    /// Networks that go through it when it isn't the full tunnel.
    pub routes: String,
    /// People may reach each other's devices through it.
    pub client_to_client: bool,
    /// Seconds between keepalives.
    pub keepalive: Option<u16>,
    /// What goes in people's configs instead of this machine's address and
    /// port, like a port forward's.
    pub link_address: String,
    pub link_port: Option<u16>,

    // WireGuard.
    /// A preshared key for each person, on top of their key pair.
    pub preshared: bool,

    // OpenVPN.
    /// udp or tcp.
    pub proto: String,
    /// The data ciphers it offers, best first, colon separated.
    pub ciphers: String,
    pub auth: String,
    /// tls-crypt, tls-auth or none.
    pub tls: String,
    /// 1.2 or 1.3.
    pub tls_min: String,
    pub mssfix: Option<u16>,
    pub max_clients: Option<u32>,
    /// The same person may connect from more than one device at once.
    pub many_devices: bool,
    /// More lines for the server's config and for people's profiles.
    pub server_extra: String,
    pub client_extra: String,
}

impl Default for Spec {
    fn default() -> Self {
        Spec {
            address: String::new(),
            dns: "1.1.1.1, 8.8.8.8".into(),
            mtu: None,
            full_tunnel: true,
            routes: String::new(),
            client_to_client: false,
            keepalive: Some(25),
            link_address: String::new(),
            link_port: None,
            preshared: true,
            proto: "udp".into(),
            ciphers: "AES-256-GCM:AES-128-GCM:CHACHA20-POLY1305".into(),
            auth: "SHA256".into(),
            tls: "tls-crypt".into(),
            tls_min: "1.2".into(),
            mssfix: None,
            max_clients: None,
            many_devices: true,
            server_extra: String::new(),
            client_extra: String::new(),
        }
    }
}

/// The server's own keys, made once and never shown.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Secrets {
    /// WireGuard's private key.
    pub private_key: String,
    /// OpenVPN's certificate authority, its certificate and the static key.
    pub ca: String,
    pub cert: String,
    pub key: String,
    pub tls_key: String,
}

pub struct Tunnel {
    pub id: i64,
    pub server_id: i64,
    pub kind: String,
    pub port: u16,
    pub spec: Spec,
    pub secrets: Secrets,
}

/// One person's place on a server: their address number and secret, which
/// is their WireGuard private key or their OpenVPN password.
pub struct Peer {
    pub n: u32,
    pub secret: String,
}

// Addresses

/// A network like 10.66.1.0/24, as its first address and prefix length.
pub fn parse_net(s: &str) -> Option<(u32, u8)> {
    let (ip, len) = s.trim().split_once('/')?;
    let ip: Ipv4Addr = ip.trim().parse().ok()?;
    let len: u8 = len.trim().parse().ok()?;
    if !(16..=29).contains(&len) {
        return None;
    }
    let mask = u32::MAX << (32 - len);
    Some((u32::from(ip) & mask, len))
}

/// How many people fit: every address but the network's, the server's and
/// the broadcast one.
pub fn room(len: u8) -> u32 {
    (1u32 << (32 - len)) - 3
}

/// Person `n` (from 1) gets the address after the server's.
fn address_of(net: u32, n: u32) -> Ipv4Addr {
    Ipv4Addr::from(net + 1 + n)
}

fn server_address(net: u32) -> Ipv4Addr {
    Ipv4Addr::from(net + 1)
}

fn mask_of(len: u8) -> Ipv4Addr {
    Ipv4Addr::from(u32::MAX << (32 - len))
}

fn list(s: &str) -> Vec<String> {
    s.split([',', ' ', '\n'])
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .collect()
}

/// The first free 10.66.x.0/24 that no other server uses.
pub fn free_net(taken: &[String]) -> String {
    let used: Vec<u32> = taken
        .iter()
        .filter_map(|t| parse_net(t))
        .map(|n| n.0)
        .collect();
    for x in 1..=254u32 {
        let net = u32::from(Ipv4Addr::new(10, 66, x as u8, 0));
        if !used.iter().any(|u| *u >> 8 == net >> 8) {
            return format!("10.66.{x}.0/24");
        }
    }
    "10.67.0.0/24".into()
}

// Keys

fn random(len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    getrandom::fill(&mut b).expect("no randomness");
    b
}

/// A WireGuard private key, clamped as WireGuard does.
pub fn wg_private() -> String {
    let secret = x25519_dalek::StaticSecret::from(<[u8; 32]>::try_from(random(32)).unwrap());
    STANDARD.encode(secret.to_bytes())
}

pub fn wg_public(private: &str) -> Option<String> {
    let b: [u8; 32] = STANDARD.decode(private.trim()).ok()?.try_into().ok()?;
    let secret = x25519_dalek::StaticSecret::from(b);
    Some(STANDARD.encode(x25519_dalek::PublicKey::from(&secret).as_bytes()))
}

/// A preshared key for one person, made from the server's key and theirs, so
/// it needs no place of its own.
fn wg_preshared(server: &str, person: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(b"leonida-wireguard-psk");
    h.update(server.as_bytes());
    h.update(person.as_bytes());
    STANDARD.encode(h.finalize())
}

/// A new secret for a person: a WireGuard key, or an OpenVPN password.
pub fn new_secret(kind: &str) -> String {
    if kind == "wireguard" {
        wg_private()
    } else {
        hex::encode(random(12))
    }
}

/// OpenVPN's static key for tls-crypt and tls-auth, as `openvpn --genkey`
/// writes it.
fn ovpn_static_key() -> String {
    let hex = hex::encode(random(256));
    let mut out = String::from("-----BEGIN OpenVPN Static key V1-----\n");
    for line in hex.as_bytes().chunks(32) {
        out.push_str(std::str::from_utf8(line).unwrap());
        out.push('\n');
    }
    out.push_str("-----END OpenVPN Static key V1-----");
    out
}

/// A certificate authority and a server certificate it signed, good for
/// twenty years.
fn ovpn_certs() -> std::result::Result<(String, String, String), String> {
    use rcgen::{
        BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
        KeyUsagePurpose,
    };
    let e = |e: rcgen::Error| e.to_string();
    let years = |p: &mut CertificateParams| {
        let now = time::OffsetDateTime::now_utc();
        p.not_before = now - time::Duration::days(1);
        p.not_after = now + time::Duration::days(365 * 20);
    };
    let ca_key = KeyPair::generate().map_err(e)?;
    let mut ca = CertificateParams::new(Vec::<String>::new()).map_err(e)?;
    ca.distinguished_name
        .push(DnType::CommonName, "Leonida Panel CA");
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    years(&mut ca);
    let ca_cert = ca.self_signed(&ca_key).map_err(e)?;
    let issuer = rcgen::Issuer::new(ca, ca_key);

    let key = KeyPair::generate().map_err(e)?;
    let mut server = CertificateParams::new(Vec::<String>::new()).map_err(e)?;
    server
        .distinguished_name
        .push(DnType::CommonName, "Leonida Panel");
    server.key_usages = vec![
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyAgreement,
    ];
    server.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    years(&mut server);
    let cert = server.signed_by(&key, &issuer).map_err(e)?;
    Ok((ca_cert.pem(), cert.pem(), key.serialize_pem()))
}

/// The keys a new server needs.
pub fn new_secrets(kind: &str) -> std::result::Result<Secrets, String> {
    if kind == "wireguard" {
        return Ok(Secrets {
            private_key: wg_private(),
            ..Default::default()
        });
    }
    let (ca, cert, key) = ovpn_certs()?;
    Ok(Secrets {
        ca,
        cert,
        key,
        tls_key: ovpn_static_key(),
        ..Default::default()
    })
}

// Configs

/// The interface or device a server uses on this machine.
pub fn device(t: &Tunnel) -> String {
    if t.kind == "wireguard" {
        format!("lwg{}", t.id)
    } else {
        format!("lovpn{}", t.id)
    }
}

/// Where people connect: the host settings, or this machine.
fn endpoint(t: &Tunnel, host: &str) -> (String, u16) {
    let h = t.spec.link_address.trim();
    let host = if h.is_empty() { host } else { h };
    // An IPv6 address goes in brackets.
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    (host, t.spec.link_port.unwrap_or(t.port))
}

fn allowed_ips(spec: &Spec, net: u32, len: u8) -> String {
    if spec.full_tunnel {
        return "0.0.0.0/0, ::/0".into();
    }
    let mut out = vec![format!("{}/{len}", Ipv4Addr::from(net))];
    out.extend(list(&spec.routes));
    out.join(", ")
}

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

/// A person's WireGuard link, which Leonida and V2Ray apps both take.
pub fn wg_link(t: &Tunnel, peer: &Peer, host: &str, name: &str) -> String {
    let (net, len) = parse_net(&t.spec.address).unwrap_or((0, 24));
    let (h, port) = endpoint(t, host);
    let public = wg_public(&t.secrets.private_key).unwrap_or_default();
    let mut q = vec![
        format!("publickey={}", encode(&public)),
        format!(
            "address={}",
            encode(&format!("{}/32", address_of(net, peer.n)))
        ),
    ];
    if t.spec.preshared {
        q.push(format!(
            "presharedkey={}",
            encode(&wg_preshared(&t.secrets.private_key, &peer.secret))
        ));
    }
    let dns = list(&t.spec.dns).join(",");
    if !dns.is_empty() {
        q.push(format!("dns={}", encode(&dns)));
    }
    if let Some(m) = t.spec.mtu {
        q.push(format!("mtu={m}"));
    }
    if let Some(k) = t.spec.keepalive.filter(|k| *k > 0) {
        q.push(format!("keepalive={k}"));
    }
    if !t.spec.full_tunnel {
        q.push(format!(
            "allowedips={}",
            encode(&allowed_ips(&t.spec, net, len).replace(' ', ""))
        ));
    }
    format!(
        "wireguard://{}@{h}:{port}?{}#{}",
        encode(&peer.secret),
        q.join("&"),
        encode(name)
    )
}

/// The WireGuard server's config for `wg syncconf`, with only the people who
/// may use it now.
fn wg_server_conf(t: &Tunnel, peers: &[Peer]) -> String {
    let (net, _) = parse_net(&t.spec.address).unwrap_or((0, 24));
    let mut out = format!(
        "[Interface]\nPrivateKey = {}\nListenPort = {}\n",
        t.secrets.private_key, t.port
    );
    for p in peers {
        let Some(public) = wg_public(&p.secret) else {
            continue;
        };
        out.push_str(&format!(
            "\n[Peer]\nPublicKey = {public}\nAllowedIPs = {}/32\n",
            address_of(net, p.n)
        ));
        if t.spec.preshared {
            out.push_str(&format!(
                "PresharedKey = {}\n",
                wg_preshared(&t.secrets.private_key, &p.secret)
            ));
        }
    }
    out
}

fn inline(tag: &str, body: &str) -> String {
    format!("<{tag}>\n{}\n</{tag}>\n", body.trim())
}

/// Lines in the extra boxes that would run programs or change how the panel
/// talks to OpenVPN, which the panel can't allow.
const BLOCKED: [&str; 22] = [
    "up",
    "down",
    "script-security",
    "plugin",
    "client-connect",
    "client-disconnect",
    "learn-address",
    "auth-user-pass-verify",
    "tls-verify",
    "ipchange",
    "route-up",
    "route-pre-down",
    "management",
    "management-client-auth",
    "management-hold",
    "iproute",
    "config",
    "daemon",
    "dev",
    "writepid",
    "log",
    "log-append",
];

fn check_extra(text: &str) -> std::result::Result<(), String> {
    for line in text.lines() {
        let word = line
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_start_matches("--")
            .to_ascii_lowercase();
        if line.trim_start().starts_with('<') {
            return Err("Inline blocks like <ca> can't go in the extra lines".into());
        }
        if BLOCKED.contains(&word.as_str()) {
            return Err(format!(
                "\"{word}\" can't go in the extra lines: the panel sets it, or it would run programs"
            ));
        }
    }
    Ok(())
}

/// OpenVPN's server config. People sign in through the management socket.
fn ovpn_server_conf(t: &Tunnel, socket: &str, ip: &str) -> String {
    let s = &t.spec;
    let (net, len) = parse_net(&s.address).unwrap_or((0, 24));
    let tcp = s.proto == "tcp";
    let mut c = vec![
        format!("port {}", t.port),
        format!("proto {}", if tcp { "tcp-server" } else { "udp" }),
        format!("dev {}", device(t)),
        "dev-type tun".into(),
        "topology subnet".into(),
        format!("server {} {}", Ipv4Addr::from(net), mask_of(len)),
        "dh none".into(),
        "verify-client-cert none".into(),
        "username-as-common-name".into(),
        format!("management {socket} unix"),
        "management-client-auth".into(),
        format!("data-ciphers {}", s.ciphers),
        format!("auth {}", s.auth),
        format!("tls-version-min {}", s.tls_min),
        "persist-key".into(),
        "persist-tun".into(),
        format!("iproute {ip}"),
        "verb 3".into(),
    ];
    if let Some(k) = s.keepalive.filter(|k| *k > 0) {
        c.push(format!("keepalive {k} {}", k as u32 * 6));
    }
    if s.full_tunnel {
        c.push("push \"redirect-gateway def1 bypass-dhcp\"".into());
    } else {
        for r in list(&s.routes) {
            if let Some((n, l)) = parse_any_net(&r) {
                c.push(format!(
                    "push \"route {} {}\"",
                    Ipv4Addr::from(n),
                    mask_of(l)
                ));
            }
        }
    }
    for d in list(&s.dns) {
        c.push(format!("push \"dhcp-option DNS {d}\""));
    }
    if let Some(m) = s.mtu {
        c.push(format!("tun-mtu {m}"));
    }
    if let Some(m) = s.mssfix {
        c.push(format!("mssfix {m}"));
    }
    if let Some(m) = s.max_clients {
        c.push(format!("max-clients {m}"));
    }
    if s.many_devices {
        c.push("duplicate-cn".into());
    }
    if s.client_to_client {
        c.push("client-to-client".into());
    }
    if !tcp {
        c.push("explicit-exit-notify 1".into());
    }
    let mut out = c.join("\n");
    out.push('\n');
    if !s.server_extra.trim().is_empty() {
        out.push_str(s.server_extra.trim());
        out.push('\n');
    }
    out.push_str(&inline("ca", &t.secrets.ca));
    out.push_str(&inline("cert", &t.secrets.cert));
    out.push_str(&inline("key", &t.secrets.key));
    match s.tls.as_str() {
        "tls-crypt" => out.push_str(&inline("tls-crypt", &t.secrets.tls_key)),
        "tls-auth" => {
            out.push_str("key-direction 0\n");
            out.push_str(&inline("tls-auth", &t.secrets.tls_key));
        }
        _ => {}
    }
    out
}

/// A network with any prefix length, for routes.
fn parse_any_net(s: &str) -> Option<(u32, u8)> {
    let (ip, len) = s.trim().split_once('/').unwrap_or((s.trim(), "32"));
    let ip: Ipv4Addr = ip.parse().ok()?;
    let len: u8 = len.parse().ok().filter(|l| *l <= 32)?;
    let mask = if len == 0 { 0 } else { u32::MAX << (32 - len) };
    Some((u32::from(ip) & mask, len))
}

/// The profile everyone gets for an OpenVPN server. Their login comes with
/// it from the panel, so it's the same for all.
pub fn ovpn_profile(t: &Tunnel, host: &str) -> String {
    let s = &t.spec;
    let (h, port) = endpoint(t, host);
    let tcp = s.proto == "tcp";
    let mut c = vec![
        "client".to_string(),
        "dev tun".into(),
        format!("proto {}", if tcp { "tcp-client" } else { "udp" }),
        format!(
            "remote {} {port}",
            h.trim_start_matches('[').trim_end_matches(']')
        ),
        "resolv-retry infinite".into(),
        "nobind".into(),
        "persist-key".into(),
        "persist-tun".into(),
        "remote-cert-tls server".into(),
        format!("data-ciphers {}", s.ciphers),
        format!("auth {}", s.auth),
        format!("tls-version-min {}", s.tls_min),
        "auth-user-pass".into(),
        "auth-nocache".into(),
        "verb 3".into(),
    ];
    if let Some(m) = s.mtu {
        c.push(format!("tun-mtu {m}"));
    }
    if let Some(m) = s.mssfix {
        c.push(format!("mssfix {m}"));
    }
    let mut out = c.join("\n");
    out.push('\n');
    if !s.client_extra.trim().is_empty() {
        out.push_str(s.client_extra.trim());
        out.push('\n');
    }
    out.push_str(&inline("ca", &t.secrets.ca));
    match s.tls.as_str() {
        "tls-crypt" => out.push_str(&inline("tls-crypt", &t.secrets.tls_key)),
        "tls-auth" => {
            out.push_str("key-direction 1\n");
            out.push_str(&inline("tls-auth", &t.secrets.tls_key));
        }
        _ => {}
    }
    out
}

/// What a server's row on the Servers page holds: a profile or link with no
/// one's secrets, which people's own replace.
pub fn template(t: &Tunnel, host: &str, name: &str) -> String {
    if t.kind == "wireguard" {
        let placeholder = Peer {
            n: 1,
            secret: STANDARD.encode([0u8; 32]),
        };
        wg_link(t, &placeholder, host, name)
    } else {
        ovpn_profile(t, host)
    }
}

/// A person's config for a server, and the login Leonida signs in with.
pub fn for_person(
    t: &Tunnel,
    peer: &Peer,
    username: &str,
    host: &str,
    name: &str,
) -> (String, Option<(String, String)>) {
    if t.kind == "wireguard" {
        (wg_link(t, peer, host, name), None)
    } else {
        (
            ovpn_profile(t, host),
            Some((username.to_string(), peer.secret.clone())),
        )
    }
}

// Checking what the owner sends

fn bad(text: &str) -> Error {
    fail(StatusCode::BAD_REQUEST, text)
}

/// Fills in what's empty and checks the rest.
fn prepare(kind: &str, mut s: Spec, taken: &[String]) -> Result<Spec> {
    let d = Spec::default();
    s.address = s.address.trim().to_string();
    if s.address.is_empty() {
        s.address = free_net(taken);
    }
    let Some((net, len)) = parse_net(&s.address) else {
        return Err(bad(
            "Write the network like 10.66.1.0/24, with a size from /16 to /29",
        ));
    };
    s.address = format!("{}/{len}", Ipv4Addr::from(net));
    if taken.iter().filter_map(|t| parse_net(t)).any(|(n, l)| {
        let m = u32::MAX << (32 - l.min(len));
        n & m == net & m
    }) {
        return Err(bad("Another server uses that network. Pick another"));
    }
    for d in list(&s.dns) {
        if d.parse::<std::net::IpAddr>().is_err() {
            return Err(bad("Name servers are IP addresses, like 1.1.1.1"));
        }
    }
    if !s.full_tunnel {
        if list(&s.routes).is_empty() {
            return Err(bad(
                "List the networks that go through it, or send all traffic through it",
            ));
        }
        for r in list(&s.routes) {
            if parse_any_net(&r).is_none() {
                return Err(bad("Write each route like 192.168.1.0/24"));
            }
        }
    }
    if s.mtu.is_some_and(|m| !(576..=9000).contains(&m)) {
        return Err(bad("The MTU goes from 576 to 9000"));
    }
    if s.keepalive.is_some_and(|k| k > 3600) {
        return Err(bad("Keepalive is at most an hour, 3600 seconds"));
    }
    let h = s.link_address.trim();
    if !h.is_empty()
        && !h
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c))
    {
        return Err(bad("Write the address as a domain or an IP"));
    }
    s.link_address = h.to_string();
    if kind == "openvpn" {
        if s.proto != "tcp" {
            s.proto = "udp".into();
        }
        let ciphers: Vec<String> = s
            .ciphers
            .split([':', ',', ' '])
            .map(|c| c.trim().to_ascii_uppercase())
            .filter(|c| !c.is_empty())
            .collect();
        if ciphers.is_empty() {
            s.ciphers = d.ciphers;
        } else if let Some(c) = ciphers.iter().find(|c| !OVPN_CIPHERS.contains(&c.as_str())) {
            return Err(bad(&format!("OpenVPN doesn't know the cipher {c}")));
        } else {
            s.ciphers = ciphers.join(":");
        }
        if !OVPN_AUTHS.contains(&s.auth.as_str()) {
            s.auth = d.auth;
        }
        if !OVPN_TLS.contains(&s.tls.as_str()) {
            s.tls = d.tls;
        }
        if s.tls_min != "1.3" {
            s.tls_min = "1.2".into();
        }
        if s.mssfix.is_some_and(|m| !(576..=9000).contains(&m)) {
            return Err(bad("mssfix goes from 576 to 9000"));
        }
        check_extra(&s.server_extra).map_err(|e| bad(&e))?;
        check_extra(&s.client_extra).map_err(|e| bad(&e))?;
        if s.server_extra.len() > 8192 || s.client_extra.len() > 8192 {
            return Err(bad("The extra lines are too long"));
        }
    } else {
        s.proto = String::new();
        s.server_extra = String::new();
        s.client_extra = String::new();
    }
    let _ = room(len);
    Ok(s)
}

#[derive(Deserialize)]
pub struct Input {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    name: String,
    port: u16,
    #[serde(default)]
    spec: Spec,
}

fn panel_port() -> u16 {
    std::env::var("PANEL_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080)
}

/// A port no other server here uses for the same kind of traffic.
fn check_port(app: &crate::App, port: u16, kind: &str, tcp: bool, own: Option<i64>) -> Result<()> {
    if port == 0 {
        return Err(bad("Pick a port from 1 to 65535"));
    }
    if tcp && port == panel_port() {
        return Err(bad("The panel itself uses that port"));
    }
    let db = app.db.lock().unwrap();
    for t in db.tunnels()? {
        let t_tcp = t.kind == "openvpn" && t.spec.proto == "tcp";
        if Some(t.id) != own && t.port == port && t_tcp == tcp {
            return Err(bad("Another server here uses that port"));
        }
    }
    let _ = kind;
    for i in db.own_inbounds()? {
        // xray's inbounds use TCP, and Hysteria 2 and mKCP use UDP.
        let udp = i.spec.protocol == "hysteria2" || i.spec.transport == "kcp";
        if i.port == port && udp != tcp {
            return Err(bad("An inbound on the Xray page uses that port"));
        }
    }
    Ok(())
}

// The page's requests

/// What a server looks like on the page: no secrets.
fn shown(t: &Tunnel, name: Option<&String>, people: usize, status: Option<&Status>) -> Value {
    json!({
        "id": t.id,
        "server_id": t.server_id,
        "kind": t.kind,
        "port": t.port,
        "name": name,
        "spec": t.spec,
        "people": people,
        "running": status.is_some_and(|s| s.running),
        "error": status.and_then(|s| s.error.clone()),
        "public_key": (t.kind == "wireguard").then(|| wg_public(&t.secrets.private_key)),
    })
}

pub async fn get(State(app): State<Shared>, _: Owner) -> Result<Json<Value>> {
    let (tunnels, names, host, people) = {
        let db = app.db.lock().unwrap();
        let tunnels = db.tunnels()?;
        let mut people = HashMap::new();
        for t in &tunnels {
            people.insert(t.id, db.people_on(t.server_id)?.len());
        }
        (tunnels, db.server_names()?, db.settings().host(), people)
    };
    let status = app.tunnels.status.lock().unwrap().clone();
    let shown: Vec<Value> = tunnels
        .iter()
        .map(|t| {
            shown(
                t,
                names.get(&t.server_id),
                people.get(&t.id).copied().unwrap_or(0),
                status.get(&t.id),
            )
        })
        .collect();
    Ok(Json(json!({
        "host": host,
        "rights": rights(),
        "options": {
            "kinds": KINDS, "ciphers": OVPN_CIPHERS, "auths": OVPN_AUTHS, "tls": OVPN_TLS,
            "defaults": Spec::default(),
        },
        "tunnels": shown,
    })))
}

fn check_name(name: &str, kind: &str, port: u16) -> Result<String> {
    let name = if name.trim().is_empty() {
        format!(
            "{} {port}",
            if kind == "wireguard" {
                "WireGuard"
            } else {
                "OpenVPN"
            }
        )
    } else {
        name.trim().to_string()
    };
    if !valid_name(&name) {
        return Err(bad("Give the server a shorter name"));
    }
    Ok(name)
}

pub async fn add(State(app): State<Shared>, _: Owner, Json(x): Json<Input>) -> Result<Json<Value>> {
    if !KINDS.contains(&x.kind.as_str()) {
        return Err(bad("Pick WireGuard or OpenVPN"));
    }
    let server = create(&app, &x.kind, &x.name, x.port, x.spec)?;
    Ok(Json(json!({ "id": server })))
}

/// Whether this machine can run WireGuard for people right now.
pub fn ready() -> bool {
    let r = rights();
    ["linux", "net_admin", "tun", "forward"]
        .iter()
        .all(|k| r[*k] == json!(true))
}

/// Makes a server of the panel's own, giving its id.
pub fn create(app: &crate::App, kind: &str, name: &str, port: u16, spec: Spec) -> Result<i64> {
    let host = app.db.lock().unwrap().settings().host();
    if host.is_empty() {
        return Err(bad("Save the server address on this page first"));
    }
    let taken: Vec<String> = app
        .db
        .lock()
        .unwrap()
        .tunnels()?
        .into_iter()
        .map(|t| t.spec.address)
        .collect();
    let spec = prepare(kind, spec, &taken)?;
    let name = check_name(name, kind, port)?;
    check_port(
        app,
        port,
        kind,
        kind == "openvpn" && spec.proto == "tcp",
        None,
    )?;
    let secrets = new_secrets(kind).map_err(|e| bad(&format!("Couldn't make its keys: {e}")))?;
    let server = app
        .db
        .lock()
        .unwrap()
        .add_tunnel(&name, kind, port, &spec, &secrets)?;
    sync_templates(app)?;
    app.tunnels.wake.notify_one();
    app.changed();
    Ok(server)
}

/// Changes a server. People keep their keys and logins.
pub async fn update(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
    Json(x): Json<Input>,
) -> Result<Json<Value>> {
    let (old, taken) = {
        let db = app.db.lock().unwrap();
        let all = db.tunnels()?;
        let taken = all
            .iter()
            .filter(|t| t.id != id)
            .map(|t| t.spec.address.clone())
            .collect::<Vec<_>>();
        let old = all
            .into_iter()
            .find(|t| t.id == id)
            .ok_or_else(|| fail(StatusCode::NOT_FOUND, "That server is gone"))?;
        (old, taken)
    };
    let spec = prepare(&old.kind, x.spec, &taken)?;
    // A smaller network may leave out people who already have addresses.
    if let Some((_, len)) = parse_net(&spec.address) {
        let most = app.db.lock().unwrap().highest_peer(id)?;
        if most > room(len) {
            return Err(bad(
                "That network is too small for everyone who has this server",
            ));
        }
    }
    let name = check_name(&x.name, &old.kind, x.port)?;
    check_port(
        &app,
        x.port,
        &old.kind,
        old.kind == "openvpn" && spec.proto == "tcp",
        Some(id),
    )?;
    app.db
        .lock()
        .unwrap()
        .update_tunnel(id, &name, x.port, &spec)?;
    sync_templates(&app)?;
    app.tunnels.wake.notify_one();
    app.changed();
    Ok(Json(json!({})))
}

pub async fn remove(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    let server = app
        .db
        .lock()
        .unwrap()
        .tunnels()?
        .into_iter()
        .find(|t| t.id == id)
        .map(|t| t.server_id)
        .ok_or_else(|| fail(StatusCode::NOT_FOUND, "That server is gone"))?;
    app.db.lock().unwrap().remove_server(server)?;
    app.tunnels.wake.notify_one();
    app.changed();
    Ok(Json(json!({})))
}

/// The end of one OpenVPN server's log, newest last.
pub async fn logs(State(app): State<Shared>, _: Owner, Path(id): Path<i64>) -> Result<Json<Value>> {
    let t = app
        .db
        .lock()
        .unwrap()
        .tunnels()?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or_else(|| fail(StatusCode::NOT_FOUND, "That server is gone"))?;
    let text = tokio::fs::read(dir().join(format!("{}.log", device(&t))))
        .await
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = &lines[lines.len().saturating_sub(500)..];
    Ok(Json(json!({ "lines": tail })))
}

/// Writes each server's profile or link into its row on the Servers page,
/// with its name and the address people reach it at.
pub fn sync_templates(app: &crate::App) -> std::result::Result<(), Error> {
    let db = app.db.lock().unwrap();
    let host = db.settings().host();
    let names = db.server_names()?;
    for t in db.tunnels()? {
        let name = names.get(&t.server_id).cloned().unwrap_or_default();
        db.set_tunnel_server(t.server_id, &template(&t, &host, &name))?;
    }
    Ok(())
}

// Running them

fn dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("PANEL_DATA").unwrap_or_else(|_| "data".into()))
        .join("tunnels")
}

/// How one server is doing, for the page.
#[derive(Clone, Default)]
pub struct Status {
    pub running: bool,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct TunnelState {
    pub wake: Notify,
    pub status: Mutex<HashMap<i64, Status>>,
}

/// What the machine lets the panel do, for the page: managing the network,
/// the tunnel device, and passing traffic on.
pub fn rights() -> Value {
    let linux = cfg!(target_os = "linux");
    // NET_ADMIN is bit 12 of the bounding set.
    let net_admin = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            let line = s.lines().find(|l| l.starts_with("CapBnd:"))?.to_string();
            u64::from_str_radix(line.split_whitespace().nth(1)?, 16).ok()
        })
        .is_some_and(|caps| caps & (1 << 12) != 0);
    let tun = std::path::Path::new("/dev/net/tun").exists();
    let forward =
        std::fs::read_to_string("/proc/sys/net/ipv4/ip_forward").is_ok_and(|v| v.trim() == "1");
    json!({ "linux": linux, "net_admin": net_admin, "tun": tun, "forward": forward })
}

#[cfg(unix)]
pub use running::run;

#[cfg(not(unix))]
pub async fn run(app: Shared) {
    loop {
        {
            let db = app.db.lock().unwrap();
            let mut s = app.tunnels.status.lock().unwrap();
            for t in db.tunnels().unwrap_or_default() {
                s.insert(
                    t.id,
                    Status {
                        running: false,
                        error: Some("Runs only on Linux".into()),
                    },
                );
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
            _ = app.tunnels.wake.notified() => {}
        }
    }
}

#[cfg(unix)]
mod running {
    use super::*;
    use std::collections::HashSet;
    use std::path::PathBuf;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::process::{Child, Command};
    use tokio::sync::mpsc;

    /// A program the panel uses: PANEL_NET_TOOLS's copy, which may manage the
    /// network, or the one on PATH.
    fn tool(name: &str) -> PathBuf {
        let dir =
            std::env::var("PANEL_NET_TOOLS").unwrap_or_else(|_| "/usr/libexec/leonida".into());
        let own = PathBuf::from(dir).join(name);
        if own.exists() {
            return own;
        }
        PathBuf::from(name)
    }

    /// Runs a program, giving what it printed when it fails.
    async fn sh(program: &str, args: &[&str]) -> std::result::Result<String, String> {
        let out = Command::new(tool(program))
            .args(args)
            .output()
            .await
            .map_err(|e| format!("{program} didn't run: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            let said = String::from_utf8_lossy(&out.stderr);
            let said = said
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("");
            Err(plain(program, said))
        }
    }

    /// What a failure means for the owner.
    fn plain(program: &str, said: &str) -> String {
        let lower = said.to_ascii_lowercase();
        if lower.contains("operation not permitted") || lower.contains("permission denied") {
            "The panel isn't allowed to manage the network. Add the lines on this page to docker-compose.yml".into()
        } else {
            format!("{program}: {}", said.trim())
        }
    }

    /// iptables, through xtables' one program when the image has it.
    async fn iptables(args: &[&str]) -> std::result::Result<String, String> {
        let multi = tool("xtables-nft-multi");
        if multi.is_absolute() {
            let mut all = vec!["iptables"];
            all.extend_from_slice(args);
            sh("xtables-nft-multi", &all).await
        } else {
            sh("iptables", args).await
        }
    }

    /// Adds an iptables rule once.
    async fn rule(table: &str, chain: &str, spec: &[&str]) -> std::result::Result<(), String> {
        let mut check = vec!["-t", table, "-C", chain];
        check.extend_from_slice(spec);
        if iptables(&check).await.is_ok() {
            return Ok(());
        }
        let mut add = vec!["-t", table, "-A", chain];
        add.extend_from_slice(spec);
        iptables(&add).await.map(drop)
    }

    async fn drop_rule(table: &str, chain: &str, spec: &[&str]) {
        let mut del = vec!["-t", table, "-D", chain];
        del.extend_from_slice(spec);
        while iptables(&del).await.is_ok() {}
    }

    /// Traffic from a server's network goes out to the internet as this
    /// machine, and its people reach each other only when allowed.
    async fn nat(t: &Tunnel) -> std::result::Result<(), String> {
        let net = t.spec.address.clone();
        let dev = device(t);
        rule(
            "nat",
            "POSTROUTING",
            &["-s", &net, "!", "-d", &net, "-j", "MASQUERADE"],
        )
        .await?;
        rule("filter", "FORWARD", &["-i", &dev, "-j", "ACCEPT"]).await?;
        rule(
            "filter",
            "FORWARD",
            &[
                "-o",
                &dev,
                "-m",
                "state",
                "--state",
                "RELATED,ESTABLISHED",
                "-j",
                "ACCEPT",
            ],
        )
        .await?;
        let between = ["-i", dev.as_str(), "-o", dev.as_str(), "-j", "DROP"];
        if t.spec.client_to_client || t.kind == "openvpn" {
            // OpenVPN keeps people apart itself, unless client-to-client.
            drop_rule("filter", "FORWARD", &between).await;
        } else {
            let mut first = vec!["-t", "filter", "-C", "FORWARD"];
            first.extend_from_slice(&between);
            if iptables(&first).await.is_err() {
                let mut ins = vec!["-t", "filter", "-I", "FORWARD", "1"];
                ins.extend_from_slice(&between);
                iptables(&ins).await?;
            }
        }
        Ok(())
    }

    async fn unnat(net: &str, dev: &str) {
        drop_rule(
            "nat",
            "POSTROUTING",
            &["-s", net, "!", "-d", net, "-j", "MASQUERADE"],
        )
        .await;
        drop_rule("filter", "FORWARD", &["-i", dev, "-j", "ACCEPT"]).await;
        drop_rule(
            "filter",
            "FORWARD",
            &[
                "-o",
                dev,
                "-m",
                "state",
                "--state",
                "RELATED,ESTABLISHED",
                "-j",
                "ACCEPT",
            ],
        )
        .await;
        drop_rule("filter", "FORWARD", &["-i", dev, "-o", dev, "-j", "DROP"]).await;
    }

    /// The interfaces on this machine whose names the panel gives.
    async fn our_links() -> Vec<String> {
        let Ok(out) = sh("ip", &["-o", "link", "show"]).await else {
            return Vec::new();
        };
        out.lines()
            .filter_map(|l| l.split(':').nth(1))
            .map(|n| n.trim().split('@').next().unwrap_or("").to_string())
            .filter(|n| n.starts_with("lwg") || n.starts_with("lovpn"))
            .collect()
    }

    // WireGuard

    struct Wg {
        /// What the interface was last set to, to skip doing it again.
        conf: String,
        address: String,
        mtu: Option<u16>,
        /// The last counters read for each public key.
        seen: HashMap<String, u64>,
        /// wireguard-go, when the kernel has no WireGuard.
        userspace: Option<Child>,
    }

    async fn wg_up(t: &Tunnel, state: &mut Option<Wg>) -> std::result::Result<(), String> {
        let dev = device(t);
        if state.is_none() {
            let _ = sh("ip", &["link", "del", &dev]).await;
            let mut userspace = None;
            if let Err(kernel) = sh("ip", &["link", "add", "dev", &dev, "type", "wireguard"]).await
            {
                if kernel.contains("isn't allowed") {
                    return Err(kernel);
                }
                // No WireGuard in the kernel: wireguard-go makes it instead.
                let child = Command::new(tool("wireguard-go"))
                    .arg("-f")
                    .arg(&dev)
                    .env("WG_PROCESS_FOREGROUND", "1")
                    .kill_on_drop(true)
                    .spawn()
                    .map_err(|_| {
                        "This machine's kernel has no WireGuard, and wireguard-go isn't installed"
                            .to_string()
                    })?;
                userspace = Some(child);
                for _ in 0..20 {
                    if sh("ip", &["link", "show", &dev]).await.is_ok() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            }
            *state = Some(Wg {
                conf: String::new(),
                address: String::new(),
                mtu: None,
                seen: HashMap::new(),
                userspace,
            });
        }
        let s = state.as_mut().unwrap();
        let (net, len) = parse_net(&t.spec.address).ok_or("Its network is wrong")?;
        let address = format!("{}/{len}", server_address(net));
        if s.address != address {
            sh("ip", &["address", "flush", "dev", &dev]).await?;
            sh("ip", &["address", "add", &address, "dev", &dev]).await?;
            s.address = address;
        }
        if s.mtu != t.spec.mtu {
            let mtu = t.spec.mtu.unwrap_or(1420).to_string();
            sh("ip", &["link", "set", "mtu", &mtu, "dev", &dev]).await?;
            s.mtu = t.spec.mtu;
        }
        sh("ip", &["link", "set", "up", "dev", &dev]).await?;
        Ok(())
    }

    async fn wg_sync(t: &Tunnel, peers: &[Peer], s: &mut Wg) -> std::result::Result<(), String> {
        let conf = wg_server_conf(t, peers);
        if s.conf != conf {
            std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
            let file = dir().join(format!("{}.conf", device(t)));
            write_private(&file, &conf)?;
            sh("wg", &["syncconf", &device(t), &file.to_string_lossy()]).await?;
            s.conf = conf;
        }
        Ok(())
    }

    /// Data each public key used since the last read.
    async fn wg_usage(t: &Tunnel, s: &mut Wg) -> HashMap<String, i64> {
        let mut used = HashMap::new();
        let Ok(out) = sh("wg", &["show", &device(t), "transfer"]).await else {
            return used;
        };
        for line in out.lines() {
            let mut f = line.split_whitespace();
            let (Some(key), Some(rx), Some(tx)) = (f.next(), f.next(), f.next()) else {
                continue;
            };
            let total = rx.parse::<u64>().unwrap_or(0) + tx.parse::<u64>().unwrap_or(0);
            let last = s.seen.insert(key.to_string(), total).unwrap_or(0);
            // Counters start again when a peer is added back.
            let new = if total >= last { total - last } else { total };
            if new > 0 {
                used.insert(key.to_string(), new as i64);
            }
        }
        used
    }

    fn write_private(file: &std::path::Path, text: &str) -> std::result::Result<(), String> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(file)
            .map_err(|e| e.to_string())?;
        f.write_all(text.as_bytes()).map_err(|e| e.to_string())
    }

    // OpenVPN

    /// Commands for one OpenVPN's management socket.
    enum Say {
        /// Send these people (by username, lower case) off.
        Kick(HashSet<String>),
    }

    struct Ovpn {
        child: Child,
        conf: String,
        say: mpsc::UnboundedSender<Say>,
    }

    /// A person signed in to an OpenVPN server.
    struct Client {
        user: i64,
        username: String,
        bytes: u64,
    }

    async fn ovpn_start(app: &Shared, t: &Tunnel) -> std::result::Result<Ovpn, String> {
        let d = dir();
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let dev = device(t);
        let socket = d.join(format!("{dev}.sock"));
        let _ = std::fs::remove_file(&socket);
        let conf = ovpn_server_conf(t, &socket.to_string_lossy(), &tool("ip").to_string_lossy());
        let file = d.join(format!("{dev}.conf"));
        write_private(&file, &conf)?;
        let log = std::fs::File::create(d.join(format!("{dev}.log"))).map_err(|e| e.to_string())?;
        let err = log.try_clone().map_err(|e| e.to_string())?;
        let child = Command::new(tool("openvpn"))
            .arg("--config")
            .arg(&file)
            .current_dir(&d)
            .stdout(log)
            .stderr(err)
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| "OpenVPN isn't installed. The panel's Docker image has it".to_string())?;
        let (say, hear) = mpsc::unbounded_channel();
        tokio::spawn(manage(app.clone(), t.id, t.server_id, socket, hear));
        Ok(Ovpn { child, conf, say })
    }

    /// Talks to one OpenVPN: answers sign-ins, counts data and sends people
    /// off, until OpenVPN or the panel stops.
    async fn manage(
        app: Shared,
        tunnel: i64,
        server: i64,
        socket: PathBuf,
        mut hear: mpsc::UnboundedReceiver<Say>,
    ) {
        // OpenVPN makes its socket a moment after it starts.
        let mut stream = None;
        for _ in 0..40 {
            if let Ok(s) = tokio::net::UnixStream::connect(&socket).await {
                stream = Some(s);
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let Some(stream) = stream else {
            return;
        };
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let _ = write.write_all(b"bytecount 30\n").await;
        let mut clients: HashMap<String, Client> = HashMap::new();
        // The CLIENT event being read: its kind, id, key id and environment.
        let mut event: Option<(String, String, String, HashMap<String, String>)> = None;
        loop {
            tokio::select! {
                line = lines.next_line() => {
                    let Ok(Some(line)) = line else { return };
                    let line = line.trim_end().to_string();
                    if let Some(rest) = line.strip_prefix(">CLIENT:ENV,") {
                        if rest == "END" {
                            if let Some((kind, cid, kid, env)) = event.take() {
                                let reply = client_event(&app, tunnel, server, &kind, &cid, &kid, &env, &mut clients);
                                if let Some(r) = reply {
                                    let _ = write.write_all(r.as_bytes()).await;
                                }
                            }
                        } else if let Some((ev, (k, v))) = event.as_mut().zip(rest.split_once('=')) {
                            ev.3.insert(k.to_string(), v.to_string());
                        }
                    } else if let Some(rest) = line.strip_prefix(">CLIENT:") {
                        let mut f = rest.split(',');
                        let kind = f.next().unwrap_or("").to_string();
                        let cid = f.next().unwrap_or("").to_string();
                        let kid = f.next().unwrap_or("").to_string();
                        event = Some((kind, cid, kid, HashMap::new()));
                    } else if let Some(rest) = line.strip_prefix(">BYTECOUNT_CLI:") {
                        let f: Vec<&str> = rest.split(',').collect();
                        if let (Some(cid), Some(a), Some(b)) = (f.first(), f.get(1), f.get(2))
                            && let Some(c) = clients.get_mut(*cid)
                        {
                            let total = a.parse::<u64>().unwrap_or(0) + b.parse::<u64>().unwrap_or(0);
                            let new = total.saturating_sub(c.bytes);
                            c.bytes = total;
                            if new > 0 {
                                let _ = app.db.lock().unwrap().add_counted(&[(c.user, server, new as i64)]);
                            }
                        }
                    }
                }
                said = hear.recv() => {
                    let Some(Say::Kick(gone)) = said else { return };
                    for (cid, c) in &clients {
                        if gone.contains(&c.username) {
                            let _ = write.write_all(format!("client-kill {cid}\n").as_bytes()).await;
                        }
                    }
                }
            }
        }
    }

    /// Answers one CLIENT event, giving what to send back.
    #[allow(clippy::too_many_arguments)]
    fn client_event(
        app: &Shared,
        tunnel: i64,
        server: i64,
        kind: &str,
        cid: &str,
        kid: &str,
        env: &HashMap<String, String>,
        clients: &mut HashMap<String, Client>,
    ) -> Option<String> {
        match kind {
            "CONNECT" | "REAUTH" => {
                let username = env
                    .get("username")
                    .map(|u| u.to_lowercase())
                    .unwrap_or_default();
                let password = env.get("password").cloned().unwrap_or_default();
                let who = {
                    let db = app.db.lock().unwrap();
                    db.people_on(server)
                        .ok()
                        .and_then(|people| {
                            people
                                .into_iter()
                                .find(|(_, name)| name.to_lowercase() == username)
                        })
                        .and_then(|(user, name)| {
                            let peer = db.peer(tunnel, user, "openvpn").ok()?;
                            // Compared in full, so its timing says nothing.
                            let same = peer.secret.len() == password.len()
                                && peer
                                    .secret
                                    .bytes()
                                    .zip(password.bytes())
                                    .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                                    == 0;
                            same.then_some((user, name))
                        })
                };
                match who {
                    Some((user, name)) => {
                        clients.entry(cid.to_string()).or_insert(Client {
                            user,
                            username: name.to_lowercase(),
                            bytes: 0,
                        });
                        Some(format!("client-auth-nt {cid} {kid}\n"))
                    }
                    None => Some(format!(
                        "client-deny {cid} {kid} \"Wrong login, or this account can't use this server\"\n"
                    )),
                }
            }
            "DISCONNECT" => {
                if let Some(c) = clients.remove(cid) {
                    let total = env
                        .get("bytes_received")
                        .and_then(|b| b.parse::<u64>().ok())
                        .unwrap_or(0)
                        + env
                            .get("bytes_sent")
                            .and_then(|b| b.parse::<u64>().ok())
                            .unwrap_or(0);
                    let new = total.saturating_sub(c.bytes);
                    if new > 0 {
                        let _ = app
                            .db
                            .lock()
                            .unwrap()
                            .add_counted(&[(c.user, server, new as i64)]);
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// Keeps every server running as the database says, for as long as the
    /// panel runs.
    pub async fn run(app: Shared) {
        let mut wgs: HashMap<i64, Option<Wg>> = HashMap::new();
        let mut ovpns: HashMap<i64, Ovpn> = HashMap::new();
        // Where each server was set up, to clean up after it.
        let mut nets: HashMap<i64, (String, String)> = HashMap::new();
        let mut first = true;
        loop {
            let tunnels = app.db.lock().unwrap().tunnels().unwrap_or_default();
            let mut status: HashMap<i64, Status> = HashMap::new();
            let rights = rights();
            let allowed = rights["net_admin"] == true && rights["tun"] == true;
            if first {
                // What a panel that stopped without cleaning up left behind.
                for l in our_links().await {
                    let _ = sh("ip", &["link", "del", &l]).await;
                }
                first = false;
            }
            // Servers that are gone, or changed network or device.
            let gone: Vec<i64> = nets
                .keys()
                .copied()
                .filter(|id| {
                    !tunnels.iter().any(|t| {
                        t.id == *id && nets.get(id) == Some(&(t.spec.address.clone(), device(t)))
                    })
                })
                .collect();
            for id in gone {
                if let Some((net, dev)) = nets.remove(&id) {
                    unnat(&net, &dev).await;
                    if let Some(mut o) = ovpns.remove(&id) {
                        let _ = o.child.kill().await;
                    }
                    if let Some(Some(w)) = wgs.remove(&id)
                        && let Some(mut c) = w.userspace
                    {
                        let _ = c.kill().await;
                    }
                    let _ = sh("ip", &["link", "del", &dev]).await;
                }
            }
            for t in &tunnels {
                if !allowed {
                    status.insert(t.id, Status {
                        running: false,
                        error: Some("Needs the right to manage the network. Add the lines on this page to docker-compose.yml".into()),
                    });
                    continue;
                }
                let (people, peers) = {
                    let db = app.db.lock().unwrap();
                    let people = db.people_on(t.server_id).unwrap_or_default();
                    // Anyone whose address the network no longer has room for is left out.
                    let most = parse_net(&t.spec.address).map_or(0, |(_, l)| room(l));
                    let (people, peers): (Vec<(i64, String)>, Vec<Peer>) = people
                        .into_iter()
                        .filter_map(|(u, n)| Some(((u, n), db.peer(t.id, u, &t.kind).ok()?)))
                        .filter(|(_, p)| p.n <= most)
                        .unzip();
                    (people, peers)
                };
                let result = if t.kind == "wireguard" {
                    let state = wgs.entry(t.id).or_insert(None);
                    match wg_up(t, state).await {
                        Ok(()) => {
                            let s = state.as_mut().unwrap();
                            // Data first, so nothing used before someone is
                            // taken off is lost.
                            let used = wg_usage(t, s).await;
                            if !used.is_empty() {
                                let by_key: HashMap<String, i64> = people
                                    .iter()
                                    .zip(peers.iter())
                                    .filter_map(|((u, _), p)| Some((wg_public(&p.secret)?, *u)))
                                    .collect();
                                let counted: Vec<(i64, i64, i64)> = used
                                    .iter()
                                    .filter_map(|(k, b)| Some((*by_key.get(k)?, t.server_id, *b)))
                                    .collect();
                                let _ = app.db.lock().unwrap().add_counted(&counted);
                            }
                            wg_sync(t, &peers, s).await
                        }
                        Err(e) => {
                            *state = None;
                            Err(e)
                        }
                    }
                } else {
                    let conf_now = ovpn_server_conf(
                        t,
                        &dir().join(format!("{}.sock", device(t))).to_string_lossy(),
                        &tool("ip").to_string_lossy(),
                    );
                    let stale = match ovpns.get_mut(&t.id) {
                        Some(o) => o.conf != conf_now || matches!(o.child.try_wait(), Ok(Some(_))),
                        None => true,
                    };
                    if stale {
                        if let Some(mut o) = ovpns.remove(&t.id) {
                            let _ = o.child.kill().await;
                        }
                        match ovpn_start(&app, t).await {
                            Ok(o) => {
                                ovpns.insert(t.id, o);
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    } else {
                        // Anyone signed in who may not use it now is sent off.
                        let keep: HashSet<String> =
                            people.iter().map(|(_, n)| n.to_lowercase()).collect();
                        let all = app.db.lock().unwrap().usernames().unwrap_or_default();
                        let gone: HashSet<String> = all
                            .into_iter()
                            .map(|n| n.to_lowercase())
                            .filter(|n| !keep.contains(n))
                            .collect();
                        if let Some(o) = ovpns.get(&t.id) {
                            let _ = o.say.send(Say::Kick(gone));
                        }
                        Ok(())
                    }
                };
                let result = match result {
                    Ok(()) => nat(t).await,
                    Err(e) => Err(e),
                };
                nets.insert(t.id, (t.spec.address.clone(), device(t)));
                // OpenVPN that stopped by itself says why in its log.
                let result =
                    result.and_then(
                        |()| match ovpns.get_mut(&t.id).map(|o| o.child.try_wait()) {
                            Some(Ok(Some(_))) => Err(last_error(t)),
                            _ => Ok(()),
                        },
                    );
                status.insert(
                    t.id,
                    match result {
                        Ok(()) => Status {
                            running: true,
                            error: None,
                        },
                        Err(e) => Status {
                            running: false,
                            error: Some(e),
                        },
                    },
                );
            }
            *app.tunnels.status.lock().unwrap() = status;
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(30)) => {}
                _ = app.tunnels.wake.notified() => {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
                _ = app.wake.notified() => {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
            }
        }
    }

    /// The last error an OpenVPN wrote in its log.
    fn last_error(t: &Tunnel) -> String {
        let log =
            std::fs::read_to_string(dir().join(format!("{}.log", device(t)))).unwrap_or_default();
        let line = log
            .lines()
            .rev()
            .find(|l| {
                let l = l.to_ascii_lowercase();
                l.contains("error")
                    || l.contains("fatal")
                    || l.contains("cannot")
                    || l.contains("options")
            })
            .unwrap_or("it stopped");
        format!("OpenVPN stopped: {}", line.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wg(spec: Spec) -> Tunnel {
        Tunnel {
            id: 3,
            server_id: 9,
            kind: "wireguard".into(),
            port: 51820,
            spec,
            secrets: new_secrets("wireguard").unwrap(),
        }
    }

    #[test]
    fn networks() {
        assert_eq!(
            parse_net("10.66.1.7/24"),
            Some((u32::from(Ipv4Addr::new(10, 66, 1, 0)), 24))
        );
        assert_eq!(parse_net("10.66.1.0/8"), None);
        assert_eq!(room(24), 253);
        assert_eq!(
            address_of(u32::from(Ipv4Addr::new(10, 66, 1, 0)), 1),
            Ipv4Addr::new(10, 66, 1, 2)
        );
        assert_eq!(free_net(&["10.66.1.0/24".into()]), "10.66.2.0/24");
    }

    #[test]
    fn keys_pair_up() {
        let private = wg_private();
        let public = wg_public(&private).unwrap();
        assert_eq!(STANDARD.decode(&public).unwrap().len(), 32);
    }

    #[test]
    fn checks_and_fills_in() {
        let s = prepare("wireguard", Spec::default(), &[]).ok().unwrap();
        assert_eq!(s.address, "10.66.1.0/24");
        let taken = vec!["10.66.1.0/24".to_string()];
        let clash = Spec {
            address: "10.66.1.128/25".into(),
            ..Default::default()
        };
        assert!(prepare("wireguard", clash, &taken).is_err());
        let extra = Spec {
            server_extra: "up /bin/sh".into(),
            ..Default::default()
        };
        assert!(prepare("openvpn", extra, &[]).is_err());
        let ok = Spec {
            server_extra: "push \"block-outside-dns\"".into(),
            ..Default::default()
        };
        assert!(prepare("openvpn", ok, &[]).is_ok());
    }

    #[test]
    fn wireguard_links() {
        let spec = Spec {
            address: "10.66.4.0/24".into(),
            ..Default::default()
        };
        let t = wg(spec);
        let peer = Peer {
            n: 2,
            secret: wg_private(),
        };
        let link = wg_link(&t, &peer, "vpn.example.com", "Home");
        assert!(link.starts_with("wireguard://"));
        assert!(link.contains("@vpn.example.com:51820?"));
        assert!(link.contains("address=10.66.4.3%2F32"));
        assert!(link.contains("presharedkey="));
        assert!(link.ends_with("#Home"));
        let conf = wg_server_conf(&t, &[peer]);
        assert!(conf.contains("ListenPort = 51820"));
        assert!(conf.contains("AllowedIPs = 10.66.4.3/32"));
    }

    #[test]
    fn openvpn_configs() {
        let spec = Spec {
            address: "10.66.5.0/24".into(),
            proto: "tcp".into(),
            ..Default::default()
        };
        let t = Tunnel {
            id: 4,
            server_id: 10,
            kind: "openvpn".into(),
            port: 1194,
            spec,
            secrets: new_secrets("openvpn").unwrap(),
        };
        let server = ovpn_server_conf(&t, "/data/tunnels/lovpn4.sock", "/sbin/ip");
        assert!(server.contains("server 10.66.5.0 255.255.255.0"));
        assert!(server.contains("proto tcp-server"));
        assert!(server.contains("management /data/tunnels/lovpn4.sock unix"));
        assert!(server.contains("<tls-crypt>"));
        assert!(server.contains("BEGIN CERTIFICATE"));
        let profile = ovpn_profile(&t, "vpn.example.com");
        assert!(profile.contains("remote vpn.example.com 1194"));
        assert!(profile.contains("auth-user-pass"));
        assert!(!profile.contains("PRIVATE KEY"));
    }
}
