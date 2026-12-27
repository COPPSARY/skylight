//! What the keys of the keyboard mean, for text and for shortcuts.

use crate::window::X;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::ConnectionExt as _;
use xkeysym::Keysym;

const SHIFT: u16 = 1;
const LOCK: u16 = 2;
const CTRL: u16 = 4;
const ALT: u16 = 8;
const NUM: u16 = 0x10;
const WIN: u16 = 0x40;
/// The third level, such as AltGr.
const THIRD: u16 = 0x80;

#[derive(Default)]
pub struct Board {
    first: u8,
    /// Meanings kept for each key.
    each: usize,
    all: Vec<u32>,
}

impl Board {
    pub fn read(x: &X) -> Self {
        let (first, last) = (x.conn.setup().min_keycode, x.conn.setup().max_keycode);
        let read = x.conn.get_keyboard_mapping(first, last - first + 1).ok().and_then(|c| c.reply().ok());
        read.map_or(Self::default(), |r| Self { first, each: r.keysyms_per_keycode.into(), all: r.keysyms })
    }

    fn key(&self, code: u8) -> &[u32] {
        let from = usize::from(code.saturating_sub(self.first)) * self.each;
        self.all.get(from..from + self.each).unwrap_or_default()
    }

    /// The meaning of a key with these modifiers and this layout.
    fn sym(&self, code: u8, state: u16) -> Keysym {
        let key = self.key(code);
        let get = |i: usize| key.get(i).copied().unwrap_or(0);
        // Layouts lie next to each other in pairs, the third level after them.
        let layout = usize::from(state >> 13 & 3);
        let mut places = if layout == 1 { [2, 3, 6, 7] } else { [0, 1, 4, 5] };
        if get(places[0]) == 0 {
            places = [0, 1, 4, 5];
        }
        let [low, high, third, fourth] = places.map(get);
        let shift = state & SHIFT != 0;
        if (0xff80..=0xffbd).contains(&high) {
            return Keysym::new(if (state & NUM != 0) != shift { high } else { low });
        }
        if state & THIRD != 0 && third != 0 {
            return Keysym::new(if shift && fourth != 0 { fourth } else { third });
        }
        let letter = Keysym::new(low).key_char().is_some_and(char::is_lowercase);
        let upper = if letter && state & LOCK != 0 { !shift } else { shift };
        Keysym::new(if upper && high != 0 { high } else { low })
    }

    /// One key as text in the way Windows sends it, control keys included.
    pub fn text(&self, code: u8, state: u16) -> Vec<u16> {
        let sym = self.sym(code, state);
        let ctrl = state & CTRL != 0;
        match sym {
            Keysym::BackSpace => return vec![if ctrl { 127 } else { 8 }],
            Keysym::Return | Keysym::KP_Enter => return vec![13],
            Keysym::Escape => return vec![27],
            _ => {}
        }
        if ctrl {
            return match self.plain(code) {
                Some('V') => vec![22],
                Some('F') => vec![6],
                _ => vec![],
            };
        }
        let char = sym.key_char().filter(|c| !c.is_control() && state & (ALT | WIN) == 0);
        char.map_or(vec![], |c| c.encode_utf16(&mut [0; 2]).to_vec())
    }

    /// The Latin letter or digit on a key, whatever the layout.
    fn plain(&self, code: u8) -> Option<char> {
        let chars = self.key(code).iter().filter_map(|s| Keysym::new(*s).key_char());
        chars.map(|c| c.to_ascii_uppercase()).find(char::is_ascii_alphanumeric)
    }

    /// The number Windows has for a key, if it can be part of a shortcut.
    pub fn number(&self, code: u8) -> Option<u32> {
        let sym = self.sym(code, 0);
        match sym.raw() {
            0xff1b => Some(0x1b),
            0xff0d | 0xff8d => Some(0x0d),
            0xff08 => Some(0x08),
            0xffff => Some(0x2e),
            0x20 => Some(0x20),
            f @ 0xffbe..=0xffd5 => Some(f - 0xffbe + 0x70),
            _ => self.plain(code).map(u32::from),
        }
    }
}

/// Whether Ctrl, Alt, Shift and Win are held.
pub fn held(state: u16) -> [bool; 4] {
    [CTRL, ALT, SHIFT, WIN].map(|m| state & m != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_become_text() {
        // A, 1, the euro on E, KP_7, Backspace, V, F5, Khmer beside Q, Return, KP_Enter.
        let rows: [[u32; 7]; 10] = [
            [0x61, 0x41, 0, 0, 0, 0, 0],
            [0x31, 0x21, 0, 0, 0, 0, 0],
            [0x65, 0x45, 0, 0, 0x20ac, 0, 0],
            [0xff95, 0xffb7, 0, 0, 0, 0, 0],
            [0xff08, 0, 0, 0, 0, 0, 0],
            [0x76, 0x56, 0, 0, 0, 0, 0],
            [0xffc2, 0, 0, 0, 0, 0, 0],
            [0x71, 0x51, 0x100_1786, 0x100_1788, 0, 0, 0],
            [0xff0d, 0, 0, 0, 0, 0, 0],
            [0xff8d, 0, 0, 0, 0, 0, 0],
        ];
        let b = Board { first: 8, each: 7, all: rows.concat() };
        let text = |code, state| String::from_utf16(&b.text(code, state)).unwrap();
        assert_eq!((text(8, 0), text(8, SHIFT), text(8, LOCK), text(8, LOCK | SHIFT)), ("a".into(), "A".into(), "A".into(), "a".into()));
        assert_eq!((text(9, 0), text(9, LOCK), text(9, SHIFT)), ("1".into(), "1".into(), "!".into()));
        assert_eq!((text(10, THIRD), text(11, NUM), text(11, 0)), ("\u{20ac}".into(), "7".into(), String::new()));
        assert_eq!((b.text(12, 0), b.text(12, CTRL), b.text(13, CTRL), b.text(8, CTRL)), (vec![8], vec![127], vec![22], vec![]));
        assert_eq!((text(15, 1 << 13), text(15, 1 << 13 | SHIFT)), ("\u{1786}".into(), "\u{1788}".into()));
        assert_eq!(
            (b.number(8), b.number(14), b.number(12), b.number(15), b.number(16), b.number(17)),
            (Some(0x41), Some(0x74), Some(8), Some(0x51), Some(0x0d), Some(0x0d)),
        );
    }
}
