//! Advanced server sorting, from Leo-v1.5: a model of Leonida's own puts the servers likely to
//! work best first, where sorting by ping only knows which answers fastest.
//!
//! It goes by what this device saw: tests, connections that worked, failed or
//! dropped, and speeds. That's kept only while the setting is on, and without
//! any address. It stays on this device, except for what "Help train AI"
//! sends while that's on (see `lesson`).
//! The model was trained on simulated networks (see `model/`), and what it's
//! given here has to match `model/simulate.py`.

use crate::profile::{Kind, Profile};
use crate::{AppState, data_dir};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

/// Leo-v1.5, in three sizes, each with all it does in one file.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    Flash,
    Lite,
    /// Leo-v1.5 itself, once called Leo-v1.5-pro.
    #[default]
    #[serde(alias = "pro")]
    Base,
}

impl Size {
    pub const ALL: [Self; 3] = [Size::Flash, Size::Lite, Size::Base];

    fn name(self) -> &'static str {
        match self {
            Size::Flash => "leo-v1.5-flash",
            Size::Lite => "leo-v1.5-lite",
            Size::Base => "leo-v1.5",
        }
    }

    /// What's here of one that's on its way.
    pub fn part(self) -> String {
        format!("{}.part", self.name())
    }

    pub fn file(self) -> String {
        format!("{}.model", self.name())
    }

    /// What it's called where it's downloaded from. It has a part of the hash, so
    /// a new one goes next to those that older versions of Leonida ask for.
    pub fn online(self) -> String {
        format!("{}-{}.model", self.name(), &self.hash()[..8])
    }

    /// The one to use: this one, or another while this one isn't here. It may
    /// be from an older Leonida, until the new one is here.
    pub fn usable(self, dir: &Path) -> Option<std::path::PathBuf> {
        [self, Size::Base, Size::Lite, Size::Flash]
            .into_iter()
            .map(|size| dir.join(size.file()))
            .find(|file| file.exists())
    }

    /// Only exactly the file with this hash is put in place.
    pub fn hash(self) -> String {
        let all: HashMap<String, String> =
            serde_json::from_str(include_str!("../../model/models.json")).unwrap_or_default();
        all.get(self.name()).cloned().unwrap_or_default()
    }
}

/// Where they're downloaded from: this version's own release. Development
/// builds can take them from elsewhere, to try one before it's out.
pub const FROM: &str = match option_env!("LEONIDA_MODELS") {
    Some(url) => url,
    None => concat!(
        "https://github.com/Parsa3323/Leonida/releases/download/v",
        env!("CARGO_PKG_VERSION")
    ),
};

const EVENTS: usize = 16;
const PER_EVENT: usize = 9;
const PROTOCOLS: usize = 8;
const INPUTS: usize = EVENTS * PER_EVENT + PROTOCOLS + 11;
/// Kept of each server, which is more than the model sees at once.
const KEEP: usize = 64;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seen {
    /// Milliseconds.
    Ping(u32),
    Timeout,
    /// Milliseconds until something came through it.
    Connected(u32),
    Failed,
    Dropped,
    /// Tested while not connected: milliseconds until a page came through it.
    Useful(u32),
    /// The same test, and nothing came.
    Useless,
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
            Seen::Useful(ms) => Event(t, 6, lat(ms)),
            Seen::Useless => Event(t, 7, 0.0),
            Seen::Speed(bytes) => Event(t, 5, (bytes as f32 * 8.0 / 1000.0).ln_1p() / 14.0),
        }
    }
}

type History = HashMap<String, Vec<Event>>;
static HISTORY: Mutex<Option<History>> = Mutex::new(None);

/// What was sorted, when, and how. It's the same for a while when nothing
/// new was seen.
type Last = (u64, std::time::Instant, HashMap<String, f32>);
static LAST: Mutex<Option<Last>> = Mutex::new(None);
const AGAIN: std::time::Duration = std::time::Duration::from_secs(600);

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The same server after a refresh, without saying which one it is.
pub fn key(p: &Profile) -> String {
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
    let test = |e: &Event| matches!(e.1, 0 | 1 | 6 | 7);
    if test(&e)
        && let Some(at) = events
            .iter()
            .rev()
            .take_while(|e| test(e))
            .position(|last| last.1 == e.1 && e.0.saturating_sub(last.0) < 600)
    {
        events.remove(events.len() - 1 - at);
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
        (d.settings.remembers(), keys, known)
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

/// Every server's place as it was last told, without asking the model again.
pub fn ranks(state: &AppState) -> HashMap<String, f32> {
    if let Some((_, _, ranks)) = &*LAST.lock().unwrap() {
        return ranks.clone();
    }
    data_dir(state)
        .ok()
        .and_then(|dir| std::fs::read(dir.join("ranks.json")).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// A server for `lesson`.
pub struct Lately {
    /// Only to tell them apart here.
    pub key: String,
    pub protocol: usize,
    /// What Leo-v1.5 gave it, from 0 to 1000, or -1.
    pub rank: i32,
    /// Minutes ago, what it was, and its value in thousandths.
    pub events: Vec<serde_json::Value>,
}

/// What was seen of each server in the last `secs`.
pub fn lately(state: &AppState, secs: u64) -> Vec<Lately> {
    let Ok(dir) = data_dir(state) else {
        return Vec::new();
    };
    let ranks = ranks(state);
    let servers: Vec<_> = {
        let d = state.data.lock().unwrap();
        let one = |p: &Profile| {
            let rank = ranks.get(&p.id).map_or(-1, |r| (r * 10.0).round() as i32);
            (key(p), protocol(p), rank)
        };
        d.profiles.iter().map(one).collect()
    };
    let mut history = HISTORY.lock().unwrap();
    let all = history.get_or_insert_with(|| read(&dir));
    let t = now();
    let recent = |e: &&Event| t.saturating_sub(e.0) < secs;
    let short = |e: &Event| {
        let value = (e.2 * 1000.0).round().clamp(0.0, 3000.0) as u32;
        serde_json::json!([t.saturating_sub(e.0) / 60, e.1, value])
    };
    servers
        .into_iter()
        .filter_map(|(key, protocol, rank)| {
            let events = all.get(&key)?.iter().filter(recent).map(short).collect();
            Some(Lately {
                key,
                protocol,
                rank,
                events,
            })
        })
        .collect()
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
            // To the model a test through it is like connecting.
            let kind = match e.1 {
                6 => 2,
                7 => 3,
                kind => usize::from(kind.min(5)),
            };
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

/// "LEO-1", then how long the part that mixes networks is and that part, the
/// same for the one that notices changes, and the one that sorts servers.
fn parts(file: &[u8]) -> Option<[&[u8]; 3]> {
    let part = |bytes: &[u8]| -> Option<usize> {
        Some(u32::from_le_bytes(*bytes.first_chunk()?) as usize)
    };
    let rest = file.strip_prefix(b"LEO-1")?;
    let (mixes, rest) = rest.get(4..)?.split_at_checked(part(rest)?)?;
    let (notices, sorts) = rest.get(4..)?.split_at_checked(part(rest)?)?;
    Some([mixes, notices, sorts])
}

/// Whether this Leonida can read all of it.
pub fn works(file: &Path) -> bool {
    std::fs::read(file).is_ok_and(|file| {
        parts(&file).is_some_and(|[mixes, notices, sorts]| {
            crate::ways::pick::Net::read(mixes).is_some()
                && Model::read(notices, NOTICES).is_some()
                && Model::read(sorts, INPUTS).is_some()
        })
    })
}

/// A new one is here, so what the old one said is left.
pub fn replaced() {
    *LAST.lock().unwrap() = None;
}

/// The part that mixes networks. None while there's no model here yet.
#[cfg(any(target_os = "android", desktop))]
pub fn mixer(dir: Option<&Path>, size: Size) -> Option<crate::ways::pick::Net> {
    use std::io::Read;
    // It's at the start, so not all of a large one has to be read.
    let mut start = Vec::new();
    let file = std::fs::File::open(size.usable(dir?)?).ok()?;
    file.take(1_000_000).read_to_end(&mut start).ok()?;
    crate::ways::pick::Net::read(parts(&start)?[0])
}

/// Layers of numbers: "LEOR2", how many layers, then each one's inputs and
/// outputs, how much each output is scaled, what's added to it, and one byte
/// for each weight, input after input. All little endian.
struct Model<'a>(Vec<Layer<'a>>);

struct Layer<'a> {
    inputs: usize,
    scales: Vec<f32>,
    biases: Vec<f32>,
    weights: &'a [u8],
}

impl<'a> Model<'a> {
    fn read(bytes: &'a [u8], inputs: usize) -> Option<Self> {
        let mut rest = bytes.strip_prefix(b"LEOR2")?;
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
        let mut size = inputs;
        for _ in 0..int(take(4)?)? {
            let (inputs, outputs) = (int(take(4)?)?, int(take(4)?)?);
            if inputs != size || outputs == 0 {
                return None;
            }
            let each = outputs.checked_mul(4)?;
            layers.push(Layer {
                inputs,
                scales: floats(take(each)?),
                biases: floats(take(each)?),
                weights: take(inputs.checked_mul(outputs)?)?,
            });
            size = outputs;
        }
        (size == 1 && rest.is_empty()).then_some(Model(layers))
    }

    /// How good each server is likely to be, from 0 to 1.
    fn run(&self, mut x: Vec<f32>) -> Vec<f32> {
        for (i, l) in self.0.iter().enumerate() {
            let outputs = l.biases.len();
            let mut y = vec![0.0; x.len() / l.inputs * outputs];
            let mut row = vec![0.0; outputs];
            for (n, weights) in l.weights.chunks_exact(outputs).enumerate() {
                let mut ready = false;
                for (x, y) in x.chunks_exact(l.inputs).zip(y.chunks_exact_mut(outputs)) {
                    // Most are, so most of the work is left out.
                    if x[n] == 0.0 {
                        continue;
                    }
                    if !ready {
                        ready = true;
                        for ((r, w), s) in row.iter_mut().zip(weights).zip(&l.scales) {
                            *r = f32::from(*w as i8) * s;
                        }
                    }
                    for (y, r) in y.iter_mut().zip(&row) {
                        *y += x[n] * r;
                    }
                }
            }
            let last = i + 1 == self.0.len();
            for y in y.chunks_exact_mut(outputs) {
                for (y, b) in y.iter_mut().zip(&l.biases) {
                    *y += b;
                    if !last {
                        *y = y.max(0.0);
                    }
                }
            }
            x = y;
        }
        x
    }
}

/// What the model looks at to see whether a server changed: everything kept of
/// it, and for a test how it did next to the others.
const NOTICED: usize = 32;
const NOTICES: usize = NOTICED * 11;

/// Without the tests through it, which that part of the model doesn't know.
fn used(events: &[Event]) -> impl DoubleEndedIterator<Item = &Event> {
    events.iter().filter(|e| e.1 < 6)
}

fn noticing(events: &[Event], others: &[&[Event]], t: u64) -> Vec<f32> {
    let mut x = Vec::with_capacity(NOTICES);
    for e in used(events).rev().take(NOTICED) {
        let minutes = t.saturating_sub(e.0) as f32 / 60.0;
        // Tested at the same moment, so what happened here moved them all.
        let mut beside: Vec<f32> = match e.1 {
            0 => others
                .iter()
                .filter_map(|o| Some(o.iter().find(|o| o.0 == e.0 && o.1 == 0)?.2))
                .collect(),
            _ => Vec::new(),
        };
        beside.sort_by(f32::total_cmp);
        let middle = beside.get(beside.len().saturating_sub(1) / 2);
        x.extend((0..6).map(|k| f32::from(k == e.1.min(5))));
        x.extend([
            e.2,
            minutes.ln_1p() / 10.0,
            (std::f32::consts::TAU * minutes / 1440.0).cos(),
            middle.map_or(0.0, |m| e.2 - m),
            f32::from(middle.is_some()),
        ]);
    }
    x.resize(NOTICES, 0.0);
    x
}

/// Whether this server acts differently than it used to. None while the model
/// isn't here, or too little was seen to tell. Blocks.
pub fn changed(state: &AppState, server: &Profile) -> Option<bool> {
    let dir = data_dir(state).ok()?;
    let file = std::fs::read(crate::leo::best().usable(&dir)?).ok()?;
    let model = Model::read(parts(&file)?[1], NOTICES)?;
    let mut history = HISTORY.lock().unwrap();
    let all = history.get_or_insert_with(|| read(&dir));
    let this = key(server);
    let events = all.get(&this)?;
    if used(events).count() < 8 {
        return None;
    }
    let others = all.iter().filter(|(k, _)| **k != this);
    let others: Vec<_> = others.map(|(_, e)| e.as_slice()).collect();
    Some(model.run(noticing(events, &others, now())).first()? > &0.0)
}

/// Nothing came through it the last time it was tried, in the last day. That
/// isn't left to the model: such a server goes below the others.
fn useless(protocol: usize, events: &[Event], t: u64) -> bool {
    let recent = events
        .iter()
        .rev()
        .take_while(|e| t.saturating_sub(e.0) < 24 * 3600);
    for e in recent {
        match (e.1, protocol) {
            (2 | 5 | 6, _) => return false,
            (3 | 7, _) => return true,
            // WireGuard answers only those it lets in.
            (0, 5) => return false,
            // Hysteria2 and most of OpenVPN never answer a ping.
            (1, 0..=3 | 5) => return true,
            _ => {}
        }
    }
    false
}

/// Every server's place, from 0 to 100, by its id. Empty while it's off,
/// and what shows them sorts by ping then. Blocks.
pub fn rank(state: &AppState) -> HashMap<String, f32> {
    let Ok(dir) = data_dir(state) else {
        return HashMap::new();
    };
    let size = crate::leo::best();
    let (on, servers): (_, Vec<_>) = {
        let d = state.data.lock().unwrap();
        let all = d
            .profiles
            .iter()
            .map(|p| (p.id.clone(), key(p), protocol(p)));
        (d.settings.intelligent(), all.collect())
    };
    if !on || servers.is_empty() {
        return HashMap::new();
    }
    let Some(file) = size.usable(&dir) else {
        return HashMap::new();
    };
    // Which servers, what was seen of them, and by which model.
    let same = {
        use std::hash::{Hash, Hasher};
        let mut history = HISTORY.lock().unwrap();
        let all = history.get_or_insert_with(|| read(&dir));
        let mut h = std::hash::DefaultHasher::new();
        file.hash(&mut h);
        for (id, k, p) in &servers {
            (id, p).hash(&mut h);
            for e in all.get(k).into_iter().flatten() {
                (e.0, e.1, e.2.to_bits()).hash(&mut h);
            }
        }
        h.finish()
    };
    // Connecting changes the page a few times, and nothing that's seen here.
    let mut last = LAST.lock().unwrap();
    if let Some((was, at, ranks)) = &*last
        && *was == same
        && at.elapsed() < AGAIN
        && dir.join("ranks.json").exists()
    {
        return ranks.clone();
    }
    // Only in memory for the moment it's needed.
    let Ok(file) = std::fs::read(file) else {
        return HashMap::new();
    };
    let Some(model) = parts(&file).and_then(|[.., sorts]| Model::read(sorts, INPUTS)) else {
        return HashMap::new();
    };
    let (x, bad) = {
        let mut history = HISTORY.lock().unwrap();
        let all = history.get_or_insert_with(|| read(&dir));
        let given: Vec<_> = servers
            .iter()
            .map(|(_, k, p)| (*p, all.get(k).map_or(&[][..], Vec::as_slice)))
            .collect();
        let (hour, weekend) = crate::smart::clock();
        let t = now();
        let bad: Vec<_> = given.iter().map(|(p, e)| useless(*p, e, t)).collect();
        (features(&given, t, &Clock { hour, weekend }), bad)
    };
    let ranks: HashMap<_, _> = servers
        .into_iter()
        .zip(model.run(x))
        .zip(bad)
        .map(|(((id, ..), s), bad)| {
            let s = s.clamp(0.0, 1.0);
            let s = if bad { s * 0.1 } else { 0.1 + s * 0.9 };
            (id, (s * 1000.0).round() / 10.0)
        })
        .collect();
    // For the servers widget, which shows the same order.
    if let Ok(text) = serde_json::to_vec(&ranks) {
        let _ = std::fs::write(dir.join("ranks.json"), text);
    }
    *last = Some((same, std::time::Instant::now(), ranks.clone()));
    ranks
}

#[tauri::command]
pub async fn rank_servers(app: AppHandle) -> Result<HashMap<String, f32>, String> {
    tauri::async_runtime::spawn_blocking(move || rank(&app.state::<AppState>()))
        .await
        .map_err(|e| e.to_string())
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
    fn the_ones_here_are_whole() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../model");
        for size in Size::ALL {
            let file = std::fs::read(dir.join(size.file())).unwrap();
            let hash = Sha256::digest(&file);
            let hash: String = hash.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hash, size.hash());
            let [mixes, notices, sorts] = parts(&file).unwrap();
            assert!(crate::ways::pick::Net::read(mixes).is_some());
            assert!(Model::read(notices, NOTICES).is_some());
            assert!(Model::read(sorts, INPUTS).is_some());
            assert!(works(&dir.join(size.file())));
            assert!(size.online().ends_with(&format!("-{}.model", &hash[..8])));
        }
        assert!(!works(&dir.join("models.json")));
        // Nothing does it without any.
        assert_eq!(
            Size::Flash.usable(&dir),
            Some(dir.join("leo-v1.5-flash.model"))
        );
        assert!(mixer(Some(&dir), Size::Lite).is_some());
        assert!(mixer(Some(&dir.join("mix")), Size::Base).is_none());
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
    fn puts_what_lets_nothing_through_last() {
        let t = 1_000_000;
        let e = |all: &[(u64, Seen)]| -> Vec<Event> {
            all.iter().map(|(ago, s)| s.at(t - ago)).collect()
        };
        let bad = |p, all: &[(u64, Seen)]| useless(p, &e(all), t);
        // It answers at once, and nothing comes.
        assert!(bad(0, &[(9, Seen::Ping(20)), (8, Seen::Useless)]));
        assert!(bad(0, &[(90, Seen::Failed), (8, Seen::Ping(20))]));
        assert!(!bad(0, &[(90, Seen::Failed), (8, Seen::Useful(500))]));
        assert!(!bad(0, &[(8, Seen::Ping(20))]) && !bad(0, &[]));
        // Long ago it may have been another problem.
        assert!(!bad(0, &[(90_000, Seen::Failed), (8, Seen::Ping(20))]));
        // Some never answer a ping, and work.
        assert!(bad(0, &[(8, Seen::Timeout)]) && !bad(4, &[(8, Seen::Timeout)]));
        assert!(!bad(5, &[(90, Seen::Failed), (8, Seen::Ping(20))]));
        // Both of a test's two are kept once.
        let mut all = Vec::new();
        for i in 0..5 {
            add(&mut all, Seen::Ping(20).at(t + i * 60));
            add(&mut all, Seen::Useless.at(t + i * 60 + 3));
        }
        assert_eq!(all.len(), 2);
        assert_eq!(used(&all).count(), 1);
    }

    #[test]
    fn reads_only_whole_models() {
        let mut m = b"LEOR2".to_vec();
        m.extend(1u32.to_le_bytes());
        m.extend((INPUTS as u32).to_le_bytes());
        m.extend(1u32.to_le_bytes());
        m.extend(0.25f32.to_le_bytes());
        m.extend(0.5f32.to_le_bytes());
        m.extend((0..INPUTS).map(|n| if n == 0 { -2i8 as u8 } else { 2 }));
        let model = Model::read(&m, INPUTS).unwrap();
        assert_eq!(model.run(vec![0.0; INPUTS * 2]), [0.5, 0.5]);
        assert_eq!(
            model.run(vec![1.0; INPUTS]),
            [INPUTS as f32 / 2.0 - 1.0 + 0.5]
        );
        assert!(Model::read(&m[..m.len() - 1], INPUTS).is_none());
        m.push(0);
        assert!(Model::read(&m, INPUTS).is_none());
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
        let model = Model::read(parts(&file).unwrap()[2], INPUTS).unwrap();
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

    /// The part that notices changes: the trainer's numbers, and servers
    /// that stayed the same or didn't.
    #[test]
    #[ignore = "needs a trained model in model/change/out"]
    fn notices_changes() {
        #[derive(Deserialize)]
        struct Cases {
            x: Vec<Vec<f32>>,
            says: Vec<f32>,
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../model");
        let file = std::fs::read(root.join("leo-v1.5.model")).unwrap();
        let model = Model::read(parts(&file).unwrap()[1], NOTICES).unwrap();
        let cases = std::fs::read(root.join("change/out/cases.json")).unwrap();
        let cases: Cases = serde_json::from_slice(&cases).unwrap();
        for (x, says) in cases.x.into_iter().zip(cases.says) {
            let got = model.run(x)[0];
            assert!((got - says).abs() < 0.01, "{got} {says}");
        }

        // Tested every three hours next to three others, 24 times.
        let t0 = 2_000_000_000;
        let at = |i: u32| t0 + u64::from(i) * 3 * 3600;
        let ping = |i: u32, ms: u32| Seen::Ping(ms + i * 7 % 9).at(at(i));
        let now = at(23) + 600;
        let says = |change: &dyn Fn(u32) -> u32, all: &dyn Fn(u32) -> u32| {
            let it: Vec<_> = (0..24).map(|i| ping(i, change(i))).collect();
            let others: Vec<Vec<_>> = [90, 110, 160]
                .map(|ms| (0..24).map(|i| ping(i, ms + all(i))).collect())
                .into();
            let others: Vec<&[Event]> = others.iter().map(Vec::as_slice).collect();
            model.run(noticing(&it, &others, now))[0]
        };
        let none = |_| 0;
        assert!(says(&|_| 100, &none) < 0.0);
        assert!(says(&|i| if i < 14 { 100 } else { 420 }, &none) > 0.0);
        // Another network here slowed all of them.
        let slower = |i| if i < 14 { 0 } else { 100 };
        assert!(says(&|i| 100 + slower(i), &slower) < 0.0);
    }
}
