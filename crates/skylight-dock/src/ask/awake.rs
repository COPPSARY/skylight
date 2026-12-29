//! Keeps the computer and its screen on. Windows forgets it by itself when the dock
//! ends, so nothing is left behind.

use windows::Win32::System::Power::*;

/// It counts for the thread that asks, so only the one with the windows does.
pub fn keep(on: bool) {
    let what = if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS };
    unsafe { SetThreadExecutionState(what) };
}

/// Whether some app does not let the screen turn off, as Windows tells everyone. Which
/// one it is only an administrator may ask.
pub fn held() -> bool {
    let mut state = 0u32;
    let read = unsafe { CallNtPowerInformation(SystemExecutionState, None, 0, Some((&raw mut state).cast()), 4) };
    read.is_ok() && state & ES_DISPLAY_REQUIRED.0 != 0
}

/// The user's own switch in Windows, or that the battery got low.
pub fn saving() -> bool {
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.SystemStatusFlag == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_takes_it_and_forgets_it() {
        std::thread::spawn(|| {
            let now = || unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
            keep(true);
            assert_eq!(now(), ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
            keep(true);
            assert!(held());
            keep(false);
            assert_eq!(now(), ES_CONTINUOUS);
        }).join().unwrap();
    }
}
