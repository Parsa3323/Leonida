//! Servers people reach through the panel: Leonida and other apps connect to
//! the panel's address, and the panel passes every byte on to the server.
//! The link keeps its keys, so the server still sees the same connection.

use crate::Shared;
use base64::Engine;
use serde_json::Value;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::task::JoinHandle;

/// The ports a relay may take, the same ones the panel's Docker setup opens.
pub const PORTS: std::ops::RangeInclusive<u16> = 20000..=20099;

/// How long a quiet UDP session is kept.
const UDP_IDLE: Duration = Duration::from_secs(120);

/// A relay that runs: where it goes, and its listening tasks.
type Running = HashMap<u16, ((String, u16), Vec<JoinHandle<()>>)>;

#[derive(Default)]
pub struct RelayState {
    pub wake: tokio::sync::Notify,
}

/// A share link taken apart where its address is.
struct Parts {
    scheme: String,
    user: String,
    host: String,
    port: u16,
    /// The query's parts as written, like "sni=a.example.com".
    query: Vec<String>,
    tail: String,
    /// vmess: the whole decoded JSON.
    vmess: Option<Value>,
}

fn split_host_port(s: &str) -> Option<(String, u16)> {
    let s = s.trim_end_matches('/');
    if let Some(rest) = s.strip_prefix('[') {
        let (h, p) = rest.split_once("]:")?;
        return Some((h.to_string(), p.parse().ok()?));
    }
    let (h, p) = s.rsplit_once(':')?;
    (!h.is_empty()).then_some(())?;
    Some((h.to_string(), p.parse().ok()?))
}

fn decode(s: &str) -> Option<Vec<u8>> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    use base64::engine::general_purpose::*;
    [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD]
        .iter()
        .find_map(|e| e.decode(&s).ok())
}

fn parse(link: &str) -> Option<Parts> {
    let link = link.trim();
    if link.contains(char::is_whitespace) {
        return None;
    }
    let (scheme, rest) = link.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme == "vmess" {
        let v: Value = serde_json::from_slice(&decode(rest)?).ok()?;
        let host = v["add"].as_str()?.to_string();
        let port = match &v["port"] {
            Value::String(p) => p.parse().ok()?,
            p => u16::try_from(p.as_u64()?).ok()?,
        };
        return Some(Parts {
            scheme,
            user: String::new(),
            host,
            port,
            query: Vec::new(),
            tail: String::new(),
            vmess: Some(v),
        });
    }
    if ![
        "vless",
        "trojan",
        "ss",
        "socks",
        "hysteria2",
        "hy2",
        "wireguard",
        "wg",
    ]
    .contains(&scheme.as_str())
    {
        return None;
    }
    let (rest, frag) = match rest.split_once('#') {
        Some((r, f)) => (r, format!("#{f}")),
        None => (rest, String::new()),
    };
    let (main, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (user, hostport) = match main.rsplit_once('@') {
        Some((u, h)) => (u.to_string(), h.to_string()),
        // An old Shadowsocks link: everything is in base64.
        None if scheme == "ss" => {
            let text = String::from_utf8(decode(main)?).ok()?;
            let (u, h) = text.rsplit_once('@')?;
            (
                base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(u),
                h.to_string(),
            )
        }
        None => return None,
    };
    let (host, port) = split_host_port(&hostport)?;
    let query = query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect();
    Some(Parts {
        scheme,
        user,
        host,
        port,
        query,
        tail: frag,
        vmess: None,
    })
}

/// A WireGuard file's peer address, from its Endpoint line.
fn endpoint(config: &str) -> Option<(String, u16)> {
    let lower = config.to_ascii_lowercase();
    if !lower.contains("[interface]") {
        return None;
    }
    config.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        k.trim()
            .eq_ignore_ascii_case("endpoint")
            .then(|| split_host_port(v.trim()))?
    })
}

/// An OpenVPN profile's first server, and how it connects.
fn remote(config: &str) -> Option<(String, u16, Option<String>)> {
    let default = config
        .lines()
        .find_map(|l| l.trim().strip_prefix("port ")?.trim().parse().ok())
        .unwrap_or(1194);
    config.lines().find_map(|l| {
        let mut w = l.split_whitespace();
        (w.next()? == "remote").then_some(())?;
        let host = w.next()?.to_string();
        let port = w.next().and_then(|p| p.parse().ok()).unwrap_or(default);
        Some((host, port, w.next().map(str::to_string)))
    })
}

/// Where a server is, for the panel to pass its traffic on to: a share
/// link's, a WireGuard file's or an OpenVPN profile's address.
pub fn target(config: &str) -> Option<(String, u16)> {
    parse(config)
        .map(|p| (p.host, p.port))
        .or_else(|| endpoint(config))
        .or_else(|| remote(config).map(|(h, p, _)| (h, p)))
}

/// Whether a server talks over UDP, where a plain connect says nothing.
pub fn over_udp(config: &str) -> bool {
    let c = config.trim().to_ascii_lowercase();
    ["hysteria2://", "hy2://", "tuic://", "wireguard://", "wg://"]
        .iter()
        .any(|p| c.starts_with(p))
        || ["type=kcp", "type=mkcp", "type=quic"]
            .iter()
            .any(|t| c.contains(t))
        || endpoint(config).is_some()
        || remote(config).is_some_and(|(_, _, proto)| {
            proto.map_or(!c.lines().any(|l| l.trim().starts_with("proto tcp")), |p| {
                !p.to_ascii_lowercase().starts_with("tcp")
            })
        })
}

/// How a relay's address is kept: "host port".
pub fn key((host, port): &(String, u16)) -> String {
    format!("{host} {port}")
}

fn is_name(host: &str) -> bool {
    host.parse::<IpAddr>().is_err()
}

/// The link with the panel's address in place of the server's. TLS and the
/// HTTP-like transports still name the server, so its certificate and its
/// own checks see the same thing as before.
pub fn through(config: &str, host: &str, port: u16) -> Option<String> {
    let shown = crate::own::host_in_link(host);
    let Some(p) = parse(config) else {
        if endpoint(config).is_some() {
            let lines: Vec<String> = config
                .lines()
                .map(|l| match l.split_once('=') {
                    Some((k, _)) if k.trim().eq_ignore_ascii_case("endpoint") => {
                        format!("{k}= {shown}:{port}")
                    }
                    _ => l.to_string(),
                })
                .collect();
            return Some(lines.join("\n"));
        }
        let (_, _, proto) = remote(config)?;
        let mut first = true;
        let mut lines = Vec::new();
        for l in config.lines() {
            let word = l.split_whitespace().next().unwrap_or("");
            if word == "remote-random" {
                continue;
            }
            if word == "remote" {
                if first {
                    first = false;
                    lines.push(match &proto {
                        Some(p) => format!("remote {host} {port} {p}"),
                        None => format!("remote {host} {port}"),
                    });
                }
                continue;
            }
            lines.push(l.to_string());
        }
        return Some(lines.join("\n"));
    };
    if let Some(mut v) = p.vmess {
        let tls = v["tls"].as_str().unwrap_or("");
        if is_name(&p.host) {
            if !tls.is_empty() && tls != "none" && v["sni"].as_str().unwrap_or("").is_empty() {
                v["sni"] = Value::from(p.host.clone());
            }
            let net = v["net"].as_str().unwrap_or("");
            if ["ws", "h2", "http", "httpupgrade", "xhttp"].contains(&net)
                && v["host"].as_str().unwrap_or("").is_empty()
            {
                v["host"] = Value::from(p.host.clone());
            }
        }
        v["add"] = Value::from(host.to_string());
        v["port"] = Value::from(port.to_string());
        let json = serde_json::to_string(&v).ok()?;
        return Some(format!(
            "vmess://{}",
            base64::engine::general_purpose::STANDARD.encode(json)
        ));
    }
    let mut query = p.query;
    let get = |q: &[String], k: &str| {
        q.iter()
            .find_map(|p| {
                p.split_once('=')
                    .filter(|(a, _)| *a == k)
                    .map(|(_, v)| v.to_string())
            })
            .unwrap_or_default()
    };
    if is_name(&p.host) {
        let security = get(&query, "security");
        let tls = matches!(security.as_str(), "tls" | "reality" | "xtls")
            || (security.is_empty() && ["trojan", "hysteria2", "hy2"].contains(&p.scheme.as_str()));
        if tls && get(&query, "sni").is_empty() && get(&query, "peer").is_empty() {
            query.push(format!("sni={}", p.host));
        }
        let kind = get(&query, "type");
        if ["ws", "h2", "http", "httpupgrade", "xhttp"].contains(&kind.as_str())
            && get(&query, "host").is_empty()
        {
            query.push(format!("host={}", p.host));
        }
    }
    let query = if query.is_empty() {
        String::new()
    } else {
        format!("?{}", query.join("&"))
    };
    let at = if p.user.is_empty() {
        String::new()
    } else {
        format!("{}@", p.user)
    };
    Some(format!(
        "{}://{at}{shown}:{port}{query}{}",
        p.scheme, p.tail
    ))
}

/// The panel's port for a server's address, given one the first time.
pub async fn assign(app: &crate::App, server: i64, to: &(String, u16)) -> Option<u16> {
    let k = key(to);
    if let Some(p) = app.db.lock().unwrap().relay_port(server, &k) {
        return Some(p);
    }
    for _ in 0..3 {
        let port = free_port(app).await?;
        // Another request may have taken it just now.
        if app
            .db
            .lock()
            .unwrap()
            .add_relay_port(server, &k, port)
            .is_ok()
        {
            app.relay.wake.notify_one();
            return Some(port);
        }
        if let Some(p) = app.db.lock().unwrap().relay_port(server, &k) {
            return Some(p);
        }
    }
    None
}

/// A subscription's servers, each moved to a port of the panel's.
pub async fn through_all(app: &crate::App, server: i64, host: &str, text: &str) -> Vec<String> {
    let compact: String = text.split_whitespace().collect();
    let text = decode(&compact)
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_else(|| text.to_string());
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let moved = match parse(line).map(|p| (p.host, p.port)) {
            Some(to) => match assign(app, server, &to).await {
                Some(port) => through(line, host, port),
                None => None,
            },
            None => None,
        };
        out.push(moved.unwrap_or_else(|| line.to_string()));
    }
    out
}

/// A port in [`PORTS`] that nothing on the panel or this machine uses.
pub async fn free_port(app: &crate::App) -> Option<u16> {
    let taken: Vec<u16> = {
        let db = app.db.lock().unwrap();
        let mut t: Vec<u16> = db
            .own_inbounds()
            .unwrap_or_default()
            .iter()
            .map(|i| i.port)
            .collect();
        t.extend(db.tunnels().unwrap_or_default().iter().map(|x| x.port));
        t.extend(db.taken_relay_ports().unwrap_or_default());
        t
    };
    for port in PORTS {
        if taken.contains(&port) {
            continue;
        }
        if TcpListener::bind(("0.0.0.0", port)).await.is_ok()
            && UdpSocket::bind(("0.0.0.0", port)).await.is_ok()
        {
            return Some(port);
        }
    }
    None
}

/// Listens on IPv6 and IPv4. Where one socket takes both, as on Linux, the
/// second bind fails and the first is enough.
async fn bind_tcp(port: u16) -> Vec<TcpListener> {
    let mut all = Vec::new();
    for host in ["::", "0.0.0.0"] {
        match TcpListener::bind((host, port)).await {
            Ok(l) => all.push(l),
            Err(e) if all.is_empty() && host == "0.0.0.0" => {
                eprintln!("Relay on port {port} can't listen on TCP: {e}")
            }
            Err(_) => {}
        }
    }
    all
}

async fn bind_udp(port: u16) -> Vec<UdpSocket> {
    let mut all = Vec::new();
    for host in ["::", "0.0.0.0"] {
        match UdpSocket::bind((host, port)).await {
            Ok(s) => all.push(s),
            Err(e) if all.is_empty() && host == "0.0.0.0" => {
                eprintln!("Relay on port {port} can't listen on UDP: {e}")
            }
            Err(_) => {}
        }
    }
    all
}

async fn serve_tcp(listener: TcpListener, to: (String, u16)) {
    loop {
        let Ok((mut inside, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        let to = to.clone();
        tokio::spawn(async move {
            let Ok(Ok(mut outside)) = tokio::time::timeout(
                Duration::from_secs(10),
                TcpStream::connect((to.0.as_str(), to.1)),
            )
            .await
            else {
                return;
            };
            let _ = inside.set_nodelay(true);
            let _ = outside.set_nodelay(true);
            let _ = tokio::io::copy_bidirectional(&mut inside, &mut outside).await;
        });
    }
}

async fn serve_udp(socket: UdpSocket, to: (String, u16)) {
    let socket = Arc::new(socket);
    let sessions: Arc<Mutex<HashMap<SocketAddr, Arc<UdpSocket>>>> = Arc::default();
    let mut buf = vec![0u8; 65536];
    loop {
        let Ok((n, from)) = socket.recv_from(&mut buf).await else {
            continue;
        };
        let known = sessions.lock().unwrap().get(&from).cloned();
        let upstream = match known {
            Some(u) => u,
            None => {
                // IPv4 first: a server more often listens there.
                let found: Vec<SocketAddr> = tokio::net::lookup_host((to.0.as_str(), to.1))
                    .await
                    .map(Iterator::collect)
                    .unwrap_or_default();
                let Some(addr) = found
                    .iter()
                    .find(|a| a.is_ipv4())
                    .or(found.first())
                    .copied()
                else {
                    continue;
                };
                let local = if addr.is_ipv6() {
                    "[::]:0"
                } else {
                    "0.0.0.0:0"
                };
                let Ok(u) = UdpSocket::bind(local).await else {
                    continue;
                };
                if u.connect(addr).await.is_err() {
                    continue;
                }
                let u = Arc::new(u);
                sessions.lock().unwrap().insert(from, u.clone());
                let (back, sessions, u2) = (socket.clone(), sessions.clone(), u.clone());
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    while let Ok(Ok(n)) = tokio::time::timeout(UDP_IDLE, u2.recv(&mut buf)).await {
                        let _ = back.send_to(&buf[..n], from).await;
                    }
                    sessions.lock().unwrap().remove(&from);
                });
                u
            }
        };
        let _ = upstream.send(&buf[..n]).await;
    }
}

/// Keeps a relay listening for each server that goes through the panel.
pub async fn run(app: Shared) {
    let mut running: Running = HashMap::new();
    loop {
        // Servers turned on all at once, from Settings, get their ports here.
        let servers = app.db.lock().unwrap().relayed_servers().unwrap_or_default();
        for (id, config) in servers {
            if let Some(to) = target(&config) {
                assign(&app, id, &to).await;
            }
        }
        let want: HashMap<u16, (String, u16)> = app
            .db
            .lock()
            .unwrap()
            .relays()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(port, to)| {
                let (h, p) = to.rsplit_once(' ')?;
                Some((port, (h.to_string(), p.parse().ok()?)))
            })
            .collect();
        running.retain(|port, (to, tasks)| {
            let keep = want.get(port) == Some(to);
            if !keep {
                tasks.iter().for_each(JoinHandle::abort);
            }
            keep
        });
        for (port, to) in want {
            if running.contains_key(&port) {
                continue;
            }
            let mut tasks = Vec::new();
            for l in bind_tcp(port).await {
                tasks.push(tokio::spawn(serve_tcp(l, to.clone())));
            }
            for u in bind_udp(port).await {
                tasks.push(tokio::spawn(serve_udp(u, to.clone())));
            }
            if !tasks.is_empty() {
                running.insert(port, (to, tasks));
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(30)) => {}
            _ = app.relay.wake.notified() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_links_to_the_panel() {
        let v = "vless://id@srv.example.com:443?security=tls&type=ws&path=%2F#DE";
        assert_eq!(
            through(v, "panel.example.com", 20001).unwrap(),
            "vless://id@panel.example.com:20001?security=tls&type=ws&path=%2F&sni=srv.example.com&host=srv.example.com#DE"
        );
        let r = "vless://id@1.2.3.4:443?security=reality&sni=www.x.com&pbk=k#R";
        assert_eq!(
            through(r, "5.6.7.8", 20002).unwrap(),
            "vless://id@5.6.7.8:20002?security=reality&sni=www.x.com&pbk=k#R"
        );
        assert_eq!(target(r), Some(("1.2.3.4".into(), 443)));
        let six = through("trojan://pw@[2001:db8::1]:8443#T", "2001:db8::2", 20003).unwrap();
        assert_eq!(six, "trojan://pw@[2001:db8::2]:20003#T");
        let old = format!(
            "ss://{}#S",
            base64::engine::general_purpose::STANDARD.encode("aes-128-gcm:pw@9.9.9.9:8388")
        );
        let moved = through(&old, "p.example.com", 20004).unwrap();
        assert!(moved.starts_with("ss://") && moved.ends_with("@p.example.com:20004#S"));
        let vm = format!(
            "vmess://{}",
            base64::engine::general_purpose::STANDARD.encode(
                r#"{"v":"2","add":"a.example.com","port":"443","id":"x","net":"ws","tls":"tls"}"#
            )
        );
        let moved = through(&vm, "p.example.com", 20005).unwrap();
        let v: Value =
            serde_json::from_slice(&decode(moved.strip_prefix("vmess://").unwrap()).unwrap())
                .unwrap();
        assert_eq!(v["add"], "p.example.com");
        assert_eq!(v["port"], "20005");
        assert_eq!(v["sni"], "a.example.com");
        assert_eq!(v["host"], "a.example.com");
        assert_eq!(
            through("client\nremote a.example.com 443 tcp\nremote b.example.com 1194\nremote-random\nverb 3", "p.example.com", 20006).unwrap(),
            "client\nremote p.example.com 20006 tcp\nverb 3"
        );
        assert_eq!(
            target("client\nport 1195\nremote 1.2.3.4"),
            Some(("1.2.3.4".into(), 1195))
        );
        let wg = "[Interface]\nPrivateKey = k\n[Peer]\nPublicKey = p\nEndpoint = 1.2.3.4:51820";
        assert_eq!(target(wg), Some(("1.2.3.4".into(), 51820)));
        assert!(
            through(wg, "p.example.com", 20007)
                .unwrap()
                .ends_with("Endpoint = p.example.com:20007")
        );
        assert_eq!(
            through(
                "wireguard://key@1.2.3.4:51820?publickey=x#W",
                "p.example.com",
                20008
            )
            .unwrap(),
            "wireguard://key@p.example.com:20008?publickey=x#W"
        );
        assert!(target("https://sub.example.com/x").is_none());
    }
}
