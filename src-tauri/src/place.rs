//! Phones: which country a server is in, for the earth on the connection
//! page. Looked up in a list that comes with Leonida, so nobody is asked.

use std::net::Ipv4Addr;

/// Made by scripts/countries.mjs, which says how it's laid out.
static LIST: &[u8] = include_bytes!("../data/countries.bin");

/// Networks that answer near whoever asks, so their address says nothing
/// about where the server behind them is: Cloudflare's and Fastly's.
const EVERYWHERE: [(Ipv4Addr, u32); 17] = [
    (Ipv4Addr::new(173, 245, 48, 0), 20),
    (Ipv4Addr::new(103, 21, 244, 0), 22),
    (Ipv4Addr::new(103, 22, 200, 0), 22),
    (Ipv4Addr::new(103, 31, 4, 0), 22),
    (Ipv4Addr::new(141, 101, 64, 0), 18),
    (Ipv4Addr::new(108, 162, 192, 0), 18),
    (Ipv4Addr::new(190, 93, 240, 0), 20),
    (Ipv4Addr::new(188, 114, 96, 0), 20),
    (Ipv4Addr::new(197, 234, 240, 0), 22),
    (Ipv4Addr::new(198, 41, 128, 0), 17),
    (Ipv4Addr::new(162, 158, 0, 0), 15),
    (Ipv4Addr::new(104, 16, 0, 0), 13),
    (Ipv4Addr::new(104, 24, 0, 0), 14),
    (Ipv4Addr::new(172, 64, 0, 0), 13),
    (Ipv4Addr::new(131, 0, 72, 0), 22),
    (Ipv4Addr::new(151, 101, 0, 0), 16),
    (Ipv4Addr::new(199, 232, 0, 0), 16),
];

/// The country's two letters, like "DE".
pub fn country(ip: Ipv4Addr) -> Option<String> {
    // The list has a few of the addresses that only mean something at home.
    let home = ip.is_private() || ip.is_loopback() || ip.is_link_local();
    let ip = u32::from(ip);
    if home
        || EVERYWHERE
            .iter()
            .any(|&(net, bits)| (ip ^ u32::from(net)) >> (32 - bits) == 0)
    {
        return None;
    }
    let mut list = LIST.iter().copied();
    let mut start = 0u64;
    let mut found = 0u16;
    'entries: loop {
        let mut gap = 0u64;
        for place in 0.. {
            let Some(b) = list.next() else {
                break 'entries;
            };
            gap |= u64::from(b & 127) << (7 * place);
            if b < 128 {
                break;
            }
        }
        start += gap;
        if start > u64::from(ip) {
            break;
        }
        found = u16::from_le_bytes([list.next()?, list.next()?]);
    }
    let code = found.checked_sub(1)?;
    let letter = |n: u16| char::from(b'A' + u8::try_from(n).unwrap_or(0));
    Some([letter(code / 26), letter(code % 26)].iter().collect())
}

/// The country in what Cloudflare's trace page says, which is where the
/// connection comes out.
pub fn in_trace(page: &str) -> Option<String> {
    let code = page.lines().find_map(|l| l.strip_prefix("loc="))?.trim();
    // XX is unknown, and T1 is Tor.
    (code.len() == 2 && code != "XX" && code.bytes().all(|b| b.is_ascii_uppercase()))
        .then(|| code.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_countries() {
        let at = |a, b, c, d| country(Ipv4Addr::new(a, b, c, d));
        // One each from Europe, Iran and Japan.
        assert_eq!(at(88, 198, 0, 1).as_deref(), Some("DE"));
        assert_eq!(at(80, 66, 177, 1).as_deref(), Some("IR"));
        assert_eq!(at(1, 0, 16, 1).as_deref(), Some("JP"));
    }

    #[test]
    fn says_nothing_when_it_cant_tell() {
        assert_eq!(country(Ipv4Addr::new(10, 10, 34, 34)), None);
        assert_eq!(country(Ipv4Addr::new(192, 168, 1, 1)), None);
        assert_eq!(country(Ipv4Addr::new(104, 18, 1, 1)), None);
        assert_eq!(country(Ipv4Addr::new(0, 0, 0, 0)), None);
        assert_eq!(country(Ipv4Addr::new(255, 255, 255, 255)), None);
    }

    #[test]
    fn reads_the_trace_page() {
        assert_eq!(
            in_trace("fl=1\nip=1.2.3.4\nloc=NL\ntls=x").as_deref(),
            Some("NL")
        );
        assert_eq!(in_trace("loc=XX\n"), None);
        assert_eq!(in_trace("loc=T1\n"), None);
        assert_eq!(in_trace("<html>"), None);
    }
}
