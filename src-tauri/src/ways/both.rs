//! Wi-Fi and mobile data together: each connection to the server goes over
//! one of the two, so many at once get the speed of both. The server is where
//! they come together, so sites still see one address.
//!
//! The usual way takes turns. The smart one learns how fast each network is
//! and how long it takes, and sends a connection where it should be done
//! first.

use super::{Opening, Stream, Way};
use serde_json::{Value, json};
use std::collections::HashMap;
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

/// What a connection is taken to carry, in bytes. More than most do, as the
/// large ones are what one waits for.
const USUAL: f64 = 250_000.0;
/// Seconds of traffic that a speed is taken from.
const WINDOW: f64 = 0.25;
/// Seconds after which a connection nothing moves on doesn't count as busy.
const IDLE: f64 = 0.6;

struct Road {
    /// Bytes a second it can do, as far as seen.
    speed: f64,
    /// Seconds to connect.
    delay: f64,
    /// Failures not made up for yet, and when the last one was.
    failed: (f64, f64),
    moved: f64,
    since: f64,
}

struct Flow {
    road: usize,
    last: f64,
}

/// Decides which network a connection takes. Times are seconds.
pub struct Picker {
    smart: bool,
    roads: [Road; 2],
    flows: HashMap<u64, Flow>,
    next: u64,
    /// Who had the last one, when they take turns.
    turn: usize,
}

impl Picker {
    pub fn new(smart: bool) -> Self {
        let road = |delay| Road {
            speed: 2_000_000.0,
            delay,
            failed: (0.0, 0.0),
            moved: 0.0,
            since: 0.0,
        };
        Picker {
            smart,
            // Mobile data usually takes a little longer.
            roads: [road(0.08), road(0.1)],
            flows: HashMap::new(),
            next: 0,
            turn: 1,
        }
    }

    fn busy(&self, road: usize, now: f64) -> usize {
        let on = |f: &&Flow| f.road == road && now - f.last < IDLE;
        self.flows.values().filter(on).count()
    }

    /// Seconds a usual connection would take there from now.
    fn takes(&self, road: usize, now: f64) -> f64 {
        let r = &self.roads[road];
        let ahead = self.busy(road, now) as f64;
        let failed = r.failed.0 * 0.5f64.powf((now - r.failed.1) / 10.0);
        // Connecting, asking, and the first answers that come slowly.
        r.delay * 6.0 + USUAL * (ahead + 1.0) / r.speed + failed * 2.0
    }

    pub fn pick(&mut self, now: f64) -> usize {
        if !self.smart {
            self.turn = 1 - self.turn;
            return self.turn;
        }
        usize::from(self.takes(1, now) < self.takes(0, now))
    }

    /// A connection starts there. Gives its number.
    pub fn start(&mut self, road: usize, now: f64) -> u64 {
        self.next += 1;
        self.flows.insert(self.next, Flow { road, last: now });
        self.next
    }

    pub fn connected(&mut self, road: usize, took: f64) {
        let r = &mut self.roads[road];
        r.delay += (took - r.delay) * 0.3;
        r.failed.0 = 0.0;
    }

    pub fn failed(&mut self, road: usize, now: f64) {
        let r = &mut self.roads[road];
        r.failed = ((r.failed.0 + 1.0).min(8.0), now);
    }

    pub fn moved(&mut self, flow: u64, bytes: usize, now: f64) {
        let Some(f) = self.flows.get_mut(&flow) else {
            return;
        };
        f.last = now;
        let road = f.road;
        let r = &mut self.roads[road];
        let past = now - r.since;
        if past < WINDOW {
            r.moved += bytes as f64;
            return;
        }
        let speed = r.moved / past;
        // After a pause it says nothing about the network.
        if past < WINDOW * 2.0 {
            if speed > r.speed {
                r.speed = speed;
            } else if self.busy(road, now) > 1 {
                // Several wanted more and didn't get it.
                let r = &mut self.roads[road];
                r.speed = (r.speed + (speed - r.speed) * 0.3).max(20_000.0);
            }
        }
        let r = &mut self.roads[road];
        r.moved = bytes as f64;
        r.since = now;
    }

    pub fn end(&mut self, flow: u64) {
        self.flows.remove(&flow);
    }
}

/// Where a connection leaves from.
type Leave = Arc<dyn Fn(usize) -> Option<Exit> + Send + Sync>;

/// A network: Android's handle of it, or in tests another way there.
#[derive(Clone, Copy)]
pub enum Exit {
    #[cfg(target_os = "android")]
    Network(u64),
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
    pub fn new(smart: bool, leave: Leave) -> Self {
        let mut picker = Picker::new(smart);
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
pub async fn join(config: &mut Value, smart: bool) -> Result<(), String> {
    use std::sync::atomic::Ordering::SeqCst;
    let leave = |road: usize| {
        let handle = NETWORKS[road].load(SeqCst);
        (handle != 0).then_some(Exit::Network(handle))
    };
    let on = between(config, Both::new(smart, Arc::new(leave))).await?;
    ON.store(on, SeqCst);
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
            // The server's address, which was looked up before.
            let ip: std::net::IpAddr = host.parse().map_err(|_| "Not an address")?;
            self.connect((ip, port).into())
                .await
                .map_err(|e| e.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    /// xorshift, so every run is the same.
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
        /// Between the two, as likely to be 1 to 2 as 10 to 20.
        fn between(&mut self, a: f64, b: f64) -> f64 {
            a * (b / a).powf(self.roll())
        }
    }

    #[derive(Clone)]
    struct Net {
        speed: f64,
        delay: f64,
        /// When it stops working for a while, and for how long.
        gap: (f64, f64),
    }

    struct Load {
        page: usize,
        at: f64,
        size: f64,
    }

    /// Someone opening pages, with a download now and then, for a minute.
    fn day(d: &mut Dice) -> Vec<Load> {
        let (mut all, mut at, mut page) = (Vec::new(), 0.5, 0);
        while at < 60.0 {
            if d.roll() < 0.15 {
                for _ in 0..4 {
                    all.push(Load {
                        page,
                        at,
                        size: d.between(1e6, 6e6),
                    });
                }
            } else {
                for _ in 0..(d.between(4.0, 30.0) as usize) {
                    let late = d.roll() * 0.4;
                    all.push(Load {
                        page,
                        at: at + late,
                        size: d.between(3e3, 8e5),
                    });
                }
            }
            page += 1;
            at += d.between(1.0, 8.0);
        }
        all.sort_by(|a, b| a.at.total_cmp(&b.at));
        all
    }

    /// Seconds each page takes. `how`: Wi-Fi only, taking turns, or smart.
    fn live(nets: &[Net; 2], loads: &[Load], how: usize) -> Vec<f64> {
        struct Going {
            load: usize,
            road: usize,
            flow: u64,
            from: f64,
            left: f64,
            window: f64,
        }
        const STEP: f64 = 0.01;
        let mut p = Picker::new(how == 2);
        let pages = loads.iter().map(|l| l.page).max().unwrap() + 1;
        let mut begin = vec![f64::MAX; pages];
        let mut done = vec![0f64; pages];
        for l in loads {
            begin[l.page] = begin[l.page].min(l.at);
        }
        let (mut next, mut going, mut now) = (0, Vec::<Going>::new(), 0.0);
        while (next < loads.len() || !going.is_empty()) && now < 400.0 {
            now += STEP;
            let works = |r: usize, t: f64| t < nets[r].gap.0 || t > nets[r].gap.0 + nets[r].gap.1;
            while next < loads.len() && loads[next].at <= now {
                let mut road = if how == 0 { 0 } else { p.pick(now) };
                let mut from = now;
                if !works(road, now) {
                    // What `connect` does about it.
                    let late = p.roads[road].delay * 2.0 + 0.15;
                    let other = how > 0 && works(1 - road, now);
                    if other {
                        p.failed(road, now);
                        road = 1 - road;
                        from += if how == 2 { late.min(3.0) } else { 8.0 };
                    } else {
                        from = nets[road].gap.0 + nets[road].gap.1;
                    }
                }
                let flow = p.start(road, now);
                p.connected(road, nets[road].delay);
                // Connecting, TLS and asking.
                from += nets[road].delay * 3.0;
                going.push(Going {
                    load: next,
                    road,
                    flow,
                    from,
                    left: loads[next].size,
                    window: 15e3,
                });
                next += 1;
            }
            for (r, net) in nets.iter().enumerate() {
                if !works(r, now) {
                    continue;
                }
                // What each may have on its way, then the network's own limit.
                let wants = |g: &Going| g.window / net.delay;
                let on: Vec<usize> = (0..going.len())
                    .filter(|&i| going[i].road == r && going[i].from <= now)
                    .collect();
                let mut order = on.clone();
                order.sort_by(|&a, &b| wants(&going[a]).total_cmp(&wants(&going[b])));
                let mut left = net.speed;
                for (n, &i) in order.iter().enumerate() {
                    let rate = wants(&going[i]).min(left / (order.len() - n) as f64);
                    left -= rate;
                    let got = (rate * STEP).min(going[i].left);
                    going[i].left -= got;
                    going[i].window += got;
                    p.moved(going[i].flow, got as usize, now);
                }
            }
            going.retain(|g| {
                if g.left > 0.5 {
                    return true;
                }
                p.end(g.flow);
                let page = loads[g.load].page;
                done[page] = done[page].max(now);
                false
            });
        }
        (0..pages)
            .map(|i| {
                if done[i] == 0.0 {
                    400.0
                } else {
                    done[i] - begin[i]
                }
            })
            .collect()
    }

    /// Networks as they come: both fine, one much slower, or one that stops.
    #[test]
    fn smart_beats_taking_turns() {
        const KINDS: [&str; 4] = ["alike", "Wi-Fi slow", "mobile slow", "one stops"];
        const COUNT: usize = 60;
        let one = |kind: usize| {
            let mut d = Dice(20_261_230 + kind as u64 * 7919);
            let (mut total, mut wins) = ([0f64; 3], [0; 2]);
            for n in 0..COUNT {
                let fast = d.between(2e6, 1.2e7);
                let slow = d.between(1.5e5, 1e6);
                let near = |d: &mut Dice| d.between(0.03, 0.12);
                let far = |d: &mut Dice| d.between(0.1, 0.4);
                let mut nets = match kind {
                    1 => [(slow, far(&mut d)), (fast, near(&mut d))],
                    2 => [(fast, near(&mut d)), (slow, far(&mut d))],
                    _ => [
                        (fast, near(&mut d)),
                        (d.between(0.5, 2.0) * fast, near(&mut d)),
                    ],
                }
                .map(|(speed, delay)| Net {
                    speed,
                    delay,
                    gap: (1e9, 0.0),
                });
                if kind == 3 {
                    nets[n % 2].gap = (d.between(5.0, 40.0), d.between(5.0, 15.0));
                }
                let loads = day(&mut d);
                let mean = |v: Vec<f64>| v.iter().sum::<f64>() / v.len() as f64;
                let r = [0, 1, 2].map(|how| mean(live(&nets, &loads, how)));
                for (t, r) in total.iter_mut().zip(r) {
                    *t += r / COUNT as f64;
                }
                wins[0] += usize::from(r[2] < r[1]);
                wins[1] += usize::from(r[2] < r[0]);
            }
            (total, wins)
        };
        let all: Vec<_> = std::thread::scope(|s| {
            let each: Vec<_> = (0..4).map(|k| s.spawn(move || one(k))).collect();
            each.into_iter().map(|t| t.join().unwrap()).collect()
        });
        for (k, (t, w)) in KINDS.iter().zip(&all) {
            println!(
                "{k}: Wi-Fi only {:.2} s, taking turns {:.2} s, smart {:.2} s, which won {} and {} of {COUNT}",
                t[0], t[1], t[2], w[1], w[0]
            );
        }
        // Level with taking turns when both are alike, far better otherwise.
        assert!(all[0].0[2] < all[0].0[1] * 1.05 && all[0].0[2] < all[0].0[0]);
        for (t, _) in &all[1..] {
            assert!(t[2] < t[1] * 0.8);
        }
    }

    /// The real thing on this computer, over two ways of 4 and 1 MB/s.
    #[tokio::test(flavor = "multi_thread")]
    async fn two_at_once() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;
        const SIZE: usize = 100_000;
        async fn way(speed: f64) -> SocketAddr {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let at = l.local_addr().unwrap();
            let free = Arc::new(tokio::sync::Mutex::new(()));
            tokio::spawn(async move {
                while let Ok((mut c, _)) = l.accept().await {
                    let free = free.clone();
                    tokio::spawn(async move {
                        for _ in 0..SIZE / 10_000 {
                            let _turn = free.lock().await;
                            tokio::time::sleep(Duration::from_secs_f64(10_000.0 / speed)).await;
                            if c.write_all(&[1; 10_000]).await.is_err() {
                                return;
                            }
                        }
                    });
                }
            });
            at
        }
        let ways = [way(4e6).await, way(1e6).await];
        let time = async |smart: bool, only: Option<usize>| {
            let leave: Leave =
                Arc::new(move |r| (only.is_none_or(|o| o == r)).then_some(Exit::Through(ways[r])));
            let both = Arc::new(Both::new(smart, leave));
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
        println!("fast one only {:.2} s", time(false, Some(0)).await);
        println!("taking turns {:.2} s", time(false, None).await);
        println!("smart {:.2} s", time(true, None).await);
    }
}
