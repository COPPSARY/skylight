//! Installing a newer version with the installer in its package.

use super::Version;
use crate::app::AGAIN;
use crate::{autostart, boot};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Error, Read, Result};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const SETUP: &str = "skylight-linux-x86_64.tar.gz";
/// The folder in it.
const INSIDE: &str = "skylight-linux-x86_64";

/// False where the package would not run, and for a copy that a package manager
/// put there, as that updates it. The installer puts any other into its place.
pub fn installed() -> bool {
    let own = std::env::current_exe().and_then(fs::canonicalize);
    cfg!(target_arch = "x86_64") && own.is_ok_and(|exe| !managed(&exe))
}

/// Where only the system's own tools put programs, or someone with its rights.
fn managed(program: &Path) -> bool {
    ["/usr", "/opt", "/nix"].iter().any(|at| program.starts_with(at))
}

fn data() -> PathBuf {
    boot::folder("XDG_DATA_HOME", ".local/share")
}

/// The user's own, as others can write to the one for temporary files.
pub fn folder() -> PathBuf {
    boot::folder("XDG_CACHE_HOME", ".cache").join("Skylight/update")
}

pub fn sum(file: &Path) -> Result<String> {
    let mut file = fs::File::open(file)?;
    let mut part = vec![0u8; 64 << 10];
    let mut hash = Sha256::new();
    loop {
        let read = file.read(&mut part)?;
        if read == 0 {
            return Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect());
        }
        hash.update(&part[..read]);
    }
}

/// Unpacks the package and runs its installer. That ends this program, so
/// coming back from here means that it did not get that far.
pub fn run(package: &Path, version: Version) -> Result<()> {
    let to = package.with_file_name("new");
    fs::create_dir(&to)?;
    let done = quiet("tar").arg("-xzf").arg(package).arg("-C").arg(&to).arg("--no-same-owner").status()?;
    let from = to.join(INSIDE);
    // It may need a newer system than this one, which has to show before
    // anything is replaced.
    if !done.success() || !answers(&from.join("skylight"), version) {
        return Err(Error::other("does not run here"));
    }
    let extension = data().join("gnome-shell/extensions/skylight@coppsary.github.io").exists();
    let status = apart()
        .arg(from.join("install.sh"))
        .args(choices(autostart::enabled(), extension))
        // Goes on when this program ends, however it was started.
        .process_group(0)
        .status()?;
    Err(Error::other(format!("the installer ended with {status}")))
}

/// A shell for the installer that is not counted as part of this program, which
/// it ends. Opened at sign-in, the island is a service, and systemd before
/// version 250 stops everything a service started once its program has ended.
/// In a scope of its own the installer goes on.
fn apart() -> Command {
    let own = ["--user", "--scope", "--quiet", "--collect"];
    // Without systemd there is nothing to get away from.
    if !quiet("systemd-run").args(own).arg("true").status().is_ok_and(|s| s.success()) {
        return quiet("sh");
    }
    let mut command = quiet("systemd-run");
    command.args(own).arg("sh");
    command
}

fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

/// True if this program starts and is the version it should be. One too old to
/// be asked takes it for a restart, and leaves without opening the settings.
fn answers(program: &Path, version: Version) -> bool {
    let said = quiet(program).args(["--version", AGAIN]).stdout(Stdio::piped()).output();
    said.is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == version.to_string())
}

/// What the user has now, so an update changes neither.
fn choices(startup: bool, extension: bool) -> Vec<&'static str> {
    let all = [("--no-startup", startup), ("--no-extension", extension)];
    all.iter().filter(|c| !c.1).map(|c| c.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_managers_copy_is_left_to_it() {
        for theirs in ["/usr/lib/skylight/skylight", "/opt/skylight/skylight", "/nix/store/x/bin/skylight"] {
            assert!(managed(Path::new(theirs)), "{theirs}");
        }
        for ours in ["/home/a/.local/share/Skylight/skylight", "/home/a/Downloads/x/skylight", "/usrx/skylight"] {
            assert!(!managed(Path::new(ours)), "{ours}");
        }
    }

    #[test]
    fn the_users_choices_are_kept() {
        assert!(choices(true, true).is_empty());
        assert_eq!(choices(false, true), ["--no-startup"]);
        assert_eq!(choices(false, false), ["--no-startup", "--no-extension"]);
    }

    #[test]
    fn only_the_right_program_is_installed() {
        let own = Version::own();
        // Says something else, does not say it is fine, or is not there.
        for program in ["/bin/echo", "/bin/false", "/nowhere/skylight"] {
            assert!(!answers(Path::new(program), own), "{program}");
        }
    }

    #[test]
    fn a_package_that_is_none_is_left_alone() {
        let at = std::env::temp_dir().join(format!("skylight-test-package-{}", std::process::id()));
        fs::create_dir(&at).unwrap();
        let package = at.join(SETUP);
        fs::write(&package, "<html>").unwrap();
        assert!(run(&package, Version::own()).is_err());
        fs::remove_dir_all(&at).unwrap();
    }
}
