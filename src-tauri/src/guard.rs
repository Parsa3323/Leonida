//! When the kill switch goes up and down on computers. What it is, is in
//! `barrier`.
//!
//! It goes up while connecting, before anything of the tunnel is there, and
//! stays through drops, failed connects and changes of server. Only the user
//! takes it down: by disconnecting, turning it off or quitting Leonida.
//! Everything here blocks.

use crate::barrier::{self, Lookup, Plan};
use crate::settings::Settings;
use crate::{AppState, on_helper};
use std::net::{IpAddr, ToSocketAddrs};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

/// The servers this attempt to connect may reach.
static SERVERS: Mutex<Vec<IpAddr>> = Mutex::new(Vec::new());

/// Another attempt begins.
pub fn begin() {
    SERVERS.lock().unwrap().clear();
}

/// Looks these servers up, so `barrier::known` has them.
pub fn find(app: &AppHandle, settings: &Settings, hosts: &[String]) -> Result<(), String> {
    let mut hosts: Vec<String> = hosts
        .iter()
        .filter(|h| h.trim_matches(['[', ']']).parse::<IpAddr>().is_err())
        .cloned()
        .collect();
    hosts.sort();
    hosts.dedup();
    if hosts.is_empty() {
        return Ok(());
    }
    if barrier::up() {
        let dns = if settings.dns.is_empty() {
            Settings::default().dns
        } else {
            settings.dns.clone()
        };
        let ask = Lookup { hosts, dns };
        for (host, ip) in on_helper(app, |h| h.find(&ask))? {
            barrier::learn(&host, ip);
        }
        return Ok(());
    }
    std::thread::scope(|s| {
        for host in &hosts {
            s.spawn(move || {
                let all = (host.as_str(), 0).to_socket_addrs().ok();
                let v4 = all.into_iter().flatten().find_map(|a| match a.ip() {
                    IpAddr::V4(ip) => Some(ip),
                    IpAddr::V6(_) => None,
                });
                if let Some(ip) = v4 {
                    barrier::learn(host, ip);
                }
            });
        }
    });
    Ok(())
}

/// Blocks everything but these servers, if that's what the user wants. They're
/// looked up first.
pub fn raise(app: &AppHandle, settings: &Settings, hosts: &[String]) -> Result<(), String> {
    if !settings.blocks_outside() {
        return Ok(());
    }
    find(app, settings, hosts)?;
    let servers = {
        let mut all = SERVERS.lock().unwrap();
        for ip in hosts.iter().filter_map(|h| barrier::known(h)) {
            if !all.contains(&ip) {
                all.push(ip);
            }
        }
        all.clone()
    };
    put(app, settings, servers, Vec::new())
}

/// The tunnel is up: lets traffic into it, and only its own server is left.
/// `tunnels` are its adapters' addresses.
pub fn settle(
    app: &AppHandle,
    settings: &Settings,
    hosts: &[String],
    tunnels: Vec<IpAddr>,
) -> Result<(), String> {
    if !settings.blocks_outside() {
        return Ok(());
    }
    let servers = hosts.iter().filter_map(|h| barrier::known(h)).collect();
    put(app, settings, servers, tunnels)
}

fn put(
    app: &AppHandle,
    settings: &Settings,
    servers: Vec<IpAddr>,
    tunnels: Vec<IpAddr>,
) -> Result<(), String> {
    let plan = Plan {
        servers,
        lan: settings.lan_direct,
        tunnels,
    };
    on_helper(app, |h| h.block(&plan))?;
    say(app, true);
    Ok(())
}

/// Everything may use the internet again. Asks for admin if the helper that
/// blocked it is gone.
pub fn lower(app: &AppHandle) -> Result<(), String> {
    if !barrier::up() {
        return Ok(());
    }
    on_helper(app, |h| h.unblock())?;
    say(app, false);
    Ok(())
}

/// Takes over what a Leonida that crashed left blocked.
pub fn adopt(app: &AppHandle) {
    if barrier::left_behind() {
        say(app, true);
    }
}

fn say(app: &AppHandle, up: bool) {
    if barrier::set_up(up) {
        let _ = app.emit("held", up);
        crate::tray::sync(app);
    }
}

/// The settings changed. One that no longer blocks counts right away.
pub fn changed(app: &AppHandle) {
    let on = app
        .state::<AppState>()
        .data
        .lock()
        .unwrap()
        .settings
        .blocks_outside();
    if !on && barrier::up() {
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = lower(&app) {
                let _ = app.emit("dropped", e);
            }
        });
    }
}
