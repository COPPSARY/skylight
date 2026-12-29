//! Where everything in the dock is at rest. Lengths are in pixels.
//!
//! The size of the icons is one number, `S`, that everything else follows. So the
//! compositor can stretch the whole dock by itself, and what is worked out here is
//! where it comes to rest. Each rule is here twice, once for each of them.

use crate::stretch::{MOST, RUBBER};
use crate::wave::Wave;

/// Air between icons, for icons of 44.
const GAP: f32 = 10.0 / 44.0;
const PAD: f32 = 8.0;
const LINE: f32 = 15.0;
/// Between the glass and the edge of the screen.
pub const EDGE: f32 = 6.0;
const ABOVE: f32 = 4.0;
const BELOW: f32 = 8.0;
/// Air to the end of the screen, and to the status items.
const SIDE: f32 = 10.0;
/// How large icons get under the pointer at most, and the names above them.
const GROWN: f32 = 2.2;
const NAMES: f32 = 76.0;
/// How far the pointer reaches, from icon to icon.
const REACH: f32 = 2.5;
/// The status items: air above and below, and between what heights they are.
const ROOM: f32 = 8.0;
const TALL: (f32, f32) = (28.0, crate::capsule::TALL);

/// What there is to fill.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub scale: f32,
    /// How large icons get under the pointer, where 1 is the size at rest.
    pub most: f32,
    /// The screen, and what the status items need at its right end.
    pub wide: f32,
    pub taken: f32,
    /// More air at both ends, in DIPs.
    pub air: f32,
    /// How far it is moved aside, so that something stays under the pointer.
    pub shift: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub scale: f32,
    /// Side of an icon at rest, and from one to the next.
    pub icon: f32,
    pub pitch: f32,
    pub left: f32,
    pub right: f32,
    /// From the top of the strip that everything is drawn on.
    pub top: f32,
    pub high: f32,
    pub strip: f32,
    /// Middle and width of each.
    pub at: Vec<(f32, f32)>,
    /// The same middle from the left end: so many times the pitch, and so much more.
    pub of: Vec<(f32, f32)>,
    /// And the whole width.
    pub whole: (f32, f32),
    /// Where the status items start.
    pub to: f32,
    pub wave: Wave,
}

fn pads(scale: f32) -> f32 {
    ((ABOVE + BELOW) * scale).round()
}

/// The lower end of the glass on the strip, which is where it stands.
pub fn low(scale: f32) -> f32 {
    strip(scale) - (EDGE * scale).round()
}

/// High enough for any size, so that nothing has to change while it stretches.
fn strip(scale: f32) -> f32 {
    ((EDGE + NAMES + (MOST + RUBBER) * GROWN + ABOVE + BELOW) * scale).round()
}

pub fn gap(icon: f32) -> f32 {
    icon * GAP
}

/// How high the glass is around icons of `icon` pixels.
pub fn high(icon: f32, scale: f32) -> f32 {
    icon + pads(scale)
}

impl Layout {
    /// `lines` says of each thing whether it is only a line. `size` is how large
    /// icons are meant to be in DIPs.
    pub fn new(lines: &[bool], size: f32, room: Room) -> Self {
        let scale = room.scale;
        let (from, to) = ((SIDE * scale).round(), room.wide - room.taken - (SIDE * scale).round());
        let line = (LINE * scale).round();
        let pad = ((PAD + room.air) * scale).round();
        let count = lines.iter().filter(|l| !**l).count() as f32;
        let fixed = (lines.len() as f32 - count) * line + pad * 2.0;
        let mut size = size;
        loop {
            let icon = (size * scale).round();
            let pitch = icon + gap(icon).round();
            // Where a finger grows little, the neighbours have no use for it.
            let wave = Wave { most: room.most, reach: pitch * REACH };
            let (whole, spill) = (count * pitch + fixed, wave.spill());
            // Smaller icons rather than ones that cannot be reached.
            if whole + spill * 2.0 > to - from && size > 20.0 {
                size -= 1.0;
                continue;
            }
            let end = to - spill - whole;
            let left = (((room.wide - whole) / 2.0).min(end) + room.shift).min(end).max(from + spill).round();
            let (mut n, mut x) = (0.0, pad);
            let of: Vec<_> = lines.iter().map(|l| {
                let step = if *l { (0.0, line) } else { (1.0, 0.0) };
                (n, x) = (n + step.0, x + step.1);
                (n - step.0 / 2.0, x - step.1 / 2.0)
            }).collect();
            let at = of.iter().zip(lines).map(|((n, x), l)| (left + n * pitch + x, if *l { line } else { pitch })).collect();
            let (high, strip) = (high(icon, scale), strip(scale));
            return Self {
                scale, icon, pitch, left, right: left + whole, top: low(scale) - high, high, strip, at, of, whole: (count, fixed), to, wave,
            };
        }
    }

    /// The largest size that there is room for, in DIPs.
    pub fn most(lines: &[bool], room: Room) -> f32 {
        (Self::new(lines, MOST, room).icon / room.scale).round()
    }

    pub fn icon_top(&self) -> f32 {
        self.top + (ABOVE * self.scale).round()
    }

    pub fn foot(&self) -> f32 {
        low(self.scale) - (6.4 * self.scale).round()
    }

    /// The status items: from the top of the strip, and how high.
    pub fn side(&self) -> (f32, f32) {
        let s = self.scale;
        let tall = (self.high - ROOM * s).clamp(TALL.0 * s, TALL.1 * s).round();
        ((low(s) - (self.high + tall) / 2.0).round(), tall)
    }

    /// What is at `x`. The ends belong to the first and the last.
    pub fn hit(&self, x: f32) -> Option<usize> {
        if x < self.left || x > self.right {
            return None;
        }
        self.at.iter().position(|(at, w)| x < at + w / 2.0).or(self.at.len().checked_sub(1))
    }

    /// Where the same place of the same thing is in another layout of them.
    pub fn same(&self, x: f32, other: &Self) -> Option<f32> {
        let i = self.hit(x)?;
        let ((at, wide), (to, w)) = (self.at[i], *other.at.get(i)?);
        Some(to + (x - at) / wide * w)
    }

    /// Top of what is seen at `u`, with the pointer at `p`.
    pub fn crest(&self, u: f32, p: f32) -> f32 {
        (self.icon_top() + self.icon * (1.0 - self.wave.size(u, p))).min(self.top)
    }
}

/// The same for the compositor. `z` is a set with `S`, the gap `G`, the number of
/// icons `N` and all other width `F`, where the status items start `T`, the `Shift`,
/// how large icons get `Most`, and the screen `Wide`.
pub mod text {
    use super::*;

    pub const PITCH: &str = "(z.S + z.G)";
    /// Middle of a thing. `o` is its own set, and `r` has the left end.
    pub const MIDDLE: &str = "(r.L + o.A * (z.S + z.G) + o.B)";

    fn whole() -> String {
        format!("(z.N * {PITCH} + z.F)")
    }

    pub fn reach() -> String {
        format!("({PITCH} * {REACH})")
    }

    pub fn left(scale: f32) -> String {
        let spill = format!("((z.Most - 1) / 2 * {})", reach());
        let end = format!("(z.T - {spill} - {})", whole());
        format!("Round(Max(Min(Min((z.Wide - {}) / 2, {end}) + z.Shift, {end}), {} + {spill}))", whole(), (SIDE * scale).round())
    }

    /// Needs the left end as `r.L`.
    pub fn right() -> String {
        format!("(r.L + {})", whole())
    }

    pub fn high(scale: f32) -> String {
        format!("(z.S + {})", pads(scale))
    }

    pub fn top(scale: f32) -> String {
        format!("({} - z.S)", low(scale) - pads(scale))
    }

    /// Where icons stand.
    pub fn ground(scale: f32) -> f32 {
        low(scale) - (BELOW * scale).round()
    }

    pub fn side_high(scale: f32) -> String {
        format!("Clamp(z.S + {}, {}, {})", pads(scale) - ROOM * scale, TALL.0 * scale, TALL.1 * scale)
    }

    /// The middle of the status items.
    pub fn side_middle(scale: f32) -> String {
        format!("({} - z.S / 2)", low(scale) - pads(scale) / 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Room = Room { scale: 1.5, most: 1.5, wide: 2560.0, taken: 400.0, air: 0.0, shift: 0.0 };

    #[test]
    fn it_is_in_the_middle_and_makes_way_for_the_status_items() {
        let few = Layout::new(&[false; 8], 44.0, R);
        assert!(((few.left + few.right) / 2.0 - 1280.0).abs() <= 1.0);
        assert_eq!(few.icon, 66.0);
        let many = Layout::new(&[false; 24], 44.0, R);
        assert!(many.right + many.wave.spill() <= 2560.0 - 400.0);
        assert!(many.left - many.wave.spill() >= 0.0);
        let lots = Layout::new(&[false; 45], 44.0, R);
        assert!(lots.icon < 66.0 && lots.right + lots.wave.spill() <= 2160.0 && lots.left > 0.0);
        // Air for the corners is at both ends.
        let airy = Layout::new(&[false; 8], 44.0, Room { air: 6.0, ..R });
        assert_eq!((airy.right - airy.left) - (few.right - few.left), 18.0);
        assert_eq!(airy.at[0].0 - airy.left - (few.at[0].0 - few.left), 9.0);
        // More than can ever fit still ends.
        Layout::new(&[false; 500], 44.0, R);
    }

    /// As high as the taskbar that it takes the place of.
    #[test]
    fn it_is_no_higher_than_the_taskbar() {
        let c = crate::config::Config::default();
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for size in [24.0, c.size, 56.0, 72.0] {
                let l = Layout::new(&[false; 8], size, Room { scale, most: c.grow / 100.0, ..R });
                assert!((l.high - (size + 12.0) * scale).abs() <= 1.0, "{} at {scale}", l.high);
                assert!([l.left, l.right, l.top, l.high, l.icon].iter().all(|v| v.fract() == 0.0), "whole pixels at {scale}");
                let (y, high) = l.side();
                assert!(y >= l.top && y + high <= l.top + l.high && y.fract() + high.fract() == 0.0);
                assert!(((y + high / 2.0) - (l.top + l.high / 2.0)).abs() <= 0.5, "in the middle");
                assert_eq!(l.top + l.high, low(scale), "stands still while it stretches");
                assert!(l.icon_top() - l.icon * 1.2 > 76.0 * scale - 1.0, "room for the names");
            }
        }
        assert_eq!(Layout::new(&[false; 8], c.size, R).high, 72.0);
    }

    #[test]
    fn every_place_belongs_to_something() {
        let one = Room { scale: 1.0, taken: 0.0, wide: 1920.0, ..R };
        let l = Layout::new(&[false, false, true, false], 44.0, one);
        for x in l.left as i32..=l.right as i32 {
            let i = l.hit(x as f32).unwrap();
            let (at, w) = l.at[i];
            assert!((x as f32 - at).abs() <= w / 2.0 + PAD + 1.0);
        }
        assert_eq!((l.hit(l.left - 1.0), l.hit(l.right + 1.0)), (None, None));
        assert_eq!(l.hit(l.at[2].0), Some(2));
        assert_eq!(Layout::new(&[], 44.0, one).hit(960.0), None);
    }

    /// What is pointed at stays there while the dock swells around it.
    #[test]
    fn the_same_thing_stays_under_the_pointer() {
        let lines = [false, false, true, false, false, false, true, false];
        let slim = Layout::new(&lines, 24.0, R);
        for x in (slim.left as i32 + 14..slim.right as i32 - 14).step_by(3) {
            let x = x as f32;
            let to = slim.same(x, &Layout::new(&lines, 36.0, R)).unwrap();
            let full = Layout::new(&lines, 36.0, Room { shift: x - to, ..R });
            assert_eq!(full.hit(x), slim.hit(x));
            assert!((slim.same(x, &full).unwrap() - x).abs() <= 1.0);
        }
        // Not off the screen, or into the status items.
        for shift in [-9000.0, 9000.0] {
            let l = Layout::new(&lines, 36.0, Room { shift, ..R });
            assert!(l.left >= 0.0 && l.right <= 2160.0);
        }
    }

    #[test]
    fn it_grows_only_as_far_as_there_is_room() {
        assert_eq!(Layout::most(&[false; 8], R), MOST);
        let tight = Layout::most(&[false; 24], R);
        assert!((28.0..MOST).contains(&tight));
        assert_eq!(Layout::new(&[false; 24], tight, R).icon, (tight * 1.5).round());
    }
}
