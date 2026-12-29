//! Scrolling that follows the hand. Each turn of the wheel only moves the place where it
//! ends, and what moves already keeps its speed. So many turns are one movement.

use crate::motion::Ui;
use std::time::Instant;
use windows::core::Result;
use windows::UI::Composition::ContainerVisual;

/// How quickly it follows: a whole turn of the wheel or a key, and the many small steps
/// of a touchpad, which are smooth already.
const WHEEL: f32 = 22.0;
const FINGER: f32 = 60.0;
/// Over after so many times its pull, when less than a pixel is left.
const OVER: f32 = 8.0;

/// A movement that slows down towards its end and never swings past it. All in DIPs and
/// seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Path {
    from: f32,
    speed: f32,
    to: f32,
    pull: f32,
}

impl Path {
    /// Goes on from a place with the speed there.
    fn new(from: f32, speed: f32, to: f32, pull: f32) -> Self {
        // Faster than this it would shoot past the end.
        let most = pull * (to - from);
        let speed = if speed * most > 0.0 && speed.abs() > most.abs() { most } else { speed };
        Self { from, speed, to, pull }
    }

    fn long(&self) -> f32 {
        if self.pull > 0.0 { OVER / self.pull } else { 0.0 }
    }

    /// Where it is after a time, and how fast.
    fn at(&self, time: f32) -> (f32, f32) {
        if time >= self.long() {
            return (self.to, 0.0);
        }
        let far = self.from - self.to;
        let more = self.speed + self.pull * far;
        let left = (-self.pull * time).exp();
        (self.to + (far + more * time) * left, (self.speed - self.pull * more * time) * left)
    }
}

#[derive(Default)]
pub struct Scroll {
    path: Path,
    began: Option<Instant>,
}

impl Scroll {
    /// Where it is going, or rests.
    pub fn to(&self) -> f32 {
        self.path.to
    }

    fn state(&self) -> (f32, f32) {
        self.began.map_or((self.path.to, 0.0), |b| self.path.at(b.elapsed().as_secs_f32()))
    }

    /// Where it is seen right now.
    pub fn now(&self) -> f32 {
        self.state().0
    }

    /// The milliseconds until it rests.
    pub fn left(&self) -> u32 {
        let left = self.began.map_or(0.0, |b| self.path.long() - b.elapsed().as_secs_f32());
        (left.max(0.0) * 1000.0).ceil() as u32
    }

    /// Goes to a place no further than `most`. True if that is another one than before.
    pub fn go(&mut self, ui: &Ui, on: &ContainerVisual, to: f32, most: f32, finger: bool) -> Result<bool> {
        let to = to.clamp(0.0, most.max(0.0));
        if to == self.path.to {
            return Ok(false);
        }
        let (from, speed) = self.state();
        let place = |v: f32| -ui.px(v);
        if !ui.motion {
            self.path = Path { to, ..Default::default() };
            self.began = None;
            ui.ease(on, "Offset.Y", place(to).round(), 1)?;
            return Ok(true);
        }
        self.path = Path::new(from, speed, to, if finger { FINGER } else { WHEEL });
        self.began = Some(Instant::now());
        // The very same path for the compositor, so that what is clicked is what is seen.
        let (path, long) = (self.path, self.path.long());
        let steps = if finger { 12 } else { 28 };
        let all: Vec<(f32, f32)> = (0..=steps).map(|i| {
            let part = i as f32 / steps as f32;
            (part, if i == steps { place(to).round() } else { place(path.at(part * long).0) })
        }).collect();
        ui.trace(on, "Offset.Y", &all, (long * 1000.0) as u64)?;
        Ok(true)
    }
}

/// Whether a turn of the wheel comes from a finger on a touchpad, by its size.
pub fn finger(by: f32) -> bool {
    by.fract() != 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_gets_there_without_swinging_past() {
        for (from, to, pull) in [(0.0, 66.0, WHEEL), (400.0, 0.0, WHEEL), (10.0, 14.0, FINGER)] {
            let p = Path::new(from, 0.0, to, pull);
            assert!((p.at(0.0).0 - from).abs() < 0.001);
            let mut last = from;
            for i in 1..=100 {
                let now = p.at(p.long() * i as f32 / 100.0).0;
                assert!((now - last) * (to - from) >= 0.0 && (to - now) * (to - from) >= -0.001);
                last = now;
            }
            assert_eq!(last, to);
            let nearly = p.at(p.long() * 0.999).0;
            assert!((nearly - to).abs() < 0.004 * (to - from).abs() + 0.001, "no jump at its end: {nearly}");
        }
    }

    #[test]
    fn another_turn_keeps_the_place_and_the_speed() {
        let first = Path::new(0.0, 0.0, 66.0, WHEEL);
        for part in [0.1, 0.3, 0.6] {
            let (place, speed) = first.at(first.long() * part);
            let next = Path::new(place, speed, 132.0, WHEEL);
            let (a, b) = next.at(0.0);
            assert!((a - place).abs() < 0.001 && (b - speed).abs() < 0.01 && speed > 0.0);
        }
        // The speed that it says is the one it has.
        let (a, b) = (first.at(0.050).0, first.at(0.051).0);
        assert!(((b - a) / 0.001 - first.at(0.0505).1).abs() < 5.0);
    }

    #[test]
    fn it_stays_between_the_ends() {
        // Fast from the wheel, then the other way, or to an end that is near.
        let (place, speed) = Path::new(0.0, 0.0, 600.0, FINGER).at(0.02);
        for to in [0.0, 600.0, place + 5.0] {
            let p = Path::new(place, speed, to, WHEEL);
            for i in 0..200 {
                let now = p.at(i as f32 * 0.002).0;
                assert!((-0.01..=600.01).contains(&now), "{to}: {now}");
                assert!(to <= place || now <= to + 0.01);
            }
        }
    }

    #[test]
    fn a_touchpad_is_told_from_a_wheel() {
        assert!(finger(0.25) && finger(-1.5) && !finger(1.0) && !finger(-3.0));
    }
}
