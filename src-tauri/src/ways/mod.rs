//! Ways to a server that xray doesn't know itself. Each of them runs here and
//! gives a SOCKS proxy on localhost, which xray then connects through, so
//! rules, per app settings, sharing and the counts work the same with all.

#[cfg(any(target_os = "android", desktop))]
pub mod both;
pub mod chain;
#[cfg(desktop)]
pub mod nets;
#[cfg(any(target_os = "android", desktop))]
pub mod pick;
pub mod ssh;

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

pub type Opening<'a> = Pin<Box<dyn Future<Output = Result<Box<dyn Stream>, String>> + Send + 'a>>;

/// Something that reaches an address from where the server is.
pub trait Way: Send + Sync + 'static {
    fn open<'a>(&'a self, host: String, port: u16) -> Opening<'a>;
    /// The phone moved to another network: what's open no longer works.
    #[cfg_attr(desktop, allow(dead_code))]
    fn renew(&self) {}
}

struct Running {
    #[cfg_attr(desktop, allow(dead_code))]
    way: Arc<dyn Way>,
    task: tokio::task::JoinHandle<()>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

/// Whether a link is for one of these.
pub fn is_link(raw: &str) -> bool {
    ssh::is_link(raw)
}

/// The link xray can use for this one: with a way of these in it, the way is
/// opened first and a local proxy takes its place. Others stay as they are.
pub async fn ready(raw: &str, server: Option<&str>, dir: &Path) -> Result<String, String> {
    close();
    if is_link(raw) {
        return open(raw, server, dir).await;
    }
    if chain::is_link(raw) {
        let mut links = chain::parse(raw)?;
        if is_link(&links[0]) {
            links[0] = open(&links[0], server, dir).await?;
            return Ok(chain::to_link(&links));
        }
    }
    Ok(raw.to_string())
}

/// Connects to the server of a link, and gives the link of a local proxy
/// through it. `server` is its address when it's looked up already.
pub async fn open(raw: &str, server: Option<&str>, dir: &Path) -> Result<String, String> {
    let way: Arc<dyn Way> = if ssh::is_link(raw) {
        Arc::new(ssh::Ssh::connect(ssh::parse(raw)?, server, dir).await?)
    } else {
        return Err("Leonida doesn't know this kind of link".into());
    };
    begin(way).await
}

async fn begin(way: Arc<dyn Way>) -> Result<String, String> {
    let (link, task) = serve(way.clone()).await?;
    let old = RUNNING.lock().unwrap().replace(Running { way, task });
    if let Some(old) = old {
        old.task.abort();
    }
    Ok(link)
}

/// Ends it, and everything open through it.
pub fn close() {
    #[cfg(target_os = "android")]
    both::off();
    if let Some(r) = RUNNING.lock().unwrap().take() {
        r.task.abort();
    }
}

#[cfg(mobile)]
pub fn renew() {
    if let Some(r) = RUNNING.lock().unwrap().as_ref() {
        r.way.renew();
    }
}

/// The widgets' connection ended, or moved to another network.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_leonida_app_Native_way(
    _: jni::JNIEnv,
    _: jni::objects::JObject,
    on: jni::sys::jboolean,
) {
    if on == 0 { close() } else { renew() }
}

fn secret() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

/// Gives the proxy's link. Only who has it gets in, as other apps on the
/// device can reach localhost too.
async fn serve(way: Arc<dyn Way>) -> Result<(String, tokio::task::JoinHandle<()>), String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let pass = secret()?;
    let link = format!("socks://leonida:{pass}@127.0.0.1:{port}");
    let task = tokio::spawn(async move {
        // Dropped with this task, which ends the connections in it.
        let mut open = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                Ok((client, _)) = listener.accept() => {
                    let (way, pass) = (way.clone(), pass.clone());
                    open.spawn(async move { let _ = answer(client, way, &pass).await; });
                }
                Some(_) = open.join_next() => {}
            }
        }
    });
    Ok((link, task))
}

/// One SOCKS5 connection.
async fn answer(mut client: TcpStream, way: Arc<dyn Way>, pass: &str) -> std::io::Result<()> {
    client.set_nodelay(true)?;
    let hello = Duration::from_secs(10);
    let asked = tokio::time::timeout(hello, greet(&mut client, pass)).await??;
    let Some((host, port)) = asked else {
        return Ok(());
    };
    let mut server = match way.open(host, port).await {
        Ok(s) => s,
        Err(_) => return reply(&mut client, 5).await,
    };
    reply(&mut client, 0).await?;
    tokio::io::copy_bidirectional_with_sizes(&mut client, &mut server, 64 * 1024, 64 * 1024)
        .await
        .map(|_| ())
}

async fn reply(client: &mut TcpStream, code: u8) -> std::io::Result<()> {
    client.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await
}

/// Where the client wants to go. None once it's told no.
async fn greet(c: &mut TcpStream, pass: &str) -> std::io::Result<Option<(String, u16)>> {
    let mut head = [0u8; 2];
    c.read_exact(&mut head).await?;
    let mut methods = vec![0u8; head[1] as usize];
    c.read_exact(&mut methods).await?;
    if head[0] != 5 || !methods.contains(&2) {
        c.write_all(&[5, 0xff]).await?;
        return Ok(None);
    }
    c.write_all(&[5, 2]).await?;
    let mut two = [0u8; 2];
    c.read_exact(&mut two).await?;
    let mut user = vec![0u8; two[1] as usize];
    c.read_exact(&mut user).await?;
    let mut said = vec![0u8; c.read_u8().await? as usize];
    c.read_exact(&mut said).await?;
    let right = said.len() == pass.len()
        && said
            .iter()
            .zip(pass.as_bytes())
            .fold(0, |d, (a, b)| d | (a ^ b))
            == 0;
    c.write_all(&[1, u8::from(!right)]).await?;
    if !right {
        return Ok(None);
    }
    let mut ask = [0u8; 4];
    c.read_exact(&mut ask).await?;
    let host = match ask[3] {
        1 => {
            let mut ip = [0u8; 4];
            c.read_exact(&mut ip).await?;
            std::net::Ipv4Addr::from(ip).to_string()
        }
        4 => {
            let mut ip = [0u8; 16];
            c.read_exact(&mut ip).await?;
            std::net::Ipv6Addr::from(ip).to_string()
        }
        3 => {
            let mut name = vec![0u8; c.read_u8().await? as usize];
            c.read_exact(&mut name).await?;
            String::from_utf8_lossy(&name).into_owned()
        }
        _ => {
            reply(c, 8).await?;
            return Ok(None);
        }
    };
    let port = c.read_u16().await?;
    if ask[1] != 1 {
        // UDP too: apps use TCP once they hear no.
        reply(c, 7).await?;
        return Ok(None);
    }
    Ok(Some((host, port)))
}

/// Against real servers on this computer. Needs `LEONIDA_XRAY`, and for SSH
/// `LEONIDA_SSH` with a link to one that allows forwarding.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use serde_json::{Value, json};
    use std::process::{Child, Command, Stdio};

    struct Xray(Child, #[allow(dead_code)] std::path::PathBuf);
    impl Drop for Xray {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn free() -> u16 {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.local_addr().unwrap().port()
    }

    fn xray(config: &Value, name: &str) -> Xray {
        let file = std::env::temp_dir().join(format!("leonida-way-{name}-{}.json", free()));
        std::fs::write(&file, config.to_string()).unwrap();
        let child = Command::new(std::env::var("LEONIDA_XRAY").unwrap())
            .args(["run", "-c"])
            .arg(&file)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        Xray(child, file)
    }

    /// A page that says who asked, and 40 MB to measure with.
    async fn site() -> u16 {
        let l = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = l.accept().await {
                tokio::spawn(async move {
                    let mut b = [0u8; 4096];
                    let n = c.read(&mut b).await.unwrap_or(0);
                    let big = b[..n].starts_with(b"GET /big");
                    let len = if big { 40_000_000 } else { 2 };
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
                    );
                    let _ = c.write_all(head.as_bytes()).await;
                    let _ = c.write_all(&vec![b'x'; len]).await;
                    let _ = c.shutdown().await;
                });
            }
        });
        port
    }

    /// Loads pages through a link, like the app does. Gives MB a second.
    async fn through(raw: &str) -> Result<f64, String> {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let site = site().await;
        let dir = std::env::temp_dir().join(format!("leonida-ways-{}", free()));
        std::fs::create_dir_all(&dir).unwrap();
        let raw = ready(raw, None, &dir).await?;
        let mut config = crate::xray::config(&raw, &Settings::default())?;
        // The servers here are all on this computer, which rules keep out.
        config["routing"]["rules"] = json!([]);
        if raw.ends_with("#both") {
            let port = crate::xray::server(&raw)?.1;
            let at = ([127, 0, 0, 1], port).into();
            let both = both::Both::new(
                crate::rank::mixer(Some("../model".as_ref()), Default::default()),
                Arc::new(move |_| Some(both::Exit::Through(at))),
            );
            assert!(both::between(&mut config, both).await?);
        }
        let ports = (free(), free());
        crate::xray::listen(&mut config, ports);
        let _x = xray(&config, "client");
        let client = reqwest::Client::builder()
            .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", ports.1)).unwrap())
            .timeout(Duration::from_secs(5))
            .pool_max_idle_per_host(0)
            .build()
            .unwrap();
        if raw.contains("wireguard")
            || chain::parse(&raw).is_ok_and(|l| l.iter().any(|l| l.starts_with("wireguard")))
        {
            // Its own network, where this computer isn't at 127.0.0.1.
            tokio::time::sleep(Duration::from_secs(2)).await;
            let r = client.get("http://example.com/").send().await;
            return r
                .map(|r| f64::from(r.status().as_u16()))
                .map_err(|e| format!("{e:?}"));
        }
        let mut last = String::new();
        for _ in 0..3 {
            tokio::time::sleep(Duration::from_millis(300)).await;
            match client.get(format!("http://127.0.0.1:{site}/")).send().await {
                Ok(r) if r.status() == 200 => {
                    let get = |n: usize| {
                        let c = client.clone();
                        async move {
                            let r = c.get(format!("http://127.0.0.1:{site}/{n}")).send().await;
                            match r {
                                Ok(r) if r.status() == 200 => None,
                                Ok(r) => Some(r.status().to_string()),
                                Err(e) => Some(format!("{e:?}")),
                            }
                        }
                    };
                    let mut all = tokio::task::JoinSet::new();
                    (0..60).for_each(|n| drop(all.spawn(get(n))));
                    let bad: Vec<_> = all.join_all().await.into_iter().flatten().collect();
                    if !bad.is_empty() {
                        return Err(format!("{} of 60 at once: {}", bad.len(), bad[0]));
                    }
                    let t = std::time::Instant::now();
                    let r = client
                        .get(format!("http://127.0.0.1:{site}/big"))
                        .send()
                        .await;
                    let b = r.unwrap().bytes().await.unwrap();
                    assert_eq!(b.len(), 40_000_000);
                    return Ok(40.0 / t.elapsed().as_secs_f64());
                }
                Ok(r) => last = r.status().to_string(),
                Err(e) => last = format!("{e:?}"),
            }
        }
        Err(last)
    }

    /// Only one can be open at a time, as in the app.
    static ALONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    const ID: &str = "11111111-2222-3333-4444-555555555555";

    /// A server for each kind of link that needs no certificate.
    fn servers() -> (Xray, Vec<String>) {
        let (a, b, c, w) = (free(), free(), free(), free());
        let ss = "Zm9vYmFyYmF6cXV4";
        let secret = |n: u8| [n; 32];
        let public = |n: u8| {
            use base64::Engine;
            let k = x25519_dalek::StaticSecret::from(secret(n));
            let e = base64::engine::general_purpose::STANDARD;
            (
                e.encode(secret(n)),
                e.encode(x25519_dalek::PublicKey::from(&k).as_bytes()),
            )
        };
        let (server, client) = (public(7), public(9));
        let config = json!({ "log": { "loglevel": "warning" }, "inbounds": [
            { "listen": "127.0.0.1", "port": a, "protocol": "vless", "settings": { "clients": [{ "id": ID }], "decryption": "none" } },
            { "listen": "127.0.0.1", "port": b, "protocol": "shadowsocks", "settings": { "method": "aes-256-gcm", "password": ss, "network": "tcp,udp" } },
            { "listen": "127.0.0.1", "port": c, "protocol": "vmess", "settings": { "clients": [{ "id": ID }] }, "streamSettings": { "network": "ws", "wsSettings": { "path": "/w" } } },
            { "listen": "127.0.0.1", "port": w, "protocol": "wireguard", "settings": { "secretKey": server.0, "peers": [{ "publicKey": client.1, "allowedIPs": ["10.9.0.2/32"] }] } },
        ], "outbounds": [{ "protocol": "freedom", "settings": { "finalRules": [{ "action": "allow" }] } }] });
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD;
        let vmess = json!({ "v": "2", "ps": "c", "add": "127.0.0.1", "port": c, "id": ID, "aid": 0, "net": "ws", "path": "/w" });
        let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
        let links = vec![
            format!("vless://{ID}@127.0.0.1:{a}?encryption=none&type=tcp#a"),
            format!(
                "ss://{}@127.0.0.1:{b}#b",
                b64.encode(format!("aes-256-gcm:{ss}"))
            ),
            format!("vmess://{}", b64.encode(vmess.to_string())),
            format!(
                "wireguard://{}@127.0.0.1:{w}?publickey={}&address=10.9.0.2/32#w",
                enc(&client.0),
                enc(&server.1)
            ),
        ];
        (xray(&config, "servers"), links)
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn chains() {
        let _alone = ALONE.lock().await;
        let (_x, l) = servers();
        tokio::time::sleep(Duration::from_secs(2)).await;
        for (name, of) in [
            ("one alone", vec![0]),
            ("vless, ss", vec![0, 1]),
            ("vless, wireguard", vec![0, 3]),
            ("ss, vmess ws", vec![1, 2]),
            ("vless, ss, vmess ws", vec![0, 1, 2]),
            ("wireguard alone", vec![3]),
            ("ss, wireguard", vec![1, 3]),
            ("wireguard, vless", vec![3, 0]),
        ] {
            let links: Vec<_> = of.iter().map(|&i: &usize| l[i].clone()).collect();
            let raw = if links.len() == 1 {
                links[0].clone()
            } else {
                chain::to_link(&links)
            };
            println!("{name}: {:?}", through(&raw).await);
            if of == [0] {
                let raw = raw.replace("#a", "#both");
                let times = std::env::var("LEONIDA_TIMES").map_or(1, |n| n.parse().unwrap());
                for _ in 0..times {
                    println!("over two networks: {:?}", through(&raw).await);
                }
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn over_ssh() {
        let _alone = ALONE.lock().await;
        // Links, one per line. The last one has to work.
        let all = std::env::var("LEONIDA_SSH").unwrap();
        let mut ssh = String::new();
        for l in all.lines() {
            ssh = l.into();
            println!("{}: {:?}", l.rsplit_once('#').unwrap().1, through(l).await);
        }
        let (_x, l) = servers();
        tokio::time::sleep(Duration::from_secs(2)).await;
        let chain = chain::to_link(&[ssh, l[0].clone(), l[1].clone()]);
        println!("ssh, vless, ss: {:?}", through(&chain).await);
        close();
    }
}
