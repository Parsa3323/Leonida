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
#[cfg(desktop)]
pub fn find(wait: Duration) -> Option<Phone> {
    let sock = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    sock.set_broadcast(true).ok()?;
    sock.send_to(ASK, ("255.255.255.255", PORT)).ok()?;
    let end = Instant::now() + wait;
    let mut buf = [0u8; 1024];
    while let Some(left) = end
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
    {
        sock.set_read_timeout(Some(left)).ok()?;
        let (n, from) = sock.recv_from(&mut buf).ok()?;
        if let Ok(mut phone) = serde_json::from_slice::<Phone>(&buf[..n]) {
            phone.address = from.ip().to_string();
            return Some(phone);
        }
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
