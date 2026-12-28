//! What phones need of the system: which address of this computer they can reach.

use std::net::{Ipv4Addr, UdpSocket};
use std::path::Path;

/// The system asks by itself, should its firewall be on.
pub fn allowed() -> bool {
    true
}

pub fn allow() {}

/// The address that is used to get out of this network. Nothing is sent for that.
pub fn addresses() -> Vec<Ipv4Addr> {
    let own = || {
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect("192.0.2.1:9").ok()?;
        match socket.local_addr().ok()?.ip() {
            std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
            _ => None,
        }
    };
    own().into_iter().collect()
}

/// Not known yet, so a full disk is only noticed once it is.
pub fn free(_: &Path) -> Option<u64> {
    None
}

/// Files are not marked yet.
pub fn mark(_: &Path) {}
