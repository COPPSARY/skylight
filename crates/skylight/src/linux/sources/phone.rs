//! What phones need of the system: which address of this computer they can reach.

use std::net::{Ipv4Addr, UdpSocket};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// A firewall is rarely on, and has no common way to ask it.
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

/// Bytes that the user can still write there.
pub fn free(folder: &Path) -> Option<u64> {
    let folder = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut about: libc::statvfs = unsafe { std::mem::zeroed() };
    let done = unsafe { libc::statvfs(folder.as_ptr(), &mut about) };
    (done == 0).then(|| (about.f_bavail as u64).saturating_mul(about.f_frsize as u64))
}

/// Nothing here asks where a file came from. It cannot be run either, before
/// the user allows that.
pub fn mark(_: &Path) {}
