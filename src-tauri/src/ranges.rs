//! Which addresses go through the server, as the user wrote them: single
//! ones, networks like 10.0.0.0/8, and ranges like 10.0.0.1-10.0.0.50.

use crate::settings::Settings;
use std::net::IpAddr;

/// The first and last address, as numbers. IPv4 and IPv6 are kept apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Range {
    v6: bool,
    first: u128,
    last: u128,
}

fn number(ip: IpAddr) -> (bool, u128) {
    match ip {
        IpAddr::V4(a) => (false, u32::from(a).into()),
        IpAddr::V6(a) => (true, a.into()),
    }
}

fn bits(v6: bool) -> u32 {
    if v6 { 128 } else { 32 }
}

/// The last address there is.
fn end(v6: bool) -> u128 {
    if v6 { u128::MAX } else { u32::MAX.into() }
}

fn read(line: &str) -> Option<Range> {
    let ip = |s: &str| s.trim().parse::<IpAddr>().ok().map(number);
    if let Some((a, b)) = line.split_once('-') {
        let ((v6, first), (other, last)) = (ip(a)?, ip(b)?);
        return (v6 == other && first <= last).then_some(Range { v6, first, last });
    }
    let (address, size) = match line.split_once('/') {
        Some((a, n)) => (a, Some(n.trim().parse::<u32>().ok()?)),
        None => (line, None),
    };
    let (v6, at) = ip(address)?;
    let free = bits(v6).checked_sub(size.unwrap_or(bits(v6)))?;
    let rest = end(v6).checked_shr(bits(v6) - free).unwrap_or(0);
    Some(Range {
        v6,
        first: at & !rest,
        last: at | rest,
    })
}

/// Sorted, with those that touch made one.
fn parse(list: &[String]) -> Result<Vec<Range>, String> {
    let mut all = Vec::new();
    for line in list.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
        all.push(read(line).ok_or_else(|| {
            format!("{line} isn't an IP range. It looks like 10.0.0.0/8 or 10.0.0.1-10.0.0.50")
        })?);
    }
    all.sort();
    let mut out: Vec<Range> = Vec::new();
    for r in all {
        match out.last_mut() {
            Some(l) if l.v6 == r.v6 && r.first <= l.last.saturating_add(1) => {
                l.last = l.last.max(r.last);
            }
            _ => out.push(r),
        }
    }
    Ok(out)
}

/// Everything that isn't in these.
fn others(ranges: &[Range]) -> Vec<Range> {
    let mut out = Vec::new();
    for v6 in [false, true] {
        let mut from = Some(0);
        for r in ranges.iter().filter(|r| r.v6 == v6) {
            if let Some(first) = from
                && first < r.first
            {
                out.push(Range {
                    v6,
                    first,
                    last: r.first - 1,
                });
            }
            from = r.last.checked_add(1).filter(|n| *n <= end(v6));
        }
        if let Some(first) = from {
            out.push(Range {
                v6,
                first,
                last: end(v6),
            });
        }
    }
    out
}

/// As networks: an address and how many of its bits count.
fn networks(ranges: &[Range]) -> Vec<(IpAddr, u32)> {
    let mut out = Vec::new();
    for r in ranges {
        let mut at = r.first;
        loop {
            // The largest one that starts here and doesn't go past the end.
            let mut free = at.trailing_zeros().min(bits(r.v6));
            let size = |free: u32| 1u128.checked_shl(free).map_or(u128::MAX, |n| n - 1);
            while size(free) > r.last - at {
                free -= 1;
            }
            let ip = if r.v6 {
                IpAddr::V6(at.into())
            } else {
                IpAddr::V4(u32::try_from(at).unwrap_or(u32::MAX).into())
            };
            out.push((ip, bits(r.v6) - free));
            match at.checked_add(size(free)).and_then(|n| n.checked_add(1)) {
                Some(next) if next <= r.last => at = next,
                _ => break,
            }
        }
    }
    out
}

/// What's wrong with the list, for when it's changed.
pub fn check(s: &Settings) -> Result<(), String> {
    parse(&s.ranges).map(drop)
}

/// Only some addresses go through the server. Without any written down yet,
/// all of them still do.
pub fn chosen(s: &Settings) -> bool {
    matches!(s.ranges_mode.as_str(), "only" | "except")
        && parse(&s.ranges).is_ok_and(|r| !r.is_empty())
}

/// The networks that go around the server.
pub fn around(s: &Settings) -> Vec<(IpAddr, u32)> {
    split(s, "except")
}

/// The networks that go through it.
pub fn through(s: &Settings) -> Vec<(IpAddr, u32)> {
    split(s, "only")
}

fn split(s: &Settings, these: &str) -> Vec<(IpAddr, u32)> {
    if !chosen(s) {
        return Vec::new();
    }
    let ranges = parse(&s.ranges).unwrap_or_default();
    if s.ranges_mode == these {
        networks(&ranges)
    } else {
        networks(&others(&ranges))
    }
}

/// For OpenVPN when it sets the routes itself.
pub fn openvpn_routes(s: &Settings) -> Vec<String> {
    through(s)
        .into_iter()
        .map(|(ip, len)| match ip {
            IpAddr::V4(a) => {
                let mask = u32::MAX.checked_shl(32 - len).unwrap_or(0);
                format!("route {a} {} vpn_gateway", std::net::Ipv4Addr::from(mask))
            }
            IpAddr::V6(a) => format!("route-ipv6 {a}/{len}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(mode: &str, list: &[&str]) -> Settings {
        Settings {
            ranges_mode: mode.into(),
            ranges: list.iter().map(ToString::to_string).collect(),
            ..Default::default()
        }
    }

    fn text(l: Vec<(IpAddr, u32)>) -> Vec<String> {
        l.into_iter().map(|(a, n)| format!("{a}/{n}")).collect()
    }

    #[test]
    fn reads_what_people_write() {
        let s = set("only", &["10.1.2.3/8", " 1.1.1.1 ", "10.0.0.0/9", ""]);
        assert_eq!(text(through(&s)), ["1.1.1.1/32", "10.0.0.0/8"]);
        let s = set("only", &["10.0.0.1-10.0.0.6", "fd00::/8"]);
        assert_eq!(
            text(through(&s)),
            [
                "10.0.0.1/32",
                "10.0.0.2/31",
                "10.0.0.4/31",
                "10.0.0.6/32",
                "fd00::/8"
            ]
        );
        for bad in [
            "example.com",
            "10.0.0.0/33",
            "10.0.0.9-10.0.0.1",
            "1.1.1.1-::1",
            "1.1",
        ] {
            assert!(check(&set("only", &[bad])).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_rest_is_everything_else() {
        let s = set("except", &["128.0.0.0/1"]);
        assert_eq!(text(through(&s)), ["0.0.0.0/1", "::/0"]);
        assert_eq!(text(around(&s)), ["128.0.0.0/1"]);
        let s = set("only", &["0.0.0.0/0", "::/0"]);
        assert!(around(&s).is_empty());
        // Each address is on exactly one side.
        let s = set(
            "only",
            &["10.0.0.0/8", "10.5.0.0-11.0.0.7", "255.255.255.255"],
        );
        let count = |l: Vec<(IpAddr, u32)>| -> u64 {
            l.iter()
                .filter(|n| n.0.is_ipv4())
                .map(|n| 1u64 << (32 - n.1))
                .sum()
        };
        assert_eq!(count(through(&s)) + count(around(&s)), 1 << 32);
        assert_eq!(count(through(&s)), (1 << 24) + 8 + 1);
    }

    #[test]
    fn an_empty_list_changes_nothing() {
        for mode in ["", "only", "except"] {
            let s = set(mode, &[]);
            assert!(!chosen(&s) && through(&s).is_empty() && around(&s).is_empty());
        }
        assert!(!chosen(&set("", &["10.0.0.0/8"])));
    }

    #[test]
    fn openvpn_gets_routes() {
        assert_eq!(
            openvpn_routes(&set("only", &["10.0.0.0/8", "::1"])),
            ["route 10.0.0.0 255.0.0.0 vpn_gateway", "route-ipv6 ::1/128"]
        );
        assert_eq!(
            openvpn_routes(&set("only", &["0.0.0.0/0"])),
            ["route 0.0.0.0 0.0.0.0 vpn_gateway"]
        );
    }
}
