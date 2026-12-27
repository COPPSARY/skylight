//! What each pet is like: what it does while it sits there awake, how it is
//! glad, how it sleeps, dances, cheers and sulks.

use super::play::{Play, Step};
use crate::pets::{self, Air, Animal, Eye, Item, Mouth, On, Paw, Pose, Stuff, CALM, HAPPY};

/// What it does while it sits there awake, each in its own way.
fn habit(animal: Animal) -> Vec<Step> {
    let mut p = Play::new(0, 0);
    let mut add = |time, pose| p.add(time, pose, vec![]);
    match animal {
        // Nothing can hurry it, whatever its orange does.
        Animal::Capybara => {
            add(50, Pose { eye: Eye::Half, ..CALM });
            for tilt in [1, 0, -1, 0, 1, 0] {
                add(14, Pose { tilt, eye: Eye::Shut, ..CALM });
            }
            add(40, Pose { eye: Eye::Half, ..CALM });
            // An ear, and that is all.
            for twitch in [1, 0, 1, 0] {
                add(9, Pose { twitch, ..CALM });
            }
        }
        // Its tail does not keep still, nor do its ears.
        Animal::Fox => {
            for i in 0..8 {
                add(9, Pose { wag: [1, 0, -1, 0][i % 4], twitch: [0, 1, 0, -1][i / 2], look: 1, ..CALM });
            }
            add(24, Pose { eye: Eye::Half, wag: 1, ..CALM });
            // It hears something, and has its head on one side.
            for look in [-1, 1] {
                add(12, Pose { look, tall: 1, eye: Eye::Shiny, twitch: look, ..CALM });
                add(26, Pose { look, lean: look, dx: look, eye: Eye::Shiny, mouth: Mouth::Small, ..CALM });
            }
        }
        // It turns its head all the way round.
        Animal::Owl => {
            for (time, face) in [(9, 2), (9, 5), (9, 7), (30, 9), (9, -7), (9, -5), (9, -2), (24, 0)] {
                add(time, Pose { face, ..CALM });
            }
            for wings in [2, 3, 2, 0] {
                add(9, Pose { wings, ..HAPPY });
            }
            add(10, Pose { eye: Eye::Tight, ..CALM });
            add(26, Pose { eye: Eye::Shiny, tall: 1, ..CALM });
        }
        // It washes behind its ears.
        Animal::Cat => {
            for left in [Paw::Cheek, Paw::Up, Paw::Cheek, Paw::Up, Paw::Cheek, Paw::Cheek] {
                add(14, Pose { left, dy: (left == Paw::Cheek) as i32, mouth: if left == Paw::Up { Mouth::Small } else { Mouth::Open }, ..HAPPY });
            }
            add(20, Pose { wag: 1, ..CALM });
            // The tail goes slowly to and fro.
            for i in 0..8 {
                add(13, Pose { wag: [0, 1, 0, -1][i % 4], eye: Eye::Half, look: if i < 4 { -1 } else { 1 }, ..CALM });
            }
        }
        // It pants and wags its tail.
        Animal::Dog => {
            for i in 0..14 {
                add(8, Pose { mouth: Mouth::Open, dy: i / 2 % 2, wag: i % 2, eye: Eye::Shiny, ..CALM });
            }
            // Is that for me?
            for look in [-1, 1] {
                add(30, Pose { look, dx: look, lean: look, eye: Eye::Shiny, mouth: Mouth::Small, wag: 1, ..CALM });
            }
        }
        // It rocks from side to side, and scratches its belly.
        Animal::Panda => {
            for i in 0..4 {
                let side = 1 - i % 2 * 2;
                add(16, Pose { dx: side, lean: side, foot: side, ..HAPPY });
                add(9, HAPPY);
            }
            for i in 0..4 {
                add(9, Pose { right: if i % 2 == 0 { Paw::Out } else { Paw::Down }, ..CALM });
            }
            // It falls asleep while it sits, nearly.
            for (time, dy, eye) in [(22, 0, Eye::Half), (22, 1, Eye::Shut), (26, 2, Eye::Shut), (9, 0, Eye::Shiny), (26, 0, Eye::Shiny)] {
                add(time, Pose { dy, eye, ..CALM });
            }
        }
        // Its nose is always at work.
        Animal::Pig => {
            for i in 0..10 {
                add(7, Pose { dy: i % 2, twitch: [0, 0, 1, 0, 0, 0, -1, 0, 0, 0][i as usize], mouth: Mouth::None, eye: Eye::Shiny, ..CALM });
            }
            add(20, Pose { wag: 1, ..HAPPY });
            // The curl of its tail goes round.
            for i in 0..10 {
                add(8, Pose { wag: i % 2, dx: (i / 2 % 2) as i32, eye: Eye::Shiny, ..CALM });
            }
        }
        // It gets up to see better.
        Animal::RedPanda => {
            for look in [-1, 1, -1] {
                add(26, Pose { tall: 1, look, left: Paw::Out, right: Paw::Out, eye: Eye::Shiny, mouth: Mouth::Small, ..CALM });
            }
            add(12, Pose { tall: -1, ..CALM });
            // It has seen its own tail, and holds on to it.
            for i in 0..8 {
                add(11, Pose { look: 1, right: if i % 2 == 0 { Paw::Out } else { Paw::Down }, wag: i % 2, eye: Eye::Shiny, ..CALM });
            }
        }
        // It flaps, from one foot to the other.
        Animal::Penguin => {
            for i in 0..10 {
                let flaps = if i % 2 == 0 { Paw::Out } else { Paw::Down };
                add(9, Pose { left: flaps, right: flaps, foot: [-1, 0, 1, 0][i % 4], dx: [-1, 0, 1, 0][i % 4], ..CALM });
            }
            // It bows, as penguins do.
            for (time, dy, tall) in [(14, 2, 0), (20, 2, 0), (12, 0, 1), (26, 0, 1)] {
                add(time, Pose { dy, tall, mouth: if tall > 0 { Mouth::Open } else { Mouth::Smile }, ..HAPPY });
            }
        }
        // It rubs its eyes, as it could always sleep.
        Animal::Bear => {
            for i in 0..6 {
                add(12, Pose { left: Paw::Cheek, right: Paw::Cheek, eye: Eye::Shut, dy: i % 2, mouth: Mouth::Small, ..CALM });
            }
            add(28, Pose { mouth: Mouth::Yawn, eye: Eye::Shut, ..CALM });
            // It scratches its back, and that is good.
            for i in 0..10 {
                add(8, Pose { dx: i % 2, tall: i % 2, left: Paw::Up, foot: i % 2, ..HAPPY });
            }
        }
        // It rubs its cheeks until they are dry.
        Animal::Otter => {
            for i in 0..12 {
                add(6, Pose { left: Paw::Cheek, right: Paw::Cheek, dx: i % 2, blush: i > 5, ..HAPPY });
            }
            // It turns its shell over and over.
            for i in 0..8 {
                add(14, Pose { dy: i % 2, look: [-1, 1][i as usize / 4], tilt: i % 2, eye: Eye::Shiny, ..CALM });
            }
        }
    }
    p.steps
}

/// It breathes and blinks, and has its habits.
pub fn awake(animal: Animal) -> Vec<Step> {
    let still = |time, pose| (time, pose, vec![]);
    let blink = [(5, Eye::Half), (8, Eye::Shut), (5, Eye::Half)].map(|(time, eye)| still(time, Pose { eye, ..CALM }));
    let mut all = vec![still(45, CALM), still(38, Pose { dy: 1, ..CALM }), still(40, CALM)];
    all.extend(blink.clone());
    all.push(still(28, CALM));
    all.extend(habit(animal));
    all.extend(blink);
    all
}

/// Someone points at it. Hearts, and what it does for joy.
pub fn glad(animal: Animal) -> Vec<Step> {
    let mut p = Play::new(0, 0);
    p.add(12, Pose { eye: Eye::Shiny, mouth: Mouth::Open, tall: 1, hop: 1, ..CALM }, vec![]);
    p.add(8, Pose { tall: -1, blush: true, ..HAPPY }, vec![]);
    let glad = Pose { blush: true, mouth: Mouth::Open, ..HAPPY };
    // A large heart on one side, then a small one on the other.
    let hearts = |i: i32| -> Vec<Air> {
        let all = [(0, true), (5, false), (10, true), (15, false)].into_iter().filter_map(|(from, near)| {
            let (age, large) = (i - from, if near { 2 } else { 1 });
            (0..7).contains(&age).then(|| Air::Heart(near, i % 2, if near { 6 - age } else { 8 - age }, age.min(large) as usize))
        });
        all.collect()
    };
    for i in 0..22 {
        let (odd, sway) = (i % 2, [-1, 0, 1, 0][i as usize % 4]);
        let mut air = hearts(i);
        let pose = match animal {
            // It only shuts its eyes. Its orange jumps for it.
            Animal::Capybara => {
                let hop = [0, 1, 2, 2, 1, 0][i as usize % 6];
                Pose { hop, tilt: sway, dy: (i / 3) % 2, mouth: Mouth::Smile, ..glad }
            }
            // It cannot keep its tail or its feet still.
            Animal::Fox => Pose { wag: odd * 2 - 1, foot: sway, up: (i % 4 == 1) as i32, turned: [0, 0, 1, 1, 0, 0, -1, -1][i as usize / 2 % 8], ..glad },
            // It opens its wings.
            Animal::Owl => Pose { wings: [1, 2, 3, 2][i as usize % 4], up: [1, 1, 0, 0][i as usize % 4], face: [0, 1, 2, 1, 0, -1, -2, -1][i as usize / 2 % 8], ..glad },
            // It rubs its head on you, and purrs.
            Animal::Cat => {
                let rub = [0, 1, 2, 2, 1, 0, -1, -2, -2, -1][i as usize / 2 % 10];
                Pose { dx: rub, lean: rub.signum(), dy: 1, wag: rub.signum(), mouth: Mouth::Smile, ..glad }
            }
            // It jumps up at you.
            Animal::Dog => {
                let up = [0, 2, 3, 2][i as usize % 4];
                Pose { up, tall: -((up == 0) as i32), wag: odd, eye: if i % 8 < 4 { Eye::Shiny } else { Eye::Happy }, ..glad }
            }
            // It turns a somersault.
            Animal::Panda if (2..10).contains(&i) => Pose { roll: i / 2 % 4, up: 1, tall: -1, ..glad },
            Animal::Panda => Pose { left: Paw::Up, right: Paw::Up, dx: sway, foot: sway, ..glad },
            // It twirls on its toes.
            Animal::Pig => Pose { turned: [0, 1, 0, -1][i as usize / 2 % 4], up: odd, wag: odd, left: Paw::Out, right: Paw::Out, ..glad },
            // It is shy, and looks out from behind its paws.
            Animal::RedPanda => {
                let peeps = (8..14).contains(&i) || i > 18;
                let eye = if peeps { Eye::Shiny } else { Eye::Tight };
                Pose { left: Paw::Cheek, right: Paw::Cheek, eye, dy: 1 - peeps as i32, dx: if peeps { 0 } else { sway }, mouth: Mouth::Smile, wag: odd, ..glad }
            }
            // It flaps from one foot to the other.
            Animal::Penguin => {
                let flaps = if odd == 0 { Paw::Out } else { Paw::Up };
                Pose { left: flaps, right: flaps, dx: sway, foot: sway, tall: odd, ..glad }
            }
            // It hugs you.
            Animal::Bear => {
                let paws = if i % 11 < 4 { Paw::Out } else { Paw::Cheek };
                Pose { left: paws, right: paws, tall: (i % 11 < 4) as i32, dx: if i % 11 < 4 { 0 } else { sway }, ..glad }
            }
            // It shows you its best shell.
            Animal::Otter => {
                air.push(Air::Front(&pets::PEARL, 5, [1, 0][odd as usize]));
                Pose { left: Paw::Up, right: Paw::Up, dy: 1, foot: sway, wag: odd, ..glad }
            }
        };
        p.add(10, pose, air);
    }
    p.steps
}

/// It falls asleep. The last step is how it stays.
pub fn asleep(animal: Animal) -> Vec<Step> {
    let mut p = Play::new(0, 0);
    let tired = Pose { mouth: Mouth::Small, ..CALM };
    let shut = Pose { eye: Eye::Shut, mouth: Mouth::None, ..CALM };
    // A yawn first.
    p.add(20, Pose { eye: Eye::Half, ..tired }, vec![]);
    p.add(10, Pose { eye: Eye::Shut, mouth: Mouth::Open, ..CALM }, vec![]);
    p.add(40, Pose { eye: Eye::Shut, mouth: Mouth::Yawn, tall: 1, left: Paw::Out, right: Paw::Out, ..CALM }, vec![]);
    p.add(18, Pose { eye: Eye::Half, dy: 1, ..tired }, vec![]);
    let lies = Pose { lying: true, ..shut };
    // It breathes, and letters float up from there, until it lies still.
    let sleeps = |p: &mut Play, pose: Pose, (x, y): (i32, i32), with: &[Air]| {
        for i in 0..12 {
            let up = i % 6;
            let mut air = with.to_vec();
            air.push(Air::Sleep(x + up % 2, y - up, (up > 2) as usize));
            p.add(20, Pose { breath: i / 2 % 2 * pose.lying as i32, dy: pose.dy + if pose.lying { 0 } else { i / 2 % 2 }, twitch: (i == 8) as i32, ..pose }, air);
        }
        let mut air = with.to_vec();
        air.push(Air::Sleep(x, y - 4, 1));
        p.add(20, pose, air);
    };
    let put = |item: &'static Item, x, y| Air::Front(item, x, y);
    // Something slides in from below, or down on it.
    let slides = |p: &mut Play, pose: Pose, item: &'static Item, x: i32, all: &[i32]| {
        for y in all {
            p.add(8, pose, vec![put(item, x, *y)]);
        }
    };
    match animal {
        // A friend sleeps on its back.
        Animal::Capybara => {
            p.add(24, lies, vec![]);
            slides(&mut p, lies, &pets::DUCK, 0, &[-4, -1, 2, 5, 4, 5]);
            sleeps(&mut p, lies, (15, 5), &[put(&pets::DUCK, 0, 5)]);
        }
        // Curled up, with its tail over its nose.
        Animal::Fox => {
            p.add(16, Pose { turned: 1, tall: -1, ..shut }, vec![]);
            p.add(16, Pose { tall: -1, ..shut }, vec![]);
            p.add(20, lies, vec![]);
            slides(&mut p, lies, &pets::TAIL, 1, &[15, 14]);
            sleeps(&mut p, lies, (15, 5), &[put(&pets::TAIL, 1, 13)]);
        }
        // Birds sleep where they sit, and the moon comes up.
        Animal::Owl => {
            let sits = Pose { dy: 1, ..shut };
            slides(&mut p, sits, &pets::MOON, 0, &[8, 6, 4, 2, 1]);
            sleeps(&mut p, sits, (16, 5), &[put(&pets::MOON, 0, 0)]);
        }
        // In a box, as it is there.
        Animal::Cat => {
            slides(&mut p, Pose { eye: Eye::Shiny, look: -1, ..tired }, &pets::BOX, 0, &[17, 16, 15, 14, 13]);
            p.add(20, Pose { eye: Eye::Half, tall: -1, ..tired }, vec![put(&pets::BOX, 0, 13)]);
            sleeps(&mut p, Pose { tall: -1, ..shut }, (15, 5), &[put(&pets::BOX, 0, 13)]);
        }
        // It dreams of a bone.
        Animal::Dog => {
            p.add(30, lies, vec![]);
            let puffs = [put(&pets::PUFF, 5, 6), put(&pets::PUFF, 7, 4)];
            p.add(22, lies, vec![puffs[0]]);
            p.add(22, Pose { breath: 1, ..lies }, puffs.to_vec());
            for i in 0..12 {
                let runs = Pose { breath: i / 2 % 2, dx: (i % 4 == 3) as i32, twitch: (i % 5 == 4) as i32, mouth: if i > 5 { Mouth::Smile } else { Mouth::None }, ..lies };
                p.add(20, runs, vec![put(&pets::DREAM, 9, 0), puffs[0], puffs[1]]);
            }
            p.add(20, Pose { mouth: Mouth::Smile, ..lies }, vec![put(&pets::DREAM, 9, 0), puffs[0], puffs[1]]);
        }
        // With its arms round its bamboo.
        Animal::Panda => {
            p.add(24, lies, vec![]);
            slides(&mut p, lies, &pets::BAMBOO, 0, &[17, 16, 15]);
            sleeps(&mut p, lies, (15, 5), &[put(&pets::BAMBOO, 0, 14)]);
        }
        // It snores.
        Animal::Pig => {
            p.add(26, lies, vec![]);
            for n in [0, 1, 2, 2, 1, 0, 1, 2, 2, 1, 0, 1, 2] {
                let big = n == 2;
                let pose = Pose { breath: big as i32, mouth: if big { Mouth::Open } else { Mouth::None }, ..lies };
                p.add(20, pose, vec![put(&pets::SNORE[n], 8, [12, 10, 9][n])]);
            }
            p.add(20, lies, vec![put(&pets::SNORE[1], 8, 10)]);
        }
        // Up on a branch, with its paws hanging down.
        Animal::RedPanda => {
            let up = Pose { up: 2, ..lies };
            p.add(10, Pose { up: 2, eye: Eye::Half, ..tired }, vec![put(&pets::BRANCH, 0, 17)]);
            p.add(10, Pose { up: 3, eye: Eye::Half, ..tired }, vec![put(&pets::BRANCH, 0, 16)]);
            p.add(16, Pose { up: 1, eye: Eye::Half, ..tired }, vec![put(&pets::BRANCH, 0, 15)]);
            sleeps(&mut p, up, (15, 4), &[put(&pets::BRANCH, 0, 15)]);
        }
        // With its cap on.
        Animal::Penguin => {
            p.add(26, Pose { on: On::Cap, eye: Eye::Half, ..tired }, vec![]);
            p.add(16, Pose { on: On::Cap, tall: -1, ..shut }, vec![]);
            sleeps(&mut p, Pose { on: On::Cap, ..lies }, (16, 5), &[]);
        }
        // Under a blanket.
        Animal::Bear => {
            p.add(24, lies, vec![]);
            slides(&mut p, lies, &pets::BLANKET, 10, &[17, 15, 13, 11]);
            sleeps(&mut p, lies, (15, 5), &[put(&pets::BLANKET, 10, 10)]);
        }
        // It floats, and holds on to its shell.
        Animal::Otter => {
            slides(&mut p, Pose { eye: Eye::Half, ..tired }, &pets::WATER, 0, &[17, 16, 15]);
            for i in 0..13 {
                let up = if i == 12 { 4 } else { i % 6 };
                let bob = if i == 12 { 1 } else { 1 + i / 2 % 2 };
                p.add(20, Pose { up: bob, ..lies }, vec![put(&pets::WATER, 0, 15), Air::Sleep(1 + up % 2, 6 - up, (up > 2) as usize)]);
            }
        }
    }
    p.steps
}

/// To music, again and again. The third step stands for it where nothing moves.
pub fn dance(animal: Animal) -> Vec<Step> {
    const RIGHT: [(i32, i32); 8] = [(16, 5), (17, 4), (16, 3), (17, 2), (16, 1), (17, 0), (17, 0), (17, 0)];
    const LEFT: [(i32, i32); 6] = [(0, 6), (1, 5), (0, 4), (1, 3), (0, 2), (1, 1)];
    let mut p = Play::new(0, 0);
    let glad = HAPPY;
    for i in 0..16 {
        let n = i as usize;
        let (odd, step) = (i % 2, n % 8);
        // To the left for four steps, then to the right.
        let side = if n / 4 % 2 == 0 { -1 } else { 1 };
        let sway = [-1, 0, 1, 0][n % 4];
        let mut air = vec![Air::Note(RIGHT[step].0, RIGHT[step].1, n / 8)];
        air.extend(step.checked_sub(2).map(|i| Air::Note(LEFT[i].0, LEFT[i].1, n / 8 + 1)));
        let pose = match animal {
            // It nods. Its orange dances.
            Animal::Capybara => Pose { dy: odd, hop: [0, 1, 2, 1][n % 4], tilt: side, foot: if odd == 1 { side } else { 0 }, ..glad },
            // The twist, with its tail to and fro.
            Animal::Fox => Pose { turned: if odd == 0 { 0 } else { side }, up: odd, wag: -side, left: Paw::Out, right: Paw::Out, ..glad },
            // Its head goes from side to side, and its wings follow.
            Animal::Owl => Pose { face: [0, 1, 3, 1][n % 4] * side, wings: 2 + odd as usize, foot: sway, tall: odd - 1, ..glad },
            // It beckons with one paw, then with the other.
            Animal::Cat => {
                let paw = if odd == 0 { Paw::Up } else { Paw::Cheek };
                let (left, right) = if side < 0 { (paw, Paw::Down) } else { (Paw::Down, paw) };
                Pose { left, right, dx: side, lean: side, wag: -side, dy: odd, ..glad }
            }
            // All four feet at once, and its ears fly.
            Animal::Dog => Pose { up: [0, 1, 2, 1][n % 4], twitch: sway, foot: sway, wag: odd, mouth: Mouth::Open, tall: -((n % 4 == 0) as i32), ..glad },
            // Its belly is a drum.
            Animal::Panda => {
                let (left, right) = if odd == 0 { (Paw::Out, Paw::Down) } else { (Paw::Down, Paw::Out) };
                Pose { left, right, tall: (n % 4 < 2) as i32, dy: odd, lean: side, foot: side * odd, ..glad }
            }
            // Round and round on its toes.
            Animal::Pig => Pose { turned: [0, 1, 0, -1][n % 4], up: 1 + (n / 4 % 2) as i32 * odd, wag: odd, left: Paw::Up, right: Paw::Up, ..glad },
            // It points to the ceiling and to the floor.
            Animal::RedPanda => {
                let (left, right) = if side < 0 { (Paw::Up, Paw::Out) } else { (Paw::Out, Paw::Up) };
                Pose { left, right, dx: side * odd, lean: side * odd, wag: -side, tall: odd - (n % 4 == 3) as i32, ..glad }
            }
            // From one foot to the other, as stiff as a board.
            Animal::Penguin => Pose { dx: sway, lean: sway, foot: sway, left: Paw::Out, right: Paw::Out, tall: odd, ..glad },
            // Slow and heavy, with its paws in the air.
            Animal::Bear => Pose { dx: side * [0, 1, 2, 1][n % 4], dy: (n % 4 == 0) as i32, foot: if odd == 1 { -side } else { 0 }, left: Paw::Up, right: Paw::Up, mouth: Mouth::Open, ..glad },
            // It rattles.
            Animal::Otter => {
                air.extend([Air::Front(&pets::SHAKER, 0, 5 + odd), Air::Front(&pets::SHAKER, 14, 6 - odd)]);
                Pose { left: Paw::Up, right: Paw::Up, wag: odd, foot: sway, dy: odd, mouth: Mouth::Open, ..glad }
            }
        };
        p.add(if n % 4 == 2 { 12 } else { 10 }, pose, air);
    }
    p.steps
}

/// A build passed.
pub fn cheer(animal: Animal) -> Vec<Step> {
    let mut p = Play::new(0, 0);
    p.add(12, Pose { eye: Eye::Shiny, ..CALM }, vec![]);
    p.add(12, Pose { eye: Eye::Shiny, tall: -1, dy: 1, ..CALM }, vec![]);
    let glad = Pose { mouth: Mouth::Open, ..HAPPY };
    let arms = Pose { left: Paw::Up, right: Paw::Up, ..glad };
    for i in 0..47 {
        let n = i as usize;
        let (odd, sway) = (i % 2, [-1, 0, 1, 0][n % 4]);
        // One jump after another.
        let up = [0, 1, 3, 3, 2, 0][n % 6];
        let down = -((up == 0) as i32);
        let mut air = vec![Air::Confetti(i / 3)];
        if n % 6 > 1 {
            let (x, y) = [(3, 4), (17, 3), (2, 6), (17, 5)][n / 6 % 4];
            air.push(Air::Spark(x, y, (n % 6 - 2).min(2)));
        }
        let pose = match animal {
            // It throws its orange up and catches it.
            Animal::Capybara => Pose { hop: [0, 2, 3, 4, 3, 2][n % 6], tilt: sway, up: (n % 6 == 0) as i32, tall: -((n % 6 == 1) as i32), ..glad },
            // Heels over head at the top of its jump.
            Animal::Fox => Pose { up: up.min(1), roll: if n % 12 < 6 { [0, 0, 1, 2, 3, 0][n % 6] } else { 0 }, tall: -1, wag: odd, ..glad },
            // It takes off.
            Animal::Owl => Pose { up: [0, 1, 2, 3, 4, 3, 2, 1][n / 2 % 8], wings: [1, 2, 3, 2][n % 4], ..glad },
            // It spins as it jumps.
            Animal::Cat => Pose { up, tall: down, turned: [0, 0, 1, 0, -1, 0][n % 6], wag: odd * 2 - 1, ..arms },
            // It has got a bone for that.
            Animal::Dog => {
                air.push(Air::Held(&pets::BONE, 5, 13 - up - down));
                Pose { up, tall: down, wag: odd, mouth: Mouth::None, eye: if n % 12 < 6 { Eye::Shiny } else { Eye::Happy }, ..glad }
            }
            // It rolls over and over, and up go its paws.
            Animal::Panda if n % 16 < 8 => Pose { roll: (i % 16) / 2, up: 1, tall: -1, ..glad },
            Animal::Panda => Pose { up: odd, ..arms },
            // Into the bank with it. It hops for each coin.
            Animal::Pig => {
                let step = n % 8;
                if step < 5 {
                    air.push(Air::Front(&pets::COIN[step % 2], 6, [-3, -1, 1, 3, 5][step]));
                }
                let (up, tall) = [(0, 0), (0, 0), (0, 0), (0, 0), (0, -1), (1, 0), (2, 0), (1, 0)][step];
                let eye = if step < 4 { Eye::Shiny } else { Eye::Happy };
                let paws = if step > 4 { Paw::Up } else { Paw::Down };
                Pose { up, tall, eye, on: On::Slot, left: paws, right: paws, wag: odd, blush: step > 3, ..glad }
            }
            // The cup goes to the red panda.
            Animal::RedPanda => {
                air.push(Air::Front(&pets::CUP, 5, 1 - odd));
                Pose { dy: 1, foot: sway, wag: odd, ..arms }
            }
            // It waves a flag.
            Animal::Penguin => {
                air.push(Air::Front(&pets::FLAG[n / 2 % 2], 15, 3 + odd));
                Pose { right: Paw::Up, left: if odd == 0 { Paw::Out } else { Paw::Down }, foot: sway, dx: -((n / 4 % 2) as i32), ..glad }
            }
            // It has put on its hat.
            Animal::Bear => Pose { on: On::Hat, dx: sway, foot: sway, up: (n % 8 == 5) as i32, ..arms },
            // It blows a horn.
            Animal::Otter => {
                let blows = n % 6 > 2;
                let (x, y) = if blows { (9, 12) } else { (9, 11) };
                air.push(Air::Front(&pets::HORN[blows as usize], x, y));
                Pose { eye: if blows { Eye::Tight } else { Eye::Happy }, mouth: Mouth::None, tall: blows as i32, dy: blows as i32, wag: odd, blush: blows, ..glad }
            }
        };
        p.add(8, pose, air);
    }
    p.steps
}

/// A build failed.
pub fn sulk(animal: Animal) -> Vec<Step> {
    let mut p = Play::new(0, 0);
    let hurt = Pose { eye: Eye::Half, mouth: Mouth::Frown, ears: 1, ..CALM };
    let sad = Pose { tall: -1, eye: Eye::Wet, mouth: Mouth::Frown, ears: 2, sad: true, ..CALM };
    p.add(20, Pose { mouth: Mouth::Small, ..CALM }, vec![]);
    let tears = |i: i32| match i % 5 {
        3 => vec![Air::Splash],
        4 => vec![],
        n => vec![Air::Tear(n)],
    };
    let put = |item: &'static Item, x, y| Air::Front(item, x, y);
    // One from each eye in turn, down before whatever it hides behind.
    let cries = |i: i32, eyes: [i32; 2], y: i32| {
        let drops = eyes.into_iter().zip([0, 3]).map(move |(x, late)| (x, (i + late) % 6)).filter(|d| d.1 < 5);
        drops.map(|(x, down)| Air::Front(&pets::DROP, x, y + down)).collect::<Vec<_>>()
    };
    match animal {
        // Its orange rolls off, and it looks after it.
        Animal::Capybara => {
            p.add(10, Pose { aside: 1, tilt: 1, ..hurt }, vec![]);
            p.add(10, Pose { dy: 1, falls: Some((16, 4)), tilt: 1, ..hurt }, vec![]);
            p.add(10, Pose { tall: -1, falls: Some((17, 9)), tilt: 1, ..hurt }, vec![]);
            for i in 0..35 {
                p.add(10, Pose { dy: (i / 4) % 2, ..sad }, if i > 3 { tears(i / 2) } else { vec![] });
            }
        }
        // It hides behind its own tail.
        Animal::Fox => {
            p.add(20, hurt, vec![]);
            let lies = Pose { lying: true, ears: 1, mouth: Mouth::None, ..CALM };
            p.add(10, Pose { eye: Eye::Half, ..lies }, vec![]);
            p.add(10, Pose { eye: Eye::Half, ..lies }, vec![put(&pets::TAIL, 1, 15)]);
            for i in 0..34 {
                let eye = if i % 12 > 9 { Eye::Shut } else { Eye::Wet };
                let mut air = vec![put(&pets::TAIL, 1, 14)];
                air.extend(cries(i, [3, 8], 13));
                p.add(10, Pose { eye, breath: i / 4 % 2, ..lies }, air);
            }
        }
        // It does not want to see it, or you.
        Animal::Owl => {
            p.add(20, hurt, vec![]);
            let turns = |p: &mut Play, time: u32, face: i32, eye: Eye| p.add(time, Pose { face, eye, mouth: Mouth::Frown, ears: 1, dy: 1, ..CALM }, vec![]);
            for face in [2, 5, 7] {
                turns(&mut p, 10, face, Eye::Half);
            }
            turns(&mut p, 90, 9, Eye::Half);
            for face in [7, 5] {
                turns(&mut p, 10, face, Eye::Wet);
            }
            // Is it still there?
            turns(&mut p, 60, 4, Eye::Wet);
            for face in [5, 7] {
                turns(&mut p, 8, face, Eye::Half);
            }
            for i in 0..8 {
                p.add(18, Pose { face: 9, ears: 1, dy: 1 + i / 2 % 2, ..CALM }, if i > 4 { vec![Air::Sigh(8 - 2 * (i - 5))] } else { vec![] });
            }
        }
        // Into the box, where nobody can find it.
        Animal::Cat => {
            p.add(20, hurt, vec![]);
            for y in [17, 15, 13] {
                p.add(10, Pose { tall: -1, ..hurt }, vec![put(&pets::BOX, 0, y)]);
            }
            for i in 0..33 {
                // Down it goes, looks out for a while, and hides again.
                let hides = (3..9).contains(&i) || (24..30).contains(&i);
                let dy = if hides { 3 } else { i.min(1) };
                let eye = if hides { Eye::Shut } else { Eye::Wet };
                let mut air = vec![put(&pets::BOX, 0, 13)];
                air.extend(if hides { vec![Air::Spray(i % 6, Stuff::Water)] } else { cries(i, [4, 9], 12) });
                p.add(10, Pose { tall: -1, dy, eye, ears: 1, mouth: Mouth::None, ..CALM }, air);
            }
        }
        // It rains, and only on the dog.
        Animal::Dog => {
            p.add(20, hurt, vec![]);
            for y in [-3, -1, 0] {
                p.add(10, Pose { look: 1, ..hurt }, vec![put(&pets::CLOUD, 1, y)]);
            }
            for i in 0..33 {
                let shut = i % 11 > 8;
                p.add(10, Pose { eye: if shut { Eye::Shut } else { Eye::Wet }, dy: i / 4 % 2, ..sad }, vec![put(&pets::CLOUD, 1, 0), Air::Rain(i)]);
            }
        }
        // It stamps its feet and shakes its fists, until it is too tired.
        Animal::Panda => {
            p.add(20, hurt, vec![]);
            for i in 0..20 {
                let (left, right) = if i % 2 == 0 { (Paw::Up, Paw::Out) } else { (Paw::Out, Paw::Up) };
                let mouth = if i % 8 < 4 { Mouth::Open } else { Mouth::Frown };
                let pose = Pose { left, right, mouth, eye: Eye::Tight, foot: [-1, 1][i % 2], tall: (i % 2) as i32, ears: 1, blush: true, ..CALM };
                p.add(8, pose, vec![]);
            }
            for i in 0..10 {
                let mut air = if i < 3 { vec![] } else { tears(i) };
                if i < 3 {
                    air.push(Air::Sigh(8 - 2 * i));
                }
                p.add(20, Pose { dy: i / 2 % 2, eye: if i < 3 { Eye::Half } else { Eye::Wet }, ..sad }, air);
            }
        }
        // It cries its eyes out.
        Animal::Pig => {
            p.add(20, hurt, vec![]);
            p.add(24, Pose { tall: 1, dy: -1, mouth: Mouth::Small, eye: Eye::Wet, ears: 1, ..CALM }, vec![]);
            for i in 0..42 {
                p.add(8, Pose { eye: Eye::Tight, mouth: Mouth::Open, dx: i % 2, dy: i / 2 % 2, ears: 2, sad: true, ..CALM }, vec![Air::Spray(i % 7, Stuff::Water), Air::Tear(i % 3)]);
            }
        }
        // It cannot look.
        Animal::RedPanda => {
            p.add(20, hurt, vec![]);
            for i in 0..36 {
                // It takes one paw away, and later both.
                let (left, right) = match i {
                    10..16 => (Paw::Cheek, Paw::Up),
                    20..28 => (Paw::Cheek, Paw::Cheek),
                    _ => (Paw::Up, Paw::Up),
                };
                let peeps = left == Paw::Cheek;
                let eye = if peeps { Eye::Wet } else { Eye::Tight };
                let pose = Pose { left, right, eye, tall: 0, dx: if peeps { 0 } else { i % 2 }, dy: 1 + i / 4 % 2, ..sad };
                p.add(10, pose, if right == Paw::Cheek { tears(i) } else { vec![] });
            }
        }
        // Its heart breaks.
        Animal::Penguin => {
            p.add(20, hurt, vec![]);
            for y in [4, 2, 0] {
                p.add(12, hurt, vec![Air::Heart(true, -1, y, 2)]);
            }
            for i in 0..18 {
                let mut air = tears(i);
                air.push(put(&pets::BROKEN, 14, (i * 2).min(12)));
                p.add(18, Pose { dy: 1 + i / 3 % 2, look: (i > 6 && i < 12) as i32, ..sad }, air);
            }
        }
        // Only honey helps now.
        Animal::Bear => {
            p.add(20, hurt, vec![]);
            let pot = put(&pets::HONEY, 5, 13);
            let mopes = Pose { eye: Eye::Wet, mouth: Mouth::Frown, ears: 1, ..CALM };
            p.add(10, mopes, vec![put(&pets::HONEY, 5, 16)]);
            p.add(26, mopes, vec![pot]);
            for i in 0..27 {
                let on = if i > 4 { On::Honey } else { On::Nothing };
                let (pose, lick) = match i % 9 {
                    0 | 1 => (Pose { right: Paw::Out, dy: 1, ..mopes }, None),
                    2 => (Pose { right: Paw::Cheek, mouth: Mouth::Open, ..mopes }, Some(13)),
                    3 => (Pose { right: Paw::Cheek, mouth: Mouth::Open, ..mopes }, Some(11)),
                    n => (Pose { mouth: Mouth::None, dy: n as i32 % 2, ..mopes }, None),
                };
                let mut air = vec![pot];
                air.extend(lick.map(|x| put(&pets::LICK, x, 10)));
                p.add(12, Pose { on, ..pose }, air);
            }
        }
        // It has dropped its shell.
        Animal::Otter => {
            let up = Pose { left: Paw::Out, right: Paw::Out, eye: Eye::Shiny, mouth: Mouth::Small, ..CALM };
            for y in [7, 10, 13] {
                p.add(7, up, vec![put(&pets::PEARL, 5, y)]);
            }
            p.add(19, Pose { eye: Eye::Tight, ears: 1, ..up }, vec![put(&pets::HALVES, 5, 15)]);
            for i in 0..34 {
                let mut air = if i > 5 { tears(i / 2) } else { vec![] };
                air.push(put(&pets::HALVES, 5, 15));
                p.add(10, Pose { tall: 0, left: Paw::Cheek, right: Paw::Cheek, dy: i / 4 % 2 - 1, ..sad }, air);
            }
        }
    }
    p.steps
}

/// What it is like, to be seen before it is chosen: again and again.
pub fn preview(animal: Animal) -> Vec<Step> {
    [awake(animal), glad(animal), dance(animal)].concat()
}

/// It has come by and brought you something: how it stands there with that, at
/// each of its steps.
pub fn brings(animal: Animal, step: i32) -> (Pose, Vec<Air>) {
    let (odd, sway) = (step % 2, [-1, 0, 1, 0][step as usize % 4]);
    let glad = Pose { mouth: Mouth::Open, left: Paw::Out, right: Paw::Out, foot: sway, wag: odd, ..HAPPY };
    let (pose, what) = match animal {
        // It throws its orange up for you.
        Animal::Capybara => (Pose { hop: [0, 2, 3, 4, 3, 2][step as usize % 6], tilt: sway, mouth: Mouth::Smile, ..glad }, None),
        Animal::Fox => (Pose { dx: sway, lean: sway, ..glad }, Some((&pets::FLOWER, 5, 12 - odd))),
        // By air mail.
        Animal::Owl => (Pose { wings: [1, 2, 3, 2][step as usize % 4], up: odd, ..glad }, Some((&pets::LETTER, 6, 13 - odd))),
        Animal::Cat => (Pose { dx: sway, lean: sway, wag: sway, mouth: Mouth::Smile, ..glad }, Some((&pets::FISH, 3, 12))),
        Animal::Dog => {
            let up = [0, 1, 2, 1][step as usize % 4];
            (Pose { up, mouth: Mouth::None, eye: Eye::Shiny, left: Paw::Down, right: Paw::Down, ..glad }, Some((&pets::BONE, 5, 12 - up)))
        }
        Animal::Panda => (Pose { left: Paw::Down, right: Paw::Up, dx: -odd, ..glad }, Some((&pets::BALLOON, 15, odd))),
        Animal::Pig => (Pose { tall: -odd, ..glad }, Some((&pets::CAKE, 5, 11))),
        // Is it good enough?
        Animal::RedPanda => {
            let eye = if step % 6 < 3 { Eye::Shiny } else { Eye::Happy };
            (Pose { eye, dy: 1, mouth: Mouth::Smile, blush: true, ..glad }, Some((&pets::APPLE, 5, 11)))
        }
        Animal::Penguin => {
            let left = if odd == 0 { Paw::Out } else { Paw::Up };
            (Pose { left, right: Paw::Up, dx: sway, ..glad }, Some((&pets::LOLLY, 15, 5 - odd)))
        }
        Animal::Bear => (Pose { dx: sway, ..glad }, Some((&pets::HONEY, 5, 13))),
        Animal::Otter => (Pose { left: Paw::Up, right: Paw::Up, dy: 1, ..glad }, Some((&pets::PEARL, 5, 1 - odd))),
    };
    (pose, what.into_iter().map(|(item, x, y)| Air::Held(item, x, y)).collect())
}
