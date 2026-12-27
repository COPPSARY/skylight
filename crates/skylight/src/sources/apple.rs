//! What AirPods and Beats tell about their batteries. Two ways lead there: an
//! open radio message that everyone nearby can hear, in steps of 10%, and
//! Apple's own channel to a connected pair, which is exact.

use super::bluetooth::{Battery, Level};

/// Apple's number as a maker.
pub const MAKER: u16 = 0x004C;
/// Two pairs that are closer to each other than this, in dB, cannot be told apart.
const ALIKE: i16 = 14;
/// Weaker than this is in another room.
const FAR: i16 = -82;

/// The open message, without the maker's number: whose model it is, and its levels.
pub fn heard(data: &[u8]) -> Option<(u16, Battery)> {
    // Kind of message, length, and 1 for a pair that belongs to someone.
    if data.len() < 9 || data[0] != 0x07 || data[1] != 0x19 || data[2] != 0x01 {
        return None;
    }
    let model = u16::from_le_bytes([data[3], data[4]]);
    let level = |tens: u8, bit: u8| (tens <= 10).then_some(Level { percent: tens * 10, charging: data[7] & bit != 0 });
    // The one that sends comes first, and the left one says so.
    let (sends, other) = (level(data[6] & 0x0f, 0x10), level(data[6] >> 4, 0x20));
    let (left, right) = if data[5] & 0x20 != 0 { (sends, other) } else { (other, sends) };
    let case = level(data[7] & 0x0f, 0x40);
    let battery = if over_ear(model) {
        Battery { whole: sends.or(other), ..Battery::default() }
    } else {
        Battery { left, right, case, whole: None }
    };
    battery.any().then_some((model, battery))
}

/// AirPods Max, which have one battery.
pub fn over_ear(model: u16) -> bool {
    matches!(model, 0x200A | 0x201F | 0x202D | 0x2006 | 0x2009 | 0x200C | 0x2017 | 0x2025)
}

/// Everything heard from pairs of one model. The message does not say whose
/// they are, so only the closest counts.
#[derive(Default)]
pub struct Nearby(Vec<(u64, i16, Battery)>);

impl Nearby {
    pub fn hear(&mut self, from: u64, strength: i16, battery: Battery) {
        if strength < FAR {
            return;
        }
        match self.0.iter_mut().find(|h| h.0 == from) {
            Some(h) => {
                // The case only speaks now and then.
                let case = battery.case.or(h.2.case);
                *h = (from, h.1.max(strength), Battery { case, ..battery });
            }
            None => self.0.push((from, strength, battery)),
        }
    }

    /// The levels, unless they could be those of someone else.
    pub fn closest(&self) -> Option<Battery> {
        let best = self.0.iter().max_by_key(|h| h.1)?;
        let mut battery = best.2;
        for other in self.0.iter().filter(|h| h.0 != best.0 && best.1 - h.1 < ALIKE) {
            // Both earbuds may speak, and then say the same.
            if !same(battery, other.2) {
                return None;
            }
            battery.case = battery.case.or(other.2.case);
            battery.left = battery.left.or(other.2.left);
            battery.right = battery.right.or(other.2.right);
        }
        Some(battery)
    }
}

/// Whether both can come from one pair. One step apart is the same.
fn same(a: Battery, b: Battery) -> bool {
    [(a.left, b.left), (a.right, b.right), (a.case, b.case), (a.whole, b.whole)].into_iter().all(|pair| match pair {
        (Some(a), Some(b)) => a.percent.abs_diff(b.percent) <= 10,
        _ => true,
    })
}

/// What has to be said first on Apple's own channel, and the wish to be told.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const HELLO: [&[u8]; 2] = [
    &[0, 0, 4, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    &[4, 0, 4, 0, 0x0f, 0, 0xff, 0xff, 0xff, 0xff],
];

/// A message on that channel, if it is about batteries.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn told(data: &[u8]) -> Option<Battery> {
    let rest = data.strip_prefix(&[4, 0, 4, 0, 4, 0])?;
    let (count, rest) = rest.split_first()?;
    let mut battery = Battery::default();
    for one in rest.chunks_exact(5).take(*count as usize) {
        // 4 is one that is not there now.
        let level = (one[2] <= 100 && matches!(one[3], 1 | 2)).then_some(Level { percent: one[2], charging: one[3] == 1 });
        match one[0] {
            1 => battery.whole = level,
            2 => battery.right = level,
            4 => battery.left = level,
            8 => battery.case = level,
            _ => {}
        }
    }
    battery.any().then_some(battery)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(status: u8, levels: u8, case: u8) -> Vec<u8> {
        let mut m = vec![0x07, 0x19, 0x01, 0x24, 0x20, status, levels, case, 0x31, 0x00, 0x00];
        m.resize(27, 0xAA);
        m
    }

    fn level(percent: u8) -> Option<Level> {
        Some(Level { percent, charging: false })
    }

    #[test]
    fn left_and_right_follow_the_one_that_sends() {
        let (model, b) = heard(&message(0x20, 0x59, 0x07)).unwrap();
        assert_eq!((model, b.left, b.right, b.case), (0x2024, level(90), level(50), level(70)));
        let (_, b) = heard(&message(0x00, 0x59, 0x07)).unwrap();
        assert_eq!((b.left, b.right), (level(50), level(90)));
    }

    #[test]
    fn charging_goes_with_its_own_side_and_unknown_is_not_guessed() {
        let (_, b) = heard(&message(0x20, 0xF9, 0x1F)).unwrap();
        assert_eq!((b.left, b.right, b.case), (Some(Level { percent: 90, charging: true }), None, None));
        let (_, b) = heard(&message(0x00, 0x88, 0x65)).unwrap();
        assert_eq!((b.left.unwrap().charging, b.right.unwrap().charging, b.case.unwrap().charging), (true, false, true));
        assert!(heard(&message(0x20, 0xFF, 0x0F)).is_none());
    }

    #[test]
    fn other_and_broken_messages_are_left_alone() {
        assert!(heard(&[]).is_none());
        assert!(heard(&message(0x20, 0x59, 0x07)[..8]).is_none());
        assert!(heard(&[0x10, 0x05, 0x01, 0x18, 0, 0, 0, 0, 0, 0]).is_none());
        // A pair that is being paired has another order.
        let mut m = message(0x20, 0x59, 0x07);
        m[2] = 0;
        assert!(heard(&m).is_none());
    }

    #[test]
    fn those_of_a_neighbour_are_never_shown() {
        let of = |status, levels, case| heard(&message(status, levels, case)).unwrap().1;
        let mut n = Nearby::default();
        n.hear(1, -50, of(0x20, 0x59, 0x07));
        n.hear(2, -80, of(0x20, 0x11, 0x01));
        assert_eq!(n.closest().unwrap().left, level(90));
        // Just as close, and with other levels.
        n.hear(3, -55, of(0x20, 0x11, 0x01));
        assert_eq!(n.closest(), None);
        n = Nearby::default();
        n.hear(4, -95, of(0x20, 0x59, 0x07));
        assert_eq!(n.closest(), None);
    }

    #[test]
    fn both_earbuds_of_a_pair_may_speak() {
        let of = |status, levels, case| heard(&message(status, levels, case)).unwrap().1;
        let mut n = Nearby::default();
        n.hear(1, -50, of(0x20, 0x59, 0x0F));
        n.hear(2, -52, of(0x00, 0x95, 0x07));
        let b = n.closest().unwrap();
        assert_eq!((b.left, b.right, b.case), (level(90), level(50), level(70)));
    }

    #[test]
    fn the_exact_channel_tells_each_part() {
        let m = [4, 0, 4, 0, 4, 0, 3, 2, 1, 0x64, 2, 1, 4, 1, 0x63, 1, 1, 8, 1, 0x11, 2, 1];
        let b = told(&m).unwrap();
        assert_eq!((b.right, b.left, b.case), (level(100), Some(Level { percent: 99, charging: true }), level(17)));
        // The case is away.
        let m = [4, 0, 4, 0, 4, 0, 2, 2, 1, 50, 2, 1, 8, 1, 0, 4, 1];
        assert_eq!((told(&m).unwrap().right, told(&m).unwrap().case), (level(50), None));
        assert!(told(&m[..9]).is_none());
        assert!(told(&[4, 0, 4, 0, 6, 0, 1, 1]).is_none());
    }
}
