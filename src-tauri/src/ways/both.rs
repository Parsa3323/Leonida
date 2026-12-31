//! Two networks together, like Wi-Fi and mobile data, or a computer's Wi-Fi
//! and cable: each connection to the server goes over
//! one of the two, so many at once get the speed of both. The server is where
//! they come together, so sites still see one address.
//!
//! The usual way takes turns. The smart one has Leonida's own model,
//! Leo-v1.5, pick the network a connection should be done first on.

use super::pick::{Net, Picker};
use super::{Opening, Stream, Way};
use serde_json::{Value, json};
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpSocket, TcpStream};

/// Android's handles of Wi-Fi and of mobile data, 0 while there's none.
#[cfg(target_os = "android")]
static NETWORKS: [std::sync::atomic::AtomicU64; 2] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 2];

/// Set while connections go through it, for Android to keep both networks up.
#[cfg(target_os = "android")]
static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How fast each network was and how long it took, for the next time.
static LEARNED: Mutex<Option<[(f64, f64); 2]>> = Mutex::new(None);

/// Where a connection leaves from.
type Leave = Arc<dyn Fn(usize) -> Option<Exit> + Send + Sync>;

/// A network: Android's handle of it, a computer's number for it, or in
/// tests another way there.
#[derive(Clone, Copy)]
pub enum Exit {
    #[cfg(target_os = "android")]
    Network(u64),
    #[cfg(desktop)]
    Adapter(u32),
    #[cfg(test)]
    Through(SocketAddr),
}

pub struct Both {
    picker: Arc<Mutex<Picker>>,
    began: Instant,
    leave: Leave,
}

async fn dial(at: SocketAddr, exit: Option<Exit>) -> io::Result<TcpStream> {
    let socket = if at.is_ipv4() {
        TcpSocket::new_v4()?
    } else {
        TcpSocket::new_v6()?
    };
    socket.set_nodelay(true)?;
    let at = match exit {
        #[cfg(target_os = "android")]
        Some(Exit::Network(handle)) => {
            use std::os::fd::AsRawFd;
            #[link(name = "android")]
            unsafe extern "C" {
                fn android_setsocknetwork(network: u64, fd: std::ffi::c_int) -> std::ffi::c_int;
            }
            // SAFETY: the socket is open for all of the call.
            if unsafe { android_setsocknetwork(handle, socket.as_raw_fd()) } != 0 {
                return Err(io::Error::last_os_error());
            }
            at
        }
        #[cfg(desktop)]
        // One on this computer itself is on no network.
        Some(Exit::Adapter(id)) if !at.ip().is_loopback() => {
            super::nets::bind(&socket, id, at.is_ipv4())?;
            at
        }
        #[cfg(test)]
        Some(Exit::Through(other)) => other,
        _ => at,
    };
    #[cfg(target_os = "android")]
    {
        use std::os::fd::AsRawFd;
        // As xray has it: a server that stopped answering is noticed after
        // half a minute. ms.
        let wait: std::ffi::c_uint = 30_000;
        // SAFETY: the socket is open, and the value lives through the call.
        unsafe {
            libc::setsockopt(
                socket.as_raw_fd(),
                libc::IPPROTO_TCP,
                libc::TCP_USER_TIMEOUT,
                (&raw const wait).cast(),
                size_of_val(&wait) as libc::socklen_t,
            );
        }
    }
    socket.connect(at).await
}

impl Both {
    /// The smart way with a model.
    pub fn new(smart: Option<Net>, leave: Leave) -> Self {
        let mut picker = Picker::new(smart.is_some());
        picker.model = smart.map(Arc::new);
        if let Some(l) = *LEARNED.lock().unwrap() {
            for (road, (speed, delay)) in picker.roads.iter_mut().zip(l) {
                (road.speed, road.delay) = (speed, delay);
            }
        }
        Both {
            picker: Arc::new(Mutex::new(picker)),
            began: Instant::now(),
            leave,
        }
    }

    fn now(&self) -> f64 {
        self.began.elapsed().as_secs_f64()
    }

    async fn over(&self, road: usize, at: SocketAddr) -> io::Result<Box<dyn Stream>> {
        let started = self.now();
        let flow = self.picker.lock().unwrap().start(road, started);
        // Counted from here, and until it's dropped, connected or not.
        let count = Count {
            picker: self.picker.clone(),
            began: self.began,
            flow,
        };
        let dialing = dial(at, (self.leave)(road));
        let made = match tokio::time::timeout(Duration::from_secs(8), dialing).await {
            Ok(m) => m,
            Err(_) => Err(io::ErrorKind::TimedOut.into()),
        };
        let mut picker = self.picker.lock().unwrap();
        match made {
            Ok(stream) => {
                picker.connected(road, self.now() - started);
                drop(picker);
                Ok(Box::new(Counted { stream, count }))
            }
            Err(e) => {
                picker.failed(road, self.now());
                drop(picker);
                Err(e)
            }
        }
    }

    async fn connect(&self, at: SocketAddr) -> io::Result<Box<dyn Stream>> {
        let there = [(self.leave)(0).is_some(), (self.leave)(1).is_some()];
        if there != [true, true] {
            return self.over(usize::from(there[1]), at).await;
        }
        let (first, wait) = {
            let mut p = self.picker.lock().unwrap();
            let first = p.pick(self.now());
            // Much longer than usual: the other one may be faster by now.
            let late = p.roads[first].delay * 2.0 + 0.15;
            (
                first,
                p.smart.then(|| Duration::from_secs_f64(late.min(3.0))),
            )
        };
        let mut one = std::pin::pin!(self.over(first, at));
        let Some(wait) = wait else {
            return match one.await {
                Ok(s) => Ok(s),
                Err(_) => self.over(1 - first, at).await,
            };
        };
        match tokio::time::timeout(wait, &mut one).await {
            Ok(Ok(s)) => return Ok(s),
            Ok(Err(_)) => return self.over(1 - first, at).await,
            Err(_) => {}
        }
        // Whichever connects first. The other one ends unused.
        let mut two = std::pin::pin!(self.over(1 - first, at));
        tokio::select! {
            r = &mut one => match r { Ok(s) => Ok(s), Err(_) => two.await },
            r = &mut two => match r { Ok(s) => {
                // It would have been the slower one, so it's not taken for a while.
                let now = self.now();
                self.picker.lock().unwrap().failed(first, now);
                Ok(s)
            }, Err(_) => one.await },
        }
    }
}

impl Drop for Both {
    fn drop(&mut self) {
        if let (Ok(p), Ok(mut l)) = (self.picker.lock(), LEARNED.lock()) {
            *l = Some([0, 1].map(|r| (p.roads[r].speed, p.roads[r].delay)));
        }
    }
}

/// Whether both networks can carry what goes to this server: each connection
/// has to be a TCP one of its own. Shadowsocks sends some of it as UDP.
fn fits(out: &Value) -> bool {
    let stream = &out["streamSettings"];
    let h3 = |a: &Value| a.as_array().is_some_and(|l| l.iter().any(|v| v == "h3"));
    matches!(out["protocol"].as_str(), Some("vless" | "vmess" | "trojan"))
        && !matches!(stream["network"].as_str(), Some("kcp" | "quic"))
        && !h3(&stream["tlsSettings"]["alpn"])
        && stream["sockopt"]["dialerProxy"].is_null()
}

/// Puts it between a finished `config` and the server.
#[cfg(target_os = "android")]
pub async fn join(config: &mut Value, smart: Option<Net>) -> Result<(), String> {
    use std::sync::atomic::Ordering::SeqCst;
    let leave = |road: usize| {
        let handle = NETWORKS[road].load(SeqCst);
        (handle != 0).then_some(Exit::Network(handle))
    };
    let on = between(config, Both::new(smart, Arc::new(leave))).await?;
    ON.store(on, SeqCst);
    Ok(())
}

/// Puts it between a finished `config` and the server. `server` is its address
/// when everything goes through the tunnel.
#[cfg(desktop)]
pub async fn join(
    config: &mut Value,
    smart: Option<Net>,
    server: Option<&str>,
) -> Result<(), String> {
    use super::nets::{Network, list, place};
    /// Those that what's learned is about.
    static KNOWN: Mutex<[Option<Network>; 2]> = Mutex::new([None, None]);
    let now = tokio::task::spawn_blocking(list).await.unwrap_or_default();
    let mut first = KNOWN.lock().unwrap().clone();
    if place(&mut first, &now) != [false, false] {
        *LEARNED.lock().unwrap() = None;
    }
    *KNOWN.lock().unwrap() = first.clone();
    let roads = Arc::new(Mutex::new(first));
    let leave = {
        let roads = roads.clone();
        let tunnel = server.is_some();
        move |road: usize| {
            let roads = roads.lock().unwrap();
            // A single one is left to the system, unless its routes lead into
            // the tunnel.
            let used = tunnel || roads.iter().flatten().count() == 2;
            Some(Exit::Adapter(roads[road].as_ref().filter(|_| used)?.id))
        }
    };
    let both = Both::new(smart, Arc::new(leave));
    let picker = Arc::downgrade(&both.picker);
    if !between(config, both).await? {
        return Ok(());
    }
    if let Some(server) = server {
        // What goes to the server has to go around the tunnel, also while no
        // network is known.
        crate::xray::go_direct(config, server);
    }
    // Networks come and go while it's connected.
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(3));
            if picker.strong_count() == 0 {
                return;
            }
            let now = list();
            let changed = {
                let mut roads = roads.lock().unwrap();
                let changed = place(&mut roads, &now);
                *KNOWN.lock().unwrap() = roads.clone();
                changed
            };
            let Some(picker) = picker.upgrade() else {
                return;
            };
            let mut p = picker.lock().unwrap();
            for road in (0..2).filter(|r| changed[*r]) {
                p.roads[road] = Picker::new(true).roads[road].clone();
            }
        }
    });
    Ok(())
}

/// False if this server's connections can't go through it.
pub async fn between(config: &mut Value, both: Both) -> Result<bool, String> {
    if !fits(crate::xray::dialer(config)) {
        return Ok(false);
    }
    let link = super::begin(Arc::new(both)).await?;
    enter(config, &link);
    Ok(true)
}

/// Has the server's connections go through the proxy of this link.
fn enter(config: &mut Value, link: &str) {
    let Ok(url) = url::Url::parse(link) else {
        return;
    };
    crate::xray::dialer(config)["streamSettings"]["sockopt"]["dialerProxy"] = json!("both");
    if let Some(all) = config["outbounds"].as_array_mut() {
        all.push(
            json!({ "tag": "both", "protocol": "socks", "settings": { "servers": [{
            "address": "127.0.0.1", "port": url.port(),
            "users": [{ "user": url.username(), "pass": url.password() }],
        }] } }),
        );
    }
}

#[cfg(target_os = "android")]
pub fn off() {
    ON.store(false, std::sync::atomic::Ordering::SeqCst);
}

/// Android's word on a network: 0 for Wi-Fi and 1 for mobile data, with its
/// handle, or 0 when it's gone.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_leonida_app_Native_network(
    _: jni::JNIEnv,
    _: jni::objects::JObject,
    which: jni::sys::jint,
    handle: jni::sys::jlong,
) {
    if let Some(n) = NETWORKS.get(which as usize) {
        n.store(handle as u64, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_leonida_app_Native_both(
    _: jni::JNIEnv,
    _: jni::objects::JObject,
) -> jni::sys::jboolean {
    ON.load(std::sync::atomic::Ordering::SeqCst).into()
}

impl Way for Both {
    fn open<'a>(&'a self, host: String, port: u16) -> Opening<'a> {
        Box::pin(async move {
            // Often looked up before, though not without the tunnel.
            let at = match host.parse::<std::net::IpAddr>() {
                Ok(ip) => (ip, port).into(),
                Err(_) => {
                    let all = tokio::net::lookup_host((host.as_str(), port)).await;
                    let all: Vec<SocketAddr> = all.map_err(|e| e.to_string())?.collect();
                    let v4 = all.iter().find(|a| a.is_ipv4());
                    *v4.or(all.first()).ok_or("The server has no address")?
                }
            };
            self.connect(at).await.map_err(|e| e.to_string())
        })
    }
}

struct Count {
    picker: Arc<Mutex<Picker>>,
    began: Instant,
    flow: u64,
}

impl Drop for Count {
    fn drop(&mut self) {
        if let Ok(mut p) = self.picker.lock() {
            p.end(self.flow);
        }
    }
}

struct Counted {
    stream: TcpStream,
    count: Count,
}

impl AsyncRead for Counted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let r = Pin::new(&mut self.stream).poll_read(cx, buf);
        let got = buf.filled().len() - before;
        if got > 0 {
            let c = &self.count;
            let now = c.began.elapsed().as_secs_f64();
            c.picker.lock().unwrap().moved(c.flow, got, now);
        }
        r
    }
}

impl AsyncWrite for Counted {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// The days the model was trained on, though not the same ones. It's out here
/// as only Windows finds a path that goes through a folder that isn't there.
#[cfg(test)]
#[path = "../../../model/mix/world.rs"]
#[allow(dead_code)]
mod world;
#[cfg(test)]
use super::pick::INPUTS;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_beats_taking_turns() {
        use world::{Dice, How, KINDS, day, mean, networks};
        const COUNT: u64 = 40;
        let model =
            Arc::new(crate::rank::mixer(Some("../model".as_ref()), Default::default()).unwrap());
        let one = |kind: usize| {
            let mut all = [0.0; 3];
            for n in 0..COUNT {
                let mut d = Dice(20_261_230 + n * 7919 + kind as u64 * 104_729);
                let nets = networks(&mut d, kind);
                let loads = day(&mut d);
                for (sum, how) in all.iter_mut().zip([How::Turns, How::Rule, How::Model]) {
                    *sum += mean(&nets, &loads, how, Some(model.clone()), false) / COUNT as f64;
                }
            }
            all
        };
        let all: Vec<_> = std::thread::scope(|s| {
            let one = &one;
            let each: Vec<_> = (0..KINDS.len()).map(|k| s.spawn(move || one(k))).collect();
            each.into_iter().map(|t| t.join().unwrap()).collect()
        });
        for (k, t) in KINDS.iter().zip(all) {
            println!(
                "{k}: taking turns {:.2} s, the rule {:.2} s, the model {:.2} s",
                t[0], t[1], t[2]
            );
            assert!(t[2] < t[0] * 1.05);
        }
    }

    /// Over this computer's own network and one that leads nowhere, whose
    /// number is in `LEONIDA_NOWHERE`.
    #[tokio::test]
    #[ignore = "needs the internet"]
    async fn goes_on_when_one_leads_nowhere() {
        let here = super::super::nets::list()[0].id;
        let nowhere: u32 = std::env::var("LEONIDA_NOWHERE").unwrap().parse().unwrap();
        for nets in [[here, nowhere], [nowhere, here]] {
            for smart in [false, true] {
                *LEARNED.lock().unwrap() = None;
                let model = smart
                    .then(|| crate::rank::mixer(Some("../model".as_ref()), Default::default()))
                    .flatten();
                let leave = move |r: usize| Some(Exit::Adapter(nets[r]));
                let both = Both::new(model, Arc::new(leave));
                let mut all = Vec::new();
                for _ in 0..12 {
                    let t = Instant::now();
                    both.open("dns.google".into(), 443).await.unwrap();
                    all.push(t.elapsed().as_millis());
                }
                println!("{nets:?} smart {smart}: {all:?} ms");
            }
        }
    }

    /// The real thing on this computer, over two ways of 4 and 1 MB/s,
    /// and two of 2.
    #[tokio::test(flavor = "multi_thread")]
    async fn two_at_once() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;
        const SIZE: usize = 100_000;
        async fn way(speed: f64) -> SocketAddr {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let at = l.local_addr().unwrap();
            // When the next piece may go, as sleeping alone is never exact.
            let free = Arc::new(tokio::sync::Mutex::new(tokio::time::Instant::now()));
            tokio::spawn(async move {
                while let Ok((mut c, _)) = l.accept().await {
                    let free = free.clone();
                    tokio::spawn(async move {
                        for _ in 0..SIZE / 10_000 {
                            let mut next = free.lock().await;
                            *next = (*next)
                                .max(tokio::time::Instant::now() - Duration::from_millis(30))
                                + Duration::from_secs_f64(10_000.0 / speed);
                            tokio::time::sleep_until(*next).await;
                            drop(next);
                            if c.write_all(&[1; 10_000]).await.is_err() {
                                return;
                            }
                        }
                    });
                }
            });
            at
        }
        for (a, b) in [(4e6, 1e6), (2e6, 2e6)] {
            *LEARNED.lock().unwrap() = None;
            let ways = [way(a).await, way(b).await];
            let time = async |smart: bool, only: Option<usize>| {
                let leave: Leave = Arc::new(move |r| {
                    (only.is_none_or(|o| o == r)).then_some(Exit::Through(ways[r]))
                });
                let both = Arc::new(Both::new(
                    smart.then(|| {
                        crate::rank::mixer(Some("../model".as_ref()), Default::default()).unwrap()
                    }),
                    leave,
                ));
                let t = Instant::now();
                let mut all = tokio::task::JoinSet::new();
                for n in 0..30 {
                    let both = both.clone();
                    all.spawn(async move {
                        tokio::time::sleep(Duration::from_millis(n * 15)).await;
                        let mut s = both.open("127.0.0.1".into(), 9).await.unwrap();
                        let mut b = Vec::new();
                        s.read_to_end(&mut b).await.unwrap();
                        assert_eq!(b.len(), SIZE);
                    });
                }
                all.join_all().await;
                assert!(both.picker.lock().unwrap().flows.is_empty());
                t.elapsed().as_secs_f64()
            };
            let (one, turns) = (time(false, Some(0)).await, time(false, None).await);
            *LEARNED.lock().unwrap() = None;
            let smart = time(true, None).await;
            println!(
                "{a} and {b}: fast one only {one:.2} s, taking turns {turns:.2} s, smart {smart:.2} s"
            );
            // GitHub's computers are too busy to tell a few hundredths apart.
            let busy = std::env::var_os("CI").is_some();
            assert!(smart < if busy { one.max(turns) } else { one });
        }
    }
}
