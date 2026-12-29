//! The keyboards to type with. Two of them can be for the same language.

use std::collections::BTreeMap;
use std::sync::Mutex;

use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::WindowsAndMessaging::*;

/// A keyboard as Windows counts them: the language in the lower half, and what is on
/// the keys in the upper one.
pub type Keyboard = u32;

pub fn of(layout: HKL) -> Keyboard {
    layout.0 as usize as u32
}

/// The other way round, for a message to a window.
fn layout(k: Keyboard) -> HKL {
    HKL(k as i32 as isize as _)
}

fn language(k: Keyboard) -> u16 {
    k as u16
}

/// The ones that the user added. Windows sometimes loads others that were never
/// asked for.
pub fn all() -> Vec<Keyboard> {
    let mut all = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut all)) };
    let all: Vec<Keyboard> = all[..(n.max(0) as usize).min(32)].iter().map(|l| of(*l)).collect();
    let (chosen, kept) = (chosen(), kept());
    let own: Vec<Keyboard> = all.iter().filter(|k| kept.contains(&language(**k)) || fits(&tag(language(**k)), &chosen)).copied().collect();
    if own.is_empty() { all } else { own }
}

/// The languages of the keyboards that are there at every sign-in. One can be missing
/// among the languages of Windows, although it is in its list of keyboards.
fn kept() -> Vec<u16> {
    (1..=32).map_while(|n| {
        let mut text = [0u16; 16];
        let mut size = size_of_val(&text) as u32;
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER, w!("Keyboard Layout\\Preload"), &HSTRING::from(n.to_string()), RRF_RT_REG_SZ,
                None, Some(text.as_mut_ptr().cast()), Some(&mut size),
            )
        };
        read.is_ok().then(|| u32::from_str_radix(&until_zero(&text), 16).unwrap_or(0) as u16)
    }).collect()
}

fn until_zero(text: &[u16]) -> String {
    String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default())
}

/// What is on the keys: its number in the registry, and its name there, such as "US".
fn keys(k: Keyboard) -> (u32, String) {
    static KNOWN: Mutex<BTreeMap<Keyboard, (u32, String)>> = Mutex::new(BTreeMap::new());
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    known.entry(k).or_insert_with(|| {
        let high = k >> 16;
        let id = if high & 0xf000 == 0xf000 { special(high & 0xfff) } else { Some(high) };
        let id = id.unwrap_or(language(k) as u32);
        (id, told(id, w!("Layout Text")).unwrap_or_default().replace("United States", "US"))
    }).clone()
}

const LAYOUTS: &str = "SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts";

fn told(id: u32, what: windows::core::PCWSTR) -> Option<String> {
    let mut text = [0u16; 128];
    let mut size = size_of_val(&text) as u32;
    let key = HSTRING::from(format!("{LAYOUTS}\\{id:08x}"));
    let read = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &key, what, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) };
    read.is_ok().then(|| until_zero(&text))
}

/// Those that are not the usual one of their language have a number of their own.
fn special(number: u32) -> Option<u32> {
    let mut all = HKEY::default();
    unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(LAYOUTS), None, KEY_READ, &mut all) }.ok().ok()?;
    let mut found = None;
    for n in 0.. {
        let mut name = [0u16; 16];
        let mut len = name.len() as u32;
        let next = unsafe { RegEnumKeyExW(all, n, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) };
        if next.is_err() {
            break;
        }
        let Ok(id) = u32::from_str_radix(&until_zero(&name), 16) else { continue };
        if told(id, w!("Layout Id")).and_then(|t| u32::from_str_radix(&t, 16).ok()) == Some(number) {
            found = Some(id);
            break;
        }
    }
    let _ = unsafe { RegCloseKey(all) };
    found
}

/// Such as US, INTL or DE.
fn brief((id, name): &(u32, String)) -> String {
    if name.contains("International") { "INTL".into() } else { about(*id as u16, LOCALE_SISO3166CTRYNAME) }
}

/// Such as "en-US" and "km".
fn chosen() -> Vec<String> {
    let mut text = [0u16; 512];
    let mut size = size_of_val(&text) as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER, w!("Control Panel\\International\\User Profile"), w!("Languages"), RRF_RT_REG_MULTI_SZ,
            None, Some(text.as_mut_ptr().cast()), Some(&mut size),
        )
    };
    if read.is_err() {
        return vec![];
    }
    text[..size as usize / 2].split(|c| *c == 0).filter(|t| !t.is_empty()).map(String::from_utf16_lossy).collect()
}

/// A language can be chosen without its country.
fn fits(tag: &str, chosen: &[String]) -> bool {
    chosen.iter().any(|c| tag.eq_ignore_ascii_case(c) || tag.get(..c.len()).is_some_and(|t| t.eq_ignore_ascii_case(c)) && tag[c.len()..].starts_with('-'))
}

fn tag(language: u16) -> String {
    let mut name = [0u16; 85];
    let len = unsafe { LCIDToLocaleName(language as u32, Some(&mut name), 0) };
    String::from_utf16_lossy(&name[..(len as usize).saturating_sub(1)])
}

/// What the window in front is typed in.
pub fn now() -> Keyboard {
    // What has the focus can belong to another program than its window.
    let mut about = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    let read = |window: HWND| unsafe {
        let thread = GetWindowThreadProcessId(window, None);
        if window.is_invalid() || thread == 0 { 0 } else { of(GetKeyboardLayout(thread)) }
    };
    let focus = unsafe { GetGUIThreadInfo(0, &mut about) }.map_or(0, |_| read(about.hwndFocus));
    if focus != 0 { focus } else { read(unsafe { GetForegroundWindow() }) }
}

fn about(language: u16, what: u32) -> String {
    let mut text = [0u16; 128];
    let len = unsafe { GetLocaleInfoEx(&HSTRING::from(tag(language)), what, Some(&mut text)) };
    String::from_utf16_lossy(&text[..(len as usize).saturating_sub(1)])
}

fn letters(k: Keyboard) -> String {
    about(language(k), LOCALE_SISO639LANGNAME2).to_uppercase()
}

/// Whether the user has another keyboard for what looks like the same language.
fn twice(k: Keyboard, all: &[Keyboard]) -> bool {
    all.iter().any(|o| *o != k && letters(*o) == letters(k))
}

/// Three letters, such as ENG, and the keyboard if that alone does not tell them apart.
pub fn short(k: Keyboard) -> String {
    short_of(k, &all())
}

fn short_of(k: Keyboard, all: &[Keyboard]) -> String {
    if twice(k, all) { format!("{} {}", letters(k), brief(&keys(k))) } else { letters(k) }
}

/// As those who speak it write it.
pub fn name(k: Keyboard) -> String {
    name_of(k, &all())
}

fn name_of(k: Keyboard, all: &[Keyboard]) -> String {
    let name = about(language(k), LOCALE_SNATIVELANGUAGENAME);
    if twice(k, all) { format!("{name}  \u{b7}  {}", keys(k).1) } else { name }
}

/// Asks a window to switch, which reaches all others too unless Windows is told to
/// keep a language for each. Fails for a window with more rights than the dock.
pub fn switch(window: HWND, to: Keyboard) -> Result<()> {
    unsafe { PostMessageW(Some(window), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(layout(to).0 as isize)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_have_names() {
        assert_eq!((short_of(US, &[US, KHMER]).as_str(), short_of(KHMER, &[US, KHMER]).as_str()), ("ENG", "KHM"));
        assert!(!name_of(KHMER, &[KHMER]).is_empty());
    }

    const US: Keyboard = 0x0409_0409;
    const KHMER: Keyboard = 0xf02f_0453;
    /// The same keys with accents, for British English.
    const INTL: Keyboard = 0xf001_0809;

    #[test]
    fn two_keyboards_for_one_language_are_told_apart() {
        let all = [US, KHMER, INTL];
        assert_eq!(all.map(|k| short_of(k, &all)), ["ENG US", "KHM", "ENG INTL"]);
        assert!(name_of(US, &all).ends_with("US") && name_of(INTL, &all).ends_with("US-International"));
        // Also if both are for the very same English.
        let same = [US, 0xf001_0409];
        assert_eq!(same.map(|k| short_of(k, &same)), ["ENG US", "ENG INTL"]);
    }

    #[test]
    fn a_keyboard_goes_there_and_back() {
        for k in [US, KHMER, INTL] {
            assert_eq!(of(layout(k)), k);
        }
        // Windows wants the upper half filled with ones.
        assert_eq!(layout(INTL).0 as usize, 0xffff_ffff_f001_0809);
    }

    #[test]
    #[ignore]
    fn those_of_this_computer() {
        for k in all() {
            println!("{k:08x} {} | {}", short(k), name(k));
        }
        println!("now {:08x}", now());
    }

    #[test]
    fn only_languages_that_were_chosen() {
        let chosen = ["en-US".to_string(), "km".to_string()];
        assert!(fits("en-US", &chosen) && fits("km-KH", &chosen));
        assert!(!fits("en-GB", &chosen) && !fits("kmr-TR", &chosen) && !fits("", &chosen));
    }

    /// Changes the language of this computer for a moment.
    #[test]
    #[ignore]
    fn it_switches_and_comes_back() {
        let (all, was) = (all(), now());
        println!("{all:?} {was:x}");
        let Some(to) = all.iter().copied().find(|k| *k != was) else { return };
        for l in [to, was] {
            let t = std::time::Instant::now();
            println!("{:?}", switch(unsafe { GetForegroundWindow() }, l));
            while now() != l && t.elapsed().as_millis() < 600 {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            println!("{l:x}: {} after {} ms", now() == l, t.elapsed().as_millis());
        }
    }
}
