//! Turn a V2Ray share link into an xray-core config.

use crate::profile::decode_b64;
use serde_json::{Value, json};
use std::collections::HashMap;

pub const SOCKS_PORT: u16 = 10808;
pub const HTTP_PORT: u16 = 10809;

struct Link {
    protocol: String,
    host: String,
    port: u16,
    /// uuid / password
    user: String,
    params: HashMap<String, String>,
}

fn parse_link(raw: &str) -> Result<Link, String> {
    let raw = raw.trim();
    let (scheme, rest) = raw.split_once("://").ok_or("Not a share link")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme == "vmess" {
        let body = rest.split('#').next().unwrap_or(rest);
        let j: Value = decode_b64(body)
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or("Invalid vmess link")?;
        let s = |k: &str| match &j[k] {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        let mut params = HashMap::new();
        let net = s("net");
        params.insert(
            "type".into(),
            if net.is_empty() { "tcp".into() } else { net },
        );
        for (from, to) in [
            ("tls", "security"),
            ("sni", "sni"),
            ("host", "host"),
            ("path", "path"),
            ("alpn", "alpn"),
            ("fp", "fp"),
            ("type", "headerType"),
            ("scy", "encryption"),
        ] {
            let v = s(from);
            if !v.is_empty() {
                params.insert(to.into(), v);
            }
        }
        if params.get("type").map(String::as_str) == Some("grpc")
            && let Some(p) = params.get("path").cloned()
        {
            params.insert("serviceName".into(), p);
        }
        return Ok(Link {
            protocol: scheme,
            host: s("add"),
            port: s("port").parse().map_err(|_| "Invalid vmess port")?,
            user: s("id"),
            params,
        });
    }

    let mut u = url::Url::parse(raw).map_err(|e| format!("Invalid link: {e}"))?;
    let params: HashMap<String, String> = u.query_pairs().into_owned().collect();
    let mut user = percent_decode(u.username());
    if scheme == "ss"
        && u.host_str()
            .is_none_or(|h| h.is_empty() || u.port().is_none())
    {
        // Old format: ss://base64(method:pass@host:port)
        let body = rest.split(['#', '?']).next().unwrap_or(rest);
        let decoded = decode_b64(body)
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or("Invalid ss link")?;
        u = url::Url::parse(&format!("ss://{decoded}")).map_err(|_| "Invalid ss link")?;
        user = format!(
            "{}:{}",
            percent_decode(u.username()),
            percent_decode(u.password().unwrap_or(""))
        );
    } else if scheme == "ss" {
        // ss://base64(method:pass)@host:port or ss://method:pass@host:port
        user = match u.password() {
            Some(p) => format!("{user}:{}", percent_decode(p)),
            None => decode_b64(&user)
                .and_then(|b| String::from_utf8(b).ok())
                .unwrap_or(user),
        };
    } else if let Some(p) = u.password() {
        user = format!("{user}:{p}");
    }
    let host = u
        .host_str()
        .ok_or("Link has no server")?
        .trim_matches(['[', ']'])
        .to_string();
    let port = u.port().ok_or("Link has no port")?;
    Ok(Link {
        protocol: scheme,
        host,
        port,
        user,
        params,
    })
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={s}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

fn stream_settings(l: &Link) -> Value {
    let p = |k: &str| {
        l.params
            .get(k)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    };
    let network = match p("type").unwrap_or("tcp") {
        "h2" => "http",
        n => n,
    };
    let security = p("security").unwrap_or(if l.protocol == "trojan" {
        "tls"
    } else {
        "none"
    });
    let sni = p("sni").or(p("peer")).or(p("host")).unwrap_or(&l.host);
    let mut s = json!({ "network": network, "security": security });
    let alpn: Option<Vec<&str>> = p("alpn").map(|a| a.split(',').collect());
    match security {
        "tls" => {
            let mut t = json!({ "serverName": sni, "fingerprint": p("fp").unwrap_or("chrome") });
            if let Some(a) = &alpn {
                t["alpn"] = json!(a);
            }
            if p("allowInsecure").or(p("insecure")) == Some("1") {
                t["allowInsecure"] = json!(true);
            }
            s["tlsSettings"] = t;
        }
        "reality" => {
            s["realitySettings"] = json!({
                "serverName": sni,
                "fingerprint": p("fp").unwrap_or("chrome"),
                "publicKey": p("pbk").unwrap_or(""),
                "shortId": p("sid").unwrap_or(""),
                "spiderX": p("spx").unwrap_or(""),
            });
        }
        _ => {}
    }
    let path = p("path").unwrap_or("/");
    match network {
        "ws" => s["wsSettings"] = json!({ "path": path, "host": p("host").unwrap_or("") }),
        "grpc" => {
            s["grpcSettings"] = json!({
                "serviceName": p("serviceName").unwrap_or(""),
                "multiMode": p("mode") == Some("multi"),
            })
        }
        "httpupgrade" => {
            s["httpupgradeSettings"] = json!({ "path": path, "host": p("host").unwrap_or("") })
        }
        "xhttp" | "splithttp" => {
            s["network"] = json!("xhttp");
            s["xhttpSettings"] = json!({
                "path": path,
                "host": p("host").unwrap_or(""),
                "mode": p("mode").unwrap_or("auto"),
            });
        }
        "http" => {
            s["httpSettings"] = json!({
                "path": path,
                "host": p("host").map(|h| h.split(',').collect::<Vec<_>>()).unwrap_or_default(),
            })
        }
        "tcp" if p("headerType") == Some("http") => {
            s["tcpSettings"] = json!({ "header": {
                "type": "http",
                "request": { "path": [path], "headers": { "Host": p("host").map(|h| h.split(',').collect::<Vec<_>>()).unwrap_or_default() } }
            }});
        }
        _ => {}
    }
    s
}

fn outbound(l: &Link) -> Result<Value, String> {
    let p = |k: &str| l.params.get(k).cloned().unwrap_or_default();
    let settings = match l.protocol.as_str() {
        "vless" => json!({ "vnext": [{ "address": l.host, "port": l.port, "users": [{
            "id": l.user, "encryption": if p("encryption").is_empty() { "none".into() } else { p("encryption") }, "flow": p("flow")
        }]}]}),
        "vmess" => json!({ "vnext": [{ "address": l.host, "port": l.port, "users": [{
            "id": l.user, "security": if p("encryption").is_empty() { "auto".into() } else { p("encryption") }
        }]}]}),
        "trojan" => {
            json!({ "servers": [{ "address": l.host, "port": l.port, "password": l.user }] })
        }
        "ss" => {
            let (method, password) = l.user.split_once(':').ok_or("Invalid ss credentials")?;
            json!({ "servers": [{ "address": l.host, "port": l.port, "method": method, "password": password }] })
        }
        other => return Err(format!("{other} is not supported yet")),
    };
    let protocol = if l.protocol == "ss" {
        "shadowsocks"
    } else {
        l.protocol.as_str()
    };
    let mut out = json!({ "tag": "proxy", "protocol": protocol, "settings": settings });
    if l.protocol != "ss" || l.params.contains_key("type") {
        out["streamSettings"] = stream_settings(l);
    }
    Ok(out)
}

/// Full xray config: SOCKS and HTTP inbounds on localhost, the profile as
/// the outbound, and private networks sent direct.
pub fn config(raw_link: &str) -> Result<Value, String> {
    let link = parse_link(raw_link)?;
    Ok(json!({
        "log": { "loglevel": "warning" },
        "inbounds": [
            { "tag": "socks", "listen": "127.0.0.1", "port": SOCKS_PORT, "protocol": "socks",
              "settings": { "udp": true },
              "sniffing": { "enabled": true, "destOverride": ["http", "tls", "quic"] } },
            { "tag": "http", "listen": "127.0.0.1", "port": HTTP_PORT, "protocol": "http",
              "sniffing": { "enabled": true, "destOverride": ["http", "tls"] } }
        ],
        "outbounds": [
            outbound(&link)?,
            { "tag": "direct", "protocol": "freedom" },
            { "tag": "block", "protocol": "blackhole" }
        ],
        "routing": {
            "domainStrategy": "AsIs",
            "rules": [
                { "type": "field", "outboundTag": "direct",
                  "ip": ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "127.0.0.0/8", "169.254.0.0/16", "::1/128", "fc00::/7", "fe80::/10"] }
            ]
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};

    #[test]
    fn vless_reality() {
        let c = config("vless://11111111-2222-3333-4444-555555555555@1.2.3.4:443?type=tcp&security=reality&pbk=KEY&sid=ab&sni=www.example.com&fp=chrome&flow=xtls-rprx-vision#x").unwrap();
        let o = &c["outbounds"][0];
        assert_eq!(o["protocol"], "vless");
        assert_eq!(
            o["settings"]["vnext"][0]["users"][0]["flow"],
            "xtls-rprx-vision"
        );
        assert_eq!(o["streamSettings"]["realitySettings"]["publicKey"], "KEY");
        assert_eq!(
            o["streamSettings"]["realitySettings"]["serverName"],
            "www.example.com"
        );
    }

    #[test]
    fn vless_ws_tls() {
        let c =
            config("vless://id@h.example:443?type=ws&security=tls&path=%2Fws&host=cdn.example#x")
                .unwrap();
        let s = &c["outbounds"][0]["streamSettings"];
        assert_eq!(s["network"], "ws");
        assert_eq!(s["wsSettings"]["path"], "/ws");
        assert_eq!(s["tlsSettings"]["serverName"], "cdn.example");
    }

    #[test]
    fn vmess_grpc() {
        let j = r#"{"v":"2","ps":"t","add":"v.example","port":443,"id":"uuid","net":"grpc","path":"svc","tls":"tls","sni":"v.example"}"#;
        let c = config(&format!("vmess://{}", STANDARD.encode(j))).unwrap();
        let o = &c["outbounds"][0];
        assert_eq!(o["settings"]["vnext"][0]["port"], 443);
        assert_eq!(o["streamSettings"]["grpcSettings"]["serviceName"], "svc");
    }

    #[test]
    fn trojan_defaults_to_tls() {
        let c = config("trojan://pass@t.example:443#x").unwrap();
        assert_eq!(
            c["outbounds"][0]["settings"]["servers"][0]["password"],
            "pass"
        );
        assert_eq!(c["outbounds"][0]["streamSettings"]["security"], "tls");
    }

    #[test]
    fn shadowsocks_formats() {
        let a = format!(
            "ss://{}@1.2.3.4:8388#a",
            URL_SAFE_NO_PAD.encode("aes-256-gcm:pw")
        );
        let s = &config(&a).unwrap()["outbounds"][0]["settings"]["servers"][0];
        assert_eq!(s["method"], "aes-256-gcm");
        assert_eq!(s["password"], "pw");
        let b = format!(
            "ss://{}#b",
            STANDARD.encode("chacha20-ietf-poly1305:p@ss@5.6.7.8:443")
        );
        let s = &config(&b).unwrap()["outbounds"][0]["settings"]["servers"][0];
        assert_eq!(s["address"], "5.6.7.8");
        assert_eq!(s["port"], 443);
    }
}
