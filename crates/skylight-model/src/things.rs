//! What each device looks like and how it moves. Sizes are such that a picture
//! shows 1.15 up and down from the middle, and about 1.6 to each side.

use super::maths::*;
use super::mesh::Mesh;
use super::{Ink, Model, Part, Pose};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Buds {
    Stem,
    Round,
    Hook,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    Buds(Buds),
    Headphones,
    Headset,
    Speaker,
    Gamepad,
    Keyboard,
    Mouse,
    Phone,
    Watch,
    /// Everything else: the sign of Bluetooth.
    Coin,
}

impl Thing {
    pub const ALL: [Self; 12] = [
        Self::Buds(Buds::Stem), Self::Buds(Buds::Round), Self::Buds(Buds::Hook), Self::Headphones, Self::Headset, Self::Speaker,
        Self::Gamepad, Self::Keyboard, Self::Mouse, Self::Phone, Self::Watch, Self::Coin,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    White,
    Black,
    Silver,
    Blue,
    Pink,
}

impl Tone {
    pub const ALL: [Self; 5] = [Self::White, Self::Black, Self::Silver, Self::Blue, Self::Pink];

    fn color(self) -> V {
        match self {
            Self::White => [0.86, 0.87, 0.89],
            Self::Black => [0.045, 0.047, 0.055],
            Self::Silver => [0.42, 0.44, 0.47],
            Self::Blue => [0.05, 0.16, 0.42],
            Self::Pink => [0.80, 0.42, 0.47],
        }
    }

    fn body(self) -> Ink {
        Ink { color: self.color(), gloss: 0.75, glow: 0.0 }
    }

    /// Softer parts, such as tips and pads.
    fn soft(self) -> Ink {
        let color = if self == Self::White { [0.62, 0.63, 0.66] } else { times(self.color(), 0.55) };
        Ink { color, gloss: 0.12, glow: 0.0 }
    }
}

const DARK: Ink = Ink { color: [0.012, 0.012, 0.015], gloss: 0.25, glow: 0.0 };
const METAL: Ink = Ink { color: [0.34, 0.35, 0.38], gloss: 1.0, glow: 0.0 };
const GREEN: V = [0.05, 0.72, 0.16];
const BLUE: V = [0.06, 0.32, 1.0];

fn light(color: V, glow: f32) -> Ink {
    Ink { color, gloss: 0.1, glow }
}

/// From one look to another.
fn blend(a: Ink, b: Ink, part: f32) -> Ink {
    let to = |a: f32, b: f32| a + (b - a) * part;
    Ink { color: mix(a.color, b.color, part), gloss: to(a.gloss, b.gloss), glow: to(a.glow, b.glow) }
}

fn part(mesh: Mesh, ink: impl Fn(V, f32) -> Ink + Send + 'static, poses: &[fn(f32) -> Pose]) -> Part {
    Part { mesh, ink: Box::new(ink), poses: poses.to_vec() }
}

fn at(at: V, turn: V, size: f32) -> Pose {
    Pose { at, turn, size }
}

/// Comes in from above and stands still with a small bounce.
fn drop_in(t: f32, y: f32, turn: V, size: f32) -> Pose {
    at([0.0, y + 2.4 * (1.0 - bounce(0.0, t + 0.06)), 0.0], turn, size)
}

impl Thing {
    pub fn model(self, tone: Tone) -> Model {
        let (parts, long) = match self {
            Self::Buds(kind) => (buds(kind, tone), 2.1),
            Self::Headphones => (headphones(tone, false), 1.7),
            Self::Headset => (headphones(tone, true), 1.9),
            Self::Speaker => (speaker(tone), 1.7),
            Self::Gamepad => (gamepad(tone), 1.9),
            Self::Keyboard => (keyboard(tone), 1.8),
            Self::Mouse => (mouse(tone), 1.7),
            Self::Phone => (phone(tone), 1.6),
            Self::Watch => (watch(tone), 1.8),
            Self::Coin => (coin(), 1.7),
        };
        Model { parts, long }
    }
}

// Earbuds -------------------------------------------------------------------

/// The case comes in, stays while they rise, and sinks away.
fn case_moves(t: f32) -> Pose {
    let gone = soft(1.3, 1.85, t);
    let mut p = drop_in(t, -0.25, [16.0, 0.0, 0.0], 1.0 - 0.25 * gone);
    p.at[1] -= 2.1 * gone * gone + 0.22 * quick(0.5, 0.95, t);
    p
}

fn rise(t: f32, side: f32) -> Pose {
    let from = if side < 0.0 { 0.55 } else { 0.67 };
    let (up, wide) = (quick(from, from + 0.6, t), soft(1.2, 1.85, t));
    let spin = 360.0 * soft(from + 0.1, from + 1.25, t);
    at(
        [side * (0.27 + 0.17 * up + 0.24 * wide), -0.42 + 0.74 * up - 0.27 * wide, 0.05 + 0.25 * up],
        [4.0 * up, side * (-spin - 24.0 * wide), side * -7.0 * wide],
        if t < from - 0.1 { 0.0 } else { 0.58 + 0.27 * up + 0.42 * wide },
    )
}

fn stay(_: f32) -> Pose {
    Pose::HOME
}

fn buds(kind: Buds, tone: Tone) -> Vec<Part> {
    // A tall case for the ones with a stem, a flat one for the others.
    let (half, seam, round): (V, f32, f32) = match kind {
        Buds::Stem => ([0.66, 0.54, 0.27], 0.2, 0.26),
        Buds::Round => ([0.80, 0.42, 0.40], 0.06, 0.34),
        Buds::Hook => ([0.88, 0.50, 0.42], 0.08, 0.36),
    };
    let shell = move |p: V| block(p, half, round);
    let hollow = move |p: V| block(p, sub(half, [0.085; 3]), round - 0.07);
    let body = Mesh::new(half, 0.056, move |p| carve(carve(shell(p), hollow(p), 0.02), seam - p[1], 0.03).max(p[1] - seam));
    let lid = Mesh::new(half, 0.056, move |p| carve(shell(p), hollow(p), 0.02).max(seam + 0.012 - p[1]));
    let ink = tone.body();
    let inside = move |p: V, t: f32| {
        // Light comes out of it when it opens.
        let deep = -hollow(p) > -0.012 && shell(p) < -0.03;
        if deep { blend(ink, light([0.55, 0.75, 1.0], 1.5), 0.75 * soft(0.3, 0.6, t)) } else { ink }
    };
    let mut parts = vec![
        part(body, move |p, t| {
            let lamp = long([p[0], p[1] - seam + 0.28, 0.0]);
            if lamp < 0.035 && p[2] > 0.0 { light(GREEN, 1.3 * soft(0.2, 0.35, t)) } else { inside(p, t) }
        }, &[case_moves]),
        part(lid, inside, match kind {
            Buds::Stem => &[case_moves, |t| hinge(t, 0.2, -0.27)],
            Buds::Round => &[case_moves, |t| hinge(t, 0.06, -0.40)],
            Buds::Hook => &[case_moves, |t| hinge(t, 0.08, -0.42)],
        }),
    ];
    for side in [-1.0f32, 1.0] {
        let mesh = Mesh::new([0.42, 0.62, 0.45], 0.05, move |p| bud(kind, [p[0] * side, p[1], p[2]]));
        parts.push(part(mesh, move |p, _| bud_ink(kind, tone, [p[0] * side, p[1], p[2]]), if side < 0.0 {
            &[|t| rise(t, -1.0), stay]
        } else {
            &[|t| rise(t, 1.0), stay]
        }));
    }
    parts
}

/// The lid turns around its edge at the back.
fn hinge(t: f32, y: f32, z: f32) -> Pose {
    let turn = [-112.0 * bounce(0.33, t).clamp(0.0, 1.1), 0.0, 0.0];
    let edge = [0.0, y, z];
    at(sub(edge, turned(edge, turn)), turn, 1.0)
}

/// The right one, which looks to the front and has its tip to the left.
fn bud(kind: Buds, p: V) -> f32 {
    match kind {
        Buds::Stem => {
            let head = egg(sub(p, [0.0, 0.27, 0.0]), [0.25, 0.24, 0.25]);
            let neck = rod(p, [-0.08, 0.26, 0.04], [-0.24, 0.22, 0.12], 0.17, 0.12);
            let tip = egg(sub(p, [-0.28, 0.21, 0.14]), [0.10, 0.15, 0.15]);
            let stem = rod(p, [0.10, 0.22, 0.0], [0.13, -0.46, 0.05], 0.105, 0.088);
            melt(melt(head, stem, 0.12), melt(neck, tip, 0.03), 0.06)
        }
        Buds::Round | Buds::Hook => {
            let head = egg(sub(p, [0.05, 0.05, 0.0]), [0.31, 0.33, 0.25]);
            let face = disc(turned(sub(p, [0.12, 0.08, 0.16]), [0.0, -14.0, 0.0]), 0.2, 0.09, 0.05);
            let neck = rod(p, [-0.06, 0.0, 0.0], [-0.26, -0.06, 0.05], 0.18, 0.11);
            let tip = egg(sub(p, [-0.30, -0.07, 0.06]), [0.10, 0.165, 0.165]);
            let one = melt(melt(head, face, 0.08), melt(neck, tip, 0.03), 0.07);
            if kind == Buds::Round {
                return one;
            }
            // Over the ear and down behind it.
            let q = sub(p, [0.0, 0.12, -0.08]);
            let bow = if q[1] > 0.0 { ring(q, 0.32, 0.048) } else { rod(q, [-0.32, 0.0, 0.0], [-0.26, -0.42, -0.04], 0.048, 0.066) };
            melt(one, bow, 0.05)
        }
    }
}

fn bud_ink(kind: Buds, tone: Tone, p: V) -> Ink {
    match kind {
        Buds::Stem => {
            if p[0] < -0.225 {
                return if long([p[1] - 0.21, p[2] - 0.14, 0.0]) < 0.07 && p[0] < -0.33 { DARK } else { tone.soft() };
            }
            // Two dark openings, and the metal end.
            if long([(p[0] - 0.02) / 0.10, (p[1] - 0.36) / 0.045, 0.0]) < 1.0 && p[2] > 0.0 {
                return DARK;
            }
            if p[1] < -0.475 { METAL } else { tone.body() }
        }
        _ => {
            if p[0] < -0.245 && p[1] < 0.1 {
                return if long([p[1] + 0.07, p[2] - 0.06, 0.0]) < 0.075 && p[0] < -0.35 { DARK } else { tone.soft() };
            }
            // A ring on the side one touches, and a small opening above.
            let far = long([p[0] - 0.12, p[1] - 0.08, 0.0]);
            if p[2] > 0.18 && (far - 0.165).abs() < 0.013 {
                return METAL;
            }
            if p[2] > 0.0 && long([(p[0] - 0.14) / 0.06, (p[1] - 0.325) / 0.022, 0.0]) < 1.0 { DARK } else { tone.body() }
        }
    }
}

// Headphones ----------------------------------------------------------------

fn whole_turn(t: f32) -> Pose {
    let spin = 360.0 * quick(0.05, 1.6, t);
    at([0.0, -0.06 + 2.2 * (1.0 - bounce(0.0, t + 0.08)), 0.0], [8.0, spin - 28.0, 0.0], 0.98)
}

fn cup(t: f32, side: f32) -> Pose {
    // Folded in at first.
    let out = bounce(0.45, t).clamp(0.0, 1.15);
    at([side * (0.70 - 0.10 * (1.0 - out)), -0.36, 0.0], [0.0, side * 60.0 * (1.0 - out), side * (-5.0 + 26.0 * (1.0 - out))], 1.0)
}

fn headphones(tone: Tone, arm: bool) -> Vec<Part> {
    let band = Mesh::new([0.86, 0.62, 0.17], 0.034, |p| {
        let q = [p[0], p[1] + 0.22, p[2]];
        // Flat like a strap, and straight down at its ends.
        let far = if q[1] > 0.0 { q[0].hypot(q[1]) - 0.74 } else { q[0].abs() - 0.74 };
        let strap = [far, q[2]];
        let d = [strap[0].abs() - 0.045 + 0.04, strap[1].abs() - 0.12 + 0.04];
        let d = d[0].max(0.0).hypot(d[1].max(0.0)) + d[0].max(d[1]).min(0.0) - 0.04;
        d.max(-p[1] - 0.5)
    });
    let mut parts = vec![part(band, move |p, _| {
        let q = [p[0], p[1] + 0.22];
        let far = if q[1] > 0.0 { q[0].hypot(q[1]) } else { q[0].abs() };
        // Soft inside, metal where it gets longer.
        if far < 0.725 && q[1] > 0.25 { tone.soft() } else if q[1] < 0.06 { METAL } else { tone.body() }
    }, &[whole_turn, |_| at([0.0, 0.42, 0.0], [0.0; 3], 1.0)])];
    for side in [-1.0f32, 1.0] {
        // They look along x.
        let mesh = Mesh::new([0.24, 0.42, 0.36], 0.046, move |p| {
            let q = [p[2] / 0.86, p[1], p[0] * side];
            let shell = disc(sub(q, [0.0, 0.0, 0.06]), 0.38, 0.11, 0.09);
            let pad = ring(sub(q, [0.0, 0.0, -0.10]), 0.255, 0.095);
            melt(shell, pad, 0.02) * 0.86
        });
        let ink = move |p: V, _: f32| {
            let (x, far) = (p[0] * side, (p[2] / 0.86).hypot(p[1]));
            if x < -0.035 {
                return tone.soft();
            }
            if x > 0.12 && (far - 0.24).abs() < 0.014 { METAL } else { tone.body() }
        };
        parts.push(part(mesh, ink, if side < 0.0 { &[whole_turn, |t| cup(t, -1.0)] } else { &[whole_turn, |t| cup(t, 1.0)] }));
    }
    if arm {
        let mesh = Mesh::new([0.5, 0.12, 0.12], 0.036, |p| {
            melt(rod(p, [-0.42, 0.0, 0.0], [0.36, 0.0, 0.0], 0.034, 0.028), egg(sub(p, [0.38, 0.0, 0.0]), [0.10, 0.07, 0.07]), 0.04)
        });
        parts.push(part(mesh, move |p, t| {
            if p[0] > 0.29 { if p[1] > 0.045 { light(GREEN, 1.4 * soft(1.35, 1.6, t)) } else { DARK } } else { tone.body() }
        }, &[whole_turn, |t| {
            // Folds down from beside the band.
            let turn = [0.0, -62.0, 78.0 - 112.0 * bounce(0.95, t).clamp(0.0, 1.1)];
            at(add([-0.80, -0.42, 0.10], turned([0.42, 0.0, 0.0], turn)), turn, 1.0)
        }]));
    }
    parts
}

// Speaker -------------------------------------------------------------------

fn beats(t: f32) -> f32 {
    beat(0.75, 0.98, t) + 0.8 * beat(1.1, 1.36, t)
}

fn speaker(tone: Tone) -> Vec<Part> {
    // A lying can with a woven front and an open end at each side.
    let place: fn(f32) -> Pose = |t| {
        let mut p = drop_in(t, -0.02, [12.0, -30.0 + 70.0 * (1.0 - quick(0.0, 0.9, t)), 0.0], 1.0 + 0.035 * beats(t));
        p.turn[2] = -10.0 * (1.0 - bounce(0.1, t));
        p
    };
    let body = Mesh::new([1.02, 0.5, 0.5], 0.056, |p| disc([p[2], p[1], p[0]], 0.46, 0.96, 0.12));
    let mut parts = vec![part(body, move |p, t| {
        let end = p[0].abs() > 0.80;
        if end {
            return if flat(p[1], p[2]) < 0.34 { DARK } else { tone.soft() };
        }
        // The keys on top, the light below, and the weave.
        let low = p[1].atan2(p[2]);
        if (low + 0.35).abs() < 0.035 && p[0].abs() < 0.5 {
            let lit = soft(0.5, 0.7, t) * (0.7 + 0.8 * beats(t));
            return if p[0].abs() < 0.5 * soft(0.5, 0.9, t) + 0.2 * beats(t) { light(BLUE, lit * 1.6) } else { DARK };
        }
        let weave = ((p[0] * 40.0).sin() * (low * 22.0).sin()).max(0.0);
        let cloth = blend(tone.body(), DARK, 0.35 * weave);
        Ink { gloss: 0.18, ..cloth }
    }, &[place])];
    for side in [-1.0f32, 1.0] {
        let cone = Mesh::new([0.12, 0.34, 0.34], 0.045, move |p| carve(disc([p[2], p[1], p[0]], 0.31, 0.05, 0.04), egg(sub(p, [side * 0.12, 0.0, 0.0]), [0.12, 0.24, 0.24]), 0.03));
        parts.push(part(cone, |p, _| if flat(p[1], p[2]) > 0.26 { DARK } else { Ink { gloss: 0.8, ..METAL } }, if side < 0.0 {
            &[|t| speaker_at(t), |t| at([-0.95 - 0.07 * beats(t), 0.0, 0.0], [0.0; 3], 1.0)]
        } else {
            &[|t| speaker_at(t), |t| at([0.95 + 0.07 * beats(t), 0.0, 0.0], [0.0; 3], 1.0)]
        }));
    }
    parts
}

fn speaker_at(t: f32) -> Pose {
    let mut p = drop_in(t, -0.02, [12.0, -30.0 + 70.0 * (1.0 - quick(0.0, 0.9, t)), 0.0], 1.0 + 0.035 * beats(t));
    p.turn[2] = -10.0 * (1.0 - bounce(0.1, t));
    p
}

// Controller ----------------------------------------------------------------

fn pad_at(t: f32) -> Pose {
    let sway = 18.0 * beat(0.35, 0.8, t) - 14.0 * beat(0.8, 1.2, t);
    let mut p = drop_in(t, 0.12, [-34.0 + 8.0 * bounce(0.1, t), sway * 0.8, -sway], 1.02);
    p.turn[0] = -52.0 + 22.0 * bounce(0.1, t);
    p.turn[0] = -p.turn[0] - 4.0;
    p
}

const STICKS: [V; 2] = [[-0.33, -0.12, 0.16], [0.33, -0.12, 0.16]];
const KEYS: [([f32; 2], V); 4] = [
    ([0.66, 0.31], [0.10, 0.62, 0.36]), ([0.79, 0.18], [0.85, 0.12, 0.14]),
    ([0.66, 0.05], [0.12, 0.36, 0.95]), ([0.53, 0.18], [0.82, 0.30, 0.62]),
];

fn gamepad(tone: Tone) -> Vec<Part> {
    let body = Mesh::new([1.12, 0.74, 0.28], 0.056, |p| {
        let q = [p[0].abs(), p[1], p[2]];
        let middle = block(sub(q, [0.0, 0.14, 0.0]), [0.72, 0.30, 0.15], 0.14);
        let wing = egg(sub(q, [0.66, 0.16, 0.0]), [0.34, 0.33, 0.19]);
        let grip = rod(q, [0.74, 0.08, -0.02], [0.90, -0.48, -0.06], 0.23, 0.17);
        melt(melt(middle, wing, 0.12), grip, 0.16)
    });
    let shell = tone.body();
    let mut parts = vec![part(body, move |p, t| {
        if p[2] < 0.02 {
            return tone.soft();
        }
        // The touch field with a line of light around it.
        let field = block([p[0], p[1] - 0.27, 0.0], [0.30, 0.135, 1.0], 0.05);
        if field.abs() < 0.014 {
            return blend(DARK, light(BLUE, 1.6), soft(0.6, 0.95, t));
        }
        if field < 0.0 {
            return blend(shell, tone.soft(), 0.35);
        }
        for (i, (k, color)) in KEYS.iter().enumerate() {
            let far = long([p[0] - k[0], p[1] - k[1], 0.0]);
            if far < 0.062 {
                let on = beat(0.95 + i as f32 * 0.14, 1.35 + i as f32 * 0.14, t);
                return blend(blend(DARK, light(*color, 0.35), 0.85), light(*color, 1.6), on);
            }
        }
        let cross = [(p[0] + 0.66).abs(), (p[1] - 0.18).abs()];
        if cross[0].min(cross[1]) < 0.042 && cross[0].max(cross[1]) < 0.145 { DARK } else { shell }
    }, &[pad_at])];
    for (i, _) in STICKS.iter().enumerate() {
        let mesh = Mesh::new([0.18, 0.18, 0.16], 0.04, |p| {
            let cap = carve(disc(sub(p, [0.0, 0.0, 0.07]), 0.155, 0.045, 0.035), egg(sub(p, [0.0, 0.0, 0.15]), [0.12, 0.12, 0.06]), 0.02);
            melt(cap, rod(p, [0.0, 0.0, -0.1], [0.0, 0.0, 0.05], 0.075, 0.07), 0.03)
        });
        parts.push(part(mesh, |p, _| if flat(p[0], p[1]) > 0.125 { Ink { gloss: 0.6, ..METAL } } else { Ink { color: [0.03; 3], ..DARK } }, if i == 0 {
            &[pad_at, |t| stick(t, 0)]
        } else {
            &[pad_at, |t| stick(t, 1)]
        }));
    }
    parts
}

fn stick(t: f32, which: usize) -> Pose {
    let (push, way) = (22.0 * beat(0.7, 1.5, t), t * 9.0 + which as f32 * 2.0);
    at(STICKS[which], [push * way.sin(), push * way.cos(), 0.0], 1.0)
}

// Keyboard ------------------------------------------------------------------

const ROWS: [f32; 4] = [0.0, 0.5, 0.75, 1.25];

fn keyboard(tone: Tone) -> Vec<Part> {
    let half = [1.34, 0.50, 0.075];
    let board = Mesh::new(half, 0.05, move |p| block(p, half, 0.06));
    let ink = move |p: V, t: f32| {
        let field = [1.25, 0.42];
        let edge = Ink { gloss: 0.5, ..blend(tone.body(), METAL, 0.4) };
        if p[2] < 0.04 || p[0].abs() > field[0] || p[1].abs() > field[1] {
            return edge;
        }
        // Five rows of keys, each a little further to the right.
        let side = 0.168;
        let down = (field[1] - p[1]) / side;
        let row = (down as usize) as f32;
        let y = down - row;
        let shift = ROWS[(row as usize).min(3)] * side;
        // One more, so that it is never less than 0.
        let along = (p[0] + field[0] - shift) / side + 8.0;
        let mut x = along - (along as usize) as f32;
        let space = row >= 4.0 && p[0].abs() < 0.52;
        if space {
            x = 0.5;
        }
        let gap = 0.09;
        let near = (x.min(1.0 - x)).min(y.min(1.0 - y));
        // A wave that goes from left to right.
        let wave = beat(0.0, 0.42, t - 0.55 - (p[0] + 1.3) * 0.26 - row * 0.02);
        if near < gap && !(space && y > gap && y < 1.0 - gap) {
            return blend(DARK, light([0.10, 0.45, 1.0], 1.5), wave);
        }
        let top = Ink { gloss: 0.12, ..blend(tone.body(), Ink { color: [0.10; 3], gloss: 0.1, glow: 0.0 }, 0.5) };
        let key = blend(top, light([0.25, 0.60, 1.0], 0.9), 0.55 * wave);
        // The lower edge of each key is in its shade.
        if y > 0.80 { blend(key, DARK, 0.45) } else if y < 0.17 { blend(key, light([0.5; 3], 0.4), 0.3) } else { key }
    };
    vec![part(board, ink, &[|t| {
        let tip = bounce(0.12, t);
        let mut p = drop_in(t, 0.0, [-(18.0 + 26.0 * tip), 0.0, 0.0], 1.05);
        p.turn[1] = 26.0 * (1.0 - quick(0.0, 1.1, t)) - 9.0;
        p.turn[0] = -p.turn[0].abs() + 8.0;
        p
    }])]
}

// Mouse ---------------------------------------------------------------------

fn mouse_at(t: f32) -> Pose {
    let go = quick(0.0, 0.85, t);
    at(
        [-2.6 * (1.0 - go), -0.5 * (1.0 - go) + 0.7 * beat(0.0, 0.85, t) * (1.0 - go) - 0.02, 0.0],
        [-38.0, 0.0, -70.0 + 48.0 * go + 6.0 * beat(0.6, 0.95, t)],
        1.12,
    )
}

fn mouse(tone: Tone) -> Vec<Part> {
    let shape = |p: V| {
        // High at the back, flat below.
        let body = egg(sub(p, [0.0, -0.05, -0.08]), [0.44, 0.74, 0.40]);
        let front = block(sub(p, [0.0, 0.12, -0.04]), [0.36, 0.50, 0.17], 0.16);
        melt(body, front, 0.12).max(-p[2] - 0.12)
    };
    let slot = |p: V| p[1] > 0.16 && p[0].abs() < 0.018;
    let ink = move |p: V, t: f32| {
        if p[2] < -0.06 {
            return tone.soft();
        }
        if slot(p) || (p[1] - 0.16).abs() < 0.014 {
            return DARK;
        }
        // The left button gives way and lights up.
        let on = if p[0] < 0.0 && p[1] > 0.16 { beat(0.95, 1.2, t) + beat(1.22, 1.45, t) } else { 0.0 };
        blend(tone.body(), light([0.25, 0.60, 1.0], 0.8), 0.45 * on)
    };
    let wheel = Mesh::new([0.07, 0.16, 0.16], 0.03, |p| disc([p[2], p[1], p[0]], 0.13, 0.05, 0.03));
    vec![
        part(Mesh::new([0.46, 0.78, 0.40], 0.05, shape), ink, &[mouse_at]),
        part(wheel, |p, t| {
            let groove = ((p[1].atan2(p[2]) + 0.0) * 14.0).sin() > 0.35;
            if groove { DARK } else { blend(METAL, light([0.25, 0.60, 1.0], 0.9), 0.6 * soft(0.9, 1.1, t)) }
        }, &[mouse_at, |t| at([0.0, 0.42, 0.13], [-300.0 * soft(0.8, 1.6, t), 0.0, 0.0], 1.0)]),
    ]
}

// Phone ---------------------------------------------------------------------

fn phone(tone: Tone) -> Vec<Part> {
    let half = [0.47, 0.96, 0.055];
    let body = Mesh::new([0.47, 0.96, 0.10], 0.044, move |p| {
        let slab = block([p[0], p[1], 0.0], [half[0], half[1], 1.0], 0.15);
        let slab = melt(slab, p[2].abs() - half[2], 0.0001).max(slab).max(p[2].abs() - half[2]) - 0.0;
        // The cameras on its back.
        let hill = block(sub(p, [0.20, 0.68, -0.06]), [0.19, 0.19, 0.035], 0.03);
        slab.min(hill)
    });
    vec![part(body, move |p, t| {
        if p[2] < -0.04 {
            let eye = [[0.27, 0.75], [0.27, 0.60], [0.13, 0.675]].iter().any(|e| long([p[0] - e[0], p[1] - e[1], 0.0]) < 0.055);
            return if eye { Ink { gloss: 1.0, ..DARK } } else { tone.body() };
        }
        let glass = block([p[0], p[1], 0.0], [half[0] - 0.035, half[1] - 0.035, 1.0], 0.12);
        if p[2] < 0.04 || glass > 0.0 {
            return METAL;
        }
        let on = soft(0.85, 1.2, t);
        // An island of its own.
        if block([p[0], p[1] - 0.80, 0.0], [0.13 * (0.4 + 0.6 * on), 0.037, 1.0], 0.036) < 0.0 {
            return DARK;
        }
        let wave = 0.5 + 0.5 * (p[1] * 2.6 + p[0] * 2.2 + t).sin();
        let picture = mix([0.10, 0.18, 0.75], mix([0.62, 0.12, 0.62], [0.98, 0.45, 0.25], (0.5 - p[1] * 0.6).clamp(0.0, 1.0)), wave);
        blend(Ink { gloss: 0.9, ..DARK }, Ink { gloss: 0.45, ..light(picture, 0.55) }, on)
    }, &[|t| {
        let mut p = drop_in(t, 0.0, [6.0, 180.0 * (1.0 - quick(0.15, 1.15, t)) - 24.0, 0.0], 1.0);
        p.turn[2] = -9.0 + 14.0 * (1.0 - quick(0.1, 1.2, t));
        p
    }])]
}

// Watch ---------------------------------------------------------------------

fn watch_at(t: f32) -> Pose {
    drop_in(t, 0.0, [10.0, 70.0 * (1.0 - quick(0.1, 1.0, t)) - 26.0, 4.0], 1.06)
}

fn watch(tone: Tone) -> Vec<Part> {
    let case = Mesh::new([0.46, 0.50, 0.20], 0.045, |p| {
        let body = block(p, [0.40, 0.47, 0.13], 0.125);
        let crown = disc(turned(sub(p, [0.41, 0.14, 0.0]), [0.0, 90.0, 0.0]), 0.075, 0.04, 0.02);
        body.min(crown)
    });
    let ink = |p: V, t: f32| {
        let glass = block([p[0], p[1], 0.0], [0.345, 0.415, 1.0], 0.12);
        if p[2] < 0.06 || glass > 0.0 {
            return METAL;
        }
        let on = soft(0.8, 1.05, t);
        let (x, y) = (p[0], p[1] - 0.0);
        let far = x.hypot(y);
        // A ring of marks and two hands, which start at twelve.
        let way = x.atan2(y);
        let hand = |angle: f32, size: f32, wide: f32| rod([x, y, 0.0], [0.0; 3], [angle.sin() * size, angle.cos() * size, 0.0], wide, wide) < 0.0;
        let turn = quick(0.9, 1.75, t);
        let marks = (far - 0.29).abs() < 0.022 && (way * 6.0 / std::f32::consts::PI).rem_euclid(1.0).min(1.0 - (way * 6.0 / std::f32::consts::PI).rem_euclid(1.0)) < 0.13;
        let ink = if hand(1.05 * turn, 0.22, 0.017) {
            light([1.0, 0.45, 0.06], 1.5)
        } else if hand(-1.05 * turn, 0.14, 0.024) {
            light([0.95; 3], 1.1)
        } else if marks {
            light([0.65, 0.70, 0.80], 0.9)
        } else {
            Ink { gloss: 0.8, ..DARK }
        };
        blend(Ink { gloss: 0.8, ..DARK }, ink, on)
    };
    // Each half of the strap goes to the back in a bow until they meet.
    let strap = |up: f32| {
        Mesh::new([0.30, 0.66, 0.62], 0.05, move |p| {
            let q = [p[1] * up / 1.22, p[2]];
            let far = [(q[0].hypot(q[1]) - 0.46).abs() - 0.04, p[0].abs() - 0.29 + 0.08 * (0.3 - p[2]).max(0.0)].map(|d| d + 0.03);
            let d = far[0].max(0.0).hypot(far[1].max(0.0)) + far[0].max(far[1]).min(0.0) - 0.03;
            d.max(0.02 - q[0]).max(p[2] - 0.33)
        })
    };
    fn close(t: f32, up: f32) -> Pose {
        let turn = [-up * 62.0 * (1.0 - bounce(0.45, t).clamp(0.0, 1.03)), 0.0, 0.0];
        // Around where it is held by the case.
        let edge = [0.0, up * 0.40, -0.04];
        at(sub(edge, turned(sub(edge, [0.0, 0.0, -0.30]), turn)), turn, 1.0)
    }
    let soft_ink = move |_: V, _: f32| Ink { gloss: 0.2, ..tone.body() };
    vec![
        part(case, ink, &[watch_at]),
        part(strap(1.0), soft_ink, &[watch_at, |t| close(t, 1.0)]),
        part(strap(-1.0), soft_ink, &[watch_at, |t| close(t, -1.0)]),
    ]
}

// Everything else ------------------------------------------------------------

fn coin() -> Vec<Part> {
    let body = Mesh::new([0.74, 0.74, 0.12], 0.05, |p| disc(p, 0.72, 0.09, 0.07));
    vec![part(body, |p, t| {
        let far = flat(p[0], p[1]);
        let blue = Ink { color: [0.02, 0.17, 0.80], gloss: 1.0, glow: 0.25 };
        if (far - 0.60).abs() < 0.014 {
            return light([0.45, 0.66, 1.0], 0.5);
        }
        // The same on both sides, and never mirrored.
        let q = [p[0] * p[2].signum() * 2.1, p[1] * 2.1, 0.0];
        let line = |a: [f32; 2], b: [f32; 2]| rod(q, [a[0], a[1], 0.0], [b[0], b[1], 0.0], 0.075, 0.075);
        let sign = line([-0.40, 0.40], [0.40, -0.40]).min(line([0.40, -0.40], [0.0, -0.80])).min(line([0.0, -0.80], [0.0, 0.80]))
            .min(line([0.0, 0.80], [0.40, 0.40])).min(line([0.40, 0.40], [-0.40, -0.40]));
        if sign < 0.0 { light([0.96; 3], 0.45 + 0.5 * beat(1.2, 1.7, t)) } else { blue }
    }, &[|t| drop_in(t, 0.0, [8.0, 540.0 * (1.0 - quick(0.0, 1.5, t)) - 16.0, 0.0], 1.0)])]
}
