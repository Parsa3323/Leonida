//! Smart servers from a Leonida Panel: one entry that follows a flow its
//! owner drew. Leonida goes through the flow when the person connects,
//! measuring from this device, and ends up on one of the servers in it.

use crate::flow::{Ask, Flow, Node, Op, Pick, Ref, World, between, resolve};
use crate::profile::{Kind, Profile};
use crate::settings::Settings;
use crate::{Status, engine, xray};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Smart {
    pub flow: Flow,
    /// The servers its blocks name, by `panel_server`. A subscription on
    /// the panel is several with the same one.
    pub members: Vec<Profile>,
}

/// How long a measurement holds, so blocks that ask the same don't wait again.
const FRESH: Duration = Duration::from_secs(5);

/// One time through a flow.
pub struct Run<'a> {
    smart: &'a Smart,
    settings: Settings,
    dir: PathBuf,
    /// Bytes the person has left, or none without a limit.
    left: Option<u64>,
    /// Only the app can connect to OpenVPN servers, not a widget.
    app: Option<&'a AppHandle>,
    until: Instant,
    /// Configs that didn't work a moment ago.
    pub dead: HashSet<String>,
    pings: Mutex<HashMap<String, (Instant, Option<u32>)>>,
    works: Mutex<HashMap<String, (Instant, bool)>>,
    reach: Mutex<HashMap<i64, Option<u32>>>,
    told: Mutex<Option<String>>,
    chosen: Mutex<Option<Chosen>>,
}

pub struct Chosen {
    pub member: Profile,
    /// Set when it's connected already, as OpenVPN is by trying it.
    pub status: Option<Status>,
}

pub struct Outcome {
    pub chosen: Option<Chosen>,
    /// What a "Show a message" block said.
    pub told: Option<String>,
    /// Which of the panel's servers could be reached from here, for the panel.
    pub reach: Vec<(i64, Option<u32>)>,
    /// The configs that didn't work, so another run right after skips them.
    pub dead: HashSet<String>,
}

/// Whether a server talks over UDP, where no answer to a plain connect says
/// nothing. WireGuard is measured its own way.
pub fn over_udp(p: &Profile) -> bool {
    let raw = p.raw.to_ascii_lowercase();
    if p.kind == Kind::Openvpn {
        let words = |start: &str| {
            raw.lines()
                .map(str::trim)
                .find(|l| l.starts_with(start))
                .map(str::to_string)
        };
        let remote = words("remote ").and_then(|l| l.split_whitespace().nth(3).map(String::from));
        let proto = remote.or_else(|| words("proto ").map(|l| l[6..].trim().to_string()));
        return !proto.is_some_and(|p| p.starts_with("tcp"));
    }
    if crate::whole::is_link(&p.raw) {
        return crate::whole::over_udp(&p.raw);
    }
    p.protocol.starts_with("hysteria")
        || p.protocol == "hy2"
        || ["type=kcp", "type=mkcp", "type=quic"]
            .iter()
            .any(|t| raw.contains(t))
}

/// The hour here, with its minutes, and whether it's the weekend.
pub fn clock() -> (f32, bool) {
    let (minute, day) = here();
    (minute as f32 / 60.0, day == 0 || day == 6)
}

/// Minutes into the day here.
fn minute_now() -> u32 {
    here().0
}

/// Minutes into the day here, and the day of the week from Sunday.
fn here() -> (u32, u32) {
    #[cfg(windows)]
    {
        let mut t = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
        (
            u32::from(t.wHour) * 60 + u32::from(t.wMinute),
            u32::from(t.wDayOfWeek),
        )
    }
    #[cfg(unix)]
    {
        let mut t: libc::tm = unsafe { std::mem::zeroed() };
        unsafe {
            let now = libc::time(std::ptr::null_mut());
            libc::localtime_r(&now, &mut t);
        }
        ((t.tm_hour * 60 + t.tm_min) as u32, t.tm_wday as u32)
    }
}

/// An xray that only tries a server. It ends however the trying does.
struct Trial {
    running: Option<engine::Running>,
    log: PathBuf,
}

impl Drop for Trial {
    fn drop(&mut self) {
        let (running, log) = (self.running.take(), std::mem::take(&mut self.log));
        // Stopping it can take a moment.
        std::thread::spawn(move || {
            if let Some(r) = running {
                r.stop();
            }
            let _ = std::fs::remove_file(log);
        });
    }
}

/// Loads something small through a server, with an xray of its own that
/// nothing else uses.
async fn answers(p: &Profile, settings: &Settings, dir: &Path) -> bool {
    let mut settings = settings.clone();
    settings.share = false;
    settings.paired = None;
    let Ok(mut config) = xray::config(&p.raw, &settings) else {
        return false;
    };
    #[cfg(desktop)]
    if crate::barrier::up()
        && let Ok((host, _)) = xray::server(&p.raw)
    {
        xray::pin(&mut config, &crate::reach(&host));
    }
    // Straight through the server, whatever may go around it otherwise.
    config["routing"]["rules"] = serde_json::json!([]);
    let free = [0; 2].map(|_: u16| std::net::TcpListener::bind(("127.0.0.1", 0)).ok());
    let ports = free
        .each_ref()
        .map(|l| Some(l.as_ref()?.local_addr().ok()?.port()));
    drop(free);
    let [Some(socks), Some(http)] = ports else {
        return false;
    };
    xray::listen(&mut config, (socks, http));
    let dir = dir.to_path_buf();
    let started = tauri::async_runtime::spawn_blocking(move || {
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("try-{http}.json"));
        let log = dir.join(format!("try-{http}.log"));
        let started = std::fs::write(&file, config.to_string())
            .map_err(|e| e.to_string())
            .and_then(|()| engine::start(&file, &log, &dir));
        // It holds a key, and xray has read it by now.
        let _ = std::fs::remove_file(&file);
        Trial {
            running: started.ok(),
            log,
        }
    })
    .await;
    match started {
        Ok(trial) if trial.running.is_some() => loads(http).await,
        _ => false,
    }
}

async fn loads(port: u16) -> bool {
    let Some(client) = crate::xray::way_in(port).and_then(|p| {
        crate::trusting(reqwest::Client::builder())
            .proxy(p)
            .timeout(Duration::from_secs(4))
            .build()
            .ok()
    }) else {
        return false;
    };
    // Both have to fail: the server can block one of them. The first try can
    // also come before the server is ready for someone new.
    let until = Instant::now() + Duration::from_secs(5);
    for page in crate::PAGES.iter().cycle() {
        let answer = client.get(*page).send().await;
        if answer.is_ok_and(|r| r.status().as_u16() == 204) {
            return true;
        }
        if Instant::now() > until {
            break;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    false
}

impl<'a> Run<'a> {
    pub fn new(
        smart: &'a Smart,
        settings: Settings,
        dir: PathBuf,
        left: Option<u64>,
        app: Option<&'a AppHandle>,
        longest: Duration,
    ) -> Self {
        Run {
            smart,
            settings,
            dir,
            left,
            app,
            until: Instant::now() + longest,
            dead: HashSet::new(),
            pings: Mutex::default(),
            works: Mutex::default(),
            reach: Mutex::default(),
            told: Mutex::default(),
            chosen: Mutex::default(),
        }
    }

    pub async fn go(self) -> Outcome {
        if let Some(start) = self.smart.flow.start() {
            self.smart.flow.run(&start.id, &self).await;
        }
        Outcome {
            chosen: self.chosen.into_inner().unwrap(),
            told: self.told.into_inner().unwrap(),
            reach: self.reach.into_inner().unwrap().into_iter().collect(),
            dead: {
                let works = self.works.into_inner().unwrap();
                let members = self.smart.members.iter();
                members
                    .filter(|m| works.get(&m.id).is_some_and(|(_, works)| !works))
                    .map(|m| m.raw.clone())
                    .collect()
            },
        }
    }

    /// Out of time: what's left of the flow goes by without waiting.
    fn late(&self) -> bool {
        Instant::now() >= self.until
    }

    fn members(&self, servers: &[Ref]) -> Vec<&'a Profile> {
        let none = HashMap::new();
        servers
            .iter()
            .filter_map(|r| resolve(r, &none))
            .flat_map(|id| {
                self.smart
                    .members
                    .iter()
                    .filter(move |m| m.panel_server == Some(id))
            })
            .collect()
    }

    fn note(&self, p: &Profile, ms: Option<u32>) {
        if let Some(id) = p.panel_server {
            let mut reach = self.reach.lock().unwrap();
            // One server of a subscription that works is enough.
            let was = reach.entry(id).or_insert(ms);
            *was = was.or(ms);
        }
    }

    /// Measures all of them at once.
    async fn measure(&self, list: &[&Profile]) {
        let wait = Duration::from_secs(self.settings.ping_secs.clamp(1, 30));
        let mut set = tokio::task::JoinSet::new();
        for p in list {
            // No answer to a plain connect says nothing there, so don't wait for one.
            if over_udp(p) {
                continue;
            }
            let known = self.pings.lock().unwrap().get(&p.id).copied();
            if self.late() || known.is_some_and(|(at, _)| at.elapsed() < FRESH) {
                continue;
            }
            let p = Profile::clone(p);
            set.spawn(async move {
                let ms = crate::ping_one(&p, wait).await;
                (p, ms)
            });
        }
        while let Some(done) = set.join_next().await {
            let Ok((p, ms)) = done else { continue };
            if ms.is_none() {
                self.note(&p, None);
            }
            self.pings
                .lock()
                .unwrap()
                .insert(p.id, (Instant::now(), ms));
        }
    }

    fn ping(&self, p: &Profile) -> Option<u32> {
        self.pings.lock().unwrap().get(&p.id)?.1
    }

    async fn try_out(&self, p: &Profile) -> bool {
        if self.late() {
            return false;
        }
        let known = self.works.lock().unwrap().get(&p.id).copied();
        if let Some((_, works)) = known.filter(|(at, _)| at.elapsed() < FRESH) {
            return works;
        }
        let works = answers(p, &self.settings, &self.dir).await;
        self.note(p, works.then(|| self.ping(p).unwrap_or(1)));
        self.works
            .lock()
            .unwrap()
            .insert(p.id.clone(), (Instant::now(), works));
        works
    }

    /// Whether it answers from here. Over UDP only using it can tell.
    async fn up(&self, p: &Profile) -> bool {
        self.ping(p).is_some()
            || (over_udp(p) && (p.kind == Kind::Openvpn || self.try_out(p).await))
    }

    async fn fastest(&self, servers: &[Ref]) -> Option<u32> {
        let list = self.members(servers);
        self.measure(&list).await;
        list.iter().filter_map(|p| self.ping(p)).min()
    }
}

impl World for Run<'_> {
    async fn ask(&self, ask: &Ask) -> bool {
        match ask {
            Ask::Answers { servers, not } => {
                let list = self.members(servers);
                self.measure(&list).await;
                let mut any = false;
                for p in list {
                    any = self.up(p).await;
                    if any {
                        break;
                    }
                }
                any != *not
            }
            // No answer is as slow as it gets.
            Ask::Ping { servers, op, ms } => match (self.fastest(servers).await, op) {
                (Some(took), Op::Under) => took < *ms,
                (Some(took), Op::Over) => took > *ms,
                (None, op) => *op == Op::Over,
            },
            Ask::Time { from, to } => between(minute_now(), from, to),
            Ask::Device { device } => (device == "phone") == cfg!(mobile),
            Ask::Data { op, gb } => {
                let left = self.left.map_or(f64::INFINITY, |b| b as f64 / 1e9);
                match op {
                    Op::Under => left < *gb,
                    Op::Over => left > *gb,
                }
            }
            Ask::Unreachable { .. } | Ask::Unknown => false,
        }
    }

    async fn connect(&self, servers: &[Ref], how: Pick) -> bool {
        let mut list = self.members(servers);
        self.measure(&list).await;
        // One that didn't answer isn't tried, unless that says nothing.
        list.retain(|p| (self.ping(p).is_some() || over_udp(p)) && !self.dead.contains(&p.raw));
        match how {
            Pick::Listed => {}
            Pick::Fastest => list.sort_by_key(|p| self.ping(p).unwrap_or(u32::MAX)),
            Pick::Random => list.sort_by_cached_key(|_| {
                let mut r = [0; 4];
                let _ = getrandom::fill(&mut r);
                r
            }),
        }
        let mut list = VecDeque::from(list);
        let mut trials = tokio::task::JoinSet::new();
        let choose = |member: Profile, status| {
            *self.chosen.lock().unwrap() = Some(Chosen { member, status });
            true
        };
        loop {
            if self.late() {
                return false;
            }
            let startable = |list: &VecDeque<&Profile>, running: usize| {
                running < 3 && list.front().is_some_and(|p| p.kind != Kind::Openvpn)
            };
            if startable(&list, trials.len()) {
                if let Some(p) = list.pop_front().cloned() {
                    let (settings, dir) = (self.settings.clone(), self.dir.clone());
                    trials.spawn(async move {
                        let works = answers(&p, &settings, &dir).await;
                        (p, works)
                    });
                }
            } else if trials.is_empty() {
                let Some(p) = list.pop_front() else {
                    return false;
                };
                // Trying OpenVPN is connecting to it.
                let Some(app) = self.app else { continue };
                let connected = crate::connect_profile(p.clone(), None, None, false, app).await;
                // An error can also be about its login, which says nothing
                // about reaching it.
                if let Ok(status) = connected {
                    self.note(p, Some(self.ping(p).unwrap_or(1)));
                    return choose(p.clone(), Some(status));
                }
                continue;
            }
            // The next one starts beside one that's slow to answer, so a few
            // blocked servers don't keep anyone waiting.
            let done = if startable(&list, trials.len()) {
                let next = tokio::time::timeout(Duration::from_secs(2), trials.join_next());
                next.await.unwrap_or(None)
            } else {
                trials.join_next().await
            };
            if let Some(Ok((p, works))) = done {
                self.note(&p, works.then(|| self.ping(&p).unwrap_or(1)));
                let result = (Instant::now(), works);
                self.works.lock().unwrap().insert(p.id.clone(), result);
                if works {
                    return choose(p, None);
                }
            }
        }
    }

    async fn wait(&self, seconds: u32) {
        let left = self.until.saturating_duration_since(Instant::now());
        tokio::time::sleep(Duration::from_secs(seconds.into()).min(left)).await;
    }

    async fn tell(&self, text: &str) {
        *self.told.lock().unwrap() = Some(text.trim().to_string());
    }

    /// Only the panel makes servers.
    async fn make(&self, _: &Node) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(raw: &str) -> Profile {
        crate::profile::parse(raw, "x".into()).unwrap()
    }

    #[test]
    fn knows_udp() {
        assert!(over_udp(&member("hysteria2://a@h.example:443?sni=x#A")));
        assert!(over_udp(&member(
            "vless://11111111-1111-1111-1111-111111111111@h.example:443?type=kcp#A"
        )));
        assert!(!over_udp(&member(
            "vless://11111111-1111-1111-1111-111111111111@h.example:443?type=tcp#A"
        )));
        let ovpn = |lines: &str| member(&format!("client\ndev tun\n{lines}\n"));
        assert!(over_udp(&ovpn("remote h.example 1194")));
        assert!(over_udp(&ovpn("proto udp\nremote h.example 1194")));
        assert!(!over_udp(&ovpn("proto tcp-client\nremote h.example 443")));
        assert!(!over_udp(&ovpn("proto udp\nremote h.example 443 tcp")));
    }

    #[test]
    fn tells_the_time() {
        assert!(minute_now() < 24 * 60);
    }

    /// Goes on to the message when nothing answers, and reports that.
    #[test]
    fn says_when_nothing_works() {
        // A port that was free a moment ago has nothing on it.
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut m = member(&format!(
            "vless://11111111-1111-1111-1111-111111111111@127.0.0.1:{port}?type=tcp#A"
        ));
        m.panel_server = Some(7);
        let smart = Smart {
            flow: serde_json::from_value(serde_json::json!({
                "nodes": [
                    { "id": "s", "type": "connected" },
                    { "id": "c", "type": "connect", "servers": [7, 8], "how": "fastest" },
                    { "id": "i", "type": "if", "match": "all", "asks": [
                        { "test": "answers", "servers": [7], "not": true },
                        { "test": "device", "device": "computer" },
                        { "test": "data", "op": "under", "gb": 5 }] },
                    { "id": "t", "type": "tell", "text": "All down" }
                ],
                "edges": [
                    { "from": "s", "out": "next", "to": "c" },
                    { "from": "c", "out": "failed", "to": "i" },
                    { "from": "i", "out": "yes", "to": "t" }
                ]
            }))
            .unwrap(),
            members: vec![m],
        };
        let run = Run::new(
            &smart,
            Settings::default(),
            std::env::temp_dir(),
            Some(1_000_000_000),
            None,
            Duration::from_secs(30),
        );
        let done = tauri::async_runtime::block_on(run.go());
        assert!(done.chosen.is_none());
        assert_eq!(done.told.as_deref(), Some("All down"));
        assert_eq!(done.reach, [(7, None)]);
    }

    /// Goes through a real panel's smart servers, then again without the one
    /// it picked, as when that one stops working.
    #[test]
    #[ignore = "needs a panel's answer to /api/client/servers in a file"]
    fn real_leoray() {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let file = std::env::var("LEONIDA_TEST_LEORAY").unwrap();
        let answer: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        for given in answer["smart"].as_array().unwrap() {
            let members = given["servers"].as_array().unwrap().iter().map(|s| {
                let mut m = member(s["config"].as_str().unwrap());
                m.id = s["id"].to_string();
                m.name = s["name"].as_str().unwrap().into();
                m.panel_server = s["id"].as_i64();
                m
            });
            let smart = Smart {
                flow: serde_json::from_value(given["flow"].clone()).unwrap(),
                members: members.collect(),
            };
            let mut dead = HashSet::new();
            for _ in &smart.members {
                let began = Instant::now();
                let (settings, dir) = (Settings::default(), std::env::temp_dir());
                let longest = Duration::from_secs(30);
                let mut run = Run::new(&smart, settings, dir, None, None, longest);
                run.dead.clone_from(&dead);
                let done = tauri::async_runtime::block_on(run.go());
                let picked = done.chosen.expect("none worked").member;
                println!("picked {} in {:?}", picked.name, began.elapsed());
                dead.insert(picked.raw);
            }
        }
    }
}
