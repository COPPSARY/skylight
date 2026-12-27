//! From a formula to triangles.

use super::maths::*;

pub struct Mesh {
    /// Points, and which way the surface looks there.
    pub points: Vec<(V, V)>,
    pub faces: Vec<[u16; 3]>,
}

impl Mesh {
    /// The surface of a body that fits in a block with these half sides, from
    /// cells `cell` wide.
    pub fn new(half: V, cell: f32, body: impl Fn(V) -> f32) -> Self {
        Self::from(half, cell, &body)
    }

    /// Not once more for each body, which would make the program larger.
    fn from(half: V, cell: f32, body: &dyn Fn(V) -> f32) -> Self {
        let count = half.map(|h| (2.0 * h / cell).ceil() as usize + 3);
        let corner = count.map(|n| -(n as f32 - 1.0) * cell / 2.0);
        let spot = |i: [usize; 3]| [0, 1, 2].map(|k| corner[k] + i[k] as f32 * cell);
        let at = |i: [usize; 3]| (i[2] * count[1] + i[1]) * count[0] + i[0];
        let mut far = Vec::with_capacity(count.iter().product());
        for z in 0..count[2] {
            for y in 0..count[1] {
                far.extend((0..count[0]).map(|x| body(spot([x, y, z]))));
            }
        }
        // One point in each cell that the surface goes through.
        let (mut points, mut which) = (vec![], vec![u16::MAX; far.len()]);
        for z in 0..count[2] - 1 {
            for y in 0..count[1] - 1 {
                for x in 0..count[0] - 1 {
                    let ends = [0, 1, 2, 3, 4, 5, 6, 7].map(|c| [x + (c & 1), y + (c >> 1 & 1), z + (c >> 2)]);
                    let d = ends.map(|e| far[at(e)]);
                    if d.iter().all(|d| *d < 0.0) || d.iter().all(|d| *d >= 0.0) || points.len() >= u16::MAX as usize {
                        continue;
                    }
                    let (mut sum, mut n) = ([0.0; 3], 0.0);
                    for a in 0..8 {
                        for bit in [1, 2, 4] {
                            let b = a | bit;
                            if a != b && (d[a] < 0.0) != (d[b] < 0.0) {
                                sum = add(sum, mix(spot(ends[a]), spot(ends[b]), d[a] / (d[a] - d[b])));
                                n += 1.0;
                            }
                        }
                    }
                    let mut p = times(sum, 1.0 / n);
                    let look = |p: V| {
                        let e = cell * 0.3;
                        unit([0, 1, 2].map(|k| {
                            let (mut a, mut b) = (p, p);
                            a[k] += e;
                            b[k] -= e;
                            body(a) - body(b)
                        }))
                    };
                    // Right onto the surface, which makes round things round.
                    p = sub(p, times(look(p), body(p).clamp(-cell, cell)));
                    which[at([x, y, z])] = points.len() as u16;
                    points.push((p, look(p)));
                }
            }
        }
        // Four cells around each line that goes through the surface.
        let mut faces = vec![];
        for z in 1..count[2] - 1 {
            for y in 1..count[1] - 1 {
                for x in 1..count[0] - 1 {
                    let i = [x, y, z];
                    for (k, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
                        let mut next = i;
                        next[k] += 1;
                        let (from, to) = (far[at(i)] < 0.0, far[at(next)] < 0.0);
                        if from == to {
                            continue;
                        }
                        let cell = |da: usize, db: usize| {
                            let mut c = i;
                            c[a] -= da;
                            c[b] -= db;
                            which[at(c)]
                        };
                        let mut q = [cell(1, 1), cell(0, 1), cell(0, 0), cell(1, 0)];
                        if q.contains(&u16::MAX) {
                            continue;
                        }
                        if to {
                            q.reverse();
                        }
                        faces.extend([[q[0], q[1], q[2]], [q[0], q[2], q[3]]]);
                    }
                }
            }
        }
        points.shrink_to_fit();
        faces.shrink_to_fit();
        Self { points, faces }
    }
}
