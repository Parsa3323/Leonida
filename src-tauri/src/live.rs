//! Changes which apps are tunneled, and the system proxy, while connected.
//!
//! On a computer the running xray gets new rules, so nothing disconnects. If it
//! only has a proxy for browsers, a tunnel for apps starts beside it and passes
//! everything on to it. On a
//! phone only Android can change which apps its VPN takes in, and it does that
//! with a new tunnel: that one opens before the old one closes, so apps never
//! go around the VPN. xray and OpenVPN keep running and stay connected to the
//! server, as `relay` gives them the new tunnel's packets.

use crate::settings::{Mode, Settings};
use crate::{AppState, Status, settings_of};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

/// What's needed to change the connection in use.
pub struct Live {
    pub dir: PathBuf,
    /// What's in effect now.
    pub settings: Settings,
    /// SOCKS and HTTP.
    #[cfg(desktop)]
    pub ports: (u16, u16),
    /// Where xray takes new rules, if it was started to.
    #[cfg(desktop)]
    pub api: Option<u16>,
    /// Its rules without the ones about apps.
    #[cfg(desktop)]
    pub rules: Vec<serde_json::Value>,
    /// Where a tunnel can come in, when it's only a proxy.
    #[cfg(desktop)]
    pub door: Option<crate::xray::Door>,
    /// The name servers it uses, if it has its own.
    #[cfg(desktop)]
    pub dns: serde_json::Value,
    /// The server, by name or address.
    #[cfg(desktop)]
    pub servers: Vec<String>,
    /// An OpenVPN's own networks. Addresses in them can't skip the proxy.
    #[cfg(desktop)]
    pub networks: Vec<String>,
    #[cfg(mobile)]
    pub name: String,
    #[cfg(mobile)]
    pub dns: Vec<String>,
    /// OpenVPN runs it, not xray.
    #[cfg(mobile)]
    pub openvpn: bool,
}

/// What skips the system proxy: the user's list, without what's inside the VPN.
#[cfg(desktop)]
pub fn outside(bypass: &[String], networks: &[String]) -> Vec<String> {
    let inside = |b: &str| {
        networks
            .iter()
            .any(|n| n.starts_with(b.trim_end_matches('*')))
    };
    bypass.iter().filter(|b| !inside(b)).cloned().collect()
}

/// Put the saved app choice and system proxy into effect. False when that
/// needs connecting again. Blocks.
pub fn apply(app: &AppHandle) -> Result<bool, String> {
    let state = app.state::<AppState>();
    // Held to the end, so changes happen one by one and a disconnect waits.
    let mut slot = state.live.lock().unwrap();
    if matches!(*state.status.lock().unwrap(), Status::Disconnected) {
        return Ok(true);
    }
    let Some(live) = slot.as_mut() else {
        return Ok(false);
    };
    let want = settings_of(app);
    // Nothing picked yet: the change waits for the first app, or everything
    // would leave the tunnel.
    if want.mode == Mode::Only && want.apps.is_empty() {
        return Ok(true);
    }
    #[cfg(desktop)]
    return desktop(app, &state, live, want);
    #[cfg(mobile)]
    match phone(&state, live, want) {
        Ok(()) => Ok(true),
        Err(Failed::Kept(e)) => Err(e),
        Err(Failed::Ended(e)) => {
            drop(slot);
            crate::dropped(app, &e);
            Err(e)
        }
    }
}

fn same_apps(a: &Settings, b: &Settings) -> bool {
    a.mode == b.mode
        && a.apps
            .iter()
            .map(|a| &a.id)
            .eq(b.apps.iter().map(|b| &b.id))
}

#[cfg(desktop)]
fn desktop(
    app: &AppHandle,
    state: &AppState,
    live: &mut Live,
    want: Settings,
) -> Result<bool, String> {
    use std::sync::atomic::Ordering;
    let mut tunnel = match &*state.core.lock().unwrap() {
        Some(crate::Core::Tunnel) => true,
        Some(crate::Core::Proxy { .. }) => state.beside.load(Ordering::SeqCst),
        None => return Ok(false),
    };
    if !tunnel && want.mode != Mode::Proxy {
        // It connected before the setting was on.
        let Some(door) = live.door.clone() else {
            return Ok(false);
        };
        beside(app, state, live, &want, &door)?;
        tunnel = true;
    }
    // The tunnel needs an xray that takes rules.
    if tunnel && live.api.is_none() {
        return Ok(false);
    }
    let proxy = want.mode == Mode::Proxy && want.system_proxy;
    // Either way round, traffic has somewhere to go at every moment.
    if want.mode == Mode::Proxy {
        system_proxy(state, live, &want, proxy)?;
    }
    if let Some(port) = live
        .api
        .filter(|_| tunnel && !same_apps(&live.settings, &want))
    {
        let mut rules = live.rules.clone();
        rules.extend(crate::xray::app_rules(&want));
        crate::engine::set_rules(port, &rules, &live.dir)?;
        live.settings.mode = want.mode;
        live.settings.apps = want.apps.clone();
    }
    if want.mode != Mode::Proxy {
        system_proxy(state, live, &want, false)?;
    }
    if want.blocks_outside() && !crate::barrier::up() {
        // OpenVPN has an adapter of its own.
        let own = state.ovpn.lock().unwrap().as_ref().map(|s| s.address);
        let mut tunnels = vec![crate::barrier::OWN];
        match own {
            Some(Some(ip)) => tunnels.push(ip),
            Some(None) => return Ok(false),
            None => {}
        }
        crate::guard::begin();
        crate::guard::raise(app, &want, &live.servers)?;
        crate::guard::settle(app, &want, &live.servers, tunnels)?;
    }
    Ok(true)
}

/// Starts a tunnel that passes everything on to the proxy that's running.
/// Asks for admin the first time.
#[cfg(desktop)]
fn beside(
    app: &AppHandle,
    state: &AppState,
    live: &mut Live,
    want: &Settings,
    door: &crate::xray::Door,
) -> Result<(), String> {
    use std::net::{IpAddr, ToSocketAddrs};
    use std::sync::atomic::Ordering;
    let mut servers = Vec::new();
    for name in &live.servers {
        // All of them, as xray may be connected to any.
        let all = (name.trim_matches(['[', ']']), 0).to_socket_addrs();
        servers.extend(all.into_iter().flatten().filter_map(|a| match a.ip() {
            IpAddr::V4(ip) => Some((name.clone(), ip)),
            IpAddr::V6(_) => None,
        }));
    }
    // The rules the proxy has, for the apps chosen now.
    let want = &Settings {
        mode: want.mode,
        apps: want.apps.clone(),
        ..live.settings.clone()
    };
    let mut config = crate::xray::beside(want, door, &servers, &live.dns);
    crate::barrier::mark(&mut config);
    let api = std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map_err(|e| e.to_string())?
        .port();
    crate::xray::count(&mut config, &format!("127.0.0.1:{api}"), true);
    let mut rules = config["routing"]["rules"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    rules.truncate(
        rules
            .len()
            .saturating_sub(crate::xray::app_rules(want).len()),
    );
    // Set first, so one that ends right away is noticed.
    state.beside.store(true, Ordering::SeqCst);
    crate::start_tunnel(app, &config).inspect_err(|_| {
        state.beside.store(false, Ordering::SeqCst);
    })?;
    live.api = Some(api);
    live.rules = rules;
    live.settings.mode = want.mode;
    live.settings.apps = want.apps.clone();
    let status = {
        let mut now = state.status.lock().unwrap();
        if let Status::Connected { tunnel, .. } = &mut *now {
            *tunnel = true;
        }
        now.clone()
    };
    let _ = tauri::Emitter::emit(app, "status", status);
    Ok(())
}

/// Turn the system proxy on or off, or change what skips it.
#[cfg(desktop)]
fn system_proxy(
    state: &AppState,
    live: &mut Live,
    want: &Settings,
    on: bool,
) -> Result<(), String> {
    let was = state.data.lock().unwrap().proxy_port.is_some();
    let bypass = outside(&want.bypass, &live.networks);
    if on == was && (!on || bypass == live.settings.bypass) {
        return Ok(());
    }
    // Written down first, so it's undone on the next start if this one ends badly.
    if on {
        state.data.lock().unwrap().proxy_port = Some(live.ports.1);
        state.save();
        crate::sysproxy::enable(live.ports.1, live.ports.0, &bypass)?;
        live.settings.bypass = bypass;
    } else {
        crate::sysproxy::disable()?;
        state.data.lock().unwrap().proxy_port = None;
        state.save();
    }
    if let Some(crate::Core::Proxy { system_proxy, .. }) = state.core.lock().unwrap().as_mut() {
        *system_proxy = on;
    }
    Ok(())
}

#[cfg(all(test, desktop))]
#[test]
fn openvpn_networks_stay_inside() {
    let list = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let bypass = list(&["localhost", "10.*", "192.168.*"]);
    assert_eq!(
        outside(&bypass, &list(&["10.8.0.0/24"])),
        ["localhost", "192.168.*"]
    );
    assert_eq!(outside(&bypass, &[]), bypass);
}

#[cfg(mobile)]
enum Failed {
    /// The connection goes on as it was.
    Kept(String),
    Ended(String),
}

#[cfg(mobile)]
fn phone(state: &AppState, live: &mut Live, mut want: Settings) -> Result<(), Failed> {
    use std::sync::atomic::Ordering;
    // A phone has no system proxy for browsers alone.
    if want.mode == Mode::Proxy {
        want.mode = Mode::All;
    }
    let all = |s: &Settings| s.mode == Mode::All;
    if same_apps(&live.settings, &want) || (all(&live.settings) && all(&want)) {
        return Ok(());
    }
    let mode = match want.mode {
        Mode::Only => "only",
        Mode::Except => "except",
        _ => "all",
    };
    let apps: Vec<String> = want.apps.iter().map(|a| a.id.clone()).collect();
    if live.openvpn {
        crate::mobile::change_openvpn(mode, &apps).map_err(Failed::Kept)?;
        live.settings.mode = want.mode;
        live.settings.apps = want.apps;
        return Ok(());
    }
    let fd = crate::mobile::reopen(&live.name, live.settings.mtu, &live.dns, mode, &apps)
        .map_err(Failed::Kept)?;
    if fd < 0 {
        live.settings.mode = want.mode;
        live.settings.apps = want.apps;
        return Ok(());
    }
    // It connected before the setting was on, so xray has the old tunnel
    // itself. It starts again this one time.
    // The counts end with this xray.
    crate::usage::collect(state, false);
    // None when a widget connected: the VPN service ended that xray.
    let old = state.core.lock().unwrap().take();
    if let Some(crate::Core::Proxy { running, .. }) = old {
        running.stop();
    }
    crate::engine::TUN_FD.store(fd, Ordering::SeqCst);
    let dir = &live.dir;
    let running = crate::engine::start(&dir.join("xray.json"), &dir.join("xray.log"), dir)
        .map_err(Failed::Ended)?;
    *state.core.lock().unwrap() = Some(crate::Core::Proxy {
        running,
        system_proxy: false,
    });
    live.settings.mode = want.mode;
    live.settings.apps = want.apps;
    Ok(())
}
