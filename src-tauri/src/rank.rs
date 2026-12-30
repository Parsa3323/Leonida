//! Advanced server sorting, part of Leoteligence: a model of Leonida's own puts the servers likely to
//! work best first, where sorting by ping only knows which answers fastest.
//!
//! It goes by what this device saw: tests, connections that worked, failed or
//! dropped, and speeds. That's kept on this device only, only while the
//! setting is on, and without any address. Nothing about it is sent anywhere.
//! The model was trained on simulated networks (see `model/`), and what it's
//! given here has to match `model/simulate.py`.

use crate::profile::{Kind, Profile};
use crate::{AppState, data_dir};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};

/// Leo-1, in three sizes, each with all it does in one file. A changed
/// model gets a new number.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    Flash,
    #[default]
    Base,
    Pro,
}

impl Size {
    const ALL: [Self; 3] = [Size::Flash, Size::Base, Size::Pro];

    fn name(self) -> &'static str {
        match self {
            Size::Flash => "leo-1-flash",
            Size::Base => "leo-1",
            Size::Pro => "leo-1-pro",
        }
    }

    fn file(self) -> String {
        format!("{}.model", self.name())
    }

    /// Those that come with the app.
    fn inside(self) -> Option<&'static [u8]> {
        match self {
            Size::Flash => Some(include_bytes!("../../model/leo-1-flash.model")),
            Size::Base => Some(LEO),
            Size::Pro => None,
        }
    }

    /// Only exactly the file with this hash is used.
    fn hash(self) -> String {
        let all: HashMap<String, String> =
            serde_json::from_str(include_str!("../../model/models.json")).unwrap_or_default();
        all.get(self.name()).cloned().unwrap_or_default()
    }
}

/// Where they're downloaded from. Development builds can take them from
/// elsewhere, to try one before it's out.
const FROM: &str = match option_env!("LEONIDA_MODELS") {
    Some(url) => url,
    None => "https://github.com/Parsa3323/Leonida/releases/download/leo-1",
};
/// Does it too while another one isn't here.
const LEO: &[u8] = include_bytes!("../../model/leo-1.model");
/// More than any model of ours, so a wrong answer can't fill the disk.
const LARGEST: usize = 120_000_000;

const EVENTS: usize = 16;
const PER_EVENT: usize = 9;
const PROTOCOLS: usize = 8;
const INPUTS: usize = EVENTS * PER_EVENT + PROTOCOLS + 11;
/// Kept of each server, which is more than the model sees at once.
const KEEP: usize = 32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seen {
    /// Milliseconds.
    Ping(u32),
    Timeout,
    /// Milliseconds until something came through it.
    Connected(u32),
    Failed,
    Dropped,
    /// The most it carried, in bytes a second. Only phones measure it.
    #[cfg_attr(desktop, allow(dead_code))]
    Speed(u64),
}

/// Unix seconds, what it was and its value, as the model takes it.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Event(u64, u8, f32);

impl Seen {
    fn at(self, t: u64) -> Event {
        let lat = |ms: u32| (ms as f32).ln_1p() / 8.0;
        match self {
            Seen::Ping(ms) => Event(t, 0, lat(ms)),
            Seen::Timeout => Event(t, 1, 0.0),
            Seen::Connected(ms) => Event(t, 2, lat(ms)),
            Seen::Failed => Event(t, 3, 0.0),
            Seen::Dropped => Event(t, 4, 0.0),
            Seen::Speed(bytes) => Event(t, 5, (bytes as f32 * 8.0 / 1000.0).ln_1p() / 14.0),
        }
    }
}

type History = HashMap<String, Vec<Event>>;
static HISTORY: Mutex<Option<History>> = Mutex::new(None);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The same server after a refresh, without saying which one it is.
fn key(p: &Profile) -> String {
    let mut h = Sha256::new();
    h.update(p.subscription_id.as_deref().unwrap_or_default());
    h.update([0]);
    h.update(&p.raw);
    h.finalize()[..12]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn read(dir: &Path) -> History {
    std::fs::read(dir.join("history.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn add(events: &mut Vec<Event>, e: Event) {
    // Testing again and again says little more than testing once.
    if e.1 <= 1
        && let Some(last) = events.last_mut()
        && last.1 == e.1
        && e.0.saturating_sub(last.0) < 600
    {
        *last = e;
        return;
    }
    events.push(e);
    let extra = events.len().saturating_sub(KEEP);
    events.drain(..extra);
}

/// Remembers what happened with servers, while the setting is on.
pub fn saw(state: &AppState, what: &[(String, Seen)]) {
    let (on, keys, known) = {
        let d = state.data.lock().unwrap();
        let keys: Vec<_> = what
            .iter()
            .filter_map(|(id, s)| Some((key(d.profiles.iter().find(|p| &p.id == id)?), *s)))
            .collect();
        let known: std::collections::HashSet<_> = d.profiles.iter().map(key).collect();
        (d.settings.intelligent(), keys, known)
    };
    let Ok(dir) = data_dir(state) else { return };
    if !on || keys.is_empty() {
        return;
    }
    let mut history = HISTORY.lock().unwrap();
    let all = history.get_or_insert_with(|| read(&dir));
    let t = now();
    for (key, seen) in keys {
        add(all.entry(key).or_default(), seen.at(t));
    }
    // Servers that are gone take theirs with them.
    all.retain(|k, _| known.contains(k));
    if let Ok(text) = serde_json::to_vec(all) {
        let _ = std::fs::write(dir.join("history.json"), text);
    }
}

/// Turned off: what it knew goes.
pub fn forget(state: &AppState) {
    let Ok(dir) = data_dir(state) else { return };
    *HISTORY.lock().unwrap() = None;
    for f in ["history.json", "ranks.json"] {
        let _ = std::fs::remove_file(dir.join(f));
    }
}

fn protocol(p: &Profile) -> usize {
    match (p.kind, p.protocol.as_str()) {
        (Kind::Openvpn, _) => 6,
        (_, "vless") => 0,
        (_, "vmess") => 1,
        (_, "trojan") => 2,
        (_, "ss") => 3,
        (_, "hysteria2") => 4,
        (_, "wireguard") => 5,
        _ => 7,
    }
}

/// When it is here: the hour with its minutes, and the weekend.
struct Clock {
    hour: f32,
    weekend: bool,
}

/// What the model gets about each server. `servers` is its protocol and what
/// was seen, the oldest first.
fn features(servers: &[(usize, &[Event])], t: u64, clock: &Clock) -> Vec<f32> {
    use std::f32::consts::TAU;
    // The last test of each: how long it took, or that it didn't answer.
    let last: Vec<Option<Option<f32>>> = servers
        .iter()
        .map(|(_, e)| {
            let e = e.iter().rev().find(|e| e.1 <= 1)?;
            Some((e.1 == 0).then_some(e.2))
        })
        .collect();
    let mut answered: Vec<f32> = last.iter().flatten().flatten().copied().collect();
    answered.sort_by(f32::total_cmp);
    let low = answered.first().copied().unwrap_or(0.0);
    let middle = match answered.len() {
        0 => 0.0,
        n => answered[(n - 1) / 2],
    };
    let tested = last.iter().flatten().count();
    let missing = match tested {
        0 => 0.0,
        n => 1.0 - answered.len() as f32 / n as f32,
    };

    let mut x = Vec::with_capacity(servers.len() * INPUTS);
    for ((protocol, events), last) in servers.iter().zip(&last) {
        let newest = events.iter().rev().take(EVENTS);
        let n = newest.len();
        for e in newest {
            let minutes = t.saturating_sub(e.0) as f32 / 60.0;
            let kind = usize::from(e.1.min(5));
            x.extend((0..6).map(|k| if k == kind { 1.0 } else { 0.0 }));
            x.push(e.2);
            x.push(minutes.ln_1p() / 10.0);
            x.push((TAU * minutes / 1440.0).cos());
        }
        x.resize(x.len() + (EVENTS - n) * PER_EVENT, 0.0);
        x.extend((0..PROTOCOLS).map(|k| if k == *protocol { 1.0 } else { 0.0 }));
        let ping = last.flatten();
        x.extend([
            (TAU * clock.hour / 24.0).sin(),
            (TAU * clock.hour / 24.0).cos(),
            f32::from(clock.weekend),
            n as f32 / EVENTS as f32,
            f32::from(ping.is_some()),
            ping.unwrap_or(0.0),
            middle,
            low,
            ping.map_or(0.0, |p| p - low),
            missing,
            f32::from(tested > 0),
        ]);
    }
    x
}

/// "LEO-1", how long the part that mixes networks is, that, and the one that
/// sorts servers.
fn parts(file: &[u8]) -> Option<(&[u8], &[u8])> {
    let (size, rest) = file.strip_prefix(b"LEO-1")?.split_first_chunk()?;
    rest.split_at_checked(u32::from_le_bytes(*size) as usize)
}

/// The part that mixes networks, of the model that's picked.
#[cfg(any(target_os = "android", desktop))]
pub fn mixer(dir: Option<&Path>, size: Size) -> Option<crate::ways::pick::Net> {
    use std::io::Read;
    let read = |file: &[u8]| crate::ways::pick::Net::read(parts(file)?.0);
    // It's at the start, so not all of a large one has to be read.
    let file = || {
        let mut start = Vec::new();
        let file = std::fs::File::open(dir?.join(size.file())).ok()?;
        file.take(1_000_000).read_to_end(&mut start).ok()?;
        read(&start)
    };
    size.inside()
        .and_then(read)
        .or_else(file)
        .or_else(|| read(LEO))
}

/// Layers of numbers: "LEOR1", how many layers, then each one's inputs,
/// outputs, weights and biases, all little endian.
struct Model(Vec<Layer>);

struct Layer {
    inputs: usize,
    weights: Vec<f32>,
    biases: Vec<f32>,
}

impl Model {
    fn read(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes.strip_prefix(b"LEOR1")?;
        let mut take = |n: usize| {
            let (a, b) = rest.split_at_checked(n)?;
            rest = b;
            Some(a)
        };
        let int = |b: &[u8]| Some(u32::from_le_bytes(b.try_into().ok()?) as usize);
        let floats = |b: &[u8]| -> Vec<f32> {
            b.as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect()
        };
        let mut layers = Vec::new();
        let mut size = INPUTS;
        for _ in 0..int(take(4)?)? {
            let (inputs, outputs) = (int(take(4)?)?, int(take(4)?)?);
            if inputs != size || outputs == 0 {
                return None;
            }
            let bytes = inputs.checked_mul(outputs)?.checked_mul(4)?;
            layers.push(Layer {
                inputs,
                weights: floats(take(bytes)?),
                biases: floats(take(outputs * 4)?),
            });
            size = outputs;
        }
        (size == 1 && rest.is_empty()).then_some(Model(layers))
    }

    /// How good each server is likely to be, from 0 to 1.
    fn run(&self, mut x: Vec<f32>) -> Vec<f32> {
        for (i, l) in self.0.iter().enumerate() {
            let n = x.len() / l.inputs;
            let outputs = l.biases.len();
            let mut y = vec![0.0; n * outputs];
            // Each row of weights meets every server while it's at hand,
            // which saves most of the time spent on reading them.
            for (o, (w, b)) in l.weights.chunks_exact(l.inputs).zip(&l.biases).enumerate() {
                for (s, x) in x.chunks_exact(l.inputs).enumerate() {
                    y[s * outputs + o] = dot(w, x) + b;
                }
            }
            if i + 1 < self.0.len() {
                y.iter_mut().for_each(|v| *v = v.max(0.0));
            }
            x = y;
        }
        x
    }
}

/// In sixteens, so the processor does many at once.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let (a, ra) = a.as_chunks::<16>();
    let (b, rb) = b.as_chunks::<16>();
    let mut sums = [0f32; 16];
    for (a, b) in a.iter().zip(b) {
        for i in 0..16 {
            sums[i] += a[i] * b[i];
        }
    }
    sums.iter().sum::<f32>() + ra.iter().zip(rb).map(|(a, b)| a * b).sum::<f32>()
}

/// Every server's place, from 0 to 100, by its id. Empty while it's off,
/// and what shows them sorts by ping then. Blocks.
pub fn rank(state: &AppState) -> HashMap<String, f32> {
    let Ok(dir) = data_dir(state) else {
        return HashMap::new();
    };
    let (on, size, servers): (_, _, Vec<_>) = {
        let d = state.data.lock().unwrap();
        let all = d
            .profiles
            .iter()
            .map(|p| (p.id.clone(), key(p), protocol(p)));
        (
            d.settings.intelligent(),
            d.settings.sort_model,
            all.collect(),
        )
    };
    if !on || servers.is_empty() {
        return HashMap::new();
    }
    // Only in memory for the moment it's needed.
    let sorter = |file: &[u8]| Model::read(parts(file)?.1);
    let Some(model) = size
        .inside()
        .and_then(sorter)
        .or_else(|| sorter(&std::fs::read(dir.join(size.file())).ok()?))
        .or_else(|| sorter(LEO))
    else {
        return HashMap::new();
    };
    let x = {
        let mut history = HISTORY.lock().unwrap();
        let all = history.get_or_insert_with(|| read(&dir));
        let given: Vec<_> = servers
            .iter()
            .map(|(_, k, p)| (*p, all.get(k).map_or(&[][..], Vec::as_slice)))
            .collect();
        let (hour, weekend) = crate::smart::clock();
        features(&given, now(), &Clock { hour, weekend })
    };
    let ranks: HashMap<_, _> = servers
        .into_iter()
        .zip(model.run(x))
        .map(|((id, ..), s)| (id, (s.clamp(0.0, 1.0) * 1000.0).round() / 10.0))
        .collect();
    // For the servers widget, which shows the same order.
    if let Ok(text) = serde_json::to_vec(&ranks) {
        let _ = std::fs::write(dir.join("ranks.json"), text);
    }
    ranks
}

#[tauri::command]
pub async fn rank_servers(app: AppHandle) -> Result<HashMap<String, f32>, String> {
    tauri::async_runtime::spawn_blocking(move || rank(&app.state::<AppState>()))
        .await
        .map_err(|e| e.to_string())
}

/// Whether a model is here. The setting shows it, or how to get it.
#[tauri::command]
pub fn has_model(model: Size, state: State<AppState>) -> bool {
    model.inside().is_some() || data_dir(&state).is_ok_and(|d| d.join(model.file()).exists())
}

/// Gets a model, once, and only keeps exactly the one that's meant. The
/// other sizes go, as one is enough.
#[tauri::command]
pub async fn get_model(model: Size, app: AppHandle) -> Result<(), String> {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    let state = app.state::<AppState>();
    let dir = data_dir(&state).map_err(|_| "App data folder is unavailable")?;
    let part = dir.join("model.part");
    if model.inside().is_none() && !dir.join(model.file()).exists() {
        let got = fetch(&app, model, &part).await;
        // Another one picked while it was on its way.
        let wanted = state.data.lock().unwrap().settings.sort_model == model;
        if got.is_err() || !wanted {
            let _ = std::fs::remove_file(&part);
            return got;
        }
        std::fs::rename(&part, dir.join(model.file())).map_err(|e| e.to_string())?;
    }
    for other in Size::ALL.into_iter().filter(|m| *m != model) {
        let _ = std::fs::remove_file(dir.join(other.file()));
    }
    Ok(())
}

async fn fetch(app: &AppHandle, model: Size, part: &Path) -> Result<(), String> {
    const FAILED: &str = "The download stopped. Check your internet";
    let mut res = crate::trusting(reqwest::Client::builder())
        .user_agent(concat!("Leonida/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(20))
        .read_timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?
        .get(format!("{FROM}/{}", model.file()))
        .send()
        .await
        .map_err(|_| "Couldn't reach GitHub. Check your internet")?
        .error_for_status()
        .map_err(|e| match e.status() {
            Some(reqwest::StatusCode::NOT_FOUND) => "It isn't online yet",
            _ => "GitHub can't send it right now",
        })?;
    let whole = res.content_length().unwrap_or(0).max(1);
    let mut file = std::fs::File::create(part).map_err(|e| e.to_string())?;
    let (mut hash, mut got, mut shown) = (Sha256::new(), 0usize, 101);
    while let Some(bytes) = res.chunk().await.map_err(|_| FAILED)? {
        got += bytes.len();
        if got > LARGEST {
            return Err(FAILED.into());
        }
        hash.update(&bytes);
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        let percent = (got as u64 * 100 / whole).min(100);
        if percent != shown {
            shown = percent;
            let _ = app.emit("model-progress", percent);
        }
    }
    file.sync_all().map_err(|e| e.to_string())?;
    let hash: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if hash != model.hash() {
        return Err("The download was damaged".into());
    }
    Ok(())
}

/// The most the connection carried, measured while its page shows the speed.
#[cfg(mobile)]
pub mod speed {
    use super::Mutex;
    use std::time::Instant;

    static BEST: Mutex<(u64, Option<(Instant, u64)>)> = Mutex::new((0, None));

    pub fn note(down: u64) {
        let mut b = BEST.lock().unwrap();
        if let Some((at, before)) = b.1 {
            let secs = at.elapsed().as_secs_f64();
            if secs > 0.5 && secs < 10.0 && down >= before {
                b.0 = b.0.max(((down - before) as f64 / secs) as u64);
            }
        }
        b.1 = Some((Instant::now(), down));
    }

    /// Only when it carried enough to say something about the server.
    pub fn take() -> Option<u64> {
        let best = std::mem::take(&mut *BEST.lock().unwrap()).0;
        (best > 125_000).then_some(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ones_in_the_app_are_whole() {
        for size in [Size::Flash, Size::Base] {
            let file = size.inside().unwrap();
            let hash = Sha256::digest(file);
            let hash: String = hash.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hash, size.hash());
            let (mixes, sorts) = parts(file).unwrap();
            assert!(crate::ways::pick::Net::read(mixes).is_some());
            assert!(Model::read(sorts).is_some());
        }
    }

    #[test]
    fn remembers_little_and_nothing_twice() {
        let mut e = Vec::new();
        add(&mut e, Seen::Ping(40).at(1000));
        add(&mut e, Seen::Ping(50).at(1100));
        assert_eq!(e.len(), 1);
        add(&mut e, Seen::Timeout.at(1200));
        add(&mut e, Seen::Ping(50).at(9000));
        assert_eq!(e.len(), 3);
        for i in 0..100 {
            add(&mut e, Seen::Failed.at(10_000 + i));
        }
        assert_eq!(e.len(), KEEP);
    }

    #[test]
    fn reads_only_whole_models() {
        let mut m = b"LEOR1".to_vec();
        m.extend(1u32.to_le_bytes());
        m.extend((INPUTS as u32).to_le_bytes());
        m.extend(1u32.to_le_bytes());
        m.extend((0..INPUTS).flat_map(|_| 0.5f32.to_le_bytes()));
        m.extend(0.25f32.to_le_bytes());
        let model = Model::read(&m).unwrap();
        assert_eq!(model.run(vec![0.0; INPUTS * 2]), [0.25, 0.25]);
        assert_eq!(model.run(vec![1.0; INPUTS]), [INPUTS as f32 / 2.0 + 0.25]);
        assert!(Model::read(&m[..m.len() - 1]).is_none());
        m.push(0);
        assert!(Model::read(&m).is_none());
    }

    /// The same numbers as the trainer's own, for servers written down by
    /// `model/export.py`, and how long 50 servers take.
    #[test]
    #[ignore = "needs a trained model in model/out"]
    fn agrees_with_the_trainer() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../model/out");
        for size in Size::ALL {
            agrees(&dir, size);
        }
    }

    fn agrees(dir: &Path, size: Size) {
        let file = std::fs::read(dir.join(size.file())).unwrap();
        let model = Model::read(parts(&file).unwrap().1).unwrap();
        assert!(mixer(Some(dir), size).is_some());
        #[derive(Deserialize)]
        struct Case {
            now: u64,
            hour: f32,
            weekend: bool,
            servers: Vec<(usize, Vec<Event>)>,
            scores: Vec<f32>,
            x: Vec<f32>,
        }
        let cases: Vec<Case> = serde_json::from_slice(
            &std::fs::read(dir.join(format!("{}.json", size.file()))).unwrap(),
        )
        .unwrap();
        for c in cases {
            let given: Vec<_> = c.servers.iter().map(|(p, e)| (*p, &e[..])).collect();
            let clock = Clock {
                hour: c.hour,
                weekend: c.weekend,
            };
            let x = features(&given, c.now, &clock);
            for (i, (a, b)) in x.iter().zip(&c.x).enumerate() {
                let (server, input) = (i / INPUTS, i % INPUTS);
                assert!(
                    (a - b).abs() < 0.002,
                    "server {server} input {input}: {a} {b}"
                );
            }
            let got = model.run(x);
            for (a, b) in got.iter().zip(&c.scores) {
                assert!((a - b).abs() < 0.002, "{a} {b}");
            }
        }
        let t = std::time::Instant::now();
        model.run(vec![0.1; INPUTS * 50]);
        println!("{}, 50 servers: {:?}", size.name(), t.elapsed());
    }
}
