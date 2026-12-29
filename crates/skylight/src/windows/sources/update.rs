//! Installing a newer version with the setup.

use super::Version;
use crate::autostart;
use std::ffi::OsString;
use std::fs;
use std::io::{Error, Read, Result};
use std::path::{Path, PathBuf};
use windows::core::{w, Owned};
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::Registry::*;

pub const SETUP: &str = "SkylightSetup.exe";

/// Any copy can be updated: the setup installs into its own place wherever this
/// one runs from, closes it and opens the new one.
pub fn installed() -> bool {
    true
}

/// The user's local application folder. Never a relative path: an empty
/// `LOCALAPPDATA` would otherwise put the setup in the current folder.
fn local_dir() -> PathBuf {
    local_dir_from(std::env::var_os("LOCALAPPDATA"), std::env::var_os("USERPROFILE"))
}

/// Same folder, from the values a process was given. Tests pass those values
/// in, so they do not change the environment other tests are reading.
fn local_dir_from(local_app_data: Option<OsString>, user_profile: Option<OsString>) -> PathBuf {
    if let Some(dir) = local_app_data.filter(|v| !v.is_empty()) {
        let path = PathBuf::from(dir);
        if path.is_absolute() {
            return path;
        }
    }
    if let Some(profile) = user_profile.filter(|v| !v.is_empty()) {
        let path = PathBuf::from(profile).join("AppData").join("Local");
        if path.is_absolute() {
            return path;
        }
    }
    std::env::temp_dir()
}

fn home() -> PathBuf {
    local_dir().join("Skylight")
}

fn same(a: &Path, b: &Path) -> bool {
    let plain = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    plain(a) == plain(b)
}

/// Beside the install folder, not inside it, and not in the temporary folder
/// that other programs can write to.
pub fn folder() -> PathBuf {
    local_dir().join("Skylight-update")
}

pub fn sum(file: &Path) -> Result<String> {
    let mut file = fs::File::open(file)?;
    let mut part = vec![0u8; 64 << 10];
    let mut out = [0u8; 32];
    unsafe {
        let mut hash = Owned::new(BCRYPT_HASH_HANDLE::default());
        BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut *hash, None, None, 0).ok()?;
        loop {
            let read = file.read(&mut part)?;
            if read == 0 {
                break;
            }
            BCryptHashData(*hash, &part[..read], 0).ok()?;
        }
        BCryptFinishHash(*hash, &mut out, 0).ok()?;
    }
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}

/// Runs the setup without its window. It ends this program, so coming back from
/// here means that it did not get that far.
pub fn run(setup: &Path, _: Version) -> Result<()> {
    let tasks = tasks(autostart::enabled(), in_path(&user_path(), &home()));
    let status = std::process::Command::new(setup)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", &format!("/TASKS={tasks}")])
        .status()?;
    Err(Error::other(format!("the setup ended with {status}")))
}

/// What the user has now, so an update changes neither. The setup would
/// otherwise go by what was ticked when it last ran, if it ever did.
fn tasks(startup: bool, path: bool) -> String {
    let all = [("startup", startup), ("path", path)];
    all.iter().filter(|t| t.1).map(|t| t.0).collect::<Vec<_>>().join(",")
}

fn in_path(all: &str, folder: &Path) -> bool {
    all.split(';').any(|p| same(Path::new(p), folder))
}

/// The user's own part of PATH, as it is now rather than when we started.
fn user_path() -> String {
    let mut size = 0u32;
    let read = |to: Option<*mut core::ffi::c_void>, size: &mut u32| unsafe {
        RegGetValueW(HKEY_CURRENT_USER, w!("Environment"), w!("Path"), RRF_RT_REG_SZ, None, to, Some(size)).is_ok()
    };
    if !read(None, &mut size) {
        return String::new();
    }
    let mut text = vec![0u16; size as usize / 2 + 1];
    size = text.len() as u32 * 2;
    if !read(Some(text.as_mut_ptr().cast()), &mut size) {
        return String::new();
    }
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_users_choices_are_kept() {
        assert_eq!([tasks(true, true), tasks(false, true), tasks(false, false)], ["startup,path", "path", ""]);
        let at = Path::new(r"C:\Users\a\AppData\Local\Skylight");
        assert!(in_path(r"C:\x;c:\users\a\appdata\local\skylight\;D:\y", at));
        assert!(!in_path(r"C:\x;C:\Users\a\AppData\Local\Skylight2", at) && !in_path("", at));
    }

    #[test]
    fn the_setup_is_kept_out_of_the_install_and_temporary_folders() {
        let folder = folder();
        assert!(folder.is_absolute());
        assert!(folder.ends_with("Skylight-update"));
        assert!(!folder.starts_with(home()));
        if std::env::var_os("LOCALAPPDATA").is_some_and(|v| !v.is_empty()) {
            assert!(!folder.starts_with(std::env::temp_dir()));
        }
    }

    #[test]
    fn the_update_folder_stays_absolute_without_local_app_data() {
        let local = OsString::from(r"C:\Users\a\AppData\Local");
        let profile = OsString::from(r"C:\Users\a");
        let beside = PathBuf::from(r"C:\Users\a\AppData\Local");
        let temp = std::env::temp_dir();
        assert_eq!(local_dir_from(Some(local), Some(profile.clone())), beside);
        for local in [None, Some(OsString::new()), Some(OsString::from("AppData\\Local"))] {
            let dir = local_dir_from(local, Some(profile.clone()));
            assert_eq!(dir, beside);
            assert!(dir.is_absolute(), "{dir:?}");
        }
        for profile in [None, Some(OsString::new()), Some(OsString::from("Users\\a"))] {
            for local in [None, Some(OsString::new()), Some(OsString::from("relative"))] {
                let dir = local_dir_from(local, profile.clone());
                assert_eq!(dir, temp);
                assert!(dir.is_absolute(), "{dir:?}");
                assert!(dir.join("Skylight-update").ends_with("Skylight-update"));
            }
        }
    }
}
