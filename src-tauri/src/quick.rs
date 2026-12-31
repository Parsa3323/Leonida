//! The widgets and the quick settings tile connect without the app: this
//! gets the connection ready for the VPN service, the same way the app does.

use crate::profile::Kind;
use crate::settings::{Mode, Settings};
use crate::{AppState, engine, ping_set, read_saved, wireguard, xray};
use std::path::Path;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// Gets a connection to the last server ready in `dir`, from the saved
/// servers and settings: the config xray runs and `quick.json` for the VPN.
fn prepare(dir: &Path, id: &str) -> Result<(), String> {
    let saved = read_saved(&dir.join("state.json")).ok_or("Add a server in Leonida first")?;
    let last = std::fs::read(dir.join("quick.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<engine::Quick>(&raw).ok());
    // The server picked, or the last one connected to, or else the first
    // one that needs no login.
    let profile = saved
        .profiles
        .iter()
        .find(|p| !id.is_empty() && p.id == id)
        .or_else(|| {
            last.as_ref().and_then(|q| {
                saved.profiles.iter().find(|p| {
                    (!q.profile.is_empty() && p.id == q.profile)
                        || (!q.name.is_empty() && p.name == q.name)
                })
            })
        })
        .or_else(|| saved.profiles.iter().find(|p| p.kind != Kind::Openvpn))
        .ok_or("Add a server in Leonida first")?;
    if profile.kind == Kind::Openvpn {
        return Err("OpenVPN servers connect from Leonida, for their login".into());
    }
    if profile.protocol == crate::NEWER {
        return Err(crate::NEEDS_UPDATE.into());
    }
    let mut settings = saved.settings.clone();
    // A smart server picks one of its servers first, the same way as in the
    // app. Nothing is connected while it does, and nothing opens.
    let mut via = None;
    let picked;
    let profile = if let Some(smart) = &profile.smart {
        let left = saved
            .subscriptions
            .iter()
            .find(|s| profile.subscription_id.as_ref() == Some(&s.id))
            .and_then(crate::left_of);
        let run = crate::smart::Run::new(
            smart,
            settings.clone(),
            dir.to_path_buf(),
            left,
            None,
            std::time::Duration::from_secs(60),
        );
        let done = tauri::async_runtime::block_on(run.go());
        let Some(chosen) = done.chosen else {
            return Err(done.told.unwrap_or_else(|| crate::NONE_WORK.into()));
        };
        via = Some(chosen.member.id.clone());
        picked = crate::shown_as(chosen.member, profile);
        &picked
    } else {
        profile
    };
    if settings.wg_dns
        && let Ok(wg) = wireguard::parse_link(&profile.raw)
        && !wireguard::dns_v4(&wg).is_empty()
    {
        settings.dns = wireguard::dns_v4(&wg);
    }
    // Sharing starts when the app connects, not from here.
    settings.share = false;
    let (host, port) = xray::server(&profile.raw)?;
    let mut server = None;
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        server = std::net::ToSocketAddrs::to_socket_addrs(&(host.as_str(), port))
            .ok()
            .and_then(|mut a| a.find(|a| a.is_ipv4()))
            .map(|a| a.ip().to_string());
        if server.is_some() {
            break;
        }
    }
    let server = server.ok_or_else(|| format!("Couldn't find the server {host}"))?;
    let ready = crate::ways::ready(&profile.raw, Some(&server), dir);
    let raw = tauri::async_runtime::block_on(ready)?;
    let mut config = xray::config(&raw, &settings)?;
    xray::listen(&mut config, xray::free_ports(&settings));
    let stats = std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .ok();
    if let Some(port) = stats {
        xray::count(&mut config, port, false);
    }
    xray::tunnel(&mut config, &settings, Some(&server));
    if settings.both {
        let smart = settings
            .both_smart
            .then(|| crate::rank::mixer(Some(dir), crate::leo::best()))
            .flatten();
        let joined = crate::ways::both::join(&mut config, smart);
        tauri::async_runtime::block_on(joined)?;
    }
    let defaults = Settings::default().dns;
    let dns = if settings.dns.is_empty() {
        &defaults
    } else {
        &settings.dns
    };
    let mode = match settings.mode {
        Mode::Only => "only",
        Mode::Except => "except",
        _ => "all",
    };
    let apps: Vec<String> = settings.apps.iter().map(|a| a.id.clone()).collect();
    if mode == "only" && apps.is_empty() {
        return Err("Pick at least one app in Settings, under Tunnel".into());
    }
    let config_path = dir.join("xray.json");
    std::fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap())
        .map_err(|e| e.to_string())?;
    let quick = engine::Quick {
        profile: profile.id.clone(),
        via,
        protocol: profile.protocol.clone(),
        name: profile.name.clone(),
        mtu: settings.mtu,
        dns: dns.iter().map(ToString::to_string).collect(),
        mode: mode.into(),
        apps,
        config: config_path,
        log: dir.join("xray.log"),
        data: dir.to_path_buf(),
        stats_port: stats,
        live: settings.live_changes,
    };
    std::fs::write(
        dir.join("quick.json"),
        serde_json::to_vec(&quick).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

/// For the VPN service: "" once ready, or why not.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_leonida_app_LeonidaVpn_prepareQuick(
    mut env: jni::JNIEnv,
    _: jni::objects::JObject,
    dir: jni::objects::JString,
    id: jni::objects::JString,
) -> jni::sys::jstring {
    let dir: String = env.get_string(&dir).map(String::from).unwrap_or_default();
    let id: String = env.get_string(&id).map(String::from).unwrap_or_default();
    let why = prepare(Path::new(&dir), &id).err().unwrap_or_default();
    env.new_string(why)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/// The saved servers for the servers widget, grouped like the app's list:
/// local servers, then each subscription. JSON: heads `{head}` and servers
/// `{id, name, country, protocol}`.
fn servers(dir: &Path) -> String {
    let Some(saved) = read_saved(&dir.join("state.json")) else {
        return "[]".into();
    };
    // Like the app: a subscription's information entries, like what's left,
    // aren't servers unless Settings says to list them.
    let info = |p: &crate::profile::Profile| {
        p.subscription_id.is_some()
            && p.host.as_deref().is_some_and(|h| {
                [
                    "1.1.1.1",
                    "0.0.0.0",
                    "127.0.0.1",
                    "8.8.8.8",
                    "localhost",
                    "1.0.0.1",
                ]
                .contains(&h)
            })
    };
    let show_info = saved.settings.info_entries == "servers";
    let entry = |p: &crate::profile::Profile| {
        let (flag, name) = clean(&p.name);
        let chosen = p
            .panel_icon
            .as_deref()
            .and_then(|i| i.strip_prefix("flag:"));
        let protocol = if p.kind == Kind::Openvpn {
            "OpenVPN".to_string()
        } else {
            match p.protocol.as_str() {
                "vmess" => "VMess",
                "vless" => "VLESS",
                "trojan" => "Trojan",
                "ss" => "Shadowsocks",
                "wireguard" => "WireGuard",
                "smart" => "Leoray",
                "ssh" => "SSH",
                "chain" => "Chain",
                crate::NEWER => "Needs update",
                other => other,
            }
            .to_string()
        };
        serde_json::json!({ "id": p.id, "name": name, "country": chosen.map(str::to_lowercase).or(flag), "protocol": protocol })
    };
    let mut list = Vec::new();
    let local: Vec<_> = saved
        .profiles
        .iter()
        .filter(|p| p.subscription_id.is_none())
        .collect();
    if !local.is_empty() {
        list.extend(local.into_iter().map(entry));
    }
    for sub in &saved.subscriptions {
        let items: Vec<_> = saved
            .profiles
            .iter()
            .filter(|p| p.subscription_id.as_ref() == Some(&sub.id) && (show_info || !info(p)))
            .collect();
        if items.is_empty() {
            continue;
        }
        list.extend(items.into_iter().map(entry));
    }
    serde_json::Value::from(list).to_string()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_leonida_app_Native_servers(
    mut env: jni::JNIEnv,
    _: jni::objects::JObject,
    dir: jni::objects::JString,
) -> jni::sys::jstring {
    let dir: String = env.get_string(&dir).map(String::from).unwrap_or_default();
    env.new_string(servers(Path::new(&dir)))
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/// A server's name as the app shows it: its flag's country apart, as a
/// lowercase code, and the rest without emoji and separators.
fn clean(name: &str) -> (Option<String>, String) {
    let letters: Vec<char> = name
        .chars()
        .filter(|c| (0x1F1E6..=0x1F1FF).contains(&(*c as u32)))
        .take(2)
        .collect();
    let country = (letters.len() == 2).then(|| {
        letters
            .iter()
            .map(|c| char::from(b'a' + (*c as u32 - 0x1F1E6) as u8))
            .collect::<String>()
    });
    let kept: String = name
        .chars()
        .map(|c| {
            let n = c as u32;
            let emoji = (0x1F000..=0x1FAFF).contains(&n)
                || (0x2600..=0x27BF).contains(&n)
                || (0xFE00..=0xFE0F).contains(&n)
                || n == 0x200D;
            if emoji || matches!(c, '|' | '•' | '·') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let text = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    (
        country,
        if text.is_empty() {
            name.trim().to_string()
        } else {
            text
        },
    )
}

/// Leonida itself, once it has opened in this process.
static APP: Mutex<Option<AppHandle>> = Mutex::new(None);

pub fn app_runs(app: &AppHandle) {
    *APP.lock().unwrap() = Some(app.clone());
}

/// How long each server takes to answer, in ms by id, with -1 for no answer.
/// Whether the servers widget puts the fastest servers first.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_leonida_app_Native_sorts(
    mut env: jni::JNIEnv,
    _: jni::objects::JObject,
    dir: jni::objects::JString,
) -> jni::sys::jboolean {
    let dir: String = env.get_string(&dir).map(String::from).unwrap_or_default();
    read_saved(&Path::new(&dir).join("state.json"))
        .is_none_or(|s| s.settings.sort_by_ping)
        .into()
}

fn pings(dir: &Path) -> String {
    let app = APP.lock().unwrap().clone();
    let alone = AppState::default();
    let running = app.as_ref().map(|a| a.state::<AppState>());
    let state: &AppState = running.as_deref().unwrap_or(&alone);
    if app.is_none() {
        let Some(saved) = read_saved(&dir.join("state.json")) else {
            return "{}".into();
        };
        *alone.data.lock().unwrap() = saved;
        *alone.path.lock().unwrap() = Some(dir.join("state.json"));
    }
    let mut set = tauri::async_runtime::block_on(async { ping_set(state, None) });
    let mut seen = Vec::new();
    let all = tauri::async_runtime::block_on(async {
        let mut all = serde_json::Map::new();
        while let Some(r) = set.join_next().await {
            if let Ok(p) = r {
                seen.push(crate::pinged(&p));
                all.insert(p.id, p.ms.map_or(-1, i64::from).into());
            }
        }
        all
    });
    crate::tested(state, &seen);
    crate::rank::rank(state);
    serde_json::Value::from(all).to_string()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_leonida_app_Native_pings(
    mut env: jni::JNIEnv,
    _: jni::objects::JObject,
    dir: jni::objects::JString,
) -> jni::sys::jstring {
    let dir: String = env.get_string(&dir).map(String::from).unwrap_or_default();
    env.new_string(pings(Path::new(&dir)))
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
