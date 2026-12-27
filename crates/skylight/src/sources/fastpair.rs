//! Many earbuds tell their levels the way Google's Fast Pair wants it: on a
//! channel of their own, as soon as someone connects to it.

use super::bluetooth::{Battery, Level};

/// The name of that channel.
pub const CHANNEL: u128 = 0xdf21fe2c_2515_4fdb_8886_f12c4d67927c;

/// The levels in what came from the channel so far.
pub fn told(mut data: &[u8]) -> Option<Battery> {
    // Group, code, and the length of what follows.
    while let [group, code, a, b, rest @ ..] = data {
        let body = rest.get(..u16::from_be_bytes([*a, *b]) as usize)?;
        data = &rest[body.len()..];
        let (3, 3, [left, right, case, ..]) = (*group, *code, body) else { continue };
        let level = |v: u8| (v & 0x7f <= 100).then_some(Level { percent: v & 0x7f, charging: v & 0x80 != 0 });
        let battery = Battery { left: level(*left), right: level(*right), case: level(*case), whole: None };
        return battery.any().then_some(battery);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_are_found_behind_other_messages() {
        let level = |percent, charging| Some(Level { percent, charging });
        let b = told(&[3, 1, 0, 3, 1, 2, 3, 3, 3, 0, 3, 0x57, 0xC1, 0x7F]).unwrap();
        assert_eq!((b.left, b.right, b.case), (level(87, false), level(65, true), None));
    }

    #[test]
    fn half_a_message_and_nothing_known_are_no_levels() {
        assert!(told(&[]).is_none());
        assert!(told(&[3, 3, 0, 3, 0x57]).is_none());
        assert!(told(&[3, 3, 0, 3, 0x7F, 0xFF, 0x7F]).is_none());
        assert!(told(&[3, 3, 0xFF, 0xFF, 1, 2, 3]).is_none());
        assert!(told(&[3, 3, 0, 1, 0x57]).is_none());
    }
}
