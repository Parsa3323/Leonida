//! An SSH server as a VPN: everything goes through it the way `ssh -D` does.
//! Any server one can sign in to works, as long as it allows forwarding.
//!
//! `ssh://user:password@host:22?key=…&passphrase=…&hostkey=SHA256:…#Name`,
//! with the private key in base64. All but the user and host are optional.

use super::{Opening, Way};
use crate::profile::decode_b64;
use russh::ChannelOpenFailure;
use russh::client::{self, Handle};
use russh::keys::PublicKeyOrCertificate;
use russh::keys::{HashAlg, PrivateKey, PrivateKeyWithHashAlg};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct Link {
    pub name: Option<String>,
    pub host: String,
    pub port: u16,
    user: String,
    password: String,
    key: Option<String>,
    passphrase: Option<String>,
    /// The server has to have this one.
    fingerprint: Option<String>,
}

pub fn is_link(raw: &str) -> bool {
    raw.get(..6)
        .is_some_and(|s| s.eq_ignore_ascii_case("ssh://"))
}

pub fn parse(raw: &str) -> Result<Link, String> {
    const BAD: &str = "Not an SSH link. It looks like ssh://user:password@server:22";
    let url = url::Url::parse(raw.trim()).map_err(|_| BAD)?;
    let text = |s: &str| {
        percent_encoding::percent_decode_str(s)
            .decode_utf8_lossy()
            .into_owned()
    };
    let host = url.host_str().filter(|h| !h.is_empty()).ok_or(BAD)?;
    let user = text(url.username());
    if user.is_empty() {
        return Err("The SSH link has no username".into());
    }
    let mut link = Link {
        name: url.fragment().map(text).filter(|n| !n.trim().is_empty()),
        host: host.trim_matches(['[', ']']).to_string(),
        port: url.port().unwrap_or(22),
        user,
        password: url.password().map(text).unwrap_or_default(),
        key: None,
        passphrase: None,
        fingerprint: None,
    };
    for (k, v) in url.query_pairs() {
        // In a query + means a space, and base64 has it as itself.
        let v = v.to_string();
        match k.as_ref() {
            "key" => {
                let pem = decode_b64(&v.replace(' ', "+")).and_then(|b| String::from_utf8(b).ok());
                link.key = Some(pem.ok_or("The SSH link's key can't be read")?);
            }
            "passphrase" => link.passphrase = Some(v).filter(|v| !v.is_empty()),
            "hostkey" => {
                link.fingerprint = Some(v.replace(' ', "+")).filter(|v| !v.is_empty());
            }
            _ => {}
        }
    }
    if link.password.is_empty() && link.key.is_none() {
        return Err("The SSH link needs a password or a private key".into());
    }
    Ok(link)
}

/// Checks that the server is the one it was before.
struct Check {
    wanted: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
}

impl client::Handler for Check {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = match key {
            PublicKeyOrCertificate::PublicKey { key, .. } => {
                key.fingerprint(HashAlg::Sha256).to_string()
            }
            PublicKeyOrCertificate::Certificate(c) => {
                c.public_key().fingerprint(HashAlg::Sha256).to_string()
            }
        };
        let fine = self.wanted.as_ref().is_none_or(|w| *w == key);
        *self.seen.lock().unwrap() = Some(key);
        Ok(fine)
    }
}

/// The servers' keys as they were the first time, by server.
struct Known {
    file: PathBuf,
    server: String,
}

impl Known {
    fn new(dir: &Path, link: &Link) -> Self {
        let hash = Sha256::digest(format!("{}:{}", link.host, link.port));
        Known {
            file: dir.join("ssh-servers.json"),
            server: hash.iter().take(16).map(|b| format!("{b:02x}")).collect(),
        }
    }

    fn all(&self) -> HashMap<String, String> {
        std::fs::read(&self.file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn get(&self) -> Option<String> {
        self.all().remove(&self.server)
    }

    fn keep(&self, key: String) {
        let mut all = self.all();
        if all.get(&self.server) != Some(&key) {
            all.insert(self.server.clone(), key);
            if let Ok(b) = serde_json::to_vec(&all) {
                let _ = crate::write_safely(&self.file, &b);
            }
        }
    }
}

pub struct Ssh {
    link: Link,
    key: Option<Arc<PrivateKey>>,
    known: Known,
    /// Kept, as looking the name up again could need this very connection.
    at: Vec<SocketAddr>,
    session: tokio::sync::Mutex<Option<Arc<Handle<Check>>>>,
    stale: std::sync::atomic::AtomicBool,
}

impl Ssh {
    pub async fn connect(link: Link, server: Option<&str>, dir: &Path) -> Result<Self, String> {
        let key = link
            .key
            .as_deref()
            .map(|k| {
                russh::keys::decode_secret_key(k, link.passphrase.as_deref()).map_err(|e| match e {
                    russh::keys::Error::KeyIsEncrypted => {
                        "The private key has a password, and the profile doesn't have it"
                    }
                    _ if link.passphrase.is_some() => {
                        "The private key can't be opened. Its password may be wrong"
                    }
                    _ => "The private key can't be read",
                })
            })
            .transpose()?
            .map(Arc::new);
        let host = server.unwrap_or(&link.host);
        let mut at: Vec<_> = tokio::net::lookup_host((host, link.port))
            .await
            .map_err(|_| format!("Couldn't find the server {}", link.host))?
            .collect();
        at.sort_by_key(|a| a.is_ipv6());
        let ssh = Ssh {
            known: Known::new(dir, &link),
            link,
            key,
            at,
            session: Default::default(),
            stale: Default::default(),
        };
        let session = ssh.sign_in().await?;
        *ssh.session.lock().await = Some(Arc::new(session));
        Ok(ssh)
    }

    async fn sign_in(&self) -> Result<Handle<Check>, String> {
        tokio::time::timeout(WAIT, self.sign_in_now())
            .await
            .map_err(|_| "The SSH server didn't answer in time")?
    }

    async fn sign_in_now(&self) -> Result<Handle<Check>, String> {
        let mut config = client::Config::default();
        config.nodelay = true;
        // Fast ones far away need a lot on its way at once.
        config.window_size = if cfg!(mobile) { 8 << 20 } else { 16 << 20 };
        config.maximum_packet_size = 65535;
        // Often enough to notice a dead one. A phone waking up for it every
        // time would cost battery.
        let every = if cfg!(mobile) { 60 } else { 20 };
        config.keepalive_interval = Some(Duration::from_secs(every));
        config.keepalive_max = 2;
        let seen = Arc::new(Mutex::new(None));
        let wanted = self.link.fingerprint.clone().or_else(|| self.known.get());
        let check = Check {
            wanted: wanted.clone(),
            seen: seen.clone(),
        };
        let made = client::connect(Arc::new(config), &self.at[..], check).await;
        let key = seen.lock().unwrap().take();
        if wanted.is_some() && key.is_some() && key != wanted {
            return Err(
                "This isn't the SSH server it was before: its key changed. If its owner set it up again, remove the profile and add it again"
                    .into(),
            );
        }
        let mut session = made.map_err(|e| match e {
            russh::Error::IO(_) => "Couldn't reach the SSH server".to_string(),
            e => format!("The SSH server didn't connect: {e}"),
        })?;
        let said = |e: russh::Error| format!("The SSH server didn't let you in: {e}");
        let mut fine = false;
        if let Some(key) = &self.key {
            let hash = session
                .best_supported_rsa_hash()
                .await
                .map_err(said)?
                .flatten();
            let key = PrivateKeyWithHashAlg::new(key.clone(), hash);
            fine = session
                .authenticate_publickey(&self.link.user, key)
                .await
                .map_err(said)?
                .success();
        }
        if !fine && !self.link.password.is_empty() {
            fine = session
                .authenticate_password(&self.link.user, &self.link.password)
                .await
                .map_err(said)?
                .success();
            if !fine {
                fine = self.answer_prompts(&mut session).await.map_err(said)?;
            }
        }
        if !fine {
            return Err(if self.link.password.is_empty() {
                "The SSH server refused the username or the key".into()
            } else {
                "The SSH server refused the username or password".into()
            });
        }
        if let Some(key) = key {
            self.known.keep(key);
        }
        Ok(session)
    }

    /// Servers that ask for the password as a question.
    async fn answer_prompts(&self, session: &mut Handle<Check>) -> Result<bool, russh::Error> {
        use client::KeyboardInteractiveAuthResponse as Now;
        let mut now = session
            .authenticate_keyboard_interactive_start(&self.link.user, None)
            .await?;
        for _ in 0..3 {
            match now {
                Now::Success => return Ok(true),
                Now::Failure { .. } => return Ok(false),
                Now::InfoRequest { prompts, .. } => {
                    let answers = prompts.iter().map(|_| self.link.password.clone()).collect();
                    now = session
                        .authenticate_keyboard_interactive_respond(answers)
                        .await?;
                }
            }
        }
        Ok(matches!(now, Now::Success))
    }

    /// The session in use, or a new one once it ended.
    async fn session(&self) -> Result<Arc<Handle<Check>>, String> {
        let mut slot = self.session.lock().await;
        let stale = self.stale.swap(false, std::sync::atomic::Ordering::SeqCst);
        if let Some(s) = slot.as_ref()
            && !stale
            && !s.is_closed()
        {
            return Ok(s.clone());
        }
        *slot = None;
        let new = Arc::new(self.sign_in().await?);
        *slot = Some(new.clone());
        Ok(new)
    }
}

impl Way for Ssh {
    fn open<'a>(&'a self, host: String, port: u16) -> Opening<'a> {
        Box::pin(async move {
            for again in [true, false] {
                let session = self.session().await?;
                let channel = session.channel_open_direct_tcpip(&host, port.into(), "127.0.0.1", 0);
                match tokio::time::timeout(WAIT, channel).await {
                    Ok(Ok(c)) => {
                        return Ok(Box::new(Held {
                            stream: c.into_stream(),
                            _session: session,
                        }) as Box<dyn super::Stream>);
                    }
                    Ok(Err(russh::Error::ChannelOpenFailure(why))) => {
                        return Err(match why {
                            ChannelOpenFailure::AdministrativelyProhibited => {
                                "The SSH server doesn't allow forwarding".into()
                            }
                            _ => "The SSH server couldn't reach it".into(),
                        });
                    }
                    // It ended just now.
                    Ok(Err(_)) if again => {}
                    Ok(Err(e)) => return Err(e.to_string()),
                    Err(_) => return Err("The SSH server took too long".into()),
                }
            }
            Err("The SSH connection ended".into())
        })
    }

    fn renew(&self) {
        self.stale.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// A connection through the session, which stays while one is open.
struct Held<S> {
    stream: S,
    _session: Arc<Handle<Check>>,
}

impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for Held<S> {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl<S: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for Held<S> {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.stream).poll_write(cx, buf)
    }
    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.stream).poll_flush(cx)
    }
    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}
