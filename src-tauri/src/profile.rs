//! VPN profile model and import helpers.
//!
//! Parsing pulls out what the UI and the latency check need (name,
//! protocol, host, port). The full config is kept as `raw` and handed to
//! the V2Ray / OpenVPN core when connecting.

use crate::{ways, whole};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    V2ray,
    Openvpn,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Sub-protocol, e.g. "vmess", "vless", "trojan", "ss" or "openvpn".
    pub protocol: String,
    pub host: Option<String>,
    pub port: Option<u16>,
    /// Set when the profile came from a subscription.
    #[serde(default)]
    pub subscription_id: Option<String>,
    pub raw: String,
    /// The server's id on a Leonida Panel, for reporting the data used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_server: Option<i64>,
    /// The panel lets Leonida download updates while connected through it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub panel_updates: bool,
    /// The icon the panel's owner chose: "flag:de" or a symbol's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_icon: Option<String>,
    /// The panel doesn't let paired devices or the network share it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub panel_no_share: bool,
    /// Goes through this paired device's connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_device: Option<String>,
    /// A panel's smart server: its flow, and the servers in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smart: Option<Box<crate::smart::Smart>>,
}

/// Decode base64 in any of the common alphabets, padded or not.
pub fn decode_b64(s: &str) -> Option<Vec<u8>> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD]
        .iter()
        .find_map(|e| e.decode(&s).ok())
}

fn split_host_port(s: &str) -> (Option<String>, Option<u16>) {
    let s = s.trim();
    // [ipv6]:port
    if let Some(rest) = s.strip_prefix('[')
        && let Some((h, p)) = rest.split_once("]:")
    {
        return (Some(h.to_string()), p.parse().ok());
    }
    match s.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() => (Some(h.to_string()), p.parse().ok()),
        _ if !s.is_empty() => (Some(s.to_string()), None),
        _ => (None, None),
    }
}

/// The name an OpenVPN profile gives itself, the way OpenVPN's own apps and
/// Access Server write it.
pub fn openvpn_name(text: &str) -> Option<String> {
    let clean = |s: &str| {
        let s = s.trim().trim_matches('"').trim();
        (!s.is_empty()).then(|| s.to_string())
    };
    let value = |key: &str| {
        text.lines().find_map(|l| {
            let l = l.trim().trim_start_matches(['#', ' ']);
            let l = l.strip_prefix("setenv").map_or(l, str::trim_start);
            let rest = l.strip_prefix(key)?;
            clean(rest.strip_prefix(['=', ' ', '\t'])?)
        })
    };
    value("FRIENDLY_NAME").or_else(|| value("OVPN_ACCESS_SERVER_FRIENDLY_NAME"))
}

/// Import a single profile from a V2Ray share link or `.ovpn` text.
pub fn parse(input: &str, id: String) -> Result<Profile, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Nothing to import".into());
    }

    // wg-quick files are kept as links.
    if crate::wireguard::is_conf(input) {
        let link = crate::wireguard::to_link(&crate::wireguard::from_conf(input)?);
        return parse(&link, id);
    }
    if crate::wireguard::is_link(input) {
        let wg = crate::wireguard::parse_link(input)?;
        return Ok(Profile {
            id,
            name: wg.name.clone().unwrap_or_else(|| wg.host.clone()),
            kind: Kind::V2ray,
            protocol: "wireguard".into(),
            host: Some(wg.host.clone()),
            port: Some(wg.port),
            subscription_id: None,
            raw: crate::wireguard::to_link(&wg),
            panel_server: None,
            panel_updates: false,
            panel_no_share: false,
            paired_device: None,
            smart: None,
            panel_icon: None,
        });
    }

    let plain = |protocol: &str, name: Option<String>, host: String, port: u16| Profile {
        id: id.clone(),
        name: name.unwrap_or_else(|| host.clone()),
        kind: Kind::V2ray,
        protocol: protocol.into(),
        host: Some(host),
        port: Some(port),
        subscription_id: None,
        raw: input.to_string(),
        panel_server: None,
        panel_updates: false,
        panel_no_share: false,
        paired_device: None,
        smart: None,
        panel_icon: None,
    };
    if whole::is_link(input) {
        let (name, protocol, host, port) = whole::about(input)?;
        return Ok(plain(&protocol, name, host, port));
    }
    if ways::ssh::is_link(input) {
        let ssh = ways::ssh::parse(input)?;
        return Ok(plain("ssh", ssh.name, ssh.host, ssh.port));
    }
    if ways::chain::is_link(input) {
        let links = ways::chain::parse(input)?;
        for link in &links {
            parse(link, String::new())?;
        }
        let (host, port) = crate::xray::server(&links[0])?;
        let name = input
            .split_once('#')
            .map(|(_, f)| percent_decode(f))
            .filter(|n| !n.is_empty());
        let name = name.unwrap_or_else(|| "Proxy chain".into());
        return Ok(plain("chain", Some(name), host, port));
    }

    if let Some((scheme, rest)) = input.split_once("://") {
        let mut scheme = scheme.to_ascii_lowercase();
        if scheme == "hy2" {
            scheme = "hysteria2".into();
        }
        let (body, fragment) = match rest.split_once('#') {
            Some((b, f)) => (b, Some(percent_decode(f)).filter(|f| !f.is_empty())),
            None => (rest, None),
        };
        let (host, port, name) = match scheme.as_str() {
            "vmess" => {
                let json = decode_b64(body)
                    .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                    .ok_or("Invalid vmess link")?;
                let host = json["add"].as_str().map(str::to_string);
                let port = match &json["port"] {
                    serde_json::Value::String(s) => s.parse().ok(),
                    v => v.as_u64().and_then(|n| u16::try_from(n).ok()),
                };
                let name = json["ps"]
                    .as_str()
                    .map(str::to_string)
                    .filter(|s| !s.is_empty());
                (host, port, name.or(fragment))
            }
            // Another device's proxy, like a phone sharing Leonida.
            "socks" => {
                let addr = body.split(['?', '/']).next().unwrap_or(body);
                let hp = addr.rsplit_once('@').map_or(addr, |(_, hp)| hp);
                let (h, p) = split_host_port(hp);
                (h, p, fragment)
            }
            "vless" | "trojan" | "ss" | "hysteria2" => {
                let addr = body.split(['?', '/']).next().unwrap_or(body);
                let hp = match addr.rsplit_once('@') {
                    Some((_, hp)) => hp.to_string(),
                    // Old ss format: base64(method:pass@host:port)
                    None if scheme == "ss" => decode_b64(addr)
                        .and_then(|b| String::from_utf8(b).ok())
                        .and_then(|s| s.rsplit_once('@').map(|(_, hp)| hp.to_string()))
                        .ok_or("Invalid ss link")?,
                    None => return Err(format!("Invalid {scheme} link")),
                };
                // Hysteria can move between ports: `443,20000-30000`.
                let hp = match hp.rsplit_once(':') {
                    Some((h, p)) if p.contains([',', '-']) => {
                        format!("{h}:{}", p.split([',', '-']).next().unwrap_or(p))
                    }
                    _ => hp,
                };
                let (h, p) = split_host_port(&hp);
                (h, p, fragment)
            }
            _ => return Err(format!("Unsupported link type: {scheme}://")),
        };
        let name = name
            .or_else(|| host.clone())
            .unwrap_or_else(|| format!("{scheme} profile"));
        return Ok(Profile {
            id,
            name,
            kind: Kind::V2ray,
            protocol: scheme,
            host,
            port,
            subscription_id: None,
            raw: input.to_string(),
            panel_server: None,
            panel_updates: false,
            panel_no_share: false,
            paired_device: None,
            smart: None,
            panel_icon: None,
        });
    }

    let mut host = None;
    let mut port = None;
    let mut is_client = false;
    for line in input.lines().map(str::trim) {
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("client") => is_client = true,
            Some("remote") if host.is_none() => {
                host = parts.next().map(str::to_string);
                port = Some(parts.next().and_then(|p| p.parse().ok()).unwrap_or(1194));
            }
            _ => {}
        }
    }
    if !is_client && host.is_none() {
        return Err("Not a V2Ray link or OpenVPN client config".into());
    }
    Ok(Profile {
        id,
        name: openvpn_name(input)
            .or_else(|| host.clone())
            .unwrap_or_else(|| "OpenVPN profile".into()),
        kind: Kind::Openvpn,
        protocol: "openvpn".into(),
        host,
        port,
        subscription_id: None,
        raw: input.to_string(),
        panel_server: None,
        panel_updates: false,
        panel_no_share: false,
        paired_device: None,
        smart: None,
        panel_icon: None,
    })
}

/// Import text that may hold many share links (one per line, or a base64
/// blob of them) or a single `.ovpn` config.
pub fn parse_many(
    input: &str,
    mut next_id: impl FnMut() -> String,
) -> Result<Vec<Profile>, String> {
    let input = input.trim().trim_start_matches('\u{feff}');
    if let Some(configs) = whole::configs(input) {
        let mut out = Vec::new();
        let mut first_err = None;
        for c in &configs {
            match whole::profile(c, &mut next_id) {
                Ok(p) => out.push(p),
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        return match first_err {
            Some(e) if out.is_empty() => Err(e),
            _ => Ok(out),
        };
    }
    if !input.contains("://")
        && let Some(decoded) = decode_b64(input).and_then(|b| String::from_utf8(b).ok())
        && decoded.contains("://")
    {
        return parse_many(&decoded, next_id);
    }
    if !input.contains("://") {
        return parse(input, next_id()).map(|p| vec![p]);
    }
    let mut out = Vec::new();
    let mut first_err = None;
    for line in input.lines().map(str::trim).filter(|l| l.contains("://")) {
        match parse(line, next_id()) {
            Ok(p) => out.push(p),
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }
    if out.is_empty() {
        return Err(first_err.unwrap_or_else(|| "No profiles found".into()));
    }
    Ok(out)
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Some(b) = std::str::from_utf8(&bytes[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_keep_their_ids_when_links_change() {
        let make = |id: &str, sni: &str, name: &str| {
            let link = format!(
                "vless://b831381d-6324-4d53-ad4f-8cda48b30811@a.example:443?security=tls&sni={sni}#{name}"
            );
            parse(&link, id.into()).unwrap()
        };
        let old = [
            make("a", "one", "DE"),
            make("b", "two", "NL"),
            make("c", "x", "NL"),
        ];
        // DE's link changed, the second NL's didn't, and FR is new.
        let mut new = [
            make("1", "new", "DE"),
            make("2", "new", "NL"),
            make("3", "x", "NL"),
            make("4", "y", "FR"),
        ];
        crate::keep_ids(old.iter().collect(), &mut new);
        assert_eq!(new.map(|p| p.id), ["a", "b", "c", "4"]);
    }

    fn ids() -> impl FnMut() -> String {
        let mut n = 0;
        move || {
            n += 1;
            n.to_string()
        }
    }

    #[test]
    fn an_openvpn_profile_can_name_itself() {
        let named = |line: &str| {
            let text = format!("client\n{line}\nremote 203.0.113.7 1194\n");
            parse(&text, "1".into()).unwrap().name
        };
        assert_eq!(named("setenv FRIENDLY_NAME \"My office\""), "My office");
        assert_eq!(named("# OVPN_ACCESS_SERVER_FRIENDLY_NAME=Work"), "Work");
        assert_eq!(named("nobind"), "203.0.113.7");
        assert_eq!(named("setenv FRIENDLY_NAME"), "203.0.113.7");
    }

    #[test]
    fn parses_vless_link() {
        let p = parse(
            "vless://uuid@example.com:443?security=tls#My%20Server",
            "1".into(),
        )
        .unwrap();
        assert_eq!(p.kind, Kind::V2ray);
        assert_eq!(p.protocol, "vless");
        assert_eq!(p.host.as_deref(), Some("example.com"));
        assert_eq!(p.port, Some(443));
        assert_eq!(p.name, "My Server");
    }

    #[test]
    fn parses_vmess_link() {
        let json = r#"{"v":"2","ps":"Tokyo","add":"jp.example.com","port":"8443","id":"x"}"#;
        let link = format!("vmess://{}", STANDARD.encode(json));
        let p = parse(&link, "1".into()).unwrap();
        assert_eq!(p.name, "Tokyo");
        assert_eq!(p.host.as_deref(), Some("jp.example.com"));
        assert_eq!(p.port, Some(8443));
    }

    #[test]
    fn parses_ss_both_formats() {
        let new = format!(
            "ss://{}@1.2.3.4:8388#A",
            URL_SAFE_NO_PAD.encode("aes-256-gcm:pw")
        );
        assert_eq!(parse(&new, "1".into()).unwrap().port, Some(8388));
        let old = format!("ss://{}#B", STANDARD.encode("aes-256-gcm:pw@5.6.7.8:443"));
        let p = parse(&old, "2".into()).unwrap();
        assert_eq!(p.host.as_deref(), Some("5.6.7.8"));
    }

    #[test]
    fn parses_ovpn() {
        let p = parse(
            "client\ndev tun\nremote vpn.example.com 1194 udp\n",
            "2".into(),
        )
        .unwrap();
        assert_eq!(p.kind, Kind::Openvpn);
        assert_eq!(p.host.as_deref(), Some("vpn.example.com"));
        assert_eq!(p.port, Some(1194));
    }

    #[test]
    fn parses_many_links_and_base64_blob() {
        let text = "vless://a@h1:1#one\ntrojan://b@h2:2#two\n";
        assert_eq!(parse_many(text, ids()).unwrap().len(), 2);
        assert_eq!(parse_many(&STANDARD.encode(text), ids()).unwrap().len(), 2);
    }

    #[test]
    fn rejects_junk() {
        assert!(parse("hello", "3".into()).is_err());
        assert!(parse("http://example.com", "4".into()).is_err());
    }
}
