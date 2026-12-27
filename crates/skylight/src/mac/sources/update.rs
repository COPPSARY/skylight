//! Installing a newer version, and opening it in place of the app that runs.

use super::Version;
use crate::app::AGAIN;
use crate::autostart;
use std::ffi::{c_char, CString, OsStr};
use std::fs;
use std::io::{Error, Read, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const SETUP: &str = "skylight-macos.dmg";
/// The app in it.
const INSIDE: &str = "Skylight.app";
/// The program in that.
const PROGRAM: &str = "Contents/MacOS/skylight";
/// A program that has not said its version by then will not.
const PATIENCE: Duration = Duration::from_secs(30);

/// False for a program that is not in an app, such as one built with cargo, and
/// for an app in Applications that may not be replaced.
pub fn installed() -> bool {
    app().and_then(|app| destination(&app)).is_some()
}

fn destination(app: &Path) -> Option<PathBuf> {
    let own = user().join("Applications");
    let own = fs::canonicalize(&own).unwrap_or(own);
    place(app, Path::new("/Applications"), &own, writable)
}

fn user() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// The app this program is in.
fn app() -> Option<PathBuf> {
    bundle(&std::env::current_exe().and_then(fs::canonicalize).ok()?)
}

fn bundle(program: &Path) -> Option<PathBuf> {
    let beside = program.parent()?;
    let app = beside.parent()?.parent()?;
    (beside.ends_with("Contents/MacOS") && app.extension() == Some(OsStr::new("app"))).then(|| app.into())
}

/// Where the new version goes. An app in Applications, `all` users' or the user's
/// `own`, is replaced where it is. One that runs from elsewhere, such as the disk
/// image or the downloads, stays, and the new one goes into Applications.
fn place(app: &Path, all: &Path, own: &Path, may: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    if app.starts_with(all) || app.starts_with(own) {
        return app.parent().is_some_and(may).then(|| app.into());
    }
    Some(if may(all) { all } else { own }.join(INSIDE))
}

fn writable(folder: &Path) -> bool {
    unsafe extern "C" {
        fn access(path: *const c_char, mode: i32) -> i32;
    }
    // 2 is W_OK.
    CString::new(folder.as_os_str().as_bytes()).is_ok_and(|p| unsafe { access(p.as_ptr(), 2) } == 0)
}

pub fn folder() -> PathBuf {
    user().join("Library/Caches/Skylight/update")
}

pub fn sum(file: &Path) -> Result<String> {
    unsafe extern "C" {
        // From the system's CommonCrypto.
        fn CC_SHA256(data: *const u8, length: u32, digest: *mut u8) -> *mut u8;
    }
    let data = fs::read(file)?;
    let length = u32::try_from(data.len()).map_err(Error::other)?;
    let mut out = [0u8; 32];
    unsafe { CC_SHA256(data.as_ptr(), length, out.as_mut_ptr()) };
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}

/// Puts the app in the disk image into its place, and opens it. Coming back
/// without an error means that this program has to end.
pub fn run(image: &Path, version: Version) -> Result<()> {
    let app = app().and_then(|app| destination(&app)).ok_or_else(|| Error::other("no place for it"))?;
    if let Some(folder) = app.parent() {
        fs::create_dir_all(folder)?;
    }
    let at = image.with_file_name("image");
    fs::create_dir(&at)?;
    let attach = ["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"];
    done(Command::new("/usr/bin/hdiutil").args(attach).arg(&at).arg(image))?;
    let replaced = replace(&at.join(INSIDE), &app, version);
    let _ = done(Command::new("/usr/bin/hdiutil").args(["detach", "-force"]).arg(&at));
    replaced?;
    // It may have moved, and login has to open the one that is kept.
    if autostart::enabled() {
        autostart::point_to(&app.join(PROGRAM));
    }
    // As a new app of its own, which waits for this one to be gone.
    done(Command::new("/usr/bin/open").arg("-n").arg(&app).args(["--args", AGAIN]))
}

/// Makes `app` a copy of `from`, or leaves it as it was, or absent.
fn replace(from: &Path, app: &Path, version: Version) -> Result<()> {
    let name = app.file_name().ok_or_else(|| Error::other("no name"))?.to_string_lossy();
    // Beside it, so that moving them is one step.
    let new = app.with_file_name(format!(".{name}.new"));
    let old = app.with_file_name(format!(".{name}.old"));
    for left in [&new, &old] {
        let _ = fs::remove_dir_all(left);
    }
    let swapped = done(Command::new("/usr/bin/ditto").arg(from).arg(&new))
        .and_then(|()| check(&new, version))
        .and_then(|()| if app.exists() { fs::rename(app, &old) } else { Ok(()) })
        .and_then(|()| {
            fs::rename(&new, app).inspect_err(|_| {
                let _ = fs::rename(&old, app);
            })
        });
    for left in [&new, &old] {
        let _ = fs::remove_dir_all(left);
    }
    swapped
}

/// Whole, and able to run here. It may need a newer system than this one, which
/// has to show before anything is replaced.
fn check(app: &Path, version: Version) -> Result<()> {
    done(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(app))?;
    let program = app.join(PROGRAM);
    if !answers(&program, version, PATIENCE) {
        return Err(Error::other("does not run here"));
    }
    Ok(())
}

fn quiet(command: &mut Command) -> &mut Command {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

/// Runs a command and fails unless it did its work.
fn done(command: &mut Command) -> Result<()> {
    let status = quiet(command).status()?;
    if !status.success() {
        return Err(Error::other(format!("{:?} ended with {status}", command.get_program())));
    }
    Ok(())
}

/// True if this program starts and is the version it should be. One too old to
/// be asked takes it for a restart, and leaves without opening the settings.
fn answers(program: &Path, version: Version, patience: Duration) -> bool {
    let mut command = Command::new(program);
    let Ok(mut child) = quiet(&mut command).args(["--version", AGAIN]).stdout(Stdio::piped()).spawn() else {
        return false;
    };
    let start = Instant::now();
    while start.elapsed() < patience {
        match child.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Ok(Some(status)) => {
                let mut said = String::new();
                let read = child.stdout.take().is_some_and(|mut out| out.read_to_string(&mut said).is_ok());
                return status.success() && read && said.trim() == version.to_string();
            }
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_new_version_goes_into_applications() {
        let (all, own) = (Path::new("/Applications"), Path::new("/Users/a/Applications"));
        let to = |app: &str, may: &[&str]| {
            let at = place(Path::new(app), all, own, |f| may.iter().any(|m| f == Path::new(m)));
            at.map(|at| at.to_string_lossy().into_owned())
        };
        let (shared, mine) = ("/Applications/Skylight.app", "/Users/a/Applications/Skylight.app");
        // One in Applications stays where it is, or is left alone.
        assert_eq!(to(shared, &["/Applications"]).as_deref(), Some(shared));
        assert_eq!(to(mine, &["/Users/a/Applications"]).as_deref(), Some(mine));
        assert_eq!(to(shared, &[]), None);
        for elsewhere in ["/Volumes/Skylight/Skylight.app", "/Users/a/Downloads/Skylight 2.app", "/Applications2/S.app"] {
            assert_eq!(to(elsewhere, &["/Applications"]).as_deref(), Some(shared), "{elsewhere}");
            assert_eq!(to(elsewhere, &[]).as_deref(), Some(mine), "{elsewhere}");
        }
    }

    #[test]
    fn only_a_program_in_an_app_has_one() {
        let app = bundle(Path::new("/Applications/Skylight.app/Contents/MacOS/skylight")).unwrap();
        assert_eq!(app, Path::new("/Applications/Skylight.app"));
        for bare in ["/Users/a/skylight/target/release/skylight", "/Applications/Skylight.app/skylight"] {
            assert_eq!(bundle(Path::new(bare)), None, "{bare}");
        }
    }

    #[test]
    fn only_the_right_program_is_installed() {
        let own = Version::own();
        // Says something else, does not say it is fine, or is not there.
        for program in ["/bin/echo", "/usr/bin/false", "/nowhere/skylight"] {
            assert!(!answers(Path::new(program), own, PATIENCE), "{program}");
        }
        // Never says anything.
        assert!(!answers(Path::new("/usr/bin/yes"), own, Duration::from_millis(200)));
    }

    /// An app that only says `version`, signed as the real one is.
    fn app(at: &Path, version: &str) -> PathBuf {
        let app = at.join(INSIDE);
        let program = app.join("Contents/MacOS/skylight");
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, format!("#!/bin/sh\necho {version}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let plist = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
                     <key>CFBundleExecutable</key><string>skylight</string>\
                     <key>CFBundleIdentifier</key><string>com.coppsary.skylight.test</string></dict></plist>";
        fs::write(app.join("Contents/Info.plist"), plist).unwrap();
        done(Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(&app)).unwrap();
        app
    }

    #[test]
    fn the_app_is_swapped_whole_or_not_at_all() {
        let at = std::env::temp_dir().join(format!("skylight-test-swap-{}", std::process::id()));
        let own = Version::own();
        let here = app(&at.join("here"), "0.0.1");
        let version = || fs::read_to_string(here.join("Contents/MacOS/skylight")).unwrap();
        let entries = || fs::read_dir(at.join("here")).unwrap().count();

        // Not the version that was offered.
        assert!(replace(&app(&at.join("wrong"), "0.0.2"), &here, own).is_err());
        assert!(version().contains("0.0.1") && entries() == 1);

        let new = app(&at.join("new"), &own.to_string());
        replace(&new, &here, own).unwrap();
        assert!(version().contains(&own.to_string()) && entries() == 1);

        // Where there is none yet, it is put there.
        fs::remove_dir_all(&here).unwrap();
        replace(&new, &here, own).unwrap();
        assert!(version().contains(&own.to_string()) && entries() == 1);
        fs::remove_dir_all(&at).unwrap();
    }

    #[test]
    fn a_disk_image_that_is_none_is_left_alone() {
        let at = std::env::temp_dir().join(format!("skylight-test-image-{}", std::process::id()));
        fs::create_dir(&at).unwrap();
        let image = at.join(SETUP);
        fs::write(&image, "<html>").unwrap();
        assert!(run(&image, Version::own()).is_err());
        fs::remove_dir_all(&at).unwrap();
    }
}
