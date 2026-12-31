//! Advanced security: tests of the server in use. Each one is a fixed rule
//! about something that was seen, and what can't be told is said to be
//! unknown rather than fine or bad. Only `usual` asks Leo-v1.5.
//!
//! The pages it loads are small public ones, and no address is kept.

use crate::profile::{Kind, Profile};
use crate::settings::{Mode, Settings};
use crate::{AppState, Status, data_dir, place, rank};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;
use tauri::{AppHandle, Manager, State};

const TRACE: &str = "https://www.cloudflare.com/cdn-cgi/trace";
/// The same page, at an address only IPv6 reaches.
const TRACE_V6: &str = "https://[2606:4700:4700::1111]/cdn-cgi/trace";
/// Large sites that nobody else can have a certificate for.
const SECURE: [&str; 3] = [
    TRACE,
    "https://www.google.com/generate_204",
    "https://www.wikipedia.org/robots.txt",
];
/// Pages without encryption that always say the same.
const PLAIN: [(&str, &str); 3] = [
    ("http://detectportal.firefox.com/success.txt", "success"),
    (
        "http://www.msftconnecttest.com/connecttest.txt",
        "Microsoft Connect Test",
    ),
    (
        "http://captive.apple.com/hotspot-detect.html",
        "<HTML><HEAD><TITLE>Success</TITLE></HEAD><BODY>Success</BODY></HTML>",
    ),
];

/// What each failed test takes off the 10.
const COSTS: [(&str, u8); 8] = [
    ("certificates", 8),
    ("pages", 5),
    ("encryption", 4),
    ("address", 4),
    ("names", 3),
    ("server", 1),
    ("country", 1),
    ("usual", 1),
];

#[derive(Clone, Serialize, Deserialize)]
pub struct Test {
    name: String,
    /// None when it couldn't be told.
    fine: Option<bool>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Report {
    /// Out of 10. None if nothing could be loaded through the server.
    score: Option<u8>,
    tests: Vec<Test>,
    /// The country it came out in.
    exit: Option<String>,
    /// The one its name says.
    said: Option<String>,
    /// Unix time in seconds.
    at: u64,
}

fn score(tests: &[Test]) -> Option<u8> {
    let known = |name: &str| tests.iter().any(|t| t.name == name && t.fine.is_some());
    if !known("certificates") && !known("pages") {
        return None;
    }
    let lost: u8 = tests
        .iter()
        .filter(|t| t.fine == Some(false))
        .filter_map(|t| COSTS.iter().find(|c| c.0 == t.name))
        .map(|c| c.1)
        .sum();
    Some(10u8.saturating_sub(lost))
}

/// Loads pages through this local port, or like any app without one.
/// `bundled`: goes by the list of certificates browsers start from, so what
/// was added on this device doesn't count.
fn client(port: Option<u16>, bundled: bool) -> Option<reqwest::Client> {
    builder(port, bundled)?.build().ok()
}

fn builder(port: Option<u16>, bundled: bool) -> Option<reqwest::ClientBuilder> {
    let mut b = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10));
    if let Some(port) = port {
        b = b.proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{port}")).ok()?);
    }
    if bundled {
        let roots = webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .filter_map(|c| reqwest::Certificate::from_der(c.as_ref()).ok());
        b = b.tls_certs_only(roots);
    } else {
        b = crate::certificates(b);
    }
    Some(b)
}

struct Trace {
    ip: String,
    country: Option<String>,
}

async fn trace(client: &reqwest::Client, page: &str) -> Option<Trace> {
    let page = client.get(page).send().await.ok()?.text().await.ok()?;
    let ip = page.lines().find_map(|l| l.strip_prefix("ip="))?.trim();
    Some(Trace {
        ip: ip.to_string(),
        country: place::in_trace(&page),
    })
}

/// Whether a site showed its own certificate. None if it wasn't reached.
async fn genuine(client: &reqwest::Client, site: &str) -> Option<bool> {
    let Err(e) = client.get(site).send().await else {
        return Some(true);
    };
    let mut cause: Option<&dyn std::error::Error> = Some(&e);
    while let Some(c) = cause {
        if c.to_string().contains("peer certificate") {
            return Some(false);
        }
        cause = c.source();
    }
    None
}

/// Whether a page says what it always says. None if it wasn't reached, or
/// the server had trouble of its own.
async fn unchanged(client: &reqwest::Client, page: (&str, &str)) -> Option<bool> {
    let r = client.get(page.0).send().await.ok()?;
    let status = r.status();
    if status.is_server_error() || status.is_client_error() {
        return None;
    }
    let text = r.text().await.ok()?;
    Some(status.as_u16() == 200 && text.trim() == page.1)
}

/// Sums up a few tries: one that's bad again counts, unless it's just as bad
/// without the server. `control` is None when there's no way around it.
fn verdict(tries: &[Option<bool>], again: bool, control: Option<bool>) -> Option<bool> {
    if tries.contains(&Some(false)) {
        return (again && control.unwrap_or(true)).then_some(false);
    }
    tries.contains(&Some(true)).then_some(true)
}

async fn certificates(through: &reqwest::Client, around: Option<&reqwest::Client>) -> Option<bool> {
    let [a, b, c] = SECURE.map(|s| genuine(through, s));
    let tries: [_; 3] = tokio::join!(a, b, c).into();
    let bad = tries.iter().position(|t| *t == Some(false));
    let Some(bad) = bad else {
        return verdict(&tries, false, None);
    };
    let again = genuine(through, SECURE[bad]).await == Some(false);
    // An antivirus on this device can look inside too, with or without the
    // server. One site showing its own is enough to rule that out.
    let control = match around {
        Some(around) => {
            let [a, b, c] = SECURE.map(|s| genuine(around, s));
            let all: [_; 3] = tokio::join!(a, b, c).into();
            Some(all.contains(&Some(true)))
        }
        None => None,
    };
    verdict(&tries, again, control)
}

async fn pages(through: &reqwest::Client, around: Option<&reqwest::Client>) -> Option<bool> {
    let [a, b, c] = PLAIN.map(|p| unchanged(through, p));
    let tries: [_; 3] = tokio::join!(a, b, c).into();
    let Some(bad) = tries.iter().position(|t| *t == Some(false)) else {
        return verdict(&tries, false, None);
    };
    let again = unchanged(through, PLAIN[bad]).await == Some(false);
    let control = match around {
        Some(around) => Some(unchanged(around, PLAIN[bad]).await == Some(true)),
        None => None,
    };
    verdict(&tries, again, control)
}

/// Whether names are looked up away from the internet provider here. A
/// service that answers with who asked it tells. Only certain when that's in
/// another country than this device.
async fn names(here: Option<&Trace>, exit: Option<&Trace>) -> Option<bool> {
    let (here, exit) = (here?.country.as_deref()?, exit?.country.as_deref()?);
    if here == exit {
        return None;
    }
    let found = tokio::net::lookup_host(("whoami.akamai.net", 80));
    let found = tokio::time::timeout(Duration::from_secs(8), found).await;
    let asked = found.ok()?.ok()?.find_map(|a| match a.ip() {
        std::net::IpAddr::V4(a) => Some(a),
        std::net::IpAddr::V6(_) => None,
    })?;
    Some(place::country(asked)? != here)
}

/// Whether the server's name tells the country it's really in. Two lists have
/// to disagree with it, as each has mistakes.
fn as_said(said: Option<&str>, exit: Option<&Trace>) -> Option<bool> {
    let (said, exit) = (said?, exit?);
    let seen = exit.country.as_deref()?;
    let listed = exit.ip.parse().ok().and_then(place::country);
    if seen == said || listed.as_deref() == Some(said) {
        return Some(true);
    }
    listed.map(|_| false)
}

/// Whether an OpenVPN profile makes sure it's the server that answers, and
/// not another one of its users.
fn knows_server(config: &str) -> bool {
    const CHECKS: [&str; 7] = [
        "remote-cert-tls",
        "remote-cert-ku",
        "remote-cert-eku",
        "verify-x509-name",
        "peer-fingerprint",
        "ns-cert-type",
        "secret",
    ];
    config.lines().any(|l| {
        let word = l.split_whitespace().next().unwrap_or_default();
        CHECKS.contains(&word.trim_matches(['<', '>']))
    })
}

/// Whether what goes to the server can't be read on the way.
fn encrypted(p: &Profile) -> Option<bool> {
    if p.kind != Kind::Openvpn {
        return crate::xray::encrypted(&p.raw);
    }
    let value = |name: &str| {
        p.raw
            .lines()
            .filter_map(|l| l.trim().split_once(char::is_whitespace))
            .filter(|(k, _)| *k == name)
            .map(|(_, v)| v.trim().to_ascii_lowercase())
            .next_back()
    };
    Some(match value("data-ciphers").or(value("ncp-ciphers")) {
        Some(list) => !list.split(':').any(|c| c == "none"),
        None => value("cipher").as_deref() != Some("none"),
    })
}

fn saved(state: &AppState) -> HashMap<String, Report> {
    data_dir(state)
        .ok()
        .and_then(|d| std::fs::read(d.join("safety.json")).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Turned off: what it found goes.
pub fn forget(state: &AppState) {
    if let Ok(dir) = data_dir(state) {
        let _ = std::fs::remove_file(dir.join("safety.json"));
    }
}

/// The last report of each server, by profile.
#[tauri::command]
pub fn safety_reports(state: State<AppState>) -> HashMap<String, Report> {
    let mut all = saved(&state);
    let data = state.data.lock().unwrap();
    if !data.settings.checks_safety() {
        return HashMap::new();
    }
    data.profiles
        .iter()
        .filter_map(|p| Some((p.id.clone(), all.remove(&rank::key(p))?)))
        .collect()
}

/// Tests the server in use. `said` is the country its name tells.
#[tauri::command]
pub async fn check_safety(said: Option<String>, app: AppHandle) -> Result<Report, String> {
    const GONE: &str = "Connect first";
    let state = app.state::<AppState>();
    if crate::critical::quarantined() {
        return Err("Update Leonida first".into());
    }
    let now = || match &*state.status.lock().unwrap() {
        Status::Connected {
            profile_id,
            since,
            tunnel,
            ..
        } => Some((profile_id.clone(), *since, *tunnel)),
        Status::Disconnected => None,
    };
    let began = now().ok_or(GONE)?;
    let (id, _, tunnel) = began.clone();
    let settings = state.data.lock().unwrap().settings.clone();
    let via = state.via.lock().unwrap().clone();
    let listed = {
        let data = state.data.lock().unwrap();
        data.profiles.iter().find(|p| p.id == id).cloned()
    };
    let listed = listed.ok_or(GONE)?;
    let server = via.unwrap_or_else(|| listed.clone());

    let ports = *state.check_ports.lock().unwrap();
    let apps = whole(&settings);
    // OpenVPN sets the routes itself: like any app then, if all of them go
    // through. A phone's own apps can't be looked at from here.
    let alone = cfg!(desktop) && ports.is_none() && server.kind == Kind::Openvpn && apps;
    #[allow(unused_mut)]
    let mut through = match ports {
        Some((through, _)) => client(Some(through), true),
        None if alone => client(None, false),
        None => None,
    };
    #[allow(unused_mut)]
    let mut around = ports.and_then(|(_, around)| client(Some(around), true));
    // Into OpenVPN's tunnel, and around it as Android leaves Leonida out.
    #[cfg(target_os = "android")]
    if server.kind == Kind::Openvpn
        && !settings.ovpn_routes
        && let Some(b) = builder(None, true)
        && let Some(b) = crate::into_tun(b, &settings).await
    {
        through = b.build().ok();
        around = client(None, true);
    }

    let mut tests = Vec::new();
    let mut test = |name: &str, fine: Option<bool>| {
        tests.push(Test {
            name: name.into(),
            fine,
        });
    };
    test("encryption", encrypted(&server));
    if server.kind == Kind::Openvpn {
        test("server", Some(knows_server(&server.raw)));
    }
    let mut exit = None;
    if let Some(through) = &through {
        let here = async {
            match &around {
                Some(c) => trace(c, TRACE).await,
                None => None,
            }
        };
        let (secure, same, out, here) = tokio::join!(
            certificates(through, around.as_ref()),
            pages(through, around.as_ref()),
            trace(through, TRACE),
            here
        );
        test("certificates", secure);
        test("pages", same);
        let mut hidden = match (&out, &here) {
            (Some(out), Some(here)) => Some(out.ip != here.ip),
            _ => None,
        };
        // What the other apps on a computer get, when all go through.
        if cfg!(desktop) && ports.is_some() && tunnel && apps {
            if let (Some(plain), Some(here), Some(around), Some(true)) =
                (client(None, false), &here, &around, hidden)
            {
                let six = async {
                    let (a, b) = tokio::join!(trace(&plain, TRACE_V6), trace(around, TRACE_V6));
                    a.zip(b).is_some_and(|(a, b)| a.ip == b.ip)
                };
                let (seen, six) = tokio::join!(trace(&plain, TRACE), six);
                hidden = Some(!six && seen.is_none_or(|s| s.ip != here.ip));
            }
            test("names", names(here.as_ref(), out.as_ref()).await);
        }
        test("address", hidden);
        if said.is_some() {
            test("country", as_said(said.as_deref(), out.as_ref()));
        }
        exit = out.and_then(|o| o.country);
    }

    let mut all = saved(&state);
    // A smart server's own report is about whichever it picked.
    let before = all.get(&rank::key(&server)).and_then(|r| r.exit.clone());
    let moved = before.zip(exit.clone()).map(|(a, b)| a != b);
    let handle = app.clone();
    let asked = server.clone();
    let differs = tauri::async_runtime::spawn_blocking(move || {
        rank::changed(&handle.state::<AppState>(), &asked)
    });
    let differs = differs.await.ok().flatten();
    let usual = match (moved, differs) {
        (Some(true), _) | (_, Some(true)) => Some(false),
        (None, None) => None,
        _ => Some(true),
    };
    test("usual", usual);

    // Disconnected or moved on in between: some of it is about something else.
    if now().as_ref() != Some(&began) {
        return Err(GONE.into());
    }
    let report = Report {
        score: score(&tests),
        tests,
        exit,
        said,
        at: crate::now_ms() as u64 / 1000,
    };
    if state.data.lock().unwrap().settings.checks_safety() {
        let known: Vec<String> = {
            let data = state.data.lock().unwrap();
            data.profiles
                .iter()
                .flat_map(|p| {
                    let members = p.smart.iter().flat_map(|s| s.members.iter());
                    std::iter::once(p).chain(members).map(rank::key)
                })
                .collect()
        };
        all.retain(|k, _| known.contains(k));
        all.insert(rank::key(&listed), report.clone());
        all.insert(rank::key(&server), report.clone());
        if let (Ok(dir), Ok(text)) = (data_dir(&state), serde_json::to_vec(&all)) {
            let _ = std::fs::write(dir.join("safety.json"), text);
        }
    }
    Ok(report)
}

/// Everything on this computer goes through, the page asked for included.
fn whole(s: &Settings) -> bool {
    let cloudflare = |l: &String| l.contains("cloudflare");
    s.mode == Mode::All && !crate::ranges::chosen(s) && !s.direct.iter().any(cloudflare)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tests(l: &[(&str, Option<bool>)]) -> Vec<Test> {
        l.iter()
            .map(|(n, fine)| Test {
                name: n.to_string(),
                fine: *fine,
            })
            .collect()
    }

    #[test]
    fn scores() {
        let ok = Some(true);
        let bad = Some(false);
        let s = |l: &[(&str, Option<bool>)]| score(&tests(l));
        assert_eq!(s(&[("certificates", ok), ("pages", ok)]), Some(10));
        assert_eq!(s(&[("certificates", bad), ("pages", bad)]), Some(0));
        assert_eq!(s(&[("pages", ok), ("country", bad)]), Some(9));
        // Unknown isn't bad.
        assert_eq!(s(&[("pages", ok), ("names", None)]), Some(10));
        // Nothing went through, so there's nothing to go by.
        assert_eq!(s(&[("encryption", ok), ("pages", None)]), None);
    }

    #[test]
    fn needs_to_be_sure() {
        let (ok, bad) = (Some(true), Some(false));
        assert_eq!(verdict(&[ok, None, None], false, None), ok);
        assert_eq!(verdict(&[None, None, None], false, None), None);
        assert_eq!(verdict(&[ok, bad, ok], true, ok), bad);
        // Only once, or without the server too.
        assert_eq!(verdict(&[ok, bad, ok], false, ok), None);
        assert_eq!(verdict(&[ok, bad, ok], true, bad), None);
        assert_eq!(verdict(&[ok, bad, ok], true, None), bad);
    }

    #[test]
    fn countries() {
        let at = |ip: &str, c: &str| Trace {
            ip: ip.into(),
            country: Some(c.into()),
        };
        let german = at("88.198.0.1", "DE");
        assert_eq!(as_said(Some("DE"), Some(&german)), Some(true));
        assert_eq!(as_said(Some("JP"), Some(&german)), Some(false));
        // One of the two lists agrees with the name.
        assert_eq!(
            as_said(Some("DE"), Some(&at("88.198.0.1", "NL"))),
            Some(true)
        );
        // Only one knows.
        assert_eq!(as_said(Some("JP"), Some(&at("10.0.0.1", "NL"))), None);
        assert_eq!(as_said(None, Some(&german)), None);
    }

    #[test]
    fn openvpn_profiles() {
        assert!(knows_server("client\n  remote-cert-tls server\n"));
        assert!(knows_server("<secret>\nx\n</secret>"));
        assert!(!knows_server("client\n# remote-cert-tls server\n"));
    }

    /// Tries it on real servers, without connecting Leonida to them. Each gets
    /// its own xray that only this test uses. LEONIDA_STATE is a state.json,
    /// which is only read, and no name or address is printed.
    #[tokio::test]
    #[ignore = "needs real servers"]
    async fn real_servers() {
        use std::io::Write;
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let text = std::fs::read(std::env::var("LEONIDA_STATE").unwrap()).unwrap();
        let state: serde_json::Value = serde_json::from_slice(&text).unwrap();
        let profiles: Vec<Profile> = serde_json::from_value(state["profiles"].clone()).unwrap();
        let mut all = tokio::task::JoinSet::new();
        let few = std::sync::Arc::new(tokio::sync::Semaphore::new(5));
        for (i, p) in profiles.into_iter().enumerate() {
            let few = few.clone();
            all.spawn(async move {
                let _one = few.acquire().await;
                let flag: Vec<u32> = p.name.chars().map(|c| c as u32).collect();
                let said = flag.windows(2).find_map(|w| {
                    let letter = |c: u32| {
                        (0x1f1e6..=0x1f1ff)
                            .contains(&c)
                            .then(|| (b'A' + (c - 0x1f1e6) as u8) as char)
                    };
                    Some([letter(w[0])?, letter(w[1])?].iter().collect::<String>())
                });
                let mut config = match crate::xray::config(&p.raw, &Settings::default()) {
                    Ok(c) => c,
                    Err(_) => return (i, format!("{} can't be read", p.protocol)),
                };
                config["inbounds"] = serde_json::json!([]);
                config["log"] = serde_json::json!({ "loglevel": "none" });
                let (through, around) = crate::xray::check_ports(&mut config).unwrap();
                let mut xray = std::process::Command::new(std::env::var("XRAY").unwrap())
                    .args(["run", "-c", "stdin:"])
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::null())
                    .spawn()
                    .unwrap();
                let mut to = xray.stdin.take().unwrap();
                to.write_all(config.to_string().as_bytes()).unwrap();
                drop(to);
                tokio::time::sleep(Duration::from_secs(2)).await;
                let through = client(Some(through), true).unwrap();
                let around = client(Some(around), true).unwrap();
                let began = std::time::Instant::now();
                let (secure, same, out, here) = tokio::join!(
                    certificates(&through, Some(&around)),
                    pages(&through, Some(&around)),
                    trace(&through, TRACE),
                    trace(&around, TRACE)
                );
                let took = began.elapsed().as_millis();
                let _ = xray.kill();
                let _ = xray.wait();
                let hidden = out.as_ref().zip(here.as_ref()).map(|(a, b)| a.ip != b.ip);
                let found = tests(&[
                    ("encryption", encrypted(&p)),
                    ("certificates", secure),
                    ("pages", same),
                    ("address", hidden),
                    ("country", as_said(said.as_deref(), out.as_ref())),
                ]);
                let each: Vec<String> = found
                    .iter()
                    .map(|t| format!("{} {:?}", t.name, t.fine))
                    .collect();
                let exit = out.and_then(|o| o.country);
                let (score, each) = (score(&found), each.join(", "));
                (
                    i,
                    format!(
                        "{} {score:?}: {each}; says {said:?}, is {exit:?}; {took} ms",
                        p.protocol
                    ),
                )
            });
        }
        let mut lines = all.join_all().await;
        lines.sort();
        for (i, line) in lines {
            println!("{i} {line}");
        }
    }
}
