//! How the island gives when it is pulled. Pure numbers, no Windows.
//!
//! It follows the fingers and holds back more the further it goes, like a
//! rubber band. A quick flick switches sooner than a slow push. Distances are
//! in DIPs and positive for the next activity, and for up.

use std::time::{Duration, Instant};

/// How far a slow push has to go, and a very quick one.
const SLOW: f32 = 80.0;
const QUICK: f32 = 34.0;
/// Speed of a very quick one, in DIPs a second.
const FAST: f32 = 1800.0;
/// Letting go counts from here, or from any distance at this speed.
const DROP: f32 = 56.0;
const FLICK: f32 = 520.0;
/// Without news for this long the fingers have left the touchpad.
pub const QUIET: Duration = Duration::from_millis(140);
/// Way to each further step, for swipes that may run on.
const ON: f32 = 130.0;
/// A second swipe in the same direction cannot follow sooner.
const AGAIN: Duration = Duration::from_millis(220);
/// Lifting the fingers often moves back a little, which means nothing.
const BACK: f32 = 12.0;
/// Fingers rarely move straight. A gesture that began upright is one to the side
/// after all once it went this much further there, and at least this far.
const ASIDE: f32 = 1.5;
const CLEAR: f32 = 4.0;
/// Notches of a wheel closer together than this are one turn of it.
const NOTCH: Duration = Duration::from_millis(130);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Next,
    Previous,
    /// Up: close, or put away.
    Up,
}

/// What a pull looks like: shift to the side, extra width and height, and how
/// far the content has faded. Blurring all of it instead takes too long for
/// screens that show 240 pictures a second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bend {
    pub shift: f32,
    pub wide: f32,
    pub tall: f32,
    pub fade: f32,
}

/// What a finished step leaves behind until the fingers rest.
#[derive(Clone, Copy)]
struct Coast {
    way: f32,
    sideways: bool,
    /// Strength of the movement, evened out, as single readings jump about.
    now: f32,
    /// The most it was since, and the least after it had faded. A swipe
    /// speeds up, slows down and rolls out, so only a clear rise after that is
    /// a new one.
    peak: f32,
    low: Option<f32>,
    /// Movement the other way.
    back: f32,
    at: Instant,
}

#[derive(Default)]
pub struct Pull {
    by: (f32, f32),
    speed: (f32, f32),
    last: Option<Instant>,
    /// Direction this gesture settled on.
    sideways: Option<bool>,
    /// Way to the side, and all the way up and down, in this gesture.
    along: f32,
    upright: f32,
    coast: Option<Coast>,
    /// Already moved on, in a swipe that may do so more than once.
    ran: bool,
    /// Something else uses this gesture, such as a list that scrolls.
    taken: bool,
}

/// Follows closely at first, then less and less, and never passes `limit`.
fn give(by: f32, limit: f32) -> f32 {
    by.signum() * limit * (1.0 - 1.0 / (by.abs() * 0.55 / limit + 1.0))
}

impl Pull {
    /// Starts over if the last gesture is finished.
    pub fn wake(&mut self, now: Instant) {
        if self.last.is_none_or(|t| now.duration_since(t) > QUIET) {
            *self = Self::default();
        }
    }

    /// Leaves the rest of this gesture to something else, which moved up or
    /// down by `by`.
    pub fn take(&mut self, by: f32, now: Instant) {
        self.taken = true;
        self.upright += by.abs();
        self.last = Some(now);
    }

    /// True once this gesture pulls the island itself.
    pub fn busy(&self) -> bool {
        self.sideways.is_some() || self.coast.is_some()
    }

    /// True while it follows the fingers, and not after a finished step.
    pub fn pulling(&self) -> bool {
        self.sideways.is_some() && self.coast.is_none() && !self.taken
    }

    pub fn sideways(&self) -> bool {
        self.sideways == Some(true)
    }

    /// Touchpad or wheel moved. `notch` is a wheel that moves in whole steps.
    /// `free` says whether there is anywhere to go in this direction, and
    /// `many` that one swipe may move on more than once.
    pub fn scroll(&mut self, by: f32, sideways: bool, notch: bool, free: bool, many: bool, now: Instant) -> Option<Step> {
        self.wake(now);
        let since = self.last.map_or(NOTCH, |t| now.duration_since(t));
        let gap = self.last.map_or(0.016, |_| since.as_secs_f32()).clamp(0.004, 0.1);
        self.last = Some(now);
        if sideways {
            self.along += by;
        } else {
            self.upright += by.abs();
        }
        if sideways && self.upright > 0.0 && self.coast.is_none() && self.sideways != Some(true) {
            // It only began upright. Touchpads tell even of the smallest twitch.
            if self.along.abs() < CLEAR.max(self.upright * ASIDE) {
                return None;
            }
            self.taken = false;
            self.sideways = Some(true);
            self.by = (self.along - by, 0.0);
            self.speed = (0.0, 0.0);
        }
        if self.taken || *self.sideways.get_or_insert(sideways) != sideways {
            return None;
        }
        if let Some(c) = &mut self.coast {
            let mut begin = 0.0;
            c.now = c.now * 0.7 + by.abs() * 0.3;
            let size = c.now;
            let ready = if by.signum() != c.way {
                c.back += by;
                begin = c.back - by;
                c.back.abs() >= BACK.max(c.now * 0.6)
            } else if notch {
                since >= NOTCH
            } else {
                c.back = 0.0;
                c.peak = c.peak.max(size);
                let rise = c.low.is_some_and(|low| size > low * 3.0 + 6.0);
                if size < c.peak * 0.35 {
                    c.low = Some(c.low.map_or(size, |low| low.min(size)));
                }
                rise && now.duration_since(c.at) >= AGAIN
            };
            if c.sideways == sideways && !ready {
                return None;
            }
            self.coast = None;
            self.by = if sideways { (begin, 0.0) } else { (0.0, begin) };
            self.speed = (0.0, 0.0);
        }
        let (gone, speed) = if sideways { (&mut self.by.0, &mut self.speed.0) } else { (&mut self.by.1, &mut self.speed.1) };
        *gone += by;
        *speed = *speed * 0.6 + by / gap * 0.4;
        let need = (SLOW - (SLOW - QUICK) * (speed.abs() / FAST).min(1.0)).max(QUICK);
        let need = if self.ran { ON } else { need };
        let (gone, way) = (*gone, by.signum());
        if !free || gone.abs() < need || gone.signum() != way || (!sideways && gone < 0.0) {
            return None;
        }
        self.by = (0.0, 0.0);
        if many && sideways && !notch {
            self.ran = true;
        } else {
            self.coast = Some(Coast { way, sideways, now: by.abs(), peak: by.abs(), low: None, back: 0.0, at: now });
        }
        Some(match (sideways, way > 0.0) {
            (false, _) => Step::Up,
            (true, true) => Step::Next,
            (true, false) => Step::Previous,
        })
    }

    /// Held with the mouse, `by` from where it was pressed. Moves freely back
    /// and forth; nothing is decided before it is let go.
    pub fn drag(&mut self, by: (f32, f32), now: Instant) {
        if self.sideways.is_none() {
            if by.0.hypot(by.1) < 5.0 {
                return;
            }
            self.sideways = Some(by.0.abs() >= by.1.abs());
        }
        let gap = self.last.map_or(0.016, |t| now.duration_since(t).as_secs_f32()).clamp(0.004, 0.1);
        let to = if self.sideways == Some(true) { (by.0, 0.0) } else { (0.0, by.1) };
        for (speed, change) in [(&mut self.speed.0, to.0 - self.by.0), (&mut self.speed.1, to.1 - self.by.1)] {
            *speed = *speed * 0.5 + change / gap * 0.5;
        }
        self.by = to;
        self.last = Some(now);
    }

    /// Lets go. Says what the drag amounts to.
    pub fn drop(&mut self, now: Instant) -> Option<Step> {
        // Held still before letting go: no flick.
        let still = self.last.is_none_or(|t| now.duration_since(t) > Duration::from_millis(90));
        let (by, speed) = (self.by, if still { (0.0, 0.0) } else { self.speed });
        *self = Self::default();
        let done = |by: f32, speed: f32| {
            let along = speed * by.signum();
            (by.abs() >= DROP && along > -FLICK) || (by.abs() > 12.0 && along >= FLICK)
        };
        if done(by.0, speed.0) {
            return Some(if by.0 > 0.0 { Step::Next } else { Step::Previous });
        }
        (by.1 > 0.0 && done(by.1, speed.1)).then_some(Step::Up)
    }

    /// Speed to the side, for the spring that brings the island back.
    pub fn speed(&self) -> f32 {
        (-self.speed.0 * 0.3).clamp(-900.0, 900.0)
    }

    /// Look of an island `tall` DIPs high. With nowhere to go it holds back
    /// more and stays clear, so it is felt that nothing will change.
    pub fn bend(&self, tall: f32, free: bool) -> Bend {
        let (x, y) = self.by;
        let shift = -give(x, if free { 46.0 } else { 18.0 });
        let up = give(y.max(0.0), tall * 0.45);
        let down = give((-y).max(0.0), 16.0);
        let near = if free { (x.abs().max(y.max(0.0)) / SLOW).min(1.0) } else { 0.0 };
        Bend { shift, wide: shift.abs() * 0.3 - up * 0.08, tall: down - up - shift.abs() * 0.06, fade: near * 0.6 }
    }
}

/// Leans a little towards the pointer. `at` is its place on the island, from
/// -1 at the left end to 1 at the right.
pub fn lean(at: f32) -> f32 {
    give(at.clamp(-1.0, 1.0) * 6.0, 5.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds movements every 10 ms and returns the steps with their index.
    fn feed(p: &mut Pull, from: Instant, all: &[f32]) -> Vec<(usize, Step)> {
        run(p, from, all, false)
    }

    fn run(p: &mut Pull, from: Instant, all: &[f32], many: bool) -> Vec<(usize, Step)> {
        let at = |i: usize| from + Duration::from_millis(10 * i as u64);
        all.iter().enumerate().filter_map(|(i, by)| Some((i, p.scroll(*by, true, false, true, many, at(i))?))).collect()
    }

    #[test]
    fn it_holds_back_more_the_further_it_goes() {
        let at = |x| Pull { by: (x, 0.0), ..Default::default() }.bend(200.0, true);
        let (a, b, c) = (at(-20.0).shift, at(-40.0).shift, at(-4000.0).shift);
        assert!(a > 0.0 && b > a && b - a < a && c > b && c < 46.0, "{a} {b} {c}");
        assert_eq!(at(20.0).shift, -a);
        assert!(at(60.0).fade > at(20.0).fade);
        // The same pull with nowhere to go.
        let stuck = Pull { by: (-4000.0, 0.0), ..Default::default() }.bend(200.0, false);
        assert!(stuck.shift < 18.0 && stuck.fade == 0.0);
    }

    #[test]
    fn a_flick_needs_less_way_than_a_push() {
        let now = Instant::now();
        let slow = feed(&mut Pull::default(), now, &[2.0; 60]);
        let quick = feed(&mut Pull::default(), now, &[22.0; 6]);
        assert_eq!((slow[0].1, quick[0].1), (Step::Next, Step::Next));
        assert!(slow[0].0 as f32 * 2.0 > quick[0].0 as f32 * 22.0 + 20.0, "{slow:?} {quick:?}");
    }

    #[test]
    fn inertia_does_not_switch_twice() {
        let all: Vec<f32> = (0..40).map(|i| 40.0 * 0.88f32.powi(i)).collect();
        assert_eq!(feed(&mut Pull::default(), Instant::now(), &all).len(), 1);
    }

    /// Fingers speed up, slow down and lift with a twitch, then it rolls out.
    fn swipe(strength: f32) -> Vec<f32> {
        let mut all: Vec<f32> = [2.0, 5.0, 9.0, 16.0, 26.0, 38.0, 50.0, 58.0, 60.0, 52.0, 40.0].to_vec();
        all.extend([-2.0, 1.0, -3.0]);
        // Uneven, as real ones are.
        all.extend((0..60).map(|i| 34.0 * 0.93f32.powi(i) * if i % 5 == 0 { 1.5 } else { 1.0 }));
        all.into_iter().map(|v| v * strength).collect()
    }

    #[test]
    fn one_swipe_is_one_step_however_strong() {
        for strength in [0.4, 1.0, 2.0, 4.0] {
            let steps = feed(&mut Pull::default(), Instant::now(), &swipe(strength));
            assert_eq!(steps.len(), 1, "{strength} {steps:?}");
        }
        // Again while the first still rolls out, and then back.
        let mut all = swipe(1.0);
        all.extend(swipe(1.0));
        all.extend(swipe(-1.0));
        let steps: Vec<Step> = feed(&mut Pull::default(), Instant::now(), &all).into_iter().map(|s| s.1).collect();
        assert_eq!(steps, [Step::Next, Step::Next, Step::Previous]);
    }

    #[test]
    fn a_swipe_may_run_on_if_wanted() {
        let far = run(&mut Pull::default(), Instant::now(), &swipe(1.0), true).len();
        let short = run(&mut Pull::default(), Instant::now(), &[20.0; 5], true).len();
        assert!(far >= 3 && short == 1, "{far} {short}");
        // Never closes and hides in one go.
        let (mut p, now) = (Pull::default(), Instant::now());
        let ups = swipe(2.0).into_iter().enumerate();
        let ups = ups.filter_map(|(i, by)| p.scroll(by, false, false, true, true, now + Duration::from_millis(10 * i as u64)));
        assert_eq!(ups.count(), 1);
    }

    #[test]
    fn back_and_forth_works_without_a_pause() {
        let mut all = vec![30.0, 30.0, 20.0, 10.0];
        all.extend([-30.0, -30.0, -20.0, -10.0]);
        all.extend([30.0, 30.0]);
        let steps: Vec<Step> = feed(&mut Pull::default(), Instant::now(), &all).into_iter().map(|s| s.1).collect();
        assert_eq!(steps, [Step::Next, Step::Previous, Step::Next]);
    }

    #[test]
    fn every_notch_of_a_wheel_is_a_step() {
        let (mut p, now) = (Pull::default(), Instant::now());
        let mut turn = |by, ms| p.scroll(by, true, true, true, false, now + Duration::from_millis(ms));
        assert_eq!(turn(120.0, 0), Some(Step::Next));
        assert_eq!(turn(120.0, 40), None);
        assert_eq!(turn(120.0, 175), Some(Step::Next));
        assert_eq!(turn(-120.0, 310), Some(Step::Previous));
    }

    #[test]
    fn nowhere_to_go_only_stretches() {
        let (mut p, now) = (Pull::default(), Instant::now());
        assert_eq!(p.scroll(500.0, true, false, false, false, now), None);
        assert!(p.bend(37.0, false).shift < 0.0);
        // Down never closes anything, and neither does a gesture in use.
        assert_eq!(Pull::default().scroll(-500.0, false, false, true, false, now), None);
        let mut p = Pull::default();
        p.take(-9.0, now);
        assert_eq!(p.scroll(500.0, false, false, true, false, now), None);
    }

    /// Feeds pairs of (sideways, movement) every 10 ms.
    fn mixed(p: &mut Pull, all: &[(bool, f32)]) -> Vec<Step> {
        let now = Instant::now();
        let at = |i: usize| now + Duration::from_millis(10 * i as u64);
        all.iter().enumerate().filter_map(|(i, (sideways, by))| p.scroll(*by, *sideways, false, true, false, at(i))).collect()
    }

    #[test]
    fn a_twitch_up_or_down_does_not_spoil_a_swipe() {
        let aside: Vec<(bool, f32)> = swipe(1.0).into_iter().map(|by| (true, by)).collect();
        for twitch in [1.0, -1.0, 6.0, -12.0] {
            assert_eq!(mixed(&mut Pull::default(), &[&[(false, twitch)], &aside[..]].concat()), [Step::Next], "{twitch}");
            // The same over a list, which has moved by then.
            let mut p = Pull::default();
            p.take(twitch, Instant::now());
            assert_eq!(mixed(&mut p, &aside), [Step::Next], "{twitch}");
        }
        // A little of it all the way.
        let both: Vec<_> = aside.iter().flat_map(|(_, by)| [(false, by * 0.2), (true, *by)]).collect();
        assert_eq!(mixed(&mut Pull::default(), &both), [Step::Next]);
    }

    #[test]
    fn a_twitch_aside_does_not_spoil_scrolling() {
        // Up closes, though the fingers drift to the side.
        let up: Vec<_> = swipe(1.0).into_iter().flat_map(|by| [(false, by), (true, by.abs() * 0.4)]).collect();
        assert_eq!(mixed(&mut Pull::default(), &up), [Step::Up]);
        // A list goes up and down again and stays the one that moves.
        let now = Instant::now();
        let mut p = Pull::default();
        for i in 0..60 {
            let at = now + Duration::from_millis(10 * i);
            p.take(if i < 30 { 9.0 } else { -9.0 }, at);
            assert_eq!(p.scroll(3.0, true, false, true, false, at), None);
            assert!(!p.busy(), "{i}");
        }
    }

    #[test]
    fn a_drag_is_decided_when_let_go() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let mut p = Pull::default();
        p.drag((3.0, 0.0), at(0));
        assert!(!p.busy());
        // Far to one side and back again, then resting: nothing happens.
        for (i, x) in [20.0, 90.0, 60.0, 10.0].into_iter().enumerate() {
            p.drag((x, 30.0), at(20 * i as u64 + 20));
        }
        assert!(p.busy());
        assert_eq!(p.drop(at(400)), None);
        p.drag((-80.0, 0.0), at(500));
        assert_eq!(p.drop(at(700)), Some(Step::Previous));
        // A short flick up.
        p.drag((0.0, 8.0), at(800));
        p.drag((0.0, 26.0), at(810));
        assert_eq!(p.drop(at(815)), Some(Step::Up));
    }
}
