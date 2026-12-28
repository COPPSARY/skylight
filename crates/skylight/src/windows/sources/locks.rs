//! Windows knows which are on. A hook would see every key, so there is none.

use super::Lit;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub fn read() -> Lit {
    // The lowest bit is whether it is on, the highest whether it is held.
    [VK_CAPITAL, VK_NUMLOCK, VK_SCROLL].map(|k| unsafe { GetKeyState(k.0 as i32) } & 1 != 0)
}
