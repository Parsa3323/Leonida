//! Turn a V2Ray share link into an xray-core config.

use crate::openvpn;
use crate::profile::decode_b64;
use crate::settings::{Mode, Settings};
use crate::ways::{chain, ssh};
use crate::whole;
use serde_json::{Value, json};
use std::collections::HashMap;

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
    let mut scheme = scheme.to_ascii_lowercase();
    if scheme == "hy2" {
        scheme = "hysteria2".into();
    }
    if scheme == "vmess" {
        let body = rest.split('#').next().unwrap_or(rest);
        let j: Value = decode_b64(body)
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or("Invalid vmess link")?;
        let s = |k: &str| match &j[k] {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            // Marzban puts XHTTP's extra settings in as they are.
            o @ Value::Object(_) => o.to_string(),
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
            ("pcs", "pcs"),
            ("vcn", "vcn"),
            ("cs", "cs"),
            ("ech", "ech"),
            ("echForceQuery", "echForceQuery"),
            ("pbk", "pbk"),
            ("sid", "sid"),
            ("spx", "spx"),
            ("pqv", "pqv"),
            ("fm", "fm"),
            ("fragment", "fragment"),
            ("extra", "extra"),
            ("authority", "authority"),
            ("heartbeatPeriod", "heartbeatPeriod"),
            ("mtu", "mtu"),
            ("tti", "tti"),
        ] {
            let v = s(from);
            if !v.is_empty() {
                params.insert(to.into(), v);
            }
        }
        // vmess links keep each transport's own setting in path and type.
        match params.get("type").map(String::as_str) {
            Some("grpc") => {
                if let Some(p) = params.get("path").cloned() {
                    params.insert("serviceName".into(), p);
                }
                if let Some(t) = params.get("headerType").cloned() {
                    params.insert("mode".into(), t);
                }
            }
            Some("kcp") => {
                if let Some(p) = params.remove("path") {
                    params.insert("seed".into(), p);
                }
            }
            Some("xhttp") => {
                if let Some(t) = params.get("headerType").cloned() {
                    params.insert("mode".into(), t);
                }
            }
            _ => {}
        }
        return Ok(Link {
            protocol: scheme,
            host: s("add"),
            port: s("port").parse().map_err(|_| "Invalid vmess port")?,
            user: s("id"),
            params,
        });
    }

    let (raw, hops) = port_hops(raw);
    let raw = raw.as_str();
    let mut u = url::Url::parse(raw).map_err(|e| format!("Invalid link: {e}"))?;
    let mut params: HashMap<String, String> = u.query_pairs().into_owned().collect();
    if let Some(hops) = hops {
        params.entry("mports".into()).or_insert(hops);
    }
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

/// A link's port can be a list or a range, like `443,20000-30000`, to move
/// between. The link with only the first, and all of them.
fn port_hops(raw: &str) -> (String, Option<String>) {
    let none = || (raw.to_string(), None);
    let Some(start) = raw.find("://").map(|i| i + 3) else {
        return none();
    };
    let end = raw[start..]
        .find(['/', '?', '#'])
        .map_or(raw.len(), |i| start + i);
    let Some(colon) = raw[start..end].rfind(':').map(|i| start + i + 1) else {
        return none();
    };
    let ports = &raw[colon..end];
    let many = ports.contains([',', '-'])
        && ports
            .chars()
            .all(|c| c.is_ascii_digit() || c == ',' || c == '-');
    let first = ports.split([',', '-']).next().unwrap_or("");
    if !many || first.is_empty() {
        return none();
    }
    (
        format!("{}{first}{}", &raw[..colon], &raw[end..]),
        Some(ports.to_string()),
    )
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
        "raw" => "tcp",
        "gun" => "grpc",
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
            // xray no longer skips checking a certificate, so a self-signed
            // one is trusted by its SHA-256 when the link has it.
            if let Some(pin) = p("pcs").or(p("pinSHA256")) {
                t["pinnedPeerCertSha256"] = json!(pin);
            }
            if let Some(name) = p("vcn") {
                t["verifyPeerCertByName"] = json!(name);
            }
            for (from, to) in [
                ("ech", "echConfigList"),
                ("echForceQuery", "echForceQuery"),
                ("cs", "cipherSuites"),
            ] {
                if let Some(v) = p(from) {
                    t[to] = json!(v);
                }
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
            if let Some(key) = p("pqv") {
                s["realitySettings"]["mldsa65Verify"] = json!(key);
            }
        }
        _ => {}
    }
    let path = p("path").unwrap_or("/");
    let number = |k: &str| p(k).and_then(|v| v.parse::<u32>().ok()).filter(|n| *n > 0);
    match network {
        "ws" => {
            s["wsSettings"] = json!({ "path": path, "host": p("host").unwrap_or(sni) });
            if let Some(every) = number("heartbeatPeriod") {
                s["wsSettings"]["heartbeatPeriod"] = json!(every);
            }
        }
        "grpc" => {
            s["grpcSettings"] = json!({
                "serviceName": p("serviceName").unwrap_or(""),
                "multiMode": p("mode") == Some("multi"),
            });
            if let Some(name) = p("authority") {
                s["grpcSettings"]["authority"] = json!(name);
            }
        }
        "httpupgrade" => {
            s["httpupgradeSettings"] = json!({ "path": path, "host": p("host").unwrap_or(sni) })
        }
        "xhttp" | "splithttp" => {
            s["network"] = json!("xhttp");
            s["xhttpSettings"] = json!({
                "path": path,
                "host": p("host").unwrap_or(sni),
                "mode": p("mode").unwrap_or("auto"),
            });
            let extra = p("extra").and_then(|e| serde_json::from_str::<Value>(e).ok());
            if let Some(mut extra) = extra.filter(Value::is_object) {
                whole::clean_extra(&mut extra);
                s["xhttpSettings"]["extra"] = extra;
            }
        }
        "http" => {
            s["httpSettings"] = json!({
                "path": path,
                "host": p("host").map(|h| h.split(',').collect::<Vec<_>>()).unwrap_or_default(),
            })
        }
        "kcp" | "mkcp" => {
            s["network"] = json!("kcp");
            let mut k = json!({ "header": { "type": p("headerType").unwrap_or("none") } });
            if let Some(seed) = p("seed") {
                k["seed"] = json!(seed);
            }
            for key in ["mtu", "tti"] {
                if let Some(n) = number(key) {
                    k[key] = json!(n);
                }
            }
            s["kcpSettings"] = k;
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

/// How a link's traffic is disguised: xray's last layer around it, as JSON.
/// Only what changes how traffic looks is taken from a link, not what would
/// send it elsewhere or add this device's address.
fn disguise(l: &Link) -> Result<Option<Value>, String> {
    let Some(text) = l.params.get("fm").filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    looks(&serde_json::from_str(text).map_err(|_| UNKNOWN_LOOK)?).map(Some)
}

const UNKNOWN_LOOK: &str = "This server's disguise isn't one Leonida knows";

/// The layers of a disguise, when Leonida knows all of them.
pub fn looks(given: &Value) -> Result<Value, String> {
    const LOOKS: &[&str] = &[
        "fragment",
        "sudoku",
        "salamander",
        "header-custom",
        "noise",
        "mkcp-legacy",
        "udphop",
    ];
    let mut taken = json!({});
    for kind in ["tcp", "udp"] {
        let Some(layers) = given.get(kind) else {
            continue;
        };
        let known = layers.as_array().is_some_and(|all| {
            all.iter()
                .all(|m| m["type"].as_str().is_some_and(|t| LOOKS.contains(&t)))
        });
        if !known {
            return Err(UNKNOWN_LOOK.into());
        }
        taken[kind] = layers.clone();
    }
    // How its QUIC behaves, like the ports it moves between.
    if given["quicParams"].is_object() {
        taken["quicParams"] = given["quicParams"].clone();
    }
    Ok(taken)
}

fn outbound(l: &Link, s: &Settings) -> Result<Value, String> {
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
        "socks" => {
            let mut server = json!({ "address": l.host, "port": l.port });
            if let Some((user, pass)) = l.user.split_once(':') {
                server["users"] =
                    json!([{ "user": percent_decode(user), "pass": percent_decode(pass) }]);
            }
            json!({ "servers": [server] })
        }
        "hysteria2" => {
            let mut out = hysteria(l)?;
            wishes(&mut out, s);
            return Ok(out);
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
    if let Some(d) = disguise(l)? {
        out["streamSettings"]["finalmask"] = d;
    }
    if let Some(f) = l.params.get("fragment").filter(|f| !f.is_empty()) {
        // Marzban's: how long, the wait, and which packets.
        let parts: Vec<&str> = f.split(',').map(str::trim).collect();
        if let [length, delay, packets] = parts[..] {
            let layer = json!({ "type": "fragment",
                "settings": { "packets": packets, "length": length, "delay": delay } });
            whole::add_layer(&mut out, "tcp", layer);
        }
    }
    wishes(&mut out, s);
    Ok(out)
}

/// What's turned on in Settings, where the server doesn't say it itself.
fn wishes(out: &mut Value, s: &Settings) {
    let protocol = out["protocol"].as_str().unwrap_or("").to_string();
    if !s.fingerprint.is_empty() {
        for kind in ["tlsSettings", "realitySettings"] {
            if let Some(t) = out["streamSettings"].get_mut(kind) {
                t["fingerprint"] = json!(s.fingerprint);
            }
        }
    }
    let over = out["streamSettings"]["network"]
        .as_str()
        .unwrap_or("tcp")
        .to_string();
    let udp = matches!(over.as_str(), "hysteria" | "kcp" | "mkcp");
    let bare = |out: &Value, kind: &str| {
        let layers = out["streamSettings"]["finalmask"][kind].as_array();
        layers.is_none_or(Vec::is_empty)
    };
    // With a disguise nothing in it looks like TLS, so there's nothing to cut up.
    if s.fragment && !udp && protocol != "wireguard" && bare(out, "tcp") {
        out["streamSettings"]["finalmask"]["tcp"] = json!([{
            "type": "fragment",
            "settings": { "packets": s.fragment_packets, "length": s.fragment_length, "delay": s.fragment_delay },
        }]);
    }
    if s.noise && udp {
        let noise = json!({ "type": "noise", "settings": {
            "noise": [{ "rand": s.noise_length, "delay": s.noise_delay }] } });
        whole::add_layer(out, "udp", noise);
    }
    let user = &out["settings"]["vnext"][0]["users"][0];
    let flow = user["flow"].as_str().or(out["settings"]["flow"].as_str());
    // Neither XTLS nor XHTTP can be shared this way.
    let can = flow.unwrap_or("").is_empty()
        && !matches!(over.as_str(), "xhttp" | "splithttp")
        && matches!(
            protocol.as_str(),
            "vless" | "vmess" | "trojan" | "shadowsocks"
        );
    if s.mux && can && out.get("mux").is_none() {
        out["mux"] = json!({ "enabled": true, "concurrency": s.mux_streams.clamp(1, 128),
            "xudpProxyUDP443": s.mux_quic });
    }
    // A connection the server stopped answering on ends after half a minute,
    // where the system would go on for a quarter of an hour. ms.
    if cfg!(any(target_os = "linux", target_os = "android")) && !udp && protocol != "wireguard" {
        out["streamSettings"]["sockopt"]["tcpUserTimeout"] = json!(30_000);
    }
}

/// A Hysteria 2 server, over QUIC.
fn hysteria(l: &Link) -> Result<Value, String> {
    let p = |k: &str| {
        l.params
            .get(k)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    };
    let alpn: Vec<&str> = p("alpn").map_or(vec!["h3"], |a| a.split(',').collect());
    let mut tls = json!({ "serverName": p("sni").unwrap_or(&l.host), "alpn": alpn });
    if let Some(pin) = p("pinSHA256").or(p("pcs")) {
        tls["pinnedPeerCertSha256"] = json!(pin);
    }
    let mut stream = json!({
        "network": "hysteria",
        "security": "tls",
        "tlsSettings": tls,
        "hysteriaSettings": { "version": 2, "auth": l.user },
    });
    if let Some(d) = disguise(l)? {
        stream["finalmask"] = d;
    } else if p("obfs") == Some("salamander")
        && let Some(password) = p("obfs-password")
    {
        stream["finalmask"] =
            json!({ "udp": [{ "type": "salamander", "settings": { "password": password } }] });
    }
    // What a disguise says about the ports comes first.
    if let Some(ports) = p("mports")
        && stream["finalmask"]["quicParams"].get("udpHop").is_none()
    {
        stream["finalmask"]["quicParams"]["udpHop"] = json!({ "ports": ports });
    }
    Ok(json!({
        "tag": "proxy",
        "protocol": "hysteria",
        "settings": { "version": 2, "address": l.host, "port": l.port },
        "streamSettings": stream,
    }))
}

/// Sorts sites and addresses into what a rule takes.
fn targets(list: &[String]) -> (Vec<String>, Vec<String>) {
    const WRITTEN_FOR_XRAY: &[&str] = &["domain", "full", "geosite", "keyword", "regexp"];
    let (mut sites, mut ips) = (Vec::new(), Vec::new());
    for entry in list.iter().map(|e| e.trim()).filter(|e| !e.is_empty()) {
        let address = entry.split('/').next().unwrap_or("");
        if entry.starts_with("geoip:") || address.parse::<std::net::IpAddr>().is_ok() {
            ips.push(entry.to_string());
        } else if entry
            .split_once(':')
            .is_some_and(|(kind, _)| WRITTEN_FOR_XRAY.contains(&kind))
        {
            sites.push(entry.to_string());
        } else {
            let site = entry.split_once("://").map_or(entry, |(_, e)| e);
            let site = site.split(['/', ':']).next().unwrap_or(site);
            sites.push(format!("domain:{}", site.trim_start_matches("*.")));
        }
    }
    (sites, ips)
}

/// What the user wants outside the tunnel, or nowhere.
fn rules(s: &Settings) -> Vec<Value> {
    let mut rules = Vec::new();
    let mut rule = |out: &str, key: &str, value: Value| {
        rules.push(json!({ "type": "field", "outboundTag": out, key: value }));
    };
    for (out, list) in [
        ("block", &s.blocked),
        ("proxy", &s.tunneled),
        ("direct", &s.direct),
    ] {
        let (sites, ips) = targets(list);
        if !sites.is_empty() {
            rule(out, "domain", json!(sites));
        }
        if !ips.is_empty() {
            rule(out, "ip", json!(ips));
        }
    }
    if s.block_ads {
        rule("block", "domain", json!(["geosite:category-ads-all"]));
    }
    if s.block_bittorrent {
        rule("block", "protocol", json!(["bittorrent"]));
    }
    let local = ["127.0.0.0/8", "169.254.0.0/16", "::1/128", "fe80::/10"];
    let lan = ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7"];
    rule("direct", "ip", json!(local));
    let around: Vec<String> = crate::ranges::around(s)
        .iter()
        .map(|(ip, len)| format!("{ip}/{len}"))
        .collect();
    if !around.is_empty() {
        rule("direct", "ip", json!(around));
    }
    // With only some addresses chosen, everything else is around it already.
    // The local network or a country mustn't take what was chosen.
    let picked = crate::ranges::chosen(s) && s.ranges_mode == "only";
    if s.lan_direct && !picked {
        rule("direct", "ip", json!(lan));
    }
    let sites = match s.country.as_str() {
        "ir" => "geosite:category-ir",
        "cn" => "geosite:cn",
        "ru" => "geosite:category-ru",
        _ => "",
    };
    if !sites.is_empty() && !picked {
        rule("direct", "domain", json!([sites]));
        rule("direct", "ip", json!([format!("geoip:{}", s.country)]));
    }
    if s.block_quic {
        rules.push(
            json!({ "type": "field", "outboundTag": "block", "network": "udp", "port": "443" }),
        );
    }
    rules
}

/// When xray looks a site up to compare its address. For chosen ranges it
/// always has to.
fn strategy(s: &Settings) -> &str {
    if crate::ranges::chosen(s) {
        "IPOnDemand"
    } else {
        &s.domain_strategy
    }
}

/// The password of the ports on localhost that are only for Leonida, new each
/// time it starts. Without one, any app could find out the server's address
/// by loading a page through them.
fn key() -> &'static str {
    static KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    KEY.get_or_init(|| {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).expect("the system has no random numbers");
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    })
}

/// One of xray's HTTP ports on localhost, for Leonida's own requests.
pub fn way_in(port: u16) -> Option<reqwest::Proxy> {
    let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{port}")).ok()?;
    Some(proxy.basic_auth("leonida", key()))
}

/// Two more ports on localhost, for `safety`: one that always goes through the
/// server, and one that never does, whatever the rules say.
pub fn check_ports(config: &mut Value) -> Option<(u16, u16)> {
    let free = || std::net::TcpListener::bind(("127.0.0.1", 0)).ok();
    // Both held at once, so they differ.
    let held = (free()?, free()?);
    let port = |l: &std::net::TcpListener| l.local_addr().ok().map(|a| a.port());
    let ports = (port(&held.0)?, port(&held.1)?);
    for (tag, port, out) in [("check", ports.0, "proxy"), ("around", ports.1, "direct")] {
        config["inbounds"].as_array_mut()?.push(
            json!({ "tag": tag, "listen": "127.0.0.1", "port": port, "protocol": "http",
                "settings": { "accounts": [{ "user": "leonida", "pass": key() }] } }),
        );
        first(
            config,
            json!({ "type": "field", "inboundTag": [tag], "outboundTag": out }),
        );
    }
    Some(ports)
}

/// Whether what goes to a link's server is encrypted. A chain's first one is
/// what the network here sees. None for a link that can't be read.
pub fn encrypted(raw: &str) -> Option<bool> {
    if chain::is_link(raw) {
        return encrypted(chain::parse(raw).ok()?.first()?);
    }
    if ssh::is_link(raw) || crate::wireguard::is_link(raw) {
        return Some(true);
    }
    if whole::is_link(raw) {
        return whole::encrypted(raw);
    }
    let l = parse_link(raw).ok()?;
    let p = |k: &str| l.params.get(k).map_or("", String::as_str);
    let tls = matches!(p("security"), "tls" | "reality");
    Some(match l.protocol.as_str() {
        "hysteria2" => true,
        "trojan" => tls || p("security").is_empty(),
        "vless" => tls || !matches!(p("encryption"), "" | "none"),
        "vmess" => tls || !matches!(p("encryption"), "none" | "zero"),
        "ss" => tls || !matches!(l.user.split(':').next(), Some("none" | "plain")),
        _ => tls,
    })
}

/// SOCKS and HTTP inbounds on localhost, and `proxy` as the way out.
fn around(proxy: Value, s: &Settings) -> Value {
    let sniffing = json!({ "enabled": s.sniff, "destOverride": ["http", "tls", "quic"] });
    let mut inbounds = vec![
        json!({ "tag": "socks", "listen": "127.0.0.1", "port": s.socks_port, "protocol": "socks",
                "settings": { "udp": s.udp }, "sniffing": sniffing }),
        json!({ "tag": "http", "listen": "127.0.0.1", "port": s.http_port, "protocol": "http",
                "sniffing": sniffing }),
    ];
    if s.share {
        // Takes both SOCKS and HTTP.
        // A computer tunneling through a phone needs UDP too.
        let mut settings = json!({ "udp": s.udp || cfg!(target_os = "android") });
        if !s.share_user.is_empty() {
            settings["auth"] = json!("password");
            settings["accounts"] = json!([{ "user": s.share_user, "pass": s.share_password }]);
        }
        inbounds.push(
            json!({ "tag": "share", "listen": "0.0.0.0", "port": s.share_port,
                "protocol": "mixed", "settings": settings, "sniffing": sniffing }),
        );
    }
    if let Some(share) = &s.paired {
        inbounds.push(crate::pairing::inbound(share));
    }
    json!({
        "log": { "loglevel": s.log_level },
        "inbounds": inbounds,
        "outbounds": [
            proxy,
            { "tag": "direct", "protocol": "freedom" },
            { "tag": "block", "protocol": "blackhole" }
        ],
        "routing": { "domainStrategy": strategy(s), "rules": rules(s) }
    })
}

/// The ways out of a whole config, from the one that connects from here.
fn given(link: &str, settings: &Settings) -> Result<Vec<Value>, String> {
    let mut all = whole::outbounds(link)?;
    all.reverse();
    for o in &mut all {
        o["tag"] = json!("proxy");
        wishes(o, settings);
    }
    Ok(all)
}

/// Where XHTTP's downloads come from, when that's another server.
pub fn second(raw: &str) -> Option<String> {
    let c = config(raw, &Settings::default()).ok()?;
    let all = c["outbounds"].as_array()?;
    // The one that connects from here goes through no other.
    let near = all.iter().find(|o| {
        let s = &o["streamSettings"];
        o["protocol"] != "freedom" && s["sockopt"].get("dialerProxy").is_none()
    })?;
    let x = &near["streamSettings"]["xhttpSettings"];
    let down = [&x["extra"]["downloadSettings"], &x["downloadSettings"]];
    down.iter()
        .find_map(|d| d["address"].as_str())
        .map(str::to_string)
}

/// The config for a share link.
pub fn config(raw_link: &str, settings: &Settings) -> Result<Value, String> {
    let one = |link: &str| -> Result<Value, String> {
        if crate::wireguard::is_link(link) {
            Ok(crate::wireguard::outbound(
                &crate::wireguard::parse_link(link)?,
                settings,
            ))
        } else {
            outbound(&parse_link(link)?, settings)
        }
    };
    let mut c = if chain::is_link(raw_link) || whole::is_link(raw_link) {
        // First to last, so the one that connects from here is the first.
        let mut hops = Vec::new();
        if chain::is_link(raw_link) {
            for link in chain::parse(raw_link)? {
                hops.extend(if whole::is_link(&link) {
                    given(&link, settings)?
                } else {
                    vec![one(&link)?]
                });
            }
        } else {
            hops = given(raw_link, settings)?;
        }
        let last = hops.len() - 1;
        for (i, hop) in hops.iter_mut().enumerate() {
            if i < last {
                hop["tag"] = json!(hop_tag(i));
                // Only what the apps open is put together, at the end.
                if let Some(h) = hop.as_object_mut() {
                    h.remove("mux");
                }
            }
            if i > 0 {
                hop["streamSettings"]["sockopt"]["dialerProxy"] = json!(hop_tag(i - 1));
            }
        }
        let mut c = around(hops.pop().unwrap_or_default(), settings);
        if let Some(all) = c["outbounds"].as_array_mut() {
            all.extend(hops);
        }
        c
    } else {
        around(one(raw_link)?, settings)
    };
    // To compare addresses xray looks every site up, which mustn't happen at
    // the system's own name servers.
    if strategy(settings) != "AsIs" {
        look_up(&mut c, over_tcp(settings));
    }
    Ok(c)
}

/// The user's name servers, asked over TCP, which every server carries.
fn over_tcp(settings: &Settings) -> Vec<String> {
    let defaults = Settings::default().dns;
    let dns = if settings.dns.is_empty() {
        &defaults
    } else {
        &settings.dns
    };
    dns.iter().map(|ip| format!("tcp://{ip}")).collect()
}

/// The config for an OpenVPN tunnel that's up and takes only what's sent out
/// through its adapter.
pub fn over(vpn: &openvpn::Tunnel, settings: &Settings) -> Value {
    let proxy = json!({
        "tag": "proxy", "protocol": "freedom",
        "settings": { "targetStrategy": "UseIPv4" },
        "streamSettings": { "sockopt": { "interface": vpn.adapter } },
    });
    let mut c = around(proxy, settings);
    if !vpn.networks.is_empty() {
        // Ahead of the local network, which can have the same addresses.
        let inside = json!({ "type": "field", "ip": vpn.networks, "outboundTag": "proxy" });
        first(&mut c, inside);
    }
    let dns = if vpn.dns.is_empty() || settings.ovpn_dns {
        settings.dns.iter().map(|ip| ip.to_string()).collect()
    } else {
        vpn.dns.clone()
    };
    look_up(&mut c, dns);
    // OpenVPN's own connection.
    let own = json!({ "type": "field", "inboundTag": ["tun"], "process": ["openvpn"], "outboundTag": "direct" });
    first(&mut c, own);
    c
}

/// Look names up through the tunnel, at these servers.
fn look_up(config: &mut Value, servers: Vec<String>) {
    config["dns"] = json!({
        "tag": "names",
        "servers": servers,
        // On a phone too: many servers have no IPv6, and apps that got such an
        // address would wait on it.
        "queryStrategy": if cfg!(any(windows, target_os = "android")) { "UseIPv4" } else { "UseIP" },
    });
    let names = json!({ "type": "field", "inboundTag": ["names"], "outboundTag": "proxy" });
    first(config, names);
}

/// Put a rule before the others.
fn first(config: &mut Value, rule: Value) {
    if let Some(rules) = config["routing"]["rules"].as_array_mut() {
        rules.insert(0, rule);
    }
}

/// The SOCKS and HTTP ports to listen on: the chosen ones, unless another
/// program has them.
pub fn free_ports(settings: &Settings) -> (u16, u16) {
    // On a phone only Leonida uses them, and the usual ones would tell other
    // apps that it's here.
    let (socks, http) = if cfg!(target_os = "android") {
        (0, 0)
    } else {
        (settings.socks_port, settings.http_port)
    };
    let free = |p: u16| std::net::TcpListener::bind(("127.0.0.1", p)).ok();
    // The last xray may need a moment to let go of them.
    for _ in 0..10 {
        if socks == http {
            break;
        }
        if free(socks).is_some() && free(http).is_some() {
            return (socks, http);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    // Both held at once, so they differ.
    let any = [free(0), free(0)].map(|l| l.and_then(|l| Some((l.local_addr().ok()?.port(), l))));
    match any {
        [Some((socks, _a)), Some((http, _b))] => (socks, http),
        _ => (socks, http),
    }
}

/// Where a `config` can count: a port on localhost, or on Android a socket in
/// Leonida's own folder `dir`, which other apps can't open.
pub fn counter(dir: &std::path::Path) -> Option<String> {
    if cfg!(target_os = "android") {
        let at = dir.join("stats.sock");
        // The last xray can leave it behind.
        let _ = std::fs::remove_file(&at);
        return Some(format!("unix://{}", at.display()));
    }
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).ok()?;
    Some(l.local_addr().ok()?.to_string())
}

/// Have a `config` count the bytes through its server, for reading `at` a
/// [`counter`]. With `adjustable`, its rules can be changed there too.
pub fn count(config: &mut Value, at: &str, adjustable: bool) {
    config["stats"] = json!({});
    config["api"] = json!({ "tag": "api", "services": ["StatsService"] });
    if let Some(file) = at.strip_prefix("unix://") {
        // Its own `listen` only takes ports.
        if let Some(l) = config["inbounds"].as_array_mut() {
            l.push(
                json!({ "tag": "counter", "listen": file, "protocol": "dokodemo-door",
                "settings": { "address": "127.0.0.1", "port": 1, "network": "tcp" } }),
            );
        }
        first(
            config,
            json!({ "type": "field", "inboundTag": ["counter"], "outboundTag": "api" }),
        );
    } else {
        config["api"]["listen"] = json!(at);
    }
    if adjustable && let Some(l) = config["api"]["services"].as_array_mut() {
        l.push(json!("RoutingService"));
    }
    config["policy"] =
        json!({ "system": { "statsOutboundUplink": true, "statsOutboundDownlink": true } });
}

/// Have a `config` listen on these ports.
pub fn listen(config: &mut Value, (socks, http): (u16, u16)) {
    config["inbounds"][0]["port"] = json!(socks);
    config["inbounds"][1]["port"] = json!(http);
    if cfg!(target_os = "android") {
        lock(config);
    }
}

/// Phones have no use for the SOCKS port, and only Leonida for the HTTP one,
/// so other apps can't come in.
fn lock(config: &mut Value) {
    config["inbounds"][1]["settings"] =
        json!({ "accounts": [{ "user": "leonida", "pass": key() }] });
    if let Some(l) = config["inbounds"].as_array_mut() {
        l.remove(0);
    }
}

/// The servers of a proxy chain before its last, from 0.
fn hop_tag(i: usize) -> String {
    format!("hop-{i}")
}

/// What connects to the server from this device: a chain's first.
pub fn dialer(config: &mut Value) -> &mut Value {
    let first = hop_tag(0);
    let at = config["outbounds"]
        .as_array()
        .and_then(|l| l.iter().position(|o| o["tag"] == first.as_str()))
        .unwrap_or(0);
    &mut config["outbounds"][at]
}

/// The server a link points at. A chain's is the first, which is the one
/// connected to from here.
pub fn server(raw_link: &str) -> Result<(String, u16), String> {
    if chain::is_link(raw_link) {
        return server(&chain::parse(raw_link)?[0]);
    }
    if ssh::is_link(raw_link) {
        return ssh::parse(raw_link).map(|l| (l.host, l.port));
    }
    if crate::wireguard::is_link(raw_link) {
        return crate::wireguard::parse_link(raw_link).map(|w| (w.host, w.port));
    }
    if whole::is_link(raw_link) {
        return whole::server(raw_link);
    }
    parse_link(raw_link).map(|l| (l.host, l.port))
}

/// Leonida's own connections to the server go around the tunnel.
pub fn go_direct(config: &mut Value, server: &str) {
    let own =
        json!({ "type": "field", "inboundTag": ["tun"], "ip": [server], "outboundTag": "direct" });
    first(config, own);
}

/// Have an outbound connect to its server at this address, rather than look
/// its name up.
fn reach_at(out: &mut Value, server: &str) {
    let out = &mut out["settings"];
    for list in ["vnext", "servers"] {
        if let Some(s) = out.get_mut(list).and_then(|l| l.get_mut(0)) {
            s["address"] = json!(server);
        }
    }
    // Hysteria's is right there, and so can the others' be.
    if out["address"].is_string() && out.get("port").is_some() {
        out["address"] = json!(server);
    }
    // WireGuard's server is its peer's endpoint.
    if let Some(peer) = out.get_mut("peers").and_then(|l| l.get_mut(0))
        && let Some(port) = peer["endpoint"]
            .as_str()
            .and_then(|e| e.rsplit_once(':'))
            .map(|(_, p)| p.to_string())
    {
        peer["endpoint"] = json!(format!("{server}:{port}"));
    }
}

/// The same for a whole config.
#[cfg(desktop)]
pub fn pin(config: &mut Value, server: &str) {
    reach_at(dialer(config), server);
}

/// Make a `config` also take traffic from a network adapter, for apps that
/// don't follow the system proxy. `server` is the profile's server as an IP
/// address: while the tunnel is up, looking up its name would need the
/// tunnel.
pub fn tunnel(config: &mut Value, settings: &Settings, server: Option<&str>) {
    let out = dialer(config);
    if out["protocol"] == "socks" && out["settings"]["servers"][0]["address"] == "127.0.0.1" {
        // One of `ways`: it's Leonida that connects to the server, which has
        // to go around the tunnel.
        if let Some(server) = server {
            go_direct(config, server);
        }
    } else if let Some(server) = server {
        reach_at(out, server);
    }

    let defaults = Settings::default().dns;
    let dns = if settings.dns.is_empty() {
        &defaults
    } else {
        &settings.dns
    };
    let mut inbound = json!({ "tag": "tun", "protocol": "tun" });
    if cfg!(target_os = "android") {
        // Android's VPN made the tunnel, routes and all, and its name servers
        // are answered here. Leonida's own traffic, xray's included, goes
        // around it.
        // A name, so xray doesn't list the phone's interfaces to pick one:
        // Android doesn't let apps do that.
        inbound["settings"] = json!({ "name": "tun0", "mtu": settings.mtu });
        inbound["sniffing"] = json!({ "enabled": true, "destOverride": ["http", "tls", "quic"] });
    } else if cfg!(windows) {
        // Names are looked up through the tunnel, and IPv6 is off while it's
        // up, so neither goes around it.
        inbound["settings"] = json!({
            "name": "Leonida",
            "mtu": settings.mtu,
            "gateway": ["172.19.83.1/30"],
            "dns": dns,
            "autoSystemRoutingTable": ["0.0.0.0/0"],
            "autoOutboundsInterface": "auto",
            "autoSystemWfpBlockLeak": ["dns", "misconfigtun"],
        });
        // Apps have the address already, so the name is only for rules.
        inbound["sniffing"] = json!({ "enabled": settings.sniff, "destOverride": ["http", "tls", "quic"], "routeOnly": true });
    } else {
        inbound["settings"] = json!({
            "mtu": settings.mtu,
            "gateway": ["172.19.83.1/30", "fdfe:4c45:4f4e::1/126"],
            "autoSystemRoutingTable": ["0.0.0.0/0", "::/0"],
            "autoOutboundsInterface": "auto",
        });
        // The system's own name servers can give false addresses. The helper
        // sees to it that they aren't asked, see `names`.
        inbound["sniffing"] = json!({ "enabled": true, "destOverride": ["http", "tls", "quic"] });
        if cfg!(target_os = "linux") {
            inbound["settings"]["name"] = json!("leonida0");
        }
    }
    if let Some(l) = config["inbounds"].as_array_mut() {
        l.push(inbound);
    }

    // Answer names here, asking the name servers over TCP through the server.
    // Passed on as they come they're UDP, which not every server carries, and
    // without names nothing works.
    if let Some(l) = config["outbounds"].as_array_mut() {
        l.push(json!({
            "tag": "dns", "protocol": "dns",
            "settings": { "rewriteNetwork": "tcp", "rules": [
                { "action": "hijack", "qType": "1,28" },
                { "action": "direct" },
            ] },
            "streamSettings": { "sockopt": { "dialerProxy": "proxy" } },
        }));
    }
    if config.get("dns").is_none() {
        look_up(config, over_tcp(settings));
    }
    // Windows looks names up on behalf of apps, so this can't be per app.
    let names =
        json!({ "type": "field", "inboundTag": ["tun"], "port": "53", "outboundTag": "dns" });
    first(config, names);

    if let Some(rules) = config["routing"]["rules"].as_array_mut() {
        rules.extend(app_rules(settings));
    }
}

/// A way into a running proxy for a tunnel that's started later: a SOCKS port
/// of its own on localhost, with a password as any program may connect there.
#[cfg(desktop)]
#[derive(Clone)]
pub struct Door {
    pub port: u16,
    pub password: String,
}

/// Have a `config` listen for a tunnel that may come later.
#[cfg(desktop)]
pub fn door(config: &mut Value) -> Option<Door> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).ok()?;
    let door = Door {
        port: listener.local_addr().ok()?.port(),
        password: bytes.iter().map(|b| format!("{b:02x}")).collect(),
    };
    config["inbounds"].as_array_mut()?.push(json!({
        "tag": "door", "listen": "127.0.0.1", "port": door.port, "protocol": "socks",
        "settings": { "udp": true, "auth": "password",
            "accounts": [{ "user": "leonida", "pass": door.password }] },
        // Names are only for its rules, as the tunnel found them out already.
        "sniffing": { "enabled": true, "destOverride": ["http", "tls", "quic"], "routeOnly": true },
    }));
    // The tunnel has the same rules, and sends what goes around the server out
    // itself. From here it would come back into the tunnel whenever xray can't
    // tell which program something is from.
    let inside = json!({ "type": "field", "inboundTag": ["door"], "outboundTag": "proxy" });
    first(config, inside);
    Some(door)
}

/// A tunnel that passes everything on to the proxy that's running, so what's
/// connected through that stays. `servers` are the addresses of the proxy's
/// server, by name, and `dns` the name servers the proxy uses, if it has its
/// own.
#[cfg(desktop)]
pub fn beside(
    settings: &Settings,
    door: &Door,
    servers: &[(String, std::net::Ipv4Addr)],
    dns: &Value,
) -> Value {
    let mut c = json!({
        "log": { "loglevel": settings.log_level },
        "inbounds": [],
        "outbounds": [
            { "tag": "proxy", "protocol": "socks", "settings": { "servers": [{
                "address": "127.0.0.1", "port": door.port,
                "users": [{ "user": "leonida", "pass": door.password }],
            }] } },
            { "tag": "direct", "protocol": "freedom" },
            { "tag": "block", "protocol": "blackhole" }
        ],
        "routing": { "domainStrategy": strategy(settings), "rules": rules(settings) }
    });
    tunnel(&mut c, settings, None);
    if dns.is_array() {
        c["dns"]["servers"] = dns.clone();
    }
    for (name, ip) in servers {
        // The proxy may look its server up again, which can't wait for itself.
        c["dns"]["hosts"][name] = json!(ip.to_string());
    }
    // What's open to the server stays on the network it's on.
    let ips: Vec<_> = servers.iter().map(|(_, ip)| *ip).collect();
    if let Some(inbound) = c["inbounds"][0]["settings"]["autoSystemRoutingTable"].as_array_mut() {
        inbound.retain(|r| r != "0.0.0.0/0");
        inbound.extend(all_but(&ips).into_iter().map(Value::from));
    }
    // What the proxy lets go around the server, and OpenVPN's own.
    let xray = crate::engine::xray_path()
        .ok()
        .and_then(|p| Some(p.file_stem()?.to_str()?.to_string()))
        .unwrap_or_else(|| "xray".into());
    let own = json!({ "type": "field", "inboundTag": ["tun"], "process": [xray, "openvpn"], "outboundTag": "direct" });
    first(&mut c, own);
    c
}

/// Networks that together are every IPv4 address but these. Without 0.0.0.0/8,
/// which nobody has: a Mac takes a network that starts there for the default
/// route, which has to stay the real one.
#[cfg(desktop)]
fn all_but(ips: &[std::net::Ipv4Addr]) -> Vec<String> {
    if ips.is_empty() {
        return vec!["0.0.0.0/0".into()];
    }
    let mut left: Vec<(u32, u32)> = (0..8).map(|i| (1 << (24 + i), 8 - i)).collect();
    for ip in ips {
        let ip = u32::from(*ip);
        let mask = |bits: u32| u32::MAX.checked_shl(32 - bits).unwrap_or(0);
        let Some(at) = left.iter().position(|(net, bits)| ip & mask(*bits) == *net) else {
            continue;
        };
        let (_, bits) = left.swap_remove(at);
        // At each step the half without it stays.
        for bits in bits + 1..=32 {
            left.push(((ip ^ (1 << (32 - bits))) & mask(bits), bits));
        }
    }
    left.sort_unstable();
    let name = |(net, bits)| format!("{}/{bits}", std::net::Ipv4Addr::from(net));
    left.into_iter().map(name).collect()
}

/// The last rules of a `tunnel`: which apps on this computer go through the
/// server. On a phone Android's VPN only takes in the apps that should.
pub fn app_rules(settings: &Settings) -> Vec<Value> {
    if cfg!(target_os = "android") {
        return Vec::new();
    }
    let apps: Vec<&str> = settings.apps.iter().map(|a| a.id.as_str()).collect();
    let rule = |out: &str, key: &str, value: Value| {
        let mut r = json!({ "type": "field", "inboundTag": ["tun"], "outboundTag": out });
        r[key] = value;
        r
    };
    let rest = || rule("direct", "network", json!("tcp,udp"));
    match settings.mode {
        Mode::Only if apps.is_empty() => vec![rest()],
        Mode::Only => vec![rule("proxy", "process", json!(apps)), rest()],
        Mode::Except if !apps.is_empty() => vec![rule("direct", "process", json!(apps))],
        // Changed to while connected: only what follows the system proxy.
        Mode::Proxy => vec![rest()],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::App;

    #[cfg(desktop)]
    #[test]
    fn a_tunnel_comes_beside_a_running_proxy() {
        assert_eq!(all_but(&[]), ["0.0.0.0/0"]);
        let ip = std::net::Ipv4Addr::new(203, 0, 113, 7);
        let near = std::net::Ipv4Addr::new(203, 0, 113, 6);
        let nets = all_but(&[ip, near, ip]);
        let has = |ip: std::net::Ipv4Addr| {
            nets.iter()
                .filter(|n| {
                    let (net, bits) = n.split_once('/').unwrap();
                    let net = u32::from(net.parse::<std::net::Ipv4Addr>().unwrap());
                    let shift = 32 - bits.parse::<u32>().unwrap();
                    u32::from(ip) >> shift == net >> shift
                })
                .count()
        };
        assert_eq!((has(ip), has(near)), (0, 0));
        for other in [
            [203, 0, 113, 5],
            [203, 0, 113, 8],
            [1, 1, 1, 1],
            [255; 4],
            [1, 0, 0, 0],
        ] {
            assert_eq!(has(other.into()), 1, "{other:?}");
        }
        assert_eq!(has([0; 4].into()), 0);

        let settings = Settings {
            mode: Mode::All,
            ..Settings::default()
        };
        let mut main = config("socks://127.0.0.1:9#t").unwrap();
        let door = door(&mut main).unwrap();
        assert_eq!(main["routing"]["rules"][0]["inboundTag"][0], "door");
        let c = beside(&settings, &door, &[("a.example".into(), ip)], &Value::Null);
        assert_eq!(c["dns"]["hosts"]["a.example"], "203.0.113.7");
        assert_eq!(c["routing"]["rules"][0]["outboundTag"], "direct");
        let all = |c: &Value| c.to_string().contains("\"0.0.0.0/0\"");
        assert!(!all(&c) && all(&beside(&settings, &door, &[], &Value::Null)));
        let to = &c["outbounds"][0]["settings"]["servers"][0];
        let from = main["inbounds"].as_array().unwrap().last().unwrap();
        assert_eq!(to["port"], from["port"]);
        assert_eq!(to["users"][0], from["settings"]["accounts"][0]);
    }

    fn config(raw: &str) -> Result<Value, String> {
        super::config(raw, &Settings::default())
    }

    #[test]
    fn through_a_phone() {
        let c = super::config(
            "socks://ali:p%40ss@192.168.43.1:10810#Germany%20via%20Pixel",
            &Settings::default(),
        )
        .unwrap();
        let out = &c["outbounds"][0];
        assert_eq!(out["protocol"], "socks");
        assert_eq!(out["settings"]["servers"][0]["address"], "192.168.43.1");
        assert_eq!(out["settings"]["servers"][0]["users"][0]["pass"], "p@ss");
        let p = crate::profile::parse("socks://192.168.43.1:10810#Phone", "p1".into()).unwrap();
        assert_eq!(
            (p.host.as_deref(), p.port, p.name.as_str()),
            (Some("192.168.43.1"), Some(10810), "Phone")
        );
    }

    #[test]
    fn sorts_sites_and_addresses() {
        let list = [
            "*.ir",
            "https://a.example/x",
            "10.0.0.0/8",
            "2001:db8::1",
            "geoip:ir",
            "keyword:video",
            "b.example:8080",
            " ",
        ];
        let (sites, ips) = targets(&list.map(String::from));
        assert_eq!(
            sites,
            [
                "domain:ir",
                "domain:a.example",
                "keyword:video",
                "domain:b.example"
            ]
        );
        assert_eq!(ips, ["10.0.0.0/8", "2001:db8::1", "geoip:ir"]);
    }

    #[test]
    fn apps_can_change_while_connected() {
        let mut s = Settings {
            apps: vec![App {
                id: "firefox".into(),
                name: "Firefox".into(),
                icon: None,
            }],
            ..Default::default()
        };
        let outs = |s: &Settings| {
            app_rules(s)
                .iter()
                .map(|r| r["outboundTag"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        for (mode, expected) in [
            (Mode::All, vec![]),
            (Mode::Only, vec!["proxy", "direct"]),
            (Mode::Except, vec!["direct"]),
            (Mode::Proxy, vec!["direct"]),
        ] {
            s.mode = mode;
            assert_eq!(outs(&s), expected);
        }
        // They come last, so the ones before them can be kept.
        s.mode = Mode::Only;
        let mut c = super::config("vless://id@h.example:443?type=tcp#x", &s).unwrap();
        tunnel(&mut c, &s, None);
        let rules = c["routing"]["rules"].as_array().unwrap();
        assert_eq!(rules[rules.len() - 2..], app_rules(&s)[..]);
        count(&mut c, "127.0.0.1:1", true);
        assert_eq!(c["api"]["services"][1], "RoutingService");
    }

    fn everything() -> Settings {
        Settings {
            share: true,
            share_user: "u".into(),
            share_password: "p".into(),
            country: "ir".into(),
            block_ads: true,
            block_quic: true,
            block_bittorrent: true,
            direct: vec!["a.example".into(), "192.0.2.0/24".into()],
            tunneled: vec!["b.example".into()],
            blocked: vec!["keyword:ads".into()],
            mux: true,
            fragment: true,
            fingerprint: "firefox".into(),
            domain_strategy: "IPIfNonMatch".into(),
            ..Default::default()
        }
    }

    #[test]
    fn only_some_addresses() {
        let link = "vless://id@h.example:443?security=tls#x";
        let with = |mode: &str| {
            let s = Settings {
                ranges_mode: mode.into(),
                ranges: vec!["10.0.0.0/8".into()],
                lan_direct: true,
                ..Default::default()
            };
            super::config(link, &s).unwrap()["routing"].clone()
        };
        let direct = |r: &Value, ip: &str| {
            r["rules"].as_array().unwrap().iter().any(|r| {
                r["outboundTag"] == "direct"
                    && r["ip"]
                        .as_array()
                        .is_some_and(|l| l.iter().any(|x| x == ip))
            })
        };
        let only = with("only");
        assert_eq!(only["domainStrategy"], "IPOnDemand");
        // The local network doesn't take back what was chosen.
        assert!(!direct(&only, "10.0.0.0/8"));
        assert!(direct(&only, "128.0.0.0/1") && direct(&only, "::/0"));
        let except = with("except");
        assert!(direct(&except, "10.0.0.0/8") && !direct(&except, "128.0.0.0/1"));
        assert_eq!(with("")["domainStrategy"], "AsIs");
    }

    #[test]
    fn knows_what_is_encrypted() {
        for (link, fine) in [
            ("vless://id@h.example:443?security=tls", true),
            ("vless://id@h.example:443?security=reality&pbk=x", true),
            ("vless://id@h.example:80?type=ws", false),
            (
                "vless://id@h.example:80?encryption=mlkem768x25519plus.x",
                true,
            ),
            ("trojan://p@h.example:443", true),
            ("trojan://p@h.example:80?security=none", false),
            ("ss://bm9uZTpw@h.example:80", false),
            ("ss://YWVzLTI1Ni1nY206cA==@h.example:80", true),
            ("hysteria2://p@h.example:443", true),
        ] {
            assert_eq!(encrypted(link), Some(fine), "{link}");
        }
    }

    #[test]
    fn a_phone_leaves_no_door_open() {
        let mut c = config("vless://id@h.example:443?security=tls#x").unwrap();
        lock(&mut c);
        check_ports(&mut c).unwrap();
        count(&mut c, "unix:///data/x/stats.sock", false);
        let inbounds = c["inbounds"].as_array().unwrap();
        assert_eq!(inbounds.len(), 4);
        for i in inbounds {
            let file = i["listen"].as_str().unwrap().starts_with('/');
            let pass = i["settings"]["accounts"][0]["pass"].as_str();
            assert!(file || pass.is_some_and(|p| p.len() == 32), "{i}");
        }
        assert_eq!(c["api"]["listen"], Value::Null);
        assert_eq!(c["routing"]["rules"][0]["outboundTag"], "api");
    }

    #[test]
    fn checks_go_their_own_way() {
        let mut c = config("vless://id@h.example:443?security=tls#x").unwrap();
        let (through, around) = check_ports(&mut c).unwrap();
        assert_ne!(through, around);
        let rules = c["routing"]["rules"].as_array().unwrap();
        let out = |tag: &str| {
            let r = rules[..2].iter().find(|r| r["inboundTag"][0] == tag);
            r.unwrap()["outboundTag"].clone()
        };
        assert_eq!(
            (out("check"), out("around")),
            (json!("proxy"), json!("direct"))
        );
    }

    #[test]
    fn everything_turned_on() {
        let c = super::config(
            "vless://id@h.example:443?type=ws&security=tls#x",
            &everything(),
        )
        .unwrap();
        let o = &c["outbounds"][0];
        assert_eq!(o["mux"]["concurrency"], 8);
        assert_eq!(o["streamSettings"]["tlsSettings"]["fingerprint"], "firefox");
        assert_eq!(
            o["streamSettings"]["finalmask"]["tcp"][0]["type"],
            "fragment"
        );
        assert_eq!(c["inbounds"][2]["port"], 10810);
        // Looked up inside, as addresses are compared too.
        assert_eq!(c["routing"]["rules"][0]["inboundTag"][0], "names");
        assert_eq!(c["routing"]["rules"][1]["outboundTag"], "block");
        // This flow can't be shared.
        let c = super::config(
            "vless://id@h.example:443?security=reality&flow=xtls-rprx-vision#x",
            &everything(),
        )
        .unwrap();
        assert!(c["outbounds"][0].get("mux").is_none());
    }

    fn vpn() -> openvpn::Tunnel {
        openvpn::Tunnel {
            adapter: "tun0".into(),
            dns: vec!["10.1.0.1".into()],
            networks: vec!["10.1.0.0/24".into()],
        }
    }

    #[test]
    fn over_openvpn() {
        let mut settings = Settings {
            mode: Mode::Only,
            ..Default::default()
        };
        settings.apps.push(App {
            id: "curl".into(),
            name: "curl".into(),
            icon: None,
        });
        let mut c = over(&vpn(), &settings);
        assert_eq!(
            c["outbounds"][0]["streamSettings"]["sockopt"]["interface"],
            "tun0"
        );
        tunnel(&mut c, &settings, None);
        assert_eq!(c["dns"]["servers"], json!(["10.1.0.1"]));
        let rules = c["routing"]["rules"].as_array().unwrap();
        // Names first, then OpenVPN itself, before any of the user's.
        assert_eq!(rules[0]["outboundTag"], "dns");
        assert_eq!(rules[1]["process"][0], "openvpn");
        assert_eq!(rules[2]["inboundTag"][0], "names");
        assert_eq!(rules.last().unwrap()["outboundTag"], "direct");
        let inside = rules.iter().position(|r| r["ip"][0] == "10.1.0.0/24");
        let lan = rules.iter().position(|r| r["ip"][0] == "10.0.0.0/8");
        assert!(inside.unwrap() < lan.unwrap());
    }

    fn tunneled(mode: Mode) -> Value {
        let raw =
            "vless://11111111-2222-3333-4444-555555555555@h.example:443?type=ws&security=tls#x";
        let mut c = config(raw).unwrap();
        let settings = Settings {
            mode,
            apps: vec![App {
                id: "curl".into(),
                name: "curl".into(),
                icon: None,
            }],
            ..Default::default()
        };
        tunnel(&mut c, &settings, Some("192.0.2.1"));
        c
    }

    #[test]
    fn steps_aside_for_another_program() {
        // Fails if something has the port already, which is as good.
        let _l = std::net::TcpListener::bind(("127.0.0.1", 10808));
        let (socks, http) = free_ports(&Settings::default());
        assert_ne!(socks, 10808);
        assert_ne!(socks, http);
        let mut c = tunneled(Mode::All);
        listen(&mut c, (socks, http));
        assert_eq!(c["inbounds"][0]["port"], socks);
        assert_eq!(c["inbounds"][1]["port"], http);
        assert_eq!(c["inbounds"][2]["tag"], "tun");
    }

    #[test]
    fn tunnel_rules() {
        let c = tunneled(Mode::Only);
        let o = &c["outbounds"][0];
        assert_eq!(o["settings"]["vnext"][0]["address"], "192.0.2.1");
        assert!(o["settings"].get("servers").is_none());
        assert_eq!(o["streamSettings"]["wsSettings"]["host"], "h.example");
        assert_eq!(
            o["streamSettings"]["tlsSettings"]["serverName"],
            "h.example"
        );
        let rules = c["routing"]["rules"].as_array().unwrap();
        let [.., only, rest] = rules.as_slice() else {
            panic!()
        };
        assert_eq!(only["process"][0], "curl");
        assert_eq!(only["outboundTag"], "proxy");
        assert_eq!(rest["outboundTag"], "direct");
        let c = tunneled(Mode::Except);
        let last = c["routing"]["rules"].as_array().unwrap().last().unwrap();
        assert_eq!(last["process"][0], "curl");
        assert_eq!(last["outboundTag"], "direct");
        let c = tunneled(Mode::All);
        assert!(!c.to_string().contains("curl"));
    }

    /// What panels put in their links, as Xray itself reads it.
    #[test]
    #[ignore = "needs the bundled xray"]
    fn xray_accepts_what_panels_send() {
        use base64::Engine;
        const ID: &str = "11111111-2222-3333-4444-555555555555";
        let b64 = |v: Value| base64::engine::general_purpose::STANDARD.encode(v.to_string());
        let extra = "%7B%22scMaxEachPostBytes%22%3A1000000%2C%22xPaddingBytes%22%3A%22100-1000%22%2C%22xmux%22%3A%7B%22maxConcurrency%22%3A%2216-32%22%7D%2C%22downloadSettings%22%3A%7B%22address%22%3A%22d.example%22%2C%22port%22%3A443%2C%22network%22%3A%22xhttp%22%2C%22security%22%3A%22tls%22%2C%22tlsSettings%22%3A%7B%22allowInsecure%22%3Atrue%7D%2C%22xhttpSettings%22%3A%7B%22path%22%3A%22%2F%22%7D%7D%7D";
        let whole = json!([{ "remarks": "w", "outbounds": [
            { "tag": "proxy", "protocol": "trojan", "mux": { "enabled": true, "concurrency": 4, "xudpConcurrency": 8, "xudpProxyUDP443": "skip" },
              "settings": { "servers": [{ "address": "a.example", "port": 443, "password": "p" }] },
              "streamSettings": { "network": "ws", "security": "tls", "tlsSettings": { "allowInsecure": true }, "sockopt": { "dialerProxy": "f" } } },
            { "tag": "f", "protocol": "freedom", "settings": {
                "fragment": { "packets": "tlshello", "length": "10-20", "interval": "10-20" },
                "noises": [{ "type": "rand", "packet": "10-20", "delay": "10-16" }, { "type": "base64", "packet": "AAAA", "delay": 5 }, { "type": "str", "packet": "hi" }] } },
        ] }]);
        let mut n = 0;
        let whole = crate::profile::parse_many(&whole.to_string(), || {
            n += 1;
            n.to_string()
        })
        .unwrap();
        let links = [
            format!(
                "vless://{ID}@h.example:443?type=xhttp&mode=auto&security=tls&path=%2F&extra={extra}#x"
            ),
            format!(
                "vless://{ID}@h.example:443?type=ws&security=tls&heartbeatPeriod=10&fragment=100-200,10-20,tlshello&ech=AAAA&cs=TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256#x"
            ),
            format!(
                "vless://{ID}@h.example:443?type=grpc&mode=multi&authority=a.b&serviceName=s&security=tls#x"
            ),
            format!(
                "vless://{ID}@h.example:443?type=kcp&headerType=wechat-video&seed=s&mtu=1300&tti=40#x"
            ),
            format!(
                "vless://{ID}@h.example:443?type=tcp&security=tls&fm=%7B%22tcp%22%3A%5B%7B%22type%22%3A%22fragment%22%2C%22settings%22%3A%7B%22packets%22%3A%221-3%22%2C%22length%22%3A%2210-20%22%2C%22delay%22%3A%225%22%7D%7D%5D%7D#x"
            ),
            "hysteria2://pw@h.example:443,20000-30000?sni=a.b&obfs=salamander&obfs-password=x#x"
                .into(),
            "hysteria2://pw@h.example:443?sni=a.b&mports=20000-30000#x".into(),
            format!(
                "vmess://{}",
                b64(
                    json!({ "v": "2", "add": "h.example", "port": 443, "id": ID, "net": "xhttp", "type": "packet-up", "path": "/", "tls": "tls",
                "extra": { "scMaxEachPostBytes": 1000000, "noGRPCHeader": true } })
                )
            ),
            whole[0].raw.clone(),
        ];
        let on = Settings {
            mux: true,
            fragment: true,
            noise: true,
            fingerprint: "chrome".into(),
            ..Settings::default()
        };
        for link in &links {
            for s in [&Settings::default(), &on] {
                accepted(&super::config(link, s).unwrap(), "leonida-test-panels.json");
            }
        }
        assert_eq!(super::second(&links[0]).as_deref(), Some("d.example"));
        assert_eq!(super::second(&links[1]), None);
        let x = &super::config(&links[7], &on).unwrap()["outbounds"][0]["streamSettings"];
        assert_eq!(x["xhttpSettings"]["mode"], "packet-up");
        assert_eq!(x["xhttpSettings"]["extra"]["noGRPCHeader"], true);
    }

    fn accepted(config: &Value, name: &str) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries");
        let xray = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| {
                let name = p.file_name().unwrap().to_string_lossy();
                name.starts_with("xray-") && !name.ends_with(".version")
            })
            .unwrap();
        let f = std::env::temp_dir().join(name);
        std::fs::write(&f, config.to_string()).unwrap();
        let out = std::process::Command::new(&xray)
            .args(["run", "-test", "-c"])
            .arg(&f)
            .env("XRAY_LOCATION_ASSET", xray.parent().unwrap())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{said}\n{config}");
    }

    /// xray accepts the config. Doesn't start it.
    #[test]
    #[ignore = "needs the bundled xray"]
    fn xray_accepts_the_tunnel() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries");
        let xray = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| {
                let name = p.file_name().unwrap().to_string_lossy();
                name.starts_with("xray-") && !name.ends_with(".version")
            })
            .unwrap();
        let link =
            "vless://11111111-2222-3333-4444-555555555555@h.example:443?type=ws&security=tls#x";
        let mut configs: Vec<Value> = [Mode::All, Mode::Only, Mode::Except].map(tunneled).to_vec();
        for country in ["", "ir", "cn", "ru"] {
            let s = Settings {
                country: country.into(),
                mode: Mode::All,
                ..everything()
            };
            let mut c = super::config(link, &s).unwrap();
            configs.push(c.clone());
            tunnel(&mut c, &s, Some("192.0.2.1"));
            configs.push(c);
            let mut c = over(&vpn(), &s);
            configs.push(c.clone());
            tunnel(&mut c, &s, None);
            configs.push(c);
        }
        for config in configs {
            let f = std::env::temp_dir().join("leonida-test-tunnel.json");
            std::fs::write(&f, config.to_string()).unwrap();
            let out = std::process::Command::new(&xray)
                .args(["run", "-test", "-c"])
                .arg(&f)
                .env("XRAY_LOCATION_ASSET", xray.parent().unwrap())
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stdout)
            );
        }
    }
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

    #[test]
    fn hysteria2() {
        let c = config("hy2://secret@1.2.3.4:443/?sni=vpn.example.com&pinSHA256=ab12&obfs=salamander&obfs-password=pw#h").unwrap();
        let o = &c["outbounds"][0];
        assert_eq!(o["protocol"], "hysteria");
        assert_eq!(o["settings"]["address"], "1.2.3.4");
        let s = &o["streamSettings"];
        assert_eq!(s["hysteriaSettings"]["auth"], "secret");
        assert_eq!(s["tlsSettings"]["pinnedPeerCertSha256"], "ab12");
        assert_eq!(s["finalmask"]["udp"][0]["settings"]["password"], "pw");
    }

    #[test]
    fn a_servers_own_settings_come_first() {
        let on = Settings {
            mux: true,
            fragment: true,
            noise: true,
            ..Settings::default()
        };
        let c = super::config(
            "vless://u@h:443?type=ws&security=tls&fragment=100-200,10-20,1-3",
            &on,
        )
        .unwrap();
        let o = &c["outbounds"][0];
        let cut = o["streamSettings"]["finalmask"]["tcp"].as_array().unwrap();
        assert_eq!(cut.len(), 1);
        assert_eq!(cut[0]["settings"]["length"], "100-200");
        assert_eq!(cut[0]["settings"]["packets"], "1-3");
        assert_eq!(o["mux"]["enabled"], true);
        // Noise is for what goes over UDP, and nothing there is cut up.
        assert!(o["streamSettings"]["finalmask"].get("udp").is_none());
        let c = super::config(
            "hy2://p@h:443,2000-3000?obfs=salamander&obfs-password=x",
            &on,
        );
        let s = &c.unwrap()["outbounds"][0]["streamSettings"]["finalmask"];
        assert_eq!(s["udp"][0]["type"], "salamander");
        assert_eq!(s["udp"][1]["type"], "noise");
        assert_eq!(s["quicParams"]["udpHop"]["ports"], "443,2000-3000");
        assert!(s.get("tcp").is_none());
        let p = crate::profile::parse("hy2://p@h:443,2000-3000?sni=a.b#n", "1".into()).unwrap();
        assert_eq!((p.host.as_deref(), p.port), (Some("h"), Some(443)));
        // XTLS can't be shared.
        let c = super::config("vless://u@h:443?security=tls&flow=xtls-rprx-vision", &on);
        assert!(c.unwrap()["outbounds"][0].get("mux").is_none());
    }

    #[test]
    fn mkcp_and_pinned_certificates() {
        let c = config("vless://u@h:1?type=kcp&headerType=wechat-video&seed=s").unwrap();
        let s = &c["outbounds"][0]["streamSettings"];
        assert_eq!(s["kcpSettings"]["header"]["type"], "wechat-video");
        assert_eq!(s["kcpSettings"]["seed"], "s");
        let c = config("trojan://p@h:1?security=tls&sni=a.b&pcs=cd34&allowInsecure=1").unwrap();
        let t = &c["outbounds"][0]["streamSettings"]["tlsSettings"];
        assert_eq!(t["pinnedPeerCertSha256"], "cd34");
        assert!(t.get("allowInsecure").is_none());
    }
}
