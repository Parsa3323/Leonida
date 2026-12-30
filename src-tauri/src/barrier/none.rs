//! Phones block by themselves, see `mobile`.

use super::Plan;
use if_addrs::Interface;
use std::net::UdpSocket;

pub fn raise(_: &Plan, _: &[Interface]) -> Result<(), String> {
    Err("Not on a phone".into())
}

pub fn lower() -> Result<(), String> {
    Ok(())
}

pub fn raised() -> bool {
    false
}

pub fn outside() -> Option<UdpSocket> {
    None
}
