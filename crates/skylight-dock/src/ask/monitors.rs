//! How bright other monitors are. They take a moment to answer over their cable, so
//! only the helper talks to them.

use serde_json::{json, Value};
use windows::core::BOOL;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};

/// Hands over each one that answers: its number, name, and least, current and most.
fn each(mut f: impl FnMut(usize, &PHYSICAL_MONITOR, String, (u32, u32, u32))) {
    unsafe extern "system" fn found(m: HMONITOR, _: HDC, _: *mut RECT, to: LPARAM) -> BOOL {
        unsafe { (*(to.0 as *mut Vec<HMONITOR>)).push(m) };
        true.into()
    }
    let mut all: Vec<HMONITOR> = vec![];
    let mut number = 0;
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(found), LPARAM(&raw mut all as isize));
        for m in all {
            let mut n = 0;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).is_err() || n == 0 {
                continue;
            }
            let mut real = vec![PHYSICAL_MONITOR::default(); n as usize];
            if GetPhysicalMonitorsFromHMONITOR(m, &mut real).is_err() {
                continue;
            }
            for one in &real {
                let (mut low, mut now, mut high) = (0, 0, 0);
                if GetMonitorBrightness(one.hPhysicalMonitor, &mut low, &mut now, &mut high) != 0 && high > low {
                    let text = one.szPhysicalMonitorDescription;
                    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
                    f(number, one, String::from_utf16_lossy(&text[..end]), (low, now, high));
                }
                number += 1;
            }
            let _ = DestroyPhysicalMonitors(&real);
        }
    }
}

fn part((low, now, high): (u32, u32, u32)) -> f32 {
    now.saturating_sub(low) as f32 / (high - low) as f32
}

fn level((low, _, high): (u32, u32, u32), to: f32) -> u32 {
    low + (to.clamp(0.0, 1.0) * (high - low) as f32).round() as u32
}

pub fn read() -> Vec<Value> {
    let mut all = vec![];
    each(|i, _, name, range| all.push(json!({ "id": i.to_string(), "name": name, "level": part(range) })));
    all
}

pub fn set(id: &str, to: f32) {
    each(|i, m, _, range| {
        if i.to_string() == id {
            unsafe { SetMonitorBrightness(m.hPhysicalMonitor, level(range, to)) };
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only reads.
    #[test]
    fn levels_go_from_the_least_to_the_most() {
        assert_eq!((part((0, 30, 100)), part((20, 20, 80)), level((20, 0, 80), 0.5), level((0, 0, 100), 7.0)), (0.3, 0.0, 50, 100));
        let from = std::time::Instant::now();
        println!("{} answer after {:?}", read().len(), from.elapsed());
    }
}
