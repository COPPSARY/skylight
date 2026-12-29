//! The power mode of Windows, as its own settings switch it.

use windows::core::{s, w, Result, GUID, PCSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Power::PowerGetActiveScheme;

/// What each is called, with its sign.
pub const NAMED: [(&str, char); 3] = [("Best efficiency", '\u{ec48}'), ("Balanced", '\u{ec49}'), ("Best performance", '\u{ec4a}')];

/// Balanced has no number of its own.
const MODES: [GUID; 3] = [GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a), GUID::from_u128(0), GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238)];
/// The only plan that has modes.
const PLAN: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);

fn plan() -> Option<GUID> {
    unsafe {
        let mut at = std::ptr::null_mut();
        PowerGetActiveScheme(None, &mut at).ok().ok()?;
        let plan = at.as_ref().copied();
        LocalFree(Some(HLOCAL(at.cast())));
        plan
    }
}

/// Neither of them is described anywhere, but the settings of Windows use them.
fn call(name: PCSTR, mode: &mut GUID) -> Result<()> {
    unsafe {
        let lib = LoadLibraryW(w!("powrprof.dll"))?;
        let f = GetProcAddress(lib, name).ok_or_else(|| windows::core::Error::from(E_NOTIMPL))?;
        let f: unsafe extern "system" fn(*mut GUID) -> u32 = std::mem::transmute(f);
        WIN32_ERROR(f(mode)).ok()
    }
}

/// Which of them one is. Those of makers count as balanced.
fn which(mode: GUID) -> usize {
    MODES.iter().position(|m| *m == mode).unwrap_or(1)
}

/// None where there are no modes.
pub fn mode() -> Option<usize> {
    plan().filter(|p| *p == PLAN)?;
    let mut now = GUID::zeroed();
    call(s!("PowerGetActualOverlayScheme"), &mut now).ok()?;
    Some(which(now))
}

/// True only if Windows says that it is so now.
pub fn set(to: usize) -> bool {
    let Some(mut one) = MODES.get(to).copied() else { return false };
    call(s!("PowerSetActiveOverlayScheme"), &mut one).is_ok() && mode() == Some(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_mode_is_known_again() {
        assert_eq!([0, 1, 2].map(|i| which(MODES[i])), [0, 1, 2]);
        assert_eq!(which(PLAN), 1);
        assert!(!set(3));
    }

    /// Goes through all modes of this computer, and back to the one it had.
    #[test]
    #[ignore]
    fn windows_switches_and_comes_back() {
        let Some(was) = mode() else { return };
        let all = [0, 1, 2].map(set);
        assert!(set(was));
        println!("was {was}, took {all:?}");
        assert_eq!(all, [true; 3]);
    }
}
