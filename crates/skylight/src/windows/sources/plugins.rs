//! Running the program of a plugin, and ending it with all it started.

use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::*;

/// No window of its own flashes up.
pub(super) fn prepare(command: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Lets a program bring its window forward, which only the one the user is in can allow.
pub(super) fn may_come_forward(pid: u32) {
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(pid) };
}

/// Writes a file that only this user of this PC can read.
pub(super) fn keep(path: &Path, data: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, crate::sources::voice::sealed(data, true)?)
}

pub(super) fn kept(path: &Path) -> Option<Vec<u8>> {
    crate::sources::voice::sealed(&std::fs::read(path).ok()?, false).ok()
}

/// A program and everything it starts. Windows ends them all when this is
/// dropped, or when the island goes away in any other manner.
pub(super) struct Group(HANDLE);
unsafe impl Send for Group {}

impl Drop for Group {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Group {
    pub(super) fn of(child: &Child) -> Self {
        Self::with(child, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)
    }

    /// Only the program itself. What it starts lives on, such as the apps that the
    /// user opens from the dock, and what brings the taskbar back after it.
    pub(super) fn alone(child: &Child) -> Self {
        Self::with(child, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK)
    }

    fn with(child: &Child, flags: JOB_OBJECT_LIMIT) -> Self {
        let me = Self(unsafe { CreateJobObjectW(None, PCWSTR::null()) }.unwrap_or_default());
        me.limit(flags);
        let _ = unsafe { AssignProcessToJobObject(me.0, HANDLE(child.as_raw_handle())) };
        me
    }

    fn limit(&self, flags: JOB_OBJECT_LIMIT) {
        let mut all = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        all.BasicLimitInformation.LimitFlags = flags;
        let size = size_of_val(&all) as u32;
        let _ = unsafe { SetInformationJobObject(self.0, JobObjectExtendedLimitInformation, (&raw const all).cast(), size) };
    }

    pub(super) fn kill(self) {
        let _ = unsafe { TerminateJobObject(self.0, 1) };
    }

    /// Lets what is still running go on.
    pub(super) fn leave(self) {
        self.limit(JOB_OBJECT_LIMIT::default());
    }
}
