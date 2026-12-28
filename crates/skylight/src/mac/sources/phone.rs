//! What phones need of the system: which address of this computer they can reach.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub use super::cards::addresses;

/// The system asks by itself, should its firewall be on.
pub fn allowed() -> bool {
    true
}

pub fn allow() {}

fn plain(path: &Path) -> Option<CString> {
    CString::new(path.as_os_str().as_bytes()).ok()
}

/// Bytes that the user can still write there.
pub fn free(folder: &Path) -> Option<u64> {
    let folder = plain(folder)?;
    let mut about: libc::statfs = unsafe { std::mem::zeroed() };
    let done = unsafe { libc::statfs(folder.as_ptr(), &mut about) };
    (done == 0).then(|| about.f_bavail.saturating_mul(about.f_bsize.into()))
}

const FROM_ELSEWHERE: &std::ffi::CStr = c"com.apple.quarantine";

/// Says of a file that it came from elsewhere, as a browser does with what it
/// saves, so that the system checks a program before it runs.
pub fn mark(path: &Path) {
    let Some(path) = plain(path) else { return };
    let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_secs());
    let value = format!("0081;{now:08x};Skylight;");
    // Not every disk can keep that.
    unsafe { libc::setxattr(path.as_ptr(), FROM_ELSEWHERE.as_ptr(), value.as_ptr().cast(), value.len(), 0, 0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_is_marked_as_from_elsewhere() {
        let path = std::env::temp_dir().join(format!("skylight-mark-{}", std::process::id()));
        std::fs::write(&path, "a").unwrap();
        mark(&path);
        // It stays with the file when that gets its name.
        let named = path.with_extension("named");
        std::fs::rename(&path, &named).unwrap();
        let mut value = [0u8; 64];
        let file = plain(&named).unwrap();
        let long = unsafe { libc::getxattr(file.as_ptr(), FROM_ELSEWHERE.as_ptr(), value.as_mut_ptr().cast(), value.len(), 0, 0) };
        let _ = std::fs::remove_file(&named);
        assert!(long > 0 && value.starts_with(b"0081;") && value[..long as usize].ends_with(b";Skylight;"));
        assert!(free(&std::env::temp_dir()).is_some_and(|free| free > 0));
    }
}
