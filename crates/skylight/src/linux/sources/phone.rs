//! What phones need of the system: which address of this computer they can reach.

use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub use super::cards::addresses;

/// A firewall is rarely on, and has no common way to ask it.
pub fn allowed() -> bool {
    true
}

pub fn allow() {}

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
