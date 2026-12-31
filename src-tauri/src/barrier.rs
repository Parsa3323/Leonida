//! The kill switch on computers: from connecting until the user disconnects,
//! the system's own firewall lets nothing out but the tunnel and what makes
//! it.
//!
//! Leonida's admin helper (see `tunnel`) sets it up, but the rules belong to
//! the system: they stay when the tunnel drops, and when Leonida or its helper
//! crashes. Nothing here lasts through a restart of the computer, so nobody is
//! ever locked out for good.
//!
//! Three things may leave: what goes into the tunnel, xray and OpenVPN
//! themselves, and connections to the server's own address. Windows knows
//! those programs by their file, Linux by a mark on their packets, and a Mac
//! by the group xray runs in.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg_attr(windows, path = "barrier/windows.rs")]
#[cfg_attr(target_os = "linux", path = "barrier/linux.rs")]
#[cfg_attr(target_os = "macos", path = "barrier/macos.rs")]
#[cfg_attr(mobile, path = "barrier/none.rs")]
mod system;

/// On every packet xray and the helper send, on Linux.
#[cfg(any(target_os = "linux", test))]
pub const MARK: u32 = 0x4c_454f;
/// The group xray runs in, on a Mac.
#[cfg(any(target_os = "macos", test))]
pub const GROUP: u32 = 19557;

/// The local network, as in `Settings::lan_direct`.
const LAN: [(Ipv4Addr, u8); 6] = [
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(169, 254, 0, 0), 16),
    (Ipv4Addr::new(224, 0, 0, 0), 24),
    (Ipv4Addr::new(255, 255, 255, 255), 32),
];
const LAN_V6: [(&str, u8); 3] = [("fe80::", 10), ("fc00::", 7), ("ff02::", 16)];

/// What may get out besides the tunnel's own programs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// The server's addresses, for what connects from outside xray.
    pub servers: Vec<IpAddr>,
    pub lan: bool,
    /// The addresses of the tunnel's own adapters, once they're there.
    pub tunnels: Vec<IpAddr>,
}

#[derive(Serialize, Deserialize)]
pub struct Lookup {
    pub hosts: Vec<String>,
    pub dns: Vec<Ipv4Addr>,
}

// --- the helper's side ---

/// Puts these rules in place, instead of any that are.
pub fn raise(plan: &Plan) -> Result<(), String> {
    adapters(plan)
        .and_then(|a| system::raise(plan, &a))
        .map_err(|e| format!("Leonida couldn't block connections without the VPN. {e}"))
}

pub fn lower() -> Result<(), String> {
    system::lower().map_err(|e| {
        format!("Leonida couldn't unblock the internet. Restarting the computer does. {e}")
    })
}

#[cfg(any(unix, test))]
fn is_name(adapter: &str) -> bool {
    (1..=15).contains(&adapter.len())
        && adapter
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

/// The adapter of Leonida's own tunnel has this address. On a Mac, xray takes
/// the one after the gateway's.
pub const OWN: IpAddr = IpAddr::V4(Ipv4Addr::new(
    172,
    19,
    83,
    if cfg!(target_os = "macos") { 2 } else { 1 },
));

/// The adapters with the tunnel's addresses. A new one can take a moment to
/// have its own.
fn adapters(plan: &Plan) -> Result<Vec<if_addrs::Interface>, String> {
    let mut found = Vec::new();
    for ip in &plan.tunnels {
        let mut tries = 0;
        found.push(loop {
            let all = if_addrs::get_if_addrs().map_err(|e| e.to_string())?;
            if let Some(i) = all.into_iter().find(|i| i.ip() == *ip) {
                break i;
            }
            tries += 1;
            if tries > 30 {
                return Err("The tunnel's network adapter wasn't found".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        });
    }
    // Names end up in a firewall's rules.
    #[cfg(unix)]
    if found.iter().any(|i| !is_name(&i.name)) {
        return Err("The tunnel's adapter has an unusual name".into());
    }
    Ok(found)
}

/// The addresses of these names, asked around the tunnel: while everything is
/// blocked, the system can't look them up.
pub fn find(ask: &Lookup) -> HashMap<String, Ipv4Addr> {
    std::thread::scope(|s| {
        let all: Vec<_> = ask
            .hosts
            .iter()
            .map(|h| {
                (
                    h,
                    s.spawn(|| {
                        h.parse()
                            .ok()
                            .or_else(|| ask.dns.iter().find_map(|dns| query(h, *dns)))
                    }),
                )
            })
            .collect();
        all.into_iter()
            .filter_map(|(h, t)| Some((h.clone(), t.join().ok()??)))
            .collect()
    })
}

fn query(host: &str, dns: Ipv4Addr) -> Option<Ipv4Addr> {
    let mut id = [0u8; 2];
    getrandom::fill(&mut id).ok()?;
    let packet = question(host, id)?;
    let socket: UdpSocket = system::outside()?;
    socket.connect((dns, 53)).ok()?;
    let mut answer = [0u8; 1500];
    for wait in [1200, 1800] {
        socket.send(&packet).ok()?;
        socket
            .set_read_timeout(Some(Duration::from_millis(wait)))
            .ok()?;
        while let Ok(n) = socket.recv(&mut answer) {
            if answer[..n].starts_with(&id) {
                return address_in(&answer[..n]);
            }
        }
    }
    None
}

/// A DNS question for a name's IPv4 address.
fn question(host: &str, id: [u8; 2]) -> Option<Vec<u8>> {
    let mut p = vec![id[0], id[1], 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in host.trim_end_matches('.').split('.') {
        let n = u8::try_from(label.len())
            .ok()
            .filter(|n| (1..64).contains(n))?;
        p.push(n);
        p.extend(label.bytes());
    }
    p.extend([0, 0, 1, 0, 1]);
    (host.len() < 254).then_some(p)
}

/// The first IPv4 address in a DNS answer.
fn address_in(p: &[u8]) -> Option<Ipv4Addr> {
    let word = |at: usize| {
        Some(usize::from(u16::from_be_bytes([
            *p.get(at)?,
            *p.get(at + 1)?,
        ])))
    };
    let past_name = |mut at: usize| loop {
        match *p.get(at)? {
            0 => return Some(at + 1),
            n if n >= 0xc0 => return Some(at + 2),
            n => at += usize::from(n) + 1,
        }
    };
    let mut at = 12;
    for _ in 0..word(4)? {
        at = past_name(at)? + 4;
    }
    for _ in 0..word(6)? {
        at = past_name(at)?;
        let (kind, class, len) = (word(at)?, word(at + 2)?, word(at + 8)?);
        let data = p.get(at + 10..at + 10 + len)?;
        if (kind, class) == (1, 1)
            && let Ok(ip) = <[u8; 4]>::try_from(data)
        {
            return Some(ip.into());
        }
        at += 10 + len;
    }
    None
}

/// The whole table for nftables. Loaded in one go, so there's no moment
/// without rules.
#[cfg(any(target_os = "linux", test))]
fn nft_rules(plan: &Plan, adapters: &[&str]) -> String {
    let nets = |v4: bool| {
        let list: Vec<String> = if v4 {
            LAN.iter().map(|(a, n)| format!("{a}/{n}")).collect()
        } else {
            LAN_V6.iter().map(|(a, n)| format!("{a}/{n}")).collect()
        };
        list.join(", ")
    };
    let (lan4, lan6) = (nets(true), nets(false));
    let mut tunnels = vec!["\"leonida0\"".to_string()];
    let others = adapters.iter().filter(|a| **a != "leonida0");
    tunnels.extend(others.map(|a| format!("\"{a}\"")));
    let tunnels = tunnels.join(", ");
    let mut out = String::new();
    for ip in &plan.servers {
        let family = if ip.is_ipv4() { "ip" } else { "ip6" };
        out += &format!("    {family} daddr {ip} accept\n");
    }
    if plan.lan {
        // Not the router's name server, which asks outside.
        out += &format!(
            "    meta l4proto {{ tcp, udp }} th dport {{ 53, 853 }} drop\n    ip daddr {{ {lan4} }} accept\n    ip6 daddr {{ {lan6} }} accept\n"
        );
    } else {
        // Answers to devices this connection is shared with.
        out += &format!("    ct direction reply ip daddr {{ {lan4} }} accept\n");
    }
    format!(
        "add table inet leonida
delete table inet leonida
table inet leonida {{
  chain out {{
    type filter hook output priority 0; policy drop;
    oifname \"lo\" accept
    oifname {{ {tunnels} }} accept
    meta mark {MARK:#x} accept
    udp sport 68 udp dport 67 accept
    udp sport 546 udp dport 547 accept
    icmpv6 type {{ nd-router-solicit, nd-neighbor-solicit, nd-neighbor-advert }} accept
{out}  }}
  chain through {{
    type filter hook forward priority 0; policy drop;
    oifname {{ {tunnels} }} accept
    iifname {{ {tunnels} }} accept
    ip daddr {{ {lan4} }} accept
    ip6 daddr {{ {lan6} }} accept
  }}
}}
"
    )
}

/// The rules of the anchor for a Mac's packet filter. The first that fits
/// counts.
#[cfg(any(target_os = "macos", test))]
fn pf_rules(plan: &Plan, adapters: &[&str]) -> String {
    // Without states, as those only begin with a new connection: what's open to
    // the server, or in the tunnel, goes on when this goes up later.
    let mut r = String::from("pass quick on lo0 all no state\n");
    for a in adapters {
        r += &format!("pass quick on {a} all no state\n");
    }
    r += &format!("pass out quick proto {{ tcp, udp }} all group {GROUP}\n");
    for ip in &plan.servers {
        let family = if ip.is_ipv4() { "inet" } else { "inet6" };
        r += &format!("pass out quick {family} from any to {ip} no state\n");
    }
    r += "pass out quick inet proto udp from any port 68 to any port 67\n";
    r += "pass out quick inet6 proto udp from any port 546 to any port 547\n";
    r += "pass out quick inet6 proto ipv6-icmp all icmp6-type { routersol, neighbrsol, neighbradv }\n";
    let lan4 = LAN.map(|(a, n)| format!("{a}/{n}")).join(", ");
    if plan.lan {
        let lan6 = LAN_V6.map(|(a, n)| format!("{a}/{n}")).join(", ");
        // Not the router's name server, which asks outside.
        r += "block drop out quick proto { tcp, udp } from any to any port { 53, 853 }\n";
        r += &format!("pass out quick inet from any to {{ {lan4} }}\n");
        r += &format!("pass out quick inet6 from any to {{ {lan6} }}\n");
    } else {
        // For devices this connection is shared with. Answers follow.
        r += &format!("pass in quick inet proto {{ tcp, udp }} from {{ {lan4} }} to any\n");
    }
    r + "block drop out quick all\n"
}

// --- Leonida's side ---

/// Nothing gets out but the tunnel now.
static UP: AtomicBool = AtomicBool::new(false);

pub fn up() -> bool {
    UP.load(Ordering::SeqCst)
}

/// True when that changed.
pub fn set_up(on: bool) -> bool {
    UP.swap(on, Ordering::SeqCst) != on
}

/// The rules of a Leonida that crashed are still there.
pub fn left_behind() -> bool {
    system::raised()
}

/// Servers' addresses, from the last time they were looked up.
static KNOWN: Mutex<BTreeMap<String, Ipv4Addr>> = Mutex::new(BTreeMap::new());

pub fn learn(host: &str, ip: Ipv4Addr) {
    KNOWN.lock().unwrap().insert(host.into(), ip);
}

pub fn known(host: &str) -> Option<IpAddr> {
    let host = host.trim_matches(['[', ']']);
    host.parse()
        .ok()
        .or_else(|| KNOWN.lock().unwrap().get(host).map(|ip| IpAddr::V4(*ip)))
}

/// Marks everything a config sends, so the rules let it out.
pub fn mark(config: &mut serde_json::Value) {
    #[cfg(any(target_os = "linux", test))]
    if let Some(all) = config["outbounds"].as_array_mut() {
        for out in all {
            out["streamSettings"]["sockopt"]["mark"] = MARK.into();
        }
    }
    #[cfg(not(any(target_os = "linux", test)))]
    let _ = config;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(lan: bool) -> Plan {
        Plan {
            servers: vec![
                "203.0.113.7".parse().unwrap(),
                "2001:db8::7".parse().unwrap(),
            ],
            lan,
            tunnels: Vec::new(),
        }
    }

    #[test]
    fn blocks_all_but_the_tunnel_on_linux() {
        let r = nft_rules(&plan(true), &["leonida0", "tun3"]);
        assert!(r.starts_with("add table inet leonida\ndelete table inet leonida\n"));
        assert_eq!(r.matches("policy drop").count(), 2);
        assert!(r.contains("oifname { \"leonida0\", \"tun3\" } accept"));
        assert!(
            r.contains("ip daddr 203.0.113.7 accept") && r.contains("ip6 daddr 2001:db8::7 accept")
        );
        assert!(r.contains("meta mark 0x4c454f accept"));
        // The router's name server comes before the rest of the local network.
        let at = |w: &str| r.find(w).unwrap();
        assert!(at("dport { 53, 853 } drop") < at("ip daddr { 10.0.0.0/8"));
        // Without it, only answers go to the local network.
        let r = nft_rules(&plan(false), &[]);
        let out = r.split("chain through").next().unwrap();
        assert!(!out.contains("    ip daddr { 10.0.0.0/8"));
        assert!(out.contains("ct direction reply ip daddr { 10.0.0.0/8"));
        assert_eq!(r.matches('{').count(), r.matches('}').count());
    }

    #[test]
    fn blocks_all_but_the_tunnel_on_a_mac() {
        for lan in [true, false] {
            let r = pf_rules(&plan(lan), &["tun3"]);
            assert!(r.ends_with("block drop out quick all\n"));
            assert!(r.contains("pass quick on tun3 all no state\n"));
            assert!(r.contains("pass out quick inet from any to 203.0.113.7 no state\n"));
            assert_eq!(r.contains("port { 53, 853 }"), lan);
        }
        let before = pf_rules(&Plan::default(), &[]);
        assert!(!before.contains("tun3") && before.contains("group 19557"));
    }

    #[test]
    fn an_adapter_is_only_a_name() {
        assert!(is_name("utun5") && is_name("leonida0"));
        for bad in ["", "a b", "x\"", "x\npass all", "sixteen-letters-x"] {
            assert!(!is_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn reads_dns_answers() {
        let q = question("vpn.example.com", [1, 2]).unwrap();
        assert_eq!(&q[12..17], b"\x03vpn\x07");
        assert!(question("a..b", [0, 0]).is_none());
        // One question, an alias, then the address.
        let mut a = q.clone();
        (a[2], a[3], a[7]) = (0x81, 0x80, 2);
        a.extend([0xc0, 12, 0, 5, 0, 1, 0, 0, 0, 60, 0, 2, 0xc0, 16]);
        a.extend([0xc0, 16, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 203, 0, 113, 9]);
        assert_eq!(address_in(&a), Some(Ipv4Addr::new(203, 0, 113, 9)));
        // Cut anywhere, it's no answer rather than a crash.
        for n in 0..a.len() {
            assert_eq!(address_in(&a[..n]), None);
        }
        // A name that points at itself.
        assert_eq!(
            address_in(&[0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0xc0]),
            None
        );
    }

    #[test]
    fn marks_every_way_out() {
        let mut c = serde_json::json!({ "outbounds": [
            { "tag": "proxy", "streamSettings": { "sockopt": { "interface": "tun0" } } },
            { "tag": "direct" },
        ] });
        mark(&mut c);
        assert_eq!(c["outbounds"][0]["streamSettings"]["sockopt"]["mark"], MARK);
        assert_eq!(
            c["outbounds"][0]["streamSettings"]["sockopt"]["interface"],
            "tun0"
        );
        assert_eq!(c["outbounds"][1]["streamSettings"]["sockopt"]["mark"], MARK);
    }

    /// The real rules, on this computer: nothing gets out, then only the
    /// server's address does, and all of it again once they're gone. Needs
    /// admin, and cuts the internet for a few seconds.
    #[test]
    #[ignore = "needs admin, and blocks this computer's internet for a moment"]
    fn nothing_gets_out() {
        use std::net::TcpStream;
        struct Lower;
        impl Drop for Lower {
            fn drop(&mut self) {
                let _ = lower();
            }
        }
        let open = |to: &str| {
            TcpStream::connect_timeout(&to.parse().unwrap(), Duration::from_secs(4)).is_ok()
        };
        let (a, b) = ("1.1.1.1:443", "8.8.8.8:443");
        assert!(
            open(a) && open(b) && looked_up(),
            "no internet to begin with"
        );
        // One that's open already has to stop too.
        let mut before = TcpStream::connect(b).unwrap();
        let _end = Lower;
        let mut plan = Plan {
            lan: true,
            ..Plan::default()
        };
        raise(&plan).unwrap();
        assert!(left_behind() && !open(a) && !open(b), "it got out");
        assert!(!looked_up(), "a lookup got out");
        use std::io::{Read, Write};
        let _ = before.set_read_timeout(Some(Duration::from_secs(3)));
        // The start of a TLS hello that the server would refuse.
        let _ = before.write_all(b"GET / HTTP/1.0\r\n\r\n");
        assert!(
            !matches!(before.read(&mut [0; 16]), Ok(n) if n > 0),
            "an open one went on"
        );
        // The helper can still look a server up.
        let ask = Lookup {
            hosts: vec!["one.one.one.one".into()],
            dns: vec![Ipv4Addr::new(1, 1, 1, 1)],
        };
        let found = find(&ask);
        assert!(
            found.contains_key("one.one.one.one"),
            "couldn't look a server up"
        );
        plan.servers = vec!["1.1.1.1".parse().unwrap()];
        raise(&plan).unwrap();
        assert!(open(a) && !open(b), "only the server may be reached");
        lower().unwrap();
        assert!(!left_behind() && open(a) && open(b), "still blocked");
    }

    /// By another program, as Leonida itself may ask.
    fn looked_up() -> bool {
        let out = std::process::Command::new("nslookup")
            .args(["-timeout=2", "example.com", "8.8.8.8"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).contains("Name:")
    }
}
