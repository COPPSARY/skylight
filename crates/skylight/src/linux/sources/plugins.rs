//! Running the program of a plugin, and ending it with all it started. A Mac
//! uses this file too.

use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};

/// Gives it a group of its own, which what it starts belongs to as well.
pub(super) fn prepare(command: &mut Command) {
    command.process_group(0);
    // An app on a Mac does not know where Homebrew puts its programs.
    #[cfg(target_os = "macos")]
    {
        let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin:/usr/sbin:/sbin".into());
        command.env("PATH", format!("{path}:/opt/homebrew/bin:/usr/local/bin"));
    }
}

/// Windows only: here nobody has to allow that.
pub(super) fn may_come_forward(_: u32) {}

/// The same, as Skylight Control is only there on Windows.
pub(super) fn farewell(_: &Path) {}

/// Writes a file that only this user can read. It is not encrypted, as any
/// program of the same user could get the key to it too.
pub(super) fn keep(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.write_all(data)
}

pub(super) fn kept(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// A program and everything it starts.
pub(super) struct Group(i32);

impl Group {
    pub(super) fn of(child: &Child) -> Self {
        Self(child.id() as i32)
    }

    /// For the dock, which is there on Windows only.
    pub(super) fn alone(child: &Child) -> Self {
        Self::of(child)
    }

    pub(super) fn kill(self) {
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        const SIGKILL: i32 = 9;
        // Below zero means the whole group.
        unsafe { kill(-self.0, SIGKILL) };
    }

    /// Lets what is still running go on.
    pub(super) fn leave(self) {}
}
