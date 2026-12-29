//! Lists that are longer than their card. The compositor moves them, a notch of
//! the wheel goes on from the speed they have, and a thin bar shows where one is.

use super::shelf::Area;
use super::touch::run1;
use crate::ui::{ms, Layer, Ui};
use std::cell::Cell;
use std::time::Instant;
use windows::core::{Interface, Result};
use windows::UI::Composition::*;

/// Time of the spring. It comes to rest in about a third of a second.
const PERIOD: f32 = 0.062;
/// A wheel moves at least this far at once. A finger on a touchpad moves less,
/// and what it moves stays right below it.
pub const NOTCH: f32 = 24.0;
/// The bar that shows where one is.
pub const BAR: f32 = 3.0;
pub const SHORTEST: f32 = 22.0;
/// How long the bar is seen after the last move, in milliseconds.
pub const SEEN: u64 = 1100;

/// Something on its way to a place, which it never goes past.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    from: f32,
    pub speed: f32,
    pub to: f32,
    since: Instant,
}

impl Glide {
    pub fn new(at: f32) -> Self {
        Self { from: at, speed: 0.0, to: at, since: Instant::now() }
    }

    /// Where it is after `t` seconds, and how fast.
    fn after(&self, t: f32) -> (f32, f32) {
        let w = 1.0 / PERIOD;
        let a = self.from - self.to;
        let b = self.speed + w * a;
        let fall = (-w * t).exp();
        let x = fall * (a + b * t);
        (self.to + x, fall * b - w * x)
    }

    pub fn at(&self, now: Instant) -> (f32, f32) {
        self.after(now.saturating_duration_since(self.since).as_secs_f32())
    }

    /// Goes there from where it is, with the speed it has.
    pub fn go(&mut self, to: f32, now: Instant) {
        let (from, speed) = self.at(now);
        // Any faster, and it would go too far.
        let most = (to - from) / PERIOD;
        let speed = if most >= 0.0 { speed.min(most) } else { speed.max(most) };
        *self = Self { from, speed, to, since: now };
    }

    pub fn rests(&self, now: Instant) -> bool {
        (self.at(now).0 - self.to).abs() < 0.5
    }
}

pub struct Roll {
    /// Stays where it is, and shows only what is within it.
    window: ContainerVisual,
    outline: CompositionRoundedRectangleGeometry,
    /// Moves in it. What is on the list goes here, the first at the top.
    pub sheet: ContainerVisual,
    bar: Layer,
    glide: Cell<Glide>,
    /// Where on the card it is seen, how high all of it is, and how far above
    /// it things may still be seen.
    area: Area,
    long: f32,
    loose: f32,
    /// Length that the bar was drawn at.
    drawn: f32,
}

impl Roll {
    /// Lies on top of all else that is in `put` so far.
    pub fn new(ui: &Ui, put: &VisualCollection) -> Result<Self> {
        let (window, sheet) = (ui.c.CreateContainerVisual()?, ui.c.CreateContainerVisual()?);
        let outline = ui.c.CreateRoundedRectangleGeometry()?;
        window.SetClip(&ui.c.CreateGeometricClipWithGeometry(&outline)?)?;
        window.Children()?.InsertAtTop(&sheet)?;
        put.InsertAtTop(&window)?;
        let bar = ui.layer((BAR, 1.0), |_| Ok(()))?;
        put.InsertAtTop(&bar.visual)?;
        bar.look(ui, 0.0, 0.0, 1.0, 1)?;
        Ok(Self { window, outline, sheet, bar, glide: Cell::new(Glide::new(0.0)), area: (0.0, 0.0, 0.0, 0.0), long: 0.0, loose: 0.0, drawn: 0.0 })
    }

    /// Where it is on the card, and how high all that is on it is. `loose` is
    /// room above it that is not cut off, for what falls into its place.
    pub fn lay(&mut self, ui: &Ui, area: Area, long: f32, loose: f32) -> Result<()> {
        if (self.area, self.long, self.loose) == (area, long, loose) {
            return Ok(());
        }
        let moved = (self.area, self.loose) != (area, loose);
        (self.area, self.long, self.loose) = (area, long, loose);
        if moved {
            self.window.SetOffset(ui.v3((area.0, area.1 - loose)))?;
            self.outline.SetSize(ui.v2((area.2, area.3 + loose)))?;
            put(ui, &self.bar.visual.cast()?, "Offset.X", area.0 + area.2 - 8.0)?;
        }
        let to = self.glide.get().to;
        if moved || to > self.deep() { self.jump(ui, to.min(self.deep())) } else { Ok(()) }
    }

    /// The bar is painted again, as the ink changed.
    pub fn repaint(&mut self) {
        self.drawn = 0.0;
    }

    /// How far it can be scrolled.
    pub fn deep(&self) -> f32 {
        (self.long - self.area.3).max(0.0)
    }

    /// How far down it is right now, and where it will come to rest.
    pub fn now(&self) -> f32 {
        self.glide.get().at(Instant::now()).0
    }

    pub fn goal(&self) -> f32 {
        self.glide.get().to
    }

    pub fn moves(&self) -> bool {
        !self.glide.get().rests(Instant::now())
    }

    /// From where to where on the list something is seen until it rests.
    pub fn span(&self) -> (f32, f32) {
        let (now, goal) = (self.now(), self.goal());
        (now.min(goal), now.max(goal) + self.area.3)
    }

    /// Is there at once.
    pub fn jump(&self, ui: &Ui, to: f32) -> Result<()> {
        self.glide.set(Glide::new(to));
        put(ui, &self.sheet.cast()?, "Offset.Y", self.loose - to)?;
        put(ui, &self.bar.visual.cast()?, "Offset.Y", self.bar_at(to))
    }

    /// Scrolls by so much. False when it is at that end already.
    pub fn wheel(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        let mut glide = self.glide.get();
        let to = (glide.to + by).clamp(0.0, self.deep());
        if to == glide.to {
            return Ok(false);
        }
        self.show_bar(ui)?;
        let now = Instant::now();
        if !ui.motion || by.abs() < NOTCH && glide.rests(now) {
            self.jump(ui, to)?;
            return Ok(true);
        }
        glide.go(to, now);
        self.glide.set(glide);
        run(ui, &self.sheet.cast()?, self.loose - to, -glide.speed)?;
        let part = self.bar_at(1.0) - self.bar_at(0.0);
        run(ui, &self.bar.visual.cast()?, self.bar_at(to), glide.speed * part)?;
        Ok(true)
    }

    /// Height of the bar.
    fn bar_long(&self) -> f32 {
        ((self.area.3 - 12.0) * self.area.3 / self.long.max(1.0)).max(SHORTEST)
    }

    /// Where the bar is on the card when the list is scrolled this far.
    fn bar_at(&self, at: f32) -> f32 {
        self.area.1 + 6.0 + (self.area.3 - 12.0 - self.bar_long()) * at / self.deep().max(1.0)
    }

    fn show_bar(&mut self, ui: &Ui) -> Result<()> {
        let long = self.bar_long();
        if long != self.drawn {
            self.drawn = long;
            self.bar.resize(ui, (BAR, long))?;
            self.bar.redraw(ui, |c| { c.pill((0.0, 0.0, BAR, long), &c.white(0.35)?); Ok(()) })?;
        }
        run1(ui, &self.bar.visual.cast()?, "Opacity", &[(0.0, 1.0), (0.7, 1.0), (1.0, 0.0)], SEEN)
    }
}

/// Windows ignores a place that is just set while a spring still runs.
pub fn put(ui: &Ui, on: &Visual, what: &str, to: f32) -> Result<()> {
    let a = ui.c.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(1.0, to * ui.scale)?;
    a.SetDuration(ms(1))?;
    on.StartAnimation(&what.into(), &a)
}

/// Up or down to `y`, with a speed to start from. As `Glide` counts it.
pub fn run(ui: &Ui, on: &Visual, y: f32, speed: f32) -> Result<()> {
    let s = ui.c.CreateSpringScalarAnimation()?;
    s.SetPeriod(ms((PERIOD * 1000.0) as u64))?;
    s.SetDampingRatio(1.0)?;
    s.SetInitialVelocity(speed * ui.scale)?;
    s.SetFinalValue(&windows::Foundation::IReference::from(y * ui.scale))?;
    on.StartAnimation(&"Offset.Y".into(), &s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn it_arrives_and_never_goes_too_far() {
        let mut g = Glide::new(0.0);
        g.go(92.0, g.since);
        let mut last = 0.0;
        for i in 1..=60 {
            let (at, speed) = g.after(i as f32 * 0.01);
            assert!(at >= last && at <= 92.0 && speed >= -0.01, "{i}: {at} {speed}");
            last = at;
        }
        assert!((last - 92.0).abs() < 0.1, "{last}");
        // Fast, and then only a little further: it still stops there.
        let mut g = Glide { from: 0.0, speed: 9000.0, to: 0.0, since: Instant::now() };
        g.go(10.0, g.since);
        assert!((0..100).all(|i| g.after(i as f32 * 0.005).0 <= 10.001));
    }

    #[test]
    fn a_second_notch_goes_on_from_the_speed_of_the_first() {
        let start = Instant::now();
        let mut g = Glide::new(0.0);
        g.go(92.0, start);
        let later = start + Duration::from_millis(60);
        let (at, speed) = g.at(later);
        g.go(184.0, later);
        let (then, now) = g.at(later);
        assert!((at - then).abs() < 0.01 && (speed - now).abs() < 0.5, "{at} {then} {speed} {now}");
        assert!(g.at(later + Duration::from_millis(20)).1 > speed, "it gets faster, not slower");
        // The other way it turns without a jump.
        g.go(0.0, later);
        assert!((g.at(later).0 - at).abs() < 0.01 && g.at(later + Duration::from_secs(1)).0.abs() < 0.1);
    }
}
