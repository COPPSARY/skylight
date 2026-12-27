//! Points, distances to simple bodies, and how a movement goes.

pub type V = [f32; 3];

pub fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn times(a: V, by: f32) -> V {
    a.map(|v| v * by)
}

pub fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn long(a: V) -> f32 {
    dot(a, a).sqrt()
}

pub fn unit(a: V) -> V {
    times(a, 1.0 / long(a).max(1e-6))
}

pub fn mix(a: V, b: V, part: f32) -> V {
    add(a, times(sub(b, a), part))
}

/// From 0 to 1 with a soft start and end, while `x` goes from `a` to `b`.
pub fn soft(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The same with a quick start and a long end.
pub fn quick(a: f32, b: f32, x: f32) -> f32 {
    1.0 - (1.0 - ((x - a) / (b - a)).clamp(0.0, 1.0)).powi(3)
}

/// From 0 to 1, a little too far, and back, starting at `a`.
pub fn bounce(a: f32, x: f32) -> f32 {
    let t = (x - a).max(0.0);
    1.0 - (-7.0 * t).exp() * (12.0 * t).cos()
}

/// Up and down again between `a` and `b`.
pub fn beat(a: f32, b: f32, x: f32) -> f32 {
    if x <= a || x >= b { 0.0 } else { ((x - a) / (b - a) * std::f32::consts::PI).sin() }
}

/// How long a way over two axes is. `hypot` is a slow call, and this runs for
/// every dot.
pub fn flat(a: f32, b: f32) -> f32 {
    (a * a + b * b).sqrt()
}

/// Turned around x, then y, then z, by degrees.
pub fn turned(p: V, by: V) -> V {
    let [a, b, c] = by.map(|d| d.to_radians().sin_cos());
    let p = [p[0], p[1] * a.1 - p[2] * a.0, p[1] * a.0 + p[2] * a.1];
    let p = [p[0] * b.1 + p[2] * b.0, p[1], p[2] * b.1 - p[0] * b.0];
    [p[0] * c.1 - p[1] * c.0, p[0] * c.0 + p[1] * c.1, p[2]]
}

// How far a point is from a body, less than 0 inside.

/// A ball stretched to these three radii.
pub fn egg(p: V, r: V) -> f32 {
    let (a, b) = ([p[0] / r[0], p[1] / r[1], p[2] / r[2]], [p[0] / (r[0] * r[0]), p[1] / (r[1] * r[1]), p[2] / (r[2] * r[2])]);
    long(a) * (long(a) - 1.0) / long(b).max(1e-6)
}

/// A round rod between two points, with a thickness at each.
pub fn rod(p: V, a: V, b: V, from: f32, to: f32) -> f32 {
    let (way, on) = (sub(b, a), sub(p, a));
    let t = (dot(on, way) / dot(way, way)).clamp(0.0, 1.0);
    long(sub(on, times(way, t))) - (from + (to - from) * t)
}

/// A block of these half sides with round edges.
pub fn block(p: V, half: V, round: f32) -> f32 {
    let q = [p[0].abs() - half[0] + round, p[1].abs() - half[1] + round, p[2].abs() - half[2] + round];
    long(q.map(|v| v.max(0.0))) + q[0].max(q[1]).max(q[2]).min(0.0) - round
}

/// A flat round thing that looks along z.
pub fn disc(p: V, radius: f32, half: f32, round: f32) -> f32 {
    let q = [p[0].hypot(p[1]) - radius + round, p[2].abs() - half + round];
    q[0].max(0.0).hypot(q[1].max(0.0)) + q[0].max(q[1]).min(0.0) - round
}

/// A ring that looks along z.
pub fn ring(p: V, radius: f32, thick: f32) -> f32 {
    (p[0].hypot(p[1]) - radius).hypot(p[2]) - thick
}

/// Both as one, with a soft seam.
pub fn melt(a: f32, b: f32, seam: f32) -> f32 {
    let h = (seam - (a - b).abs()).max(0.0) / seam;
    a.min(b) - h * h * seam / 4.0
}

/// The first without the second.
pub fn carve(a: f32, b: f32, seam: f32) -> f32 {
    -melt(-a, b, seam)
}
