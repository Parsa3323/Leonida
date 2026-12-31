//! Whether a page loads through each server. A ping only says that something
//! answers there: servers with an old config or an account that ran out answer
//! too, and let nothing through. Advanced server sorting tests this after the
//! pings, so those go last.
//!
//! One xray has all the servers, and the name a page is asked for with says
//! which of them it goes through.

use crate::profile::{Kind, Profile};
use crate::settings::Settings;
use crate::{engine, ways, wireguard, xray};
use base64::Engine as _;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Tested at the same time. A phone's network has less room.
const AT_ONCE: usize = if cfg!(mobile) { 24 } else { 48 };
/// For one server, and for all of them.
const EACH: Duration = Duration::from_secs(5);
const ALL: Duration = Duration::from_secs(12);

/// Only servers xray reaches by itself. WireGuard's ping already used its key.
pub fn can(p: &Profile) -> bool {
    p.kind != Kind::Openvpn
        && p.smart.is_none()
        && p.protocol != "newer"
        && !wireguard::is_link(&p.raw)
        && match ways::chain::parse(&p.raw) {
            Ok(links) => !links
                .iter()
                .any(|l| wireguard::is_link(l) || ways::is_link(l)),
            Err(_) => !ways::is_link(&p.raw),
        }
}

/// How long a page took through each, or that none came. Without those there
/// was no time for, and empty when nothing came through any, as that's more
/// likely this device's connection. `stop` says when to give up.
pub async fn test(
    servers: Vec<Profile>,
    settings: &Settings,
    dir: &Path,
    stop: impl Fn() -> bool,
) -> Vec<(String, Option<u32>)> {
    let mut found = Vec::new();
    let mut ways_out = Vec::new();
    for (i, p) in servers.iter().enumerate() {
        match outbounds(i, &p.raw, settings) {
            Some(o) => ways_out.push((i, o)),
            None => found.push((p.id.clone(), None)),
        }
    }
    let Some((trial, refused, port, password)) = start(ways_out, dir).await else {
        return Vec::new();
    };
    let mut left = (0..servers.len())
        .filter(|i| !refused.contains(i) && !found.iter().any(|(id, _)| *id == servers[*i].id));
    let password = Arc::new(password);
    let until = Instant::now() + ALL;
    let mut tests = tokio::task::JoinSet::new();
    let mut results = Vec::new();
    loop {
        while tests.len() < AT_ONCE
            && let Some(i) = left.next()
        {
            let password = password.clone();
            tests.spawn(async move { (i, through(port, i, &password).await) });
        }
        if tests.is_empty() || stop() {
            break;
        }
        let wait = until.saturating_duration_since(Instant::now());
        match tokio::time::timeout(wait.min(Duration::from_millis(500)), tests.join_next()).await {
            Ok(Some(Ok(done))) => results.push(done),
            Ok(_) => {}
            Err(_) if wait.is_zero() => break,
            Err(_) => {}
        }
    }
    drop(trial);
    if stop() || !results.iter().any(|(_, ms)| ms.is_some()) {
        return Vec::new();
    }
    found.extend(refused.into_iter().map(|i| (servers[i].id.clone(), None)));
    found.extend(
        results
            .into_iter()
            .map(|(i, ms)| (servers[i].id.clone(), ms)),
    );
    found
}

/// A server's own part of the config, under names only it has.
fn outbounds(i: usize, raw: &str, settings: &Settings) -> Option<Vec<Value>> {
    let mut settings = settings.clone();
    settings.share = false;
    settings.paired = None;
    let mut config = xray::config(raw, &settings).ok()?;
    let name = |tag: &str| match tag {
        "proxy" => format!("s{i}"),
        tag => format!("s{i}-{tag}"),
    };
    let mut all = Vec::new();
    for mut o in config["outbounds"].as_array_mut()?.drain(..) {
        let tag = o["tag"].as_str()?.to_string();
        if tag == "direct" || tag == "block" {
            continue;
        }
        o["tag"] = json!(name(&tag));
        if let Some(next) = o.pointer_mut("/streamSettings/sockopt/dialerProxy")
            && let Some(tag) = next.as_str().map(name)
        {
            *next = json!(tag);
        }
        all.push(o);
    }
    Some(all)
}

fn config(ways_out: &[(usize, Vec<Value>)], port: u16, password: &str) -> Value {
    let user = |i: usize| format!("s{i}");
    let accounts: Vec<Value> = ways_out
        .iter()
        .map(|(i, _)| json!({ "user": user(*i), "pass": password }))
        .collect();
    let rules: Vec<Value> = ways_out
        .iter()
        .map(|(i, _)| json!({ "type": "field", "user": [user(*i)], "outboundTag": user(*i) }))
        .collect();
    // First, so what fits no rule goes nowhere.
    let mut all = vec![json!({ "tag": "none", "protocol": "blackhole" })];
    all.extend(ways_out.iter().flat_map(|(_, o)| o.iter().cloned()));
    json!({
        "log": { "loglevel": "error" },
        "inbounds": [{ "listen": "127.0.0.1", "port": port, "protocol": "http",
            "settings": { "accounts": accounts } }],
        "outbounds": all,
        "routing": { "rules": rules }
    })
}

/// Ends its xray however the testing does.
struct Trial(Option<engine::Running>, PathBuf);

impl Drop for Trial {
    fn drop(&mut self) {
        let (running, log) = (self.0.take(), std::mem::take(&mut self.1));
        // Stopping it can take a moment.
        std::thread::spawn(move || {
            if let Some(r) = running {
                r.stop();
            }
            let _ = std::fs::remove_file(log);
        });
    }
}

/// Starts an xray with all of them, but those it refuses, which would keep it
/// from starting at all. Gives those too, its port and the password.
async fn start(
    mut ways_out: Vec<(usize, Vec<Value>)>,
    dir: &Path,
) -> Option<(Trial, Vec<usize>, u16, String)> {
    let dir = dir.to_path_buf();
    let started = tauri::async_runtime::spawn_blocking(move || {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).ok()?;
        let password: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let mut refused = Vec::new();
        std::fs::create_dir_all(&dir).ok()?;
        // Each try takes about half a second.
        for _ in 0..8 {
            if ways_out.is_empty() {
                return None;
            }
            let port = std::net::TcpListener::bind(("127.0.0.1", 0))
                .and_then(|l| l.local_addr())
                .ok()?
                .port();
            let file = dir.join(format!("try-{port}.json"));
            let log = dir.join(format!("try-{port}.log"));
            let started = std::fs::write(&file, config(&ways_out, port, &password).to_string())
                .map_err(|e| e.to_string())
                .and_then(|()| engine::start(&file, &log, &dir));
            // It has keys, and xray has read it by now.
            let _ = std::fs::remove_file(&file);
            let trial = Trial(started.ok(), log);
            if trial.0.is_some() {
                return Some((trial, refused, port, password));
            }
            let bad = std::fs::read_to_string(&trial.1)
                .ok()
                .and_then(|l| named(&l))?;
            ways_out.retain(|(i, _)| *i != bad);
            refused.push(bad);
        }
        None
    });
    started.await.ok().flatten()
}

/// The server xray's log says it can't use.
fn named(log: &str) -> Option<usize> {
    let tag = log.rsplit_once("with tag s")?.1;
    let end = tag.find(|c: char| !c.is_ascii_digit()).unwrap_or(tag.len());
    tag[..end].parse().ok()
}

/// How long a page took through this server, in milliseconds.
async fn through(port: u16, i: usize, password: &str) -> Option<u32> {
    let began = Instant::now();
    let [first, second] = crate::PAGES;
    let mut one = Box::pin(load(port, i, password, first));
    // The server can block one of them, so the other isn't far behind.
    let both = async {
        let quick = tokio::time::timeout(Duration::from_millis(1500), &mut one).await;
        match quick {
            Ok(Some(())) => return Some(()),
            Ok(None) => return load(port, i, password, second).await,
            Err(_) => {}
        }
        let other = load(port, i, password, second);
        tokio::pin!(other);
        tokio::select! {
            Some(()) = &mut one => Some(()),
            Some(()) = &mut other => Some(()),
            else => None,
        }
    };
    tokio::time::timeout(EACH, both).await.ok()??;
    Some(began.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
}

/// Asks xray for a page, by hand: a whole HTTP client for each of a few
/// hundred servers would be a lot for a phone.
async fn load(port: u16, i: usize, password: &str, page: &str) -> Option<()> {
    let host = page.strip_prefix("http://")?.split('/').next()?;
    let who = base64::prelude::BASE64_STANDARD.encode(format!("s{i}:{password}"));
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
    s.write_all(
        format!(
            "GET {page} HTTP/1.1\r\nHost: {host}\r\nProxy-Authorization: Basic {who}\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )
    .await
    .ok()?;
    // Like "HTTP/1.1 204 No Content".
    let mut start = [0u8; 12];
    s.read_exact(&mut start).await.ok()?;
    (start.starts_with(b"HTTP/1.") && start.ends_with(b" 204")).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-1111-1111-1111-111111111111";

    #[test]
    fn keeps_servers_apart() {
        let settings = Settings::default();
        let link = |host: &str| format!("vless://{ID}@{host}:443?type=tcp#A");
        let one = outbounds(0, &link("a.example"), &settings).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0]["tag"], "s0");
        assert!(outbounds(1, "vless://nothing", &settings).is_none());
        let c = config(&[(0, one.clone()), (4, one)], 1, "p");
        assert_eq!(c["outbounds"][0]["protocol"], "blackhole");
        assert_eq!(c["routing"]["rules"][1]["user"][0], "s4");
        assert_eq!(c["inbounds"][0]["settings"]["accounts"][1]["user"], "s4");
    }

    #[test]
    fn finds_the_one_xray_refuses() {
        let log = "Reading config\nFailed to start: x > infra/conf: failed to build outbound config with tag s12 > infra/conf: invalid \"password\": bad";
        assert_eq!(named(log), Some(12));
        assert_eq!(named(&log.replace("s12", "s3-hop-0")), Some(3));
        assert_eq!(named("panic"), None);
    }

    /// Servers from a file, one link a line: `LEONIDA_TEST_SERVERS=file cargo
    /// test through -- --ignored --nocapture`. Says which let a page through.
    #[test]
    #[ignore = "needs servers in a file"]
    fn real_servers() {
        let file = std::env::var("LEONIDA_TEST_SERVERS").unwrap();
        let links = std::fs::read_to_string(file).unwrap();
        let servers: Vec<Profile> = links
            .lines()
            .enumerate()
            .map(|(i, l)| {
                serde_json::from_value(json!({ "id": i.to_string(), "name": "", "raw": l,
                    "kind": "v2ray", "protocol": l.split(':').next() }))
                .unwrap()
            })
            .collect();
        let (n, began) = (servers.len(), Instant::now());
        let dir = std::env::temp_dir().join("leonida-through");
        let settings = Settings::default();
        let mut found = tauri::async_runtime::block_on(test(servers, &settings, &dir, || false));
        found.sort_by_key(|(id, _)| id.parse::<usize>().unwrap());
        println!("{n} servers in {:?}", began.elapsed());
        for (id, ms) in found.iter().take(12) {
            println!("{id}: {ms:?}");
        }
        let works = found.iter().filter(|f| f.1.is_some()).count();
        println!("{works} of {} tested work", found.len());
        assert!(works > 0);
    }
}
