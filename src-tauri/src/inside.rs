//! Leonida's own way into OpenVPN's tunnel on a phone.
//!
//! Android's VPN leaves Leonida out, so that OpenVPN reaches its server. A
//! connection bound to the tunnel's interface goes in anyway, and never around
//! it. Names are asked in there too. Not every phone allows it, so failing here
//! doesn't say that the server is at fault.

use std::net::Ipv4Addr;
#[cfg(target_os = "android")]
pub use way::enter;

#[cfg(target_os = "android")]
mod way {
    use super::{addresses, question};
    use reqwest::dns::{Addrs, Name, Resolve, Resolving};
    use std::io;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpSocket;

    /// Loads pages through the interface with this name.
    pub fn enter(
        b: reqwest::ClientBuilder,
        tun: &str,
        dns: Vec<Ipv4Addr>,
    ) -> reqwest::ClientBuilder {
        let names = Names {
            tun: tun.to_string(),
            dns,
        };
        b.interface(tun).dns_resolver(Arc::new(names))
    }

    #[derive(Clone)]
    struct Names {
        tun: String,
        dns: Vec<Ipv4Addr>,
    }

    impl Resolve for Names {
        fn resolve(&self, name: Name) -> Resolving {
            let this = self.clone();
            Box::pin(async move {
                let mut last = io::Error::other("no name servers");
                for at in this.dns.iter().take(2) {
                    let asked = this.ask((*at, 53).into(), name.as_str());
                    match tokio::time::timeout(Duration::from_secs(4), asked).await {
                        Ok(Ok(found)) => {
                            let all = found.into_iter().map(|ip| SocketAddr::from((ip, 0)));
                            return Ok(Box::new(all.collect::<Vec<_>>().into_iter()) as Addrs);
                        }
                        Ok(Err(e)) => last = e,
                        Err(_) => last = io::ErrorKind::TimedOut.into(),
                    }
                }
                Err(last.into())
            })
        }
    }

    impl Names {
        /// Over TCP, as the settings' name servers are asked everywhere.
        async fn ask(&self, at: SocketAddr, name: &str) -> io::Result<Vec<Ipv4Addr>> {
            let socket = TcpSocket::new_v4()?;
            socket.bind_device(Some(self.tun.as_bytes()))?;
            let mut to = socket.connect(at).await?;
            let q = question(name).ok_or(io::ErrorKind::InvalidInput)?;
            to.write_all(&(q.len() as u16).to_be_bytes()).await?;
            to.write_all(&q).await?;
            let mut reply = vec![0; usize::from(to.read_u16().await?)];
            to.read_exact(&mut reply).await?;
            let found = addresses(&reply).unwrap_or_default();
            if found.is_empty() {
                return Err(io::ErrorKind::NotFound.into());
            }
            Ok(found)
        }
    }
}

/// Asks for a name's IPv4 addresses.
fn question(name: &str) -> Option<Vec<u8>> {
    let mut q = vec![0x4c, 0x65, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in name.trim_end_matches('.').split('.') {
        let len = u8::try_from(part.len())
            .ok()
            .filter(|l| (1..64).contains(l))?;
        q.push(len);
        q.extend(part.as_bytes());
    }
    q.extend([0, 0, 1, 0, 1]);
    Some(q)
}

/// The addresses in a reply.
fn addresses(r: &[u8]) -> Option<Vec<Ipv4Addr>> {
    let word = |at: usize| {
        Some(usize::from(u16::from_be_bytes([
            *r.get(at)?,
            *r.get(at + 1)?,
        ])))
    };
    /// Where a name ends.
    fn past(r: &[u8], mut at: usize) -> Option<usize> {
        loop {
            match *r.get(at)? {
                0 => return Some(at + 1),
                n if n >= 0xc0 => return Some(at + 2),
                n => at += usize::from(n) + 1,
            }
        }
    }
    let mut at = 12;
    for _ in 0..word(4)? {
        at = past(r, at)? + 4;
    }
    let mut found = Vec::new();
    for _ in 0..word(6)? {
        at = past(r, at)?;
        let (kind, len) = (word(at)?, word(at + 8)?);
        let data = r.get(at + 10..at + 10 + len)?;
        if kind == 1
            && let Ok(ip) = <[u8; 4]>::try_from(data)
        {
            found.push(ip.into());
        }
        at += 10 + len;
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_replies() {
        let mut r = question("www.example.com").unwrap();
        assert_eq!(r.len(), 12 + 17 + 4);
        assert_eq!(addresses(&r), Some(vec![]));
        r[7] = 2;
        // Another name for it, then the address.
        r.extend([0xc0, 12, 0, 5, 0, 1, 0, 0, 0, 9, 0, 2, 0xc0, 12]);
        r.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 9, 0, 4, 192, 0, 2, 7]);
        assert_eq!(addresses(&r), Some(vec![Ipv4Addr::new(192, 0, 2, 7)]));
        for cut in 0..r.len() {
            let _ = addresses(&r[..cut]);
        }
        assert!(question("a..b").is_none());
    }
}
