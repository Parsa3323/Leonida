//! The data used through a Leonida Panel's servers. Leonida tells the panel,
//! so the data limits its owner set hold, and stops when the panel says the
//! limit is reached.

use crate::{AppState, Status, panel};
use std::collections::HashMap;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// How often the data used is counted and sent.
const EVERY: Duration = Duration::from_secs(60);

/// Add what was used since the last call to what the panel hasn't heard of.
/// Called before a connection ends, since its counts end with it. `last` is
/// that time, when `lesson` can want them too. Whether they could be told.
pub fn collect(state: &AppState, last: bool) -> bool {
    let profile_id = match &*state.status.lock().unwrap() {
        Status::Connected { profile_id, .. } => profile_id.clone(),
        Status::Disconnected => return false,
    };
    let key = {
        // Through a smart server, the one it picked.
        let via = state.via.lock().unwrap().clone();
        let d = state.data.lock().unwrap();
        via.as_ref()
            .or_else(|| d.profiles.iter().find(|p| p.id == profile_id))
            .and_then(|p| Some((p.subscription_id.clone()?, p.panel_server?)))
    };
    // Only panels want to know, and asking xray runs a program each time.
    if key.is_none() && !(last && crate::lesson::counts(state)) {
        return false;
    }
    let ovpn = state.ovpn.lock().unwrap().as_ref().map(|s| s.take_bytes());
    let bytes = match ovpn {
        Some(b) => Some(b),
        None => {
            let at = state.stats.lock().unwrap().clone();
            at.as_deref().and_then(crate::engine::take_bytes)
        }
    };
    let Some(bytes) = bytes else {
        return false;
    };
    crate::lesson::carried(bytes);
    if let Some(key) = key.filter(|_| bytes > 0) {
        *state.pending.lock().unwrap().entry(key).or_default() += bytes;
    }
    true
}

/// Send what the panels haven't heard of yet. What can't be sent now is
/// sent with the next report.
pub async fn report(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mut by_panel: HashMap<String, Vec<(i64, u64)>> = HashMap::new();
    for ((sub, server), bytes) in state.pending.lock().unwrap().iter() {
        by_panel
            .entry(sub.clone())
            .or_default()
            .push((*server, *bytes));
    }
    for (sub, used) in by_panel {
        let url = {
            let d = state.data.lock().unwrap();
            d.subscriptions
                .iter()
                .find(|s| s.id == sub && s.panel.is_some())
                .map(|s| s.url.clone())
        };
        let token = panel::token(&sub);
        let (Some(url), Some(token)) = (url, token) else {
            // Signed out: nothing to send it to.
            forget(&state, &sub, &used);
            continue;
        };
        match panel::report(&url, &token, &used).await {
            Ok(answer) => {
                forget(&state, &sub, &used);
                if answer.ask {
                    crate::notice::check(app, false).await;
                }
                if answer.blocked.is_some() || !answer.stop.is_empty() {
                    stop(app, &sub, &answer.stop, answer.blocked);
                }
            }
            Err(panel::Failed::SignIn(_)) => forget(&state, &sub, &used),
            Err(panel::Failed::Other(_)) => {}
        }
    }
}

fn forget(state: &AppState, sub: &str, sent: &[(i64, u64)]) {
    let mut pending = state.pending.lock().unwrap();
    for (server, bytes) in sent {
        let key = (sub.to_string(), *server);
        if let Some(left) = pending.get_mut(&key) {
            *left = left.saturating_sub(*bytes);
            if *left == 0 {
                pending.remove(&key);
            }
        }
    }
}

/// The panel says a server, or the whole account, is out of data. Disconnect
/// if it's in use, and have the window refresh the account.
fn stop(app: &AppHandle, sub: &str, servers: &[i64], blocked: Option<String>) {
    let state = app.state::<AppState>();
    let profile_id = match &*state.status.lock().unwrap() {
        Status::Connected { profile_id, .. } => Some(profile_id.clone()),
        Status::Disconnected => None,
    };
    let in_use = profile_id.is_some_and(|id| {
        let via = state.via.lock().unwrap().clone();
        let d = state.data.lock().unwrap();
        d.profiles.iter().any(|p| {
            p.id == id
                && p.subscription_id.as_deref() == Some(sub)
                && (blocked.is_some()
                    || via
                        .as_ref()
                        .unwrap_or(p)
                        .panel_server
                        .is_some_and(|s| servers.contains(&s)))
        })
    });
    let why = blocked.unwrap_or_else(|| {
        "This server's data allowance is used up. Ask the panel's owner for more".into()
    });
    if in_use {
        let _ = crate::shutdown(&state, true);
        let _ = app.emit("status", Status::Disconnected);
        crate::tray::sync(app);
        use tauri_plugin_notification::NotificationExt;
        let _ = app
            .notification()
            .builder()
            .title("Disconnected")
            .body(&why)
            .show();
    }
    let _ = app.emit(
        "panel-limit",
        serde_json::json!({ "id": sub, "why": why, "disconnected": in_use }),
    );
}

/// Count and report every minute while connected.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(EVERY).await;
            let handle = app.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                collect(&handle.state::<AppState>(), false);
            })
            .await;
            if !crate::critical::quarantined()
                && !app.state::<AppState>().pending.lock().unwrap().is_empty()
            {
                report(&app).await;
            }
        }
    });
}
