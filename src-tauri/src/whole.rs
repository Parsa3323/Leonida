//! Servers that panels send as whole Xray configs rather than links, as
//! Marzban, 3x-ui, PasarGuard and Remnawave can. Only these can say what a
//! server's mux, fragments, noise and second hop are.
//!
//! `xray://` and what's needed of the config in base64: its way out, then what
//! that goes through, up to the one that connects from here. Rules, ports and
//! name servers are the person's own, so the config's are left out, and so is
//! everything that could read or write this device's files.

use crate::profile::{Kind, Profile, decode_b64, percent_decode};
use base64::Engine;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};

const BAD: &str = "This Xray config has no server Leonida can use";
/// Ways out that aren't servers.
const NOT_SERVERS: &[&str] = &["freedom", "blackhole", "dns", "loopback"];
const SERVERS: &[&str] = &[
    "vless",
    "vmess",
    "trojan",
    "shadowsocks",
    "socks",
    "http",
    "hysteria",
    "wireguard",
];
/// How far one may go through another.
const MOST: usize = 5;
/// Servers one config may pick from.
const MOST_PICKED: usize = 50;

pub fn is_link(raw: &str) -> bool {
    raw.get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("xray://"))
}

/// A config or a list of them, if that's what this text is.
pub fn configs(text: &str) -> Option<Vec<Value>> {
    if !text.starts_with(['{', '[']) {
        return None;
    }
    let all = match serde_json::from_str(text).ok()? {
        Value::Array(all) => all,
        one => vec![one],
    };
    all.iter().any(|c| c["outbounds"].is_array()).then_some(all)
}

fn to_link(outbounds: &[Value], name: &str) -> String {
    let all = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json!(outbounds).to_string());
    format!(
        "xray://{all}#{}",
        utf8_percent_encode(name, NON_ALPHANUMERIC)
    )
}

/// The way out first, then what it goes through. The last connects from here.
pub fn outbounds(raw: &str) -> Result<Vec<Value>, String> {
    let body = raw.trim().get(7..).ok_or(BAD)?;
    let body = body.split('#').next().unwrap_or(body);
    let mut all: Vec<Value> = decode_b64(body)
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or(BAD)?;
    if all.is_empty() || all.len() > MOST || !all.iter().all(is_server) {
        return Err(BAD.into());
    }
    // A link can come from anyone, not only from `profiles`.
    for o in &mut all {
        clean(o);
        if let Some(look) = o.pointer_mut("/streamSettings/finalmask") {
            *look = crate::xray::looks(look)?;
        }
    }
    Ok(all)
}

pub fn name(raw: &str) -> Option<String> {
    let (_, name) = raw.split_once('#')?;
    Some(percent_decode(name)).filter(|n| !n.is_empty())
}

fn is_server(o: &Value) -> bool {
    o["protocol"].as_str().is_some_and(|p| SERVERS.contains(&p)) && address(o).is_some()
}

/// Where an outbound connects to.
fn address(o: &Value) -> Option<(String, u16)> {
    let s = &o["settings"];
    let port = |v: &Value| {
        let n = v.as_u64().or_else(|| v.as_str()?.parse().ok());
        n.and_then(|n| u16::try_from(n).ok())
    };
    for at in [&s["vnext"][0], &s["servers"][0], s] {
        if let (Some(host), Some(port)) = (at["address"].as_str(), port(&at["port"])) {
            return Some((host.to_string(), port));
        }
    }
    let (host, port) = s["peers"][0]["endpoint"].as_str()?.rsplit_once(':')?;
    Some((host.trim_matches(['[', ']']).into(), port.parse().ok()?))
}

/// The server connected to from here.
pub fn server(raw: &str) -> Result<(String, u16), String> {
    let all = outbounds(raw)?;
    all.last().and_then(address).ok_or_else(|| BAD.into())
}

pub fn encrypted(raw: &str) -> Option<bool> {
    let all = outbounds(raw).ok()?;
    let o = all.last()?;
    let s = &o["settings"];
    let tls = matches!(
        o["streamSettings"]["security"].as_str(),
        Some("tls" | "reality")
    );
    // Either way of writing it: in a list, or right there.
    let said = |list: &str, key: &str| {
        let user = &s[list][0]["users"][0];
        let found = user.get(key).or(s[list][0].get(key)).or(s.get(key));
        found.and_then(Value::as_str).unwrap_or("").to_string()
    };
    Some(
        tls || match o["protocol"].as_str()? {
            "hysteria" | "wireguard" => true,
            "vless" => !matches!(said("vnext", "encryption").as_str(), "" | "none"),
            "vmess" => !matches!(said("vnext", "security").as_str(), "none" | "zero"),
            "shadowsocks" => !matches!(said("servers", "method").as_str(), "none" | "plain"),
            _ => false,
        },
    )
}

/// Over UDP, where no answer to a plain connect says nothing.
pub fn over_udp(raw: &str) -> bool {
    outbounds(raw).is_ok_and(|all| {
        all.last().is_some_and(|o| {
            matches!(o["protocol"].as_str(), Some("hysteria" | "wireguard"))
                || matches!(
                    o["streamSettings"]["network"].as_str(),
                    Some("kcp" | "mkcp" | "hysteria")
                )
        })
    })
}

/// Takes out what has no business in a server's settings: files of this
/// device, and which of its networks or marks to use.
fn clean(o: &mut Value) {
    if let Some(o) = o.as_object_mut() {
        o.remove("sendThrough");
        o.remove("proxySettings");
    }
    if let Some(s) = o.get_mut("streamSettings") {
        clean_stream(s);
    }
}

fn clean_stream(s: &mut Value) {
    const SOCKOPT: &[&str] = &[
        "domainStrategy",
        "happyEyeballs",
        "tcpCongestion",
        "tcpFastOpen",
        "tcpKeepAliveIdle",
        "tcpKeepAliveInterval",
        "tcpMaxSeg",
        "tcpMptcp",
        "tcpNoDelay",
        "tcpUserTimeout",
        "tcpWindowClamp",
    ];
    for kind in ["tlsSettings", "realitySettings"] {
        if let Some(t) = s.get_mut(kind).and_then(Value::as_object_mut) {
            // Xray refuses a config with the last one.
            for key in ["certificates", "masterKeyLog", "allowInsecure"] {
                t.remove(key);
            }
        }
    }
    if let Some(o) = s.get_mut("sockopt").and_then(Value::as_object_mut) {
        o.retain(|k, _| SOCKOPT.contains(&k.as_str()));
    }
    for kind in ["xhttpSettings", "splithttpSettings"] {
        for down in ["/downloadSettings", "/extra/downloadSettings"] {
            if let Some(d) = s.get_mut(kind).and_then(|x| x.pointer_mut(down)) {
                clean_stream(d);
            }
        }
    }
}

/// XHTTP's extra settings from a link, which can have a server of its own for
/// what comes down.
pub fn clean_extra(extra: &mut Value) {
    if let Some(d) = extra.get_mut("downloadSettings") {
        clean_stream(d);
    }
}

/// What a fragment or noise "freedom" that a server goes through does is a
/// layer of the server's own now.
fn take_in(o: &mut Value, freedom: &Value) {
    let s = &freedom["settings"];
    let f = &s["fragment"];
    if f.is_object() {
        add_layer(
            o,
            "tcp",
            json!({ "type": "fragment", "settings": {
                "packets": f["packets"], "length": f["length"],
                "delay": f.get("interval").or(f.get("delay")),
                "maxSplit": f.get("maxSplit").cloned().unwrap_or(json!("0")),
            } }),
        );
    }
    let noises: Vec<Value> = s["noises"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(noise)
        .collect();
    if !noises.is_empty() {
        add_layer(
            o,
            "udp",
            json!({ "type": "noise", "settings": { "noise": noises } }),
        );
    }
}

/// One of `freedom`'s noises, as the layer writes it.
fn noise(n: &Value) -> Option<Value> {
    let packet = n["packet"].as_str()?;
    let delay = n.get("delay").cloned().unwrap_or(json!("0"));
    Some(match n["type"].as_str()? {
        "rand" => json!({ "rand": packet, "delay": delay }),
        kind @ ("str" | "hex" | "base64") => {
            json!({ "type": kind, "packet": packet, "delay": delay })
        }
        _ => return None,
    })
}

/// Adds a layer, unless the server has one of that kind.
pub fn add_layer(o: &mut Value, over: &str, layer: Value) {
    let has = &o["streamSettings"]["finalmask"][over];
    let same = |l: &Vec<Value>| l.iter().any(|m| m["type"] == layer["type"]);
    if has.as_array().is_some_and(same) {
        return;
    }
    let mut all = has.as_array().cloned().unwrap_or_default();
    all.push(layer);
    o["streamSettings"]["finalmask"][over] = json!(all);
}

/// A server and what it goes through, from its config.
fn way(all: &[Value], first: &Value) -> Option<Vec<Value>> {
    let mut way = Vec::new();
    let mut at = first.clone();
    loop {
        let next = at["streamSettings"]["sockopt"]["dialerProxy"]
            .as_str()
            .or(at["proxySettings"]["tag"].as_str())
            .filter(|t| !t.is_empty())
            .and_then(|t| all.iter().find(|o| o["tag"] == t))
            .cloned();
        if !is_server(&at) || way.len() == MOST {
            return None;
        }
        if let Some(n) = next.as_ref().filter(|n| n["protocol"] == "freedom") {
            take_in(&mut at, n);
        }
        clean(&mut at);
        way.push(at);
        match next {
            Some(n) if n["protocol"] != "freedom" => at = n,
            _ => return Some(way),
        }
    }
}

/// The servers a config picks from by itself, by its balancer.
fn picks(config: &Value) -> Vec<&Value> {
    let Some(all) = config["outbounds"].as_array() else {
        return Vec::new();
    };
    let of = config["routing"]["balancers"].as_array();
    let starts: Vec<&str> = of
        .into_iter()
        .flatten()
        .filter_map(|b| b["selector"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    all.iter()
        .filter(|o| {
            let tag = o["tag"].as_str().unwrap_or("");
            starts.iter().any(|s| tag.starts_with(s)) && is_server(o)
        })
        .take(MOST_PICKED)
        .collect()
}

/// The profile of one config. One that picks from several servers becomes a
/// smart server that does.
pub fn profile(config: &Value, next: &mut impl FnMut() -> String) -> Result<Profile, String> {
    let all = config["outbounds"].as_array().ok_or(BAD)?;
    let name = config["remarks"]
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    let one = |first: &Value, name: Option<&str>, id: String| {
        let link = to_link(&way(all, first).ok_or(BAD)?, name.unwrap_or(""));
        crate::profile::parse(&link, id)
    };
    let several = picks(config);
    if several.len() > 1 {
        let id = next();
        let mut members = Vec::new();
        for o in several {
            if let Ok(mut m) = one(o, o["tag"].as_str(), next()) {
                m.panel_server = Some(members.len() as i64);
                members.push(m);
            }
        }
        if !members.is_empty() {
            let servers: Vec<usize> = (0..members.len()).collect();
            let flow = serde_json::from_value(json!({
                "nodes": [
                    { "id": "start", "type": "connected" },
                    { "id": "pick", "type": "connect", "servers": servers, "how": "fastest" },
                ],
                "edges": [{ "from": "start", "out": "next", "to": "pick" }],
            }))
            .map_err(|e| e.to_string())?;
            return Ok(Profile {
                name: name.unwrap_or("Fastest server").into(),
                // By its servers, so it stays the same one after a refresh.
                raw: format!("smart://{}", name.unwrap_or("fastest")),
                protocol: "smart".into(),
                kind: Kind::V2ray,
                host: None,
                port: None,
                smart: Some(Box::new(crate::smart::Smart { flow, members })),
                id,
                subscription_id: None,
                panel_server: None,
                panel_updates: false,
                panel_icon: None,
                panel_no_share: false,
                paired_device: None,
            });
        }
    }
    // The first is where Xray itself sends what no rule is about.
    let first = all.iter().find(|o| {
        o["protocol"]
            .as_str()
            .is_some_and(|p| !NOT_SERVERS.contains(&p))
    });
    one(first.ok_or(BAD)?, name, next())
}

/// What `parse` makes of a link here: its name, protocol, host and port.
pub fn about(raw: &str) -> Result<(Option<String>, String, String, u16), String> {
    let all = outbounds(raw)?;
    let protocol = match all[0]["protocol"].as_str().unwrap_or("") {
        "shadowsocks" => "ss",
        "hysteria" => "hysteria2",
        p => p,
    };
    let (host, port) = server(raw)?;
    Ok((name(raw), protocol.into(), host, port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::parse_many;
    use crate::settings::Settings;

    fn ids() -> impl FnMut() -> String {
        let mut n = 0;
        move || {
            n += 1;
            n.to_string()
        }
    }

    fn vless(tag: &str, host: &str, stream: Value) -> Value {
        json!({ "tag": tag, "protocol": "vless", "streamSettings": stream, "settings": { "vnext": [{
            "address": host, "port": 443, "users": [{ "id": "b831381d-6324-4d53-ad4f-8cda48b30811", "encryption": "none" }] }] } })
    }

    /// As Marzban writes them.
    #[test]
    fn a_marzban_config_keeps_its_mux_and_fragment() {
        let mut server = vless(
            "proxy",
            "a.example",
            json!({ "network": "ws", "security": "tls", "wsSettings": { "path": "/x" },
                "tlsSettings": { "serverName": "s.example", "allowInsecure": false },
                "sockopt": { "dialerProxy": "dialer", "interface": "eth0" } }),
        );
        server["mux"] = json!({ "enabled": true, "concurrency": 4, "xudpConcurrency": 16 });
        let body = json!([{ "remarks": "DE 1", "inbounds": [{ "port": 1 }], "routing": { "rules": [] },
            "outbounds": [server,
                { "tag": "dialer", "protocol": "freedom", "settings": {
                    "fragment": { "packets": "1-3", "length": "10-20", "interval": "5" },
                    "noises": [{ "type": "rand", "packet": "10-20", "delay": "10-16" }] } },
                { "tag": "direct", "protocol": "freedom" }] }]);
        let found = parse_many(&body.to_string(), ids()).unwrap();
        assert_eq!(found.len(), 1);
        let p = &found[0];
        assert_eq!((p.name.as_str(), p.protocol.as_str()), ("DE 1", "vless"));
        assert_eq!((p.host.as_deref(), p.port), (Some("a.example"), Some(443)));
        // What's turned on in Settings doesn't replace what the server says.
        let s = Settings {
            mux: true,
            fragment: true,
            ..Settings::default()
        };
        let c = crate::xray::config(&p.raw, &s).unwrap();
        let o = &c["outbounds"][0];
        assert_eq!(
            (&o["tag"], &o["mux"]["concurrency"]),
            (&json!("proxy"), &json!(4))
        );
        let stream = &o["streamSettings"];
        assert_eq!(stream["finalmask"]["tcp"].as_array().unwrap().len(), 1);
        let cut = &stream["finalmask"]["tcp"][0]["settings"];
        assert_eq!(
            (&cut["packets"], &cut["delay"]),
            (&json!("1-3"), &json!("5"))
        );
        assert_eq!(stream["finalmask"]["udp"][0]["type"], "noise");
        assert!(stream["sockopt"].get("dialerProxy").is_none());
        assert!(stream["sockopt"].get("interface").is_none());
        assert!(stream["tlsSettings"].get("allowInsecure").is_none());
        // Only Leonida's own ways in.
        assert!(!c["inbounds"].to_string().contains("\"port\":1,"));
    }

    #[test]
    fn a_config_can_go_through_a_second_server() {
        let body = json!({ "remarks": "Two", "outbounds": [
            vless("proxy", "far.example", json!({ "sockopt": { "dialerProxy": "near" } })),
            vless("near", "near.example", json!({ "security": "tls" })) ] });
        let p = parse_many(&body.to_string(), ids()).unwrap().remove(0);
        // The one seen from here.
        assert_eq!(p.host.as_deref(), Some("near.example"));
        assert_eq!(crate::xray::encrypted(&p.raw), Some(true));
        let mut c = crate::xray::config(&p.raw, &Settings::default()).unwrap();
        assert_eq!(
            c["outbounds"][0]["streamSettings"]["sockopt"]["dialerProxy"],
            "hop-0"
        );
        let near = crate::xray::dialer(&mut c);
        assert_eq!(near["settings"]["vnext"][0]["address"], "near.example");
    }

    #[test]
    fn a_config_that_picks_becomes_a_smart_server() {
        let body = json!([{ "remarks": "Auto",
            "routing": { "balancers": [{ "tag": "b", "selector": ["de"] }] },
            "outbounds": [vless("de-1", "a.example", json!({})), vless("de-2", "b.example", json!({})),
                vless("nl", "c.example", json!({})), { "tag": "direct", "protocol": "freedom" }] }]);
        let p = parse_many(&body.to_string(), ids()).unwrap().remove(0);
        let smart = p.smart.unwrap();
        assert!(smart.flow.known() && smart.flow.start().is_some());
        let hosts: Vec<_> = smart.members.iter().map(|m| m.host.as_deref()).collect();
        assert_eq!(hosts, [Some("a.example"), Some("b.example")]);
        assert!(smart.flow.reached("start").contains("pick"));
    }

    #[test]
    fn nothing_of_this_device_gets_in() {
        let o = vless(
            "p",
            "a.example",
            json!({ "security": "tls", "tlsSettings": { "masterKeyLog": "C:/x", "certificates": [{ "certificateFile": "C:/y" }] },
                "xhttpSettings": { "extra": { "downloadSettings": { "address": "b.example", "sockopt": { "interface": "eth0" } } } } }),
        );
        let text = json!(outbounds(&to_link(&[o], "x")).unwrap()).to_string();
        for bad in ["masterKeyLog", "certificateFile", "interface"] {
            assert!(!text.contains(bad), "{bad}");
        }
        assert!(text.contains("b.example"));
        let none = json!({ "outbounds": [{ "protocol": "freedom" }] }).to_string();
        assert!(parse_many(&none, ids()).is_err());
        assert!(outbounds("xray://").is_err() && outbounds("xray://W10").is_err());
    }
}
