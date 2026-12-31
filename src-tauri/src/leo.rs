//! Gets the model that suits this device once Leonida opens, in the background.
//! Not over mobile data or a VPN.
//!
//! Each version of Leonida knows the hash of its own model. When that isn't the
//! one that's here, after an update, the new one is downloaded next to it. The
//! old one is used until the new one has the right hash and can be read, and
//! stays if any of that fails. What's cut off, by the internet or by the system
//! ending Leonida, goes on from where it was, also after starting again.

use crate::rank::Size;
use crate::{AppState, data_dir};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

/// More than any model of ours, so a wrong answer can't fill the disk.
const LARGEST: u64 = 20_000_000;

/// What the options that use it say.
#[derive(Clone, Default, PartialEq, Serialize)]
pub struct Getting {
    name: &'static str,
    /// One that works is here, maybe an older one.
    here: bool,
    /// This version's own is here.
    newest: bool,
    percent: u64,
    /// What it waits for: "mobile" or "vpn" to end, or the "internet".
    waits: Option<&'static str>,
    /// Why it isn't here, when trying again right away wouldn't help.
    error: Option<&'static str>,
}

struct Now {
    running: bool,
    /// Asked for once more while it was running.
    again: bool,
    failed: Option<Instant>,
    is: Option<Getting>,
}

static NOW: Mutex<Now> = Mutex::new(Now {
    running: false,
    again: false,
    failed: None,
    is: None,
});
/// It should be tried again right away.
static WAKE: Notify = Notify::const_new();
/// Before asking again for what couldn't be had.
const LATER: Duration = Duration::from_secs(600);

#[derive(Debug, PartialEq)]
enum Stop {
    /// It shouldn't go on over this network.
    Changed,
    /// It may work in a moment.
    CutOff,
    Damaged,
    No(&'static str),
}

/// How far it is, for a page that was just opened.
#[tauri::command]
pub fn model_state() -> Option<Getting> {
    NOW.lock().unwrap().is.clone()
}

#[tauri::command]
pub fn get_model(app: AppHandle) {
    start(&app);
}

/// Leo-v1.5, or Leo-v1.5-flash on a device with little memory or few cores.
pub fn best() -> Size {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    suits(memory(), cores)
}

fn suits(megabytes: Option<u64>, cores: usize) -> Size {
    // A phone sold with 4 GB says a bit less.
    if megabytes.is_some_and(|m| m < 3400) || cores < 4 {
        Size::Flash
    } else {
        Size::Base
    }
}

/// All of the device's memory, in MB, where the system says it in a file.
/// Computers without one are told apart by their cores.
fn memory() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kb = text.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    let kb: u64 = kb.trim().trim_end_matches("kB").trim().parse().ok()?;
    Some(kb / 1024)
}

/// Sees to it that the model is here. For when Leonida opens or is looked at
/// again, and when the network changes or the VPN ends.
pub fn start(app: &AppHandle) {
    let mut now = NOW.lock().unwrap();
    if now.running {
        now.again = true;
        WAKE.notify_one();
        return;
    }
    if now.is.as_ref().is_some_and(|is| is.newest)
        || now.failed.is_some_and(|at| at.elapsed() < LATER)
    {
        return;
    }
    now.running = true;
    tauri::async_runtime::spawn(run(app.clone()));
}

/// Whether this device's internet is a VPN or mobile data now.
fn held(app: &AppHandle) -> Option<&'static str> {
    if connected(app) {
        return Some("vpn");
    }
    #[cfg(target_os = "android")]
    return crate::mobile::network();
    #[cfg(desktop)]
    crate::ways::nets::held()
}

fn connected(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let now = state.status.lock().unwrap();
    !matches!(*now, crate::Status::Disconnected)
}

/// Both options go on once, when the model is here for the first time. After
/// that they're the user's.
fn turn_on(app: &AppHandle) {
    let state = app.state::<AppState>();
    {
        let s = &mut state.data.lock().unwrap().settings;
        if s.leo_came {
            return;
        }
        (s.leo_came, s.sort_smart, s.both_smart) = (true, true, true);
    }
    state.save();
    let _ = app.emit("settings", ());
}

fn tell(app: &AppHandle, is: Getting) {
    let mut now = NOW.lock().unwrap();
    if now.is.as_ref() != Some(&is) {
        now.is = Some(is.clone());
        drop(now);
        let _ = app.emit("model", is);
    }
}

async fn run(app: AppHandle) {
    let state = app.state::<AppState>();
    let size = best();
    let is = |here, newest, percent, waits, error| Getting {
        name: match size {
            Size::Flash => "Leo-v1.5-flash",
            Size::Lite => "Leo-v1.5-lite",
            Size::Base => "Leo-v1.5",
        },
        here,
        newest,
        percent,
        waits,
        error,
    };
    // Ends it, unless it was asked for at the last moment.
    let ends = |failed: bool| {
        let mut now = NOW.lock().unwrap();
        now.failed = failed.then(Instant::now);
        now.running = now.again && !failed;
        !now.running
    };
    let (mut tries, mut damaged, mut far) = (0, false, 0);
    loop {
        NOW.lock().unwrap().again = false;
        let Ok(dir) = data_dir(&state) else {
            tell(
                &app,
                is(false, false, 0, None, Some("There's no place for it")),
            );
            ends(true);
            return;
        };
        carry_over(&dir);
        clean(&dir, size);
        let file = dir.join(size.file());
        let whole = std::fs::read(&file)
            .is_ok_and(|file| hex(Sha256::new_with_prefix(&file)) == size.hash());
        if whole {
            turn_on(&app);
            tell(&app, is(true, true, 100, None, None));
            if ends(false) {
                return;
            }
            continue;
        }
        let here = size.usable(&dir).is_some_and(|f| crate::rank::works(&f));
        let asks = app.clone();
        let why = tauri::async_runtime::spawn_blocking(move || held(&asks)).await;
        if let Some(why) = why.ok().flatten() {
            tell(&app, is(here, false, far, Some(why), None));
            if ends(false) {
                return;
            }
            continue;
        }
        let part = dir.join(size.part());
        let so_far = Mutex::new(far);
        let got = fetch(
            &format!("{}/{}", crate::rank::FROM, size.online()),
            &part,
            &size.hash(),
            || !connected(&app),
            |percent| {
                *so_far.lock().unwrap() = percent;
                tell(&app, is(here, false, percent, None, None));
            },
        )
        .await;
        far = *so_far.lock().unwrap();
        let why = match got {
            Ok(()) if !crate::rank::works(&part) => {
                let _ = std::fs::remove_file(&part);
                "It can't be read"
            }
            // All at once, so there's always a whole one.
            Ok(()) => match std::fs::rename(&part, &file) {
                Ok(()) => {
                    crate::rank::replaced();
                    continue;
                }
                Err(_) => "Couldn't save it",
            },
            Err(Stop::Changed) => continue,
            Err(Stop::CutOff) => {
                tell(&app, is(here, false, far, Some("internet"), None));
                // Soon at first, then less and less.
                let wait = Duration::from_secs([3, 10, 30, 60, 300][tries.min(4)]);
                tries += 1;
                if tokio::time::timeout(wait, WAKE.notified()).await.is_ok() {
                    tries = 0;
                }
                continue;
            }
            Err(Stop::Damaged) if !damaged => {
                damaged = true;
                continue;
            }
            Err(Stop::Damaged) => "The download was damaged",
            Err(Stop::No(why)) => why,
        };
        tell(&app, is(here, false, 0, None, Some(why)));
        ends(true);
        return;
    }
}

/// Leo-v1's files get the new name. They're used until Leo-v1.5 is here, and
/// one that's already the same as it doesn't have to be downloaded.
fn carry_over(dir: &Path) {
    for size in Size::ALL {
        let old = dir.join(size.file().replace("-v1.5", "-v1"));
        if !old.exists() {
            continue;
        }
        let new = dir.join(size.file());
        let _ = if new.exists() {
            std::fs::remove_file(old)
        } else {
            std::fs::rename(old, new)
        };
    }
}

/// What was begun of another one goes, as it isn't wanted anymore.
fn clean(dir: &Path, size: Size) {
    let _ = std::fs::remove_file(dir.join("model.part"));
    for other in Size::ALL.into_iter().filter(|m| *m != size) {
        let _ = std::fs::remove_file(dir.join(other.part()));
    }
}

fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Goes on with what's in `part`. Done only once it has exactly this hash.
async fn fetch(
    url: &str,
    part: &Path,
    wanted: &str,
    still: impl Fn() -> bool,
    tell: impl Fn(u64),
) -> Result<(), Stop> {
    let path = part.to_path_buf();
    let read = tauri::async_runtime::spawn_blocking(move || {
        let (mut hash, mut had) = (Sha256::new(), 0u64);
        if let Ok(mut f) = std::fs::File::open(path) {
            let mut some = vec![0; 1 << 16];
            while let Ok(n @ 1..) = f.read(&mut some) {
                hash.update(&some[..n]);
                had += n as u64;
            }
        }
        (hash, had)
    });
    let (mut hash, mut had) = read.await.map_err(|_| Stop::CutOff)?;
    // Leonida was ended just before it was put in place.
    if had > 0 && hex(hash.clone()) == wanted {
        return Ok(());
    }
    let client = crate::trusting(reqwest::Client::builder())
        .user_agent(concat!("Leonida/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| Stop::CutOff)?;
    let mut ask = client.get(url);
    if had > 0 {
        ask = ask.header("Range", format!("bytes={had}-"));
    }
    let mut res = ask.send().await.map_err(|_| Stop::CutOff)?;
    match res.status().as_u16() {
        200 | 206 => {}
        404 | 410 => return Err(Stop::No("It isn't online yet")),
        // There's no more of it than what's here, which isn't right.
        416 => {
            let _ = std::fs::remove_file(part);
            return Err(Stop::Damaged);
        }
        _ => return Err(Stop::CutOff),
    }
    let goes_on = res.status().as_u16() == 206
        && res
            .headers()
            .get("content-range")
            .and_then(|r| r.to_str().ok())
            .is_some_and(|r| r.starts_with(&format!("bytes {had}-")));
    if !goes_on {
        if res.status().as_u16() == 206 {
            let _ = std::fs::remove_file(part);
            return Err(Stop::Damaged);
        }
        (hash, had) = (Sha256::new(), 0);
    }
    let whole = (had + res.content_length().unwrap_or(0)).max(1);
    if whole > LARGEST {
        return Err(Stop::No("It's too large"));
    }
    const FULL: Stop = Stop::No("There's no room for it");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(goes_on)
        .truncate(!goes_on)
        .open(part)
        .map_err(|_| FULL)?;
    let percent = |had: u64| (had * 100 / whole).min(100);
    tell(percent(had));
    while let Some(bytes) = res.chunk().await.map_err(|_| Stop::CutOff)? {
        if !still() {
            return Err(Stop::Changed);
        }
        had += bytes.len() as u64;
        if had > LARGEST {
            return Err(Stop::No("It's too large"));
        }
        hash.update(&bytes);
        file.write_all(&bytes).map_err(|_| FULL)?;
        tell(percent(had));
    }
    file.sync_all().map_err(|_| FULL)?;
    if had < whole {
        return Err(Stop::CutOff);
    }
    if hex(hash) != wanted {
        drop(file);
        let _ = std::fs::remove_file(part);
        return Err(Stop::Damaged);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Gives what's asked for, though the first answers end early.
    async fn server(body: Vec<u8>, ends: Vec<usize>, ranges: bool) -> (String, Asked) {
        let asked = Asked::default();
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/m", l.local_addr().unwrap());
        let seen = asked.clone();
        tokio::spawn(async move {
            let mut ends = ends.into_iter();
            while let Ok((mut c, _)) = l.accept().await {
                let mut b = [0; 4096];
                let n = c.read(&mut b).await.unwrap();
                let text = String::from_utf8_lossy(&b[..n]).to_lowercase();
                let from = text.split("range: bytes=").nth(1).map_or(0, |r| {
                    r.split('-').next().unwrap().parse::<usize>().unwrap()
                });
                seen.lock().unwrap().push(from);
                let from = if ranges { from } else { 0 };
                let rest = &body[from..];
                let head = if from > 0 {
                    let (last, all) = (body.len() - 1, body.len());
                    format!("206 Partial Content\r\nContent-Range: bytes {from}-{last}/{all}")
                } else {
                    "200 OK".into()
                };
                let head = format!("HTTP/1.1 {head}\r\nContent-Length: {}\r\n\r\n", rest.len());
                let _ = c.write_all(head.as_bytes()).await;
                let _ = c
                    .write_all(&rest[..ends.next().unwrap_or(rest.len())])
                    .await;
            }
        });
        (url, asked)
    }
    type Asked = std::sync::Arc<Mutex<Vec<usize>>>;

    #[test]
    fn the_old_one_stays_until_the_new_one_is_here() {
        let dir = std::env::temp_dir().join(format!("leonida-leo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("leo-v1.model"), "old").unwrap();
        std::fs::write(dir.join("leo-v1-flash.model"), "old").unwrap();
        std::fs::write(dir.join("leo-v1.5-flash.model"), "new").unwrap();
        carry_over(&dir);
        let read = |f| std::fs::read_to_string(dir.join(f)).ok();
        assert_eq!(read("leo-v1.5.model").as_deref(), Some("old"));
        assert_eq!(read("leo-v1.5-flash.model").as_deref(), Some("new"));
        assert!(read("leo-v1.model").is_none() && read("leo-v1-flash.model").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn suits_the_device() {
        assert_eq!(suits(Some(1900), 8), Size::Flash);
        assert_eq!(suits(Some(3600), 8), Size::Base);
        assert_eq!(suits(Some(11_000), 8), Size::Base);
        assert_eq!(suits(None, 2), Size::Flash);
        assert_eq!(suits(None, 16), Size::Base);
    }

    #[tokio::test]
    async fn goes_on_where_it_stopped() {
        let _alone = crate::critical::ALONE.lock().await;
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let dir = std::env::temp_dir().join(format!("leo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let body: Vec<u8> = (0..300_000u32).map(|i| (i * 7 / 3) as u8).collect();
        let hash = hex(Sha256::new_with_prefix(&body));
        let get = async |url: &str, part: &Path, hash: &str| {
            fetch(url, part, hash, || true, |_| {}).await
        };

        // Cut off, then the rest of it.
        let part = dir.join("a");
        let (url, asked) = server(body.clone(), vec![100_000], true).await;
        assert_eq!(get(&url, &part, &hash).await, Err(Stop::CutOff));
        let had = std::fs::read(&part).unwrap().len();
        assert_eq!(had, 100_000);
        assert_eq!(get(&url, &part, &hash).await, Ok(()));
        assert_eq!(*asked.lock().unwrap(), [0, had]);
        assert_eq!(std::fs::read(&part).unwrap(), body);
        // It's all here already, so nothing is asked for.
        assert_eq!(get(&url, &part, &hash).await, Ok(()));
        assert_eq!(asked.lock().unwrap().len(), 2);

        // One that can't go on sends all of it again.
        let part = dir.join("b");
        let (url, _) = server(body.clone(), vec![50_000], false).await;
        assert_eq!(get(&url, &part, &hash).await, Err(Stop::CutOff));
        assert_eq!(get(&url, &part, &hash).await, Ok(()));
        assert_eq!(std::fs::read(&part).unwrap(), body);

        // What was here isn't from this file: it goes, and the next is right.
        let part = dir.join("c");
        std::fs::write(&part, [9; 1000]).unwrap();
        let (url, _) = server(body.clone(), vec![], true).await;
        assert_eq!(get(&url, &part, &hash).await, Err(Stop::Damaged));
        assert!(!part.exists());
        assert_eq!(get(&url, &part, &hash).await, Ok(()));

        // Another one was picked.
        let part = dir.join("d");
        let stopped = fetch(&url, &part, &hash, || false, |_| {}).await;
        assert_eq!(stopped, Err(Stop::Changed));
        let _ = std::fs::remove_dir_all(dir);
    }
}
