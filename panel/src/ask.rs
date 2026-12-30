//! What happens when the panel is missing a critical update: it installs on
//! its own, someone is asked first, or nothing, as the owner chose.
//!
//! Asked are the panel's admins: users with that role, on their own device,
//! through the Leonida they're signed in to. An answer only counts
//!
//! - with a session of someone who is an admin at that moment,
//! - for the question that's open now, by its random id, once,
//! - and it's only yes or no. What's installed is what the panel found and
//!   checked itself, so no answer can make it run anything else.
//!
//! Over plain http a session could be read on the way, so there nobody is
//! asked. When no admin can be reached, the owner's browsers are told.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum_extra::extract::CookieJar;
use http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{App, Result, Shared, client, db, fail, owner, push, random_hex, update};

/// Admins' devices have this long to show it before the browsers are told.
const SHOWN_WITHIN: i64 = 5 * 60;
/// And this long to answer it.
const ANSWERED_WITHIN: i64 = 3600;
/// Browsers are told again this often, while it's still open.
const AGAIN: i64 = 6 * 3600;
/// After something went wrong, it waits this long.
const REST: i64 = 10 * 60;

struct Ask {
    id: String,
    version: String,
    made: i64,
    /// The admins whose device showed it.
    shown: HashSet<i64>,
    /// When browsers were last told.
    told: i64,
}

#[derive(Default)]
struct Inner {
    ask: Option<Ask>,
    /// The version someone said yes to.
    approved: Option<String>,
    /// What went wrong last, and when.
    failed: Option<(String, i64)>,
    installing: bool,
}

#[derive(Default)]
pub struct AskState {
    inner: Mutex<Inner>,
    pub wake: tokio::sync::Notify,
}

impl AskState {
    /// Whether a question is open now.
    pub fn open(&self) -> bool {
        self.inner.lock().unwrap().ask.is_some()
    }
}

/// A session is only safe from others on the network over https, or on the
/// same computer.
pub fn private(address: &str) -> bool {
    let a = address.trim().to_ascii_lowercase();
    if a.starts_with("https://") {
        return true;
    }
    let Some(rest) = a.strip_prefix("http://") else {
        return false;
    };
    let host = match rest.strip_prefix('[') {
        Some(six) => six.split(']').next().unwrap_or_default(),
        None => rest.split(['/', ':']).next().unwrap_or_default(),
    };
    ["localhost", "127.0.0.1", "::1"].contains(&host)
}

#[derive(Debug, PartialEq)]
enum Why {
    NoAdmin,
    NoHttps,
    NotShown,
    NoAnswer,
}

/// Why the browsers have to be told, or none while an admin has it.
fn unreached(ask: &Ask, admins: i64, address: &str, now: i64) -> Option<Why> {
    if admins == 0 {
        Some(Why::NoAdmin)
    } else if !private(address) {
        Some(Why::NoHttps)
    } else if ask.shown.is_empty() {
        (now - ask.made >= SHOWN_WITHIN).then_some(Why::NotShown)
    } else {
        (now - ask.made >= ANSWERED_WITHIN).then_some(Why::NoAnswer)
    }
}

impl Why {
    fn words(&self) -> &'static str {
        match self {
            Why::NoAdmin => "No admin is signed in to Leonida",
            Why::NoHttps => "Admins are only asked when the panel's address starts with https://",
            Why::NotShown => "No admin's Leonida has shown it yet",
            Why::NoAnswer => "No admin has answered yet",
        }
    }
}

/// Someone said no to this version, so they aren't asked about it again.
fn refused(last: &str, version: &str) -> bool {
    serde_json::from_str::<Value>(last)
        .is_ok_and(|l| l["version"] == version && l["update"] == false)
}

pub async fn run(app: Shared) {
    if !update::supported() {
        return;
    }
    loop {
        step(&app).await;
        tokio::select! {
            () = app.ask.wake.notified() => {}
            () = tokio::time::sleep(Duration::from_secs(20)) => {}
        }
    }
}

async fn step(app: &App) {
    let Some(version) = update::critical() else {
        app.ask.inner.lock().unwrap().ask = None;
        return;
    };
    let (settings, last, admins) = {
        let db = app.db.lock().unwrap();
        (db.settings(), db.critical_last(), db.admins_in_reach())
    };
    let now = db::now();
    let (approved, resting) = {
        let s = app.ask.inner.lock().unwrap();
        (
            s.approved.as_deref() == Some(&version),
            s.failed.as_ref().is_some_and(|(_, at)| now - at < REST),
        )
    };
    let install = approved || settings.critical == "install";
    let state = update::state();
    let ready = state.ready.as_deref() == Some(&version);
    if (install || settings.critical_download) && !ready && !state.busy && !resting {
        if let Err(e) = update::download().await {
            wrong(app, e);
        }
        app.ask.wake.notify_one();
        return;
    }
    if install && ready && !resting {
        // Asking again if this doesn't work out, even after a yes.
        match update::install() {
            Ok(v) => {
                println!("Installing critical update {v}");
                let mut s = app.ask.inner.lock().unwrap();
                (s.ask, s.approved, s.failed, s.installing) = (None, None, None, true);
                drop(s);
                update::restart();
            }
            Err(e) => wrong(app, e),
        }
        return;
    }
    if settings.critical != "warn" || approved || refused(&last, &version) {
        app.ask.inner.lock().unwrap().ask = None;
        return;
    }
    let tell = {
        let mut s = app.ask.inner.lock().unwrap();
        if s.ask.as_ref().is_none_or(|a| a.version != version) {
            s.ask = Some(Ask {
                id: random_hex(16),
                version: version.clone(),
                made: now,
                shown: HashSet::new(),
                told: 0,
            });
        }
        let ask = s.ask.as_mut().unwrap();
        let tell =
            unreached(ask, admins, &settings.address, now).is_some() && now - ask.told >= AGAIN;
        if tell {
            ask.told = now;
        }
        tell
    };
    if tell {
        tell_browsers(app).await;
    }
}

fn wrong(app: &App, e: String) {
    eprintln!("Critical update: {e}");
    let mut s = app.ask.inner.lock().unwrap();
    s.failed = Some((e, db::now()));
    s.approved = None;
}

/// Wakes the panel's worker in every browser that wants it. Says how many
/// were reached.
async fn tell_browsers(app: &App) -> usize {
    let (key, all) = {
        let db = app.db.lock().unwrap();
        (push::key(&db), db.push_endpoints().unwrap_or_default())
    };
    let Ok(key) = key else { return 0 };
    let mut reached = 0;
    for endpoint in all {
        match push::send(&key, &endpoint).await {
            push::Sent::Yes => reached += 1,
            push::Sent::Gone => {
                let _ = app.db.lock().unwrap().remove_push(&endpoint);
            }
            push::Sent::No(e) => eprintln!("Browser notification: {e}"),
        }
    }
    reached
}

/// For the owner's page: the question that's open, and who was reached.
pub fn view(app: &App) -> Value {
    let (address, admins, last, browsers) = {
        let db = app.db.lock().unwrap();
        (
            db.settings().address,
            db.admins_in_reach(),
            db.critical_last(),
            db.push_endpoints().map(|p| p.len()).unwrap_or(0),
        )
    };
    let s = app.ask.inner.lock().unwrap();
    let ask = s.ask.as_ref().map(|a| {
        let why = unreached(a, admins, &address, db::now());
        json!({
            "id": a.id,
            "version": a.version,
            "shown": a.shown.len(),
            "browser": why.is_some(),
            "why": why.map(|w| w.words()),
        })
    });
    json!({
        "critical": update::critical(),
        "ask": ask,
        "admins": admins,
        "private": private(&address),
        "browsers": browsers,
        "updating": s.approved.is_some() || s.installing,
        "failed": s.failed.as_ref().map(|(e, _)| e),
        "last": serde_json::from_str::<Value>(&last).ok(),
    })
}

fn gone() -> crate::Error {
    fail(StatusCode::CONFLICT, "This was already answered")
}

/// Takes the open question's answer. It works once.
fn answer(app: &App, id: &str, yes: bool, who: &str) -> Result<Json<Value>> {
    let version = {
        let mut s = app.ask.inner.lock().unwrap();
        if s.ask.as_ref().is_none_or(|a| a.id != id) {
            return Err(gone());
        }
        let version = s.ask.take().unwrap().version;
        if yes {
            s.approved = Some(version.clone());
            s.failed = None;
        }
        version
    };
    let last = json!({ "version": version, "update": yes, "by": who, "at": db::now() });
    app.db
        .lock()
        .unwrap()
        .set_critical_last(&last.to_string())?;
    println!(
        "Critical update {version}: {who} said {}",
        if yes { "yes" } else { "no" }
    );
    app.ask.wake.notify_one();
    Ok(Json(json!({ "update": yes, "version": version })))
}

/// An admin, by their own session, on a panel reached privately. Everyone
/// else hears the same as when there's nothing to ask.
fn admin(app: &App, headers: &HeaderMap) -> Result<Option<(i64, String)>> {
    let (id, name, _) = client(app, headers)?;
    let db = app.db.lock().unwrap();
    Ok((db.is_admin(id) && private(&db.settings().address)).then_some((id, name)))
}

pub async fn notice(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    if admin(&app, &headers)?.is_none() {
        return Ok(Json(json!({ "ask": null })));
    }
    let panel = app.db.lock().unwrap().settings().name;
    let s = app.ask.inner.lock().unwrap();
    Ok(Json(json!({
        "ask": s.ask.as_ref().map(|a| json!({ "id": a.id, "version": a.version, "panel": panel })),
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    id: String,
    /// Their device shows it now.
    #[serde(default)]
    shown: bool,
    #[serde(default)]
    update: Option<bool>,
}

pub async fn reply(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(r): Json<Reply>,
) -> Result<Json<Value>> {
    let (user, name) = admin(&app, &headers)?.ok_or_else(gone)?;
    if let Some(yes) = r.update {
        return answer(&app, &r.id, yes, &name);
    }
    let mut s = app.ask.inner.lock().unwrap();
    match s.ask.as_mut().filter(|a| a.id == r.id) {
        Some(a) if r.shown => {
            a.shown.insert(user);
            Ok(Json(json!({})))
        }
        _ => Err(gone()),
    }
}

/// The owner answers on the page, or on its notification.
pub async fn owner_reply(
    State(app): State<Shared>,
    jar: CookieJar,
    Json(r): Json<Reply>,
) -> Result<Json<Value>> {
    owner(&app, &jar)?;
    let yes = r
        .update
        .ok_or_else(|| fail(StatusCode::BAD_REQUEST, "Say whether to update"))?;
    answer(&app, &r.id, yes, "The owner")
}

pub async fn push_key(State(app): State<Shared>, jar: CookieJar) -> Result<Json<Value>> {
    owner(&app, &jar)?;
    let key = push::key(&app.db.lock().unwrap())
        .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, &e))?;
    Ok(Json(json!({ "key": push::public(&key) })))
}

#[derive(Deserialize)]
pub struct Browser {
    endpoint: String,
}

pub async fn push_add(
    State(app): State<Shared>,
    jar: CookieJar,
    Json(b): Json<Browser>,
) -> Result<Json<Value>> {
    owner(&app, &jar)?;
    if !push::allowed(&b.endpoint) {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "This browser can't get the panel's notifications while it's closed",
        ));
    }
    app.db.lock().unwrap().add_push(&b.endpoint)?;
    Ok(Json(json!({})))
}

/// Sends one now, so the owner sees that they arrive.
pub async fn push_try(State(app): State<Shared>, jar: CookieJar) -> Result<Json<Value>> {
    owner(&app, &jar)?;
    if tell_browsers(&app).await == 0 {
        return Err(fail(
            StatusCode::BAD_GATEWAY,
            "No browser could be reached. Allow notifications again",
        ));
    }
    Ok(Json(json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_addresses() {
        for ok in [
            "https://vpn.example.com",
            "HTTPS://x",
            "http://localhost:8080",
            "http://127.0.0.1",
            "http://[::1]:8080",
        ] {
            assert!(private(ok), "{ok}");
        }
        for bad in [
            "",
            "http://vpn.example.com",
            "http://192.168.1.2:8080",
            "http://localhost.evil.com",
            "http://127.0.0.1.evil.com",
            "ftp://localhost",
        ] {
            assert!(!private(bad), "{bad}");
        }
    }

    #[test]
    fn when_browsers_are_told() {
        let mut a = Ask {
            id: "x".into(),
            version: "0.2.0".into(),
            made: 1000,
            shown: HashSet::new(),
            told: 0,
        };
        let https = "https://x";
        assert_eq!(unreached(&a, 0, https, 1000), Some(Why::NoAdmin));
        assert_eq!(unreached(&a, 1, "http://x", 1000), Some(Why::NoHttps));
        assert_eq!(unreached(&a, 1, https, 1000), None);
        assert_eq!(
            unreached(&a, 1, https, 1000 + SHOWN_WITHIN),
            Some(Why::NotShown)
        );
        a.shown.insert(1);
        assert_eq!(unreached(&a, 1, https, 1000 + SHOWN_WITHIN), None);
        assert_eq!(
            unreached(&a, 1, https, 1000 + ANSWERED_WITHIN),
            Some(Why::NoAnswer)
        );
    }

    #[test]
    fn only_a_no_ends_it() {
        assert!(refused(r#"{"version":"0.2.0","update":false}"#, "0.2.0"));
        assert!(!refused(r#"{"version":"0.2.0","update":true}"#, "0.2.0"));
        assert!(!refused(r#"{"version":"0.2.0","update":false}"#, "0.3.0"));
        assert!(!refused("", "0.2.0"));
    }
}
