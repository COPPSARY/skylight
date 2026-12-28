//! What phones need of the system: which address of this computer they can reach.

use super::unix;
use std::ffi::CString;
use std::net::Ipv4Addr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub use unix::free;

/// The system asks by itself, should its firewall be on.
pub fn allowed() -> bool {
    true
}

pub fn allow() {}

pub fn addresses() -> Vec<Ipv4Addr> {
    unix::addresses(|name| name.starts_with("en"))
}

/// Says of a file that it came from elsewhere, as browsers do, so that the
/// system looks at a program before it runs.
pub fn mark(path: &Path) {
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else { return };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs());
    let said = format!("0081;{now:x};Skylight;");
    // Not every disk can keep that.
    unsafe { libc::setxattr(path.as_ptr(), c"com.apple.quarantine".as_ptr(), said.as_ptr().cast(), said.len(), 0, 0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_keeps_where_it_came_from() {
        let from = std::env::temp_dir().join(format!("skylight-mark-{}", std::process::id()));
        let to = from.with_extension("app");
        std::fs::write(&from, "a").unwrap();
        mark(&from);
        std::fs::rename(&from, &to).unwrap();
        let (path, mut said) = (CString::new(to.as_os_str().as_bytes()).unwrap(), [0u8; 64]);
        let long = unsafe { libc::getxattr(path.as_ptr(), c"com.apple.quarantine".as_ptr(), said.as_mut_ptr().cast(), said.len(), 0, 0) };
        let _ = std::fs::remove_file(&to);
        assert!(long > 0 && said.starts_with(b"0081;"), "{long}");
    }
}
