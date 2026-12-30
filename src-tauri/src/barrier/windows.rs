//! Filters in the Windows Filtering Platform, which Windows' own firewall
//! uses too. They have no session of their own, so they stay until they're
//! taken away or Windows restarts.

use super::{LAN, LAN_V6, Plan};
use if_addrs::Interface;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};
use std::path::Path;
use std::ptr::null;
use windows_sys::Win32::Foundation::{
    FWP_E_ALREADY_EXISTS, FWP_E_FILTER_NOT_FOUND, FWP_E_SUBLAYER_NOT_FOUND, HANDLE,
};
use windows_sys::Win32::NetworkManagement::IpHelper::ConvertInterfaceIndexToLuid;
use windows_sys::Win32::NetworkManagement::WindowsFilteringPlatform::*;
use windows_sys::core::GUID;
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, REG_OPTION_VOLATILE};

/// There while the filters are. Windows forgets this key when it restarts,
/// like the filters.
const MARKER: &str = r"SOFTWARE\LeonidaBlocks";
const SUBLAYER: GUID = GUID::from_u128(0x1e0a1da0_7b1c_4c55_9d5e_6c656f6e6964);
/// The filters' keys count up from this one, so all of them can be found.
const FIRST: u128 = 0x1e0a1da1_7b1c_4c55_9d5e_000000000000;
const MOST: u128 = 256;

const CONNECT: [GUID; 2] = [
    FWPM_LAYER_ALE_AUTH_CONNECT_V4,
    FWPM_LAYER_ALE_AUTH_CONNECT_V6,
];
const ACCEPT: [GUID; 2] = [
    FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4,
    FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6,
];

/// The heavier one counts where several fit.
#[derive(Clone, Copy)]
enum Weight {
    Everything = 0,
    Lan = 4,
    Names = 8,
    Needed = 12,
}

enum Is<'a> {
    Loopback,
    /// By its LUID.
    Adapter(u64),
    Program(&'a AppId),
    V4(Ipv4Addr, u8),
    V6(Ipv6Addr, u8),
    Protocol(u8),
    LocalPort(u16),
    RemotePort(u16),
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn check(code: u32) -> Result<(), String> {
    if code == 0 {
        Ok(())
    } else {
        Err(format!("Windows said {code:#x}"))
    }
}

/// How the platform names a program.
struct AppId(*mut FWP_BYTE_BLOB);

impl AppId {
    fn of(program: &Path) -> Result<Self, String> {
        let mut id = std::ptr::null_mut();
        let name = wide(&program.display().to_string());
        check(unsafe { FwpmGetAppIdFromFileName0(name.as_ptr(), &mut id) })?;
        Ok(AppId(id))
    }
}

impl Drop for AppId {
    fn drop(&mut self) {
        unsafe { FwpmFreeMemory0((&raw mut self.0).cast()) };
    }
}

struct Engine {
    handle: HANDLE,
    added: u128,
}

impl Drop for Engine {
    fn drop(&mut self) {
        // Closing it takes back what wasn't committed.
        unsafe { FwpmEngineClose0(self.handle) };
    }
}

impl Engine {
    /// With a change begun that counts once it's committed.
    fn open() -> Result<Self, String> {
        let mut handle = std::ptr::null_mut();
        // RPC_C_AUTHN_WINNT
        check(unsafe { FwpmEngineOpen0(null(), 10, null(), null(), &mut handle) })?;
        let engine = Engine { handle, added: 0 };
        check(unsafe { FwpmTransactionBegin0(handle, 0) })?;
        Ok(engine)
    }

    fn commit(self) -> Result<(), String> {
        check(unsafe { FwpmTransactionCommit0(self.handle) })
    }

    fn clear(&self) -> Result<(), String> {
        for n in 0..MOST {
            let code = unsafe { FwpmFilterDeleteByKey0(self.handle, &GUID::from_u128(FIRST + n)) };
            if code != FWP_E_FILTER_NOT_FOUND as u32 {
                check(code)?;
            }
        }
        Ok(())
    }

    fn sublayer(&self) -> Result<(), String> {
        let mut name = wide("Leonida");
        let mut layer: FWPM_SUBLAYER0 = unsafe { std::mem::zeroed() };
        layer.subLayerKey = SUBLAYER;
        layer.displayData.name = name.as_mut_ptr();
        layer.weight = u16::MAX;
        match unsafe { FwpmSubLayerAdd0(self.handle, &layer, std::ptr::null_mut()) } {
            code if code == FWP_E_ALREADY_EXISTS as u32 => Ok(()),
            code => check(code),
        }
    }

    /// Conditions about the same thing are alternatives. The others all have
    /// to fit.
    fn add(
        &mut self,
        layer: GUID,
        permit: bool,
        weight: Weight,
        when: &[Is],
    ) -> Result<(), String> {
        if self.added == MOST {
            return Err("There are too many servers".into());
        }
        // What the conditions point at has to stay where it is until added.
        let mut luids = Vec::with_capacity(when.len());
        let mut v4 = Vec::with_capacity(when.len());
        let mut v6 = Vec::with_capacity(when.len());
        let mut list = Vec::with_capacity(when.len());
        for is in when {
            let mut c: FWPM_FILTER_CONDITION0 = unsafe { std::mem::zeroed() };
            c.matchType = FWP_MATCH_EQUAL;
            let v = &mut c.conditionValue;
            c.fieldKey = match is {
                Is::Loopback => {
                    c.matchType = FWP_MATCH_FLAGS_ALL_SET;
                    v.r#type = FWP_UINT32;
                    v.Anonymous.uint32 = FWP_CONDITION_FLAG_IS_LOOPBACK;
                    FWPM_CONDITION_FLAGS
                }
                Is::Adapter(luid) => {
                    luids.push(*luid);
                    v.r#type = FWP_UINT64;
                    v.Anonymous.uint64 = luids.last_mut().map_or(std::ptr::null_mut(), |l| l);
                    FWPM_CONDITION_IP_LOCAL_INTERFACE
                }
                Is::Program(id) => {
                    v.r#type = FWP_BYTE_BLOB_TYPE;
                    v.Anonymous.byteBlob = id.0;
                    FWPM_CONDITION_ALE_APP_ID
                }
                Is::V4(ip, bits) => {
                    v4.push(FWP_V4_ADDR_AND_MASK {
                        addr: (*ip).into(),
                        mask: u32::MAX << (32 - u32::from(*bits)),
                    });
                    v.r#type = FWP_V4_ADDR_MASK;
                    v.Anonymous.v4AddrMask = v4.last_mut().map_or(std::ptr::null_mut(), |a| a);
                    FWPM_CONDITION_IP_REMOTE_ADDRESS
                }
                Is::V6(ip, bits) => {
                    v6.push(FWP_V6_ADDR_AND_MASK {
                        addr: ip.octets(),
                        prefixLength: *bits,
                    });
                    v.r#type = FWP_V6_ADDR_MASK;
                    v.Anonymous.v6AddrMask = v6.last_mut().map_or(std::ptr::null_mut(), |a| a);
                    FWPM_CONDITION_IP_REMOTE_ADDRESS
                }
                Is::Protocol(p) => {
                    v.r#type = FWP_UINT8;
                    v.Anonymous.uint8 = *p;
                    FWPM_CONDITION_IP_PROTOCOL
                }
                Is::LocalPort(p) | Is::RemotePort(p) => {
                    v.r#type = FWP_UINT16;
                    v.Anonymous.uint16 = *p;
                    match is {
                        Is::LocalPort(_) => FWPM_CONDITION_IP_LOCAL_PORT,
                        _ => FWPM_CONDITION_IP_REMOTE_PORT,
                    }
                }
            };
            list.push(c);
        }
        let mut name = wide("Leonida: block connections without the VPN");
        let mut f: FWPM_FILTER0 = unsafe { std::mem::zeroed() };
        f.filterKey = GUID::from_u128(FIRST + self.added);
        f.displayData.name = name.as_mut_ptr();
        f.layerKey = layer;
        f.subLayerKey = SUBLAYER;
        f.weight.r#type = FWP_UINT8;
        f.weight.Anonymous.uint8 = weight as u8;
        f.numFilterConditions = list.len() as u32;
        f.filterCondition = list.as_mut_ptr();
        f.action.r#type = if permit {
            FWP_ACTION_PERMIT
        } else {
            FWP_ACTION_BLOCK
        };
        check(unsafe {
            FwpmFilterAdd0(self.handle, &f, std::ptr::null_mut(), std::ptr::null_mut())
        })?;
        self.added += 1;
        Ok(())
    }
}

fn luid_of(adapter: &Interface) -> Result<u64, String> {
    let index = adapter.index.ok_or("The tunnel's adapter has no number")?;
    let mut luid = unsafe { std::mem::zeroed() };
    check(unsafe { ConvertInterfaceIndexToLuid(index, &mut luid) })?;
    Ok(unsafe { luid.Value })
}

pub fn raise(plan: &Plan, adapters: &[Interface]) -> Result<(), String> {
    use Weight::{Everything, Lan, Names, Needed};
    let tunnels = adapters
        .iter()
        .map(luid_of)
        .collect::<Result<Vec<_>, _>>()?;
    let xray = AppId::of(&crate::engine::xray_path()?)?;
    let openvpn = crate::openvpn::program().and_then(|p| AppId::of(&p).ok());
    let leonida = AppId::of(&std::env::current_exe().map_err(|e| e.to_string())?)?;

    let mut e = Engine::open()?;
    e.sublayer()?;
    e.clear()?;
    for layer in CONNECT.into_iter().chain(ACCEPT) {
        e.add(layer, false, Everything, &[])?;
        e.add(layer, true, Needed, &[Is::Loopback])?;
        e.add(layer, true, Needed, &[Is::Program(&xray)])?;
        if let Some(o) = &openvpn {
            e.add(layer, true, Needed, &[Is::Program(o)])?;
        }
        for luid in &tunnels {
            e.add(layer, true, Needed, &[Is::Adapter(*luid)])?;
        }
    }
    for ip in &plan.servers {
        match ip {
            IpAddr::V4(ip) => e.add(CONNECT[0], true, Needed, &[Is::V4(*ip, 32)])?,
            IpAddr::V6(ip) => e.add(CONNECT[1], true, Needed, &[Is::V6(*ip, 128)])?,
        }
    }
    // Leonida looks its servers up itself, as Windows can't while it's blocked.
    e.add(
        CONNECT[0],
        true,
        Needed,
        &[Is::Program(&leonida), Is::RemotePort(53)],
    )?;
    // Devices this connection is shared with, on the local network.
    for (ip, bits) in LAN {
        let from = [Is::Program(&leonida), Is::V4(ip, bits)];
        e.add(ACCEPT[0], true, Needed, &from)?;
    }
    // Getting an address from the router.
    for layer in [CONNECT[0], ACCEPT[0]] {
        let dhcp = [Is::Protocol(17), Is::LocalPort(68), Is::RemotePort(67)];
        e.add(layer, true, Needed, &dhcp)?;
    }
    for layer in [CONNECT[1], ACCEPT[1]] {
        let dhcp = [Is::Protocol(17), Is::LocalPort(546), Is::RemotePort(547)];
        e.add(layer, true, Needed, &dhcp)?;
        // IPv6 finding its neighbors. ICMP's type is where the port would be.
        for kind in 133..=136 {
            e.add(
                layer,
                true,
                Needed,
                &[Is::Protocol(58), Is::LocalPort(kind)],
            )?;
        }
    }
    if plan.lan {
        for (v4, v6) in [(CONNECT[0], CONNECT[1]), (ACCEPT[0], ACCEPT[1])] {
            for (ip, bits) in LAN {
                e.add(v4, true, Lan, &[Is::V4(ip, bits)])?;
            }
            for (ip, bits) in LAN_V6 {
                let ip = ip.parse().map_err(|_| "Not an address")?;
                e.add(v6, true, Lan, &[Is::V6(ip, bits)])?;
            }
        }
        // Not the router's name server, which asks outside.
        for layer in CONNECT {
            for port in [53, 853] {
                e.add(layer, false, Names, &[Is::RemotePort(port)])?;
            }
        }
    }
    // First, so filters are never there without a way to know.
    let was = raised();
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .create_subkey_with_options_flags(MARKER, REG_OPTION_VOLATILE, KEY_ALL_ACCESS)
        .map_err(|e| e.to_string())?;
    e.commit().inspect_err(|_| {
        if !was {
            forget();
        }
    })
}

fn forget() {
    let _ = RegKey::predef(HKEY_LOCAL_MACHINE).delete_subkey(MARKER);
}

pub fn lower() -> Result<(), String> {
    let e = Engine::open()?;
    e.clear()?;
    let code = unsafe { FwpmSubLayerDeleteByKey0(e.handle, &SUBLAYER) };
    // Gone already, which is fine.
    if code != FWP_E_SUBLAYER_NOT_FOUND as u32 {
        check(code)?;
    }
    e.commit()?;
    forget();
    Ok(())
}

pub fn raised() -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(MARKER)
        .is_ok()
}

/// A socket the filters let out, as this program may ask name servers.
pub fn outside() -> Option<UdpSocket> {
    UdpSocket::bind("0.0.0.0:0").ok()
}
