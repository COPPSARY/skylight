//! Battery and Low Power Mode, looked at now and then.

use std::ffi::c_void;
use super::Reading;
use crate::sources::{post, Event};
use skylight_mac::cf::{self, CFArrayRef, CFTypeRef};
use skylight_mac::host;
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PBT_APMPOWERSTATUSCHANGE, WM_POWERBROADCAST};

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> CFTypeRef;
    fn IOPSCopyPowerSourcesList(info: CFTypeRef) -> CFArrayRef;
    fn IOPSGetPowerSourceDescription(info: CFTypeRef, source: CFTypeRef) -> CFTypeRef;
}

fn low_power() -> bool {
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    unsafe {
        let info: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        let on: Bool = msg_send![info, isLowPowerModeEnabled];
        on.as_bool()
    }
}

/// None on a computer without a battery.
pub fn read() -> Option<Reading> {
    unsafe {
        let info = cf::Owned::new(IOPSCopyPowerSourcesInfo())?;
        let all = cf::Owned::new(IOPSCopyPowerSourcesList(info.0))?;
        for i in 0..cf::CFArrayGetCount(all.0) {
            let one = IOPSGetPowerSourceDescription(info.0, cf::CFArrayGetValueAtIndex(all.0, i));
            if one.is_null() {
                continue;
            }
            let value = |key: &str| cf::CFDictionaryGetValue(one, cf::string(key).0);
            let text = |key: &str| cf::read_string(value(key)).unwrap_or_default();
            let number = |key: &str| {
                let v = value(key);
                let mut out = 0i64;
                let read = !v.is_null() && cf::CFNumberGetValue(v, cf::NUMBER_I64, (&raw mut out).cast()) != 0;
                read.then_some(out)
            };
            if text("Type") != "InternalBattery" {
                continue;
            }
            let (now, full) = (number("Current Capacity")?, number("Max Capacity")?.max(1));
            return Some(Reading {
                plugged: text("Power Source State") == "AC Power",
                percent: (now * 100 / full).clamp(0, 100) as u8,
                saver: low_power(),
            });
        }
    }
    None
}

/// kCFRunLoopRunFinished: there was nothing to wait on.
const NO_SOURCES: i32 = 1;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSNotificationCreateRunLoopSource(callback: extern "C" fn(*mut c_void), context: *mut c_void) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const c_void;
    fn CFRunLoopGetCurrent() -> *const c_void;
    fn CFRunLoopAddSource(run_loop: *const c_void, source: *const c_void, mode: *const c_void);
    fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, after_one: u8) -> i32;
    fn CFRelease(object: *const c_void);
}

/// Only there to end the wait.
extern "C" fn changed(_: *mut c_void) {}

/// From now on `window` receives `WM_POWERBROADCAST` for each change, and it
/// arrives as an event when nobody can see the screen.
pub fn start(window: HWND) -> Result<()> {
    host::on_sight_change(|locking, on| post(if locking { Event::Locked(on) } else { Event::Dark(on) }));
    let window = window.0 as usize;
    crate::sources::work("power", move || {
        let mut last = None;
        // The system wakes this thread when the charger or the charge changes.
        unsafe {
            let source = IOPSNotificationCreateRunLoopSource(changed, std::ptr::null_mut());
            if !source.is_null() {
                CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopDefaultMode);
                CFRelease(source);
            }
        }
        loop {
            let now = objc2::rc::autoreleasepool(|_| read());
            if last.is_some() && now != last {
                host::post(
                    HWND(window as _),
                    WM_POWERBROADCAST,
                    WPARAM(PBT_APMPOWERSTATUSCHANGE as usize),
                    LPARAM(0),
                );
            }
            last = now;
            // Low Power Mode sends no such notice, so look now and then too.
            unsafe {
                if CFRunLoopRunInMode(kCFRunLoopDefaultMode, 20.0, 1) == NO_SOURCES {
                    std::thread::sleep(std::time::Duration::from_secs(20));
                }
            }
        }
    });
    Ok(())
}
