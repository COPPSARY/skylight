//! What is used often, and what was opened lately. Windows keeps both for its own
//! Start, and whoever turned that off there does not get it here either. It is only
//! read, and never leaves the computer.

use std::time::SystemTime;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::System::Registry::*;

const USED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\UserAssist\\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\\Count";
const DAY: f64 = 86_400.0;

/// Whether Windows may keep this.
fn allowed(what: PCWSTR) -> bool {
    let (mut on, mut size) = (1u32, 4u32);
    let place = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let _ = unsafe { RegGetValueW(HKEY_CURRENT_USER, place, what, RRF_RT_REG_DWORD, None, Some((&raw mut on).cast()), Some(&mut size)) };
    on != 0
}

/// Windows writes the names with every letter moved by half the alphabet.
fn plain(text: &str) -> String {
    let turn = |c: char, a: u8| ((c as u8 - a + 13) % 26 + a) as char;
    text.chars().map(|c| match c { 'a'..='z' => turn(c, b'a'), 'A'..='Z' => turn(c, b'A'), _ => c }).collect()
}

/// How much an app matters now. What was not used for long matters no more.
fn worth(runs: u32, days: f64) -> f64 {
    runs as f64 * match days { ..2.0 => 8.0, ..7.0 => 4.0, ..30.0 => 2.0, ..90.0 => 1.0, _ => 0.0 }
}

/// How often it ran, and when it did last, in seconds since 1601.
fn read(data: &[u8]) -> Option<(u32, f64)> {
    let runs = u32::from_le_bytes(data.get(4..8)?.try_into().ok()?);
    let last = u64::from_le_bytes(data.get(60..68)?.try_into().ok()?);
    Some((runs, last as f64 / 1e7))
}

/// Ids of apps in small letters, those that matter most first.
pub fn apps() -> Vec<String> {
    #[cfg(debug_assertions)]
    if crate::stage::trying() {
        // A test shows nothing about the user.
        return std::env::var("DOCK_OFTEN").unwrap_or_default().split(';').map(str::to_lowercase).collect();
    }
    if !allowed(w!("Start_TrackProgs")) {
        return vec![];
    }
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |t| t.as_secs_f64()) + 11_644_473_600.0;
    let mut key = HKEY::default();
    let mut all = vec![];
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(USED), None, KEY_READ, &mut key).is_err() {
            return vec![];
        }
        for i in 0.. {
            let (mut name, mut data) = ([0u16; 1024], [0u8; 128]);
            let (mut wide, mut size) = (name.len() as u32, data.len() as u32);
            let read_one = RegEnumValueW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut wide, None, None, Some(data.as_mut_ptr()), Some(&mut size));
            if read_one == windows::Win32::Foundation::ERROR_MORE_DATA {
                continue;
            }
            if read_one.is_err() {
                break;
            }
            let Some((runs, last)) = read(&data[..(size as usize).min(data.len())]) else { continue };
            let worth = worth(runs, (now - last) / DAY);
            if worth > 0.0 {
                all.push((worth, plain(&String::from_utf16_lossy(&name[..wide as usize])).to_lowercase()));
            }
        }
        let _ = RegCloseKey(key);
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().map(|a| a.1).collect()
}

/// Links to files that were opened, the newest first.
pub fn links() -> Vec<std::path::PathBuf> {
    if !allowed(w!("Start_TrackDocs")) {
        return vec![];
    }
    let base = format!("{}\\Microsoft\\Windows\\Recent", std::env::var("APPDATA").unwrap_or_default());
    #[cfg(debug_assertions)]
    let base = if crate::stage::trying() { std::env::var("DOCK_LATELY").unwrap_or_default() } else { base };
    let mut all: Vec<_> = std::fs::read_dir(base).into_iter().flatten().flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e == "lnk"))
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
    all.sort_by(|a, b| b.cmp(a));
    all.into_iter().take(30).map(|f| f.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_turned_back() {
        assert_eq!(plain("Zvpebfbsg.Jvaqbjf.Rkcybere"), "Microsoft.Windows.Explorer");
        assert_eq!(plain(&plain("{7C5A40EF}\\calc 2.exe")), "{7C5A40EF}\\calc 2.exe");
    }

    #[test]
    fn what_is_new_comes_before_what_was_much() {
        assert!(worth(10, 1.0) > worth(30, 20.0));
        assert_eq!(worth(500, 200.0), 0.0);
        assert_eq!(read(&[0; 20]), None);
    }

    /// Only counts, as the names are nobody's business.
    #[test]
    fn this_computer_answers() {
        println!("{} apps, {} links", apps().len(), links().len());
    }
}
