//! A computer on a phone's hotspot finds Leonida on the phone, to connect
//! through the phone's own connection instead of a server of its own.
//!
//! The computer broadcasts a short question on the hotspot; the phone,
//! when it shares its connection, answers with where its proxy listens.
//! A password is never sent: the computer asks the person for it.

use serde::{Deserialize, Serialize};
use std::net::UdpSocket;
#[cfg(desktop)]
use std::time::{Duration, Instant};

const PORT: u16 = 10811;
const ASK: &[u8] = b"leonida? 1";

/// A phone sharing its connection, as the computer sees it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Phone {
    /// Filled in by the computer, from where the answer came.
    #[serde(default)]
    pub address: String,
    pub port: u16,
    /// The phone's name, like "Galaxy S25".
    pub device: String,
    /// The server the phone is connected to.
    pub server: String,
    /// The proxy wants a username and password.
    pub auth: bool,
}

/// Ask the network for a phone, waiting at most `wait`.
///
/// The question goes out on every network the computer is on, to each one's
/// own broadcast address. A plain 255.255.255.255 leaves through one adapter
/// only, which often isn't the hotspot: a cable that's plugged in, or a VPN's.
#[cfg(desktop)]
pub fn find(wait: Duration) -> Option<Phone> {
    let mut socks = Vec::new();
    for iface in if_addrs::get_if_addrs().unwrap_or_default() {
        let if_addrs::IfAddr::V4(v4) = iface.addr else {
            continue;
        };
        // Loopback, and the address Windows makes up when nothing answers.
        if v4.ip.is_loopback() || v4.ip.is_link_local() {
            continue;
        }
        let Ok(sock) = UdpSocket::bind((v4.ip, 0)) else {
            continue;
        };
        let _ = sock.set_broadcast(true);
        let _ = sock.set_nonblocking(true);
        if let Some(b) = v4.broadcast {
            let _ = sock.send_to(ASK, (b, PORT));
        }
        let _ = sock.send_to(ASK, ("255.255.255.255", PORT));
        socks.push(sock);
    }
    if socks.is_empty() {
        let sock = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
        sock.set_broadcast(true).ok()?;
        sock.set_nonblocking(true).ok()?;
        sock.send_to(ASK, ("255.255.255.255", PORT)).ok()?;
        socks.push(sock);
    }
    let end = Instant::now() + wait;
    let mut buf = [0u8; 1024];
    while Instant::now() < end {
        for sock in &socks {
            if let Ok((n, from)) = sock.recv_from(&mut buf)
                && let Ok(mut phone) = serde_json::from_slice::<Phone>(&buf[..n])
            {
                phone.address = from.ip().to_string();
                return Some(phone);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

/// Answer computers that ask, for as long as Leonida runs. `now` says what
/// to answer, or None while there's nothing to share.
#[cfg(mobile)]
pub fn answer(now: impl Fn() -> Option<Phone> + Send + 'static) {
    std::thread::spawn(move || {
        let Ok(sock) = UdpSocket::bind(("0.0.0.0", PORT)) else {
            return;
        };
        let mut buf = [0u8; 64];
        while let Ok((n, from)) = sock.recv_from(&mut buf) {
            if &buf[..n] != ASK {
                continue;
            }
            if let Some(phone) = now()
                && let Ok(body) = serde_json::to_vec(&phone)
            {
                let _ = sock.send_to(&body, from);
            }
        }
    });
}

/// The phone's model name.
#[cfg(mobile)]
pub fn device() -> String {
    std::process::Command::new("getprop")
        .arg("ro.product.model")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Phone".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in phone on this computer answers the broadcast.
    #[cfg(desktop)]
    #[test]
    fn finds_a_phone_that_answers() {
        let Ok(phone) = UdpSocket::bind(("0.0.0.0", PORT)) else {
            return;
        };
        std::thread::spawn(move || {
            let mut buf = [0u8; 64];
            let (n, from) = phone.recv_from(&mut buf).unwrap();
            assert_eq!(&buf[..n], ASK);
            phone
                .send_to(
                    br#"{"port":10810,"device":"Pixel","server":"Germany","auth":true}"#,
                    from,
                )
                .unwrap();
        });
        let found = find(Duration::from_secs(2)).expect("no answer");
        assert_eq!(
            (found.port, found.auth, found.device.as_str()),
            (10810, true, "Pixel")
        );
        assert!(!found.address.is_empty());
    }

    #[test]
    fn answer_reads_without_an_address() {
        let p: Phone = serde_json::from_str(
            r#"{"port":10810,"device":"Pixel","server":"Germany","auth":false}"#,
        )
        .unwrap();
        assert_eq!(p.port, 10810);
        assert!(p.address.is_empty());
    }
}
