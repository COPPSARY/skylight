//! A Mac has only Caps Lock. Asking for it needs no permission.

use super::Lit;
use skylight_mac::cf::CGEventSourceFlagsState;

/// kCGEventSourceStateHIDSystemState and kCGEventFlagMaskAlphaShift.
const KEYBOARD: i32 = 1;
const CAPS: u64 = 1 << 16;

pub fn read() -> Lit {
    [unsafe { CGEventSourceFlagsState(KEYBOARD) } & CAPS != 0, false, false]
}
