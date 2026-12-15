//! Counting on the servers: every half minute the panel reads each person's
//! data from their server's xray and lets in only the people who may still
//! use it. Each person connects with a key of their own, so a copied link
//! stops working with its owner's account.

use crate::xray::{self, Api, Person};
use crate::{App, Shared};
use std::collections::HashMap;
use std::time::Duration;

/// The names the panel gives people in xray all start with this, so it never
/// touches anyone the server's owner added themselves.
const PREFIX: &str = "leonida-";

fn email(server: i64, user: i64) -> String {
    format!("{PREFIX}s{server}-u{user}")
}

/// (server, user) from a name the panel gave.
fn parse_email(email: &str) -> Option<(i64, i64)> {
    let rest = email.strip_prefix(PREFIX)?.strip_prefix('s')?;
    let (s, u) = rest.split_once("-u")?;
    Some((s.parse().ok()?, u.parse().ok()?))
}

/// How counting goes on one server, for the owner's page.
#[derive(Clone)]
pub enum Status {
    Counting(usize),
    Failed(String),
}

pub async fn run(app: Shared) {
    loop {
        sync(&app).await;
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(30)) => {}
            _ = app.wake.notified() => {
                // Let a burst of changes settle first.
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }
    }
}

async fn sync(app: &App) {
    let read = |app: &App| {
        let db = app.db.lock().unwrap();
        let counting = db.settings().counting == "server";
        db.counted().ok().map(|s| (s, counting))
    };
    let Some((servers, counting)) = read(app) else {
        return;
    };
    let mut status: HashMap<i64, Status> = HashMap::new();
    let mut apis: HashMap<String, Api> = HashMap::new();
    let mut used = Vec::new();
    // Data first, so nothing used before someone is let go is lost.
    let mut addresses: Vec<&str> = servers.iter().map(|s| s.api.trim()).collect();
    addresses.sort();
    addresses.dedup();
    for address in addresses {
        let on_it = || servers.iter().filter(|s| s.api.trim() == address);
        let mut api = match Api::connect(address).await {
            Ok(a) => a,
            Err(e) => {
                for s in on_it() {
                    status.insert(s.id, Status::Failed(e.clone()));
                }
                continue;
            }
        };
        if counting || on_it().any(|s| s.own) {
            match api.take_usage(PREFIX).await {
                Ok(list) => {
                    for (email, bytes) in list {
                        if let Some((server, user)) = parse_email(&email)
                            && on_it().any(|s| s.id == server)
                        {
                            used.push((user, server, bytes));
                        }
                    }
                }
                Err(e) => {
                    for s in on_it() {
                        status.insert(s.id, Status::Failed(e.clone()));
                    }
                    continue;
                }
            }
        }
        apis.insert(address.to_string(), api);
    }
    if !used.is_empty() {
        let _ = app.db.lock().unwrap().add_counted(&used);
    }
    // Then who may use each server, with that data counted.
    let Some((servers, _)) = read(app) else {
        return;
    };
    for (address, api) in apis.iter_mut() {
        let servers: Vec<_> = servers.iter().filter(|s| s.api.trim() == address).collect();
        // Who should be on each inbound, from every server on this xray.
        let mut inbounds: HashMap<String, Vec<(&'static str, String, Person)>> = HashMap::new();
        let mut tags: HashMap<i64, String> = HashMap::new();
        for s in &servers {
            let Some((port, flow)) = xray::link_port_flow(&s.config) else {
                status.insert(
                    s.id,
                    Status::Failed("The link has no port the panel can read".into()),
                );
                continue;
            };
            let tag = if s.inbound.trim().is_empty() {
                match api.inbound_on(port).await {
                    Ok(t) => t,
                    Err(e) => {
                        status.insert(s.id, Status::Failed(e));
                        continue;
                    }
                }
            } else {
                s.inbound.trim().to_string()
            };
            tags.insert(s.id, tag.clone());
            let protocol = xray::keyed_protocol(&s.config).unwrap_or("vless");
            let list = inbounds.entry(tag).or_default();
            for (user, key) in &s.people {
                list.push((
                    protocol,
                    flow.clone(),
                    Person {
                        email: email(s.id, *user),
                        key: key.clone(),
                    },
                ));
            }
        }
        for (tag, want) in inbounds {
            let mut failed: Option<String> = None;
            match api.people(&tag, PREFIX).await {
                Ok(have) => {
                    for email in have
                        .iter()
                        .filter(|e| !want.iter().any(|w| &w.2.email == *e))
                    {
                        if let Err(e) = api.remove(&tag, email).await {
                            failed = Some(e);
                        }
                    }
                    for (protocol, flow, person) in
                        want.iter().filter(|w| !have.contains(&w.2.email))
                    {
                        if let Err(e) = api.add(&tag, protocol, flow, person).await {
                            failed = Some(e);
                        }
                    }
                }
                Err(e) => failed = Some(e),
            }
            for s in servers.iter().filter(|s| tags.get(&s.id) == Some(&tag)) {
                status.insert(
                    s.id,
                    match &failed {
                        Some(e) => Status::Failed(e.clone()),
                        None => Status::Counting(s.people.len()),
                    },
                );
            }
        }
    }
    *app.counting.lock().unwrap() = status;
}

/// Takes everyone the panel added off a server that is being removed.
pub async fn forget(api: String, config: String, inbound: String, server: i64) {
    let Ok(mut api) = Api::connect(&api).await else {
        return;
    };
    let tag = if inbound.trim().is_empty() {
        let Some((port, _)) = xray::link_port_flow(&config) else {
            return;
        };
        match api.inbound_on(port).await {
            Ok(t) => t,
            Err(_) => return,
        }
    } else {
        inbound
    };
    let mine = format!("{PREFIX}s{server}-");
    if let Ok(have) = api.people(&tag, &mine).await {
        for e in have {
            let _ = api.remove(&tag, &e).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        assert_eq!(parse_email(&email(12, 345)), Some((12, 345)));
        assert_eq!(parse_email("someone@example.com"), None);
    }
}
