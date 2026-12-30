//! An anchor in the Mac's packet filter. It sits under Apple's own, which the
//! system's rules look into, so those rules stay as they are.

use super::{GROUP, Plan, pf_rules};
use if_addrs::Interface;
use std::io::Write;
use std::net::UdpSocket;
use std::process::{Command, Stdio};

const ANCHOR: &str = "com.apple/000.Leonida";
/// Holds what turns the filter off again if only Leonida had it on. The system
/// empties this folder as it starts.
const MARKER: &str = "/var/run/leonida-blocks";

fn pfctl(args: &[&str], input: Option<&str>) -> Result<String, String> {
    let mut child = Command::new("/sbin/pfctl")
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("pfctl: {e}"))?;
    if let (Some(mut s), Some(text)) = (child.stdin.take(), input) {
        s.write_all(text.as_bytes())
            .map_err(|e| format!("pfctl: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("pfctl: {e}"))?;
    let said =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() {
        return Ok(said);
    }
    let why = said.lines().rev().find(|l| !l.trim().is_empty());
    Err(format!("pfctl: {}", why.unwrap_or("").trim()))
}

pub fn raise(plan: &Plan, adapters: &[Interface]) -> Result<(), String> {
    let again = raised();
    if !again && !pfctl(&["-sr"], None)?.contains("anchor \"com.apple/*\"") {
        return Err("This Mac's own firewall rules were changed, so they'd be ignored".into());
    }
    let names: Vec<_> = adapters.iter().map(|a| a.name.as_str()).collect();
    pfctl(&["-a", ANCHOR, "-f", "-"], Some(&pf_rules(plan, &names)))?;
    if again {
        return Ok(());
    }
    let done = turn_on();
    if done.is_err() {
        let _ = lower();
    }
    done
}

fn turn_on() -> Result<(), String> {
    let said = pfctl(&["-E"], None)?;
    let token = said
        .lines()
        .find_map(|l| l.split_once("Token :"))
        .map_or("", |(_, t)| t.trim());
    std::fs::write(MARKER, token).map_err(|e| e.to_string())?;
    if !pfctl(&["-si"], None)?.contains("Status: Enabled") {
        return Err("The Mac's packet filter didn't turn on".into());
    }
    // What was open before would go on otherwise.
    pfctl(&["-F", "states"], None).map(drop)
}

pub fn lower() -> Result<(), String> {
    pfctl(&["-a", ANCHOR, "-F", "rules"], None)?;
    if let Ok(token) = std::fs::read_to_string(MARKER) {
        // Digits, as pfctl wrote it.
        if !token.is_empty() && token.bytes().all(|b| b.is_ascii_digit()) {
            let _ = pfctl(&["-X", &token], None);
        }
        std::fs::remove_file(MARKER).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn raised() -> bool {
    std::path::Path::new(MARKER).exists()
}

/// A socket the rules let out. It keeps the group it was made in.
pub fn outside() -> Option<UdpSocket> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().ok()?;
    unsafe {
        let own = libc::getegid();
        if libc::setegid(GROUP) != 0 {
            return None;
        }
        let s = UdpSocket::bind("0.0.0.0:0").ok();
        libc::setegid(own);
        s
    }
}
