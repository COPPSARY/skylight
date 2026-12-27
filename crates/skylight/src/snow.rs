//! Snow inside the island, behind what is written on it, as in a snow globe.
//! It lies in a pile until the island opens, moves to another card or is
//! pulled. That throws it up, and it swirls, falls and piles up again. More
//! keeps falling while the island is open, and the pile grows up to a limit.
//!
//! The way of every flake is worked out once for each shake and left to the
//! compositor. In a closed island nothing moves, so nothing has to be drawn.

use crate::ui::{ms, Canvas, Ui};
use crate::views::SONG_WIDTH;
use std::f32::consts::{FRAC_PI_3, PI, TAU};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::*;

/// Flakes that lie in the pile until it is shaken.
const FLAKES: usize = 84;
/// Room for each of those that keep falling, in square DIPs, and the most of them.
const ROOM: f32 = 3400.0;
const MOST: usize = 44;
/// Sides of the drawn flakes, which are shown at this size or smaller.
const DOT: f32 = 6.0;
const STAR: f32 = 13.0;
/// Room beside the island for a spring that overshoots, and for the pile to slide.
const SPARE: f32 = 24.0;
/// As wide as the widest card.
const WIDE: f32 = SONG_WIDTH + SPARE * 2.0;
/// Height of the drawn pile.
const DEEP: f32 = 14.0;
/// How much lower it lies in a closed island, whose text is further down.
const SUNK: f32 = 6.0;
/// And while all of the snow is in the air.
const BARE: f32 = 8.0;
/// What keeps falling adds this much in so many seconds. Then the pile has
/// reached its limit, which is its drawn height.
const GROWS: f32 = 4.5;
const FULL: f32 = 40.0;
const WHITE: (f32, f32, f32) = (0.95, 0.97, 1.0);
/// The pile: middle, radius and height of its hills. It is highest in the
/// middle, as the lowest text is at the sides.
const LAYER: f32 = 2.0;
const HILLS: [(f32, f32, f32); 13] = [
    (10.0, 110.0, 8.0), (72.0, 130.0, 6.5),
    (134.0, 90.0, 9.0), (198.0, 140.0, 6.0), (260.0, 110.0, 7.5), (318.0, 170.0, 10.0), (382.0, 200.0, 12.0),
    (446.0, 150.0, 9.5), (504.0, 100.0, 7.5), (560.0, 150.0, 6.0), (616.0, 90.0, 9.5),
    (678.0, 130.0, 6.5), (738.0, 110.0, 8.0),
];
/// Looks along the way of a flake, closer together at the start, where it is
/// quick.
const LOOKS: usize = 40;
/// Seconds between two steps of the reckoning, and the longest it may take.
const STEP: f32 = 1.0 / 60.0;
const LONGEST: f32 = 22.0;
/// From here on the compositor on Linux takes it for a slow movement.
const SHORTEST: f32 = 9.0;
/// Shakes closer together than this are one.
const AGAIN: Duration = Duration::from_millis(180);

/// Small random numbers. The same start gives the same snow.
struct Dice(u32);

impl Dice {
    /// From 0 to 1.
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }

    fn within(&mut self, from: f32, to: f32) -> f32 {
        from + self.roll() * (to - from)
    }
}

/// Height of the pile this far from the middle.
fn pile(x: f32) -> f32 {
    let x = x + WIDE / 2.0;
    HILLS.iter().fold(LAYER, |most, (at, r, high)| {
        let off = x - at;
        if off.abs() < *r { most.max((r * r - off * off).sqrt() - r + high) } else { most }
    })
}

/// A flake: what it looks like, and where it is, from the top middle.
#[derive(Clone, Copy, Debug)]
struct Flake {
    star: bool,
    side: f32,
    alpha: f32,
    /// How fast it sinks through still air, in DIPs a second.
    sinks: f32,
    /// Its middle.
    at: (f32, f32),
    speed: (f32, f32),
    lies: bool,
}

/// What shakes it: to which side, from -1 to 1, and how hard, up to 1.
#[derive(Clone, Copy)]
struct Shake {
    push: f32,
    force: f32,
}

/// The way of all flakes after a shake.
struct Flight {
    /// Seconds, and when each look is, from 0 to 1.
    time: f32,
    looks: Vec<f32>,
    /// One way for each flake.
    ways: Vec<Vec<(f32, f32)>>,
    /// How much lower the pile is at each look, as not all has landed.
    low: Vec<f32>,
}

fn fresh(many: usize, dice: &mut Dice) -> Vec<Flake> {
    (0..many).map(|i| {
        let star = i % 7 == 3;
        // Near ones are larger and faster.
        let near = dice.roll();
        Flake {
            star,
            side: if star { STAR * (0.72 + near * 0.28) } else { 2.4 + near * (DOT - 2.4) },
            alpha: if star { 0.75 } else { 0.5 + near * 0.45 },
            sinks: if star { 24.0 + near * 8.0 } else { 26.0 + near * 26.0 },
            at: (0.0, 0.0), speed: (0.0, 0.0), lies: true,
        }
    }).collect()
}

/// Lays all flakes on the pile of an island of this size.
fn lay(flakes: &mut [Flake], (w, h): (f32, f32), sunk: f32, dice: &mut Dice) {
    let many = flakes.len() as f32;
    for (i, f) in flakes.iter_mut().enumerate() {
        let x = ((i as f32 + dice.roll()) / many - 0.5) * w;
        f.at = (x, h - (pile(x) - sunk).max(0.0) + dice.within(-0.5, 2.5));
        (f.speed, f.lies) = ((0.0, 0.0), true);
    }
}

/// Reckons where the flakes go, and leaves them where they end up.
fn fly(flakes: &mut [Flake], (w, h): (f32, f32), shake: Shake, was: f32, dice: &mut Dice) -> Flight {
    let half = (w / 2.0 - 2.0).max(1.0);
    for f in flakes.iter_mut() {
        // The air stops them soon, so this decides how high they get.
        let up = h * if f.lies { dice.within(0.5, 2.6) } else { dice.within(0.0, 0.9) };
        f.speed.0 += (shake.push * dice.within(120.0, 620.0) + dice.within(-170.0, 170.0)) * shake.force;
        f.speed.1 -= up * shake.force;
        f.lies = false;
    }
    let turn = if shake.push == 0.0 { if dice.roll() < 0.5 { -1.0 } else { 1.0 } } else { shake.push.signum() };
    let phase: Vec<f32> = flakes.iter().map(|_| dice.within(0.0, TAU)).collect();
    let mut all: Vec<Vec<(f32, f32)>> = flakes.iter().map(|f| vec![f.at]).collect();
    let mut landed = vec![was];
    let (mut t, mut down) = (0.0f32, 0usize);
    while (t < SHORTEST || down < flakes.len()) && t < LONGEST {
        t += STEP;
        let part = down as f32 / flakes.len() as f32;
        let low = was + (BARE * (1.0 - part) + GROWS * (1.0 - t / FULL) - was) * (t / 0.3).min(1.0);
        // Two swirls side by side, which die down.
        let swirl = 95.0 * shake.force * (-t / 2.4).exp();
        for (i, f) in flakes.iter_mut().enumerate() {
            if !f.lies {
                let (sx, sy) = (f.at.0 / w.max(1.0) * TAU, (f.at.1 / h.max(1.0)).clamp(0.0, 1.0) * PI);
                let breeze = 7.0 * (t * 1.7 + phase[i]).sin();
                let air = (turn * swirl * sx.cos() * sy.cos() + breeze, turn * swirl * sx.sin() * sy.sin() + f.sinks);
                f.speed.0 += (air.0 - f.speed.0) * STEP / 0.42;
                f.speed.1 += (air.1 - f.speed.1) * STEP / 0.42;
                f.at.0 += f.speed.0 * STEP;
                f.at.1 += f.speed.1 * STEP;
                if f.at.0.abs() > half {
                    f.at.0 = half.copysign(f.at.0);
                    f.speed.0 *= -0.45;
                }
                if f.at.1 < 2.0 {
                    (f.at.1, f.speed.1) = (2.0, f.speed.1.abs() * 0.3);
                }
                let ground = h - (pile(f.at.0) - low).max(0.5);
                if f.at.1 >= ground {
                    f.at.1 = ground;
                    // Not while it is still being thrown up.
                    if f.speed.1 >= 0.0 && t > 0.25 {
                        (f.lies, f.speed) = (true, (0.0, 0.0));
                        down += 1;
                    }
                }
            }
            all[i].push(f.at);
        }
        landed.push(low);
    }
    let last = landed.len() - 1;
    let looks: Vec<f32> = (0..=LOOKS).map(|i| (i as f32 / LOOKS as f32).powf(1.7)).collect();
    let steps: Vec<usize> = looks.iter().map(|l| (l * last as f32).round() as usize).collect();
    let pick = |way: &Vec<(f32, f32)>| steps.iter().map(|s| way[*s]).collect();
    Flight { time: t, ways: all.iter().map(pick).collect(), low: steps.iter().map(|s| landed[*s]).collect(), looks }
}

impl Flight {
    /// How much lower than its limit the pile is after `t` seconds.
    fn low(&self, t: f32) -> f32 {
        if t >= self.time {
            return GROWS * (1.0 - t / FULL).max(0.0);
        }
        let next = self.looks.iter().position(|l| *l >= t / self.time).unwrap_or(LOOKS).max(1);
        let on = (t / self.time - self.looks[next - 1]) / (self.looks[next] - self.looks[next - 1]);
        self.low[next - 1] + (self.low[next] - self.low[next - 1]) * on
    }

    /// Where each flake is after `t` seconds, and how fast.
    fn after(&self, t: f32) -> Vec<((f32, f32), (f32, f32))> {
        let part = (t / self.time).clamp(0.0, 1.0);
        let next = self.looks.iter().position(|l| *l >= part).unwrap_or(LOOKS).max(1);
        let (from, to) = (self.looks[next - 1], self.looks[next]);
        let (on, long) = ((part - from) / (to - from), (to - from) * self.time);
        self.ways.iter().map(|way| {
            let (a, b) = (way[next - 1], way[next]);
            let by = (b.0 - a.0, b.1 - a.1);
            ((a.0 + by.0 * on, a.1 + by.1 * on), if t < self.time { (by.0 / long, by.1 / long) } else { (0.0, 0.0) })
        }).collect()
    }
}

/// A flake that falls again and again. A shake moves the box it is in, which
/// comes back by itself.
struct Falling {
    hold: ContainerVisual,
    from: (f32, f32),
    speed: (f32, f32),
}

/// Seconds until the box is back, and how soon the air stops it.
const BACK: f32 = 9.5;
const STOPS: f32 = 0.42;

impl Falling {
    /// How far the shake has moved it after `t` seconds.
    fn off(&self, t: f32) -> (f32, f32) {
        if t >= BACK {
            return (0.0, 0.0);
        }
        let (went, left) = (STOPS * (1.0 - (-t / STOPS).exp()), (-(t / 2.8).powi(2)).exp());
        ((self.from.0 + self.speed.0 * went) * left, (self.from.1 + self.speed.1 * went) * left)
    }
}

/// When a falling flake is how high: from its place down into the pile, and
/// from the top back to its place, so it repeats without a jump that shows.
fn way(f: &Flake, h: f32) -> [(f32, f32); 4] {
    let out = (h - f.at.1) / (h + f.side);
    [(0.0, f.at.1), (out, h), (out + 0.0005, -f.side), (1.0, f.at.1)]
}

/// Flakes that keep falling in an island of this size, spread out evenly.
fn falling((w, h): (f32, f32), dice: &mut Dice) -> Vec<Flake> {
    let mut all = fresh(((w * h / ROOM).ceil() as usize).min(MOST), dice);
    for (i, f) in all.iter_mut().enumerate() {
        let part = |step: f32| (0.5 + i as f32 * step).fract();
        f.at = ((part(0.754_877_7) - 0.5) * w, part(0.569_840_3) * h * 0.98);
    }
    all
}

pub struct Snow {
    pub root: ContainerVisual,
    /// Has to be kept at the bottom, in the middle.
    pub floor: ContainerVisual,
    /// Hangs from the top middle of the island.
    pub sky: ContainerVisual,
    ground: SpriteVisual,
    /// Holds what keeps falling, and when that was last shaken.
    air: ContainerVisual,
    falling: Vec<Falling>,
    tossed: Instant,
    dot: CompositionSurfaceBrush,
    star: CompositionSurfaceBrush,
    sprites: Vec<SpriteVisual>,
    flakes: Vec<Flake>,
    /// The shake it still falls from.
    flight: Option<(Flight, Instant)>,
    size: (f32, f32),
    open: bool,
    /// The last shake was to a side.
    pushed: bool,
    dice: Dice,
}

impl Snow {
    pub fn new(ui: &Ui) -> Result<Self> {
        let c = &ui.c;
        let brush = |size: (f32, f32), draw: &dyn Fn(&Canvas) -> Result<()>| -> Result<CompositionSurfaceBrush> {
            let brush = c.CreateSurfaceBrush()?;
            brush.SetSurface(&ui.gpu.surface(size, ui.scale, |dc| draw(&Canvas { dc, text: &ui.text }))?)?;
            Ok(brush)
        };
        let dot = brush((DOT, DOT), &|c| {
            c.disc((DOT / 2.0, DOT / 2.0), DOT / 2.0 - 0.5, &c.color(WHITE, 1.0)?);
            Ok(())
        })?;
        let star = brush((STAR, STAR), &|c| {
            let ink = c.color(WHITE, 1.0)?;
            let (m, arm) = (STAR / 2.0, STAR / 2.0 - 0.7);
            for i in 0..6 {
                let (sin, cos) = (i as f32 * FRAC_PI_3).sin_cos();
                // Along the arm, and to its side.
                let at = |a: f32, b: f32| (m + sin * a + cos * b, m - cos * a + sin * b);
                c.line((m, m), at(arm, 0.0), 0.9, &ink)?;
                for side in [-1.0, 1.0] {
                    c.line(at(arm * 0.5, 0.0), at(arm * 0.82, side * arm * 0.3), 0.8, &ink)?;
                }
            }
            Ok(())
        })?;
        let hills = brush((WIDE, DEEP), &|c| {
            let ink = c.color(WHITE, 1.0)?;
            c.card((0.0, DEEP - LAYER, WIDE, LAYER), 0.0, &ink);
            for (x, radius, high) in HILLS {
                c.disc((x, DEEP + radius - high), radius, &ink);
            }
            Ok(())
        })?;
        let (root, sky, floor) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        let ground = c.CreateSpriteVisual()?;
        ground.SetSize(ui.v2((WIDE, DEEP)))?;
        ground.SetBrush(&hills)?;
        ground.SetOpacity(0.94)?;
        floor.Children()?.InsertAtTop(&ground)?;
        let air = c.CreateContainerVisual()?;
        sky.Children()?.InsertAtTop(&air)?;
        root.Children()?.InsertAtTop(&sky)?;
        root.Children()?.InsertAtTop(&floor)?;
        let mut dice = Dice(0x5eed_f1a5);
        let flakes = fresh(FLAKES, &mut dice);
        let mut sprites = Vec::with_capacity(FLAKES);
        for f in &flakes {
            let v = c.CreateSpriteVisual()?;
            v.SetSize(ui.v2((f.side, f.side)))?;
            v.SetBrush(if f.star { &star } else { &dot })?;
            v.SetOpacity(f.alpha)?;
            sky.Children()?.InsertAtTop(&v)?;
            sprites.push(v);
        }
        Ok(Self {
            root, floor, sky, ground, air, falling: vec![], tossed: Instant::now(), dot, star, sprites, flakes, flight: None, size: (0.0, 0.0), open: false, pushed: false, dice,
        })
    }

    /// The island takes on this size. Opening it shakes the snow, and closing
    /// it lets it all lie down.
    pub fn fit(&mut self, ui: &Ui, size: (f32, f32), open: bool) -> Result<()> {
        if (size, open) == (self.size, self.open) {
            return Ok(());
        }
        let low = self.catch();
        let (old, opened) = (self.size, open && !self.open);
        (self.size, self.open) = (size, open);
        self.snow(ui)?;
        if !open || !ui.motion || old.1 <= 0.0 {
            return self.rest(ui);
        }
        // What lies stays on the ground, and the rest is spread out again.
        for f in &mut self.flakes {
            f.at.0 *= size.0 / old.0.max(1.0);
            f.at.1 = if f.lies { size.1 } else { f.at.1 * size.1 / old.1 };
        }
        self.toss(ui, Shake { push: 0.0, force: if opened { 1.0 } else { 0.45 } }, low)
    }

    /// Shakes an open island: to which side, from -1 to 1, and how hard, up to 1.
    pub fn shake(&mut self, ui: &Ui, push: f32, force: f32) -> Result<()> {
        let soon = self.flight.as_ref().is_some_and(|(_, at)| at.elapsed() < AGAIN);
        // One that only follows from another does not count again.
        if !self.open || !ui.motion || (soon && (push == 0.0 || self.pushed)) {
            return Ok(());
        }
        let low = self.catch();
        self.toss(ui, Shake { push: push.clamp(-1.0, 1.0), force: force.clamp(0.0, 1.0) }, low)
    }

    /// Lets it snow all the time, if the island is open.
    fn snow(&mut self, ui: &Ui) -> Result<()> {
        let c = &ui.c;
        let put = self.air.Children()?;
        put.RemoveAll()?;
        self.falling.clear();
        if !self.open {
            return Ok(());
        }
        for f in falling(self.size, &mut self.dice) {
            let (hold, v) = (c.CreateContainerVisual()?, c.CreateSpriteVisual()?);
            v.SetSize(ui.v2((f.side, f.side)))?;
            v.SetBrush(if f.star { &self.star } else { &self.dot })?;
            v.SetOpacity(f.alpha)?;
            let x = f.at.0 - f.side / 2.0;
            v.SetOffset(ui.v3((x, f.at.1)))?;
            hold.Children()?.InsertAtTop(&v)?;
            put.InsertAtTop(&hold)?;
            self.falling.push(Falling { hold, from: (0.0, 0.0), speed: (0.0, 0.0) });
            if !ui.motion {
                continue;
            }
            let steady = c.CreateLinearEasingFunction()?;
            let a = c.CreateScalarKeyFrameAnimation()?;
            for (at, y) in way(&f, self.size.1) {
                a.InsertKeyFrameWithEasingFunction(at, y * ui.scale, &steady)?;
            }
            a.SetDuration(ms(((self.size.1 + f.side) / f.sinks * 1000.0) as u64))?;
            a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            v.StartAnimation(&"Offset.Y".into(), &a)?;
            let b = c.CreateScalarKeyFrameAnimation()?;
            let swing = self.dice.within(3.0, 8.0);
            for (at, by) in [(0.0, 0.0), (0.25, swing), (0.75, -swing), (1.0, 0.0)] {
                b.InsertKeyFrame(at, (x + by) * ui.scale)?;
            }
            b.SetDuration(ms(self.dice.within(3200.0, 5800.0) as u64))?;
            b.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            v.StartAnimation(&"Offset.X".into(), &b)?;
        }
        // Hides that these are new.
        self.air.SetOpacity(0.0)?;
        ui.ease(&self.air, "Opacity", 1.0, 600)
    }

    /// Takes the flakes from where they are now, and says how much lower than
    /// its limit the pile is.
    fn catch(&mut self) -> f32 {
        let Some((flight, start)) = self.flight.take() else { return 0.0 };
        let t = start.elapsed().as_secs_f32();
        for (f, (at, speed)) in self.flakes.iter_mut().zip(flight.after(t)) {
            (f.at, f.speed) = (at, speed);
            // Still in the pile, or in it again.
            f.lies = at.1 >= self.size.1 - DEEP;
        }
        flight.low(t)
    }

    fn rest(&mut self, ui: &Ui) -> Result<()> {
        let sunk = if self.open { 0.0 } else { SUNK };
        lay(&mut self.flakes, self.size, sunk, &mut self.dice);
        for (f, v) in self.flakes.iter().zip(&self.sprites) {
            v.StopAnimation(&"Offset".into())?;
            v.SetOffset(corner(ui, f, f.at))?;
        }
        self.ground.StopAnimation(&"Offset".into())?;
        self.ground.SetOffset(ui.v3((-WIDE / 2.0, sunk - DEEP)))?;
        // Hides that they did not fall there.
        self.sky.SetOpacity(0.0)?;
        ui.ease(&self.sky, "Opacity", 1.0, 420)
    }

    fn toss(&mut self, ui: &Ui, shake: Shake, low: f32) -> Result<()> {
        self.pushed = shake.push != 0.0;
        let flight = fly(&mut self.flakes, self.size, shake, low, &mut self.dice);
        let steady = ui.c.CreateLinearEasingFunction()?;
        let run = |on: &Visual, time: f32, way: &mut dyn Iterator<Item = (f32, Vector3)>| -> Result<()> {
            let a = ui.c.CreateVector3KeyFrameAnimation()?;
            for (at, to) in way {
                a.InsertKeyFrameWithEasingFunction(at, to, &steady)?;
            }
            a.SetDuration(ms((time * 1000.0) as u64))?;
            on.StartAnimation(&"Offset".into(), &a)
        };
        for ((f, v), way) in self.flakes.iter().zip(&self.sprites).zip(&flight.ways) {
            run(&v.cast()?, flight.time, &mut flight.looks.iter().zip(way).map(|(l, at)| (*l, corner(ui, f, *at))))?;
        }
        // The pile slides to and fro, and grows as they land. After that only
        // what keeps falling adds to it, up to the limit.
        run(&self.ground.cast()?, FULL, &mut flight.looks.iter().zip(&flight.low).map(|(l, low)| {
            let t = l * flight.time;
            let slide = shake.push * shake.force * 16.0 * (-t * 2.2).exp() * (t * 8.0).sin();
            (t / FULL, ui.v3((slide - WIDE / 2.0, low - DEEP)))
        }).chain([(1.0, ui.v3((-WIDE / 2.0, -DEEP)))]))?;
        let since = self.tossed.elapsed().as_secs_f32();
        for f in &mut self.falling {
            f.from = f.off(since);
            let side = shake.push * self.dice.within(120.0, 460.0) + self.dice.within(-170.0, 170.0);
            f.speed = (side * shake.force, -self.size.1 * self.dice.within(0.0, 1.3) * shake.force);
            run(&f.hold.cast()?, BACK, &mut flight.looks.iter().map(|l| (*l, {
                let off = f.off(l * BACK);
                ui.v3(off)
            })))?;
        }
        self.tossed = Instant::now();
        self.sky.StopAnimation(&"Opacity".into())?;
        self.sky.SetOpacity(1.0)?;
        self.flight = Some((flight, Instant::now()));
        Ok(())
    }
}

/// Its upper left corner, when its middle is here.
fn corner(ui: &Ui, f: &Flake, at: (f32, f32)) -> Vector3 {
    ui.v3((at.0 - f.side / 2.0, at.1 - f.side / 2.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(f32, f32); 4] = [(460.0, 250.0), (460.0, 480.0), (300.0, 120.0), (SONG_WIDTH, 308.0)];

    #[test]
    fn a_shake_throws_it_up_and_all_of_it_lands() {
        for size in SIZES {
            for push in [-1.0, 0.0, 1.0] {
                let mut dice = Dice(7);
                let mut flakes = fresh(FLAKES, &mut dice);
                lay(&mut flakes, size, 0.0, &mut dice);
                let flight = fly(&mut flakes, size, Shake { push, force: 1.0 }, 0.0, &mut dice);
                assert!(flakes.iter().all(|f| f.lies) && (SHORTEST..LONGEST).contains(&flight.time), "{size:?} {push} {}", flight.time);
                let top = flight.ways.iter().flatten().map(|at| at.1).fold(size.1, f32::min);
                assert!(top < size.1 * 0.25, "{size:?} {push}: {top}");
                // None leaves the island.
                assert!(flight.ways.iter().flatten().all(|at| at.0.abs() <= size.0 / 2.0 && (0.0..=size.1 + 3.0).contains(&at.1)));
                // The pile is back in the end.
                assert!(flight.low[LOOKS] < GROWS && flight.low.iter().any(|l| *l > BARE));
                // It grows up to its limit and no further.
                assert!(flight.time < FULL && flight.low(FULL) == 0.0 && flight.low(FULL * 9.0) == 0.0);
                assert!((flight.low(flight.time - 0.01) - flight.low(flight.time)).abs() < 0.4);
                assert!(flight.looks.windows(2).all(|l| l[0] < l[1]) && flight.looks[LOOKS] == 1.0);
            }
        }
    }

    #[test]
    fn it_keeps_falling_without_a_jump() {
        for size in SIZES {
            let all = falling(size, &mut Dice(7));
            assert!((4..=MOST).contains(&all.len()));
            for f in all {
                let way = way(&f, size.1);
                assert!(way.windows(2).all(|w| w[0].0 < w[1].0) && way[0].1 == way[3].1, "{way:?}");
                // Where it jumps, nobody sees it.
                assert!(way[1].1 >= size.1 && way[2].1 <= -f.side && f.at.0.abs() <= size.0 / 2.0);
            }
        }
    }

    #[test]
    fn a_push_moves_it_that_way() {
        let middle = |push| {
            let mut dice = Dice(7);
            let mut flakes = fresh(FLAKES, &mut dice);
            lay(&mut flakes, SIZES[0], 0.0, &mut dice);
            let flight = fly(&mut flakes, SIZES[0], Shake { push, force: 1.0 }, 0.0, &mut dice);
            flight.after(0.5).iter().map(|(at, _)| at.0).sum::<f32>() / FLAKES as f32
        };
        assert!(middle(1.0) > 40.0 && middle(-1.0) < -40.0, "{} {}", middle(1.0), middle(-1.0));
    }

    #[test]
    fn the_pile_stays_below_the_text() {
        // Labels are at the sides of an open island, up to a quarter of it.
        for x in (0..=SONG_WIDTH as i32 / 2).map(|x| x as f32) {
            let high = pile(x).max(pile(-x));
            assert!(high < DEEP && high >= LAYER && (x < 125.0 || high < 10.0), "{x}: {high}");
        }
        assert!((0..=120).all(|x| pile(x as f32).max(pile(-x as f32)) - SUNK <= 8.0));
    }
}
