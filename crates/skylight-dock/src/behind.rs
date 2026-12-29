//! What is on the screen behind glass. It never leaves memory.

use crate::below::Below;
use crate::event::{post, Event, Pane};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

/// Every so many pixels become one. It is blurred anyway.
const LESS: usize = 2;
const LIVELY: Duration = Duration::from_millis(70);
const CALM: Duration = Duration::from_millis(350);
/// Without a change for this long it looks less often.
const STILL: Duration = Duration::from_secs(2);
/// Mostly there is only the wallpaper, so it looks for this long after something
/// may have changed. Then all of it is let go.
const GLANCE: Duration = Duration::from_millis(1200);

/// Small opaque BGRA image.
#[derive(Clone, PartialEq)]
pub struct Shot {
    pub pixels: Vec<u8>,
    pub size: (u32, u32),
    /// Where it is on the screen, in pixels.
    pub area: RECT,
}

impl Shot {
    /// How bright it is on the whole, from 0 to 1.
    pub fn light(&self) -> f32 {
        let all = self.pixels.as_chunks::<4>().0;
        let sum: f32 = all.iter().map(|p| 0.0722 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.2126 * p[2] as f32).sum();
        sum / all.len().max(1) as f32 / 255.0
    }

    /// Only what is in `r`, or a little more, as pixels here are large.
    pub fn part(&self, r: RECT) -> Self {
        let less = LESS as i32;
        let from = |at: i32, start: i32, n: u32| ((at - start).max(0) / less).min(n as i32 - 1).max(0);
        let to = |at: i32, start: i32, n: u32, low: i32| (at - start + less - 1).div_euclid(less).clamp(low + 1, n as i32);
        let (x0, y0) = (from(r.left, self.area.left, self.size.0), from(r.top, self.area.top, self.size.1));
        let (x1, y1) = (to(r.right, self.area.left, self.size.0, x0), to(r.bottom, self.area.top, self.size.1, y0));
        let wide = self.size.0 as usize * 4;
        let pixels = (y0..y1).flat_map(|y| {
            let row = y as usize * wide;
            &self.pixels[row + x0 as usize * 4..row + x1 as usize * 4]
        }).copied().collect();
        let at = |v: i32, start: i32, end: i32| (start + v * less).min(end);
        Self {
            pixels,
            size: ((x1 - x0) as u32, (y1 - y0) as u32),
            area: RECT {
                left: at(x0, self.area.left, self.area.right), top: at(y0, self.area.top, self.area.bottom),
                right: at(x1, self.area.left, self.area.right), bottom: at(y1, self.area.top, self.area.bottom),
            },
        }
    }
}

#[derive(Clone)]
pub struct Behind(Arc<(Mutex<Want>, Condvar)>);

#[derive(Default)]
struct Want {
    area: Option<RECT>,
    /// Something may have changed.
    again: bool,
    /// Something other than the wallpaper is there, which can move.
    live: bool,
}

impl Behind {
    pub fn start(pane: Pane) -> Self {
        let me = Self(Arc::default());
        let mine = me.clone();
        let _ = std::thread::Builder::new().name("behind".into()).stack_size(256 << 10).spawn(move || mine.run(pane));
        me
    }

    /// Looks at an area in screen pixels, or None to stop.
    pub fn watch(&self, area: Option<RECT>, live: bool) {
        let Ok(mut now) = self.0 .0.lock() else { return };
        *now = Want { area, live, again: true };
        self.0 .1.notify_one();
    }

    fn run(&self, pane: Pane) {
        let (lock, wake) = &*self.0;
        let (mut last, mut changed, mut asked) = (None, Instant::now(), Instant::now());
        let (mut below, mut card) = (None::<Below>, false);
        let mut eased = false;
        loop {
            let Ok(mut want) = lock.lock() else { return };
            if !want.again {
                let done = want.area.is_none() || !want.live && asked.elapsed() > GLANCE;
                want = if done {
                    if below.take().is_some() {
                        crate::thrift::rest();
                    }
                    let Ok(woken) = wake.wait(want) else { return };
                    woken
                } else {
                    let still = changed.elapsed() >= STILL;
                    if still && !std::mem::replace(&mut eased, still) {
                        if let Some(b) = &mut below {
                            b.ease();
                        }
                        crate::thrift::rest();
                    }
                    let pause = if still { CALM } else { LIVELY };
                    let Ok((woken, _)) = wake.wait_timeout(want, pause) else { return };
                    woken
                };
            }
            if std::mem::take(&mut want.again) {
                asked = Instant::now();
            }
            let area = want.area;
            drop(want);
            let Some(area) = area else {
                // The dock gave its memory back before this was let go.
                if below.take().is_some() {
                    crate::thrift::rest();
                }
                last = None;
                continue;
            };
            let Some(shot) = look(&mut below, &mut card, area, pane) else { continue };
            eased = false;
            if last.as_ref() != Some(&shot) {
                changed = Instant::now();
                post(Event::Behind(pane, Box::new(shot.clone())));
                last = Some(shot);
            }
        }
    }
}

/// Puts part of the screen together from the windows there. None if nothing
/// changed, or after trouble. Then it starts anew, and with the graphics card, in
/// case it could not see without.
fn look(below: &mut Option<Below>, card: &mut bool, area: RECT, pane: Pane) -> Option<Shot> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    if w <= 0 || h <= 0 {
        return None;
    }
    if below.is_none() {
        *below = Below::new(*card, pane).ok();
    }
    let seen = below.as_mut()?.look(crate::stage::global(area));
    if seen.is_err() {
        *below = None;
        *card = true;
    }
    let (pixels, size) = shrink(&seen.ok()??, w as usize, h as usize);
    Some(Shot { pixels, size, area })
}

/// Averages squares of pixels.
fn shrink(pixels: &[u8], w: usize, h: usize) -> (Vec<u8>, (u32, u32)) {
    let (sw, sh) = (w.div_ceil(LESS), h.div_ceil(LESS));
    let mut out = Vec::with_capacity(sw * sh * 4);
    let mut sums = vec![[0u32; 3]; sw];
    for rows in pixels[..w * h * 4].chunks(w * 4 * LESS) {
        sums.fill([0; 3]);
        for row in rows.chunks_exact(w * 4) {
            for (sum, square) in sums.iter_mut().zip(row.as_chunks::<4>().0.chunks(LESS)) {
                for p in square {
                    (0..3).for_each(|c| sum[c] += p[c] as u32);
                }
            }
        }
        let tall = rows.len() / (w * 4);
        for (x, sum) in sums.iter().enumerate() {
            let n = (LESS.min(w - x * LESS) * tall) as u32;
            let [b, g, r] = sum.map(|s| (s / n) as u8);
            out.extend([b, g, r, 255]);
        }
    }
    (out, (sw as u32, sh as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_averages_and_covers_the_edges() {
        // Left two columns black, the rest white: 3 x 3 pixels.
        let pixels: Vec<u8> = (0..9).flat_map(|i| if i % 3 < 2 { [0, 0, 0, 9] } else { [255, 255, 255, 9] }).collect();
        let (small, size) = shrink(&pixels, 3, 3);
        assert_eq!(size, (2, 2));
        assert_eq!(small, [[0, 0, 0, 255], [255, 255, 255, 255]].concat().repeat(2));
        let shot = Shot { pixels: small, size, area: RECT::default() };
        assert!((shot.light() - 0.5).abs() < 0.01);
        let shot = Shot { area: RECT { left: 100, top: 10, right: 103, bottom: 13 }, ..shot };
        let right = shot.part(RECT { left: 102, top: 0, right: 300, bottom: 12 });
        assert_eq!((right.size, right.light()), ((1, 1), 1.0));
        assert_eq!((right.area.left, right.area.right, right.area.top, right.area.bottom), (102, 103, 10, 12));
        assert!(shot.part(shot.area) == shot);
    }
}
