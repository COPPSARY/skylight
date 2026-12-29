//! What makes glass look thick. A pane is flat in the middle and curves down to
//! its edge, where it bends light, so what is behind bunches up along it. The
//! curve and its numbers come from the glass of Skylight Control.
//!
//! The compositor would work out a blur again for every frame that anything
//! moves, and it cannot bend a picture. So both are done here, when what is
//! behind has changed, which is a few times a second at most. After that there
//! are only two plain pictures to show: the pane, and a frame for its edge.

/// How wide the curve is and how far it moves light at most, in DIPs, and both
/// for a body of a height of 1. A low one has less room for them.
const BEZEL: (f32, f32) = (30.0, 0.46);
const BEND: (f32, f32) = (32.0, 0.47);
/// Colours do not bend alike: red goes this much further, and blue less.
const SPREAD: f32 = 0.13;
/// Ordinary glass.
const DENSITY: f32 = 1.5;
/// From here on the frame lets more and more of the flat pane through.
const FLAT: f32 = 0.6;
/// How blurred the edge is for a pane of 1. Clear, it would show words in pieces.
pub const RIM: f32 = 0.35;
/// Where the light comes from: above, and a little from the left.
const LAMP: (f32, f32) = (-0.5, -0.866);
/// How much brighter the curve makes what is behind, as it gathers light.
const GATHER: f32 = 0.9;
/// How dark the inner side of the curve is, which makes it look deep.
const DEEP: f32 = 0.42;
/// How strong the light is where it hits, and where it leaves on the other side.
const SHEEN: (f32, f32) = (0.85, 0.5);
/// How much narrower the edge of a calm pane is.
const CALM: f32 = 0.42;
/// Every so many pixels of the edge become one, for a low pane and for a tall one.
const FINE: (f32, f32) = (1.5, 2.0);
const TALL: f32 = 200.0;

/// What is behind the glass, blurred as much as the edge is, and how many
/// pixels on the screen one of it stands for.
pub struct Pane {
    pub pixels: Vec<u8>,
    pub size: (u32, u32),
    pub per: (f32, f32),
}

/// The pane over it, all in pixels on the screen. `up` is how much of it is
/// above the edge of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub left: f32,
    pub size: (f32, f32),
    pub up: f32,
    pub round: f32,
    pub scale: f32,
    /// A large pane to read from: its edge is thin and clear, and leaves the rest
    /// of it alone.
    pub calm: bool,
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

/// Draws the edge. `light` is the colour that falls into it as BGR, and `shine`
/// how strong it is.
pub fn frame(pane: &Pane, body: &Body, light: [u8; 3], shine: f32) -> Frame {
    let (w, h) = (body.size.0.max(1.0), body.size.1.max(1.0));
    let half = (w / 2.0, (h + body.up) / 2.0);
    let fine = if body.calm { 1.0 } else if h > TALL { FINE.1 } else { FINE.0 };
    let calm = if body.calm { CALM } else { 1.0 };
    let bezel = (BEZEL.0 * calm * body.scale).min(h * BEZEL.1);
    let bend = (BEND.0 * calm * body.scale).min(h * BEND.1);
    let (gather, deeper, leaves) = if body.calm { (0.16, 0.05, 0.0) } else { (GATHER, DEEP, 0.16) };
    let round = body.round.min(h / 2.0).min(half.0);
    let size = ((w / fine).ceil() as u32, ((h + body.up) / fine).ceil() as u32);
    let inset = ((round.max(bezel) / fine).ceil() + 1.0).min(size.0.min(size.1) as f32 / 2.0);

    let way: Vec<f32> = (0..=64).map(|i| moved(i as f32 / 64.0)).collect();
    let most = way.iter().copied().fold(0.0, f32::max);
    // All that only depends on how far inside a place is, worked out once.
    let steps: Vec<Step> = way.iter().enumerate().map(|(i, way)| {
        let at = i as f32 / 64.0;
        let (steep, thin) = (1.0 - at, ((at - FLAT) / (1.0 - FLAT)).clamp(0.0, 1.0));
        Step {
            by: way / most * bend,
            solid: 1.0 - thin * thin * (3.0 - 2.0 * thin),
            line: steep.powi(9),
            soft: steep * steep,
            fold: (at * std::f32::consts::PI).sin().powi(2),
        }
    }).collect();
    let mut pixels = vec![0u8; (size.0 * size.1 * 4) as usize];
    for (i, to) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let i = i as u32;
        // From the middle of the body.
        let x = ((i % size.0) as f32 + 0.5) * fine - half.0;
        let y = ((i / size.0) as f32 + 0.5) * fine - half.1;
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
            continue;
        }
        // Between two steps, or bands would show.
        let at = (deep / bezel).clamp(0.0, 1.0) * 64.0;
        let (low, part) = ((at as usize).min(63), at - at.floor().min(63.0));
        let (a, b) = (&steps[low], &steps[low + 1]);
        let mid = |a: f32, b: f32| a + (b - a) * part;
        let (by, solid) = (mid(a.by, b.by), mid(a.solid, b.solid));
        let (line, soft, fold) = (mid(a.line, b.line), mid(a.soft, b.soft), mid(a.fold, b.fold));
        let way = (x.signum() * out.0, y.signum() * out.1);
        // How much this side looks at the light, or away from it.
        let side = way.0 * LAMP.0 + way.1 * LAMP.1;
        let strong = side.abs() * side.abs().sqrt();
        let (hit, gone) = if side > 0.0 { (strong, 0.0) } else { (0.0, strong) };
        // A thin line right at the edge, and a soft one inside where light leaves.
        let lit = (shine * ((SHEEN.0 * hit + SHEEN.1 * gone) * line + leaves * gone * soft)).min(1.0);
        let fold = fold * (0.55 + 0.45 * side.abs());
        let much = 1.0 + shine * ((1.0 + gather * soft) * (1.0 - deeper * fold) - 1.0);
        for c in 0..3 {
            // Blue, green and red.
            let by = by * (1.0 + (c as f32 - 1.0) * SPREAD);
            let seen = pane.at(body.left + half.0 + x - way.0 * by, half.1 - body.up + y - way.1 * by, c);
            let seen = (seen * much).min(255.0);
            to[c] = ((seen + (light[c] as f32 - seen) * lit) * solid + 0.5) as u8;
        }
        to[3] = (255.0 * solid + 0.5) as u8;
    }
    Frame { pixels, size, inset, per: fine }
}

/// The curve at one depth.
struct Step {
    /// How far light is moved, in pixels.
    by: f32,
    /// How much of the flat pane is covered.
    solid: f32,
    line: f32,
    soft: f32,
    fold: f32,
}

impl Pane {
    /// One colour at a place on the screen, between the pixels as well.
    fn at(&self, x: f32, y: f32, c: usize) -> f32 {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let x = (x / self.per.0 - 0.5).clamp(0.0, (w - 1) as f32);
        let y = (y / self.per.1 - 0.5).clamp(0.0, (h - 1) as f32);
        let (left, top) = (x as usize, y as usize);
        let (right, low) = ((left + 1).min(w - 1), (top + 1).min(h - 1));
        let (x, y) = (x.fract(), y.fract());
        let one = |x: usize, y: usize| self.pixels[(y * w + x) * 4 + c] as f32;
        let above = one(left, top) * (1.0 - x) + one(right, top) * x;
        let below = one(left, low) * (1.0 - x) + one(right, low) * x;
        above * (1.0 - y) + below * y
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

    #[test]
    fn light_bends_less_and_less_towards_the_flat_middle() {
        let way: Vec<f32> = (0..=20).map(|i| moved(i as f32 / 20.0)).collect();
        let top = way.iter().position(|w| *w == way.iter().copied().fold(0.0, f32::max)).unwrap();
        assert!(top <= 2, "{way:?}");
        assert!(way[top..].windows(2).all(|w| w[0] > w[1]) && way[20].abs() < 0.001, "{way:?}");
        // Never as far as the middle, or it would show things upside down.
        assert!(BEND.1 < 0.5 && BEZEL.1 < 0.5);
    }

    /// Dark on the left and light on the right, 400 x 100 on the screen.
    fn ramp() -> Pane {
        let pixels = (0..25).flat_map(|_| (0..100).flat_map(|x| [x as u8 * 2, x as u8 * 2, x as u8 * 2, 255])).collect();
        Pane { pixels, size: (100, 25), per: (4.0, 4.0) }
    }

    #[test]
    fn the_edge_shows_what_is_further_inside_and_the_middle_is_empty() {
        let body = Body { left: 100.0, size: (200.0, 80.0), up: 0.0, round: 30.0, scale: 1.0, calm: false };
        let f = frame(&ramp(), &body, [255; 3], 0.0);
        assert_eq!((f.size, f.per, f.pixels.len()), ((134, 54), 1.5, 134 * 54 * 4));
        let at = |x: usize, y: usize| { let i = (y * 134 + x) * 4; [f.pixels[i], f.pixels[i + 3]] };
        // 100 on the screen is a value of 50, and 300 is 150.
        let ([left, a], [right, b]) = (at(1, 27), at(131, 27));
        assert_eq!((a, b), (255, 255));
        assert!(left > 54 && right < 146, "{left} {right}");
        assert_eq!(at(67, 27), [0, 0]);
        // Nothing but the four corners is left as it is when it is stretched.
        assert!(f.inset >= 20.0 && f.inset <= 27.0, "{}", f.inset);
    }

    #[test]
    fn light_falls_into_the_edge() {
        let body = Body { left: 100.0, size: (200.0, 80.0), up: 0.0, round: 30.0, scale: 1.0, calm: false };
        let (dark, lit) = (frame(&ramp(), &body, [255; 3], 0.0), frame(&ramp(), &body, [255; 3], 1.0));
        let one = |f: &Frame| f.pixels[(f.size.1 / 2 * f.size.0) as usize * 4];
        assert!(one(&lit) > one(&dark) + 30);
        assert!(lit.pixels.as_chunks::<4>().0.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])), "premultiplied");
    }

    #[test]
    fn any_size_has_an_edge() {
        for size in [(0.0, 0.0), (1.0, 1.0), (3.0, 90.0), (56.0, 56.0), (1100.0, 700.0)] {
            for up in [0.0, 90.0] {
                let body = Body { left: -20.0, size, up, round: 63.0, scale: 1.5, calm: false };
                let f = frame(&ramp(), &body, [0; 3], 0.4);
                assert_eq!(f.pixels.len(), (f.size.0 * f.size.1 * 4) as usize);
                assert!(f.inset * 2.0 <= f.size.0.min(f.size.1) as f32, "{size:?}");
            }
        }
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
