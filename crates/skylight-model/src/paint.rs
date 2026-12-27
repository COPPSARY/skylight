//! From triangles to a picture, with the light of a photo studio.

use super::maths::*;
use super::Part;

/// How far the eye is away.
const EYE: f32 = 7.0;
/// What fits in the picture from its middle up.
pub const HIGH: f32 = 1.15;
/// Dots for each pixel, across and down.
const FINE: usize = 2;

/// Blue, green, red and opacity for each pixel, as the drawing API wants them.
pub struct Picture {
    pub size: (u32, u32),
    pub pixels: Vec<u8>,
}

/// What is drawn on.
pub struct Film {
    size: (usize, usize),
    dots: Vec<[u8; 4]>,
    depth: Vec<f32>,
    /// Each point: where it is, the light there, and its spot on the part.
    seen: Vec<(V, V, V)>,
    /// How bright a dot is for an amount of light.
    bright: [u8; 1024],
}

impl Film {
    pub fn new((wide, high): (u32, u32)) -> Self {
        let size = (wide as usize * FINE, high as usize * FINE);
        let all = size.0 * size.1;
        Self { size, dots: vec![[0; 4]; all], depth: vec![f32::MIN; all], seen: vec![], bright: std::array::from_fn(|i| ((i as f32 / 1023.0).sqrt() * 255.0) as u8) }
    }

    pub fn clear(&mut self) {
        self.dots.fill([0; 4]);
        self.depth.fill(f32::MIN);
    }

    pub(super) fn part(&mut self, part: &Part, time: f32) {
        let poses: Vec<_> = part.poses.iter().map(|p| p(time)).collect();
        if poses.iter().any(|p| p.size <= 0.01) {
            return;
        }
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let zoom = h / 2.0 / HIGH;
        // All poses as one: where each axis goes, and the middle.
        let (mut axes, mut middle, mut size) = ([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.0; 3], 1.0);
        for pose in poses.iter().rev() {
            axes = axes.map(|a| turned(a, pose.turn));
            middle = add(turned(times(middle, pose.size), pose.turn), pose.at);
            size *= pose.size;
        }
        let turn = |p: V| [0, 1, 2].map(|k| axes[0][k] * p[0] + axes[1][k] * p[1] + axes[2][k] * p[2]);
        self.seen.clear();
        self.seen.extend(part.mesh.points.iter().map(|(own, look)| {
            let (p, n) = (add(times(turn(*own), size), middle), turn(*look));
            let near = zoom * EYE / (EYE - p[2]).max(1.0);
            ([w / 2.0 + p[0] * near, h / 2.0 - p[1] * near, p[2]], light(n), *own)
        }));
        for f in &part.mesh.faces {
            let [a, b, c] = f.map(|i| self.seen[i as usize]);
            let ((ax, ay), (bx, by), (cx, cy)) = ((a.0[0], a.0[1]), (b.0[0], b.0[1]), (c.0[0], c.0[1]));
            let whole = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
            // Looks away.
            if whole >= -1e-4 {
                continue;
            }
            // The first and last dots with their middle inside. A cast cuts off
            // what is after the point, and is much quicker than `floor`.
            let (left, right) = ((ax.min(bx).min(cx) + 0.5) as usize, (ax.max(bx).max(cx) + 0.5).clamp(0.0, w) as usize);
            let (top, low) = ((ay.min(by).min(cy) + 0.5) as usize, (ay.max(by).max(cy) + 0.5).clamp(0.0, h) as usize);
            if left >= right || top >= low {
                continue;
            }
            let wide = (right - left - 1) as f32;
            // The part of each corner in a dot, and how it changes from one dot to the next.
            let part_of = 1.0 / whole;
            let (us, vs) = ((by - cy) * part_of, (cy - ay) * part_of);
            let ways = [us, vs, -us - vs];
            let ends = ways.map(|s| if s.abs() > 1e-9 { -1.0 / s } else { 0.0 });
            for y in top..low {
                let (px, py) = (left as f32 + 0.5, y as f32 + 0.5);
                let u = ((bx - px) * (cy - py) - (by - py) * (cx - px)) * part_of;
                let v = ((cx - px) * (ay - py) - (cy - py) * (ax - px)) * part_of;
                // Where the row enters the triangle and leaves it. Most dots
                // around such small ones are outside, and need no look.
                let (mut from, mut to) = (0.0f32, wide);
                for (k, share) in [u, v, 1.0 - u - v].into_iter().enumerate() {
                    if ways[k] > 1e-9 {
                        from = from.max(share * ends[k] - 1e-3);
                    } else if ways[k] < -1e-9 {
                        to = to.min(share * ends[k] + 1e-3);
                    } else if share < 0.0 {
                        to = -1.0;
                    }
                }
                if from > to {
                    continue;
                }
                let row = y * self.size.0 + left;
                for on in (from + 0.999) as usize..(to + 1.0) as usize {
                    let (u, v) = (u + us * on as f32, v + vs * on as f32);
                    let t = 1.0 - u - v;
                    let (i, z) = (row + on, a.0[2] * u + b.0[2] * v + c.0[2] * t);
                    if z <= self.depth[i] {
                        continue;
                    }
                    self.depth[i] = z;
                    let between = |a: V, b: V, c: V| [0, 1, 2].map(|k| a[k] * u + b[k] * v + c[k] * t);
                    let ([shade, mirror, edge], ink) = (between(a.1, b.1, c.1), (part.ink)(between(a.2, b.2, c.2), time));
                    let [r, g, b] = ink.color.map(|c| {
                        let all = c * (shade + ink.glow) + ink.gloss * mirror + edge;
                        self.bright[(all.clamp(0.0, 1.0) * 1023.0) as usize]
                    });
                    self.dots[i] = [b, g, r, 255];
                }
            }
        }
    }

    pub fn picture(&self) -> Picture {
        let (w, h) = (self.size.0 / FINE, self.size.1 / FINE);
        let mut pixels = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0u16; 4];
                for i in 0..FINE * FINE {
                    let dot = self.dots[(y * FINE + i / FINE) * self.size.0 + x * FINE + i % FINE];
                    (0..4).for_each(|k| sum[k] += dot[k] as u16);
                }
                pixels.extend(sum.map(|s| (s / (FINE * FINE) as u16) as u8));
            }
        }
        Picture { size: (w as u32, h as u32), pixels }
    }
}

/// A large soft lamp from above left, a weak one from the right, and a thin
/// edge of light, so that black things show on a black island too. How bright a
/// spot is, what shines on it if it is glossy, and what shines in any case.
fn light(n: V) -> V {
    let main = dot(n, [-0.42, 0.68, 0.6]).max(0.0);
    let side = dot(n, [0.8, 0.1, 0.45]).max(0.0);
    let sky = n[1] * 0.5 + 0.5;
    let shade = 0.13 + 0.17 * sky + 0.72 * main + 0.13 * side;
    // What a mirror would show here: the lamps as long bright windows.
    let r = [2.0 * n[2] * n[0], 2.0 * n[2] * n[1], 2.0 * n[2] * n[2] - 1.0];
    let window = soft(0.42, 0.72, r[1]) * soft(0.75, 0.3, (r[0] + 0.3).abs()) + 0.5 * soft(0.72, 0.9, r[0]) * soft(0.6, 0.2, r[1].abs());
    let edge = (1.0 - n[2].clamp(0.0, 1.0)).powi(3);
    [shade, 0.5 * window + 0.28 * edge, 0.05 * edge]
}
