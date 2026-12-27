//! "Start with Windows" through the per-user Run key.

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::System::Registry::*;
use windows::ApplicationModel::{StartupTask, StartupTaskState};

fn startup_task() -> windows::core::Result<StartupTask> {
    StartupTask::GetAsync(&HSTRING::from("SkylightStartup"))?.join()
}

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Windows keeps what the user switched off in its own list.
const LIST: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: PCWSTR = w!("Skylight");

pub fn enabled() -> bool {
    if crate::packaged() {
        return matches!(startup_task().and_then(|task| task.State()),
            Ok(StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy));
    }
    let entry = unsafe { RegGetValueW(HKEY_CURRENT_USER, KEY, NAME, RRF_RT_REG_SZ, None, None, None).is_ok() };
    let (mut mark, mut size) = ([0u8; 12], 12);
    let known = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER, LIST, NAME, RRF_RT_REG_BINARY, None, Some(mark.as_mut_ptr().cast()), Some(&mut size),
        )
    };
    entry && !(known.is_ok() && mark[0] & 1 == 1)
}

/// Only called when the user clicks the switch.
pub fn set(on: bool) {
    if crate::packaged() {
        if let Ok(task) = startup_task() {
            if !on {
                let _ = task.Disable();
            } else if task.State().ok() == Some(StartupTaskState::DisabledByUser) {
                crate::launch::web("ms-settings:startupapps");
            } else {
                let _ = task.RequestEnableAsync().and_then(|a| a.join());
            }
        }
        return;
    }
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, LIST, NAME);
        if !on {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME);
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let value = HSTRING::from(format!("\"{}\"", exe.display()));
        let bytes = (value.len() as u32 + 1) * 2;
        let _ = RegSetKeyValueW(
            HKEY_CURRENT_USER, KEY, NAME, REG_SZ.0, Some(value.as_ptr().cast()), bytes,
        );
    }
}
