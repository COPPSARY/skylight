//! What the pets do by themselves when nothing happens. Each has games that no
//! other one plays. Told step by step.

use crate::island::pet::Act;
use crate::pets::{self, Air, Animal, Eye, Frog, Mouth, On, Paw, Pose, Stuff, Thing, CALM, HAPPY};

/// How long a pose shows, in hundredths of a second, and what is in the air.
pub type Step = (u32, Pose, Vec<Air>);

/// What it does by itself, step by step, and where it has got to.
pub struct Play {
    pub steps: Vec<Step>,
    at: i32,
    /// It can go so many dots to each side of its place.
    reach: i32,
}

/// Something it plays with, and where.
pub type With = Option<(Thing, (i32, i32))>;

impl Play {
    /// Something it does from here, with so much room to each side.
    pub fn new(at: i32, reach: i32) -> Self {
        Self { steps: vec![], at, reach }
    }

    pub fn add(&mut self, time: u32, pose: Pose, air: Vec<Air>) {
        self.steps.push((time, Pose { at: self.at, ..pose }, air));
    }

    /// Walks or runs there, as far as it can. `with` says at each step where
    /// what it plays with is, from where the pet is.
    fn go(&mut self, to: i32, fast: bool, mut with: impl FnMut(i32) -> With) {
        let to = to.clamp(-self.reach, self.reach);
        for step in 0.. {
            let way = (to - self.at).signum();
            if way == 0 {
                break;
            }
            self.at += if fast { way * (to - self.at).abs().min(2) } else { way };
            let (foot, down) = ([-1, 0, 1, 0][step % 4], step as i32 % 2);
            let walk = Pose { turned: way, foot, wag: down, tilt: 1 - down, with: with(self.at), ..CALM };
            if fast {
                self.add(7, Pose { eye: Eye::Shiny, mouth: Mouth::Open, up: down, hop: down, ..walk }, vec![]);
            } else {
                self.add(9, Pose { dy: down, ..walk }, vec![]);
            }
        }
    }

    /// The same, with something about each step changed.
    fn go_as(&mut self, to: i32, fast: bool, with: impl FnMut(i32) -> With, mut how: impl FnMut(&mut Step, i32)) {
        let from = self.steps.len();
        self.go(to, fast, with);
        self.steps[from..].iter_mut().enumerate().for_each(|(i, step)| how(step, i as i32));
    }

    /// Hops on the spot, as it has seen something.
    pub fn hop(&mut self, look: i32, with: With) {
        let sees = Pose { eye: Eye::Shiny, look, with, ..CALM };
        self.add(10, Pose { tall: -1, mouth: Mouth::Small, ..sees }, vec![]);
        for up in [1, 2, 1] {
            self.add(7, Pose { up, hop: 1, mouth: Mouth::Open, left: Paw::Up, right: Paw::Up, ..sees }, vec![]);
        }
        self.add(9, Pose { tall: -1, ..sees }, vec![]);
    }

    /// Waves with both paws, one after the other.
    pub fn wave(&mut self, times: i32) {
        for i in 0..times {
            let paws = if i % 2 == 0 { (Paw::Up, Paw::Wave) } else { (Paw::Wave, Paw::Up) };
            let wag = 1 - i % 2;
            self.add(11, Pose { left: paws.0, right: paws.1, wag, mouth: Mouth::Open, ..HAPPY }, vec![]);
        }
    }

    /// Sees stars.
    fn dizzy(&mut self, times: i32) {
        for i in 0..times {
            let pose = Pose { eye: Eye::Tight, mouth: Mouth::Small, dx: [-1, 0, 1, 0][i as usize % 4], wag: i / 2 % 2, tilt: i % 2, ..CALM };
            self.add(10, pose, vec![Air::Dizzy(i)]);
        }
    }

    /// Shakes something off.
    fn shake(&mut self, times: i32, what: Stuff, on: impl Fn(i32) -> On) {
        for i in 0..times {
            let pose = Pose { eye: Eye::Tight, dx: 1 - i % 2 * 2, wag: i % 2, tilt: i % 2, on: on(i), ..CALM };
            self.add(6, pose, vec![Air::Spray(i % 7, what)]);
        }
    }

    /// Hearts go up while it is happy with what it has.
    pub fn love(&mut self, turned: i32, times: i32, with: impl Fn(i32) -> With) {
        for i in 0..times {
            let heart = vec![Air::Heart(turned == 0, 0, (6 - 2 * i).max(0), (i as usize).min(2))];
            self.add(14, Pose { turned, blush: true, wag: i % 2, tilt: i % 2, with: with(i), ..HAPPY }, heart);
        }
    }
}

/// From one end to the other in `t` from 0 to 1, steeply up and down a hill
/// this high, so that it does not pass before the face of who kicked it.
fn throw((from, to): (i32, i32), (ground, high): (i32, i32), t: f32) -> (i32, i32) {
    let across = from as f32 + (to - from) as f32 * t;
    (across.round() as i32, ground - (high as f32 * (1.0 - (2.0 * t - 1.0).powi(4))).round() as i32)
}

/// How high above the ground something is that falls and bounces.
const FALL: [i32; 12] = [18, 15, 11, 6, 0, 4, 6, 4, 0, 2, 1, 0];

/// What it does by itself, from where it is. It can go `reach` dots to each
/// side of its place, and comes back there at the end.
pub fn play(animal: Animal, act: Act, from: i32, reach: i32) -> Vec<Step> {
    let mut p = Play::new(from, reach);
    // It wakes up and stretches.
    p.add(20, Pose { eye: Eye::Half, mouth: Mouth::Small, dy: 1, ..CALM }, vec![]);
    p.add(34, Pose { eye: Eye::Shut, mouth: Mouth::Open, tall: 1, left: Paw::Up, right: Paw::Up, ..CALM }, vec![]);
    p.add(16, Pose { eye: Eye::Shiny, tall: -1, ..CALM }, vec![]);
    let game = match act {
        Act::Bath => bath,
        Act::Duckling => duckling,
        Act::Butterfly => butterfly,
        Act::Leaves => leaves,
        Act::Fly => fly,
        Act::Star => star,
        Act::Light => light,
        Act::Wool => wool,
        Act::Tail => tail,
        Act::Ball => ball,
        Act::Bamboo => bamboo,
        Act::Roll => roll,
        Act::Puddle => puddle,
        Act::Mushroom => mushroom,
        Act::Frog => frog,
        Act::Berry => berry,
        Act::Snow => snow,
        Act::Slide => slide,
        Act::Honey => honey,
        Act::Hive => hive,
        Act::Juggle => juggle,
        Act::Bubbles => bubbles,
    };
    game(&mut p, animal);
    p.go(0, false, |_| None);
    // Then it sits for as long as is left.
    let rest = (act.lasts().as_millis() as u32 / 10).saturating_sub(p.steps.iter().map(|s| s.0).sum());
    for (time, eye) in [(rest / 2, Eye::Open), (8, Eye::Half), (10, Eye::Shut), (8, Eye::Half)] {
        p.add(time, Pose { eye, ..CALM }, vec![]);
    }
    p.add(rest.saturating_sub(rest / 2 + 26), CALM, vec![]);
    p.steps
}

/// Sits in a tub of hot water up to its chin.
fn bath(p: &mut Play, _: Animal) {
    let tub = |low: i32| Air::Front(&pets::TUB, 0, 11 + low);
    let jump = Pose { mouth: Mouth::Open, hop: 1, ..HAPPY };
    // Steam that goes up beside it and over its back.
    let steam = |i: i32| {
        [(2, 0), (18, 3), (5, 6)].map(|(x, late)| {
            let up = (i + late) % 9;
            Air::Steam(x, 7 - up, up)
        })
    };
    p.add(22, Pose { eye: Eye::Shiny, mouth: Mouth::Small, ..CALM }, vec![Air::Steam(18, 8, 0)]);
    p.add(12, Pose { eye: Eye::Shiny, twitch: 1, ..CALM }, vec![Air::Steam(18, 6, 1), Air::Steam(2, 5, 0)]);
    p.add(12, Pose { eye: Eye::Shiny, ..CALM }, vec![Air::Steam(18, 4, 0), Air::Steam(2, 3, 1)]);
    // Up it goes, and the tub comes up under it.
    p.add(12, Pose { tall: -1, ..HAPPY }, vec![tub(6)]);
    for (up, low) in [(1, 4), (3, 2), (4, 0), (4, 0)] {
        p.add(8, Pose { up, ..jump }, vec![tub(low)]);
    }
    for (i, up) in [2, 0, 1, 2, 2].into_iter().enumerate() {
        p.add(8, Pose { up, eye: Eye::Tight, ..CALM }, vec![Air::Spray(i as i32, Stuff::Water), tub(0)]);
    }
    let sits = Pose { up: 2, blush: true, ..HAPPY };
    let soak = |p: &mut Play, times: i32, pose: Pose| {
        for i in 0..times {
            let sway = [0, 1, 0, -1][i as usize / 2 % 4];
            let mut air = Vec::from(steam(i));
            air.push(tub(0));
            p.add(14, Pose { tilt: sway, dy: i / 3 % 2, ..pose }, air);
        }
    };
    soak(p, 14, sits);
    // It sinks in up to its nose, and blows bubbles.
    p.add(14, Pose { up: 1, eye: Eye::Half, ..sits }, vec![tub(0)]);
    for i in 0..12 {
        p.add(11, Pose { up: 0, eye: if i < 3 { Eye::Half } else { Eye::Happy }, blush: false, ..sits }, vec![tub(0), Air::Bubbles(i)]);
    }
    p.add(12, Pose { up: 1, eye: Eye::Shiny, ..sits }, vec![tub(0)]);
    soak(p, 9, sits);
    for (up, low) in [(3, 0), (4, 2), (2, 4), (0, 6)] {
        p.add(8, Pose { up, ..jump }, vec![tub(low)]);
    }
    p.shake(12, Stuff::Water, |_| On::Nothing);
    p.love(0, 5, |_| None);
}

/// Leaves fall, and it jumps right into the heap.
fn leaves(p: &mut Play, _: Animal) {
    let hi = 5 + p.reach;
    let heap = |high, leaf| Some((Thing::Leaves(high, leaf), (hi, 1)));
    for i in 0..20 {
        let sees = if i > 4 { Pose { eye: Eye::Shiny, look: 1, twitch: (i == 6) as i32, ..CALM } } else { CALM };
        p.add(7, Pose { with: heap((i / 5) as usize, Some(i % 5 * 3)), ..sees }, vec![]);
    }
    let lies = |_| heap(4, None);
    p.hop(1, lies(0));
    p.go((p.reach - 12).max(p.at.min(p.reach)).min(p.reach - 12), true, lies);
    // It takes aim.
    for i in 0..8 {
        let aims = Pose { tall: -1, dy: 1, eye: Eye::Shiny, mouth: Mouth::Small, turned: 1, wag: i % 2 * 2 - 1, dx: i / 2 % 2, ..CALM };
        p.add(8, Pose { with: lies(0), ..aims }, vec![]);
    }
    let leap = Pose { turned: 1, mouth: Mouth::Open, left: Paw::Up, right: Paw::Up, ..HAPPY };
    for up in [2, 4, 5, 5, 3, 1] {
        p.at = (p.at + 2).min(p.reach);
        p.add(7, Pose { up, with: lies(0), ..leap }, vec![]);
    }
    // Only its ears are left to see.
    let deep = Pose { dy: 4, tall: -1, eye: Eye::Shiny, mouth: Mouth::None, ..CALM };
    for i in 0..8 {
        p.add(7, Pose { eye: Eye::Shut, dy: 4, with: heap(4 - (i > 1 && i < 6) as usize, None), ..deep }, vec![Air::Spray(i, Stuff::Leaves)]);
    }
    p.add(24, Pose { eye: Eye::Shut, with: lies(0), ..deep }, vec![]);
    for (time, twitch, look) in [(9, -1, 0), (12, 0, 0), (9, 1, 0), (16, 0, 0), (26, 0, -1), (26, 0, 1)] {
        let eye = if time < 16 { Eye::Shut } else { Eye::Shiny };
        p.add(time, Pose { twitch, look, eye, dy: 3, with: lies(0), ..deep }, vec![]);
    }
    // Up and down in it, and each time there is less.
    let throws = Pose { mouth: Mouth::Open, left: Paw::Up, right: Paw::Up, on: On::Leaf, ..HAPPY };
    for high in [3, 2, 1] {
        p.add(9, Pose { tall: -1, dy: 1, on: On::Leaf, with: heap(high + 1, None), ..HAPPY }, vec![]);
        for (i, up) in [1, 2, 3, 2, 1].into_iter().enumerate() {
            p.add(8, Pose { up, wag: 1 - i as i32 % 2, with: heap(high, None), ..throws }, vec![Air::Spray(i as i32 + 1, Stuff::Leaves)]);
        }
    }
    // One is still on its head.
    p.add(30, Pose { on: On::Leaf, eye: Eye::Shiny, mouth: Mouth::Small, with: heap(1, None), ..CALM }, vec![]);
    p.add(14, Pose { on: On::Leaf, look: -1, with: heap(1, None), ..CALM }, vec![]);
    p.shake(10, Stuff::Leaves, |i| if i < 4 { On::Leaf } else { On::Nothing });
    p.wave(6);
}

/// Flies through the night, with clouds and stars about it.
fn fly(p: &mut Play, _: Animal) {
    const BEAT: [usize; 4] = [1, 2, 3, 2];
    let keen = Pose { eye: Eye::Shiny, mouth: Mouth::Open, ..CALM };
    p.add(20, Pose { eye: Eye::Shiny, look: 1, ..CALM }, vec![]);
    // It warms up, and off it goes.
    for i in 0..8 {
        p.add(8, Pose { wings: BEAT[i % 4], tall: -((i % 4 == 2) as i32), eye: Eye::Shiny, ..CALM }, vec![]);
    }
    for (i, up) in [1, 1, 2, 3].into_iter().enumerate() {
        p.add(7, Pose { up, wings: BEAT[(i + 2) % 4], ..keen }, vec![]);
    }
    for n in 0..64 {
        let i = n as usize;
        let air = vec![Air::Sky(n)];
        let pose = match n {
            // Head over heels, once,
            26..34 => Pose { up: 1, tall: -1, wings: 2, roll: (n - 26) / 2, mouth: Mouth::Open, ..HAPPY },
            // and a while without a beat.
            40..52 => Pose { up: [3, 3, 2, 2, 1, 1, 1, 2, 2, 3, 3, 3][i - 40], wings: 2, turned: 1, dx: 1, ..HAPPY },
            _ => Pose { up: [2, 3, 3, 2][i % 4] + (i / 8 % 2) as i32 - 1, wings: BEAT[i % 4], turned: 1, ..keen },
        };
        p.add(7, pose, air);
    }
    // Up and away. Only a feather is left.
    for (i, up) in [3, 5, 8, 11, 15, 19].into_iter().enumerate() {
        p.add(7, Pose { up, wings: BEAT[i % 4], ..keen }, vec![]);
    }
    let gone = Pose { up: 24, ..CALM };
    for (i, x) in [9, 11, 12, 11, 9, 7, 6, 7, 9, 10].into_iter().enumerate() {
        p.add(10, gone, vec![Air::Front(&pets::FEATHER[(x < 9) as usize], x, 2 * i as i32 - 3)]);
    }
    let lies = Air::Front(&pets::FEATHER[0], 10, 15);
    p.add(40, gone, vec![lies]);
    // There it is again.
    for (i, up) in [18, 14, 10, 7, 5, 3, 2, 1].into_iter().enumerate() {
        p.add(7, Pose { up, wings: BEAT[i % 4], ..keen }, vec![lies]);
    }
    p.add(10, Pose { tall: -1, wings: 3, eye: Eye::Shut, ..CALM }, vec![]);
    p.shake(6, Stuff::Snow, |_| On::Nothing);
    // Hoo, hoo.
    for i in 0..4 {
        let hoots = i % 2 == 0;
        let pose = Pose { mouth: if hoots { Mouth::Open } else { Mouth::Smile }, tall: hoots as i32, ..HAPPY };
        p.add(if hoots { 18 } else { 14 }, pose, vec![Air::Note(17, 4 - i / 2 * 2, 0)]);
    }
}

/// A star falls down. It flies there and brings it back.
fn star(p: &mut Play, animal: Animal) {
    let (hi, ground) = (12 + p.reach, 10);
    let mut beat = 0;
    let mut twinkles = move || {
        beat += 1;
        Thing::Star(beat / 2 % 2 == 0)
    };
    p.add(30, Pose { eye: Eye::Shiny, look: 1, ..CALM }, vec![]);
    // Down in a curve.
    for (x, y) in [(18, -6), (14, -3), (10, 0), (6, 3), (3, 6), (1, 9), (0, 10), (0, 7), (0, 6), (0, 8), (0, 10)] {
        p.add(7, Pose { eye: Eye::Shiny, look: 1, mouth: Mouth::Small, with: Some((twinkles(), (hi - x, y))), ..CALM }, vec![]);
    }
    p.hop(1, Some((twinkles(), (hi, ground))));
    // Its wings go up and down while it flies.
    let flies = |p: &mut Play, to: i32, pose: Pose, with: &mut dyn FnMut(i32, i32) -> With| {
        let to = to.clamp(-p.reach, p.reach);
        let way = if to < p.at { -1 } else { 1 };
        let mut i = 0;
        while p.at != to || i < 4 {
            p.at += way * (to - p.at).abs().min(2);
            let near = (to - p.at).abs();
            let up = (i + 1).min(4).min(1 + near / 2) - i % 2 * (near > 4) as i32;
            p.add(7, Pose { up, wings: [1, 2, 3, 2][i as usize % 4], turned: way, with: with(p.at, up), ..pose }, vec![]);
            i += 1;
        }
    };
    let keen = Pose { eye: Eye::Shiny, mouth: Mouth::Open, ..CALM };
    flies(p, hi - animal.span(1).1, keen, &mut |_, _| Some((twinkles(), (hi, ground))));
    p.add(12, Pose { tall: -1, turned: 1, eye: Eye::Shiny, with: Some((twinkles(), (hi, ground))), ..CALM }, vec![]);
    for i in 0..6 {
        p.add(12, Pose { turned: 1, blush: true, dy: i % 2, with: Some((twinkles(), (hi, ground - i % 2))), ..HAPPY }, vec![]);
    }
    // It takes it in its claws.
    for x in (p.at + 7..hi).rev().step_by(2) {
        p.add(7, Pose { eye: Eye::Shiny, with: Some((twinkles(), (x, ground))), ..CALM }, vec![]);
    }
    let holds = Pose { mouth: Mouth::Open, ..HAPPY };
    flies(p, -p.reach, holds, &mut |at, up| Some((twinkles(), (at + 7, ground - up))));
    flies(p, 0, holds, &mut |at, up| Some((twinkles(), (at + 7, ground - up))));
    let at = p.at;
    p.love(0, 6, |i| Some((Thing::Star(i % 2 == 0), (at + 7, ground - i % 2))));
    // And back up with it.
    p.add(10, Pose { tall: -1, with: Some((twinkles(), (at + 7, ground))), ..CALM }, vec![]);
    for i in 1..8 {
        let with = Some((twinkles(), (at + 7 + i, ground - 3 * i)));
        p.add(8, Pose { up: (i < 4) as i32, look: 1, eye: Eye::Shiny, mouth: Mouth::Open, left: Paw::Up, right: Paw::Up, with, ..CALM }, vec![]);
    }
    p.wave(6);
}

/// Hunts a dot of light, which sits down on its nose in the end.
fn light(p: &mut Play, animal: Animal) {
    let (lo, hi, ground) = (-p.reach, 17 + p.reach, 14);
    let shows = |at| Some((Thing::Light, at));
    // Goes there in steps no longer than this.
    let towards = |(x, y): (i32, i32), (to, down): (i32, i32), by: i32| (x + (to - x).clamp(-by, by), y + (down - y).clamp(-by, by));
    let mut at = (hi, ground);
    for i in 0..10 {
        let sees = if i > 2 { Pose { eye: Eye::Shiny, look: 1, twitch: (i == 4) as i32, ..CALM } } else { CALM };
        at.0 = hi - [0, 0, 1, 2, 2, 1, 0, 0, 1, 0][i];
        p.add(9, Pose { with: shows(at), ..sees }, vec![]);
    }
    for (to, way) in [(hi, 1), (lo, -1)] {
        // Down low, its tail lashes.
        for i in 0..8 {
            let aims = Pose { tall: -1, dy: 1, eye: Eye::Shiny, mouth: Mouth::Small, turned: way, wag: i % 2 * 2 - 1, dx: i / 2 % 2, ..CALM };
            p.add(7, Pose { with: shows(at), ..aims }, vec![]);
        }
        let here = at;
        p.go(if way > 0 { hi - animal.span(1).1 } else { lo + 3 - animal.span(-1).0 }, true, |_| shows(here));
        let pounce = Pose { turned: way, mouth: Mouth::Open, left: Paw::Up, right: Paw::Up, eye: Eye::Shiny, ..CALM };
        for up in [1, 3, 3, 1] {
            p.at = (p.at + way).clamp(-p.reach, p.reach);
            p.add(7, Pose { up, with: shows(at), ..pounce }, vec![]);
        }
        // It is quicker, and slips away over the cat.
        let next = if to == hi { lo } else { p.at + 16 };
        for i in 0.. {
            at = towards(at, (next, if i < 4 { 1 } else { ground }), 5);
            let look = (at.0 - p.at - 7).signum();
            p.add(6, Pose { tall: -((i < 2) as i32), look, eye: Eye::Shiny, mouth: Mouth::Small, with: shows(at), ..CALM }, vec![]);
            if at == (next, ground) {
                break;
            }
        }
    }
    // Up its tail, and over its head to its nose.
    let nose = (p.at + 6, 10);
    for to in [(p.at + 16, 8), (p.at + 13, 3), (p.at + 6, 3), (p.at + 1, 6), nose] {
        for _ in 0..2 {
            at = towards(at, to, 5);
            let look = if at.0 > p.at + 9 { 1 } else if at.0 < p.at + 4 { -1 } else { 0 };
            p.add(10, Pose { look, eye: Eye::Shiny, mouth: Mouth::Small, with: shows(at), ..CALM }, vec![]);
        }
    }
    p.add(40, Pose { eye: Eye::Half, mouth: Mouth::None, with: shows(nose), ..CALM }, vec![]);
    p.add(10, Pose { eye: Eye::Shiny, mouth: Mouth::Open, right: Paw::Up, with: shows(nose), ..CALM }, vec![]);
    p.add(12, Pose { eye: Eye::Tight, mouth: Mouth::None, left: Paw::Cheek, right: Paw::Cheek, tall: -1, ..CALM }, vec![]);
    // Gone.
    p.add(26, Pose { eye: Eye::Shiny, mouth: Mouth::Small, left: Paw::Cheek, right: Paw::Cheek, ..CALM }, vec![]);
    for look in [-1, 1] {
        p.add(22, Pose { look, eye: Eye::Shiny, mouth: Mouth::Small, ..CALM }, vec![]);
    }
    p.love(0, 5, |_| None);
}

/// Plays with a ball of wool until it is tangled up in it.
fn wool(p: &mut Play, animal: Animal) {
    // The ball is in the middle of what is drawn of it.
    let (lo, hi, ground) = (-4 - p.reach, 9 + p.reach, 10);
    for (i, high) in FALL.into_iter().enumerate() {
        let sees = if i > 2 { Pose { eye: Eye::Shiny, look: 1, ..CALM } } else { CALM };
        p.add(6, Pose { with: Some((Thing::Wool(i as i32 / 3, 1), (hi, ground - high))), ..sees }, vec![]);
    }
    let lies = |x, end| Some((Thing::Wool(0, end), (x, ground)));
    p.hop(1, lies(hi, 1));
    p.go(hi + 5 - animal.span(1).1, true, |_| lies(hi, 1));
    for (from, to, way) in [(hi, lo, 1), (lo, hi, -1)] {
        // Pat, pat, and off it rolls.
        for i in 0..4 {
            let (tap, paw) = (i % 2 == 1, if i % 2 == 1 { Paw::Out } else { Paw::Up });
            let pats = Pose { turned: way, eye: Eye::Shiny, left: if way < 0 { paw } else { Paw::Down }, right: if way > 0 { paw } else { Paw::Down }, ..CALM };
            p.add(10, Pose { wag: i % 2, with: Some((Thing::Wool(tap as i32, way), (from + way * tap as i32, ground))), ..pats }, vec![]);
        }
        let mut x = from;
        let mut rolls = |by: i32| {
            x += (to - x).clamp(-by, by);
            (x != to, Some((Thing::Wool(x.div_euclid(3), way), (x, ground))))
        };
        for i in 0..3 {
            p.add(8, Pose { turned: -way, tall: -(i % 2), eye: Eye::Shiny, mouth: Mouth::Open, with: rolls(3).1, ..CALM }, vec![]);
        }
        p.go(if way > 0 { to + 11 - animal.span(-1).0 } else { to + 5 - animal.span(1).1 }, true, |_| rolls(2).1);
        while let (true, with) = rolls(2) {
            p.add(7, Pose { turned: -way, eye: Eye::Shiny, mouth: Mouth::Small, with, ..CALM }, vec![]);
        }
    }
    // It throws itself on it.
    let jump = Pose { turned: 1, mouth: Mouth::Open, left: Paw::Up, right: Paw::Up, ..HAPPY };
    for up in [1, 3, 3, 1] {
        p.add(7, Pose { up, with: lies(hi, 1), ..jump }, vec![]);
    }
    let held = p.at + 2;
    let mut x = hi;
    while x > held {
        x = (x - 3).max(held);
        p.add(7, Pose { eye: Eye::Tight, dx: x % 2, tall: -1, with: Some((Thing::Wool(x, 1), (x, ground))), ..CALM }, vec![]);
    }
    for i in 0..10 {
        let on = if i > 3 { On::Wool } else { On::Nothing };
        let turned = if i < 8 { [1, 0, -1, 0][i as usize % 4] } else { 0 };
        p.add(7, Pose { turned, on, tall: -1, foot: i % 3 - 1, with: Some((Thing::Wool(i, 1), (held, ground))), ..HAPPY }, vec![]);
    }
    // It was not me.
    let caught = Pose { on: On::Wool, eye: Eye::Shiny, with: lies(held, 1), ..CALM };
    p.add(36, Pose { mouth: Mouth::Small, ..caught }, vec![]);
    p.add(9, Pose { eye: Eye::Shut, mouth: Mouth::Small, ..caught }, vec![]);
    p.add(26, Pose { mouth: Mouth::Small, look: 1, ..caught }, vec![]);
    p.add(9, Pose { twitch: 1, look: 1, ..caught }, vec![]);
    p.love(0, 6, |_| None);
    let from = p.steps.len() - 6;
    for (_, pose, _) in &mut p.steps[from..] {
        (pose.on, pose.with) = (On::Wool, lies(held, 1));
    }
    for i in 0..8 {
        let on = if i < 4 { On::Wool } else { On::Nothing };
        p.add(6, Pose { eye: Eye::Tight, dx: 1 - i % 2 * 2, wag: i % 2, on, with: Some((Thing::Wool(i, 1), (held + i * 2, ground + i))), ..CALM }, vec![]);
    }
}

/// Runs after its own tail.
fn tail(p: &mut Play, _: Animal) {
    // Something moves back there.
    for i in 0..8 {
        let sees = if i > 2 { Pose { eye: Eye::Shiny, look: 1, ..CALM } } else { CALM };
        p.add(10, Pose { wag: i % 2, twitch: (i == 3) as i32, ..sees }, vec![]);
    }
    p.add(24, Pose { eye: Eye::Shiny, mouth: Mouth::Small, look: 1, ..CALM }, vec![]);
    p.hop(1, None);
    let round = |p: &mut Play, time: u32, times: usize| {
        for i in 0..times {
            // It gets off its place a little.
            let to = [1, 1, 0, -1, -1, 0][i / 2 % 6] * p.reach.min(3);
            p.at += (to - p.at).clamp(-1, 1);
            let runs = Pose { turned: [1, 0, -1, 0][i % 4], up: (i % 2) as i32, foot: (i % 3) as i32 - 1, wag: 1, ..CALM };
            p.add(time, Pose { eye: Eye::Shiny, mouth: Mouth::Open, ..runs }, vec![]);
        }
    };
    round(p, 10, 4);
    round(p, 7, 12);
    round(p, 5, 20);
    p.dizzy(16);
    p.add(26, Pose { eye: Eye::Half, mouth: Mouth::Open, tall: -1, ..CALM }, vec![]);
    // There it is again.
    p.add(12, Pose { wag: 1, eye: Eye::Shiny, look: 1, twitch: 1, ..CALM }, vec![]);
    p.add(20, Pose { eye: Eye::Shiny, look: 1, ..CALM }, vec![]);
    round(p, 5, 16);
    p.dizzy(6);
    // Who cares. It pants and wags.
    for i in 0..12 {
        p.add(8, Pose { mouth: Mouth::Open, wag: i % 2, dy: i / 2 % 2, blush: true, ..HAPPY }, vec![]);
    }
}

/// Munches a long piece of bamboo.
fn bamboo(p: &mut Play, _: Animal) {
    p.add(16, Pose { eye: Eye::Shiny, look: 1, twitch: 1, ..CALM }, vec![]);
    p.add(22, Pose { eye: Eye::Shiny, look: 1, ..CALM }, vec![]);
    // It pulls it in from the side.
    let holds = Pose { right: Paw::Cheek, ..CALM };
    for from in [18, 16, 17, 15, 13, 14, 12, 10] {
        let pulls = Pose { look: 1, eye: Eye::Shiny, dx: (from % 3 == 0) as i32, mouth: Mouth::Small, ..CALM };
        p.add(10, Pose { right: Paw::Out, ..pulls }, vec![Air::Bamboo(from, 14)]);
    }
    for i in 0..3 {
        p.add(11, Pose { dy: i % 2, mouth: Mouth::None, eye: Eye::Shiny, ..holds }, vec![Air::Bamboo(10, 14)]);
    }
    for bite in 0..7 {
        let left = 14 - 2 * bite;
        p.add(11, Pose { mouth: Mouth::Open, eye: Eye::Shiny, ..holds }, vec![Air::Bamboo(10, left)]);
        for i in 0..4 {
            let chews = Pose { dy: i % 2, dx: -(i / 2 % 2), mouth: Mouth::None, blush: true, ..HAPPY };
            let rest = if left > 2 { vec![Air::Bamboo(10, left - 2)] } else { vec![] };
            p.add(8, Pose { right: Paw::Cheek, left: if left > 2 { Paw::Down } else { Paw::Cheek }, ..chews }, rest);
        }
    }
    // It pats its belly.
    for i in 0..6 {
        let paws = if i % 2 == 0 { (Paw::Out, Paw::Down) } else { (Paw::Down, Paw::Out) };
        p.add(11, Pose { left: paws.0, right: paws.1, tall: 1, blush: true, ..HAPPY }, vec![]);
    }
    p.love(0, 6, |_| None);
}

/// Rolls head over heels from one end to the other.
fn roll(p: &mut Play, _: Animal) {
    p.add(20, Pose { eye: Eye::Shiny, look: 1, ..CALM }, vec![]);
    p.add(12, Pose { tall: -1, dy: 1, ..HAPPY }, vec![]);
    let ball = Pose { tall: -1, up: 1, ..HAPPY };
    let rolls = |p: &mut Play, to: i32| {
        let way = (to - p.at).signum();
        // It stops on its feet, or on its head when that is said.
        let mut turns = 0;
        while p.at != to || turns % 8 != 0 {
            p.at += (to - p.at).clamp(-2, 2);
            turns += way;
            p.add(6, Pose { roll: turns.div_euclid(2), ..ball }, vec![]);
        }
        p.add(10, Pose { tall: -1, eye: Eye::Shut, ..CALM }, vec![]);
    };
    rolls(p, p.reach);
    p.wave(3);
    // Half way it stays on its back and looks at the world from there.
    p.add(12, Pose { tall: -1, dy: 1, turned: -1, ..HAPPY }, vec![]);
    for i in 1..=6 {
        p.at -= (p.at + p.reach).clamp(0, 2);
        p.add(7, Pose { roll: -(i / 2 + (i > 4) as i32).min(2), ..ball }, vec![]);
    }
    for i in 0..8 {
        let eye = if i < 5 { Eye::Shiny } else { Eye::Happy };
        p.add(13, Pose { roll: 2, eye, foot: i % 2 * 2 - 1, mouth: Mouth::Open, ..ball }, vec![]);
    }
    p.add(8, Pose { roll: 1, ..ball }, vec![]);
    p.add(8, ball, vec![]);
    rolls(p, -p.reach);
    p.dizzy(12);
    p.wave(4);
}

/// Jumps up and down in a puddle, and gets dirty.
fn puddle(p: &mut Play, _: Animal) {
    let mud = Air::Front(&pets::PUDDLE, 1, 16);
    let sees = Pose { eye: Eye::Shiny, ..CALM };
    p.add(14, sees, vec![mud]);
    p.add(24, Pose { mouth: Mouth::Small, dy: 1, ..sees }, vec![mud]);
    // One foot first.
    for foot in [1, 0, 1, 0] {
        p.add(12, Pose { foot, tilt: foot, wag: foot, ..sees }, vec![mud]);
    }
    p.add(26, Pose { mouth: Mouth::Open, ..HAPPY }, vec![mud]);
    for jump in 0..5 {
        let has = |n: usize| if n == 0 { On::Nothing } else { On::Mud(n) };
        let (before, after) = (has(jump), has(jump + 1));
        let glad = Pose { mouth: Mouth::Open, left: Paw::Up, right: Paw::Up, on: before, ..HAPPY };
        p.add(11, Pose { tall: -1, on: before, wag: 1, ..HAPPY }, vec![mud]);
        for up in [2, 4, 4, 2] {
            p.add(7, Pose { up, wag: up / 4, ..glad }, vec![mud]);
        }
        for i in 0..6 {
            let lands = Pose { tall: -((i < 2) as i32), eye: if i < 3 { Eye::Tight } else { Eye::Happy }, on: after, ..CALM };
            p.add(7, lands, vec![Air::Spray(i, Stuff::Mud), mud]);
        }
    }
    for i in 0..6 {
        p.add(12, Pose { on: On::Mud(4), wag: i % 2, dy: i % 2, blush: true, ..HAPPY }, vec![mud]);
    }
    p.shake(12, Stuff::Mud, |i| if i < 9 { On::Mud(4 - i as usize / 3) } else { On::Nothing });
    p.love(0, 5, |_| None);
}

/// Follows its nose until it finds a mushroom.
fn mushroom(p: &mut Play, animal: Animal) {
    // Its nose is near the ground, and moves all the time.
    let sniffs = |step: &mut Step, i: i32| {
        (step.0, step.1.dy, step.1.mouth) = (10, 2 + i % 2, Mouth::None);
        step.1.twitch = if i % 6 == 3 { 1 } else { 0 };
    };
    let smells = |p: &mut Play, way: i32| {
        for i in 0..4 {
            p.add(9, Pose { turned: way, dy: 1 + i % 2, mouth: Mouth::None, ..CALM }, vec![]);
        }
    };
    p.go_as(-p.reach, false, |_| None, sniffs);
    smells(p, -1);
    p.add(20, Pose { eye: Eye::Half, mouth: Mouth::Small, turned: -1, ..CALM }, vec![]);
    let place = 13 + p.reach;
    p.go_as(place - animal.span(1).1, false, |_| None, sniffs);
    smells(p, 1);
    p.hop(1, None);
    // It digs, and out it comes.
    let digs = |i: i32| Pose { turned: 1, dy: 1 + i % 2, foot: i % 2 * 2 - 1, wag: i % 2, ..CALM };
    let out = |rows: usize| Some((Thing::Mushroom(rows), (place, 17 - rows as i32)));
    for i in 0..14 {
        let with = (i > 5).then(|| out((i as usize - 4) / 2).unwrap());
        p.add(8, Pose { eye: Eye::Tight, mouth: Mouth::None, with, ..digs(i) }, vec![Air::Spray(i % 5, Stuff::Mud)]);
    }
    p.add(10, Pose { turned: 1, eye: Eye::Shiny, mouth: Mouth::Open, up: 1, with: out(6), ..CALM }, vec![]);
    p.add(26, Pose { turned: 1, eye: Eye::Shiny, with: out(6), ..CALM }, vec![]);
    p.love(1, 5, |_| out(6));
    // Bit by bit it is gone.
    for rows in [6, 4, 2] {
        p.add(12, Pose { turned: 1, mouth: Mouth::Open, dy: 1, with: out(rows), ..CALM }, vec![]);
        for i in 0..4 {
            let with = if rows > 2 { out(rows - 2) } else { None };
            p.add(9, Pose { turned: 1, mouth: Mouth::None, dy: i % 2, blush: true, with, ..HAPPY }, vec![]);
        }
    }
}

/// A frog drops in. It puts up its paws to look big, but the frog does not mind.
fn frog(p: &mut Play, _: Animal) {
    let (x, ground) = (p.at + 13, 11);
    let sits = |frog| Some((Thing::Frog(frog), (x, ground)));
    p.add(16, CALM, vec![]);
    for y in [-6, -2, 2, 7] {
        p.add(6, Pose { with: Some((Thing::Frog(Frog::Jumps), (x, y))), ..CALM }, vec![]);
    }
    p.add(20, Pose { look: 1, with: sits(Frog::Sits), ..CALM }, vec![]);
    p.add(20, Pose { look: 1, eye: Eye::Shiny, mouth: Mouth::Small, twitch: 1, with: sits(Frog::Sits), ..CALM }, vec![]);
    let big = Pose { tall: 1, left: Paw::Up, right: Paw::Up, eye: Eye::Shiny, mouth: Mouth::Open, ..CALM };
    for round in 0..2 {
        // Up go its paws, and it sways to and fro.
        for up in [1, 2, 1] {
            p.add(7, Pose { up, tall: 0, with: sits(Frog::Sits), ..big }, vec![]);
        }
        for i in 0..8 {
            p.add(11, Pose { dx: [-1, 0, 1, 0][i % 4], foot: [-1, 0, 1, 0][i % 4], with: sits(Frog::Sits), ..big }, vec![]);
        }
        // It only says what frogs say.
        for frog in [Frog::Croaks, Frog::Sits, Frog::Croaks, Frog::Sits] {
            let waits = Pose { look: 1, mouth: Mouth::Small, eye: if round == 0 { Eye::Shiny } else { Eye::Open }, ..big };
            p.add(16, Pose { with: sits(frog), ..waits }, vec![]);
        }
    }
    // One jump, and it sits on its head.
    let down = Pose { eye: Eye::Shiny, mouth: Mouth::Small, ..CALM };
    p.add(24, Pose { look: 1, with: sits(Frog::Sits), ..down }, vec![]);
    let top = (p.at + 4, 0);
    for (x, y) in [(x - 2, 6), (x - 4, 1), (x - 6, -3), (top.0 + 1, -3)] {
        p.add(7, Pose { with: Some((Thing::Frog(Frog::Jumps), (x, y))), ..down }, vec![]);
    }
    for i in 0..10 {
        let frog = if i % 4 == 2 { Frog::Croaks } else { Frog::Sits };
        let pose = if i < 3 { Pose { mouth: Mouth::None, eye: Eye::Open, ..CALM } } else { Pose { blush: true, ..HAPPY } };
        p.add(16, Pose { with: Some((Thing::Frog(frog), top)), ..pose }, vec![]);
    }
    for (x, y) in [(2, -4), (4, -7), (6, -10)] {
        p.add(8, Pose { look: 1, eye: Eye::Shiny, with: Some((Thing::Frog(Frog::Jumps), (top.0 + x, y))), ..CALM }, vec![]);
    }
    p.wave(5);
}

/// Snow falls. It catches a flake, and gets a cap of snow.
fn snow(p: &mut Play, _: Animal) {
    let mut n = 0;
    let mut falls = |p: &mut Play, time: u32, pose: Pose| {
        n += 1;
        p.add(time, pose, vec![Air::Flakes(n % 20)]);
    };
    for i in 0..8 {
        let sees = if i > 2 { Pose { eye: Eye::Shiny, look: [0, 1, 1, -1, -1][i as usize % 5], ..CALM } } else { CALM };
        falls(p, 11, sees);
    }
    // It opens its beak, jumps, and has one.
    for to in [4, -4] {
        let to = to.clamp(-p.reach, p.reach);
        while p.at != to {
            let way = (to - p.at).signum();
            p.at += way;
            falls(p, 9, Pose { turned: way, foot: p.at % 2, dy: p.at.rem_euclid(2), eye: Eye::Shiny, mouth: Mouth::Open, ..CALM });
        }
        falls(p, 10, Pose { tall: -1, eye: Eye::Shiny, ..CALM });
        for up in [2, 3, 3, 1] {
            falls(p, 8, Pose { up, mouth: Mouth::Open, wings: 0, left: Paw::Out, right: Paw::Out, ..HAPPY });
        }
        for i in 0..4 {
            falls(p, 10, Pose { dy: i % 2, mouth: Mouth::None, blush: true, ..HAPPY });
        }
    }
    // It keeps still, and the snow does not stop.
    for i in 0..12 {
        let on = if i < 2 { On::Nothing } else { On::Snow(i / 3) };
        falls(p, 12, Pose { on, eye: if i % 6 == 5 { Eye::Shut } else { Eye::Open }, mouth: Mouth::Small, ..CALM });
    }
    // Brrr.
    for i in 0..10 {
        falls(p, 5, Pose { on: On::Snow(4), eye: Eye::Tight, dx: i % 2, left: Paw::Cheek, right: Paw::Cheek, ..CALM });
    }
    p.shake(12, Stuff::Snow, |i| if i < 6 { On::Snow(4 - i / 2) } else { On::Nothing });
    p.wave(6);
}

/// Slides on its belly from end to end.
fn slide(p: &mut Play, _: Animal) {
    p.add(20, Pose { eye: Eye::Shiny, look: 1, ..CALM }, vec![]);
    for (to, way) in [(p.reach, 1), (-p.reach, -1), (p.reach, 1)] {
        // It flaps, takes a run,
        for i in 0..4 {
            let flaps = if i % 2 == 0 { Paw::Out } else { Paw::Down };
            p.add(8, Pose { turned: way, left: flaps, right: flaps, foot: i % 2 * 2 - 1, eye: Eye::Shiny, ..CALM }, vec![]);
        }
        let run = p.at + way * 6;
        p.go(if way > 0 { run.min(to) } else { run.max(to) }, true, |_| None);
        p.add(6, Pose { turned: way, up: 2, mouth: Mouth::Open, left: Paw::Out, right: Paw::Out, ..HAPPY }, vec![]);
        // and lets go. Towards the end it gets slower.
        let glides = Pose { lying: true, turned: way, eye: Eye::Happy, mouth: Mouth::Open, ..CALM };
        for i in 0.. {
            let left = (to - p.at).abs();
            if left == 0 {
                break;
            }
            p.at += way * if left > 6 { 2 } else { 1 };
            p.add(if left > 3 { 5 } else { 9 }, Pose { breath: i / 3 % 2, ..glides }, vec![Air::Dust(way, i)]);
        }
        for eye in [Eye::Shiny, Eye::Happy] {
            p.add(18, Pose { eye, ..glides }, vec![]);
        }
        p.add(9, Pose { tall: -1, turned: way, ..CALM }, vec![]);
    }
    p.wave(6);
}

/// Eats honey from the pot while a bee looks on.
fn honey(p: &mut Play, _: Animal) {
    let pot = Air::Front(&pets::HONEY, 5, 13);
    let at = p.at;
    // Round and round its head.
    const ROUND: [(i32, i32); 12] =
        [(16, 5), (15, 2), (12, 0), (8, -1), (4, 0), (1, 2), (0, 5), (1, 8), (0, 6), (2, 3), (7, 0), (12, 1)];
    let bee = |i: i32| {
        let (x, y) = ROUND[(i / 2).rem_euclid(12) as usize];
        Some((Thing::Bee(i % 2 == 0), (at + x, y)))
    };
    p.add(20, Pose { eye: Eye::Shiny, mouth: Mouth::Small, ..CALM }, vec![Air::Front(&pets::HONEY, 5, 16)]);
    p.add(14, Pose { eye: Eye::Shiny, tall: 1, mouth: Mouth::Open, ..CALM }, vec![pot]);
    p.add(26, Pose { blush: true, ..HAPPY }, vec![pot]);
    let mut i = -24;
    for lick in 0..4 {
        let on = if lick > 0 { On::Honey } else { On::Nothing };
        // The bee comes after the second one.
        let mut add = |p: &mut Play, pose: Pose, held: Option<i32>| {
            for _ in 0..2 {
                let with = if i < 0 { None } else { bee(i) };
                let mut air = vec![pot];
                air.extend(held.map(|x| Air::Front(&pets::LICK, x, 10)));
                p.add(if i < 0 { 8 } else { 6 }, Pose { with, ..pose }, air);
                i += 1;
            }
        };
        let (dips, licks) = if lick % 2 == 0 {
            (Pose { right: Paw::Out, ..CALM }, Pose { right: Paw::Cheek, ..HAPPY })
        } else {
            (Pose { left: Paw::Out, ..CALM }, Pose { left: Paw::Cheek, ..HAPPY })
        };
        let side = if lick % 2 == 0 { 13 } else { 3 };
        add(p, Pose { dy: 1, on, ..dips }, None);
        add(p, Pose { mouth: Mouth::Open, on, ..licks }, Some(side));
        add(p, Pose { mouth: Mouth::Open, on, ..licks }, Some((side + 8) / 2 + (lick % 2 == 0) as i32));
        for dy in [1, 0, 1] {
            add(p, Pose { mouth: Mouth::None, dy, blush: true, on: On::Honey, ..licks }, None);
        }
    }
    // It sits down on its nose.
    let nose = (at + 8, 7);
    for (n, (x, y)) in [(12, 1), (11, 3), (10, 5), (8, 7)].into_iter().enumerate() {
        let with = Some((Thing::Bee(n % 2 == 0), (at + x, y)));
        p.add(9, Pose { eye: Eye::Shiny, mouth: Mouth::Small, on: On::Honey, with, ..CALM }, vec![pot]);
    }
    for n in 0..6 {
        let eye = if n < 4 { Eye::Half } else { Eye::Happy };
        p.add(12, Pose { eye, mouth: Mouth::None, on: On::Honey, with: Some((Thing::Bee(n % 3 == 0), nose)), ..CALM }, vec![pot]);
    }
    for n in 1..7 {
        let with = Some((Thing::Bee(n % 2 == 0), (nose.0 + 2 * n, nose.1 - 2 * n)));
        p.add(8, Pose { look: 1, eye: Eye::Shiny, on: On::Honey, with, ..CALM }, vec![pot]);
    }
    p.add(12, Pose { tall: 1, on: On::Honey, ..HAPPY }, vec![Air::Front(&pets::HONEY, 5, 16)]);
    // It wipes its mouth.
    for n in 0..4 {
        let on = if n < 2 { On::Honey } else { On::Nothing };
        p.add(10, Pose { left: Paw::Cheek, right: Paw::Cheek, dx: n % 2, on, ..HAPPY }, vec![]);
    }
    p.love(0, 6, |_| None);
}

/// Juggles its shell and two stones, until one falls on its head.
fn juggle(p: &mut Play, _: Animal) {
    p.add(20, Pose { eye: Eye::Shiny, ..CALM }, vec![]);
    p.add(12, Pose { eye: Eye::Shiny, tall: -1, left: Paw::Out, right: Paw::Out, ..CALM }, vec![]);
    for i in 0..60 {
        let paws = if i / 2 % 2 == 0 { (Paw::Up, Paw::Out) } else { (Paw::Out, Paw::Up) };
        // Its eyes follow, and it gets faster and steps about.
        let look = [-1, -1, 0, 1, 1, 0][i as usize / 2 % 6];
        let (eye, mouth) = if i < 28 { (Eye::Shiny, Mouth::Small) } else { (Eye::Happy, Mouth::Open) };
        let foot = if i < 28 { 0 } else { [-1, 0, 1, 0][i as usize / 2 % 4] };
        p.add(if i < 28 { 7 } else { 5 }, Pose { left: paws.0, right: paws.1, look, eye, mouth, foot, ..CALM }, vec![Air::Juggle(i % 12)]);
    }
    // One comes down where it should not.
    let hit = |y: i32| vec![Air::Front(&pets::STONE, 7, y)];
    let up = Pose { left: Paw::Up, right: Paw::Up, eye: Eye::Shiny, mouth: Mouth::Open, ..CALM };
    for y in [0, 2, 4] {
        p.add(6, up, hit(y));
    }
    p.add(9, Pose { tall: -1, dy: 1, eye: Eye::Tight, mouth: Mouth::Small, ..CALM }, hit(6));
    for (x, y) in [(10, 3), (13, 2), (16, 5), (18, 10), (18, 14)] {
        p.add(6, Pose { eye: Eye::Tight, mouth: Mouth::Small, ..CALM }, vec![Air::Front(&pets::STONE, x, y)]);
    }
    p.dizzy(12);
    // It rubs the place, and still has its shell.
    for i in 0..6 {
        p.add(9, Pose { left: if i % 2 == 0 { Paw::Up } else { Paw::Cheek }, eye: Eye::Tight, dx: i % 2, ..CALM }, vec![]);
    }
    p.love(0, 6, |_| None);
}

/// Runs after a butterfly, until that sits down on it.
fn butterfly(p: &mut Play, animal: Animal) {
    let (reach, left, right) = (p.reach, animal.span(-1), animal.span(1));
    // How far left and right it flies, and how it flutters.
    let (lo, hi) = (2 - reach, 11 + reach);
    let mut beat = 0;
    let mut fly = |x: i32, y: i32| {
        beat += 1;
        Some((Thing::Butterfly(beat % 2 == 0), (x, y + [0, -1, -1, 0, 1, 1][beat % 6])))
    };
    // It comes floating in from above, and the pet sees it.
    for i in 0..12 {
        let with = fly(hi - [0, 1, 2, 2, 1, 0][i as usize % 6], (i - 6).min(3));
        let sees = if i > 4 { Pose { eye: Eye::Shiny, look: 1, twitch: (i == 6) as i32, ..CALM } } else { CALM };
        p.add(10, Pose { with, ..sees }, vec![]);
    }
    let with = fly(hi, 2);
    p.hop(1, with);
    // There, and it flies away over the pet, to the other end.
    p.go(hi + 2 - right.1, true, |_| fly(hi, 3));
    let jump = Pose { turned: 1, mouth: Mouth::Open, left: Paw::Up, right: Paw::Up, hop: 1, ..CALM };
    for (time, up, x, y) in [(9, 0, 0, 2), (8, 1, 1, 1), (10, 2, 3, 0), (8, 1, 5, 0)] {
        p.add(time, Pose { up, tall: -((up == 0) as i32), with: fly(hi - x, y), ..jump }, vec![]);
    }
    let mut x = hi - 5;
    for _ in 0..4 {
        x = (x - 2).max(lo);
        p.add(8, Pose { eye: Eye::Shiny, look: -1, with: fly(x, 1), ..CALM }, vec![]);
    }
    p.go(lo + 5 - left.0, true, |_| {
        x = (x - 3).max(lo);
        fly(x, 2)
    });
    while x > lo {
        x = (x - 2).max(lo);
        p.add(8, Pose { eye: Eye::Shiny, look: -1, with: fly(x, 2), ..CALM }, vec![]);
    }
    for (time, up, y) in [(9, 0, 2), (8, 1, 0), (10, 2, -3), (8, 1, -6)] {
        p.add(time, Pose { up, turned: -1, tall: -((up == 0) as i32), with: fly(lo, y), ..jump }, vec![]);
    }
    // Where did it go?
    for look in [1, -1] {
        p.add(28, Pose { look, mouth: Mouth::Small, ..CALM }, vec![]);
    }
    // It sits down on the pet, which holds its breath.
    let top = (p.at + animal.top().0, animal.top().1);
    for i in 0..6 {
        let with = Some((Thing::Butterfly(i % 2 == 0), (top.0 + [3, 2, 1, 1, 0, 0][i as usize], top.1 - 5 + i)));
        p.add(10, Pose { eye: Eye::Shiny, mouth: Mouth::Small, with, ..CALM }, vec![]);
    }
    for i in 0..9 {
        let with = Some((Thing::Butterfly(i % 2 == 0), top));
        let mouth = if i > 3 { Mouth::Smile } else { Mouth::Small };
        p.add(16, Pose { blush: true, mouth, with, ..HAPPY }, vec![]);
    }
    for i in 1..6 {
        let with = Some((Thing::Butterfly(i % 2 == 0), (top.0 + i, top.1 - 2 * i)));
        p.add(10, Pose { eye: Eye::Shiny, mouth: Mouth::Open, look: 1, with, ..CALM }, vec![]);
    }
    p.wave(6);
}

/// Kicks a ball from one end of the bar to the other.
fn ball(p: &mut Play, animal: Animal) {
    let (reach, left, right) = (p.reach, animal.span(-1), animal.span(1));
    // Where it lies at each end, and the pet beside it.
    let (lo, hi, ground) = (1 - reach, 14 + reach, 12);
    for (i, high) in FALL.into_iter().enumerate() {
        let sees = if i > 2 { Pose { eye: Eye::Shiny, look: 1, ..CALM } } else { CALM };
        p.add(6, Pose { with: Some((Thing::Ball(i as i32 / 3), (hi, ground - high))), ..sees }, vec![]);
    }
    let lies = |x| Some((Thing::Ball(3), (x, ground)));
    p.hop(1, lies(hi));
    p.go(hi - right.1, true, |_| lies(hi));
    for (ends, way) in [((hi, lo), 1), ((lo, hi), -1)] {
        let kick = Pose { turned: way, eye: Eye::Shiny, ..CALM };
        p.add(10, Pose { tall: -1, with: lies(ends.0), ..kick }, vec![]);
        // The pet looks after it, and then runs.
        let mut t = 0.0;
        let mut flies = |by: f32| {
            t = f32::min(t + by, 1.0);
            (t < 1.0, Some((Thing::Ball(3 - way * (t * 8.0) as i32), throw(ends, (ground, 11), t))))
        };
        for i in 0..4 {
            let turned = if i < 2 { way } else { -way };
            p.add(7, Pose { turned, up: (i == 0) as i32, mouth: Mouth::Open, foot: way, with: flies(0.09).1, ..kick }, vec![]);
        }
        p.go(if way > 0 { ends.1 + 5 - left.0 } else { ends.1 - right.1 }, true, |_| flies(0.06).1);
        // It is there before the ball.
        while let (true, with) = flies(0.06) {
            p.add(7, Pose { turned: -way, mouth: Mouth::Small, with, ..kick }, vec![]);
        }
    }
    p.love(1, 5, |_| lies(hi));
    // One last kick, up and away.
    p.add(10, Pose { turned: 1, tall: -1, with: lies(hi), ..HAPPY }, vec![]);
    for i in 1..7 {
        let with = Some((Thing::Ball(3 - i), (hi - i, ground - 4 * i)));
        p.add(6, Pose { turned: 1, up: (i < 3) as i32, mouth: Mouth::Open, with, ..HAPPY }, vec![]);
    }
    p.wave(6);
}

/// Eats a strawberry.
fn berry(p: &mut Play, animal: Animal) {
    let (lo, ground, left) = (1 - p.reach, 11, animal.span(-1));
    for (i, high) in FALL.into_iter().enumerate() {
        let sees = if i > 2 { Pose { eye: Eye::Shiny, look: -1, ..CALM } } else { CALM };
        p.add(6, Pose { with: Some((Thing::Berry(0), (lo, ground - high))), ..sees }, vec![]);
    }
    let lies = |eaten| Some((Thing::Berry(eaten), (lo, ground)));
    p.hop(-1, lies(0));
    p.go(lo + 5 - left.0, true, |_| lies(0));
    let eats = Pose { turned: -1, ..CALM };
    // It smells good.
    for i in 0..4 {
        p.add(12, Pose { eye: Eye::Shiny, mouth: Mouth::Small, dy: i % 2, with: lies(0), ..eats }, vec![]);
    }
    for bite in 0..3 {
        p.add(13, Pose { mouth: Mouth::Open, dy: 1, with: lies(bite), ..eats }, vec![]);
        for i in 0..4 {
            let mouth = if i % 2 == 0 { Mouth::None } else { Mouth::Small };
            p.add(9, Pose { mouth, dy: i % 2, blush: true, with: lies(bite + 1), ..HAPPY }, vec![]);
        }
    }
    p.love(0, 6, |_| None);
}

/// Finds a hive and licks up what drips from it, until the bees come home.
fn hive(p: &mut Play, animal: Animal) {
    let hi = 13 + p.reach;
    let hangs = |y: i32, drop: Option<i32>| Some((Thing::Hive(drop), (hi, y)));
    for i in 0..10 {
        let sees = if i > 4 { Pose { eye: Eye::Shiny, look: 1, twitch: (i == 6) as i32, ..CALM } } else { CALM };
        p.add(8, Pose { with: hangs((2 * i - 10).min(0), None), ..sees }, vec![]);
    }
    p.hop(1, hangs(0, None));
    p.go(hi + 1 - animal.span(1).1, true, |_| hangs(0, None));
    // Drop by drop, and each time it has more of it on its face.
    let eats = Pose { turned: 1, ..CALM };
    for n in 0..4 {
        let on = if n > 0 { On::Honey } else { On::Nothing };
        for drop in 0..5 {
            let mouth = if drop < 2 { Mouth::Small } else { Mouth::Open };
            // Seen from the other side, this is the paw in front.
            let left = if drop < 2 { Paw::Down } else { Paw::Out };
            p.add(8, Pose { eye: Eye::Shiny, mouth, on, left, with: hangs(0, Some(drop)), ..eats }, vec![]);
        }
        for i in 0..4 {
            let chews = Pose { turned: 1, mouth: Mouth::None, dy: i % 2, blush: true, on: On::Honey, ..HAPPY };
            p.add(8, Pose { with: hangs(0, None), ..chews }, vec![]);
        }
    }
    // It shakes it for more.
    for i in 0..8 {
        let with = Some((Thing::Hive(None), (hi + i % 2, 0)));
        let shakes = Pose { turned: 1, tall: 1, dx: i % 2, eye: Eye::Shiny, mouth: Mouth::Open, on: On::Honey, ..CALM };
        p.add(7, Pose { left: Paw::Up, right: Paw::Up, with, ..shakes }, vec![]);
    }
    for y in 1..6 {
        p.add(7, Pose { eye: Eye::Shiny, mouth: Mouth::Small, on: On::Honey, look: 1, with: hangs(-2 * y, None), ..CALM }, vec![]);
    }
    p.add(20, Pose { eye: Eye::Shiny, mouth: Mouth::Small, on: On::Honey, ..CALM }, vec![]);
    // Whose honey was that?
    let mut beat = 0;
    let mut swarm = |x: i32, y: i32| {
        beat += 1;
        Some((Thing::Swarm(beat % 2 == 0), (x, y + [0, -1, 0, 1][beat % 4])))
    };
    let from = p.at + 14;
    for y in [-5, -2, 1, 2, 2, 2] {
        p.add(8, Pose { eye: Eye::Shiny, mouth: Mouth::Open, on: On::Honey, look: 1, with: swarm(from, y), ..CALM }, vec![]);
    }
    for (to, way) in [(-p.reach, -1), (p.reach.min(8), 1)] {
        // They stay close behind it.
        let behind = |at: i32| if way < 0 { at + 15 } else { at - 4 };
        let mut x = if way < 0 { from } else { -p.reach + 12 };
        p.go_as(to, true, |at| {
            x += (behind(at) - x).clamp(-3, 3);
            swarm(x, 2)
        }, |step, _| step.1.on = On::Honey);
        if way < 0 {
            for i in 0..2 {
                let x = -p.reach + [14, 12][i];
                p.add(8, Pose { eye: Eye::Tight, mouth: Mouth::Open, on: On::Honey, with: swarm(x, -2), ..CALM }, vec![]);
            }
        }
    }
    // It makes itself small, and they fly off.
    let at = p.at;
    let hides = Pose { tall: -1, dy: 1, eye: Eye::Tight, mouth: Mouth::Small, left: Paw::Cheek, right: Paw::Cheek, on: On::Honey, ..CALM };
    for x in [-1, 2, 5, 8, 10, 8, 5, 3] {
        p.add(9, Pose { with: swarm(at + x, 0), ..hides }, vec![]);
    }
    for i in 1..5 {
        p.add(8, Pose { with: swarm(at + 3 + 2 * i, -2 * i), ..hides }, vec![]);
    }
    for look in [-1, 1] {
        p.add(22, Pose { eye: Eye::Shiny, mouth: Mouth::Small, on: On::Honey, look, ..CALM }, vec![]);
    }
    // It was worth it.
    p.love(0, 6, |_| None);
    let from = p.steps.len() - 6;
    p.steps[from..].iter_mut().for_each(|step| step.1.on = On::Honey);
}

/// Pops soap bubbles.
fn bubbles(p: &mut Play, animal: Animal) {
    for (n, to) in [p.reach, -p.reach, 0].into_iter().enumerate() {
        let x = to + animal.top().0 + 1;
        let look = (to - p.at).signum();
        let mut y = 17;
        let mut rises = || {
            y = (y - 1).max(1);
            (y, Some((Thing::Bubble((y < 12) as usize), (x + [0, 0, 1, 1][y as usize / 2 % 4], y))))
        };
        for _ in 0..4 {
            p.add(8, Pose { eye: Eye::Shiny, look, with: rises().1, ..CALM }, vec![]);
        }
        p.go(to, true, |_| rises().1);
        loop {
            let (y, with) = rises();
            p.add(8, Pose { eye: Eye::Shiny, mouth: Mouth::Small, with, ..CALM }, vec![]);
            if y == 1 {
                break;
            }
        }
        let jump = Pose { mouth: Mouth::Open, left: Paw::Up, right: Paw::Up, hop: 1, ..CALM };
        p.add(10, Pose { tall: -1, eye: Eye::Shiny, with: Some((Thing::Bubble(1), (x, 1))), ..CALM }, vec![]);
        p.add(7, Pose { up: 1, with: Some((Thing::Bubble(1), (x, 0))), ..jump }, vec![]);
        for up in [2, 1] {
            p.add(8, Pose { up, eye: Eye::Shut, with: Some((Thing::Bubble(2), (x, 0))), ..jump }, vec![]);
        }
        if n == 0 {
            // So that is what they do.
            p.add(30, Pose { eye: Eye::Shiny, mouth: Mouth::Small, tall: -1, ..CALM }, vec![]);
        }
        p.wave(3);
    }
    p.love(0, 5, |_| None);
}

/// A duckling comes to see it, and they go for a walk.
fn duckling(p: &mut Play, animal: Animal) {
    let (reach, left, right) = (p.reach, animal.span(-1), animal.span(1));
    let ground = 10;
    let mut foot = 0;
    let mut duck = |way: i32, x: i32| {
        foot += 1;
        Some((Thing::Duckling(way, foot % 2 == 0), (x, ground)))
    };
    // It comes in from the right, up to the pet.
    let (out, near) = (reach + 24, p.at + right.1 + 1);
    for (i, x) in (near..=out).rev().enumerate() {
        let sees = if i > 5 { Pose { turned: 1, eye: Eye::Shiny, twitch: (i == 7) as i32, ..CALM } } else { CALM };
        p.add(8, Pose { with: duck(-1, x), ..sees }, vec![]);
    }
    p.love(1, 6, |i| Some((Thing::Duckling(-1, false), (near, ground - i % 2))));
    // It follows the pet, and then the pet follows it.
    p.go(-reach, false, |at| duck(-1, at + left.1 + 1));
    let behind = p.at + left.1 + 1;
    for i in 0..4 {
        let with = Some((Thing::Duckling(-1, false), (behind, ground - i % 2)));
        p.add(14, Pose { turned: 1, blush: true, mouth: Mouth::Open, wag: i % 2, with, ..HAPPY }, vec![]);
    }
    let ahead = behind.max(p.at + right.1 + 1);
    for x in behind..ahead {
        p.add(8, Pose { turned: 1, with: duck(1, x), ..CALM }, vec![]);
    }
    p.go(4, false, |at| duck(1, at + right.1 + 1));
    for (i, x) in (p.at + right.1 + 2..=out).enumerate() {
        let paw = if i / 2 % 2 == 0 { Paw::Up } else { Paw::Wave };
        p.add(8, Pose { turned: 1, right: paw, left: paw, mouth: Mouth::Open, with: duck(1, x), ..HAPPY }, vec![]);
    }
}
