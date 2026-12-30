//! The networks a computer has: Wi-Fi, a cable, a phone over USB. Only real
//! ones that lead to the internet, so no VPNs or virtual machines.

use std::io;
use tokio::net::TcpSocket;

#[derive(Clone, PartialEq, Debug)]
pub struct Network {
    /// What the system knows it by.
    pub id: u32,
    pub name: String,
}

/// "vpn" or "mobile" while what this computer reaches the internet through is
/// one of these. Nothing is sent to find out.
pub fn held() -> Option<&'static str> {
    let ip = [
        ("0.0.0.0:0", "1.1.1.1:53"),
        ("[::]:0", "[2606:4700:4700::1111]:53"),
    ]
    .into_iter()
    .find_map(|(from, to)| {
        let socket = std::net::UdpSocket::bind(from).ok()?;
        socket.connect(to).ok()?;
        Some(socket.local_addr().ok()?.ip())
    })?;
    let all = if_addrs::get_if_addrs().ok()?;
    kind(all.iter().find(|i| i.ip() == ip)?)
}

#[cfg(windows)]
fn kind(at: &if_addrs::Interface) -> Option<&'static str> {
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    // SAFETY: a plain structure, where only the index has to be right.
    let mut row: MIB_IF_ROW2 = unsafe { std::mem::zeroed() };
    row.InterfaceIndex = at.index?;
    if unsafe { GetIfEntry2(&mut row) } != 0 {
        return None;
    }
    let about = String::from_utf16_lossy(&row.Description);
    let is = |names: &[&str]| names.iter().any(|n| about.contains(n));
    match row.Type {
        // PPP, virtual ones like Wintun's, and tunnels.
        23 | 53 | 131 => Some("vpn"),
        _ if is(&["TAP-", "VPN", "WireGuard"]) => Some("vpn"),
        // Mobile broadband, and a phone over USB.
        243 | 244 => Some("mobile"),
        _ if is(&["NDIS", "Apple Mobile"]) => Some("mobile"),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn kind(at: &if_addrs::Interface) -> Option<&'static str> {
    let about = std::path::Path::new("/sys/class/net").join(&at.name);
    let says = std::fs::read_to_string(about.join("uevent")).unwrap_or_default();
    let is = |kind: &str| {
        says.lines()
            .any(|l| l.strip_prefix("DEVTYPE=") == Some(kind))
    };
    if about.join("tun_flags").exists() || is("wireguard") || at.name.starts_with("ppp") {
        Some("vpn")
    } else {
        is("wwan").then_some("mobile")
    }
}

#[cfg(target_os = "macos")]
fn kind(at: &if_addrs::Interface) -> Option<&'static str> {
    ["utun", "ppp", "ipsec"]
        .iter()
        .any(|n| at.name.starts_with(n))
        .then_some("vpn")
}

/// The one the system prefers comes first.
#[cfg(windows)]
pub fn list() -> Vec<Network> {
    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::AF_INET;
    let flags = GAA_FLAG_INCLUDE_GATEWAYS
        | GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32_768u32;
    let mut room: Vec<u64> = Vec::new();
    let mut result = ERROR_BUFFER_OVERFLOW;
    for _ in 0..3 {
        room.resize(size as usize / 8 + 1, 0);
        // SAFETY: the room is as large as `size` says, and aligned for it.
        result = unsafe {
            GetAdaptersAddresses(
                AF_INET as u32,
                flags,
                std::ptr::null(),
                room.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if result != ERROR_BUFFER_OVERFLOW {
            break;
        }
    }
    if result != ERROR_SUCCESS {
        return Vec::new();
    }
    // SAFETY: text that Windows ended with a 0.
    let text = |p: *const u16| unsafe {
        let len = (0..).take_while(|i| *p.add(*i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
    };
    let mut all = Vec::new();
    let mut at: *const IP_ADAPTER_ADDRESSES_LH = room.as_ptr().cast();
    // SAFETY: Windows made this list in the room, which outlives the loop.
    while let Some(a) = unsafe { at.as_ref() } {
        at = a.Next;
        if a.OperStatus != IfOperStatusUp
            || a.FirstGatewayAddress.is_null()
            || a.FirstUnicastAddress.is_null()
        {
            continue;
        }
        // SAFETY: a plain structure, where only the luid has to be right.
        let mut row: MIB_IF_ROW2 = unsafe { std::mem::zeroed() };
        row.InterfaceLuid = a.Luid;
        let known = unsafe { GetIfEntry2(&mut row) } == ERROR_SUCCESS;
        // The first bit is for real hardware.
        if !known || row.InterfaceAndOperStatusFlags._bitfield & 1 == 0 {
            continue;
        }
        let about = text(a.Description);
        let phone = ["NDIS", "Apple Mobile"].iter().any(|p| about.contains(p));
        let name = if phone {
            "a phone over USB".into()
        } else {
            text(a.FriendlyName)
        };
        // SAFETY: both ways to read it are plain numbers.
        let id = unsafe { a.Anonymous1.Anonymous.IfIndex };
        all.push((a.Ipv4Metric, Network { id, name }));
    }
    all.sort_by_key(|(metric, _)| *metric);
    all.into_iter().map(|(_, n)| n).collect()
}

#[cfg(target_os = "linux")]
pub fn list() -> Vec<Network> {
    let routes = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
    let mut all = Vec::new();
    for (metric, device) in defaults(&routes) {
        let at = std::path::Path::new("/sys/class/net").join(device);
        // Only real hardware has a device.
        let Ok(driver) = at.join("device/driver").canonicalize() else {
            continue;
        };
        let id = std::fs::read_to_string(at.join("ifindex"));
        let Some(id) = id.ok().and_then(|i| i.trim().parse().ok()) else {
            continue;
        };
        let phone = ["rndis_host", "ipheth"].iter().any(|d| driver.ends_with(d));
        let name = if phone {
            "a phone over USB"
        } else if at.join("wireless").exists() {
            "Wi-Fi"
        } else {
            "a cable"
        };
        let name = name.into();
        if !all.iter().any(|(_, n): &(u32, Network)| n.id == id) {
            all.push((metric, Network { id, name }));
        }
    }
    all.sort_by_key(|(metric, _)| *metric);
    all.into_iter().map(|(_, n)| n).collect()
}

/// The routes to everywhere in Linux's table, with how much they cost.
#[cfg(any(target_os = "linux", test))]
fn defaults(routes: &str) -> Vec<(u32, &str)> {
    let mut all = Vec::new();
    for line in routes.lines().skip(1) {
        let f: Vec<_> = line.split_whitespace().collect();
        if let [device, "00000000", gateway, _, _, _, metric, "00000000", ..] = f[..]
            && gateway != "00000000"
        {
            all.push((metric.parse().unwrap_or(u32::MAX), device));
        }
    }
    all
}

#[cfg(target_os = "macos")]
pub fn list() -> Vec<Network> {
    let run = |program: &str, args: &[&str]| {
        let out = std::process::Command::new(program).args(args).output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    let ports = run("/usr/sbin/networksetup", &["-listallhardwareports"]);
    let routes = run("/usr/sbin/netstat", &["-rn", "-f", "inet"]);
    let named = from_mac(&routes, &ports).into_iter();
    let known = named.filter_map(|(device, name)| {
        let device = std::ffi::CString::new(device).ok()?;
        // SAFETY: text that ends with a 0.
        let id = unsafe { libc::if_nametoindex(device.as_ptr()) };
        (id != 0).then_some(Network { id, name })
    });
    known.collect()
}

/// Devices with a route to everywhere, and what macOS calls them.
#[cfg(any(target_os = "macos", test))]
fn from_mac(routes: &str, ports: &str) -> Vec<(String, String)> {
    let mut names = Vec::new();
    let mut name = "";
    for line in ports.lines() {
        if let Some(n) = line.strip_prefix("Hardware Port: ") {
            name = n;
        } else if let Some(d) = line.strip_prefix("Device: ") {
            names.push((d.trim(), name.trim()));
        }
    }
    let mut all: Vec<(String, String)> = Vec::new();
    for line in routes.lines().filter(|l| l.starts_with("default")) {
        let device = line.split_whitespace().nth(3).unwrap_or_default();
        if let Some((d, n)) = names.iter().find(|(d, _)| *d == device)
            && !all.iter().any(|(a, _)| a == d)
        {
            all.push((d.to_string(), n.to_string()));
        }
    }
    all
}

/// Has a connection leave over this network, whatever the routes say.
pub fn bind(socket: &TcpSocket, id: u32, v4: bool) -> io::Result<()> {
    #[cfg(windows)]
    let done = {
        use std::os::windows::io::AsRawSocket;
        use windows_sys::Win32::Networking::WinSock::{
            IP_UNICAST_IF, IPPROTO_IP, IPPROTO_IPV6, IPV6_UNICAST_IF, setsockopt,
        };
        let (level, option, value) = if v4 {
            // Only this one wants it the other way around.
            (IPPROTO_IP, IP_UNICAST_IF, id.to_be())
        } else {
            (IPPROTO_IPV6, IPV6_UNICAST_IF, id)
        };
        // SAFETY: the socket is open, and the value lives through the call.
        unsafe {
            setsockopt(
                socket.as_raw_socket() as usize,
                level,
                option,
                (&raw const value).cast(),
                size_of_val(&value) as i32,
            )
        }
    };
    #[cfg(unix)]
    let done = {
        use std::os::fd::AsRawFd;
        #[cfg(target_os = "linux")]
        let (level, option) = {
            let _ = v4;
            // SO_BINDTOIFINDEX
            (libc::SOL_SOCKET, 62)
        };
        #[cfg(not(target_os = "linux"))]
        let (level, option) = if v4 {
            (libc::IPPROTO_IP, libc::IP_BOUND_IF)
        } else {
            (libc::IPPROTO_IPV6, libc::IPV6_BOUND_IF)
        };
        // SAFETY: the socket is open, and the value lives through the call.
        unsafe {
            libc::setsockopt(
                socket.as_raw_fd(),
                level,
                option,
                (&raw const id).cast(),
                size_of_val(&id) as libc::socklen_t,
            )
        }
    };
    if done != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Which two are used. Each keeps its place while it's there, as what was
/// learned about it belongs to that. Says which places changed.
pub fn place(roads: &mut [Option<Network>; 2], now: &[Network]) -> [bool; 2] {
    let before = roads.clone().map(|n| n.map(|n| n.id));
    for r in roads.iter_mut() {
        if r.as_ref()
            .is_some_and(|n| !now.iter().any(|a| a.id == n.id))
        {
            *r = None;
        }
    }
    for n in now {
        if !roads.iter().flatten().any(|r| r.id == n.id)
            && let Some(free) = roads.iter_mut().find(|r| r.is_none())
        {
            *free = Some(n.clone());
        }
    }
    [0, 1].map(|i| roads[i].as_ref().map(|n| n.id) != before[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_routes() {
        let linux = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\n\
            wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
            eth0\t00000000\t0102A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n\
            tun0\t00000000\t00000000\t0001\t0\t0\t50\t00000000\t0\t0\t0\n\
            eth0\t0002A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";
        assert_eq!(defaults(linux), [(600, "wlan0"), (100, "eth0")]);
        let routes = "Destination Gateway Flags Netif Expire\n\
            default 192.168.1.1 UGScg en0\n\
            default link#20 UCSIg utun4\n\
            default 172.20.10.1 UGScIg en7\n\
            127 127.0.0.1 UCS lo0\n";
        let ports = "\nHardware Port: Wi-Fi\nDevice: en0\nEthernet Address: a\n\n\
            Hardware Port: iPhone USB\nDevice: en7\nEthernet Address: b\n";
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            from_mac(routes, ports),
            [pair("en0", "Wi-Fi"), pair("en7", "iPhone USB")]
        );
    }

    #[test]
    fn networks_keep_their_place() {
        let n = |id: u32| Network {
            id,
            name: id.to_string(),
        };
        let mut roads = [None, None];
        assert_eq!(place(&mut roads, &[n(1)]), [true, false]);
        assert_eq!(place(&mut roads, &[n(2), n(1)]), [false, true]);
        assert_eq!(place(&mut roads, &[n(3), n(2), n(1)]), [false, false]);
        assert_eq!(place(&mut roads, &[n(3), n(2)]), [true, false]);
        assert_eq!(roads, [Some(n(3)), Some(n(2))]);
        assert_eq!(place(&mut roads, &[]), [true, true]);
    }

    /// A connection leaves over the network it's told to, on this computer.
    #[tokio::test]
    #[ignore = "needs the internet"]
    async fn leaves_over_the_right_one() {
        let all = list();
        println!("{all:?}");
        let try_ = async |id: u32| {
            let s = TcpSocket::new_v4().unwrap();
            bind(&s, id, true)?;
            let at = s.connect(([1, 1, 1, 1], 443).into());
            let limit = std::time::Duration::from_secs(4);
            tokio::time::timeout(limit, at).await?.map(|_| ())
        };
        for n in &all {
            try_(n.id).await.unwrap();
        }
        // One that leads nowhere, if there is one.
        if let Ok(id) = std::env::var("LEONIDA_NOWHERE") {
            assert!(try_(id.parse().unwrap()).await.is_err());
        }
    }
}
