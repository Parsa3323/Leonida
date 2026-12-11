//! VPN profile model and import helpers.
//!
//! Parsing here is intentionally shallow: it pulls out enough to show a
//! profile in the UI (name, protocol, server). The full config is kept as
//! `raw` and handed to the V2Ray / OpenVPN core when connecting.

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
    /// `host:port` when it could be read from the config.
    pub server: Option<String>,
    /// Full config passed to the core on connect (not wired up yet).
    #[allow(dead_code)]
    #[serde(skip_serializing)]
    pub raw: String,
}

/// Import a profile from a V2Ray share link or the text of an `.ovpn` file.
pub fn parse(input: &str, id: String) -> Result<Profile, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Nothing to import".into());
    }

    if let Some((scheme, rest)) = input.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        if !matches!(scheme.as_str(), "vmess" | "vless" | "trojan" | "ss") {
            return Err(format!("Unsupported link type: {scheme}://"));
        }
        let (body, fragment) = match rest.split_once('#') {
            Some((b, f)) => (b, Some(percent_decode(f))),
            None => (rest, None),
        };
        // vless/trojan/ss: user@host:port?params. vmess is base64 JSON, so
        // the server is left for the core to read.
        let server = body
            .split_once('@')
            .map(|(_, h)| h.split(['?', '/']).next().unwrap_or(h).to_string())
            .filter(|h| !h.is_empty());
        let name = fragment
            .filter(|f| !f.is_empty())
            .or_else(|| server.clone())
            .unwrap_or_else(|| format!("{scheme} profile"));
        return Ok(Profile {
            id,
            name,
            kind: Kind::V2ray,
            protocol: scheme,
            server,
            raw: input.to_string(),
        });
    }

    let mut server = None;
    let mut is_client = false;
    for line in input.lines().map(str::trim) {
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("client") => is_client = true,
            Some("remote") if server.is_none() => {
                if let Some(host) = parts.next() {
                    let port = parts.next().unwrap_or("1194");
                    server = Some(format!("{host}:{port}"));
                }
            }
            _ => {}
        }
    }
    if !is_client && server.is_none() {
        return Err("Not a V2Ray link or OpenVPN client config".into());
    }
    Ok(Profile {
        id,
        name: server.clone().unwrap_or_else(|| "OpenVPN profile".into()),
        kind: Kind::Openvpn,
        protocol: "openvpn".into(),
        server,
        raw: input.to_string(),
    })
}

fn percent_decode(s: &str) -> String {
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
    fn parses_vless_link() {
        let p = parse(
            "vless://uuid@example.com:443?security=tls#My%20Server",
            "1".into(),
        )
        .unwrap();
        assert_eq!(p.kind, Kind::V2ray);
        assert_eq!(p.protocol, "vless");
        assert_eq!(p.server.as_deref(), Some("example.com:443"));
        assert_eq!(p.name, "My Server");
    }

    #[test]
    fn parses_ovpn() {
        let p = parse(
            "client\ndev tun\nremote vpn.example.com 1194 udp\n",
            "2".into(),
        )
        .unwrap();
        assert_eq!(p.kind, Kind::Openvpn);
        assert_eq!(p.server.as_deref(), Some("vpn.example.com:1194"));
    }

    #[test]
    fn rejects_junk() {
        assert!(parse("hello", "3".into()).is_err());
        assert!(parse("http://example.com", "4".into()).is_err());
    }
}
