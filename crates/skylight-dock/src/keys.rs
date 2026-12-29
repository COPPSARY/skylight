//! The Windows key opens Start, together with A, N or X what the dock has for it, and
//! with T it brings a dock that hides. Of all other keys it only sees that there was
//! one, as the Windows key was not pressed alone then. It keeps nothing, and lets them
//! through at once. When the program ends, for whatever reason, Windows answers them
//! again.

use crate::event::{post, Event};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// On keys that the dock presses itself, which are meant for Windows.
pub const OWN: usize = 0x5344_4f43;
/// A key that means nothing. Without one between them, pressing and letting go of
/// the Windows key would open Start.
const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xe8);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shortcut {
    Quick,
    Start,
    /// What came in, and the month.
    Day,
    /// What a right click on Start offers.
    Menu,
    /// Brings the dock, if it hides.
    Show,
}

static THREAD: AtomicU32 = AtomicU32::new(0);
/// Whether the dock hides, as only then there is something to bring.
static HIDES: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
/// The key that was taken, until it is let go.
static TAKEN: AtomicU32 = AtomicU32::new(0);

fn shortcut(key: u32) -> Option<Shortcut> {
    match VIRTUAL_KEY(key as u16) {
        VK_A => Some(Shortcut::Quick),
        VK_N => Some(Shortcut::Day),
        VK_X => Some(Shortcut::Menu),
        VK_T if HIDES.load(Relaxed) => Some(Shortcut::Show),
        _ => None,
    }
}

/// Whether only the Windows key was pressed since it went down.
static ALONE: AtomicBool = AtomicBool::new(false);

/// Whether the Windows key is alone after a key moved, and whether Start opens now.
/// `held` is whether it was down already, and `free` whether nothing else is held.
fn alone(windows: bool, down: bool, held: bool, free: bool, was: bool) -> (bool, bool) {
    match (windows, down) {
        (true, true) => (if held { was } else { free }, false),
        (true, false) => (false, was),
        (false, true) => (false, false),
        (false, false) => (was, false),
    }
}

/// Presses the key that means nothing, so that Windows opens nothing by itself. It
/// also lets the dock bring its panel to the front.
fn nothing() {
    let press = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: NOTHING, dwFlags: flags, dwExtraInfo: OWN, ..Default::default() } },
    };
    unsafe { SendInput(&[press(KEYBD_EVENT_FLAGS(0)), press(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) };
}

/// Whether the keyboard was switched with Windows and Space, until the first is let go.
static SPACED: AtomicBool = AtomicBool::new(false);

/// Whether letting go of a key may have switched the keyboard. With `win` held that is
/// Space, and else two of `all`, which are Ctrl, Alt and Shift.
fn switches(key: u32, win: bool, all: [bool; 3], spaced: bool) -> bool {
    match VIRTUAL_KEY(key as u16) {
        VK_SPACE => win,
        VK_LWIN | VK_RWIN => spaced,
        VK_LCONTROL | VK_RCONTROL => all[2],
        VK_LMENU | VK_RMENU => all[2],
        VK_LSHIFT | VK_RSHIFT => all[0] || all[1],
        _ => false,
    }
}

#[derive(Debug, PartialEq)]
enum Verdict {
    Pass,
    /// Windows does not get it. What it opens, unless it is only held.
    Take(Option<Shortcut>),
}

/// What happens with a key. `taken` is one that was taken before and is still down.
/// `win` is whether only the Windows key is held with it.
fn judge(key: u32, down: bool, win: bool, taken: u32) -> Verdict {
    // Windows never saw it go down, so it must not see it come up either.
    if key == taken {
        return Verdict::Take(None);
    }
    match shortcut(key) {
        Some(s) if down && win => Verdict::Take(Some(s)),
        _ => Verdict::Pass,
    }
}

pub fn hiding(on: bool) {
    HIDES.store(on, Relaxed);
}

/// Starts or stops looking at keys.
pub fn watch(on: bool) {
    let thread = THREAD.load(Relaxed);
    if !on && thread != 0 {
        let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
    if on && thread == 0 {
        let _ = std::thread::Builder::new().name("keys".into()).stack_size(128 << 10).spawn(|| unsafe {
            THREAD.store(GetCurrentThreadId(), Relaxed);
            // Nothing may keep it waiting, as every key passes here.
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            if let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(heard), None, 0) {
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
                let _ = UnhookWindowsHookEx(hook);
            }
            TAKEN.store(0, Relaxed);
            THREAD.store(0, Relaxed);
        });
    }
}

/// Leaves them to Windows for a while, such as during a game.
pub fn pause(on: bool) {
    PAUSED.store(on, Relaxed);
}

unsafe extern "system" fn heard(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    unsafe {
        let pass = || CallNextHookEx(None, code, what, about);
        if code != HC_ACTION as i32 {
            return pass();
        }
        let key = &*(about.0 as *const KBDLLHOOKSTRUCT);
        let taken = TAKEN.load(Relaxed);
        if key.dwExtraInfo == OWN {
            return pass();
        }
        let down = matches!(what.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let held = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
        let free = ![VK_CONTROL, VK_SHIFT, VK_MENU].into_iter().any(held);
        let windows = [VK_LWIN.0, VK_RWIN.0].contains(&(key.vkCode as u16));
        if !down {
            let win = held(VK_LWIN) || held(VK_RWIN);
            let space = key.vkCode == VK_SPACE.0 as u32 && win;
            let spaced = if windows { SPACED.swap(false, Relaxed) } else { SPACED.fetch_or(space, Relaxed) };
            if switches(key.vkCode, win, [VK_CONTROL, VK_MENU, VK_SHIFT].map(held), spaced) {
                post(Event::Typing);
            }
        }
        let before = windows && held(VIRTUAL_KEY(key.vkCode as u16));
        let (now, opens) = alone(windows, down, before, free && !PAUSED.load(Relaxed), ALONE.load(Relaxed));
        ALONE.store(now, Relaxed);
        if windows && down && now && !before || opens {
            nothing();
        }
        if opens {
            post(Event::Shortcut(Shortcut::Start));
        }
        if shortcut(key.vkCode).is_none() || PAUSED.load(Relaxed) && taken == 0 {
            return pass();
        }
        let win = (held(VK_LWIN) || held(VK_RWIN)) && free;
        match judge(key.vkCode, down, win, taken) {
            Verdict::Pass => pass(),
            Verdict::Take(opens) => {
                TAKEN.store(if down { key.vkCode } else { 0 }, Relaxed);
                if let Some(s) = opens {
                    nothing();
                    post(Event::Shortcut(s));
                }
                LRESULT(1)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u32 = VK_A.0 as u32;
    const D: u32 = VK_D.0 as u32;

    #[test]
    fn only_its_own_keys_are_taken() {
        assert_eq!(judge(A, true, true, 0), Verdict::Take(Some(Shortcut::Quick)));
        assert_eq!(judge(VK_X.0 as u32, true, true, 0), Verdict::Take(Some(Shortcut::Menu)));
        assert_eq!(judge(A, true, false, 0), Verdict::Pass, "typing an a");
        for other in [VK_D, VK_E, VK_L, VK_T, VK_V, VK_TAB, VK_LWIN, VK_SPACE] {
            assert_eq!(judge(other.0 as u32, true, true, 0), Verdict::Pass);
        }
    }

    #[test]
    fn shortcuts_for_the_keyboard_are_noticed() {
        let key = |k: VIRTUAL_KEY, win, all| switches(k.0 as u32, win, all, false);
        assert!(key(VK_SPACE, true, [false; 3]) && !key(VK_SPACE, false, [false; 3]), "not each space that is typed");
        assert!(key(VK_LSHIFT, false, [false, true, false]) && key(VK_LMENU, false, [false, false, true]) && key(VK_LCONTROL, false, [false, false, true]));
        assert!(!key(VK_LSHIFT, false, [false; 3]) && !key(VK_LCONTROL, false, [false; 3]) && !key(VK_A, true, [true; 3]));
        assert!(switches(VK_LWIN.0 as u32, false, [false; 3], true) && !key(VK_LWIN, false, [false; 3]));
    }

    #[test]
    fn only_the_windows_key_alone_opens_start() {
        // What happens to it: the Windows key or another one, going down or up.
        let play = |all: &[(bool, bool)], free: bool| {
            let (mut was, mut held, mut opened) = (false, false, 0);
            for (windows, down) in all {
                let (now, opens) = alone(*windows, *down, held, free, was);
                (was, opened) = (now, opened + opens as u32);
                held = if *windows { *down } else { held };
            }
            opened
        };
        let (win, up, d, d_up) = ((true, true), (true, false), (false, true), (false, false));
        assert_eq!(play(&[win, up], true), 1);
        assert_eq!(play(&[win, win, win, up, win, up], true), 2, "held, and again");
        assert_eq!(play(&[win, d, d_up, up], true), 0, "with D");
        assert_eq!(play(&[win, d, d_up, win, up], true), 0, "still held after D");
        assert_eq!(play(&[d, win, d_up, up], true), 1, "a letter that was let go late");
        assert_eq!(play(&[win, up], false), 0, "with Ctrl");
    }

    #[test]
    fn a_held_key_opens_once_and_comes_up_unseen() {
        assert_eq!(judge(A, true, true, A), Verdict::Take(None), "held");
        assert_eq!(judge(A, false, true, A), Verdict::Take(None), "let go");
        assert_eq!(judge(A, false, false, A), Verdict::Take(None), "let go after the Windows key");
        assert_eq!(judge(A, false, false, 0), Verdict::Pass);
        assert_eq!(judge(D, true, true, A), Verdict::Pass);
    }
}
