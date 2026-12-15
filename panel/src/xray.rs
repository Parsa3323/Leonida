//! Talking to xray on a server through its API, so the server itself counts
//! each person's data and lets in only the people who may still use it.
//!
//! The API is gRPC. Only a handful of calls are needed, so they are written
//! out here by hand over HTTP/2 instead of pulling in a gRPC stack.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use bytes::Bytes;
use serde_json::Value;
use std::time::Duration;

/// The protocols whose links can carry a key of each person's own.
/// Shadowsocks and Hysteria 2 only on the panel's own xray, whose inbounds
/// are made for it; see `countable_anywhere`.
pub fn keyed_protocol(config: &str) -> Option<&'static str> {
    let c = config.trim();
    let scheme = c.split_once("://")?.0.to_ascii_lowercase();
    match scheme.as_str() {
        "vless" => Some("vless"),
        "vmess" => Some("vmess"),
        "trojan" => Some("trojan"),
        "ss" => Some("shadowsocks"),
        "hysteria2" | "hy2" => Some("hysteria"),
        _ => None,
    }
}

/// Links any xray server can count with a key per person.
pub fn countable_anywhere(config: &str) -> bool {
    matches!(keyed_protocol(config), Some("vless" | "vmess" | "trojan"))
}

/// A person's Shadowsocks password, made from their key. Shadowsocks 2022
/// wants a key of a set length in base64; the others take any text.
pub fn ss_password(method: &str, key: &str) -> String {
    use sha2::{Digest, Sha256};
    let m = method.to_ascii_lowercase();
    if m.starts_with("2022-") {
        let hash = Sha256::digest(key.as_bytes());
        let len = if m.contains("128") { 16 } else { 32 };
        STANDARD.encode(&hash[..len])
    } else {
        key.to_string()
    }
}

/// A Shadowsocks link's method and password, from `method:password` in
/// base64 or as it is.
fn ss_userinfo(info: &str) -> Option<(String, String)> {
    let info = percent_decode(info);
    let plain = if info.contains(':') {
        info
    } else {
        let t = info.trim_end_matches('=');
        let raw = URL_SAFE_NO_PAD
            .decode(t)
            .or_else(|_| STANDARD_NO_PAD.decode(t))
            .ok()?;
        String::from_utf8(raw).ok()?
    };
    let (m, p) = plain.split_once(':')?;
    Some((m.to_string(), p.to_string()))
}

/// The parts of a link after `scheme://`, split at the key: (key, the rest).
fn split_key(rest: &str) -> Option<(&str, &str)> {
    let end = rest.find(['?', '#', '/']).unwrap_or(rest.len());
    let at = rest[..end].rfind('@')?;
    Some((&rest[..at], &rest[at..]))
}

fn decode_vmess(b64: &str) -> Option<Value> {
    let t = b64.trim();
    let raw = STANDARD
        .decode(t)
        .or_else(|_| STANDARD_NO_PAD.decode(t.trim_end_matches('=')))
        .or_else(|_| URL_SAFE_NO_PAD.decode(t.trim_end_matches('=')))
        .ok()?;
    serde_json::from_slice(&raw).ok()
}

/// The link with `key` in place of the key in it, for one person.
pub fn with_key(config: &str, key: &str) -> Option<String> {
    let c = config.trim();
    let (scheme, rest) = c.split_once("://")?;
    match keyed_protocol(c)? {
        "shadowsocks" => {
            let (info, after) = split_key(rest)?;
            let (method, password) = ss_userinfo(info)?;
            let mine = ss_password(&method, key);
            // Shadowsocks 2022 with many people: the server's key, then theirs.
            let password = match password.split_once(':') {
                Some((server, _)) if method.starts_with("2022-") => format!("{server}:{mine}"),
                _ => mine,
            };
            let info = URL_SAFE_NO_PAD.encode(format!("{method}:{password}"));
            Some(format!("{scheme}://{info}{after}"))
        }
        "vmess" if !rest.contains('@') => {
            let (b64, name) = match rest.split_once('#') {
                Some((b, n)) => (b, Some(n)),
                None => (rest, None),
            };
            let mut json = decode_vmess(b64)?;
            json.get("id")?;
            json["id"] = Value::String(key.to_string());
            let mut out = format!("{scheme}://{}", STANDARD.encode(json.to_string()));
            if let Some(n) = name {
                out.push('#');
                out.push_str(n);
            }
            Some(out)
        }
        _ => {
            let (_, after) = split_key(rest)?;
            Some(format!("{scheme}://{key}{after}"))
        }
    }
}

/// The port and, for VLESS, the flow a link connects with. For Shadowsocks,
/// its method in place of the flow.
pub fn link_port_flow(config: &str) -> Option<(u16, String)> {
    let c = config.trim();
    let (_, rest) = c.split_once("://")?;
    if keyed_protocol(c)? == "vmess" && !rest.contains('@') {
        let json = decode_vmess(rest.split('#').next()?)?;
        let port = match &json["port"] {
            Value::Number(n) => n.as_u64()? as u16,
            Value::String(s) => s.trim().parse().ok()?,
            _ => return None,
        };
        return Some((port, String::new()));
    }
    let (info, after) = split_key(rest)?;
    let host_port = after[1..].split(['?', '#', '/']).next()?;
    let port = host_port.rsplit_once(':')?.1.parse().ok()?;
    if keyed_protocol(c)? == "shadowsocks" {
        return Some((port, ss_userinfo(info)?.0));
    }
    let flow = after
        .split_once('?')
        .map(|(_, q)| q.split('#').next().unwrap_or(""))
        .unwrap_or("")
        .split('&')
        .find_map(|kv| kv.strip_prefix("flow="))
        .unwrap_or("")
        .to_string();
    Some((port, flow))
}

// Protocol Buffers, the little of them these calls need.

fn varint(out: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

fn bytes_field(out: &mut Vec<u8>, field: u32, data: &[u8]) {
    varint(out, (field as u64) << 3 | 2);
    varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

fn bool_field(out: &mut Vec<u8>, field: u32, v: bool) {
    if v {
        varint(out, (field as u64) << 3);
        out.push(1);
    }
}

fn typed(kind: &str, value: &[u8]) -> Vec<u8> {
    let mut m = Vec::new();
    bytes_field(&mut m, 1, kind.as_bytes());
    bytes_field(&mut m, 2, value);
    m
}

enum Field<'a> {
    Int(u64),
    Bytes(&'a [u8]),
}

/// A message's fields in order, or none if it doesn't parse.
fn fields(mut b: &[u8]) -> Option<Vec<(u32, Field<'_>)>> {
    fn read_varint(b: &mut &[u8]) -> Option<u64> {
        let mut n = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = b.split_first()?;
            *b = rest;
            n |= ((byte & 0x7f) as u64) << shift;
            if byte < 0x80 {
                return Some(n);
            }
        }
        None
    }
    let mut out = Vec::new();
    while !b.is_empty() {
        let key = read_varint(&mut b)?;
        let field = (key >> 3) as u32;
        match key & 7 {
            0 => out.push((field, Field::Int(read_varint(&mut b)?))),
            1 => {
                b = b.get(8..)?;
            }
            2 => {
                let len = read_varint(&mut b)? as usize;
                out.push((field, Field::Bytes(b.get(..len)?)));
                b = &b[len..];
            }
            5 => {
                b = b.get(4..)?;
            }
            _ => return None,
        }
    }
    Some(out)
}

fn text(f: &Field) -> String {
    match f {
        Field::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
        Field::Int(_) => String::new(),
    }
}

/// One person on a server: the name xray counts them by, and their key.
#[derive(Clone, PartialEq, Debug)]
pub struct Person {
    pub email: String,
    pub key: String,
}

/// A connection to one server's xray API.
pub struct Api {
    send: h2::client::SendRequest<Bytes>,
    authority: String,
}

impl Api {
    pub async fn connect(address: &str) -> Result<Api, String> {
        let address = address.trim();
        let tcp = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::net::TcpStream::connect(address),
        )
        .await
        .map_err(|_| "No answer from the API address".to_string())?
        .map_err(|_| {
            "Nothing answers at the API address. Check that xray runs there with its api on"
                .to_string()
        })?;
        let (send, conn) = tokio::time::timeout(Duration::from_secs(5), h2::client::handshake(tcp))
            .await
            .map_err(|_| "The API address doesn't answer like xray".to_string())?
            .map_err(|_| "The API address doesn't answer like xray".to_string())?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        Ok(Api {
            send,
            authority: address.to_string(),
        })
    }

    async fn call(&mut self, path: &str, message: Vec<u8>) -> Result<Vec<u8>, String> {
        tokio::time::timeout(Duration::from_secs(10), self.call_now(path, message))
            .await
            .map_err(|_| "xray took too long to answer".to_string())?
    }

    async fn call_now(&mut self, path: &str, message: Vec<u8>) -> Result<Vec<u8>, String> {
        let broken = |e: h2::Error| format!("The API connection broke: {e}");
        let send = self.send.clone().ready().await.map_err(broken)?;
        let mut send = send;
        let req = http::Request::post(format!("http://{}{path}", self.authority))
            .header("content-type", "application/grpc")
            .header("te", "trailers")
            .body(())
            .map_err(|e| e.to_string())?;
        let (answer, mut body) = send.send_request(req, false).map_err(broken)?;
        let mut frame = Vec::with_capacity(message.len() + 5);
        frame.push(0);
        frame.extend((message.len() as u32).to_be_bytes());
        frame.extend(message);
        body.send_data(frame.into(), true).map_err(broken)?;
        let answer = answer.await.map_err(broken)?;
        let (head, mut stream) = answer.into_parts();
        let status = |h: &http::HeaderMap| -> Result<(), String> {
            match h.get("grpc-status").and_then(|v| v.to_str().ok()) {
                None | Some("0") => Ok(()),
                Some(code) => {
                    let msg = h
                        .get("grpc-message")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    let msg = percent_decode(msg);
                    Err(if msg.contains("handler not found") {
                        "This xray has no inbound with that tag".to_string()
                    } else if code == "12" {
                        "This xray doesn't offer that service. Add HandlerService and StatsService to its api".to_string()
                    } else {
                        format!("xray said: {msg}")
                    })
                }
            }
        };
        status(&head.headers)?;
        let mut data = Vec::new();
        while let Some(chunk) = stream.data().await {
            let chunk = chunk.map_err(broken)?;
            let _ = stream.flow_control().release_capacity(chunk.len());
            data.extend_from_slice(&chunk);
        }
        if let Some(trailers) = stream.trailers().await.map_err(broken)? {
            status(&trailers)?;
        }
        if data.len() < 5 {
            return Ok(Vec::new());
        }
        let len = u32::from_be_bytes([data[1], data[2], data[3], data[4]]) as usize;
        Ok(data.get(5..5 + len).unwrap_or(&[]).to_vec())
    }

    /// The tag of the inbound listening on `port`.
    pub async fn inbound_on(&mut self, port: u16) -> Result<String, String> {
        let mut req = Vec::new();
        bool_field(&mut req, 1, false);
        let answer = self
            .call(
                "/xray.app.proxyman.command.HandlerService/ListInbounds",
                req,
            )
            .await?;
        for (_, inbound) in fields(&answer).ok_or("xray's answer didn't make sense")? {
            let Field::Bytes(inbound) = inbound else {
                continue;
            };
            let f = fields(inbound).unwrap_or_default();
            let tag = f
                .iter()
                .find(|(n, _)| *n == 1)
                .map(|(_, v)| text(v))
                .unwrap_or_default();
            let receiver = f.iter().find_map(|(n, v)| match (n, v) {
                (2, Field::Bytes(b)) => Some(*b),
                _ => None,
            });
            // TypedMessage { type, value: ReceiverConfig { port_list: { range: [{ from, to }] } } }
            let ports = receiver
                .and_then(fields)
                .and_then(|t| {
                    t.into_iter().find_map(|(n, v)| match (n, v) {
                        (2, Field::Bytes(b)) => Some(b),
                        _ => None,
                    })
                })
                .and_then(fields)
                .and_then(|r| {
                    r.into_iter().find_map(|(n, v)| match (n, v) {
                        (1, Field::Bytes(b)) => Some(b),
                        _ => None,
                    })
                })
                .and_then(fields)
                .unwrap_or_default();
            for (_, range) in ports {
                let Field::Bytes(range) = range else { continue };
                let r = fields(range).unwrap_or_default();
                let get = |k| {
                    r.iter()
                        .find_map(|(n, v)| match (n, v) {
                            (n, Field::Int(i)) if *n == k => Some(*i),
                            _ => None,
                        })
                        .unwrap_or(0)
                };
                let (from, to) = (get(1), get(2).max(get(1)));
                if (from..=to).contains(&(port as u64)) && !tag.is_empty() {
                    return Ok(tag);
                }
            }
        }
        Err(format!(
            "No inbound on this xray listens on port {port}. Set the inbound's tag"
        ))
    }

    /// Everyone the panel added to an inbound, by the name `prefix` starts.
    pub async fn people(&mut self, tag: &str, prefix: &str) -> Result<Vec<String>, String> {
        let mut req = Vec::new();
        bytes_field(&mut req, 1, tag.as_bytes());
        let answer = self
            .call(
                "/xray.app.proxyman.command.HandlerService/GetInboundUsers",
                req,
            )
            .await?;
        let mut out = Vec::new();
        for (_, user) in fields(&answer).ok_or("xray's answer didn't make sense")? {
            if let Field::Bytes(user) = user {
                let email = fields(user)
                    .unwrap_or_default()
                    .iter()
                    .find(|(n, _)| *n == 2)
                    .map(|(_, v)| text(v))
                    .unwrap_or_default();
                if email.starts_with(prefix) {
                    out.push(email);
                }
            }
        }
        Ok(out)
    }

    pub async fn add(
        &mut self,
        tag: &str,
        protocol: &str,
        flow: &str,
        p: &Person,
    ) -> Result<(), String> {
        let mut account = Vec::new();
        let kind = match protocol {
            "vless" => {
                bytes_field(&mut account, 1, p.key.as_bytes());
                if !flow.is_empty() {
                    bytes_field(&mut account, 2, flow.as_bytes());
                }
                "xray.proxy.vless.Account"
            }
            "vmess" => {
                bytes_field(&mut account, 1, p.key.as_bytes());
                "xray.proxy.vmess.Account"
            }
            // `flow` holds the method here.
            "shadowsocks" if flow.starts_with("2022-") => {
                bytes_field(&mut account, 1, ss_password(flow, &p.key).as_bytes());
                "xray.proxy.shadowsocks_2022.Account"
            }
            "shadowsocks" => {
                bytes_field(&mut account, 1, ss_password(flow, &p.key).as_bytes());
                let cipher = match flow.to_ascii_lowercase().as_str() {
                    "aes-128-gcm" => 5,
                    "aes-256-gcm" => 6,
                    "xchacha20-poly1305" | "xchacha20-ietf-poly1305" => 8,
                    _ => 7,
                };
                varint(&mut account, 2 << 3);
                varint(&mut account, cipher);
                "xray.proxy.shadowsocks.Account"
            }
            "hysteria" => {
                bytes_field(&mut account, 1, p.key.as_bytes());
                "xray.proxy.hysteria.account.Account"
            }
            _ => {
                bytes_field(&mut account, 1, p.key.as_bytes());
                "xray.proxy.trojan.Account"
            }
        };
        let mut user = Vec::new();
        bytes_field(&mut user, 2, p.email.as_bytes());
        bytes_field(&mut user, 3, &typed(kind, &account));
        let mut op = Vec::new();
        bytes_field(&mut op, 1, &user);
        self.alter(
            tag,
            typed("xray.app.proxyman.command.AddUserOperation", &op),
        )
        .await
    }

    pub async fn remove(&mut self, tag: &str, email: &str) -> Result<(), String> {
        let mut op = Vec::new();
        bytes_field(&mut op, 1, email.as_bytes());
        self.alter(
            tag,
            typed("xray.app.proxyman.command.RemoveUserOperation", &op),
        )
        .await
    }

    async fn alter(&mut self, tag: &str, operation: Vec<u8>) -> Result<(), String> {
        let mut req = Vec::new();
        bytes_field(&mut req, 1, tag.as_bytes());
        bytes_field(&mut req, 2, &operation);
        self.call(
            "/xray.app.proxyman.command.HandlerService/AlterInbound",
            req,
        )
        .await
        .map(|_| ())
    }

    /// Bytes each person used since the last time, by their name. Counting
    /// starts again from nothing after this.
    pub async fn take_usage(&mut self, prefix: &str) -> Result<Vec<(String, i64)>, String> {
        let mut req = Vec::new();
        bytes_field(&mut req, 1, format!("user>>>{prefix}").as_bytes());
        bool_field(&mut req, 2, true);
        let answer = self
            .call("/xray.app.stats.command.StatsService/QueryStats", req)
            .await?;
        let mut out: Vec<(String, i64)> = Vec::new();
        for (_, stat) in fields(&answer).ok_or("xray's answer didn't make sense")? {
            let Field::Bytes(stat) = stat else { continue };
            let f = fields(stat).unwrap_or_default();
            let name = f
                .iter()
                .find(|(n, _)| *n == 1)
                .map(|(_, v)| text(v))
                .unwrap_or_default();
            let value = f
                .iter()
                .find_map(|(n, v)| match (n, v) {
                    (2, Field::Int(i)) => Some(*i as i64),
                    _ => None,
                })
                .unwrap_or(0);
            // user>>>EMAIL>>>traffic>>>uplink
            let mut parts = name.split(">>>");
            if let (Some("user"), Some(email)) = (parts.next(), parts.next())
                && value > 0
            {
                match out.iter_mut().find(|(e, _)| e == email) {
                    Some((_, v)) => *v += value,
                    None => out.push((email.to_string(), value)),
                }
            }
        }
        Ok(out)
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(h) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(h);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "0f4ab1f2-8c1d-4e55-9a0b-2b7d8c3e4f51";

    #[test]
    fn puts_keys_in_links() {
        let v = "vless://11111111-2222-3333-4444-555555555555@example.com:443?security=reality&flow=xtls-rprx-vision#Home";
        assert_eq!(
            with_key(v, KEY).unwrap(),
            format!("vless://{KEY}@example.com:443?security=reality&flow=xtls-rprx-vision#Home")
        );
        assert_eq!(
            link_port_flow(v).unwrap(),
            (443, "xtls-rprx-vision".to_string())
        );
        let t = "trojan://secret@[2001:db8::1]:8443#T";
        assert_eq!(with_key(t, "x").unwrap(), "trojan://x@[2001:db8::1]:8443#T");
        assert_eq!(link_port_flow(t).unwrap().0, 8443);
        let json = r#"{"v":"2","ps":"M","add":"example.com","port":"8080","id":"11111111-2222-3333-4444-555555555555","net":"ws"}"#;
        let m = format!("vmess://{}", STANDARD.encode(json));
        let out = with_key(&m, KEY).unwrap();
        let back = decode_vmess(out.strip_prefix("vmess://").unwrap()).unwrap();
        assert_eq!(back["id"], KEY);
        assert_eq!(back["ps"], "M");
        assert_eq!(link_port_flow(&m).unwrap().0, 8080);
        assert!(with_key("socks://YWVzOnBhc3M@example.com:1#S", KEY).is_none());
        let s = with_key("ss://YWVzLTEyOC1nY206cGFzcw@example.com:1#S", KEY).unwrap();
        assert_eq!(link_port_flow(&s).unwrap(), (1, "aes-128-gcm".to_string()));
        assert!(s.starts_with(&format!(
            "ss://{}@",
            URL_SAFE_NO_PAD.encode(format!("aes-128-gcm:{KEY}"))
        )));
        let s22 = format!(
            "ss://{}@h:2#S",
            URL_SAFE_NO_PAD.encode("2022-blake3-aes-128-gcm:SERVER:x")
        );
        let (_, pw) =
            ss_userinfo(with_key(&s22, KEY).unwrap()[5..].split('@').next().unwrap()).unwrap();
        assert_eq!(
            pw,
            format!("SERVER:{}", ss_password("2022-blake3-aes-128-gcm", KEY))
        );
        assert_eq!(
            STANDARD
                .decode(ss_password("2022-blake3-aes-256-gcm", KEY))
                .unwrap()
                .len(),
            32
        );
        assert_eq!(
            with_key("hysteria2://x@h:443?sni=a#H", KEY).unwrap(),
            format!("hysteria2://{KEY}@h:443?sni=a#H")
        );
    }

    #[test]
    fn reads_and_writes_protobuf() {
        let mut m = Vec::new();
        bytes_field(&mut m, 1, b"user>>>a>>>traffic>>>uplink");
        varint(&mut m, 2 << 3);
        varint(&mut m, 300);
        let f = fields(&m).unwrap();
        assert_eq!(text(&f[0].1), "user>>>a>>>traffic>>>uplink");
        assert!(matches!(f[1].1, Field::Int(300)));
    }
}
