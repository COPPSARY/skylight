//! Dark mode, night light and do not disturb.

use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{interface, w, Result, GUID, HRESULT, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const LOOKS: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

pub fn dark() -> bool {
    let (mut light, mut size) = (1u32, 4);
    let _ = unsafe { RegGetValueW(HKEY_CURRENT_USER, LOOKS, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some((&raw mut light).cast()), Some(&mut size)) };
    light == 0
}

pub fn set_dark(on: bool) -> Result<()> {
    let light = !on as u32;
    for what in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, LOOKS, what, REG_DWORD.0, Some((&raw const light).cast()), 4).ok()? };
    }
    // Everything that is open changes when it hears this. One that hangs would hold
    // up the answer, so nobody waits for it.
    std::thread::spawn(|| unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").0 as isize), SMTO_ABORTIFHUNG, 300, None);
    });
    Ok(())
}

/// Do not disturb, as Windows' own settings switch it. It is not described anywhere.
const QUIET: GUID = GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf);
const LOUD: &str = "Microsoft.QuietHoursProfile.Unrestricted";
const STILL: &str = "Microsoft.QuietHoursProfile.PriorityOnly";

#[interface("6bff4732-81ec-4ffb-ae67-b6c1bc29631f")]
unsafe trait IQuiet: windows::core::IUnknown {
    unsafe fn read(&self, to: *mut PWSTR) -> HRESULT;
    unsafe fn write(&self, to: PCWSTR) -> HRESULT;
}

fn settings() -> Result<IQuiet> {
    unsafe { CoCreateInstance(&QUIET, None, CLSCTX_ALL) }
}

pub fn quiet() -> Option<bool> {
    let mut now = PWSTR::null();
    unsafe {
        settings().ok()?.read(&mut now).ok().ok()?;
        let name = now.to_string().ok();
        CoTaskMemFree(Some(now.0.cast()));
        name.map(|n| n != LOUD)
    }
}

pub fn set_quiet(on: bool) -> Result<()> {
    unsafe { settings()?.write(PCWSTR(HSTRING::from(if on { STILL } else { LOUD }).as_ptr())).ok() }
}

/// Where Windows keeps whether night light is on. Newer versions have the second one.
const STORE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\CloudStore\\Store\\DefaultAccount\\Current";
const NIGHT: &str = "windows.data.bluelightreduction.bluelightreductionstate";

fn places() -> Vec<String> {
    let mut all = vec![];
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(STORE), None, KEY_READ, &mut key).is_err() {
            return all;
        }
        let mut name = [0u16; 256];
        for i in 0.. {
            let mut len = name.len() as u32;
            if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                break;
            }
            let name = String::from_utf16_lossy(&name[..len as usize]);
            if let Some((_, kind)) = name.split_once('$').filter(|n| n.1.starts_with(NIGHT)) {
                all.push(format!("{STORE}\\{name}\\{kind}"));
            }
        }
        let _ = RegCloseKey(key);
    }
    // The newer one counts.
    all.sort_by_key(|p| !p.ends_with("perdevice"));
    all
}

fn load(place: &str) -> Option<Vec<u8>> {
    let (mut data, mut size) = (vec![0u8; 512], 512);
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(place), w!("Data"), RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
    }
    data.truncate(size as usize);
    Some(data)
}

pub fn night() -> Option<bool> {
    places().iter().filter_map(|p| load(p)).find_map(|d| Some(Note::read(&d)?.on))
}

pub fn set_night(on: bool) -> Result<()> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut done = false;
    for place in places() {
        let Some(new) = load(&place).and_then(|d| turn(&d, on, now)) else { continue };
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(place), w!("Data"), REG_BINARY.0, Some(new.as_ptr().cast()), new.len() as u32).ok()? };
        done = true;
    }
    if done { Ok(()) } else { Err(E_NOTIMPL.into()) }
}

/// Where things are in what Windows keeps.
struct Note {
    /// Where the time of the last change starts and ends.
    time: (usize, usize),
    /// Where the length of the inner part is. That part begins right after.
    inner: usize,
    on: bool,
}

const HEAD: [u8; 10] = [0x43, 0x42, 1, 0, 0x0a, 2, 1, 0, 0x2a, 6];
const INNER: [u8; 4] = [0x43, 0x42, 1, 0];

impl Note {
    /// None for anything that does not look exactly as it should.
    fn read(d: &[u8]) -> Option<Self> {
        if !d.starts_with(&HEAD) {
            return None;
        }
        let end = HEAD.len() + d[HEAD.len()..].iter().take(10).position(|b| b & 0x80 == 0)? + 1;
        let inner = end + 3;
        let same = d.get(end..inner)? == [0x2a, 0x2b, 0x0e] && d.get(inner + 1..inner + 5)? == INNER;
        // What it holds, and three more bytes that end it.
        let whole = d.len() == inner + 1 + *d.get(inner)? as usize + 3;
        (same && whole).then(|| Self { time: (HEAD.len(), end), inner, on: d.get(inner + 5..inner + 7) == Some(&[0x10, 0]) })
    }
}

/// The same with night light on or off.
fn turn(d: &[u8], on: bool, now: u64) -> Option<Vec<u8>> {
    let note = Note::read(d)?;
    let mut out = d.to_vec();
    let flag = note.inner + 5;
    if on && !note.on {
        out.splice(flag..flag, [0x10, 0]);
        out[note.inner] += 2;
    } else if !on && note.on {
        out.drain(flag..flag + 2);
        out[note.inner] -= 2;
    }
    // Seven bits at a time, with one more to say that others follow.
    let mut time = vec![];
    let mut left = now;
    while left > 0x7f {
        time.push(left as u8 & 0x7f | 0x80);
        left >>= 7;
    }
    time.push(left as u8);
    out.splice(note.time.0..note.time.1, time);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFF: [u8; 41] = [
        0x43, 0x42, 1, 0, 0x0a, 2, 1, 0, 0x2a, 6, 0xec, 0xd4, 0xf7, 0xb9, 6, 0x2a, 0x2b, 0x0e, 0x13, 0x43, 0x42, 1, 0, 0xd0, 0x0a, 2,
        0xc6, 0x14, 0xf8, 0x9d, 0xc8, 0xcb, 0xbe, 0xea, 0xce, 0xed, 1, 0, 0, 0, 0,
    ];

    #[test]
    fn night_light_turns_on_and_off_again() {
        // The time that is in there already.
        let then = 0x6c | 0x54 << 7 | 0x77 << 14 | 0x39 << 21 | 6 << 28;
        assert_eq!(turn(&OFF, false, then).unwrap(), OFF);
        let on = turn(&OFF, true, then).unwrap();
        assert_eq!((on.len(), on[18], &on[23..25]), (43, 0x15, &[0x10, 0][..]));
        assert!(Note::read(&on).unwrap().on && !Note::read(&OFF).unwrap().on);
        assert_eq!(turn(&on, true, then).unwrap(), on, "twice is the same");
        assert_eq!(turn(&on, false, then).unwrap(), OFF);
    }

    #[test]
    fn what_looks_odd_is_left_alone() {
        assert!(turn(&OFF[..40], true, 1).is_none() && turn(&[], true, 1).is_none());
        let mut other = OFF;
        other[0] = 0x44;
        assert!(turn(&other, true, 1).is_none());
    }

    #[test]
    fn this_computer_keeps_it_as_expected() {
        for d in places().iter().filter_map(|p| load(p)) {
            println!("{} bytes, read {}", d.len(), Note::read(&d).is_some());
        }
    }
}
