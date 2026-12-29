//! Running the program of a plugin, and ending it with all it started.

use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_ANY};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};

/// No window of its own flashes up.
pub(super) fn prepare(command: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Lets a program bring its window forward, which only the one the user is in can allow.
pub(super) fn may_come_forward(pid: u32) {
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(pid) };
}

/// On some laptops Skylight Control has a helper with administrator rights. It goes too,
/// for which Windows asks, unless the app Skylight Control is there and needs it.
pub(super) fn farewell(folder: &Path) {
    const HELPER: &str = "skylight-control-helper.exe";
    let key = w!("SYSTEM\\CurrentControlSet\\Services\\SkylightControlHelper");
    let there = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, w!("ImagePath"), RRF_RT_ANY, None, None, None) }.is_ok();
    let app = std::env::var_os("LOCALAPPDATA").is_some_and(|l| Path::new(&l).join("SkylightControl\\skylight-control.exe").exists());
    if !there || app {
        return;
    }
    // The folder is gone before the user has answered.
    let own = std::env::temp_dir().join(format!("skylight-{}", std::process::id()));
    let copy = own.join(HELPER);
    if std::fs::create_dir_all(&own).and_then(|()| std::fs::copy(folder.join(HELPER), &copy)).is_err() {
        return;
    }
    std::thread::spawn(move || unsafe {
        let file = HSTRING::from(copy.as_os_str());
        let mut ask = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: w!("runas"), lpFile: PCWSTR(file.as_ptr()), lpParameters: w!("--remove"), ..Default::default()
        };
        if ShellExecuteExW(&mut ask).is_ok() && !ask.hProcess.is_invalid() {
            WaitForSingleObject(ask.hProcess, 30_000);
            let _ = CloseHandle(ask.hProcess);
        }
        let _ = std::fs::remove_dir_all(own);
    });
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
