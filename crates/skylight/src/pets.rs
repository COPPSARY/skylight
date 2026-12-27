//! The pets that can live on the bar, drawn for Skylight and under its licence.
//! Each is put together from small parts, so that every part of it can move,
//! and all share the same poses. A dot of a drawing is a whole number of pixels
//! on the screen.

use crate::ui::Canvas;
use windows::core::Result;

pub const COLUMNS: usize = 20;
pub const ROWS: usize = 18;
/// Where they stand. Their outline is a row below that.
const GROUND: i32 = 16;
/// Dots around a drawing that can still be drawn on, but are not seen.
const AROUND: i32 = 4;

/// Red, green and blue, as in `0xff9a45`.
type Ink = u32;
/// Rows of letters that stand for inks. A full stop is nothing.
type Part = &'static [&'static str];

const LINE: Ink = 0x43293a;
const DARK: Ink = 0x2a1822;
const WHITE: Ink = 0xffffff;
const SHADE: Ink = 0x7a3350;
const CHEEK: Ink = 0xff9a9f;
const BLUSH: Ink = 0xff8089;
const MOUTH: Ink = 0x9c3448;
const TONGUE: Ink = 0xff8fa0;
const GLOW: Ink = 0xb99ad6;
const TEAR: Ink = 0x8cc8ff;

/// How long a nickname may be.
pub const NICKNAME: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Animal {
    Capybara,
    Fox,
    Owl,
    Cat,
    Dog,
    Panda,
    Pig,
    RedPanda,
    Penguin,
    Bear,
    Otter,
}

impl Animal {
    pub const ALL: [Self; 11] = [
        Self::Capybara, Self::Fox, Self::Owl, Self::Cat, Self::Dog, Self::Panda, Self::Pig, Self::RedPanda, Self::Penguin,
        Self::Bear, Self::Otter,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Capybara => "Capybara",
            Self::Fox => "Fox",
            Self::Owl => "Owl",
            Self::Cat => "Cat",
            Self::Dog => "Dog",
            Self::Panda => "Panda",
            Self::Pig => "Pig",
            Self::RedPanda => "Red panda",
            Self::Penguin => "Penguin",
            Self::Bear => "Bear",
            Self::Otter => "Otter",
        }
    }

    /// What it is like, in a few words.
    pub fn about(self) -> &'static str {
        match self {
            Self::Capybara => "Nothing can hurry it, not even its orange",
            Self::Fox => "Cannot keep its tail still",
            Self::Owl => "Sees everything, also behind itself",
            Self::Cat => "Washes first, and then we will see",
            Self::Dog => "So happy that you are here",
            Self::Panda => "Nearly awake, most of the time",
            Self::Pig => "Follows its nose, wherever that leads",
            Self::RedPanda => "A little shy, and very proud of its tail",
            Self::Penguin => "Dressed for every occasion",
            Self::Bear => "Would do anything for honey",
            Self::Otter => "Goes nowhere without its shell",
        }
    }

    /// The colour of its place in the settings.
    pub fn tint(self) -> (f32, f32, f32) {
        match self {
            Self::Capybara => (0.25, 0.7, 0.66),
            Self::Fox => (1.0, 0.6, 0.25),
            Self::Owl => (0.45, 0.45, 0.95),
            Self::Cat => (0.72, 0.56, 0.96),
            Self::Dog => (0.35, 0.65, 1.0),
            Self::Panda => (0.4, 0.8, 0.45),
            Self::Pig => (1.0, 0.55, 0.7),
            Self::RedPanda => (0.95, 0.42, 0.3),
            Self::Penguin => (0.4, 0.8, 1.0),
            Self::Bear => (1.0, 0.76, 0.25),
            Self::Otter => (0.25, 0.58, 0.88),
        }
    }

    /// The one with this name, however it is spelled out.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name().eq_ignore_ascii_case(name))
    }

    /// How it looks when nothing happens.
    pub fn portrait(self) -> Drawing {
        self.draw(&CALM, &[])
    }

    /// The first column of it and the one after its last, near the ground, when
    /// it goes left, -1, or right, 1.
    pub fn span(self, way: i32) -> (i32, i32) {
        let drawing = self.draw(&Pose { turned: way, ..CALM }, &[]);
        let low = drawing.0.chunks(COLUMNS).skip(ROWS / 2);
        let all: Vec<i32> = low.flat_map(|row| (0..COLUMNS).filter(|x| row[*x].is_some())).map(|x| x as i32).collect();
        (all.iter().copied().min().unwrap_or(0), all.iter().copied().max().unwrap_or(0) + 1)
    }

    /// Where something small sits down on it: on the nose of the capybara, which
    /// has its orange on the head, and on the heads of the others.
    pub fn top(self) -> (i32, i32) {
        match look(self) {
            None => (13, 2),
            Some(look) if look.tail.is_some() => (4, 1),
            Some(_) => (6, 1),
        }
    }

    pub fn draw(self, pose: &Pose, air: &[Air]) -> Drawing {
        // The capybara is drawn going right. The others go left, so that their
        // tails are behind them.
        let way = if self == Self::Capybara { 1 } else { -1 };
        let pose = &Pose { look: if pose.turned == 0 { pose.look } else { way }, ..*pose };
        let (mut g, tail) = match look(self) {
            None => (if pose.lying { loaf(pose) } else { capybara(pose) }, false),
            Some(look) => (if pose.lying { lie(&look, pose) } else { stand(&look, pose) }, look.tail.is_some()),
        };
        let side = match self {
            Self::Capybara => Side::Long,
            _ if tail => Side::Tail,
            _ => Side::Middle,
        };
        if pose.turned == -way {
            g.mirror();
        }
        (0..pose.roll.rem_euclid(4)).for_each(|_| g.roll());
        for a in air {
            a.draw(&mut g, side);
        }
        g.done()
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Eye {
    Open,
    Shiny,
    Wet,
    Half,
    Shut,
    Happy,
    /// Pressed together, as it is dizzy or cold.
    Tight,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mouth {
    Smile,
    Open,
    Yawn,
    Frown,
    Small,
    None,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Paw {
    Down,
    /// Held out to the side.
    Out,
    Up,
    /// Up, and further out where no tail is in the way.
    Wave,
    Cheek,
}

/// What it has got on its head or face.
#[derive(Clone, Copy, PartialEq)]
pub enum On {
    Nothing,
    /// So many splashes.
    Mud(usize),
    /// So deep.
    Snow(i32),
    Honey,
    Leaf,
    /// It is tangled up in it.
    Wool,
    /// For the night.
    Cap,
    /// For a party.
    Hat,
    /// Where the coins go in.
    Slot,
}

/// How a pet holds itself. What only some of them have, such as the capybara's
/// orange, the others leave out.
#[derive(Clone, Copy)]
pub struct Pose {
    pub eye: Eye,
    pub mouth: Mouth,
    pub left: Paw,
    pub right: Paw,
    /// The head, from its place to the right and down.
    pub dx: i32,
    pub dy: i32,
    /// 1 is stretched, -1 squashed.
    pub tall: i32,
    /// Off the ground.
    pub up: i32,
    /// Dots to the right of its place on the bar. The drawing is the same.
    pub at: i32,
    /// Goes left, -1, or right, 1.
    pub turned: i32,
    /// Where it looks: -1 left, 1 right.
    pub look: i32,
    /// 1 for ears that hang a little, 2 for flat ones.
    pub ears: i32,
    /// The left ear, -1, or the right one, 1, twitches.
    pub twitch: i32,
    /// The top of the head trails behind.
    pub lean: i32,
    pub wag: i32,
    /// The left foot, -1, or the right one, 1, is lifted.
    pub foot: i32,
    pub blush: bool,
    /// Down, with the tail on the ground.
    pub sad: bool,
    pub lying: bool,
    /// Lying, its back goes up and down.
    pub breath: i32,
    /// Its face turned aside by so many dots. From nine on it is seen from
    /// behind.
    pub face: i32,
    /// Quarter turns, head over heels.
    pub roll: i32,
    /// Wings up, 1, level, 2, or down, 3.
    pub wings: usize,
    pub on: On,
    /// The orange: how far above the head, to its side, leaning which way, and
    /// where it is while it falls.
    pub hop: i32,
    pub aside: i32,
    pub tilt: i32,
    pub falls: Option<(i32, i32)>,
    /// What it plays with, and where that is, in dots from the corner of the
    /// pet's own place. Drawn by itself.
    pub with: Option<(Thing, (i32, i32))>,
}

/// What it plays with.
#[derive(Clone, Copy, PartialEq)]
pub enum Thing {
    /// Whether its wings are open.
    Butterfly(bool),
    /// How far it has rolled.
    Ball(i32),
    /// How much of it is eaten.
    Berry(usize),
    /// Still small, whole, or popped.
    Bubble(usize),
    /// Goes left, -1, or right, 1, and which foot is in front.
    Duckling(i32, bool),
    /// A heap of leaves, how high, and the row of one that still falls.
    Leaves(usize, Option<i32>),
    /// Whether it twinkles.
    Star(bool),
    /// A dot of light on the floor.
    Light,
    /// How far a ball of wool has rolled, and on which side its end lies.
    Wool(i32, i32),
    /// How many rows of it are out of the ground.
    Mushroom(usize),
    Frog(Frog),
    /// Whether its wings are up.
    Bee(bool),
    /// Hangs from above, and how far down a drop of its honey is.
    Hive(Option<i32>),
    /// Three bees, and whether their wings are up.
    Swarm(bool),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Frog {
    Sits,
    Croaks,
    Jumps,
}

impl Thing {
    /// Dots to each side that it needs at most.
    pub const SIZE: usize = 16;

    /// In the top left corner of a drawing.
    pub fn draw(self) -> Drawing {
        const BUTTERFLY: [Part; 2] = [
            &["..b.b..", "..bbb..", "..BkB..", "..bkb..", "...k..."],
            &["bb...bb", "bBb.bBb", ".bBkBb.", "..bkb..", ".b.k.b."],
        ];
        const BALL: [Part; 4] = [
            &[".rrr.", "rrrrr", "wwwww", "rrrrr", ".rrr."],
            &[".wrr.", "wwwrr", "rwwwr", "rrwww", ".rrw."],
            &[".rwr.", "rrwrr", "rrwrr", "rrwrr", ".rwr."],
            &[".rrw.", "rrwww", "rwwwr", "wwwrr", ".wrr."],
        ];
        const BERRY: [Part; 4] = [
            &["..g..", ".ggg.", "rrrrr", "rsrsr", ".rrr.", "..r.."],
            &["..g..", ".gg..", "rrr..", "rsrr.", ".rrr.", "..r.."],
            &[".....", ".....", "rr...", "rsr..", ".rr..", "..r.."],
            &[],
        ];
        const BUBBLE: [Part; 3] = [
            &[".....", "..o..", ".o.o.", "..o..", "....."],
            &[".ooo.", "ow..o", "o...o", "o...o", ".ooo."],
            &["o.o.o", ".....", "o...o", ".....", "o.o.o"],
        ];
        const DUCKLING: [Part; 2] = [
            &["...yyy..", "...ykyoo", "y..yyy..", "yyyyyyy.", ".yYYyyy.", "..yyyy..", "..o..o.."],
            &["...yyy..", "...ykyoo", "y..yyy..", "yyyyyyy.", ".yYYyyy.", "..yyyy..", "...oo..."],
        ];
        // Each lies on the lowest row.
        const LEAVES: [Part; 5] = [
            &[],
            &["....aarr...."],
            &["....yarr....", "..raayanra.."],
            &["....yarr....", "..raayanra..", ".arynaraaya."],
            &[".....ry.....", "...yarrana..", "..raayanrar.", ".aryanaraayr", "rayraanryara"],
        ];
        const STAR: [Part; 2] = [
            &["...y...", "...y...", "yyywyyy", ".ywwwy.", "..yyy..", ".yy.yy.", ".y...y."],
            &["y..y..y", "...y...", ".yywyy.", "yywwwyy", "..yyy..", ".yy.yy.", "y.....y"],
        ];
        const LIGHT: Part = &[".r.", "rwr", ".r."];
        const WOOL: [Part; 2] = [
            &[".pPpp.", "pPppPp", "PppPpp", "ppPppP", "pPppPp", ".ppPp."],
            &[".ppPp.", "PppPpp", "pPppPp", "ppPppP", "PppPpp", ".pPpp."],
        ];
        const MUSHROOM: Part = &["..mmmm..", ".mmwmmm.", "mwmmmmwm", "mmmmwmmm", "..nnnn..", "..nnnn.."];
        const FROG: [Part; 3] = [
            &["ww...ww", "wkgggkw", "ggggggg", "GqqqqqG", ".ggggg.", "gg...gg"],
            &["ww...ww", "wkgggkw", "ggggggg", "GqqqqqG", "gwwwwwg", "ggwwwgg"],
            &["ww...ww", "wkgggkw", "ggggggg", "GqqqqqG", "ggggggg", "g.....g", "g.....g"],
        ];
        const BEE: [Part; 2] = [&[".....", "www..", ".ww..", "yKyKy", ".KyK."], &["w.w..", ".ww..", ".ww..", "yKyKy", ".KyK."]];
        const HIVE: Part = &["...hh...", ".yyyyyy.", ".YYYYYY.", "yyyyyyyy", "YYYkkYYY", "yyykkyyy", ".YYYYYY.", "..yyyy.."];
        const SWARM: [Part; 2] = [
            &["ww......", "yKy...ww", ".....yKy", "..ww....", "..yKy..."], &[".ww.....", "yKy..ww.", ".....yKy", "...ww...", "..yKy..."],
        ];
        const INKS: &[(char, Ink)] = &[
            ('b', 0x7cc4ff), ('B', 0xffe27a), ('r', 0xff5964), ('w', 0xfff6e4), ('g', 0x6ccf6a), ('s', 0xffe08a),
            ('o', 0xa9dcff), ('y', 0xffd84d), ('Y', 0xf0ad2e), ('k', DARK), ('a', 0xf5973f), ('n', 0xb9703c), ('p', 0xff8fb3),
            ('P', 0xd65c8a), ('m', 0xe0935a), ('G', 0xff9fb0), ('q', 0x3f8a48), ('K', 0x7a5230), ('h', 0x7a5230),
        ];
        let mut all = Drawing::EMPTY;
        let mut set = |x: i32, y: i32, ink: Ink| {
            if (0..Self::SIZE as i32).contains(&x) && (0..Self::SIZE as i32).contains(&y) {
                all.0[y as usize * COLUMNS + x as usize] = Some(ink);
            }
        };
        // What is more than one part.
        match self {
            Self::Leaves(_, Some(y)) => {
                let x = 4 + [0, 1, 2, 1][y as usize / 2 % 4];
                LEAF.each(|(i, j), ink| set(x + i, y + j, ink));
            }
            Self::Hive(Some(y)) => {
                set(1, 7 + y, 0xffcf4a);
                set(1, 8 + y, 0xffb52e);
            }
            Self::Wool(_, side) => (0..5).for_each(|i| set(if side < 0 { i } else { 11 + i }, 6 - (i % 4 == 1) as i32, 0xd65c8a)),
            _ => {}
        }
        let (dx, dy) = match self {
            Self::Leaves(high, _) => (0, Self::SIZE - LEAVES[high].len()),
            Self::Wool(..) => (5, 1),
            _ => (0, 0),
        };
        let part = match self {
            Self::Butterfly(open) => BUTTERFLY[open as usize],
            Self::Ball(turn) => BALL[turn.rem_euclid(4) as usize],
            Self::Berry(eaten) => BERRY[eaten],
            Self::Bubble(n) => BUBBLE[n],
            Self::Duckling(_, foot) => DUCKLING[foot as usize],
            Self::Leaves(high, _) => LEAVES[high],
            Self::Star(twinkles) => STAR[twinkles as usize],
            Self::Light => LIGHT,
            Self::Wool(turn, _) => WOOL[turn.rem_euclid(2) as usize],
            Self::Mushroom(out) => &MUSHROOM[..out],
            Self::Frog(frog) => FROG[frog as usize],
            Self::Bee(up) => BEE[up as usize],
            Self::Hive(_) => HIVE,
            Self::Swarm(up) => SWARM[up as usize],
        };
        for (j, row) in part.iter().enumerate() {
            for (i, letter) in row.chars().enumerate().filter(|l| l.1 != '.') {
                let x = if matches!(self, Self::Duckling(-1, _)) { row.len() - 1 - i } else { i };
                // On the black bar only light colours show.
                let ink = match (self, letter) {
                    (Self::Butterfly(_), 'k') => 0xf3ecff,
                    (Self::Duckling(..), 'o') => 0xff9a3c,
                    (Self::Light, 'w') => 0xffc9cd,
                    _ => ink(INKS, letter),
                };
                set((dx + x) as i32, (dy + j) as i32, ink);
            }
        }
        all
    }
}

/// Nothing happens.
pub const CALM: Pose = Pose {
    eye: Eye::Open, mouth: Mouth::Smile, left: Paw::Down, right: Paw::Down, dx: 0, dy: 0, tall: 0, up: 0, at: 0, turned: 0, look: 0,
    ears: 0, twitch: 0, lean: 0, wag: 0, foot: 0, blush: false, sad: false, lying: false, breath: 0, face: 0, roll: 0, wings: 0,
    on: On::Nothing, hop: 0, aside: 0, tilt: 0, falls: None, with: None,
};
pub const HAPPY: Pose = Pose { eye: Eye::Happy, ..CALM };

/// Something that is drawn with the pet.
pub struct Item(Part, &'static [(char, Ink)]);

impl Item {
    fn each(&self, mut put: impl FnMut((i32, i32), Ink)) {
        for (j, row) in self.0.iter().enumerate() {
            row.chars().enumerate().filter(|l| l.1 != '.').for_each(|(i, l)| put((i as i32, j as i32), ink(self.1, l)));
        }
    }
}

const FALLEN: [Ink; 4] = [0xf5973f, 0xff5964, 0xffd84d, 0xb9703c];
pub const LEAF: Item = Item(&[".aa", "aar", "ra."], &[('a', 0xf5973f), ('r', 0xe0603c)]);
/// Full of hot water.
pub const TUB: Item = Item(
    &[
        ".~~w~~~~~~~~~~~w~~~.", "tttttttttttttttttttt", ".ppPpppPpppPpppPppp.", ".bbbbbbbbbbbbbbbbbb.", ".ppPpppPpppPpppPppp.",
        ".ppPpppPpppPpppPppp.", "..pPpppPpppPpppPpp..",
    ],
    &[('~', 0x8fd4ff), ('w', WHITE), ('t', 0xf0c48c), ('p', 0xcf955c), ('P', 0xa9713f), ('b', 0x97a3bd)],
);
pub const PUDDLE: Item = Item(&["..mmmmmmMMMmmmmmm...", "mmMMMmmmmmmmmMMmmmm."], &[('m', 0x99694a), ('M', 0xbd8a64)]);
/// Held in each paw, they rattle.
pub const SHAKER: Item = Item(&[".s.", "sSs", "sSs", ".h."], &[('s', 0xffa9a0), ('S', 0xffdcd6), ('h', 0xf3dfbe)]);
pub const BONE: Item = Item(&["w.....w", "wwwwwww", "w.....w"], &[('w', 0xfff6e4)]);
/// It turns as it falls.
pub const COIN: [Item; 2] = [
    Item(&[".yy.", "yYyy", "yYyo", ".oo."], &[('y', 0xffcf4a), ('Y', 0xfff0b0), ('o', 0xe09a2c)]),
    Item(&[".y.", ".Y.", ".y.", ".o."], &[('y', 0xffcf4a), ('Y', 0xfff0b0), ('o', 0xe09a2c)]),
];
pub const CUP: Item = Item(&["yyyyyy", "y.yy.y", ".yYYy.", "..yy..", ".yyyy."], &[('y', 0xffcf4a), ('Y', 0xffe9a0)]);
pub const FLAG: [Item; 2] = [
    Item(&["prrrr", "prrr.", "prrrr", "p....", "p....", "p....", "p...."], &[('p', 0xe6dccb), ('r', 0x7ed68a)]),
    Item(&["prrr.", "prrrr", "prrr.", "p....", "p....", "p....", "p...."], &[('p', 0xe6dccb), ('r', 0x7ed68a)]),
];
/// A party horn, rolled up and blown out.
pub const HORN: [Item; 2] = [
    Item(&[".pp", "hpy", ".pp"], &[('h', 0xf3dfbe), ('p', 0xff8fb3), ('y', 0xffcf4a)]),
    Item(&["hpypypypyp", "hpypypypyp"], &[('h', 0xf3dfbe), ('p', 0xff8fb3), ('y', 0xffcf4a)]),
];
/// It rains on whoever is under it.
pub const CLOUD: Item = Item(&["...gggggg....", ".gggggggggg..", "ggggggggggggg", ".GGGGGGGGGGG."], &[('g', 0xa3afc6), ('G', 0x7d8aa5)]);
/// A tear that is as wide as an eye, to be seen before other things.
pub const DROP: Item = Item(&["lt", "tt"], &[('l', 0xd6ecff), ('t', 0x5fb0ff)]);
pub const BROKEN: Item = Item(&["hh..hh", "hhh.hh", "hh.hhh", ".hh.h.", "..h..."], &[('h', 0xff5478)]);
pub const HALVES: Item = Item(&["ss...ss", "sSs.sSs", "Sss..sS"], &[('s', 0xffa9a0), ('S', 0xffdcd6)]);
/// What they bring when they come by.
pub const FLOWER: Item = Item(
    &[".p.p.", "pPyPp", ".pPp.", "..g..", ".gg.."], &[('p', 0xff8fb3), ('P', 0xffc2d6), ('y', 0xffd84d), ('g', 0x5cb85c)],
);
pub const LETTER: Item = Item(&["wwwwwwww", "wdwwwwdw", "wwdrrdww", "wwwrrwww", "wwwwwwww"], &[('w', 0xfff6e4), ('d', 0xcdbb9c), ('r', 0xff5478)]);
pub const FISH: Item = Item(
    &["..bbbb..b", ".bbbbbbbb", "bKbbBbbb.", ".BBBBBbbb", "..BBBB..b"], &[('b', 0x7cc4ff), ('B', 0x4f9be0), ('K', 0x1c2333)],
);
pub const LOLLY: Item = Item(&[".ccc.", "cwccc", "cwccc", "ccccc", "..s..", "..s.."], &[('c', 0xff8fb3), ('w', 0xffd9e5), ('s', 0xe9c08c)]);
pub const CAKE: Item = Item(
    &["..rr..", ".wwww.", "wwpwww", "wwwwpw", "bBbBbB", ".bBbB."], &[('r', 0xe8434c), ('w', 0xfff0f5), ('p', 0x6fb6ff), ('b', 0xd99a5b), ('B', 0xb87a42)],
);
pub const APPLE: Item = Item(
    &["...sg.", ".rrsr.", "rwrrrr", "rwrrrr", "rrrrrR", ".rRRR."], &[('r', 0xe8434c), ('R', 0xb92f3c), ('w', 0xffb3b3), ('s', 0x7a5230), ('g', 0x6ccf6a)],
);
pub const BALLOON: Item = Item(
    &[".bbb.", "bwbbb", "bbbbb", "bbbbB", ".bBB.", "..s..", "..s..", ".s...", ".s..."], &[('b', 0x6fb6ff), ('B', 0x4a8fe0), ('w', 0xe2f1ff), ('s', 0xcfd6e4)],
);
/// The otter holds it up.
pub const PEARL: Item = Item(&["..ss..", ".sSsSs", "sSsSsS", ".ssss."], &[('s', 0xffa9a0), ('S', 0xffdcd6)]);
/// A duckling asleep.
pub const DUCK: Item = Item(
    &["....yyy.", "....yKKo", "y..yyyy.", "yyyyyyy.", ".yYYyyy."], &[('y', 0xffd84d), ('Y', 0xf0ad2e), ('K', 0x7a5230), ('o', 0xff9a3c)],
);
/// The fox's tail, round it and over its nose.
pub const TAIL: Item = Item(
    &["..llllllllllllll..", ".lwwwccccccccccccl", "lwwwwwcccccccccccl", "lwwwwccccccccccccl", ".lllllllllllllll.."],
    &[('l', LINE), ('c', 0xff9a45), ('w', 0xfff3e0)],
);
pub const BOX: Item = Item(
    &["ffffffffffffffffff", ".bbbbbbbttbbbbbbb.", ".bbbbbbbttbbbbbbb.", ".bbbbbbbbbbbbbbbb.", ".BBBBBBBBBBBBBBBB."],
    &[('f', 0xe9c08c), ('b', 0xc99560), ('B', 0xa9764a), ('t', 0xf3dfbe)],
);
/// With the paws that hold it.
pub const BAMBOO: Item = Item(
    &["..............gg....", "lllPPlllllPPlll.gGg.", "bbPPPPbbdPPPPbbdbbGg", "BBPPPPBBdPPPPBBdBB..", "lllPPlllllPPlllllll."],
    &[('l', LINE), ('b', 0x8fe07a), ('B', 0x5cb85c), ('d', 0x3f8f4a), ('g', 0x8fe07a), ('G', 0x5cb85c), ('P', 0x6f7086)],
);
pub const BLANKET: Item = Item(
    &["..rrrwwwr.", ".rrrrwwwrr", "lwwwwrrrww", "lwwwwrrrww", "lrrrrwwwrr", "lrrrrwwwrr", "lwwwwrrrww", "lwwwwrrrw."],
    &[('l', LINE), ('r', 0xe8656e), ('w', 0xffe9d2)],
);
pub const BRANCH: Item = Item(
    &["tttdddtttttddttttttt", "TTTdddTTTTTddTTTTTTg", "g...d.......d.....gg"],
    &[('t', 0xa9744a), ('T', 0x835436), ('d', 0x7a3b30), ('g', 0x6ccf6a)],
);
pub const WATER: Item = Item(
    &["~~w~~~~~~w~~~~~~w~~~", "bb~bbbbbb~bbbbbb~bbb", "bbbbbbbbbbbbbbbbbbbb"], &[('~', 0x8fd4ff), ('w', WHITE), ('b', 0x5fa8ea)],
);
pub const MOON: Item = Item(&[".mm.", "mm..", "mm..", ".mmm"], &[('m', 0xffe27a)]);
/// What the dog dreams of.
pub const DREAM: Item = Item(
    &["..wwwwww..", ".wwwwwwwww", "wwbwwwbwww", "wwbbbbbwww", "wwbwwwbwww", ".wwwwwwww."], &[('w', 0xe8eefb), ('b', 0xc08850)],
);
pub const PUFF: Item = Item(&["ww", "ww"], &[('w', 0xe8eefb)]);
/// From the nose of who snores.
pub const SNORE: [Item; 3] = [
    Item(&["oo", "oo"], &[('o', 0xa9dcff)]), Item(&[".oo.", "ow.o", "o..o", ".oo."], &[('o', 0xa9dcff), ('w', WHITE)]),
    Item(&[".ooo.", "ow..o", "o...o", "o...o", ".ooo."], &[('o', 0xa9dcff), ('w', WHITE)]),
];
/// One that the owl has lost.
pub const FEATHER: [Item; 2] = [
    Item(&["...s", ".sd.", "dd.."], &[('s', 0xe2b684), ('d', 0xc08850)]), Item(&["s...", ".ds.", "..dd"], &[('s', 0xe2b684), ('d', 0xc08850)]),
];
/// The otter juggles with it.
pub const STONE: Item = Item(&["ab", "bb"], &[('a', 0xd5deee), ('b', 0x9fb0cc)]);
pub const HONEY: Item = Item(
    &["llyyyyyyll", "lyyyyyyyyl", "lqyyqyyqql", "lqqyqqyqQl", "lqqqqqqQQl"],
    &[('l', LINE), ('y', 0xffcf4a), ('q', 0x86b7ee), ('Q', 0x5f8fd0)],
);
/// As much honey as fits on a paw.
pub const LICK: Item = Item(&[".yy.", "yyyy", ".yY."], &[('y', 0xffcf4a), ('Y', 0xffb52e)]);

/// Where a pet leaves room beside it.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    /// It stands in the middle.
    Middle,
    /// It is further left, with a tail on the right.
    Tail,
    /// It is seen from the side and takes the whole width.
    Long,
}

/// What is in the air around a pet.
#[derive(Clone, Copy)]
pub enum Air {
    /// Place and which of them.
    Note(i32, i32, usize),
    Spark(i32, i32, usize),
    Sleep(i32, i32, usize),
    /// On the side where most room is, or the other one, that far from the top
    /// and from the edge, and its size.
    Heart(bool, i32, i32, usize),
    /// Falls from an eye, or has fallen.
    Tear(i32),
    Splash,
    Sigh(i32),
    Confetti(i32),
    /// Before the pet, and where.
    Front(&'static Item, i32, i32),
    /// The same with an outline, as it is held before a light belly.
    Held(&'static Item, i32, i32),
    /// Small and light, above hot water: place and which of two.
    Steam(i32, i32, i32),
    /// Blown under water: how far up.
    Bubbles(i32),
    /// Thrown up to both sides, and how long ago.
    Spray(i32, Stuff),
    Flakes(i32),
    /// From its mouth to the right: where it begins, and how much is left.
    Bamboo(i32, i32),
    /// Three stones in turn.
    Juggle(i32),
    /// Snow behind who slides left, -1, or right, 1.
    Dust(i32, i32),
    /// Stars round its head.
    Dizzy(i32),
    /// Drops under a cloud, from where to where, and how far they are.
    Rain(i32),
    /// Clouds and stars that pass by, and how far.
    Sky(i32),
}

#[derive(Clone, Copy)]
pub enum Stuff {
    Water,
    Mud,
    Leaves,
    Snow,
}

impl Air {
    fn draw(self, g: &mut Grid, side: Side) {
        const HEARTS: [Part; 3] = [&["h"], &["h.h", "hhh", ".h."], &["hh.hh", "hwhhh", ".hhh.", "..h.."]];
        const NOTES: [Part; 2] = [&[".n.", ".nn", "nn."], &[".nn", ".n.", "nn."]];
        const SPARKS: [Part; 3] = [&["y"], &[".y.", "ywy", ".y."], &["y.y", "...", "y.y"]];
        const SLEEP: [Part; 2] = [&["zzz", ".z.", "zzz"], &["zzzz", "..z.", ".z..", "zzzz"]];
        const PAPER: [Ink; 5] = [0xff8fb3, 0x6fb6ff, 0xffcf4a, 0x7ed68a, 0xc79bff];
        let eye = if side == Side::Long { (9, 14) } else { (if side == Side::Tail { 4 } else { 6 }, 13) };
        match self {
            Self::Note(x, y, n) => g.fly((x, y), NOTES[n % 2], &[('n', [0x6fb6ff, 0xff8fb3, 0xffc94d][n % 3])]),
            Self::Spark(x, y, n) => {
                let by = (n > 0) as i32;
                g.fly((x - by, y - by), SPARKS[n], &[('y', 0xffc933), ('w', 0xfff6cf)]);
            }
            Self::Sleep(x, y, n) => g.fly((x, y), SLEEP[n], &[('z', 0x8bb8ff)]),
            Self::Heart(near, x, y, n) => {
                let from = match (side, near) {
                    (Side::Long, true) => 0,
                    (Side::Long, false) => 2,
                    (Side::Tail, true) => 15,
                    (Side::Middle, true) => 16,
                    (_, false) => 0,
                };
                g.fly((from + x, y), HEARTS[n], &[('h', 0xff5478), ('w', 0xffc2cf)]);
            }
            Self::Tear(down) => {
                let y = eye.1 + down;
                g.over.push(((eye.0, y), 0x6db8ff));
                if down < 2 {
                    g.over.push(((eye.0, y + 1), 0x6db8ff));
                }
            }
            Self::Splash => g.over.extend([((eye.0 - 1, GROUND), 0xa9d6ff), ((eye.0 + 1, GROUND), 0xa9d6ff)]),
            Self::Sigh(y) => g.fly((17, y), &[".d", "dd"], &[('d', 0xcfd6e4)]),
            Self::Held(item, x, y) => {
                item.each(|(i, j), _| g.over.extend(beside((x + i, y + j)).map(|at| (at, LINE))));
                Self::Front(item, x, y).draw(g, side);
            }
            Self::Front(item, x, y) => item.each(|(i, j), ink| g.over.push(((x + i, y + j), ink))),
            Self::Steam(x, y, n) => g.fly((x, y), [&[".s", "s.", ".s"], &["s.", ".s", "s."]][n as usize % 2], &[('s', 0xd5deee)]),
            Self::Bubbles(n) => {
                for (i, x) in [16, 18, 17].into_iter().enumerate() {
                    let up = (n + 2 * i as i32) % 6;
                    g.over.push(((x + (up / 2) % 2, 10 - up), 0xcdeeff));
                }
            }
            Self::Spray(n, stuff) => {
                let inks: &[Ink] = match stuff {
                    Stuff::Water => &[0x8fd4ff, 0xcdeeff],
                    Stuff::Mud => &[0x99694a, 0xbd8a64],
                    Stuff::Leaves => &FALLEN,
                    Stuff::Snow => &[WHITE, 0xcfe4ff],
                };
                for i in 0..14 {
                    // Those that go furthest to the side do not go up as far.
                    let (far, t) = (i / 2, n + 1);
                    let out = 4 + (2 + 2 * far) * t / 5;
                    let x = if i % 2 == 0 { 9 - out } else { 10 + out };
                    let y = 14 - (19 - 2 * far) * t / 5 + t * t / 2;
                    // Never before a face.
                    for y in (y - 1..=y).filter(|y| *y <= GROUND && (*y < 5 || !(4..=15).contains(&x))) {
                        g.over.push(((x, y), inks[far as usize % inks.len()]));
                    }
                }
            }
            Self::Flakes(n) => {
                for i in 0..16 {
                    let (x, y) = ((i * 7 + 2 + (n + i) / 3 % 2) % 20, (i * 11 + n) % 20 - 1);
                    g.behind.push(((x, y), if i % 3 == 0 { WHITE } else { 0xbcd8ff }));
                }
            }
            Self::Bamboo(from, left) => {
                for i in 0..left {
                    // What is eaten first is what is nearest.
                    let knot = (left - i) % 4 == 0;
                    let inks = if knot { [0x4f9a45, 0x3f8238] } else { [0x9be07a, 0x6fbf5a] };
                    g.over.extend([((from + i, 12), LINE), ((from + i, 13), inks[0]), ((from + i, 14), inks[1]), ((from + i, 15), LINE)]);
                }
                let end = from + left;
                for (x, y) in [(0, 13), (0, 12), (1, 11), (1, 12), (2, 10), (2, 11), (1, 14), (2, 15), (1, 15), (3, 10)] {
                    g.over.push(((end + x, y), 0x7ed068));
                }
            }
            Self::Juggle(n) => {
                const WAY: [(i32, i32); 12] = [
                    (0, 8), (0, 5), (1, 3), (3, 1), (5, 0), (8, 0), (11, 1), (13, 3), (14, 5), (14, 8), (10, 14), (4, 14),
                ];
                for (i, ink) in [0xffa9a0, 0xb7c6de, 0xffd98a].into_iter().enumerate() {
                    let (x, y) = WAY[(n as usize + 4 * i) % 12];
                    let light = shaded(ink, 0.3);
                    g.over.extend([((x, y), ink), ((x + 1, y), ink), ((x, y + 1), ink), ((x + 1, y + 1), light)]);
                }
            }
            Self::Dust(way, n) => {
                for i in 0..5 {
                    let back = (i * 2 + n) % 6;
                    let x = if way > 0 { 3 - back } else { 16 + back };
                    g.over.push(((x, GROUND - (i + n) % 3 - back / 3), if i % 2 == 0 { WHITE } else { 0xbcd8ff }));
                }
            }
            Self::Rain(n) => {
                for i in 0..6 {
                    let (x, y) = (2 + 2 * i, 4 + (n * 2 + i * 5) % 14);
                    for y in [y, y + 1] {
                        // Never before a face.
                        if y < 7 || !(3..=12).contains(&x) {
                            g.over.push(((x, y), 0x8cc8ff));
                        }
                    }
                }
            }
            Self::Sky(n) => {
                const CLOUDS: [Part; 2] = [&["..www...", ".wwwwww.", "wwwwwwwW", ".WWWWWW."], &[".ww..", "wwwww", ".WWW."]];
                // What is far away is slower.
                for (from, y) in [(24, 2), (33, 12), (46, 6), (58, 1), (70, 15)] {
                    g.behind.push(((from - n, y), 0xffe9a8));
                }
                for (from, y, which) in [(22, 1, 0), (36, 12, 1), (50, 7, 0), (66, 1, 1), (78, 11, 0), (94, 3, 0), (110, 12, 1), (124, 6, 0)] {
                    g.fly((from - 2 * n, y), CLOUDS[which], &[('w', 0xdfe9fa), ('W', 0x9fb4d8)]);
                }
            }
            Self::Dizzy(n) => {
                const ROUND: [(i32, i32, usize); 8] =
                    [(2, 3, 1), (4, 1, 0), (7, 0, 0), (10, 0, 0), (13, 1, 0), (15, 3, 1), (11, 4, 1), (6, 4, 1)];
                for i in 0..3 {
                    let (x, y, size) = ROUND[(n + i * 8 / 3) as usize % 8];
                    let by = if side == Side::Middle { 1 } else { -1 };
                    SPARKS[size].iter().enumerate().for_each(|(j, row)| {
                        for (i, letter) in row.chars().enumerate().filter(|l| l.1 != '.') {
                            let ink = if letter == 'w' { 0xfff6cf } else { 0xffc933 };
                            g.over.push(((x + by + i as i32 - size as i32, y + j as i32 - size as i32), ink));
                        }
                    });
                }
            }
            Self::Confetti(n) => {
                for i in 0..9 {
                    let (x, y) = ((i * 7 + 3) % 20, (i * 5 + n * 2) % 22 - 3);
                    // Never before a face.
                    if y < 4 || (y < 11 && !(3..=15).contains(&x)) {
                        g.behind.push(((x, y), PAPER[i as usize % 5]));
                    }
                }
            }
        }
    }
}

/// Dots, row by row.
#[derive(Clone, PartialEq)]
pub struct Drawing([Option<Ink>; COLUMNS * ROWS]);

impl Drawing {
    pub const EMPTY: Self = Self([None; COLUMNS * ROWS]);

    /// Draws it with its top left corner here and dots of this size.
    pub fn paint(&self, c: &Canvas, (x, y): (f32, f32), dot: f32) -> Result<()> {
        for (j, row) in self.0.chunks(COLUMNS).enumerate() {
            let mut from = 0;
            // Dots of one colour are one stroke.
            for run in row.chunk_by(|a, b| a == b) {
                if let Some(ink) = run[0] {
                    let part = |shift: u32| (ink >> shift & 0xff) as f32 / 255.0;
                    let area = (x + from as f32 * dot, y + j as f32 * dot, run.len() as f32 * dot, dot);
                    c.card(area, 0.0, &c.color((part(16), part(8), part(0)), 1.0)?);
                }
                from += run.len();
            }
        }
        Ok(())
    }

    /// Writes it into a premultiplied BGRA picture with rows of `wide` pixels,
    /// from this column on: its first so many columns and rows, with dots of
    /// this many pixels.
    pub fn copy(&self, to: &mut [u8], wide: usize, left: usize, (columns, rows): (usize, usize), dot: usize) {
        for (j, row) in self.0.chunks(COLUMNS).take(rows).enumerate() {
            let first = (j * dot * wide + left) * 4;
            let line = &mut to[first..first + columns * dot * 4];
            for (pixels, ink) in line.chunks_exact_mut(dot * 4).zip(row) {
                if let Some(ink) = ink {
                    pixels.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&(ink | 0xff00_0000).to_le_bytes()));
                }
            }
            // The other rows of the same dots.
            for down in 1..dot {
                to.copy_within(first..first + columns * dot * 4, first + down * wide * 4);
            }
        }
    }

    /// Where its dots are.
    #[cfg(test)]
    pub fn dots(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        (0..COLUMNS * ROWS).filter(|i| self.0[*i].is_some()).map(|i| ((i % COLUMNS) as i32, (i / COLUMNS) as i32))
    }

    #[cfg(test)]
    pub fn ink(&self, column: usize, row: usize) -> Option<Ink> {
        self.0[row * COLUMNS + column]
    }

    /// Every dot as its colour, or as a dash where there is none.
    #[cfg(all(test, target_os = "linux"))]
    pub fn letters(&self) -> Vec<String> {
        self.0.iter().map(|dot| dot.map_or("-".into(), |ink| format!("{ink:06x}"))).collect()
    }
}

const WIDE: usize = COLUMNS + 2 * AROUND as usize;
const HIGH: usize = ROWS + 2 * AROUND as usize;

/// A drawing in the making.
struct Grid {
    inks: &'static [(char, Ink)],
    dots: [Option<Ink>; WIDE * HIGH],
    /// Single dots go only into these columns.
    only: std::ops::RangeInclusive<i32>,
    behind: Vec<((i32, i32), Ink)>,
    over: Vec<((i32, i32), Ink)>,
}

fn place((x, y): (i32, i32)) -> Option<usize> {
    let (x, y) = (x + AROUND, y + AROUND);
    ((0..WIDE as i32).contains(&x) && (0..HIGH as i32).contains(&y)).then(|| y as usize * WIDE + x as usize)
}

fn beside((x, y): (i32, i32)) -> [(i32, i32); 4] {
    [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
}

fn ink(inks: &[(char, Ink)], letter: char) -> Ink {
    inks.iter().find(|i| i.0 == letter).map_or(LINE, |i| i.1)
}

/// `a`, and `part` of the way to the colour of shadows.
fn shaded(a: Ink, part: f64) -> Ink {
    [16, 8, 0].into_iter().fold(0, |all, shift| {
        let (from, to) = (f64::from(a >> shift & 0xff), f64::from(SHADE >> shift & 0xff));
        all | ((from + (to - from) * part).round() as u32) << shift
    })
}

/// A part, from which corner, and whether it is mirrored.
type Put = ((i32, i32), Part, bool);

impl Grid {
    fn new(inks: &'static [(char, Ink)]) -> Self {
        Self { inks, dots: [None; WIDE * HIGH], only: -AROUND..=WIDE as i32, behind: vec![], over: vec![] }
    }

    fn at(&self, at: (i32, i32)) -> Option<Ink> {
        place(at).and_then(|i| self.dots[i])
    }

    fn dot(&mut self, at: (i32, i32), ink: Ink) {
        if let Some(i) = place(at).filter(|_| self.only.contains(&at.0)) {
            self.dots[i] = Some(ink);
        }
    }

    fn dots(&mut self, all: &[(i32, i32)], ink: Ink) {
        all.iter().for_each(|at| self.dot(*at, ink));
    }

    fn put(&mut self, at: (i32, i32), part: Part) {
        self.parts(&[(at, part, false)], false);
    }

    /// The same, with an outline against what is there.
    fn lay(&mut self, at: (i32, i32), part: Part) {
        self.parts(&[(at, part, false)], true);
    }

    /// Puts several parts down as one. The later ones cover the earlier.
    fn parts(&mut self, all: &[Put], line: bool) {
        let mut new = [None; WIDE * HIGH];
        let mut places = vec![];
        for ((x, y), part, mirrored) in all {
            for (j, row) in part.iter().enumerate() {
                for (i, letter) in row.chars().enumerate().filter(|l| l.1 != '.') {
                    let i = if *mirrored { row.len() - 1 - i } else { i };
                    let at = (x + i as i32, y + j as i32);
                    if let Some(i) = place(at) {
                        new[i] = Some(ink(self.inks, letter));
                        places.push(at);
                    }
                }
            }
        }
        for at in places.iter().filter(|_| line).flat_map(|at| beside(*at)) {
            if place(at).is_some_and(|i| new[i].is_none() && self.dots[i].is_some()) {
                self.dot(at, LINE);
            }
        }
        for at in places {
            place(at).into_iter().for_each(|i| self.dots[i] = new[i]);
        }
    }

    fn fly(&mut self, (x, y): (i32, i32), part: Part, inks: &[(char, Ink)]) {
        for (j, row) in part.iter().enumerate() {
            for (i, letter) in row.chars().enumerate().filter(|l| l.1 != '.') {
                self.behind.push(((x + i as i32, y + j as i32), ink(inks, letter)));
            }
        }
    }

    /// Turns it to the other side.
    fn mirror(&mut self) {
        self.dots.chunks_mut(WIDE).for_each(<[_]>::reverse);
    }

    /// A quarter turn to the right, round the middle of a pet just off the
    /// ground.
    fn roll(&mut self) {
        let old = self.dots;
        for (i, to) in self.dots.iter_mut().enumerate() {
            let (x, y) = ((i % WIDE) as i32 - AROUND, (i / WIDE) as i32 - AROUND);
            *to = place((y, 19 - x)).and_then(|i| old[i]);
        }
    }

    fn done(self) -> Drawing {
        let mut all = [None; COLUMNS * ROWS];
        let lay = |all: &mut [Option<Ink>], dots: &[((i32, i32), Ink)]| {
            for ((x, y), ink) in dots {
                if (0..COLUMNS as i32).contains(x) && (0..ROWS as i32).contains(y) {
                    all[*y as usize * COLUMNS + *x as usize] = Some(*ink);
                }
            }
        };
        lay(&mut all, &self.behind);
        for (i, to) in all.iter_mut().enumerate() {
            let at = ((i % COLUMNS) as i32, (i / COLUMNS) as i32);
            let line = || beside(at).into_iter().any(|b| self.at(b).is_some()).then_some(LINE);
            *to = self.at(at).or_else(line).or(*to);
        }
        lay(&mut all, &self.over);
        Drawing(all)
    }
}

enum Nose {
    Dot(Ink),
    Snout,
    Beak,
    /// A bill, wider than a beak.
    Bill,
}

struct Tail {
    up: Part,
    low: Part,
    /// Round it while it lies.
    round: Part,
}

/// The parts of a pet that stands and looks at you.
struct Look {
    inks: &'static [(char, Ink)],
    face: [Part; 8],
    /// The upper row of the body, and those below.
    body: [Part; 2],
    /// The left ear, its place on the head, and a flat right one.
    ears: Option<(Part, (i32, i32), Part)>,
    /// Ears that hang at the side.
    side: Option<Part>,
    nose: Nose,
    tail: Option<Tail>,
    /// One, two and three rows of an arm, and the letter of the feet.
    arm: [Part; 3],
    foot: char,
    /// Closed eyes, where a dark line would not show.
    lid: Option<Ink>,
    tuft: bool,
    shell: bool,
    /// Beside it while it is sad.
    comfort: Option<Part>,
    /// Its back while it lies, and what is on that: how far to the right, how
    /// far below the top or else on the ground, and whether with an outline.
    back: [Part; 3],
    lying: &'static [(i32, Option<i32>, bool, Part)],
}

const SHELL: Part = &[".ss.", "sSss", "ssSs"];
const FEET: Part = &["ddd", "ddd"];
/// The right one up, level and down.
const WINGS: [Part; 3] = [
    &["...dd", "..ddd", "..ddd", ".dddd", ".ddsd", "dddsd", "ddss.", "dd..."],
    &["..dddd", "dddddd", "ddssds", ".ddsd."],
    &["ddd...", "dddd..", ".ddsd.", "..dsdd", "...sd."],
];
const ARMS: [Part; 3] = [&["cc"], &["cc", "cc"], &["cc", "cc", "cc"]];
const DARK_ARMS: [Part; 3] = [&["dd"], &["dd", "dd"], &["dd", "dd", "dd"]];
const BACK: [Part; 3] = [&["..ccccc.."], &[".ccccccc."], &["ccccccccc"]];
const FLAT: Part = &["cc", "ccc", "cc"];

const PLAIN: Look = Look {
    inks: &[], face: [&["cccccccccccc"]; 8], body: [&["cwwwwwwc"], &["ccwwwwcc"]], ears: None, side: None, nose: Nose::Snout,
    tail: None, arm: ARMS, foot: 'd', lid: None, tuft: false, shell: false, comfort: None, back: BACK, lying: &[],
};

const FULL: Part = &["cccccccccccc"];
const TOP: Part = &[".cccccccccc."];
const PALE: Part = &["wwwwwwwwwwww"];
const CHIN: Part = &[".wwwwwwwwww."];

/// All but the capybara, which is seen from the side.
fn look(animal: Animal) -> Option<Look> {
    Some(match animal {
        Animal::Capybara => return None,
        Animal::Fox => Look {
            inks: &[('c', 0xff9a45), ('w', 0xfff3e0), ('i', 0xffd3b0), ('d', 0x8a4b30)],
            face: [TOP, FULL, FULL, FULL, &["wwccccccccww"], PALE, PALE, CHIN],
            ears: Some((&["cc..", "cic.", "ciic"], (0, -3), FLAT)),
            nose: Nose::Dot(0x5a3024),
            tail: Some(Tail {
                up: &["....www.", "...wwwww", "...wwwww", "...ccccc", "...ccccc", "..ccccc.", ".ccccc..", "cccc...."],
                low: &["ccccww", "cccwww"],
                round: &["wwwcccc", ".wwcccc"],
            }),
            ..PLAIN
        },
        Animal::Owl => Look {
            inks: &[('c', 0xc08850), ('w', 0xfff3dc), ('d', 0x94643a), ('o', 0xffb53d), ('O', 0xf3933a), ('s', 0xe2b684)],
            face: [&[".ccccddcccc."], &["cwwwcddcwwwc"], &["wwwwwccwwwww"], PALE, PALE, PALE, &["cwwwwwwwwwwc"], TOP],
            body: [&["cwswwswc"], &["cwwsswwc"]],
            ears: Some((&["c...", "cc.."], (0, -2), FLAT)),
            nose: Nose::Beak,
            arm: DARK_ARMS,
            foot: 'o',
            lying: &[(12, Some(3), true, &["dddd.", ".dddd", "..ddd"]), (17, None, true, &["oo", "oo"])],
            ..PLAIN
        },
        Animal::Cat => Look {
            inks: &[('c', 0xb1bfd9), ('w', 0xffffff), ('i', 0xffb9c6), ('t', 0x8291b2), ('d', 0xffffff)],
            face: [
                &[".cctcttctcc."], &["ccctcttctccc"], FULL, FULL, &["tcccccccccct"], &["ccccwwwwcccc"], &["tccwwwwwwcct"],
                &[".ccwwwwwwcc."],
            ],
            ears: Some((&["c...", "cc..", "cicc"], (0, -3), FLAT)),
            nose: Nose::Dot(0xff8799),
            tail: Some(Tail {
                up: &[".....cc.", "....ccc.", "....tt..", "....cc..", ".....cc.", "....ttt.", "..cccc..", "cccc...."],
                low: &["......", "ctcctc"],
                round: &[".......", ".ctcctc"],
            }),
            lying: &[(13, Some(0), false, &["t...", "t..t", "t..t"])],
            ..PLAIN
        },
        Animal::Dog => Look {
            inks: &[
                ('c', 0xf9c07a), ('w', 0xfff8ec), ('b', 0xb06f3f), ('d', 0xfff8ec), ('q', 0xd9904f), ('r', 0xf0585c), ('y', 0xffd04d),
            ],
            face: [
                &[".ccccwwcccc."], &["cccccwwccccc"], &["cccccwwqqqcc"], &["cccccwwqqqqc"], &["ccccwwwwqqcc"], &["cccwwwwwwccc"],
                &["ccwwwwwwwwcc"], &[".cwwwwwwwwc."],
            ],
            body: [&["rrryyrrr"], &["ccwwwwcc"]],
            side: Some(&["bb", "bb", "bb", "bb", "b."]),
            nose: Nose::Dot(0x5a3024),
            tail: Some(Tail {
                up: &["........", "........", ".....ww.", "....cww.", "....ccc.", "...ccc..", ".cccc...", "ccc....."],
                low: &["......", "cccwww"],
                round: &[".......", "wwwcccc"],
            }),
            ..PLAIN
        },
        Animal::Panda => Look {
            inks: &[('c', 0xffffff), ('j', 0x6d6d82), ('d', 0x5a5a6b)],
            face: [
                TOP, FULL, &["ccjjccccjjcc"], &["cjjjjccjjjjc"], &["cjjjjccjjjjc"], &["cjjjccccjjjc"], FULL, TOP,
            ],
            body: [&["jjjjjjjj"], &["jccccccj"]],
            ears: Some((&[".jj.", "jjjj", "jjjj"], (-1, -2), &["jj", "jjj", "jj"])),
            nose: Nose::Dot(0x3c3c4a),
            arm: DARK_ARMS,
            lid: Some(0x1c0f18),
            back: [&["..jjjjc.."], &[".jjjjccc."], &["jjjjccccc"]],
            lying: &[(15, None, true, FEET)],
            ..PLAIN
        },
        Animal::Pig => Look {
            inks: &[('c', 0xffc0cb), ('t', 0xf994a9), ('n', 0xb04c66), ('d', 0xf994a9), ('w', 0xffdde3), ('s', 0xffdde3)],
            face: [TOP, FULL, FULL, FULL, FULL, &["ccccttttcccc"], &["ccccnttncccc"], TOP],
            ears: Some((&["tt..", "ttt."], (0, -2), &["tt", "ttt", "tt"])),
            tail: Some(Tail {
                up: &["........", "........", "........", ".....tt.", "....t.t.", "....ttt.", ".ttt....", "........"],
                low: &["......", "ttt..."],
                round: &[],
            }),
            lying: &[(15, None, true, FEET), (18, Some(1), false, &["t", "t"])],
            ..PLAIN
        },
        Animal::RedPanda => Look {
            inks: &[('c', 0xec7039), ('w', 0xfff5e6), ('j', 0x7a3b30), ('d', 0x7a3b30), ('i', 0xc9694a), ('R', 0xffc078)],
            face: [TOP, &["ccwwccccwwcc"], FULL, FULL, &["wccccccccccw"], &["wwcwwwwwwcww"], &["wwcwwwwwwcww"], CHIN],
            body: [&["cjjjjjjc"], &["cjjjjjjc"]],
            ears: Some((&[".ww.", "wiiw", "wiic"], (-1, -2), &["ww", "www", "ww"])),
            nose: Nose::Dot(0x5a2a20),
            arm: DARK_ARMS,
            tail: Some(Tail {
                up: &["....jjj.", "...jjjjj", "...ccccc", "...RRRRR", "...ccccc", "..RRRRR.", ".ccccc..", "cccc...."],
                low: &["cRcRcj", "RcRcRj"],
                round: &["jcRRccR", ".cRRccR"],
            }),
            ..PLAIN
        },
        Animal::Penguin => Look {
            inks: &[('c', 0x6c97f2), ('w', 0xffffff), ('d', 0x4f78d6), ('o', 0xffb53d), ('O', 0xf3933a)],
            face: [
                TOP, FULL, &["ccwwwccwwwcc"], &["cwwwwwwwwwwc"], &["cwwwwwwwwwwc"], &["cwwwwwwwwwwc"], &["cwwwwwwwwwwc"],
                &[".cwwwwwwwwc."],
            ],
            body: [&["cwwwwwwc"], &["cwwwwwwc"]],
            nose: Nose::Bill,
            arm: DARK_ARMS,
            foot: 'o',
            tuft: true,
            lying: &[(12, Some(3), true, &["dddd.", ".dddd", "..ddd"]), (17, None, true, &["oo", "oo"])],
            ..PLAIN
        },
        Animal::Bear => Look {
            inks: &[('c', 0xbd8050), ('m', 0xf8d8aa), ('d', 0x94603a), ('w', 0xf8d8aa), ('y', 0xffcf4a), ('q', 0xe58a50)],
            face: [
                TOP, FULL, FULL, FULL, &["ccccmmmmcccc"], &["cccmmmmmmccc"], &["cccmmmmmmccc"], &[".ccmmmmmmcc."],
            ],
            body: [&["ccwwwwcc"], &["cwwwwwwc"]],
            ears: Some((&[".cc.", "cmmc", "cmmc"], (-1, -2), FLAT)),
            nose: Nose::Dot(0x4a2c1e),
            // Honey.
            comfort: Some(&["yyy", "qyq", "qqq", "qqq"]),
            lying: &[(15, None, true, FEET)],
            ..PLAIN
        },
        Animal::Otter => Look {
            inks: &[('c', 0xb28258), ('w', 0xfeedd2), ('d', 0x8a5c3a), ('s', 0xffa9a0), ('S', 0xffdcd6)],
            face: [TOP, FULL, FULL, FULL, &["ccccwwwwcccc"], &["cwwwwwwwwwwc"], PALE, CHIN],
            side: Some(&["dd", "dd"]),
            nose: Nose::Dot(0x4a2c1e),
            tail: Some(Tail {
                up: &["........", "........", ".....cc.", ".....cc.", "....ccc.", "...cccc.", ".ccccc..", "ccccc..."],
                low: &["ccccc.", "cccccc"],
                round: &["..ccccc", "ccccccc"],
            }),
            shell: true,
            lying: &[(13, Some(-2), true, SHELL)],
            ..PLAIN
        },
    })
}

fn stand(look: &Look, pose: &Pose) -> Grid {
    let mut g = Grid::new(look.inks);
    let x = if look.tail.is_some() { 2 } else { 4 };
    // Rows of the body, and the one its feet are in.
    let (tall, base) = (2 + pose.tall, GROUND - pose.up);
    if let Some(tail) = &look.tail {
        if pose.sad {
            g.put((x + 10, GROUND - 1), tail.low);
        } else {
            // Its root stays where it is.
            let by = |j: usize| if j < 5 { pose.wag } else { 0 };
            (0..8).for_each(|j| g.put((x + 9 + by(j), base - 8 + j as i32), &tail.up[j..=j]));
        }
    }
    for j in 0..tall {
        g.put((x + 2, base - tall + j), look.body[(j > 0) as usize]);
    }
    let foot = ink(look.inks, look.foot);
    for (side, from) in [(-1, 0), (1, 5)] {
        let y = base - (pose.foot == side) as i32;
        (0..3).for_each(|i| g.dot((x + 2 + from + i, y), foot));
    }
    if pose.up > 0 {
        // In the air there is more between them.
        for i in [2, 5] {
            place((x + 2 + i, base)).into_iter().for_each(|i| g.dots[i] = None);
        }
    }
    let y = base - tall - 8 + pose.dy;
    for at in (0..8).map(|i| (x + 2 + i, y + 8)) {
        if let Some(ink) = g.at(at) {
            g.dot(at, shaded(ink, 0.16));
        }
    }
    if let Some(wing) = pose.wings.checked_sub(1) {
        let (out, up) = [(11, 9), (10, 4), (10, 2)][wing];
        let part = WINGS[wing];
        g.parts(&[((x + out, base - up), part, false), ((x + 12 - out - part[0].len() as i32, base - up), part, true)], true);
    }
    let paws = [(pose.left, true), (pose.right, false)];
    for (_, left) in paws.into_iter().filter(|p| p.0 == Paw::Out) {
        let arm = look.arm[(tall > 1) as usize];
        g.lay((if left { x } else { x + 10 }, base - tall + (tall > 1) as i32), arm);
    }
    let x = x + pose.dx;
    head(&mut g, look, (x, y), pose, false);
    for (paw, left) in paws {
        let out = (paw == Paw::Wave && look.tail.is_none()) as i32;
        let up = if left { x - 1 - out } else { x + 11 + out };
        match paw {
            Paw::Up => g.lay((up, y + 3), look.arm[2]),
            Paw::Wave => g.lay((up, y + 3 + out), look.arm[2]),
            Paw::Cheek => g.lay((if left { x } else { x + 10 }, y + 6), look.arm[1]),
            Paw::Down | Paw::Out => {}
        }
    }
    if look.shell && pose.left == Paw::Down && pose.right == Paw::Down && tall > 1 {
        g.lay((x - pose.dx + 4, base - 2), if tall > 2 { &SHELL[1..] } else { SHELL });
    }
    if let Some(comfort) = look.comfort.filter(|_| pose.sad) {
        g.lay((16, 13), comfort);
    }
    g
}

fn lie(look: &Look, pose: &Pose) -> Grid {
    let mut g = Grid::new(look.inks);
    let ground = GROUND - pose.up;
    let top = ground - 6 - pose.breath;
    for y in top..=ground {
        g.put((10, y), look.back[(y - top).min(2) as usize]);
    }
    if let Some(tail) = &look.tail {
        g.lay((12, ground - 1), tail.round);
    }
    for (x, y, line, part) in look.lying {
        g.parts(&[((*x, y.map_or(ground - 1, |y| top + y)), part, false)], *line);
    }
    head(&mut g, look, (1, ground - 7), pose, true);
    g
}

/// Its top left corner is that of the face. `line` parts it from the body.
fn head(g: &mut Grid, look: &Look, (x, y): (i32, i32), pose: &Pose, line: bool) {
    let mut all: Vec<Put> = vec![];
    let twitches = |side| pose.twitch == side;
    if let Some((ear, (ex, ey), flat)) = look.ears {
        if pose.ears > 1 {
            all.extend([((x - 2, y + 2), flat, true), ((x + 11, y + 2), flat, false)]);
        } else {
            let down = |side| y + ey + pose.ears.max(twitches(side) as i32);
            all.push(((x + ex + pose.lean, down(-1)), ear, false));
            all.push(((x + 8 - ex + pose.lean, down(1)), ear, true));
        }
    }
    if look.tuft {
        all.push(((x + 5 + pose.lean, y - 1), &["cc"], false));
        if pose.ears == 0 {
            all.push(((x + 6 + pose.lean - (pose.twitch != 0) as i32, y - 2), &["c"], false));
        }
    }
    let behind = pose.face.abs() > 8;
    for (j, row) in look.face.into_iter().enumerate() {
        let row = if pose.face == 0 { row } else { [TOP, FULL][(j % 7 > 0) as usize] };
        all.push(((x + if j < 2 { pose.lean } else { 0 }, y + j as i32), row, false));
    }
    g.parts(&all, line);
    if behind {
        // Rows of feathers, which do not look like a face.
        for (row, from) in [(1, 2), (3, 0), (5, 2)] {
            (from..12).step_by(4).for_each(|i| g.dots(&[(x + i, y + row), (x + i + 1, y + row)], ink(look.inks, 'd')));
        }
        return;
    }
    if pose.face != 0 {
        // What is left of its face on this side.
        g.only = x..=x + 11;
        for (j, row) in look.face.into_iter().enumerate().skip(1).take(6) {
            for (i, letter) in row[0].chars().enumerate() {
                g.dot((x + i as i32 + pose.face, y + j as i32), ink(look.inks, letter));
            }
        }
    }
    let ahead = x;
    let x = x + pose.face;
    if let Some(ear) = look.side {
        for (side, x) in [(-1, x - 1), (1, x + 11)] {
            let y = y + 1 + pose.ears.min(1) - twitches(side) as i32;
            g.parts(&[((x, y), ear, side > 0)], true);
        }
    }

    let beak = matches!(look.nose, Nose::Beak | Nose::Bill);
    let shine = if beak { 0xa3abd0 } else { WHITE };
    for (x, left) in [(x + 2, true), (x + 8, false)] {
        eye(g, (x, y + 3), pose, shine, look.lid.unwrap_or(DARK), left);
    }
    let row = y + 6;
    if pose.blush {
        g.dots(&[(x, row), (x + 1, row), (x + 2, row), (x + 9, row), (x + 10, row), (x + 11, row)], BLUSH);
        g.dots(&[(x + 1, row + 1), (x + 10, row + 1)], BLUSH);
    } else {
        g.dots(&[(x, row), (x + 1, row), (x + 10, row), (x + 11, row)], CHEEK);
    }
    // The two dots in the middle of a row, and those beside them.
    let middle = |y| [(x + 5, y), (x + 6, y)];
    let sides = |y| [(x + 4, y), (x + 7, y)];
    let wide = matches!(pose.mouth, Mouth::Open | Mouth::Yawn);
    match look.nose {
        Nose::Snout => match pose.mouth {
            Mouth::Open | Mouth::Yawn => g.dots(&middle(row + 1), MOUTH),
            Mouth::Smile => g.dots(&middle(row + 1), 0xe07a92),
            Mouth::Frown => g.dots(&middle(row + 1), 0xb04c66),
            Mouth::Small | Mouth::None => {}
        },
        Nose::Beak | Nose::Bill => {
            let (upper, lower) = (ink(look.inks, 'o'), ink(look.inks, 'O'));
            let bill = matches!(look.nose, Nose::Bill);
            g.dots(&middle(row - 1), upper);
            g.dots(&middle(row), if wide { 0xc8445a } else { lower });
            if wide {
                g.dots(&middle(row + 1), lower);
            }
            if bill {
                g.dots(&sides(if wide { row - 1 } else { row }), if wide { upper } else { lower });
            }
        }
        Nose::Dot(nose) => {
            let line = if look.lid.is_some() { 0x4a4a5a } else { 0x7a4234 };
            g.dots(&middle(row - 1), nose);
            match pose.mouth {
                Mouth::Smile => g.dots(&middle(row), 0xf07f8f),
                Mouth::Open | Mouth::Yawn => {
                    g.dots(&middle(row), MOUTH);
                    g.dots(&middle(row + 1), TONGUE);
                    if pose.mouth == Mouth::Yawn {
                        g.dots(&sides(row), MOUTH);
                    }
                }
                Mouth::Frown => {
                    g.dots(&middle(row), line);
                    g.dots(&sides(row + 1), line);
                }
                Mouth::Small => g.dots(&middle(row + 1), line),
                Mouth::None => {}
            }
        }
    }
    g.only = -AROUND..=WIDE as i32;
    wear(g, (ahead, y), pose.on);
}

/// What it has on. The corner is that of its face.
fn wear(g: &mut Grid, (x, y): (i32, i32), on: On) {
    let mut put = |all: &[(i32, i32)], ink| all.iter().for_each(|(i, j)| g.dot((x + i, y + j), ink));
    match on {
        On::Nothing => {}
        On::Mud(n) => {
            const SPLASHES: [&[(i32, i32)]; 4] = [
                &[(9, 1), (10, 1), (9, 2), (10, 2), (11, 2)], &[(1, 1), (2, 1), (1, 2)], &[(4, 0), (5, 0), (5, 1), (6, 1)],
                &[(3, 8), (4, 8), (8, 9), (3, 9), (0, 5)],
            ];
            SPLASHES[..n.min(4)].iter().for_each(|splash| put(splash, 0x99694a));
        }
        On::Snow(deep) => {
            for j in 0..deep {
                let (from, to) = [(3, 8), (2, 9), (4, 7), (5, 6)][j as usize % 4];
                (from..=to).for_each(|i| put(&[(i, [0, 0, -1, -2][j as usize % 4])], if (i + j) % 4 == 0 { 0xcfe4ff } else { WHITE }));
            }
        }
        On::Cap => {
            put(&[(1, 0), (2, 0), (3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0), (10, 0), (1, 1), (10, 1)], WHITE);
            put(&[(2, -1), (3, -1), (4, -1), (5, -1), (6, -1), (7, -1), (8, -1), (9, -1), (10, -1), (11, -1)], 0xf0585c);
            put(&[(4, -2), (5, -2), (6, -2), (7, -2), (8, -2), (9, -2), (10, -2), (11, -2), (12, -1), (12, 0)], 0xd8434c);
            put(&[(6, -3), (7, -3), (8, -3), (9, -3)], 0xf0585c);
            put(&[(12, 1), (13, 1), (12, 2), (13, 2)], WHITE);
        }
        On::Slot => put(&[(3, 1), (4, 1), (5, 1), (6, 1), (7, 1), (8, 1)], 0x8a3350),
        On::Hat => {
            put(&[(3, 0), (4, 0), (7, 0), (8, 0), (4, -2), (7, -2), (5, -4)], 0xffcf4a);
            put(&[(5, 0), (6, 0), (4, -1), (5, -1), (6, -1), (7, -1), (5, -2), (6, -2), (5, -3), (6, -3)], 0x6fb6ff);
            put(&[(5, -5), (6, -5), (6, -4)], 0xff8fb3);
        }
        On::Honey => put(&[(3, 6), (3, 7), (4, 7), (7, 7), (8, 7), (8, 6), (7, 8)], 0xffcf4a),
        On::Leaf => LEAF.each(|(i, j), ink| put(&[(5 + i, j - 3)], ink)),
        On::Wool => {
            put(&[(0, 2), (1, 1), (2, 1), (3, 1), (4, 0), (5, 0), (6, 0), (7, 0), (8, 1), (9, 1), (10, 1), (11, 2)], 0xff8fb3);
            put(&[(1, 7), (2, 8), (3, 8), (4, 9), (5, 9), (6, 8), (7, 8), (8, 8), (9, 9), (2, 10), (3, 9), (8, 10), (7, 10)], 0xff8fb3);
            put(&[(4, -1), (5, -2), (6, -2), (7, -1)], 0xd65c8a);
        }
    }
}

/// Two dots wide and three high. Shut, it reaches a dot further on both sides.
fn eye(g: &mut Grid, (x, y): (i32, i32), pose: &Pose, shine: Ink, lid: Ink, left: bool) {
    let at = x + pose.look;
    let from = match pose.eye {
        Eye::Happy => return g.dots(&[(x - 1, y + 1), (x, y), (x + 1, y), (x + 2, y + 1)], lid),
        Eye::Shut => return g.dots(&[(x - 1, y), (x, y + 1), (x + 1, y + 1), (x + 2, y)], lid),
        Eye::Tight if left => return g.dots(&[(x, y), (x + 1, y + 1), (x + 2, y + 1), (x, y + 2)], lid),
        Eye::Tight => return g.dots(&[(x + 1, y), (x, y + 1), (x - 1, y + 1), (x + 1, y + 2)], lid),
        Eye::Half => 1,
        Eye::Open | Eye::Shiny | Eye::Wet => 0,
    };
    for y in y + from..y + 3 {
        g.dots(&[(at, y), (at + 1, y)], DARK);
    }
    if from == 0 {
        g.dot((at, y), shine);
    }
    match pose.eye {
        Eye::Shiny => g.dot((at + 1, y + 2), GLOW),
        Eye::Wet => g.dots(&[(at, y + 2), (at + 1, y + 2)], TEAR),
        _ => {}
    }
}

const BROWN: &[(char, Ink)] = &[
    ('c', 0xd9a066), ('s', 0xa9744a), ('S', 0xc08655), ('d', 0x8f5f3c), ('o', 0xffa33a), ('O', 0xffd595), ('v', 0x6cc45a),
    ('w', 0xefc793),
];

/// A round loaf with a big soft nose, and an orange on its head.
fn capybara(pose: &Pose) -> Grid {
    let mut g = Grid::new(BROWN);
    // Sad, its head hangs and its ear with it, and the orange lies before it.
    let (dx, dy, ears) = if pose.sad { (pose.dx - 2, pose.dy + 2, 1) } else { (pose.dx, pose.dy, pose.ears) };
    let base = GROUND - pose.up;
    let high = if pose.tall < 0 { 6 } else { 7 + pose.tall };
    for j in 0..high {
        let row: Part = match j + (pose.tall < 0) as i32 {
            0 => &["..ccccccccc"],
            1 => &[".cccccccccc"],
            _ => &["ccccccccccc"],
        };
        g.put((1, base - high + j), row);
    }
    let (coat, foot) = (ink(BROWN, 'c'), ink(BROWN, 'd'));
    if pose.wag != 0 {
        g.dot((0, base - 4 - (pose.wag > 0) as i32), coat);
    }
    for (side, x) in [(-1, 2), (1, 9)] {
        let y = base - (pose.foot == side) as i32;
        g.dots(&[(x, y), (x + 1, y), (x + 2, y)], foot);
    }
    g.dots(&[(3, base - 1), (3, base - 2), (4, base - 3), (5, base - 3)], shaded(coat, 0.22));
    let (x, y) = (7 + dx, GROUND - 10 - pose.tall - pose.up + dy);
    profile(&mut g, (x, y), pose, ears);
    if matches!(pose.left, Paw::Up | Paw::Wave) {
        g.lay((x + 6, y + 8 - (pose.left == Paw::Up) as i32), &["cc", "cc"]);
    }
    let on = (x + 5 + pose.aside, y - 3 - pose.hop);
    orange(&mut g, pose.falls.or(pose.sad.then_some((17, GROUND - 2))).unwrap_or(on), pose.tilt);
    g
}

/// The same, lying.
fn loaf(pose: &Pose) -> Grid {
    let mut g = Grid::new(BROWN);
    let top = GROUND - 6 - pose.breath;
    for y in top..=GROUND {
        let row: Part = match y - top {
            0 => &["..ccccccc.."],
            1 => &[".cccccccccc"],
            _ => &["cccccccccccc"],
        };
        g.put((1, y), row);
    }
    g.dots(&[(2, GROUND), (3, GROUND), (4, GROUND)], ink(BROWN, 'd'));
    profile(&mut g, (7, GROUND - 7), pose, 0);
    orange(&mut g, (12, GROUND - 10), 0);
    g
}

/// The capybara's head, from the side.
fn profile(g: &mut Grid, (x, y): (i32, i32), pose: &Pose, ears: i32) {
    const HEAD: Part = &[
        ".cccccccc..", "ccccccccccs", "ccccccccSss", "ccccccccSss", "ccccccccSss", "ccccccccSss", "ccccccccSss", ".cccccccss.",
    ];
    let ear = ((x + 1, y - 2 + ears.max((pose.twitch != 0) as i32)), &[".dd", "ddd", "ddd"] as Part, false);
    g.parts(&[ear, ((x, y), HEAD, false)], true);
    g.dots(&[(x + 3, y), (x + 4, y)], ink(BROWN, 'w'));
    // Shut, its eye is lower than that of the others.
    let low = matches!(pose.eye, Eye::Shut | Eye::Happy) as i32;
    eye(g, (x + 4, y + 2 + low), pose, WHITE, DARK, false);
    if pose.blush {
        g.dots(&[(x + 1, y + 5), (x + 2, y + 5), (x + 3, y + 5), (x + 1, y + 6), (x + 2, y + 6), (x + 3, y + 6)], BLUSH);
    } else {
        g.dots(&[(x + 1, y + 5), (x + 2, y + 5)], CHEEK);
    }
    g.dot((x + 9, y + 3), DARK);
    let line = 0x6b3a26;
    match pose.mouth {
        Mouth::Smile => g.dots(&[(x + 7, y + 5), (x + 8, y + 6), (x + 9, y + 6)], line),
        Mouth::Open => {
            g.dots(&[(x + 7, y + 5), (x + 8, y + 5), (x + 9, y + 5)], line);
            g.dots(&[(x + 8, y + 6), (x + 9, y + 6)], TONGUE);
        }
        Mouth::Yawn => {
            (7..10).for_each(|i| g.dots(&[(x + i, y + 5), (x + i, y + 6)], MOUTH));
            g.dots(&[(x + 8, y + 7), (x + 9, y + 7)], TONGUE);
        }
        Mouth::Frown => g.dots(&[(x + 7, y + 6), (x + 8, y + 5), (x + 9, y + 5)], line),
        Mouth::Small | Mouth::None => g.dots(&[(x + 8, y + 6), (x + 9, y + 6)], line),
    }
}

fn orange(g: &mut Grid, at: (i32, i32), tilt: i32) {
    g.lay(at, match tilt {
        0 => &[".v.", "oOo", "ooo"],
        1.. => &["..v", "oOo", "ooo"],
        _ => &["v..", "Ooo", "ooo"],
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_are_whole() {
        for look in Animal::ALL.into_iter().filter_map(look) {
            let known = |part: Part| part.iter().flat_map(|r| r.chars()).all(|c| c == '.' || look.inks.iter().any(|i| i.0 == c));
            let wide = |part: Part, wide: usize| part.len() == 1 && part[0].len() == wide && known(part);
            assert!(look.face.into_iter().all(|row| wide(row, 12)));
            assert!(look.body.into_iter().all(|row| wide(row, 8)));
            assert!(look.back.into_iter().all(|row| wide(row, 9)));
            assert!(look.lying.iter().all(|l| known(l.3)) && look.comfort.is_none_or(known) && look.side.is_none_or(known));
            assert!(look.arm.into_iter().all(known) && look.inks.iter().any(|i| i.0 == look.foot));
            assert!(look.ears.is_none_or(|(ear, _, flat)| known(ear) && known(flat) && ear.iter().all(|r| r.len() == 4)));
            assert!(look.tail.is_none_or(|t| t.up.len() == 8 && known(t.up) && known(t.low) && known(t.round)));
        }
    }

    #[test]
    fn a_name_finds_its_pet() {
        for animal in Animal::ALL {
            assert_eq!(Animal::named(&animal.name().to_lowercase()), Some(animal));
        }
        assert_eq!((Animal::named("no"), Animal::named("")), (None, None));
    }
}
