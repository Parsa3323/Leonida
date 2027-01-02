//! "Help train AI", a part of Advanced server sorting: once a day, while
//! connected, sends what Advanced server sorting went by in the last two
//! days, where it put each server, and which one was picked instead: how long
//! that stayed on, how much it carried and how it ended.
//!
//! Nothing says who it's from, what the servers are called or where they are,
//! or what was done over them. It goes through the VPN. What takes it is in
//! `collector/`.

use crate::settings::Settings;
use crate::{AppState, Status, data_dir, rank};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// Where it goes. Development builds can send elsewhere.
const COLLECTOR: &str = match option_env!("LEONIDA_COLLECTOR") {
    Some(url) => url,
    None => "https://leonida-collector.haghighi-parsa.workers.dev/v1",
};
const DAY: u64 = 24 * 3600;
const SERVERS: usize = 60;
const PICKS: usize = 40;

/// A server that was used. Kept on this device until it's sent.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
struct Pick {
    /// The server, as `rank::key` has it. It isn't sent.
    key: String,
    ended: u64,
    /// Where it was in the list, from 1, and how many there were.
    place: u32,
    of: u32,
    minutes: u64,
    /// None when it wasn't counted.
    megabytes: Option<u64>,
    /// 0 when it was turned off, 2 when another one followed, or as `LOST`.
    end: u8,
}

/// The server in use: when it began, and its place in the list then.
static NOW: Mutex<Option<(String, u64, u32, u32)>> = Mutex::new(None);
/// Bytes it carried that were counted for a panel before it ended.
static CARRIED: AtomicU64 = AtomicU64::new(0);
/// Why it's ending, when nobody asked for it: 1 when the server stopped
/// working, or 3 when this device has no internet.
pub static LOST: AtomicU8 = AtomicU8::new(0);

/// Who turned it off while it had a switch of its own stays out.
pub fn allowed(s: &Settings) -> bool {
    s.train_ai && s.intelligent() && !COLLECTOR.is_empty()
}

fn on(state: &AppState) -> bool {
    allowed(&state.data.lock().unwrap().settings)
}

/// Two digits are enough to learn from, and tell less apart.
fn rough(n: u64) -> u64 {
    let step = 10u64.pow(n.checked_ilog10().unwrap_or(0).saturating_sub(1));
    (n + step / 2) / step * step
}

/// A server was connected to.
pub fn began(state: &AppState, profile_id: &str) {
    let now = on(state).then(|| {
        let ranks = rank::ranks(state);
        let own = ranks.get(profile_id).copied();
        let place = own.map_or(0, |own| 1 + ranks.values().filter(|r| **r > own).count());
        let d = state.data.lock().unwrap();
        let p = d.profiles.iter().find(|p| p.id == profile_id)?;
        Some((rank::key(p), rank::now(), place as u32, ranks.len() as u32))
    });
    CARRIED.store(0, Ordering::SeqCst);
    *NOW.lock().unwrap() = now.flatten();
}

/// Whether the bytes of the connection in use are wanted once it ends.
pub fn counts(state: &AppState) -> bool {
    NOW.lock().unwrap().is_some() && on(state)
}

pub fn carried(bytes: u64) {
    CARRIED.fetch_add(bytes, Ordering::SeqCst);
}

/// It's over. `switching` when another one follows, and `counted` when its
/// bytes could be told.
pub fn ended(state: &AppState, switching: bool, counted: bool) {
    let lost = LOST.swap(0, Ordering::SeqCst);
    let Some((key, since, place, of)) = NOW.lock().unwrap().take() else {
        return;
    };
    let Ok(dir) = data_dir(state) else { return };
    if !on(state) || !matches!(*state.status.lock().unwrap(), Status::Connected { .. }) {
        return;
    }
    let now = rank::now();
    let mut picks = read(&dir);
    picks.push(Pick {
        key,
        ended: now,
        place,
        of,
        minutes: rough(now.saturating_sub(since) / 60),
        megabytes: counted.then(|| rough(CARRIED.load(Ordering::SeqCst) / 1_000_000)),
        end: match lost {
            0 if switching => 2,
            lost => lost,
        },
    });
    picks.retain(|p| now.saturating_sub(p.ended) < 2 * DAY);
    let extra = picks.len().saturating_sub(PICKS);
    picks.drain(..extra);
    if let Ok(text) = serde_json::to_vec(&picks) {
        let _ = std::fs::write(dir.join("picks.json"), text);
    }
}

fn read(dir: &Path) -> Vec<Pick> {
    std::fs::read(dir.join("picks.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Turned off: what wasn't sent goes.
pub fn forget(state: &AppState) {
    *NOW.lock().unwrap() = None;
    if let Ok(dir) = data_dir(state) {
        let _ = std::fs::remove_file(dir.join("picks.json"));
    }
}

/// Whether it's a day since the last time, or the clock was set back.
fn due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|last| now >= last + DAY || now < last)
}

/// In no order that says anything, with nothing that isn't needed. Those that
/// were used are always in it.
fn batch(
    mut servers: Vec<rank::Lately>,
    picks: &[Pick],
    now: u64,
    hour: f32,
    weekend: bool,
) -> Option<Value> {
    let used = |key: &str| picks.iter().any(|p| p.key == key);
    // What was seen once says nothing about what came of it.
    servers.retain(|s| s.events.len() > 1 || used(&s.key) && !s.events.is_empty());
    let mut random = vec![0u8; servers.len() * 4];
    getrandom::fill(&mut random).ok()?;
    let mut all: Vec<_> = random.chunks(4).zip(servers).collect();
    all.sort_by_key(|(r, s)| (!used(&s.key), *r));
    all.truncate(SERVERS);
    all.sort_by_key(|(r, _)| *r);
    if all.is_empty() {
        return None;
    }
    let picks: Vec<_> = picks
        .iter()
        .filter_map(|p| {
            let at = all.iter().position(|(_, s)| s.key == p.key)?;
            let ago = now.saturating_sub(p.ended) / 60;
            let mb = p.megabytes.map_or(-1, |mb| mb.min(9_999_999) as i64);
            let on = p.minutes.min(99_999);
            Some(json!([at, ago, p.place, p.of, on, mb, p.end]))
        })
        .collect();
    let servers: Vec<_> = all
        .into_iter()
        .map(|(_, s)| json!({ "p": s.protocol, "r": s.rank, "e": s.events }))
        .collect();
    Some(json!({
        "v": 1,
        "hour": (hour as u32).min(23),
        "weekend": weekend,
        "phone": cfg!(mobile),
        "servers": servers,
        "picks": picks,
    }))
}

/// For when a server was just seen to work, and for when this was just turned
/// on, which doesn't have to `settle`. `client` goes through the server.
pub async fn send(app: AppHandle, client: reqwest::Client, settle: bool) {
    let state = app.state::<AppState>();
    let Ok(dir) = data_dir(&state) else { return };
    let file = dir.join("sent.txt");
    let last = || std::fs::read_to_string(&file).ok()?.trim().parse().ok();
    if !on(&state) || !due(last(), rank::now()) {
        return;
    }
    if settle {
        // After the connection has settled, and not in its first moments.
        tokio::time::sleep(Duration::from_secs(20)).await;
    }
    // Another one may have gone meanwhile.
    let (before, now) = (last(), rank::now());
    if !due(before, now) {
        return;
    }
    let (hour, weekend) = crate::smart::clock();
    let (lately, picks) = (rank::lately(&state, 2 * DAY), read(&dir));
    let Some(batch) = batch(lately, &picks, now, hour, weekend) else {
        return;
    };
    // Turned off in this moment counts too.
    // Before it goes: twice the same is worse than none.
    if !on(&state) || std::fs::write(&file, now.to_string()).is_err() {
        return;
    }
    // The next one has only what comes after this.
    let _ = std::fs::remove_file(dir.join("picks.json"));
    let answer = client
        .post(COLLECTOR)
        .header("Content-Type", "application/json")
        .body(batch.to_string())
        .send()
        .await;
    // Without an answer it may still have come, so only what surely didn't is
    // for the next connection.
    let missed = match &answer {
        Ok(r) => !r.status().is_success(),
        Err(e) => e.is_connect(),
    };
    match &answer {
        Ok(r) => eprintln!("Help train AI: {}", r.status().as_u16()),
        Err(e) if e.is_timeout() => eprintln!("Help train AI: no answer in time"),
        Err(_) => eprintln!("Help train AI: couldn't reach the collector"),
    }
    if missed && on(&state) {
        let _ = match before {
            Some(t) => std::fs::write(&file, t.to_string()),
            None => std::fs::remove_file(&file),
        };
        let all = [picks, read(&dir)].concat();
        if let Ok(text) = serde_json::to_vec(&all) {
            let _ = std::fs::write(dir.join("picks.json"), text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_once_its_turned_off() {
        let mut s = Settings {
            sort_smart: true,
            ..Settings::default()
        };
        assert!(allowed(&s));
        s.train_ai = false;
        assert!(!allowed(&s));
    }

    #[test]
    fn once_a_day() {
        assert!(due(None, 5));
        assert!(!due(Some(1000), 1000 + DAY - 1));
        assert!(due(Some(1000), 1000 + DAY));
        assert!(due(Some(9_000_000), 1000));
    }

    #[test]
    fn says_only_what_is_needed() {
        let server = |key: &str, events: usize| rank::Lately {
            key: key.into(),
            protocol: 0,
            rank: 512,
            events: vec![json!([5, 0, 571]); events],
        };
        let used = |key: &str| Pick {
            key: key.into(),
            ended: 100_000 - 600,
            place: 3,
            of: 80,
            minutes: 45,
            megabytes: None,
            end: 1,
        };
        let one = |picks: &[Pick]| batch(vec![server("a", 1)], picks, 100_000, 3.5, false);
        assert!(one(&[]).is_none());
        assert!(one(&[used("a")]).is_some());
        let mut many: Vec<_> = (0..80).map(|i| server(&format!("secret{i}"), 64)).collect();
        many[70].protocol = 5;
        let picks = [used("gone"), used("secret70")];
        let b = batch(many, &picks, 100_000, 23.98, true).unwrap();
        let keys: Vec<_> = b.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["hour", "phone", "picks", "servers", "v", "weekend"]);
        assert_eq!(b["hour"], 23);
        let servers = b["servers"].as_array().unwrap();
        assert_eq!(servers.len(), SERVERS);
        let keys: Vec<_> = servers[0].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["e", "p", "r"]);
        let picks = b["picks"].as_array().unwrap();
        assert_eq!(picks.len(), 1);
        assert_eq!(servers[picks[0][0].as_u64().unwrap() as usize]["p"], 5);
        assert_eq!(
            picks[0].as_array().unwrap()[1..],
            json!([10, 3, 80, 45, -1, 1]).as_array().unwrap()[..]
        );
        // For collector/test.mjs, when it's to check a real one.
        if let Ok(file) = std::env::var("LEONIDA_TEST_BATCH") {
            std::fs::write(file, b.to_string()).unwrap();
        }
        assert!(!b.to_string().contains("secret"));
        assert!(b.to_string().len() < 64_000);
    }

    #[test]
    fn numbers_are_rough() {
        let all = [0, 7, 45, 123, 987, 15_449].map(rough);
        assert_eq!(all, [0, 7, 45, 120, 990, 15_000]);
    }
}
