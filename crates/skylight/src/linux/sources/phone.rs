//! What phones need of the system: which address of this computer they can reach.

use super::unix;
use std::net::Ipv4Addr;
use std::path::Path;

pub use unix::free;

/// A firewall is rarely on, and has no common way to ask it.
pub fn allowed() -> bool {
    true
}

pub fn allow() {}

pub fn addresses() -> Vec<Ipv4Addr> {
    unix::addresses(|name| Path::new("/sys/class/net").join(name).join("device").exists())
}

/// Nothing here asks where a file came from. It cannot be run either, before
/// the user allows that.
pub fn mark(_: &Path) {}
