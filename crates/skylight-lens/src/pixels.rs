//! Pictures of windows, put together and made small.

/// A small opaque BGRA picture, and how large it is on the screen.
#[derive(PartialEq)]
pub struct Raw {
    pub pixels: Vec<u8>,
    pub size: (u32, u32),
    pub real: (u32, u32),
}

/// Averages squares of pixels.
pub fn shrink(pixels: &[u8], w: usize, h: usize, less: usize) -> Raw {
    let (sw, sh) = (w.div_ceil(less), h.div_ceil(less));
    let mut out = Vec::with_capacity(sw * sh * 4);
    // First rows are added up as a whole, which a processor does many at a time.
    let mut sums = vec![0u16; w * 4];
    for rows in pixels[..w * h * 4].chunks(w * 4 * less) {
        sums.fill(0);
        for row in rows.chunks_exact(w * 4) {
            sums.iter_mut().zip(row).for_each(|(sum, p)| *sum += *p as u16);
        }
        let tall = rows.len() / (w * 4);
        for square in sums.as_chunks::<4>().0.chunks(less) {
            let mut all = [0u32; 4];
            square.iter().for_each(|p| (0..4).for_each(|c| all[c] += p[c] as u32));
            let n = (square.len() * tall) as u32;
            out.extend([(all[0] / n) as u8, (all[1] / n) as u8, (all[2] / n) as u8, 255]);
        }
    }
    Raw { pixels: out, size: (sw as u32, sh as u32), real: (w as u32, h as u32) }
}

/// Part of a large picture that is made small while it is read, row by row. Its
/// squares are those of the whole, so parts fit together. One that is only partly
/// covered is see-through by as much.
pub struct Squares {
    less: usize,
    /// Where the part is in the whole, how large it is, and how large the whole is.
    at: (usize, usize),
    size: (usize, usize),
    whole: (usize, usize),
    /// What shows where the part is see-through, if it is not what is below.
    base: Option<[u8; 3]>,
    /// The rows of the squares that are read now, added up, and how many there are.
    sums: Vec<u16>,
    rows: usize,
    pixels: Vec<u8>,
}

impl Squares {
    pub fn new(less: usize, at: (usize, usize), size: (usize, usize), whole: (usize, usize), base: Option<[u8; 3]>) -> Self {
        let mut me = Self { less, at, size, whole, base, sums: vec![0; size.0 * 4], rows: 0, pixels: vec![] };
        me.pixels.reserve(me.wide() * ((at.1 + size.1).div_ceil(less) - at.1 / less) * 4);
        me
    }

    /// Squares in a row.
    pub fn wide(&self) -> usize {
        (self.at.0 + self.size.0).div_ceil(self.less) - self.at.0 / self.less
    }

    /// The first one, counted in the whole.
    pub fn first(&self) -> (usize, usize) {
        (self.at.0 / self.less, self.at.1 / self.less)
    }

    /// Rows in order, from the top. The one at `y` may be left out if `skips` says so.
    pub fn row(&mut self, y: usize, row: &[u8]) {
        self.sums.iter_mut().zip(row).for_each(|(sum, p)| *sum += *p as u16);
        self.rows += 1;
        debug_assert!(self.rows <= 256 && y < self.size.1);
    }

    /// Whether a row is not needed if only every `step`th one is.
    pub fn skips(&self, y: usize, step: usize) -> bool {
        // The first of the squares always counts, or there might be none.
        let y = self.at.1 + y;
        y % self.less % step != 0 && y != self.at.1
    }

    /// Whether the squares end with this row.
    pub fn ends(&self, y: usize) -> bool {
        (self.at.1 + y + 1) % self.less == 0 || y + 1 == self.size.1
    }

    /// Makes squares of the rows so far, which end with the one at `y`.
    pub fn close(&mut self, y: usize) {
        let less = self.less;
        // How much of a square there is of the part, and of the whole.
        let part = |at: usize, from: usize, to: usize, all: usize| {
            let (start, end) = (at * less, ((at + 1) * less).min(all));
            (to.min(end) - from.max(start), end - start)
        };
        let down = part((self.at.1 + y) / less, self.at.1, self.at.1 + self.size.1, self.whole.1);
        let mut left = self.sums.as_chunks::<4>().0;
        let first = self.at.0 / less;
        for x in first..first + self.wide() {
            let across = part(x, self.at.0, self.at.0 + self.size.0, self.whole.0);
            let (square, rest) = left.split_at(across.0);
            left = rest;
            let mut all = [0u32; 4];
            square.iter().for_each(|p| (0..4).for_each(|c| all[c] += p[c] as u32));
            let many = (across.0 * self.rows) as u32;
            let mut mean = all.map(|sum| sum / many);
            if let Some(base) = self.base.filter(|_| mean[3] < 255) {
                (0..3).for_each(|c| mean[c] = (mean[c] + base[c] as u32 * (255 - mean[3]) / 255).min(255));
                mean[3] = 255;
            }
            let (some, full) = ((across.0 * down.0) as u32, (across.1 * down.1) as u32);
            self.pixels.extend(if some == full { mean.map(|v| v as u8) } else { mean.map(|v| (v * some / full) as u8) });
        }
        self.sums.fill(0);
        self.rows = 0;
    }

    pub fn done(self) -> Vec<u8> {
        self.pixels
    }
}

/// Puts a picture below what is there already. Both are premultiplied. Where it
/// is see-through, `base` shows if there is one, and not what is further down.
pub fn under(all: &mut [u8], w: usize, part: &[u8], pw: usize, (x, y): (usize, usize), (solid, base): (u8, Option<[u8; 3]>)) {
    // Rounded up twice, it can be one too wide.
    let room = pw.min(w.saturating_sub(x));
    for (n, row) in part.chunks_exact(pw * 4).enumerate() {
        let from = ((y + n) * w + x) * 4;
        let Some(to) = all.get_mut(from..from + room * 4) else { return };
        // Nearly always, and as fast as it gets.
        if solid == 255 && base.is_none() && to.as_chunks::<4>().0.iter().fold(0, |all, p| all | p[3]) == 0 {
            to.copy_from_slice(&row[..room * 4]);
            continue;
        }
        for (to, from) in to.as_chunks_mut::<4>().0.iter_mut().zip(row.as_chunks::<4>().0) {
            let mut from = *from;
            if let (Some(base), true) = (base, from[3] < 255) {
                let left = 255 - from[3] as u32;
                (0..3).for_each(|c| from[c] = (from[c] as u32 + base[c] as u32 * left / 255).min(255) as u8);
                from[3] = 255;
            }
            // Nearly always, and much faster.
            if to[3] == 0 && solid == 255 {
                *to = from;
                continue;
            }
            let room = (255 - to[3] as u32) * solid as u32;
            if room > 0 {
                (0..4).for_each(|c| to[c] = (to[c] as u32 + from[c] as u32 * room / (255 * 255)).min(255) as u8);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_averages_and_covers_the_edges() {
        // Left four columns black, the rest white: 6 x 5 pixels.
        let pixels: Vec<u8> = (0..30).flat_map(|i| if i % 6 < 4 { [0, 0, 0, 9] } else { [255, 255, 255, 9] }).collect();
        let s = shrink(&pixels, 6, 5, 4);
        assert_eq!((s.size, s.real), ((2, 2), (6, 5)));
        assert_eq!(s.pixels, [[0, 0, 0, 255], [255, 255, 255, 255]].concat().repeat(2));
    }

    /// Reads a part of a picture as it comes from the graphics card.
    fn read(all: &[u8], w: usize, h: usize, less: usize, step: usize, at: (usize, usize), size: (usize, usize), base: Option<[u8; 3]>) -> Squares {
        let mut s = Squares::new(less, at, size, (w, h), base);
        for y in 0..size.1 {
            let from = ((at.1 + y) * w + at.0) * 4;
            if !s.skips(y, step) {
                s.row(y, &all[from..from + size.0 * 4]);
            }
            if s.ends(y) {
                s.close(y);
            }
        }
        s
    }

    fn noise(w: usize, h: usize) -> Vec<u8> {
        (0..w * h).flat_map(|i| [(i * 7) as u8, (i / 9) as u8, (i * i / 5) as u8, 255]).collect()
    }

    #[test]
    fn made_small_while_it_is_read_is_the_same() {
        let (w, h) = (50, 37);
        let all = noise(w, h);
        for less in [1, 2, 3, 8] {
            let s = read(&all, w, h, less, 1, (0, 0), (w, h), None);
            assert_eq!((s.first(), s.wide()), ((0, 0), w.div_ceil(less)));
            assert!(s.done() == shrink(&all, w, h, less).pixels, "{less}");
        }
    }

    #[test]
    fn parts_that_meet_in_a_square_make_a_whole() {
        let (w, h) = (50, 37);
        let all = [90, 90, 90, 255].repeat(w * h);
        // One window on the left, up to the middle of a square, and one below both.
        let mut out = vec![0; w.div_ceil(3) * h.div_ceil(3) * 4];
        for (at, size) in [((0, 0), (25, 20)), ((0, 0), (w, h))] {
            let s = read(&all, w, h, 3, 1, at, size, None);
            let (first, wide) = (s.first(), s.wide());
            under(&mut out, w.div_ceil(3), &s.done(), wide, first, (255, None));
        }
        assert!(out.as_chunks::<4>().0.iter().all(|p| p[3] >= 254 && p[0].abs_diff(90) <= 1));
        // It starts and ends anywhere, even within one square.
        for (at, size) in [((4, 5), (1, 1)), ((2, 2), (2, 2)), ((49, 36), (1, 1)), ((7, 1), (30, 35))] {
            for (less, step) in [(3, 1), (8, 2), (8, 4)] {
                let s = read(&all, w, h, less, step, at, size, None);
                let tall = (at.1 + size.1).div_ceil(less) - at.1 / less;
                assert_eq!(s.wide() * tall * 4, s.done().len());
            }
        }
    }

    #[test]
    fn a_hole_shows_the_backdrop_but_not_beside_the_window() {
        let all = [0, 0, 0, 0].repeat(6 * 3);
        let s = read(&all, 6, 3, 3, 1, (0, 0), (4, 3), Some([90; 3]));
        assert_eq!(s.done(), [90, 90, 90, 255, 30, 30, 30, 85]);
    }

    #[test]
    fn what_is_further_down_shows_only_through_gaps() {
        // Three pixels: covered, half covered and free.
        let mut all = [[9, 9, 9, 255], [100, 0, 0, 128], [0; 4]].concat();
        under(&mut all, 3, &[200, 200, 200, 255].repeat(3), 3, (0, 0), (255, None));
        assert_eq!(all, [[9, 9, 9, 255], [199, 99, 99, 255], [200, 200, 200, 255]].concat());
        // A smaller one, in the second row of two.
        let mut all = vec![0; 2 * 2 * 4];
        under(&mut all, 2, &[1, 2, 3, 255], 1, (1, 1), (255, None));
        assert_eq!(all, [[0; 4], [0; 4], [0; 4], [1, 2, 3, 255]].concat());
        // A window that is see-through as a whole.
        let mut all = vec![0; 4];
        under(&mut all, 1, &[0, 0, 200, 255], 1, (0, 0), (51, None));
        assert_eq!(all, [0, 0, 40, 51]);
        // One that is too wide does not go on in the next row.
        let mut all = vec![0; 2 * 2 * 4];
        under(&mut all, 2, &[7, 7, 7, 255].repeat(2), 2, (1, 0), (255, None));
        assert_eq!(all, [[0; 4], [7, 7, 7, 255], [0; 4], [0; 4]].concat());
        // A hole in the picture of a window with a backdrop, and half of one.
        let mut all = vec![0; 8];
        under(&mut all, 2, &[0, 0, 0, 0, 100, 0, 0, 128], 2, (0, 0), (255, Some([32; 3])));
        assert_eq!(all, [32, 32, 32, 255, 115, 15, 15, 255]);
    }
}
