//! What makes glass look thick. A pane is flat in the middle and curves down to
//! its edge, where it bends light, so what is behind bunches up along it. The
//! curve and its numbers come from the glass of Skylight Control.
//!
//! The compositor cannot bend a picture. So it is done here, when what is behind
//! has changed, which takes a few milliseconds. After that there are only two
//! plain pictures to show: the pane, and a frame for its edge.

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
    let dot = |x: usize, y: usize, to: &mut [u8; 4]| {
        // From the middle of the body.
        let x = (x as f32 + 0.5) * fine - half.0;
        let y = (y as f32 + 0.5) * fine - half.1;
        let (a, b) = (x.abs() - (half.0 - round), y.abs() - (half.1 - round));
        // How far inside the edge, and which way out is.
        let (deep, out) = if a > 0.0 && b > 0.0 {
            let far = a.hypot(b).max(0.001);
            (round - far, (a / far, b / far))
        } else if a > b {
            (round - a, (1.0, 0.0))
        } else {
            (round - b, (0.0, 1.0))
        };
        if deep >= bezel {
            return;
        }
        let at = (deep / bezel).clamp(0.0, 1.0);
        let steep = 1.0 - at;
        let out = (x.signum() * out.0, y.signum() * out.1);
        let from = |by: f32| pane.near(body.left + half.0 + x - out.0 * by, half.1 - body.up + y - out.1 * by);
        let by = way[(at * 64.0) as usize] / most * bend;
        let cover = look.cover * (1.0 - CLEAR * steep * steep);

        // Facing the light, or across from it, where some comes out again. Along
        // a straight side it is lost with the distance from its corner.
        let facing = out.0 * SUN.0 + out.1 * SUN.1;
        let along = -(x / half.0 + y / half.1) / 2.0;
        let (to_it, from_it) = (facing.max(0.0), (-facing).max(0.0));
        let lit = to_it * to_it * (0.22 + 0.78 * smooth(-0.1, 0.95, along)) + 0.7 * from_it * from_it * (0.15 + 0.85 * smooth(-0.1, 0.95, -along));

        let beside = from(-bezel * steep);
        let mirrored: [f32; 3] = std::array::from_fn(|c| pane.one(&beside, c));
        let bright = mirrored.iter().copied().fold(1.0, f32::max);
        let mirror = MIRROR * steep.powi(4);
        let shade = 1.0 - SHADE * (look.edge * 2.0).min(1.0) * smooth(look.pen * 0.6, look.pen * 1.8, deep) * steep.powi(3) * (1.0 - 0.6 * to_it);
        // Glass shows less light in front of something dark.
        let much = 0.4 + 0.6 * bright / 255.0;
        let line = look.edge * (0.22 + 2.1 * lit) * smooth(look.pen + 0.9, look.pen * 0.35, deep);
        let shine = ((line + SHEEN * look.shine * steep.powi(3) * (0.15 + lit)) * much).min(1.0);
        let solid = 1.0 - smooth(FLAT, 1.0, at);
        for c in 0..3 {
            // Blue comes first.
            let seen = pane.one(&from(by * (1.0 + FRINGE * (1.0 - c as f32))), c);
            let glass = (seen + (look.tint[c] as f32 - seen) * cover) * shade;
            let glass = glass + (mirrored[c] - glass) * mirror;
            let light = look.light[c] as f32 * (1.0 - ECHO + ECHO * mirrored[c] / bright);
            to[c] = ((glass + (light - glass).max(0.0) * shine) * solid + 0.5) as u8;
        }
        to[3] = (255.0 * solid + 0.5) as u8;
    };
    let mut pixels = vec![0u8; (size.0 * size.1 * 4) as usize];
    // Beside the corners there is only something at both ends of a row.
    let (ends, wide, tall) = (inset as usize, size.0 as usize, size.1 as usize);
    let draw = |first: usize, rows: &mut [u8]| for (y, row) in rows.chunks_exact_mut(wide * 4).enumerate() {
        let y = first + y;
        let row = row.as_chunks_mut::<4>().0;
        if y < ends || y + ends >= tall {
            row.iter_mut().enumerate().for_each(|(x, to)| dot(x, y, to));
        } else {
            row[..ends].iter_mut().enumerate().for_each(|(x, to)| dot(x, y, to));
            row[wide - ends..].iter_mut().enumerate().for_each(|(x, to)| dot(wide - ends + x, y, to));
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
    /// The four pixels around a place on the screen, and how much each counts.
    #[inline]
    fn near(&self, x: f32, y: f32) -> [(usize, f32); 4] {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let x = (x / self.per.0 - 0.5).clamp(0.0, (w - 1) as f32);
        let y = (y / self.per.1 - 0.5).clamp(0.0, (h - 1) as f32);
        let (left, top) = (x as usize, y as usize);
        let (right, low) = ((left + 1).min(w - 1), (top + 1).min(h - 1));
        let (x, y) = (x - left as f32, y - top as f32);
        [(top * w + left, (1.0 - x) * (1.0 - y)), (top * w + right, x * (1.0 - y)), (low * w + left, (1.0 - x) * y), (low * w + right, x * y)]
    }

    /// One colour there.
    #[inline]
    fn one(&self, near: &[(usize, f32); 4], c: usize) -> f32 {
        near.iter().map(|(at, part)| self.pixels[at * 4 + c] as f32 * part).sum()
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
        [self.blur, self.rim].map(|blur| {
            let mut soft = soften(pixels, size, blur / per, self.vivid);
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
pub fn soften(pixels: &[u8], (w, h): (u32, u32), blur: f32, vivid: f32) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut all: Vec<[f32; 3]> = pixels.as_chunks::<4>().0.iter().map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
    if blur > 0.05 && w > 0 && h > 0 {
        // Three plain averages, one after the other, are as good as the real thing.
        let reach = ((4.0 * blur * blur + 1.0).sqrt() - 1.0) / 2.0;
        all = across(&all, w, reach);
        all = across(&all, h, reach);
    }
    let mut out = Vec::with_capacity(all.len() * 4);
    for [b, g, r] in all {
        let grey = 0.072 * b + 0.715 * g + 0.213 * r;
        let [b, g, r] = [b, g, r].map(|c| (grey + (c - grey) * vivid + 0.5) as u8);
        out.extend([b, g, r, 255]);
    }
    out
}

/// Averages along the rows, and turns the picture on its side.
fn across(all: &[[f32; 3]], w: usize, reach: f32) -> Vec<[f32; 3]> {
    let h = all.len() / w;
    let (whole, part) = (reach as isize, reach.fract());
    let mut out = vec![[0.0; 3]; all.len()];
    let (mut row, mut next) = (vec![[0.0; 3]; w], vec![[0.0; 3]; w]);
    for (y, from) in all.chunks_exact(w).enumerate() {
        row.copy_from_slice(from);
        for _ in 0..3 {
            let at = |x: isize| row[x.clamp(0, w as isize - 1) as usize];
            let mut sum = [0.0f32; 3];
            (-whole..=whole).for_each(|x| (0..3).for_each(|c| sum[c] += at(x)[c]));
            for (x, to) in next.iter_mut().enumerate() {
                let x = x as isize;
                let (before, after) = (at(x - whole - 1), at(x + whole + 1));
                let gone = at(x - whole);
                for c in 0..3 {
                    to[c] = (sum[c] + (before[c] + after[c]) * part) / (2.0 * reach + 1.0);
                    sum[c] += after[c] - gone[c];
                }
            }
            std::mem::swap(&mut row, &mut next);
        }
        row.iter().enumerate().for_each(|(x, p)| out[x * h + y] = *p);
    }
    out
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
