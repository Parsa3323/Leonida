//! An nftables table of Leonida's own.

use super::{MARK, Plan, nft_rules};
use if_addrs::Interface;
use std::io::Write;
use std::net::UdpSocket;
use std::process::{Command, Stdio};

/// There while the table is. The system empties this folder as it starts.
const MARKER: &str = "/run/leonida-blocks";

fn nft(rules: &str) -> Result<(), String> {
    let bin = [
        "/usr/sbin/nft",
        "/sbin/nft",
        "/usr/bin/nft",
        "/usr/local/sbin/nft",
    ]
    .into_iter()
    .find(|p| std::path::Path::new(p).exists())
    .ok_or("Install the package \"nftables\" and connect again")?;
    let mut child = Command::new(bin)
        .args(["-f", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("nft: {e}"))?;
    if let Some(mut s) = child.stdin.take() {
        s.write_all(rules.as_bytes())
            .map_err(|e| format!("nft: {e}"))?;
    }
    let out = child.wait_with_output().map_err(|e| format!("nft: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(format!("nft: {}", why.lines().next().unwrap_or("").trim()))
}

pub fn raise(plan: &Plan, adapters: &[Interface]) -> Result<(), String> {
    let names: Vec<_> = adapters.iter().map(|a| a.name.as_str()).collect();
    nft(&nft_rules(plan, &names))?;
    std::fs::write(MARKER, "").map_err(|e| e.to_string())
}

pub fn lower() -> Result<(), String> {
    if raised() {
        // Added first, so it's no error when it's gone already.
        nft("add table inet leonida\ndelete table inet leonida\n")?;
        std::fs::remove_file(MARKER).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn raised() -> bool {
    std::path::Path::new(MARKER).exists()
}

/// A socket the rules let out.
pub fn outside() -> Option<UdpSocket> {
    use std::os::fd::AsRawFd;
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    let mark = MARK;
    let set = unsafe {
        libc::setsockopt(
            s.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_MARK,
            (&raw const mark).cast(),
            size_of_val(&mark) as libc::socklen_t,
        )
    };
    (set == 0).then_some(s)
}
