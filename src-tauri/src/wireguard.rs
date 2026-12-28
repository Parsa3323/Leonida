//! WireGuard profiles. They come as wg-quick files (`[Interface]` and
//! `[Peer]`) or as `wireguard://` links, are kept as links, and run through
//! xray's own WireGuard client, so they work in every mode without a driver.

use crate::settings::Settings;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Wg {
    pub private_key: String,
    pub public_key: String,
    pub preshared_key: Option<String>,
    pub host: String,
    pub port: u16,
    /// This side's addresses inside the tunnel, like `10.0.0.2/32`.
    pub address: Vec<String>,
    pub dns: Vec<String>,
    pub mtu: Option<u32>,
    pub keepalive: Option<u16>,
    /// Three bytes some servers, like Cloudflare WARP, want in each packet.
    pub reserved: Option<Vec<u8>>,
    pub name: Option<String>,
}

pub fn is_link(raw: &str) -> bool {
    let scheme = raw
        .trim()
        .split_once("://")
        .map(|(s, _)| s.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("wireguard" | "wg"))
}

/// A wg-quick file has an `[Interface]` and a `[Peer]`.
pub fn is_conf(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("[interface]") && lower.contains("[peer]")
}

fn key(name: &str, k: &str) -> Result<String, String> {
    let k = k.trim();
    match STANDARD.decode(k) {
        Ok(b) if b.len() == 32 => Ok(k.to_string()),
        _ => Err(format!("The WireGuard {name} isn't a valid key")),
    }
}

fn list(v: &str) -> Vec<String> {
    v.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// `host:port`, `[v6]:port`.
fn endpoint(v: &str) -> Result<(String, u16), String> {
    let v = v.trim();
    let (host, port) = match v.strip_prefix('[') {
        Some(rest) => {
            let (h, p) = rest
                .split_once("]:")
                .ok_or("The WireGuard endpoint has no port")?;
            (h, p)
        }
        None => v
            .rsplit_once(':')
            .ok_or("The WireGuard endpoint has no port")?,
    };
    let port = port
        .parse()
        .map_err(|_| "The WireGuard endpoint's port isn't a number")?;
    if host.is_empty() {
        return Err("The WireGuard endpoint has no address".into());
    }
    Ok((host.to_string(), port))
}

fn reserved(v: &str) -> Option<Vec<u8>> {
    let v = v.trim();
    if v.is_empty() {
        return None;
    }
    // Either `1,2,3` or the three bytes in base64.
    let numbers: Option<Vec<u8>> = v.split(',').map(|n| n.trim().parse().ok()).collect();
    numbers
        .or_else(|| STANDARD.decode(v).ok())
        .filter(|r| r.len() == 3)
}

/// Read a wg-quick file. Only its first peer is used.
pub fn from_conf(text: &str) -> Result<Wg, String> {
    let mut wg = Wg::default();
    let mut section = String::new();
    let mut peers = 0;
    let mut endpoint_seen = None;
    for line in text.lines() {
        let line = line.split(['#', ';']).next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            section = line.trim_matches(['[', ']']).to_ascii_lowercase();
            if section == "peer" {
                peers += 1;
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
        match (section.as_str(), k.as_str()) {
            ("interface", "privatekey") => wg.private_key = key("private key", v)?,
            ("interface", "address") => wg.address.extend(list(v)),
            ("interface", "dns") => wg.dns.extend(list(v)),
            ("interface", "mtu") => wg.mtu = v.parse().ok(),
            ("peer", _) if peers > 1 => {}
            ("peer", "publickey") => wg.public_key = key("public key", v)?,
            ("peer", "presharedkey") => wg.preshared_key = Some(key("preshared key", v)?),
            ("peer", "endpoint") => endpoint_seen = Some(endpoint(v)?),
            ("peer", "persistentkeepalive") => wg.keepalive = v.parse().ok().filter(|k| *k > 0),
            _ => {}
        }
    }
    (wg.host, wg.port) = endpoint_seen.ok_or("The WireGuard file has no Endpoint")?;
    check(wg)
}

fn check(wg: Wg) -> Result<Wg, String> {
    if wg.private_key.is_empty() {
        return Err("The WireGuard profile has no private key".into());
    }
    if wg.public_key.is_empty() {
        return Err("The WireGuard profile has no peer public key".into());
    }
    if wg.address.is_empty() {
        return Err("The WireGuard profile has no Address".into());
    }
    Ok(wg)
}

/// Read a `wireguard://private-key@host:port?publickey=…&address=…#name`.
pub fn parse_link(raw: &str) -> Result<Wg, String> {
    let raw = raw.trim();
    let (_, rest) = raw.split_once("://").ok_or("Not a WireGuard link")?;
    let (rest, name) = match rest.split_once('#') {
        Some((r, n)) => (r, Some(unescape(n)).filter(|n| !n.is_empty())),
        None => (rest, None),
    };
    let (main, query) = rest.split_once('?').unwrap_or((rest, ""));
    let main = main.trim_end_matches('/');
    let (user, hp) = main
        .rsplit_once('@')
        .ok_or("The WireGuard link has no private key")?;
    let mut wg = Wg {
        private_key: key("private key", &unescape(user))?,
        name,
        ..Default::default()
    };
    (wg.host, wg.port) = endpoint(hp)?;
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let v = unescape(v);
        match k.to_ascii_lowercase().replace(['_', '-'], "").as_str() {
            "publickey" | "peerpublickey" | "pbk" => wg.public_key = key("public key", &v)?,
            "presharedkey" | "psk" => {
                if !v.is_empty() {
                    wg.preshared_key = Some(key("preshared key", &v)?);
                }
            }
            "address" | "ip" | "localaddress" => wg.address.extend(list(&v)),
            "dns" => wg.dns.extend(list(&v)),
            "mtu" => wg.mtu = v.parse().ok(),
            "keepalive" | "persistentkeepalive" => wg.keepalive = v.parse().ok().filter(|k| *k > 0),
            "reserved" => wg.reserved = reserved(&v),
            _ => {}
        }
    }
    check(wg)
}

/// Percent-decoding that keeps `+`, which base64 keys hold.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Some(v) = std::str::from_utf8(&b[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The link a profile is kept as.
pub fn to_link(wg: &Wg) -> String {
    let host = if wg.host.contains(':') {
        format!("[{}]", wg.host)
    } else {
        wg.host.clone()
    };
    let mut q = vec![
        format!("publickey={}", encode(&wg.public_key)),
        format!("address={}", encode(&wg.address.join(","))),
    ];
    if let Some(k) = &wg.preshared_key {
        q.push(format!("presharedkey={}", encode(k)));
    }
    if !wg.dns.is_empty() {
        q.push(format!("dns={}", encode(&wg.dns.join(","))));
    }
    if let Some(m) = wg.mtu {
        q.push(format!("mtu={m}"));
    }
    if let Some(k) = wg.keepalive {
        q.push(format!("keepalive={k}"));
    }
    if let Some(r) = &wg.reserved {
        let r: Vec<String> = r.iter().map(u8::to_string).collect();
        q.push(format!("reserved={}", r.join(",")));
    }
    let name = wg
        .name
        .as_deref()
        .map(|n| format!("#{}", encode(n)))
        .unwrap_or_default();
    format!(
        "wireguard://{}@{host}:{}?{}{name}",
        encode(&wg.private_key),
        wg.port,
        q.join("&")
    )
}

fn has_ipv6(wg: &Wg) -> bool {
    wg.address.iter().any(|a| a.contains(':'))
}

/// xray's WireGuard client for this profile, as the `proxy` outbound.
pub fn outbound(wg: &Wg, s: &Settings) -> Value {
    let ipv6 = s.wg_ipv6 && has_ipv6(wg);
    let address: Vec<&String> = wg
        .address
        .iter()
        .filter(|a| ipv6 || !a.contains(':'))
        .collect();
    let mut peer = json!({
        "publicKey": wg.public_key,
        "endpoint": format!("{}:{}", if wg.host.contains(':') { format!("[{}]", wg.host) } else { wg.host.clone() }, wg.port),
        "allowedIPs": ["0.0.0.0/0", "::/0"],
    });
    if let Some(k) = &wg.preshared_key {
        peer["preSharedKey"] = json!(k);
    }
    let keepalive = if s.wg_keepalive > 0 {
        Some(s.wg_keepalive)
    } else {
        // Routers and mobile networks forget a connection that's idle for half
        // a minute or so, and then nothing from the server arrives anymore.
        Some(wg.keepalive.map_or(25, u32::from))
    };
    if let Some(k) = keepalive {
        peer["keepAlive"] = json!(k);
    }
    let mtu = if s.wg_mtu > 0 {
        s.wg_mtu
    } else {
        // Mobile networks often carry less than a full packet, and pages then
        // stall half loaded. WireGuard's own app has 1280 on phones too.
        wg.mtu.unwrap_or(if cfg!(mobile) { 1280 } else { 1420 })
    };
    let mut settings = json!({
        "secretKey": wg.private_key,
        "address": address,
        "peers": [peer],
        "mtu": mtu,
        // Without IPv6 inside, sites are reached only over IPv4.
        "domainStrategy": if ipv6 { "ForceIPv4v6" } else { "ForceIPv4" },
    });
    if let Some(r) = &wg.reserved {
        settings["reserved"] = json!(r);
    }
    json!({ "tag": "proxy", "protocol": "wireguard", "settings": settings })
}

/// The profile's DNS servers that are IPv4 addresses.
pub fn dns_v4(wg: &Wg) -> Vec<std::net::Ipv4Addr> {
    wg.dns.iter().filter_map(|d| d.parse().ok()).collect()
}

/// How long a real WireGuard handshake takes with the server, in ms. WireGuard
/// is UDP and answers nothing else, so this is the only true test, and only a
/// server that knows this key answers.
pub async fn ping(wg: &Wg, wait: Duration) -> Option<u32> {
    let hs = noise::Initiation::new(wg)?;
    let addr = tokio::net::lookup_host((wg.host.as_str(), wg.port))
        .await
        .ok()?
        .next()?;
    let bind = if addr.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let socket = tokio::net::UdpSocket::bind(bind).await.ok()?;
    socket.connect(addr).await.ok()?;
    let mut packet = hs.packet();
    if let Some(r) = &wg.reserved {
        packet[1..4].copy_from_slice(r);
    }
    let start = Instant::now();
    socket.send(&packet).await.ok()?;
    let mut answer = [0u8; 256];
    let deadline = start + wait;
    loop {
        let left = deadline.checked_duration_since(Instant::now())?;
        let n = tokio::time::timeout(left, socket.recv(&mut answer))
            .await
            .ok()?
            .ok()?;
        let ms = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
        let mut reply = answer[..n].to_vec();
        if wg.reserved.is_some() && n > 4 {
            reply[1..4].fill(0);
        }
        match hs.check(&reply) {
            Some(true) => return Some(ms),
            Some(false) => return None,
            None => {}
        }
    }
}

/// The first half of WireGuard's Noise IK handshake, enough to see that the
/// server answers this key.
mod noise {
    use super::Wg;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use blake2::digest::{Digest, Mac};
    use blake2::{Blake2s256, Blake2sMac};
    use chacha20poly1305::ChaCha20Poly1305;
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    use hmac::SimpleHmac;
    use x25519_dalek::{PublicKey, StaticSecret};

    const CONSTRUCTION: &[u8] = b"Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s";
    const IDENTIFIER: &[u8] = b"WireGuard v1 zx2c4 Jason@zx2c4.com";
    const LABEL_MAC1: &[u8] = b"mac1----";

    fn hash(parts: &[&[u8]]) -> [u8; 32] {
        let mut h = Blake2s256::new();
        for p in parts {
            h.update(p);
        }
        h.finalize().into()
    }

    fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
        let mut m = <SimpleHmac<Blake2s256> as hmac::Mac>::new_from_slice(key).unwrap();
        for p in parts {
            hmac::Mac::update(&mut m, p);
        }
        hmac::Mac::finalize(m).into_bytes().into()
    }

    /// WireGuard's KDF: as many keys as asked for, from a chaining key.
    fn kdf<const N: usize>(key: &[u8; 32], input: &[u8]) -> [[u8; 32]; N] {
        let t0 = hmac(key, &[input]);
        let mut out = [[0u8; 32]; N];
        let mut prev: Vec<u8> = Vec::new();
        for (i, o) in out.iter_mut().enumerate() {
            *o = hmac(&t0, &[&prev, &[i as u8 + 1]]);
            prev = o.to_vec();
        }
        out
    }

    fn seal(key: &[u8; 32], plain: &[u8], aad: &[u8]) -> Vec<u8> {
        ChaCha20Poly1305::new(key.into())
            .encrypt(&[0u8; 12].into(), Payload { msg: plain, aad })
            .unwrap()
    }

    fn open(key: &[u8; 32], sealed: &[u8], aad: &[u8]) -> bool {
        ChaCha20Poly1305::new(key.into())
            .decrypt(&[0u8; 12].into(), Payload { msg: sealed, aad })
            .is_ok()
    }

    fn key32(k: &str) -> Option<[u8; 32]> {
        STANDARD.decode(k).ok()?.try_into().ok()
    }

    /// Seconds as WireGuard clients count them (TAI64N, 10 s ahead of
    /// Unix time). A stamp further ahead would make the server turn the
    /// real client away until the clock catches up.
    fn tai64n() -> [u8; 12] {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let mut t = [0u8; 12];
        t[..8].copy_from_slice(&((1u64 << 62) + 10 + now.as_secs()).to_be_bytes());
        // Coarse, as WireGuard itself makes it.
        t[8..].copy_from_slice(&(now.subsec_nanos() & !0xFFFFFF).to_be_bytes());
        t
    }

    pub struct Initiation {
        packet: Vec<u8>,
        index: u32,
        chain: [u8; 32],
        hash: [u8; 32],
        ephemeral: StaticSecret,
        own: StaticSecret,
        psk: [u8; 32],
    }

    impl Initiation {
        pub fn new(wg: &Wg) -> Option<Initiation> {
            let own = StaticSecret::from(key32(&wg.private_key)?);
            let server = PublicKey::from(key32(&wg.public_key)?);
            let psk = wg
                .preshared_key
                .as_deref()
                .and_then(key32)
                .unwrap_or([0; 32]);
            let mut random = [0u8; 36];
            getrandom::fill(&mut random).ok()?;
            let ephemeral = StaticSecret::from(<[u8; 32]>::try_from(&random[..32]).ok()?);
            let index = u32::from_le_bytes(random[32..].try_into().ok()?);

            let mut chain = hash(&[CONSTRUCTION]);
            let mut h = hash(&[&chain, IDENTIFIER]);
            h = hash(&[&h, server.as_bytes()]);
            let e_pub = PublicKey::from(&ephemeral);
            [chain] = kdf(&chain, e_pub.as_bytes());
            h = hash(&[&h, e_pub.as_bytes()]);
            let [c, k] = kdf(&chain, ephemeral.diffie_hellman(&server).as_bytes());
            chain = c;
            let own_pub = PublicKey::from(&own);
            let sealed_static = seal(&k, own_pub.as_bytes(), &h);
            h = hash(&[&h, &sealed_static]);
            let [c, k] = kdf(&chain, own.diffie_hellman(&server).as_bytes());
            chain = c;
            let sealed_time = seal(&k, &tai64n(), &h);
            h = hash(&[&h, &sealed_time]);

            let mut packet = vec![1u8, 0, 0, 0];
            packet.extend(index.to_le_bytes());
            packet.extend(e_pub.as_bytes());
            packet.extend(&sealed_static);
            packet.extend(&sealed_time);
            let mac_key = hash(&[LABEL_MAC1, server.as_bytes()]);
            let mut mac =
                <Blake2sMac<blake2::digest::consts::U16> as Mac>::new_from_slice(&mac_key).ok()?;
            Mac::update(&mut mac, &packet);
            packet.extend(Mac::finalize(mac).into_bytes());
            packet.extend([0u8; 16]);
            Some(Initiation {
                packet,
                index,
                chain,
                hash: h,
                ephemeral,
                own,
                psk,
            })
        }

        pub fn packet(&self) -> Vec<u8> {
            self.packet.clone()
        }

        /// Some(true) for the server's answer to this handshake, Some(false)
        /// for one that doesn't check out, None for something else.
        pub fn check(&self, reply: &[u8]) -> Option<bool> {
            match reply.first() {
                // Busy: it asks to come back with a cookie, so it's there.
                Some(3) if reply.len() == 64 => return Some(true),
                Some(2) if reply.len() == 92 => {}
                _ => return None,
            }
            if reply[8..12] != self.index.to_le_bytes() {
                return None;
            }
            let e_r: [u8; 32] = reply[12..44].try_into().ok()?;
            let e_r = PublicKey::from(e_r);
            let [mut chain] = kdf(&self.chain, e_r.as_bytes());
            let h = hash(&[&self.hash, e_r.as_bytes()]);
            [chain] = kdf(&chain, self.ephemeral.diffie_hellman(&e_r).as_bytes());
            [chain] = kdf(&chain, self.own.diffie_hellman(&e_r).as_bytes());
            let [_, tau, k] = kdf::<3>(&chain, &self.psk);
            let h = hash(&[&h, &tau]);
            Some(open(&k, &reply[44..60], &h))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIV: &str = "SLMdriZrs2nDxB2Q0sgsYCTakBOSWVJqvhuQx4Kqk2o=";
    const PUB: &str = "JLNP1tJrPboux/wfPrA6rEBSEF7VBUF6kDu+Zx7dSiU=";

    #[test]
    fn reads_wg_quick_files() {
        let conf = format!(
            "[Interface]\nPrivateKey = {PRIV}\nAddress = 10.66.0.2/32, fd00::2/128\nDNS = 1.1.1.1\nMTU = 1280\n\n\
             [Peer]\nPublicKey = {PUB}\nAllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = vpn.example.com:51820\nPersistentKeepalive = 25\n"
        );
        assert!(is_conf(&conf));
        let wg = from_conf(&conf).unwrap();
        assert_eq!(wg.host, "vpn.example.com");
        assert_eq!(wg.port, 51820);
        assert_eq!(wg.address, ["10.66.0.2/32", "fd00::2/128"]);
        assert_eq!(wg.mtu, Some(1280));
        assert_eq!(wg.keepalive, Some(25));
        // Kept as a link and read back the same.
        assert_eq!(parse_link(&to_link(&wg)).unwrap(), wg);
    }

    #[test]
    fn reads_links() {
        let link = format!(
            "wireguard://{}@[2606:4700::1]:2408?publickey={}&address=172.16.0.2/32&reserved=1,2,3&mtu=1280#WARP",
            encode(PRIV),
            encode(PUB)
        );
        let wg = parse_link(&link).unwrap();
        assert_eq!(wg.host, "2606:4700::1");
        assert_eq!(wg.reserved, Some(vec![1, 2, 3]));
        assert_eq!(wg.name.as_deref(), Some("WARP"));
        // Keys that weren't encoded keep their + and /.
        let plain = format!("wg://{PRIV}@1.2.3.4:51820?publickey={PUB}&address=10.0.0.2/32");
        assert_eq!(parse_link(&plain).unwrap().public_key, PUB);
    }

    #[test]
    fn refuses_bad_keys() {
        assert!(parse_link("wireguard://abc@1.2.3.4:1?publickey=x&address=10.0.0.2/32").is_err());
        assert!(from_conf("[Interface]\nPrivateKey = x\n[Peer]\n").is_err());
    }
}

/// Runs against xray as a real WireGuard server. Needs `LEONIDA_XRAY` set to
/// an xray binary and `curl` on the path:
/// `LEONIDA_XRAY=binaries/xray-… cargo test wireguard_end_to_end -- --ignored`
#[cfg(test)]
mod end_to_end {
    use super::*;
    use std::process::{Command, Stdio};

    const SERVER_PRIV: &str = "UGkGclpgO8ewncfO1GcuqAFka58Ml377Z1P7/EtlmUw=";
    const SERVER_PUB: &str = "JLNP1tJrPboux/wfPrA6rEBSEF7VBUF6kDu+Zx7dSiU=";
    const CLIENT_PRIV: &str = "SLMdriZrs2nDxB2Q0sgsYCTakBOSWVJqvhuQx4Kqk2o=";
    const CLIENT_PUB: &str = "S2zI1KytqTY+846VIN+HVyxCJDE1g0YqoWmXnOwtd1U=";
    const PSK: &str = "x1G/4ODgDZsmIN1712Oc/WWDXLrWik6P6X08euFo/cU=";

    struct Kill(std::process::Child);
    impl Drop for Kill {
        fn drop(&mut self) {
            let _ = self.0.kill();
        }
    }

    fn run(xray: &str, dir: &std::path::Path, name: &str, config: &Value) -> Kill {
        let path = dir.join(name);
        std::fs::write(&path, config.to_string()).unwrap();
        let child = Command::new(xray)
            .args(["run", "-c"])
            .arg(&path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Kill(child)
    }

    #[tokio::test]
    #[ignore]
    async fn wireguard_end_to_end() {
        let xray = std::env::var("LEONIDA_XRAY").expect("LEONIDA_XRAY");
        let dir = std::env::temp_dir().join(format!("leonida-wg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let server = json!({
            "inbounds": [{ "listen": "127.0.0.1", "port": 51833, "protocol": "wireguard", "settings": {
                "secretKey": SERVER_PRIV, "mtu": 1420,
                "peers": [{ "publicKey": CLIENT_PUB, "preSharedKey": PSK, "allowedIPs": ["10.66.0.2/32"] }] } }],
            "outbounds": [{ "protocol": "freedom" }],
        });
        let _server = run(&xray, &dir, "server.json", &server);
        std::thread::sleep(Duration::from_secs(2));

        let conf = format!(
            "[Interface]\nPrivateKey = {CLIENT_PRIV}\nAddress = 10.66.0.2/32\nDNS = 1.1.1.1\n\n\
             [Peer]\nPublicKey = {SERVER_PUB}\nPresharedKey = {PSK}\nAllowedIPs = 0.0.0.0/0\nEndpoint = 127.0.0.1:51833\n"
        );
        let profile = crate::profile::parse(&conf, "p".into()).unwrap();
        assert_eq!(profile.protocol, "wireguard");
        let wg = parse_link(&profile.raw).unwrap();

        // The handshake answers for the right key, and not for another.
        assert!(ping(&wg, Duration::from_secs(3)).await.is_some());
        let stranger = Wg {
            private_key: SERVER_PRIV.into(),
            ..wg.clone()
        };
        assert!(ping(&stranger, Duration::from_secs(2)).await.is_none());

        // Leonida's own config carries traffic through it.
        let settings = Settings::default();
        let mut config = crate::xray::config(&profile.raw, &settings).unwrap();
        crate::xray::listen(&mut config, (18833, 18834));
        let _client = run(&xray, &dir, "client.json", &config);
        std::thread::sleep(Duration::from_secs(2));
        let out = Command::new("curl")
            .args(["-sS", "-m", "20", "-w", "%{http_code}", "-o"])
            .arg(dir.join("page"))
            .args(["-x", "socks5h://127.0.0.1:18833", "https://example.com"])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "200",
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
