//! Windows tells a window about each change.

use super::Reading;
use crate::sources::{post, Event};
use windows::core::Result;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE;

/// None on a computer without a battery.
pub fn read() -> Option<Reading> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    let battery = s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100 && s.ACLineStatus <= 1;
    battery.then_some(Reading { plugged: s.ACLineStatus == 1, percent: s.BatteryLifePercent, saver: s.SystemStatusFlag == 1 })
}

/// From now on `window` receives `WM_POWERBROADCAST` for each change, and
/// changes of the power mode arrive as events. It also receives
/// `WM_WTSSESSION_CHANGE` when the computer is locked or unlocked.
pub fn start(window: HWND) -> Result<()> {
    #[link(name = "wtsapi32")]
    unsafe extern "system" {
        fn WTSRegisterSessionNotification(window: HWND, whose: u32) -> i32;
    }
    unsafe {
        WTSRegisterSessionNotification(window, 0);
        for what in [
            GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING, GUID_POWER_SAVING_STATUS, GUID_SESSION_DISPLAY_STATUS,
            GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS,
        ] {
            RegisterPowerSettingNotification(HANDLE(window.0), &what, DEVICE_NOTIFY_WINDOW_HANDLE)?;
        }
        let mut handle = std::ptr::null_mut();
        PowerRegisterForEffectivePowerModeNotifications(EFFECTIVE_POWER_MODE_V2, Some(moved), None, &mut handle)
    }
}

/// Whether the screen is off now, if that is what a `WM_POWERBROADCAST` with
/// `PBT_POWERSETTINGCHANGE` is about.
///
/// # Safety
/// `news` has to be what came with that message.
pub unsafe fn dark(news: LPARAM) -> Option<bool> {
    let news = unsafe { (news.0 as *const POWERBROADCAST_SETTING).as_ref() }?;
    // 1 is on and 2 is dimmed.
    (news.PowerSetting == GUID_SESSION_DISPLAY_STATUS).then(|| news.Data[0] == 0)
}

unsafe extern "system" fn moved(mode: EFFECTIVE_POWER_MODE, _: *const core::ffi::c_void) {
    post(Event::PowerMode(mode.0));
}
