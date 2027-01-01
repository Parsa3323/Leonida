//! Paired devices: Leonida on one device shares its connection with Leonida
//! on another, on the same network, without a server of the other's own.
//!
//! - Pairing happens once. One device shows a six-digit code; the other
//!   types it. They agree on a key through SPAKE2, so the code can't be
//!   guessed by watching, and an attacker gets one guess per try. Each then
//!   sends the other its own sharing key, sealed with that key.
//! - While connected, a device with paired devices takes them on a
//!   Shadowsocks 2022 inbound in its xray: encrypted, and each paired device
//!   has a key of its own, so one can be forgotten without the others.
//! - Devices find each other with a broadcast on the networks they're on,
//!   answered only for a device that's paired, or while pairing is open.
//!   Leonida's own sockets don't go through its VPN, so this works while
//!   connected too.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The port devices ask and answer on, shared with the hotspot's finding.
pub const PORT: u16 = crate::nearby::PORT;
/// Asking for paired devices, followed by the asker's id.
pub const ASK: &[u8] = b"leonida 2 ";
/// The inbound's port, unless another program has it.
pub const SHARE_PORT: u16 = 10813;
/// How long a code stays open.
const OPEN_FOR: Duration = Duration::from_secs(300);
/// Wrong codes before a new one is needed.
const TRIES: u32 = 5;
const METHOD: &str = "2022-blake3-aes-256-gcm";

/// This device and the devices it's paired with, kept with the rest of
/// Leonida's data.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pairing {
    /// Made once, for others to know this device by.
    pub id: String,
    /// What others see, like "Galaxy S25" or the computer's name.
    pub name: String,
    /// The inbound's own key, which paired devices connect with.
    pub key: String,
    pub devices: Vec<Device>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// The key the two share: this device's on the other's inbound, and the
    /// other's on this one's.
    pub shared: String,
    /// The other's inbound key.
    pub theirs: String,
    /// When they were paired, in seconds.
    pub added: u64,
}

/// What a config needs to take paired devices.
#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    pub port: u16,
    pub key: String,
    /// (device id, key) of each paired device.
    pub clients: Vec<(String, String)>,
}

fn random_key() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("no randomness");
    STANDARD.encode(b)
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

impl Pairing {
    /// Fills in this device's id, name and key the first time.
    pub fn ensure(&mut self) -> bool {
        let mut changed = false;
        if self.id.is_empty() {
            let mut b = [0u8; 9];
            getrandom::fill(&mut b).expect("no randomness");
            self.id = URL_SAFE_NO_PAD.encode(b);
            changed = true;
        }
        if self.name.trim().is_empty() {
            self.name = device_name();
            changed = true;
        }
        if self.key.is_empty() {
            self.key = random_key();
            changed = true;
        }
        changed
    }

    pub fn share(&self, port: u16) -> Option<Share> {
        if self.devices.is_empty() || self.key.is_empty() {
            return None;
        }
        Some(Share {
            port,
            key: self.key.clone(),
            clients: self
                .devices
                .iter()
                .map(|d| (d.id.clone(), d.shared.clone()))
                .collect(),
        })
    }

    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }

    /// Keeps a newly paired device, in place of an older pairing with it.
    pub fn add(&mut self, d: Device) {
        self.devices.retain(|o| o.id != d.id);
        self.devices.push(d);
    }
}

/// The inbound for paired devices, for xray.
pub fn inbound(share: &Share) -> serde_json::Value {
    let clients: Vec<_> = share
        .clients
        .iter()
        .map(|(id, key)| serde_json::json!({ "password": key, "email": format!("paired-{id}") }))
        .collect();
    serde_json::json!({
        "tag": "paired", "listen": "0.0.0.0", "port": share.port, "protocol": "shadowsocks",
        "settings": { "method": METHOD, "password": share.key, "clients": clients, "network": "tcp,udp" },
        "sniffing": { "enabled": true, "destOverride": ["http", "tls", "quic"] },
    })
}

/// A Shadowsocks link to a paired device's inbound.
pub fn link(d: &Device, address: &str, port: u16, name: &str) -> String {
    let user = URL_SAFE_NO_PAD.encode(format!("{METHOD}:{}:{}", d.theirs, d.shared));
    let host = if address.contains(':') {
        format!("[{address}]")
    } else {
        address.to_string()
    };
    let name: String = url::form_urlencoded::byte_serialize(name.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    format!("ss://{user}@{host}:{port}#{name}")
}

/// What to call this device.
pub fn device_name() -> String {
    #[cfg(mobile)]
    return crate::nearby::device();
    #[cfg(desktop)]
    {
        let name = std::env::var("COMPUTERNAME")
            .ok()
            .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
            .or_else(|| {
                std::process::Command::new("hostname")
                    .output()
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            })
            .map(|n| n.trim().trim_end_matches(".local").to_string())
            .filter(|n| !n.is_empty());
        name.unwrap_or_else(|| "Computer".into())
    }
}

// Finding each other

/// A device on the same network, as it answered.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Nearby {
    pub id: String,
    pub name: String,
    /// Filled in from where the answer came.
    #[serde(default)]
    pub address: String,
    /// The server it's connected to, while it shares.
    #[serde(default)]
    pub server: Option<String>,
    /// Its inbound's port, while it shares.
    #[serde(default)]
    pub port: Option<u16>,
    /// Pairing is open there, on this port.
    #[serde(default)]
    pub pairing: Option<u16>,
    /// Filled in by the asker: the two are paired.
    #[serde(default)]
    pub paired: bool,
}

/// The networks this device is on, with each one's broadcast address.
fn networks() -> Vec<(std::net::Ipv4Addr, Option<std::net::Ipv4Addr>)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.addr {
            // Mobile data has nobody else on it.
            _ if ["rmnet", "ccmni"].iter().any(|n| i.name.starts_with(n)) => None,
            if_addrs::IfAddr::V4(v4) if !v4.ip.is_loopback() && !v4.ip.is_link_local() => {
                Some((v4.ip, v4.broadcast))
            }
            _ => None,
        })
        .collect()
}

/// Where devices asked or answered from lately. They're asked there directly
/// too, as many networks lose broadcasts or keep them from phones.
static SEEN: Mutex<Vec<(String, IpAddr, Instant)>> = Mutex::new(Vec::new());
const SEEN_FOR: Duration = Duration::from_secs(600);

/// Keeps where a device is.
pub fn seen(id: &str, at: IpAddr) {
    let mut seen = SEEN.lock().unwrap();
    seen.retain(|(i, _, t)| i != id && t.elapsed() < SEEN_FOR);
    if seen.len() >= 32 {
        seen.remove(0);
    }
    seen.push((id.into(), at, Instant::now()));
}

fn seen_at(id: Option<&str>) -> Vec<IpAddr> {
    let seen = SEEN.lock().unwrap();
    seen.iter()
        .filter(|(i, _, t)| t.elapsed() < SEEN_FOR && id.is_none_or(|id| id == i))
        .map(|(_, at, _)| *at)
        .collect()
}

/// Every address on a home network, and on the ones numbered next to it: a
/// second router makes its own, which broadcasts don't leave.
fn around(ip: std::net::Ipv4Addr) -> Vec<std::net::Ipv4Addr> {
    if !ip.is_private() {
        return Vec::new();
    }
    let [a, b, c, _] = ip.octets();
    [Some(c), c.checked_sub(1), c.checked_add(1)]
        .into_iter()
        .flatten()
        .flat_map(|c| (1..255).map(move |d| std::net::Ipv4Addr::new(a, b, c, d)))
        .filter(|other| *other != ip)
        .collect()
}

/// Asks every network for Leonida on other devices, for `wait`. With `all`,
/// each address around is asked by itself as well.
pub fn find(me: &str, wait: Duration, all: bool) -> Vec<Nearby> {
    find_on(me, wait, PORT, all)
}

fn find_on(me: &str, wait: Duration, port: u16, all: bool) -> Vec<Nearby> {
    let mut ask = ASK.to_vec();
    ask.extend_from_slice(me.as_bytes());
    let mut socks = Vec::new();
    for (ip, broadcast) in networks() {
        let Ok(sock) = UdpSocket::bind((ip, 0)) else {
            continue;
        };
        let _ = sock.set_broadcast(true);
        let _ = sock.set_nonblocking(true);
        let around = if all { around(ip) } else { Vec::new() };
        socks.push((sock, broadcast, around.into_iter()));
    }
    let mut found: Vec<Nearby> = Vec::new();
    let began = Instant::now();
    // More than once, as Wi-Fi loses some.
    let mut times = [0, 250, 550]
        .map(Duration::from_millis)
        .into_iter()
        .peekable();
    let mut buf = [0u8; 1024];
    while began.elapsed() < wait {
        let again = times.next_if(|t| began.elapsed() >= *t).is_some();
        for (sock, broadcast, around) in &mut socks {
            if again {
                if let Some(b) = broadcast {
                    let _ = sock.send_to(&ask, (*b, port));
                }
                let _ = sock.send_to(&ask, ("255.255.255.255", port));
                for at in seen_at(None) {
                    let _ = sock.send_to(&ask, (at, port));
                }
            }
            // A few at a time, or the network drops them.
            for at in around.by_ref().take(40) {
                let _ = sock.send_to(&ask, (at, port));
            }
            // An address with nobody on it can come back as an error.
            for _ in 0..200 {
                let (n, from) = match sock.recv_from(&mut buf) {
                    Ok(got) => got,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => continue,
                };
                let Ok(mut d) = serde_json::from_slice::<Nearby>(&buf[..n]) else {
                    continue;
                };
                if d.id == me || found.iter().any(|f| f.id == d.id) {
                    continue;
                }
                seen(&d.id, from.ip());
                d.address = from.ip().to_string();
                found.push(d);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    found
}

/// Reads a question to paired devices: the asker's id.
pub fn asked(packet: &[u8]) -> Option<&str> {
    let id = std::str::from_utf8(packet.strip_prefix(ASK)?).ok()?.trim();
    (!id.is_empty() && id.len() <= 64).then_some(id)
}

// Who's using whose connection

/// Sent every few seconds by a device connected through another: "leonida 2u
/// <its id> <the other's id>". Older versions don't know it and ignore it.
pub const USING: &[u8] = b"leonida 2u ";
/// How long a device counts as using this one's connection after it last said so.
const USING_FOR: Duration = Duration::from_secs(15);
/// When each device last said it uses which device's connection.
static USERS: Mutex<Vec<(String, String, Instant)>> = Mutex::new(Vec::new());
/// Devices this one stopped sharing with, until Leonida restarts.
static STOPPED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Tells the network that this device uses another's connection.
pub fn tell_using(me: &str, through: &str) {
    let mut packet = USING.to_vec();
    packet.extend_from_slice(format!("{me} {through}").as_bytes());
    for (ip, broadcast) in networks() {
        if let Ok(sock) = UdpSocket::bind((ip, 0)) {
            let _ = sock.set_broadcast(true);
            if let Some(b) = broadcast {
                let _ = sock.send_to(&packet, (b, PORT));
            }
            for at in seen_at(Some(through)) {
                let _ = sock.send_to(&packet, (at, PORT));
            }
        }
    }
}

/// A "using" packet, kept for [`users`]. Whether the device is paired is
/// checked there.
pub fn heard_using(packet: &[u8]) -> bool {
    let Some(rest) = packet
        .strip_prefix(USING)
        .and_then(|r| std::str::from_utf8(r).ok())
    else {
        return false;
    };
    let mut words = rest.split_whitespace();
    if let (Some(who), Some(through), None) = (words.next(), words.next(), words.next())
        && who.len() <= 64
        && through.len() <= 64
    {
        let mut users = USERS.lock().unwrap();
        users.retain(|(w, t, at)| !(w == who && t == through) && at.elapsed() < USING_FOR);
        users.push((who.into(), through.into(), Instant::now()));
    }
    true
}

/// The devices that said lately that they use this one's connection.
pub fn users(me: &str) -> Vec<String> {
    let stopped = STOPPED.lock().unwrap().clone();
    USERS
        .lock()
        .unwrap()
        .iter()
        .filter(|(who, t, at)| t == me && at.elapsed() < USING_FOR && !stopped.contains(who))
        .map(|(who, _, _)| who.clone())
        .collect()
}

/// Stops sharing with a device until Leonida restarts. It takes effect when
/// the connection is made again.
pub fn stop_sharing_with(id: &str) {
    let mut stopped = STOPPED.lock().unwrap();
    if !stopped.iter().any(|s| s == id) {
        stopped.push(id.into());
    }
    USERS.lock().unwrap().retain(|(w, _, _)| w != id);
}

/// Whether sharing with a device was stopped.
pub fn stopped(id: &str) -> bool {
    STOPPED.lock().unwrap().iter().any(|s| s == id)
}

// Pairing

/// Pairing that's open on this device: its code and port.
pub struct Open {
    pub code: String,
    pub port: u16,
    until: Instant,
    /// A device that paired, for the page to show.
    pub paired: Option<Device>,
    closed: bool,
}

pub static OPEN: Mutex<Option<Open>> = Mutex::new(None);

/// Whether pairing is open now, and on which port.
pub fn open_port() -> Option<u16> {
    let open = OPEN.lock().unwrap();
    open.as_ref()
        .filter(|o| !o.closed && o.paired.is_none() && Instant::now() < o.until)
        .map(|o| o.port)
}

fn new_code() -> String {
    let mut b = [0u8; 4];
    getrandom::fill(&mut b).expect("no randomness");
    format!("{:06}", u32::from_le_bytes(b) % 1_000_000)
}

/// Opens pairing: a code to show, and a listener for the other device.
/// `me` gives this device's id, name and key; `done` keeps a device that
/// paired.
pub fn open(
    me: impl Fn() -> (String, String, String) + Send + 'static,
    done: impl Fn(Device) + Send + 'static,
) -> Result<String, String> {
    close();
    let listener = TcpListener::bind(("0.0.0.0", 0)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let code = new_code();
    *OPEN.lock().unwrap() = Some(Open {
        code: code.clone(),
        port,
        until: Instant::now() + OPEN_FOR,
        paired: None,
        closed: false,
    });
    std::thread::spawn(move || {
        let mut wrong = 0;
        loop {
            let (still, code) = {
                let open = OPEN.lock().unwrap();
                match open.as_ref() {
                    Some(o)
                        if o.port == port
                            && !o.closed
                            && o.paired.is_none()
                            && Instant::now() < o.until =>
                    {
                        (true, o.code.clone())
                    }
                    _ => (false, String::new()),
                }
            };
            if !still {
                return;
            }
            let Ok((stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            let _ = stream.set_nonblocking(false);
            let (id, name, key) = me();
            match answer(stream, &code, &id, &name, &key) {
                Ok(device) => {
                    done(device.clone());
                    if let Some(o) = OPEN.lock().unwrap().as_mut()
                        && o.port == port
                    {
                        o.paired = Some(device);
                    }
                    return;
                }
                Err(Wrong::Code) => {
                    wrong += 1;
                    if wrong >= TRIES {
                        // Too many guesses: this code is done.
                        if let Some(o) = OPEN.lock().unwrap().as_mut()
                            && o.port == port
                        {
                            o.code = new_code();
                        }
                        wrong = 0;
                    }
                }
                Err(Wrong::Other) => {}
            }
        }
    });
    Ok(code)
}

/// The code to show now, which changes after too many wrong ones, and a
/// device that paired.
pub fn status() -> (Option<String>, Option<Device>) {
    let open = OPEN.lock().unwrap();
    match open.as_ref() {
        Some(o) if !o.closed => (
            (o.paired.is_none() && Instant::now() < o.until).then(|| o.code.clone()),
            o.paired.clone(),
        ),
        _ => (None, None),
    }
}

pub fn close() {
    if let Some(o) = OPEN.lock().unwrap().as_mut() {
        o.closed = true;
    }
}

enum Wrong {
    Code,
    Other,
}

#[derive(Serialize, Deserialize)]
struct Hello {
    id: String,
    name: String,
    msg: String,
}

#[derive(Serialize, Deserialize)]
struct Reply {
    msg: String,
    sealed: String,
}

#[derive(Serialize, Deserialize)]
struct Last {
    sealed: String,
}

/// What each side tells the other, sealed with the agreed key.
#[derive(Serialize, Deserialize)]
struct Inside {
    id: String,
    name: String,
    key: String,
}

fn derive(k: &[u8], label: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"leonida-pairing ");
    h.update(label.as_bytes());
    h.update(k);
    h.finalize().into()
}

/// Each direction has its own key, so one nonce is enough.
fn seal(k: &[u8], label: &str, inside: &Inside) -> String {
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&derive(k, label)));
    let plain = serde_json::to_vec(inside).unwrap_or_default();
    let sealed = cipher
        .encrypt(Nonce::from_slice(&[0u8; 12]), plain.as_slice())
        .unwrap_or_default();
    STANDARD.encode(sealed)
}

fn unseal(k: &[u8], label: &str, sealed: &str) -> Option<Inside> {
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&derive(k, label)));
    let bytes = STANDARD.decode(sealed).ok()?;
    let plain = cipher
        .decrypt(Nonce::from_slice(&[0u8; 12]), bytes.as_slice())
        .ok()?;
    serde_json::from_slice(&plain).ok()
}

fn shared_key(k: &[u8]) -> String {
    STANDARD.encode(derive(k, "shared"))
}

fn read_line<T: for<'a> Deserialize<'a>>(r: &mut BufReader<TcpStream>) -> Option<T> {
    let mut line = String::new();
    let mut limited = std::io::Read::take(r, 8192);
    limited.read_line(&mut line).ok()?;
    serde_json::from_str(line.trim()).ok()
}

fn write_line(w: &mut impl Write, v: &impl Serialize) -> Option<()> {
    let mut b = serde_json::to_vec(v).ok()?;
    b.push(b'\n');
    w.write_all(&b).ok()
}

use spake2::{Ed25519Group, Identity, Password, Spake2};

fn ids() -> (Identity, Identity) {
    (
        Identity::new(b"leonida-asks"),
        Identity::new(b"leonida-shows"),
    )
}

/// The device showing the code answers the one that typed it.
fn answer(stream: TcpStream, code: &str, id: &str, name: &str, key: &str) -> Result<Device, Wrong> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let mut w = stream.try_clone().map_err(|_| Wrong::Other)?;
    let mut r = BufReader::new(stream);
    let hello: Hello = read_line(&mut r).ok_or(Wrong::Other)?;
    let (asks, shows) = ids();
    let (s, msg) = Spake2::<Ed25519Group>::start_b(&Password::new(code.as_bytes()), &asks, &shows);
    let theirs = STANDARD.decode(&hello.msg).map_err(|_| Wrong::Other)?;
    let k = s.finish(&theirs).map_err(|_| Wrong::Other)?;
    let me = Inside {
        id: id.into(),
        name: name.into(),
        key: key.into(),
    };
    write_line(
        &mut w,
        &Reply {
            msg: STANDARD.encode(msg),
            sealed: seal(&k, "shows", &me),
        },
    )
    .ok_or(Wrong::Other)?;
    // A wrong code gives a different key, so this won't open.
    let last: Last = read_line(&mut r).ok_or(Wrong::Code)?;
    let them = unseal(&k, "asks", &last.sealed).ok_or(Wrong::Code)?;
    if them.id != hello.id || them.key.is_empty() {
        return Err(Wrong::Other);
    }
    Ok(Device {
        id: them.id,
        name: clean(&them.name),
        shared: shared_key(&k),
        theirs: them.key,
        added: now(),
    })
}

/// Pairs with a device showing `code`, at `address` and `port`.
pub fn pair(
    address: IpAddr,
    port: u16,
    code: &str,
    id: &str,
    name: &str,
    key: &str,
) -> Result<Device, String> {
    let code: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    if code.len() != 6 {
        return Err("The code has six digits".into());
    }
    let stream =
        TcpStream::connect_timeout(&SocketAddr::new(address, port), Duration::from_secs(5))
            .map_err(|_| "Couldn't reach that device. Is it still showing its code?".to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let mut w = stream.try_clone().map_err(|e| e.to_string())?;
    let mut r = BufReader::new(stream);
    let (asks, shows) = ids();
    let (s, msg) = Spake2::<Ed25519Group>::start_a(&Password::new(code.as_bytes()), &asks, &shows);
    let lost = || "The other device stopped pairing".to_string();
    write_line(
        &mut w,
        &Hello {
            id: id.into(),
            name: name.into(),
            msg: STANDARD.encode(msg),
        },
    )
    .ok_or_else(lost)?;
    let reply: Reply = read_line(&mut r).ok_or_else(lost)?;
    let theirs = STANDARD.decode(&reply.msg).map_err(|_| lost())?;
    let k = s.finish(&theirs).map_err(|_| lost())?;
    let Some(them) = unseal(&k, "shows", &reply.sealed) else {
        return Err("Wrong code".into());
    };
    let me = Inside {
        id: id.into(),
        name: name.into(),
        key: key.into(),
    };
    write_line(
        &mut w,
        &Last {
            sealed: seal(&k, "asks", &me),
        },
    )
    .ok_or_else(lost)?;
    if them.key.is_empty() || them.id.is_empty() {
        return Err(lost());
    }
    Ok(Device {
        id: them.id,
        name: clean(&them.name),
        shared: shared_key(&k),
        theirs: them.key,
        added: now(),
    })
}

/// A name from another device: one line, not too long.
fn clean(name: &str) -> String {
    let n: String = name.chars().filter(|c| !c.is_control()).take(48).collect();
    let n = n.trim();
    if n.is_empty() {
        "Device".into()
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_with_the_right_code_only() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let shows = std::thread::spawn(move || {
            let mut out = Vec::new();
            for _ in 0..2 {
                let (s, _) = listener.accept().unwrap();
                out.push(answer(s, "123456", "A", "Laptop", "keyA").ok());
            }
            out
        });
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        let wrong = pair(ip, port, "654321", "B", "Phone", "keyB");
        assert_eq!(wrong.unwrap_err(), "Wrong code");
        let right = pair(ip, port, "123 456", "B", "Phone", "keyB").unwrap();
        let answers = shows.join().unwrap();
        assert!(answers[0].is_none());
        let a = answers[1].clone().unwrap();
        assert_eq!(
            (
                right.id.as_str(),
                right.name.as_str(),
                right.theirs.as_str()
            ),
            ("A", "Laptop", "keyA")
        );
        assert_eq!(
            (a.id.as_str(), a.name.as_str(), a.theirs.as_str()),
            ("B", "Phone", "keyB")
        );
        assert_eq!(a.shared, right.shared);
    }

    #[test]
    fn links_and_inbounds() {
        let d = Device {
            id: "x".into(),
            name: "Laptop".into(),
            shared: random_key(),
            theirs: random_key(),
            added: 0,
        };
        let link = link(&d, "192.168.1.5", 10813, "Germany via Laptop");
        let config = crate::xray::config(&link, &crate::settings::Settings::default()).unwrap();
        let server = &config["outbounds"][0]["settings"]["servers"][0];
        assert_eq!(server["address"], "192.168.1.5");
        assert_eq!(server["method"], METHOD);
        assert_eq!(server["password"], format!("{}:{}", d.theirs, d.shared));
        let mut p = Pairing::default();
        p.ensure();
        assert!(p.share(1).is_none());
        p.add(d.clone());
        let i = inbound(&p.share(10813).unwrap());
        assert_eq!(i["settings"]["clients"][0]["password"], d.shared.as_str());
    }

    /// Two devices on this computer's network: finding, pairing with a
    /// code, finding again as paired, and the configs for the shared
    /// connection, written to LEONIDA_E2E for xray to run.
    #[test]
    #[ignore]
    fn end_to_end() {
        use std::sync::{Arc, Mutex as M};
        let port = 10899;
        let mut a = Pairing {
            name: "Laptop".into(),
            ..Default::default()
        };
        a.ensure();
        let a = Arc::new(M::new(a));
        let sock = UdpSocket::bind(("0.0.0.0", port)).unwrap();
        let answers = a.clone();
        std::thread::spawn(move || {
            crate::nearby::serve(
                &sock,
                || None,
                |asker| {
                    let a = answers.lock().unwrap();
                    let pairing = open_port();
                    if pairing.is_none() && a.device(asker).is_none() {
                        return None;
                    }
                    Some(Nearby {
                        id: a.id.clone(),
                        name: a.name.clone(),
                        address: String::new(),
                        server: Some("Frankfurt".into()),
                        port: Some(SHARE_PORT),
                        pairing,
                        paired: false,
                    })
                },
            )
        });
        let me = a.clone();
        let done = a.clone();
        let code = open(
            move || {
                let a = me.lock().unwrap();
                (a.id.clone(), a.name.clone(), a.key.clone())
            },
            move |d| done.lock().unwrap().add(d),
        )
        .unwrap();
        let mut b = Pairing {
            name: "Phone".into(),
            ..Default::default()
        };
        b.ensure();

        let found = find_on(&b.id, Duration::from_millis(900), port, false);
        println!("found {found:?}");
        let there = found
            .iter()
            .find(|d| d.name == "Laptop")
            .expect("didn't find the other device");
        assert!(there.pairing.is_some());
        let ip: IpAddr = there.address.parse().unwrap();
        assert!(
            pair(ip, there.pairing.unwrap(), "000000", &b.id, &b.name, &b.key).is_err()
                || code == "000000"
        );
        let device = pair(ip, there.pairing.unwrap(), &code, &b.id, &b.name, &b.key).unwrap();
        b.add(device.clone());
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(status().1.map(|d| d.name), Some("Phone".into()));
        assert_eq!(a.lock().unwrap().devices.len(), 1);
        close();

        // Paired now, it answers with pairing closed.
        let found = find_on(&b.id, Duration::from_millis(900), port, false);
        let there = found
            .iter()
            .find(|d| d.name == "Laptop")
            .expect("paired device didn't answer");
        assert_eq!(there.pairing, None);
        // A stranger gets nothing.
        assert!(
            find_on("someone", Duration::from_millis(900), port, false)
                .iter()
                .all(|d| d.name != "Laptop")
        );

        if let Ok(dir) = std::env::var("LEONIDA_E2E") {
            let share = a.lock().unwrap().share(SHARE_PORT).unwrap();
            let server = serde_json::json!({
                "log": { "loglevel": "info" },
                "inbounds": [inbound(&share)],
                "outbounds": [{ "protocol": "freedom" }],
            });
            std::fs::write(format!("{dir}/server.json"), server.to_string()).unwrap();
            let s = crate::settings::Settings {
                socks_port: 10898,
                http_port: 10897,
                ..Default::default()
            };
            let l = link(&device, &there.address, SHARE_PORT, "Frankfurt via Laptop");
            let client = crate::xray::config(&l, &s).unwrap();
            std::fs::write(format!("{dir}/client.json"), client.to_string()).unwrap();
            println!("address {}", there.address);
        }
    }

    #[test]
    fn asks_the_networks_next_to_it_too() {
        let all = around("192.168.101.7".parse().unwrap());
        assert_eq!(all.len(), 3 * 254 - 1);
        assert!(all.contains(&"192.168.100.151".parse().unwrap()));
        assert!(around("30.193.30.170".parse().unwrap()).is_empty());
        assert_eq!(around("10.0.0.2".parse().unwrap()).len(), 2 * 254 - 1);
    }

    #[test]
    fn reads_questions() {
        assert_eq!(asked(b"leonida 2 abc"), Some("abc"));
        assert_eq!(asked(b"leonida? 1"), None);
        assert!(heard_using(b"leonida 2u aaa bbb"));
        assert_eq!(users("bbb"), vec!["aaa".to_string()]);
        assert!(users("ccc").is_empty());
        assert_eq!(asked(b"leonida 2u aaa bbb"), None);
        stop_sharing_with("aaa");
        assert!(users("bbb").is_empty() && stopped("aaa"));
    }
}
