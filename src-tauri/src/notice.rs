//! A question from a panel this device is signed in to: whether to install a
//! critical update of that panel. It stays in a notification, and in Leonida,
//! until somebody answers it.
//!
//! It's only ever asked and answered over a private way, with this account's
//! own sign-in, and says yes or no to the question it came with. What gets
//! installed is the panel's to find and check. Whether someone may answer is
//! checked by the panel, each time.

use crate::{AppState, panel};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, PartialEq, Serialize)]
pub struct Ask {
    /// The account it's for.
    pub sub: String,
    pub id: String,
    pub version: String,
    /// The panel's name.
    pub panel: String,
}

static ASKS: Mutex<Vec<Ask>> = Mutex::new(Vec::new());

/// Others on the network can't read or change what goes over https, or stays
/// on this device.
fn private(address: &str) -> bool {
    url::Url::parse(address).is_ok_and(|u| {
        u.scheme() == "https"
            || (u.scheme() == "http"
                && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
    })
}

/// Only what a question looks like, and a name that can't pass for more.
fn clean(sub: &str, n: panel::Notice, name: &str) -> Option<Ask> {
    let version = !n.version.is_empty()
        && n.version.len() <= 24
        && n.version.chars().all(|c| c.is_ascii_digit() || c == '.');
    let id = n.id.len() == 32 && n.id.chars().all(|c| c.is_ascii_hexdigit());
    let given = if n.panel.trim().is_empty() {
        name
    } else {
        &n.panel
    };
    let shown: String = given
        .chars()
        .filter(|c| !c.is_control() && !('\u{2028}'..='\u{202e}').contains(c))
        .take(40)
        .collect();
    (version && id).then(|| Ask {
        sub: sub.to_string(),
        id: n.id,
        version: n.version,
        panel: shown.trim().to_string(),
    })
}

/// The accounts that may be asked: id, address and name.
fn watched(app: &AppHandle) -> Vec<(String, String, String)> {
    let state = app.state::<AppState>();
    let d = state.data.lock().unwrap();
    d.subscriptions
        .iter()
        .filter(|s| s.panel.is_some() && s.watch && private(&s.url))
        .map(|s| (s.id.clone(), s.url.clone(), s.name.clone()))
        .collect()
}

/// Looks for questions, and shows or takes away what changed. `seen` is set
/// while Leonida's window is what the person looks at.
pub async fn check(app: &AppHandle, seen: bool) {
    if crate::critical::quarantined() {
        return;
    }
    let accounts = watched(app);
    let mut now = Vec::new();
    for (sub, url, name) in &accounts {
        let Some(token) = panel::token(sub) else {
            continue;
        };
        match panel::notice(url, &token).await {
            Ok(n) => now.extend(n.and_then(|n| clean(sub, n, name))),
            Err(panel::Failed::SignIn(_)) => {}
            // Not reached just now: what it asked still stands.
            Err(panel::Failed::Other(_)) => {
                now.extend(ASKS.lock().unwrap().iter().find(|a| &a.sub == sub).cloned());
            }
        }
    }
    let before = std::mem::replace(&mut *ASKS.lock().unwrap(), now.clone());
    if before != now {
        let _ = app.emit("panel-asks", &now);
    }
    let shown = show(app, &accounts, &now, &before);
    if !shown && !seen {
        return;
    }
    for a in now.iter().filter(|a| !before.iter().any(|b| b.id == a.id)) {
        let url = accounts.iter().find(|(id, ..)| *id == a.sub);
        if let (Some((_, url, _)), Some(token)) = (url, panel::token(&a.sub)) {
            let _ = panel::reply(url, &token, &a.id, None).await;
        }
    }
}

/// The phone shows them itself, and keeps looking while Leonida is closed.
#[cfg(mobile)]
fn show(app: &AppHandle, accounts: &[(String, String, String)], now: &[Ask], _: &[Ask]) -> bool {
    let dir = app.path().app_data_dir().unwrap_or_default();
    crate::mobile::panel_asks(accounts, now, &dir)
}

#[cfg(desktop)]
fn show(app: &AppHandle, _: &[(String, String, String)], now: &[Ask], before: &[Ask]) -> bool {
    use std::time::{Duration, Instant};
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    // Again after a while, in case it was closed without an answer.
    let mut last = LAST.lock().unwrap();
    let again = last.is_none_or(|l| l.elapsed() > Duration::from_secs(30 * 60));
    let new: Vec<_> = now
        .iter()
        .filter(|a| again || !before.iter().any(|b| b.id == a.id))
        .collect();
    if !new.is_empty() {
        *last = Some(Instant::now());
    }
    let mut all = true;
    for a in new {
        all &= notify(app, a.clone());
    }
    all
}

#[cfg(desktop)]
fn words(a: &Ask) -> (String, String) {
    (
        format!("Critical update for {}", a.panel),
        format!(
            "Version {} fixes something important. Update the panel now?",
            a.version
        ),
    )
}

/// What was chosen on the notification.
#[cfg(any(windows, target_os = "linux"))]
fn chosen(app: &AppHandle, a: Ask, action: Option<&str>) {
    let update = match action {
        Some("yes") => true,
        Some("no") => false,
        // The notification itself: it's in the window too.
        _ => {
            app.state::<AppState>()
                .shown
                .store(true, std::sync::atomic::Ordering::SeqCst);
            return crate::tray::show(app);
        }
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        use tauri_plugin_notification::NotificationExt;
        let (title, body) = match answer(&app, &a.sub, &a.id, update).await {
            Ok(()) if !update => return,
            Ok(()) => (
                format!("Updating {}", a.panel),
                "The panel restarts by itself".into(),
            ),
            Err(e) => (format!("{} didn't get your answer", a.panel), e),
        };
        let _ = app.notification().builder().title(title).body(body).show();
    });
}

/// Windows keeps a reminder on screen until it's answered or closed.
#[cfg(windows)]
fn notify(app: &AppHandle, a: Ask) -> bool {
    use tauri_winrt_notification::{Scenario, Toast};
    let (title, body) = words(&a);
    // Windows only knows Leonida by its name once it's installed.
    let id = if cfg!(debug_assertions) {
        Toast::POWERSHELL_APP_ID.to_string()
    } else {
        app.config().identifier.clone()
    };
    let app = app.clone();
    let shown = Toast::new(&id)
        .title(&title)
        .text1(&body)
        .scenario(Scenario::Reminder)
        .add_button("Update", "yes")
        .add_button("Not now", "no")
        .on_activated(move |action| {
            chosen(&app, a.clone(), action.as_deref());
            Ok(())
        })
        .show();
    if let Err(e) = &shown {
        eprintln!("notification: {e}");
    }
    shown.is_ok()
}

#[cfg(target_os = "linux")]
fn notify(app: &AppHandle, a: Ask) -> bool {
    let (title, body) = words(&a);
    let shown = notify_rust::Notification::new()
        .appname("Leonida")
        .icon("leonida")
        .summary(&title)
        .body(&body)
        .action("default", "Open Leonida")
        .action("yes", "Update")
        .action("no", "Not now")
        .hint(notify_rust::Hint::Resident(true))
        .urgency(notify_rust::Urgency::Critical)
        .timeout(notify_rust::Timeout::Never)
        .show();
    let Ok(shown) = shown else { return false };
    let app = app.clone();
    std::thread::spawn(move || {
        shown.wait_for_action(|action| match action {
            "__closed" => {}
            action => chosen(&app, a.clone(), Some(action)),
        });
    });
    true
}

/// macOS shows no buttons here, so it's answered in the window.
#[cfg(target_os = "macos")]
fn notify(app: &AppHandle, a: Ask) -> bool {
    use tauri_plugin_notification::NotificationExt;
    let (title, _) = words(&a);
    let body = format!("Open Leonida to choose about version {}", a.version);
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .is_ok()
}

async fn answer(app: &AppHandle, sub: &str, id: &str, update: bool) -> Result<(), String> {
    let url = watched(app)
        .into_iter()
        .find(|(s, ..)| s == sub)
        .map(|(_, url, _)| url)
        .ok_or("This was already answered")?;
    let token = panel::token(sub).ok_or("Sign in to this panel again")?;
    let taken = panel::reply(&url, &token, id, Some(update)).await?;
    // Answered, here or by someone else: it goes away everywhere.
    check(app, false).await;
    if taken {
        Ok(())
    } else {
        Err("This was already answered".into())
    }
}

/// What's asked now, after looking again.
#[tauri::command]
pub async fn panel_asks(app: AppHandle) -> Result<Vec<Ask>, String> {
    check(&app, true).await;
    Ok(ASKS.lock().unwrap().clone())
}

#[tauri::command]
pub async fn panel_answer(
    sub: String,
    id: String,
    update: bool,
    app: AppHandle,
) -> Result<(), String> {
    answer(&app, &sub, &id, update).await
}

/// A computer looks every minute, also from the tray.
#[cfg(desktop)]
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            check(&app, false).await;
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(id: &str, version: &str, panel: &str) -> Option<Ask> {
        let n = panel::Notice {
            id: id.into(),
            version: version.into(),
            panel: panel.into(),
        };
        clean("s", n, "Mine")
    }

    #[test]
    fn only_private_ways() {
        for ok in [
            "https://x.com",
            "http://localhost:8080",
            "http://127.0.0.1",
            "http://[::1]:1",
        ] {
            assert!(private(ok), "{ok}");
        }
        for bad in [
            "http://x.com",
            "http://192.168.1.2:8080",
            "http://localhost.x.com",
            "",
        ] {
            assert!(!private(bad), "{bad}");
        }
    }

    #[test]
    fn only_real_questions() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(ask(id, "0.150.0", "Acme").unwrap().panel, "Acme");
        assert_eq!(ask(id, "0.150.0", " ").unwrap().panel, "Mine");
        assert!(ask("short", "0.150.0", "Acme").is_none());
        assert!(ask(id, "1.0 now visit evil.com", "Acme").is_none());
        assert!(ask(id, "", "Acme").is_none());
        let long = ask(id, "1.0", &"a\n\u{202e}".repeat(100)).unwrap().panel;
        assert_eq!(long, "a".repeat(40));
    }
}
