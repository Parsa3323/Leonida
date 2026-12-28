//! Smart servers: one entry in Leonida that follows a flow the owner drew.
//! Leonida goes through it when someone connects, measuring from their own
//! device. The panel runs what's under "Every few minutes", like making a
//! new server when people's apps say they can't reach the old one.

use crate::flow::{Ask, Flow, Kind, Node, Pick, Ref, World, resolve};
use crate::{App, Error, Owner, Result, Shared, check_icon, fail, own, relay, tunnels, valid_name};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a new server is left alone, so people's apps can find it first.
const SETTLE: i64 = 600;

#[derive(Default)]
pub struct SmartState {
    pub wake: tokio::sync::Notify,
    /// How each smart server's timed part went last.
    last: Mutex<HashMap<i64, Last>>,
    /// The ones running now.
    busy: Mutex<HashSet<i64>>,
}

#[derive(Clone, Serialize)]
struct Last {
    at: i64,
    /// The blocks it went through.
    path: Vec<String>,
    /// What it did, or why it couldn't.
    notes: Vec<String>,
}

struct Panel<'a> {
    app: &'a App,
    smart: i64,
    notes: Mutex<Vec<String>>,
}

impl Panel<'_> {
    fn note(&self, text: String) {
        let mut n = self.notes.lock().unwrap();
        if n.len() < 20 {
            n.push(text);
        }
    }

    fn ids(&self, servers: &[Ref]) -> Vec<Option<i64>> {
        let made = self
            .app
            .db
            .lock()
            .unwrap()
            .made(self.smart)
            .unwrap_or_default();
        let now: HashMap<String, i64> = made.into_iter().map(|(n, (s, _))| (n, s)).collect();
        servers.iter().map(|r| resolve(r, &now)).collect()
    }

    /// The panel's own look at a server. What can't be tried without its key,
    /// like WireGuard elsewhere, counts as answering.
    async fn ping(&self, id: i64) -> Option<u32> {
        let server = self
            .app
            .db
            .lock()
            .unwrap()
            .servers()
            .ok()?
            .into_iter()
            .find(|s| s.id == id)?;
        if server.own.is_some() {
            return self.app.own.running().then_some(1);
        }
        if let Some(t) = server.tunnel {
            let up = self.app.tunnels.status.lock().unwrap();
            return up.get(&t).is_some_and(|s| s.running).then_some(1);
        }
        let start = Instant::now();
        let took = || start.elapsed().as_millis().min(u32::MAX as u128) as u32;
        if server.remote.is_some() {
            let status = self.app.remote.lock().unwrap();
            return (!matches!(status.get(&id), Some(crate::counting::Status::Failed(_))))
                .then_some(1);
        }
        if crate::is_subscription(&server.config) {
            return crate::remote_text(server.config.trim())
                .await
                .map(|_| took());
        }
        if relay::over_udp(&server.config) {
            return Some(1);
        }
        let (host, port) = relay::target(&server.config)?;
        let connect = tokio::net::TcpStream::connect((host.as_str(), port));
        match tokio::time::timeout(Duration::from_secs(5), connect).await {
            Ok(Ok(_)) => Some(took()),
            _ => None,
        }
    }

    async fn fastest(&self, servers: &[Ref]) -> Option<u32> {
        let mut best = None;
        for id in self.ids(servers).into_iter().flatten() {
            if let Some(ms) = self.ping(id).await {
                best = Some(best.map_or(ms, |b: u32| b.min(ms)));
            }
        }
        best
    }

    async fn try_make(&self, node: &Node) -> std::result::Result<(), String> {
        let Kind::Make {
            name,
            like,
            spec,
            from,
            to,
            people,
            minutes,
        } = &node.kind
        else {
            return Ok(());
        };
        let old = {
            let db = self.app.db.lock().unwrap();
            if db.settings().mode == "middle" {
                return Err("This panel doesn't host servers".into());
            }
            let old = db.made(self.smart).unwrap_or_default().remove(&node.id);
            if let Some((id, at)) = old
                && (crate::db::now() - at < SETTLE.max(i64::from(*minutes) * 60)
                    || !db.unreachable(id, *people, *minutes).unwrap_or(false))
            {
                drop(db);
                self.note(format!("Kept {}, which is new or still works", name.trim()));
                return Ok(());
            }
            old
        };
        let spec = match like {
            Some(server) => {
                let mut spec = self
                    .app
                    .db
                    .lock()
                    .unwrap()
                    .own_inbounds()
                    .map_err(|e| e.to_string())?
                    .into_iter()
                    .find(|i| i.server_id == *server)
                    .ok_or("The server it copies is gone")?
                    .spec;
                // Keys of its own, so the two can't be told to be the same.
                spec.private_key = String::new();
                spec.public_key = String::new();
                spec.short_ids = String::new();
                spec.server_key = String::new();
                spec.nobody_key = String::new();
                spec.link_port = None;
                spec
            }
            None => serde_json::from_value(spec.clone())
                .map_err(|_| "Choose what kind of server to make".to_string())?,
        };
        let id = own::create(self.app, name, *from..=*to, spec)
            .await
            .map_err(|e| e.1)?;
        self.app
            .db
            .lock()
            .unwrap()
            .set_made(self.smart, &node.id, id)
            .map_err(|e| e.to_string())?;
        refresh(self.app).map_err(|e| e.1)?;
        if let Some((old, _)) = old {
            crate::drop_server(self.app, old).await.map_err(|e| e.1)?;
            self.note(format!("Replaced {} with a new one", name.trim()));
        } else {
            self.note(format!("Made {}", name.trim()));
        }
        Ok(())
    }
}

impl World for Panel<'_> {
    async fn ask(&self, ask: &Ask) -> bool {
        match ask {
            Ask::Answers { servers, not } => self.fastest(servers).await.is_some() != *not,
            Ask::Ping { servers, op, ms } => match (self.fastest(servers).await, op) {
                (Some(took), crate::flow::Op::Under) => took < *ms,
                (Some(took), crate::flow::Op::Over) => took > *ms,
                (None, op) => *op == crate::flow::Op::Over,
            },
            Ask::Unreachable {
                servers,
                people,
                minutes,
            } => {
                let ids = self.ids(servers);
                let db = self.app.db.lock().unwrap();
                // One that isn't made yet can't be reached either.
                ids.into_iter().all(|id| {
                    id.is_none_or(|id| db.unreachable(id, *people, *minutes).unwrap_or(false))
                })
            }
            _ => false,
        }
    }
    async fn connect(&self, _: &[Ref], _: Pick) -> bool {
        false
    }
    async fn wait(&self, seconds: u32) {
        tokio::time::sleep(Duration::from_secs(seconds.into())).await;
    }
    async fn tell(&self, _: &str) {}
    async fn make(&self, node: &Node) -> bool {
        match self.try_make(node).await {
            Ok(()) => true,
            Err(why) => {
                self.note(why);
                false
            }
        }
    }
}

/// Goes through one timed start of a smart server.
async fn run_once(app: &App, id: i64, flow: &Flow, start: &str) {
    if !app.smart.busy.lock().unwrap().insert(id) {
        return;
    }
    let world = Panel {
        app,
        smart: id,
        notes: Mutex::default(),
    };
    let ran = flow.run(start, &world).await;
    let last = Last {
        at: crate::db::now(),
        path: ran.path,
        notes: world.notes.into_inner().unwrap(),
    };
    app.smart.last.lock().unwrap().insert(id, last);
    app.smart.busy.lock().unwrap().remove(&id);
}

/// Runs the timed parts for as long as the panel runs.
pub async fn run(app: Shared) {
    let mut ran: HashMap<(i64, String), Instant> = HashMap::new();
    loop {
        let flows = app.db.lock().unwrap().flows().unwrap_or_default();
        let hosting = app.db.lock().unwrap().settings().mode != "middle";
        let mut seen = HashSet::new();
        for (id, flow) in flows {
            // One left unfinished, or that the panel's mode rules out now.
            if flow.timers().is_empty() || flow.check(hosting).is_err() {
                continue;
            }
            for (node, minutes) in flow.timers() {
                let key = (id, node.id.clone());
                seen.insert(key.clone());
                let every = Duration::from_secs(u64::from(minutes) * 60);
                // The first time comes a full turn after the panel starts or
                // the block is added, when the servers are up.
                let last = *ran.entry(key.clone()).or_insert_with(Instant::now);
                if last.elapsed() < every {
                    continue;
                }
                ran.insert(key, Instant::now());
                let (app, flow, start) = (app.clone(), flow.clone(), node.id.clone());
                tokio::spawn(async move { run_once(&app, id, &flow, &start).await });
            }
        }
        ran.retain(|k, _| seen.contains(k));
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(10)) => {}
            _ = app.smart.wake.notified() => {}
        }
    }
}

// The owner's page

#[derive(Deserialize)]
pub struct New {
    name: String,
    #[serde(default)]
    icon: String,
    /// Works only in Leonida, disguised.
    #[serde(default)]
    only: bool,
    /// Makes the servers for it too, one for each way in.
    #[serde(default)]
    make: bool,
}

/// Brings links, xray and people's lists in step with the smart servers.
pub fn refresh(app: &App) -> Result<()> {
    own::sync_links(app)?;
    app.own.wake.notify_one();
    app.changed();
    Ok(())
}

/// Ports to try for a server the panel makes by itself, best first.
const ANY: std::ops::RangeInclusive<u16> = 20100..=60000;

/// Makes the servers of a LeoRay, in the order Leonida tries them:
/// WireGuard, the fastest, where this machine can run it; Hysteria 2 for bad
/// lines; and VLESS for networks that only let the web through.
async fn make_ways(app: &App, name: &str, only: bool) -> Result<Vec<i64>> {
    let named = |way: &str| {
        let short: String = name.chars().take(40).collect();
        format!("{short} {way}")
    };
    let mut ways = Vec::new();
    // WireGuard can't be disguised, so it would give the others away.
    if !only && tunnels::ready() {
        let made = [51820, 51821, 41820].into_iter().find_map(|port| {
            tunnels::create(
                app,
                "wireguard",
                &named("WireGuard"),
                port,
                Default::default(),
            )
            .ok()
        });
        ways.extend(made);
    }
    let hysteria = json!({ "protocol": "hysteria2", "alpn": "h3", "sniffing": true });
    let vless = json!({
        "protocol": "vless", "transport": "raw", "security": "reality",
        "flow": "xtls-rprx-vision", "fingerprint": "chrome", "sniffing": true,
    });
    let mut why = None;
    for (way, spec) in [("Hysteria 2", hysteria), ("VLESS", vless)] {
        let spec: own::Spec = serde_json::from_value(spec).unwrap_or_default();
        // The web's own port gets through the most networks.
        let made = match own::create(app, &named(way), 443..=443, spec.clone()).await {
            Ok(id) => Ok(id),
            Err(_) => own::create(app, &named(way), ANY, spec).await,
        };
        match made {
            Ok(id) => ways.push(id),
            Err(e) => why = Some(e),
        }
    }
    match why {
        Some(why) => {
            for id in ways {
                let _ = crate::drop_server(app, id).await;
            }
            Err(why)
        }
        None => Ok(ways),
    }
}

fn gone() -> Error {
    fail(StatusCode::NOT_FOUND, "That smart server is gone")
}

/// A new one starts with the two blocks every flow has.
pub async fn add(State(app): State<Shared>, _: Owner, Json(x): Json<New>) -> Result<Json<Value>> {
    if !valid_name(&x.name) {
        return Err(fail(StatusCode::BAD_REQUEST, "Give the server a name"));
    }
    let icon = check_icon(&x.icon)?;
    let ways = if x.make {
        if app.db.lock().unwrap().settings().mode == "middle" {
            return Err(fail(
                StatusCode::BAD_REQUEST,
                "This panel doesn't host servers",
            ));
        }
        make_ways(&app, x.name.trim(), x.only).await?
    } else {
        Vec::new()
    };
    let how = if x.make { "listed" } else { "fastest" };
    let flow: Flow = serde_json::from_value(json!({
        "nodes": [
            { "id": "start", "x": 0, "y": 0, "type": "connected" },
            { "id": "connect", "x": 320, "y": 0, "type": "connect", "servers": ways, "how": how },
        ],
        "edges": [{ "from": "start", "out": "next", "to": "connect" }],
    }))
    .unwrap_or_default();
    let id = {
        let mut db = app.db.lock().unwrap();
        let id = db.add_smart(x.name.trim(), &icon, &flow)?;
        db.set_only(id, x.only)?;
        db.set_flow(id, &flow)?;
        id
    };
    refresh(&app)?;
    Ok(Json(json!({ "id": id })))
}

pub async fn get(State(app): State<Shared>, _: Owner, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db.lock().unwrap();
    let flow = db.flow(id).ok_or_else(gone)?;
    let made: HashMap<String, i64> = db.made(id)?.into_iter().map(|(n, (s, _))| (n, s)).collect();
    let last = app.smart.last.lock().unwrap().get(&id).cloned();
    Ok(Json(json!({ "flow": flow, "made": made, "last": last })))
}

#[derive(Deserialize)]
pub struct Change {
    flow: Flow,
}

pub async fn update(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
    Json(x): Json<Change>,
) -> Result<Response> {
    let wrong = |node: Option<String>, why: String| {
        Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": why, "node": node })),
        )
            .into_response())
    };
    {
        let mut db = app.db.lock().unwrap();
        db.flow(id).ok_or_else(gone)?;
        if let Err((node, why)) = x.flow.check(db.settings().mode != "middle") {
            return wrong(node, why);
        }
        let servers = db.servers()?;
        for n in &x.flow.nodes {
            for r in n.kind.servers() {
                if let Ref::Id(s) = r
                    && !servers.iter().any(|v| v.id == s && !v.smart)
                {
                    return wrong(
                        Some(n.id.clone()),
                        "One of this block's servers is gone. Choose another".into(),
                    );
                }
            }
        }
        // A server with one person's key can't reach more people this way.
        if let Some((name, node)) = db.single_shared(id, &x.flow)? {
            return wrong(
                Some(node),
                format!("{name} is for one person, and more than one would get it here"),
            );
        }
        db.set_flow(id, &x.flow)?;
    }
    refresh(&app)?;
    app.smart.wake.notify_one();
    Ok(Json(json!({})).into_response())
}

#[derive(Deserialize)]
pub struct Only {
    only: bool,
}

/// Has it work only in Leonida, disguised, or in other apps too.
pub async fn set_only(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
    Json(x): Json<Only>,
) -> Result<Json<Value>> {
    {
        let db = app.db.lock().unwrap();
        db.flow(id).ok_or_else(gone)?;
        db.set_only(id, x.only)?;
    }
    refresh(&app)?;
    Ok(Json(json!({})))
}

/// Runs the timed parts now, to see what they do.
pub async fn try_now(
    State(app): State<Shared>,
    _: Owner,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    let (flow, hosting) = {
        let db = app.db.lock().unwrap();
        (
            db.flow(id).ok_or_else(gone)?,
            db.settings().mode != "middle",
        )
    };
    if let Err((_, why)) = flow.check(hosting) {
        return Err(fail(StatusCode::BAD_REQUEST, &why));
    }
    if app.smart.busy.lock().unwrap().contains(&id) {
        return Err(fail(StatusCode::CONFLICT, "It's running already"));
    }
    let app2 = app.clone();
    // On its own, so closing the page doesn't stop it halfway.
    let ran = tokio::spawn(async move {
        for (node, _) in flow.timers() {
            run_once(&app2, id, &flow, &node.id).await;
        }
    });
    let _ = ran.await;
    let last = app.smart.last.lock().unwrap().get(&id).cloned();
    Ok(Json(json!({ "last": last })))
}

// From Leonida

#[derive(Deserialize)]
struct Tried {
    server: i64,
    /// None when it didn't answer.
    ms: Option<u32>,
}

#[derive(Deserialize)]
pub struct Report {
    tried: Vec<Tried>,
}

/// Leonida says which servers it could reach from where the person is, once
/// it's online.
pub async fn report(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(r): Json<Report>,
) -> Result<Json<Value>> {
    let (user, _, _) = crate::client(&app, &headers)?;
    let db = app.db.lock().unwrap();
    let theirs = db.assigned(user)?;
    for t in r.tried.iter().take(200) {
        if theirs.contains(&t.server) {
            db.note_reach(t.server, user, t.ms)?;
        }
    }
    Ok(Json(json!({})))
}
