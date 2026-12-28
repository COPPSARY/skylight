//! What makes glass look thick. A pane is flat in the middle and curves down to
//! its edge, where it bends light, so what is behind bunches up along it. The
//! curve and its numbers come from the glass of Skylight Control.
//!
//! The compositor cannot bend a picture. So it is done here, when what is behind
//! has changed, which takes a few milliseconds. After that there are only two
//! plain pictures to show: the pane, and a frame for its edge.

mod pixels;

pub use pixels::{shrink, under, Raw, Squares};

/// How wide the curve is and how far it moves light at most, in DIPs, and both
/// for a body of a height of 1. A low one has less room for them.
const BEZEL: (f32, f32) = (17.0, 0.36);
const BEND: (f32, f32) = (34.0, 0.42);
/// Ordinary glass.
const DENSITY: f32 = 1.5;
/// From here on the frame lets more and more of the flat pane through.
const FLAT: f32 = 0.6;
/// How blurred the edge is for a pane of 1. Clear, it would show words in pieces.
pub const RIM: f32 = 0.3;
/// Light that falls into the curve.
const SHEEN: f32 = 0.5;
/// How much more blue bends than red.
const FRINGE: f32 = 0.14;
/// How much clearer than the rest the very edge is.
const CLEAR: f32 = 0.45;
/// How much of what is beside the glass its edge mirrors, where it is steepest.
const MIRROR: f32 = 0.35;
/// How much of the light on the edge has the colour of what is mirrored there.
const ECHO: f32 = 0.5;
/// How much darker the curve is on the side away from the light, with an edge
/// that is at least half as strong as it can be.
const SHADE: f32 = 0.34;
/// Where the light comes from: above, and a little from the left.
const SUN: (f32, f32) = (-0.6, -0.8);

/// What is behind the glass, blurred as much as the edge is, and how many
/// pixels on the screen one of it stands for.
pub struct Pane {
    pub pixels: Vec<u8>,
    pub size: (u32, u32),
    pub per: (f32, f32),
}

/// The glass over it, all in pixels on the screen. `up` is how much of it is
/// above the edge of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub left: f32,
    pub size: (f32, f32),
    pub up: f32,
    pub round: f32,
    pub scale: f32,
}

/// How the glass looks. Colours are BGR, and the rest goes from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// What colours the glass, and how much of it.
    pub tint: [u8; 3],
    pub cover: f32,
    /// The light on it: its colour, how strong it is right on the edge, how many
    /// pixels wide that is, and how strong it is in the curve.
    pub light: [u8; 3],
    pub edge: f32,
    pub pen: f32,
    pub shine: f32,
    /// Every so many pixels of the edge become one.
    pub fine: f32,
}

/// Picture of the edge, with nothing in its middle. Within `inset` of its own
/// pixels from the sides it must not be stretched, and each is `per` wide.
pub struct Frame {
    pub pixels: Vec<u8>,
    pub size: (u32, u32),
    pub inset: f32,
    pub per: f32,
}

/// How far light is moved at a place in the curve, before it is made to fit.
fn moved(at: f32) -> f32 {
    let left = 1.0 - at.clamp(0.002, 1.0);
    // A rounded square, which flows into the flat part.
    let height = (1.0 - left.powi(4)).powf(0.25);
    let hit = (left / height).powi(3).atan();
    let inside = (hit.sin() / DENSITY).asin();
    (hit - inside).tan() * (height + 0.35)
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// What a place in the curve does with light: how far each colour is moved, where
/// it mirrors, and how much of what is seen, of the tint and of the light there is.
struct Spot {
    bends: [(f32, f32); 3],
    beside: (f32, f32),
    seen: f32,
    tint: [f32; 3],
    mirror: f32,
    solid: f32,
    lit: (f32, f32),
    line: f32,
    sheen: f32,
}

/// Draws the edge, with the colour of the glass in it. It bends what is behind,
/// mirrors what is beside it, and is bright only where the light meets it and
/// where that comes out again.
pub fn frame(pane: &Pane, body: &Body, look: &Look) -> Frame {
    let fine = look.fine;
    let (w, h) = (body.size.0.max(1.0), body.size.1.max(1.0));
    let half = (w / 2.0, (h + body.up) / 2.0);
    let bezel = (BEZEL.0 * body.scale).min(h * BEZEL.1);
    let bend = (BEND.0 * body.scale).min(h * BEND.1);
    let round = body.round.min(h / 2.0).min(half.0);
    let size = ((w / fine).ceil() as u32, ((h + body.up) / fine).ceil() as u32);
    let inset = ((round.max(bezel) / fine).ceil() + 1.0).min(size.0.min(size.1) as f32 / 2.0);

    let way: Vec<f32> = (0..=64).map(|i| moved(i as f32 / 64.0)).collect();
    let most = way.iter().copied().fold(0.0, f32::max);
    // How far inside the edge a place is, and which way out is.
    let edge = |x: f32, y: f32| {
        let (a, b) = (x.abs() - (half.0 - round), y.abs() - (half.1 - round));
        let (deep, out) = if a > 0.0 && b > 0.0 {
            let far = a.hypot(b).max(0.001);
            (round - far, (a / far, b / far))
        } else if a > b {
            (round - a, (1.0, 0.0))
        } else {
            (round - b, (0.0, 1.0))
        };
        (deep, (x.signum() * out.0, y.signum() * out.1))
    };
    // All that is the same along a straight side.
    let spot = |(deep, out): (f32, (f32, f32))| {
        if deep >= bezel {
            return None;
        }
        let at = (deep / bezel).clamp(0.0, 1.0);
        let steep = 1.0 - at;
        // Facing the light, or across from it, where some comes out again.
        let facing = out.0 * SUN.0 + out.1 * SUN.1;
        let (to_it, from_it) = (facing.max(0.0), (-facing).max(0.0));
        let by = way[(at * 64.0) as usize] / most * bend;
        let shade = 1.0 - SHADE * (look.edge * 2.0).min(1.0) * smooth(look.pen * 0.6, look.pen * 1.8, deep) * steep.powi(3) * (1.0 - 0.6 * to_it);
        let cover = look.cover * (1.0 - CLEAR * steep * steep);
        let mirror = MIRROR * steep.powi(4);
        let solid = 1.0 - smooth(FLAT, 1.0, at);
        Some(Spot {
            // Blue comes first.
            bends: std::array::from_fn(|c| { let by = by * (1.0 + FRINGE * (1.0 - c as f32)); (out.0 * by, out.1 * by) }),
            beside: (-out.0 * bezel * steep, -out.1 * bezel * steep),
            seen: (1.0 - cover) * shade * (1.0 - mirror),
            tint: std::array::from_fn(|c| look.tint[c] as f32 * cover * shade * (1.0 - mirror)),
            mirror, solid,
            lit: (to_it * to_it, 0.7 * from_it * from_it),
            line: look.edge * smooth(look.pen + 0.9, look.pen * 0.35, deep),
            sheen: SHEEN * look.shine * steep.powi(3),
        })
    };
    let paint = |s: &Spot, x: f32, y: f32, to: &mut [u8; 4]| {
        let (left, top) = (body.left + half.0 + x, half.1 - body.up + y);
        // Along a straight side the light is lost with the distance from its corner.
        let along = -(x / half.0 + y / half.1) / 2.0;
        let mut lit = 0.0;
        if s.lit.0 > 0.0 {
            lit += s.lit.0 * (0.22 + 0.78 * smooth(-0.1, 0.95, along));
        }
        if s.lit.1 > 0.0 {
            lit += s.lit.1 * (0.15 + 0.85 * smooth(-0.1, 0.95, -along));
        }
        let mirrored = pane.at(left - s.beside.0, top - s.beside.1);
        let bright = mirrored[0].max(mirrored[1]).max(mirrored[2]).max(1.0);
        // Glass shows less light in front of something dark.
        let much = 0.4 + 0.6 * bright / 255.0;
        let shine = ((s.line * (0.22 + 2.1 * lit) + s.sheen * (0.15 + lit)) * much).min(1.0);
        let seen: [Ink; 3] = s.bends.map(|b| pane.at(left - b.0, top - b.1));
        let (own, echo) = (1.0 - ECHO, ECHO / bright);
        for c in 0..3 {
            let glass = seen[c][c] * s.seen + s.tint[c] + mirrored[c] * s.mirror;
            let light = look.light[c] as f32 * (own + echo * mirrored[c]);
            // Never below nothing or above 255, so it can be cut off without a look.
            to[c] = ((glass + (light - glass).max(0.0) * shine) * s.solid + 0.5) as i32 as u8;
        }
        to[3] = (255.0 * s.solid + 0.5) as i32 as u8;
    };
    // From the middle of the body.
    let (over, down) = (|x: usize| (x as f32 + 0.5) * fine - half.0, |y: usize| (y as f32 + 0.5) * fine - half.1);
    let mut pixels = vec![0u8; (size.0 * size.1 * 4) as usize];
    // Beside the corners there is only something at both ends of a row.
    let (ends, wide, tall) = (inset as usize, size.0 as usize, size.1 as usize);
    // Between the corners, and not closer to the left or the right than to the top.
    let level = |x: f32, y: f32| { let a = x.abs() - (half.0 - round); a <= 0.0 && a <= y.abs() - (half.1 - round) };
    let sides: Vec<(usize, Option<Spot>)> = (0..ends).chain(wide - ends..wide).map(|x| (x, spot(edge(over(x), 0.0)))).collect();
    let draw = |first: usize, rows: &mut [u8]| for (y, row) in rows.chunks_exact_mut(wide * 4).enumerate() {
        let y = first + y;
        let row = row.as_chunks_mut::<4>().0;
        let v = down(y);
        if y < ends || y + ends >= tall {
            let whole = spot(edge(0.0, v));
            for (x, to) in row.iter_mut().enumerate() {
                let u = over(x);
                if level(u, v) {
                    if let Some(s) = &whole { paint(s, u, v, to) }
                } else if let Some(s) = spot(edge(u, v)) {
                    paint(&s, u, v, to);
                }
            }
        } else {
            for (x, s) in &sides {
                if let Some(s) = s { paint(s, over(*x), v, &mut row[*x]) }
            }
        }
    };
    // The top and the bottom are the most work, so they are shared out if it is large.
    let cuts: Vec<usize> = if tall * wide < 20_000 { vec![tall] } else { vec![(ends / 2).max(1), ends.max(1), (tall - ends / 2).max(ends + 1), tall] };
    std::thread::scope(|on| {
        let (mut rest, mut from) = (&mut pixels[..], 0);
        for to in cuts.into_iter().map(|c| c.min(tall)) {
            if to <= from {
                continue;
            }
            let (part, more) = std::mem::take(&mut rest).split_at_mut((to - from) * wide * 4);
            let first = std::mem::replace(&mut from, to);
            rest = more;
            if to == tall {
                draw(first, part);
            } else {
                on.spawn(move || draw(first, part));
            }
        }
    });
    Frame { pixels, size, inset, per: fine }
}

impl Pane {
    /// What there is at a place on the screen, between the four pixels around it.
    #[inline(always)]
    fn at(&self, x: f32, y: f32) -> Ink {
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let x = (x / self.per.0 - 0.5).max(0.0).min((w - 1) as f32);
        let y = (y / self.per.1 - 0.5).max(0.0).min((h - 1) as f32);
        let (left, top) = (x as i32, y as i32);
        let (x, y) = (x - left as f32, y - top as f32);
        let (right, low) = ((left + 1).min(w - 1), (top + 1).min(h - 1));
        let all = self.pixels.as_chunks::<4>().0;
        let one = |x: i32, y: i32| all[(y * w + x) as usize].map(f32::from);
        let (a, b, c, d) = (one(left, top), one(right, top), one(left, low), one(right, low));
        std::array::from_fn(|i| {
            let (up, down) = (a[i] + (b[i] - a[i]) * x, c[i] + (d[i] - c[i]) * x);
            up + (down - up) * y
        })
    }
}

/// What is done to a picture of what is behind: how blurred it gets for the pane
/// and for its edge, in pixels on the screen, how strong its colours, and how much
/// darker it gets where it is white, as text on it is white too.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Haze {
    pub blur: f32,
    pub rim: f32,
    pub vivid: f32,
    pub dim: f32,
}

impl Haze {
    /// The picture for the pane, and the one for its edge.
    pub fn over(&self, pixels: &[u8], size: (u32, u32), per: f32) -> [Vec<u8>; 2] {
        let sum: u64 = pixels.as_chunks::<4>().0.iter().map(|p| p[0] as u64 * 72 + p[1] as u64 * 715 + p[2] as u64 * 213).sum();
        let light = sum as f32 / 255_000.0 / (pixels.len() / 4).max(1) as f32;
        let left = 1.0 - self.dim * light;
        let mut room = Room::default();
        [self.blur, self.rim].map(|blur| {
            let mut soft = room.soften(pixels, size, blur / per, self.vivid);
            if self.dim > 0.0 {
                let less: [u8; 256] = std::array::from_fn(|v| (v as f32 * left + 0.5) as u8);
                soft.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[..3].iter_mut().for_each(|c| *c = less[*c as usize]));
            }
            soft
        })
    }
}

/// Blurs a small opaque BGRA picture, whose edges go on for ever, and makes its
/// colours stronger. `blur` is the standard deviation, in its own pixels.
pub fn soften(pixels: &[u8], size: (u32, u32), blur: f32, vivid: f32) -> Vec<u8> {
    Room::default().soften(pixels, size, blur, vivid)
}

/// The last of the four means nothing, but four at a time are what a processor does best.
type Ink = [f32; 4];
/// So many rows are done at once, side by side in one long line.
const ROWS: usize = 4;
type Line = [f32; ROWS * 4];

/// What blurring needs, kept from one picture to the next.
#[derive(Default)]
struct Room {
    all: Vec<Ink>,
    turned: Vec<Ink>,
    row: Vec<Line>,
    next: Vec<Line>,
}

impl Room {
    fn soften(&mut self, pixels: &[u8], (w, h): (u32, u32), blur: f32, vivid: f32) -> Vec<u8> {
        let (w, h) = (w as usize, h as usize);
        self.all.clear();
        self.all.extend(pixels.as_chunks::<4>().0.iter().map(|p| p.map(f32::from)));
        if blur > 0.05 && w > 0 && h > 0 {
            // Three plain averages, one after the other, are as good as the real thing.
            let reach = ((4.0 * blur * blur + 1.0).sqrt() - 1.0) / 2.0;
            self.across(w, reach);
            self.across(h, reach);
        }
        let mut out = vec![255; self.all.len() * 4];
        for (to, [b, g, r, _]) in out.as_chunks_mut::<4>().0.iter_mut().zip(&self.all) {
            let grey = 0.072 * b + 0.715 * g + 0.213 * r;
            let [b, g, r] = [b, g, r].map(|c| (grey + (c - grey) * vivid + 0.5) as u8);
            *to = [b, g, r, 255];
        }
        out
    }

    /// Averages along the rows, and turns the picture on its side.
    fn across(&mut self, w: usize, reach: f32) {
        let h = self.all.len() / w;
        let (whole, part) = (reach as usize, reach.fract());
        let one = 1.0 / (2.0 * reach + 1.0);
        // The first and the last go on beyond the ends, so nothing has to look for them.
        let room = whole + 1;
        let Self { all, turned, row, next } = self;
        turned.resize(all.len(), [0.0; 4]);
        row.resize(w + room * 2, [0.0; ROWS * 4]);
        next.resize(w + room * 2, [0.0; ROWS * 4]);
        for y in (0..h).step_by(ROWS) {
            let many = ROWS.min(h - y);
            for n in 0..many {
                for (to, from) in row[room..room + w].iter_mut().zip(&all[(y + n) * w..][..w]) {
                    to[n * 4..][..4].copy_from_slice(from);
                }
            }
            for _ in 0..3 {
                let (first, last) = (row[room], row[room + w - 1]);
                row[..room].fill(first);
                row[room + w..].fill(last);
                let mut sum = [0.0f32; ROWS * 4];
                for p in &row[1..room * 2] {
                    (0..ROWS * 4).for_each(|i| sum[i] += p[i]);
                }
                let (before, gone, after) = (&row[..w], &row[1..][..w], &row[room * 2..][..w]);
                for (x, to) in next[room..][..w].iter_mut().enumerate() {
                    let (before, gone, after) = (&before[x], &gone[x], &after[x]);
                    let mut now = [0.0; ROWS * 4];
                    for i in 0..ROWS * 4 {
                        now[i] = (sum[i] + (before[i] + after[i]) * part) * one;
                    }
                    for i in 0..ROWS * 4 {
                        sum[i] += after[i] - gone[i];
                    }
                    *to = now;
                }
                std::mem::swap(row, next);
            }
            for (x, from) in row[room..][..w].iter().enumerate() {
                let to = &mut turned[x * h + y..][..many];
                to.iter_mut().zip(from.as_chunks::<4>().0).for_each(|(to, p)| *to = *p);
            }
        }
        std::mem::swap(all, turned);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Look = Look { tint: [0; 3], cover: 0.0, light: [255; 3], edge: 0.0, pen: 1.0, shine: 0.0, fine: 2.0 };

    #[test]
    fn light_bends_less_and_less_towards_the_flat_middle() {
        let way: Vec<f32> = (0..=20).map(|i| moved(i as f32 / 20.0)).collect();
        let top = way.iter().position(|w| *w == way.iter().copied().fold(0.0, f32::max)).unwrap();
        assert!(top <= 2, "{way:?}");
        assert!(way[top..].windows(2).all(|w| w[0] > w[1]) && way[20].abs() < 0.001, "{way:?}");
        // Never as far as the middle, or it would show things upside down.
        assert!(BEND.1 * (1.0 + FRINGE) < 0.5 && BEZEL.1 < 0.5);
    }

    /// Dark on the left and light on the right, 400 x 100 on the screen.
    fn ramp() -> Pane {
        let pixels = (0..25).flat_map(|_| (0..100).flat_map(|x| [x as u8 * 2, x as u8 * 2, x as u8 * 2, 255])).collect();
        Pane { pixels, size: (100, 25), per: (4.0, 4.0) }
    }

    fn plain(v: u8) -> Pane {
        Pane { pixels: [v, v, v, 255].repeat(100 * 25), size: (100, 25), per: (4.0, 4.0) }
    }

    const BODY: Body = Body { left: 100.0, size: (200.0, 80.0), up: 0.0, round: 30.0, scale: 1.0 };

    fn at(f: &Frame, x: usize, y: usize) -> [u8; 4] {
        f.pixels.as_chunks::<4>().0[y * f.size.0 as usize + x]
    }

    #[test]
    fn a_square_is_the_same_on_its_side() {
        for round in [0.0, 4.0, 12.0, 60.0] {
            let body = Body { left: 100.0, size: (120.0, 120.0), up: 0.0, round, scale: 1.0 };
            let f = frame(&plain(90), &body, &Look { fine: 1.0, ..PLAIN });
            for (x, y) in (0..120).flat_map(|y| (0..120).map(move |x| (x, y))) {
                assert_eq!(at(&f, x, y), at(&f, y, x), "round {round}, at {x} {y}");
            }
        }
    }

    #[test]
    fn the_edge_shows_what_is_further_inside_and_the_middle_is_empty() {
        let f = frame(&ramp(), &BODY, &PLAIN);
        assert_eq!((f.size, f.per, f.pixels.len()), ((100, 40), 2.0, 100 * 40 * 4));
        // 100 on the screen is a value of 50, and 300 is 150.
        let ([left, .., a], [right, .., b]) = (at(&f, 3, 20), at(&f, 96, 20));
        assert_eq!((a, b), (255, 255));
        assert!(left > 53 && right < 147, "{left} {right}");
        assert_eq!(at(&f, 50, 20)[3], 0);
        // Nothing but the four corners is left as it is when it is stretched.
        assert!(f.inset >= 15.0 && f.inset <= 20.0, "{}", f.inset);
    }

    #[test]
    fn blue_bends_more_than_red() {
        let [b, g, r, _] = at(&frame(&ramp(), &BODY, &PLAIN), 1, 20);
        assert!(b > g && g > r, "{b} {g} {r}");
    }

    #[test]
    fn only_edges_that_meet_the_light_are_bright() {
        let look = Look { edge: 0.6, shine: 0.4, fine: 1.0, ..PLAIN };
        let f = frame(&plain(90), &BODY, &look);
        assert!(f.pixels.as_chunks::<4>().0.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])), "premultiplied");
        // Top left, top right, bottom right and bottom left, on the curve.
        let [lit, side, out, far] = [(9, 9), (190, 9), (190, 70), (9, 70)].map(|(x, y)| at(&f, x, y)[0]);
        assert!(lit > side + 25 && lit > far + 25, "{lit} {side} {out} {far}");
        assert!(out > side && out > far, "{lit} {side} {out} {far}");
        // It is glass, not paint: in front of black there is much less of it.
        assert!(at(&frame(&plain(0), &BODY, &look), 9, 9)[0] + 40 < lit);
    }

    #[test]
    fn the_light_takes_on_the_colour_beside_it() {
        let red = Pane { pixels: [0, 0, 220, 255].repeat(100 * 25), size: (100, 25), per: (4.0, 4.0) };
        let [b, _, r, _] = at(&frame(&red, &BODY, &Look { edge: 0.6, fine: 1.0, ..PLAIN }), 9, 9);
        assert!(r > b + 60, "{r} {b}");
    }

    #[test]
    fn any_size_has_an_edge() {
        for size in [(0.0, 0.0), (1.0, 1.0), (3.0, 90.0), (56.0, 56.0), (1100.0, 700.0), (1100.0, 30.0)] {
            for (up, fine) in [(0.0, 1.0), (90.0, 2.0)] {
                let body = Body { left: -20.0, size, up, round: 63.0, scale: 1.5 };
                let f = frame(&ramp(), &body, &Look { fine, ..PLAIN });
                assert_eq!(f.pixels.len(), (f.size.0 * f.size.1 * 4) as usize);
                assert!(f.inset * 2.0 <= f.size.0.min(f.size.1) as f32, "{size:?}");
            }
        }
    }

    #[test]
    fn a_large_edge_is_the_same_on_both_sides() {
        let look = Look { fine: 1.0, ..PLAIN };
        let f = frame(&plain(120), &Body { left: 0.0, size: (400.0, 300.0), ..BODY }, &look);
        for (x, y) in [(3, 150), (40, 2), (8, 40), (60, 5)] {
            assert_eq!(at(&f, x, y)[3], at(&f, 399 - x, 299 - y)[3]);
            assert_eq!(at(&f, x, y)[3], 255);
        }
    }

    #[test]
    fn white_gets_darker_and_black_stays() {
        let haze = Haze { blur: 4.0, rim: 1.0, vivid: 1.0, dim: 0.4 };
        let one = |v: u8| haze.over(&[v, v, v, 255].repeat(20 * 10), (20, 10), 4.0).map(|p| p[0]);
        assert_eq!((one(255), one(0)), ([153; 2], [0; 2]));
    }

    #[test]
    fn softening_spreads_evenly_and_keeps_plain_colours() {
        // White dot in the middle of 41 x 21 black pixels.
        let (w, h) = (41u32, 21u32);
        let mut dot = [0, 0, 0, 255].repeat((w * h) as usize);
        let middle = ((10 * w + 20) * 4) as usize;
        dot[middle..middle + 3].fill(255);
        let at = |all: &[u8], x: u32, y: u32| all[((y * w + x) * 4) as usize];
        assert_eq!(soften(&dot, (w, h), 0.0, 1.0), dot);
        let soft = soften(&dot, (w, h), 1.5, 1.0);
        assert_eq!(soft.len(), dot.len());
        assert!((14..=22).contains(&at(&soft, 20, 10)), "{}", at(&soft, 20, 10));
        for (x, y) in [(18, 10), (20, 8)] {
            assert!(at(&soft, x, y) < at(&soft, 20, 10) && at(&soft, x, y) > 0);
            assert_eq!(at(&soft, x, y), at(&soft, 40 - x, 20 - y), "the same on both sides");
        }
        // As dark at the edge as in the middle, however far it reaches.
        let plain = [10, 90, 200, 255].repeat((w * h) as usize);
        assert_eq!(soften(&plain, (w, h), 30.0, 1.0), plain);
        assert_eq!(&soften(&plain, (w, h), 0.0, 0.0)[..4], &[108, 108, 108, 255]);
        // Never past the ends of a colour.
        assert_eq!(&soften(&[0, 0, 255, 255], (1, 1), 2.0, 2.0)[..], &[0, 0, 255, 255]);
    }
}
