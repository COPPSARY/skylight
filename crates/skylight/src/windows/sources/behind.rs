//! What is on screen behind the island, for glass. It never leaves memory.

mod below;

use super::{post, Event, Pane};
use crate::lens::{self, Haze};
use below::Below;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;

/// Every so many pixels become one. It is blurred anyway, and the settings always
/// so much that they need even less.
fn less(pane: Pane) -> usize {
    if pane == Pane::Settings { 8 } else { 3 }
}

/// And so many are not even looked at.
fn step(pane: Pane) -> usize {
    if pane == Pane::Settings { 2 } else { 1 }
}

/// Between two looks while something moves there, and at first. Windows says when
/// a window has changed, though not always where.
const LIVELY: Duration = Duration::from_millis(16);
const SLOW: Duration = Duration::from_millis(70);
/// Without word from Windows it looks this often, as windows come and go.
const CALM: Duration = Duration::from_millis(350);
/// Without a change for this long nothing moves any more.
const STILL: Duration = Duration::from_millis(500);
/// Longest wait for the last picture to be shown.
const SHOWN: Duration = Duration::from_millis(400);

/// Small opaque BGRA image, blurred for the pane of glass and for its edge.
pub struct Shot {
    pub pixels: Vec<u8>,
    pub rim: Vec<u8>,
    pub size: (u32, u32),
    /// Pixels on screen it stands for.
    pub real: (u32, u32),
}

impl Shot {
    /// What the edge of the glass is drawn from.
    pub fn pane(&mut self) -> lens::Pane {
        let per = |real: u32, size: u32| real as f32 / size.max(1) as f32;
        lens::Pane { pixels: std::mem::take(&mut self.rim), size: self.size, per: (per(self.real.0, self.size.0), per(self.real.1, self.size.1)) }
    }
}

/// The same as it was seen.
#[derive(PartialEq)]
struct Raw {
    pixels: Vec<u8>,
    size: (u32, u32),
    real: (u32, u32),
}

/// Whether the island has to be left out of screenshots while glass is on.
/// Older versions of Windows can only copy the screen as a whole, where the
/// island would see itself.
pub fn hides() -> bool {
    static CAN: OnceLock<bool> = OnceLock::new();
    !*CAN.get_or_init(below::possible)
}

#[derive(Clone)]
pub struct Behind(Arc<(Mutex<Want>, Condvar)>);

#[derive(Default)]
struct Want {
    area: Option<RECT>,
    /// What the glass does to the picture.
    haze: Haze,
    /// The picture may be an old one.
    again: bool,
    /// One of the windows there has changed.
    fresh: bool,
    /// The last picture was not shown yet.
    full: bool,
}

impl Behind {
    pub fn start(pane: Pane) -> Self {
        let me = Self(Arc::default());
        let mine = me.clone();
        crate::sources::work("behind", move || mine.run(pane));
        me
    }

    /// Area to look at in screen pixels, or None to stop, and how it is blurred.
    pub fn watch(&self, area: Option<RECT>, haze: Haze) {
        let mut now = self.0 .0.lock().unwrap();
        if (now.area, now.haze) != (area, haze) {
            (now.area, now.haze) = (area, haze);
            self.0 .1.notify_one();
        }
    }

    /// Looks once more at the same area.
    pub fn again(&self) {
        self.0 .0.lock().unwrap().again = true;
        self.0 .1.notify_one();
    }

    /// The last picture is shown, so there may be another one.
    pub fn done(&self) {
        self.0 .0.lock().unwrap().full = false;
        self.0 .1.notify_one();
    }

    fn run(&self, pane: Pane) {
        let (lock, wake) = &*self.0;
        let (mut last, mut changed, mut looked) = (None::<Raw>, Instant::now(), Instant::now());
        let (mut area, mut haze, mut below) = (None, Haze::default(), None);
        let mut card = false;
        let bell: below::Bell = {
            let me = self.0.clone();
            Arc::new(move || {
                me.0.lock().unwrap().fresh = true;
                me.1.notify_one();
            })
        };
        loop {
            let mut want = lock.lock().unwrap();
            let same = |w: &mut Want| (w.area, w.haze) == (area, haze) && !w.again;
            if area.is_none() {
                want = wake.wait_while(want, |w| same(w)).unwrap();
            } else {
                let least = if changed.elapsed() < STILL { LIVELY } else { SLOW };
                want = wake.wait_timeout_while(want, least.saturating_sub(looked.elapsed()), |w| same(w)).unwrap().0;
                // Older versions of Windows say nothing.
                let most = if hides() { Duration::ZERO } else { CALM };
                want = wake.wait_timeout_while(want, most, |w| same(w) && !w.fresh).unwrap().0;
                want = wake.wait_timeout_while(want, SHOWN, |w| same(w) && w.full).unwrap().0;
            }
            (want.again, want.fresh) = (false, false);
            area = want.area;
            let hazy = std::mem::replace(&mut haze, want.haze) != haze;
            drop(want);
            looked = Instant::now();
            let shot = match area {
                Some(area) if hides() => grab(area, less(pane)),
                Some(area) => match look(&mut below, &mut card, area, pane, &bell) {
                    // The same as before, but it may have to look different.
                    None if hazy => last.take(),
                    None => continue,
                    shot => shot,
                },
                None => {
                    if below.take().is_some() && pane == Pane::Settings {
                        crate::thrift::rest();
                    }
                    None
                }
            };
            if let Some(new) = shot.as_ref().filter(|_| hazy || shot != last) {
                changed = Instant::now();
                lock.lock().unwrap().full = true;
                let [pixels, rim] = haze.over(&new.pixels, new.size, new.real.0 as f32 / new.size.0.max(1) as f32);
                post(Event::Behind(pane, Box::new(Shot { pixels, rim, size: new.size, real: new.real })));
            }
            last = shot;
        }
    }
}

/// Puts part of the screen together from the windows there. None if nothing
/// changed, or after trouble. Then it starts anew, as with a graphics driver that was replaced,
/// and with the graphics card, in case it could not see without.
fn look(below: &mut Option<Below>, card: &mut bool, area: RECT, pane: Pane, bell: &below::Bell) -> Option<Raw> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    if w <= 0 || h <= 0 {
        return None;
    }
    if below.is_none() {
        *below = Below::new(*card, pane, step(pane), bell.clone()).ok();
    }
    let seen = below.as_mut()?.look(area);
    if seen.is_err() {
        *below = None;
        *card = true;
    }
    let step = step(pane);
    let small = shrink(&seen.ok()??, (w as usize).div_ceil(step), (h as usize).div_ceil(step), less(pane) / step);
    Some(Raw { real: (w as u32, h as u32), ..small })
}

/// Copies part of the screen.
fn grab(area: RECT, less: usize) -> Option<Raw> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(None);
        let copy = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(copy, bitmap.into());
        let mut done = BitBlt(copy, 0, 0, w, h, Some(screen), area.left, area.top, SRCCOPY).is_ok();
        SelectObject(copy, old);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // Top row first.
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        done &= GetDIBits(copy, bitmap, 0, h as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS) == h;
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(copy);
        ReleaseDC(None, screen);
        done.then(|| shrink(&pixels, w as usize, h as usize, less))
    }
}

/// Averages squares of pixels.
fn shrink(pixels: &[u8], w: usize, h: usize, less: usize) -> Raw {
    let (sw, sh) = (w.div_ceil(less), h.div_ceil(less));
    let mut out = Vec::with_capacity(sw * sh * 4);
    let mut sums = vec![[0u32; 3]; sw];
    for rows in pixels[..w * h * 4].chunks(w * 4 * less) {
        sums.fill([0; 3]);
        for row in rows.chunks_exact(w * 4) {
            for (sum, square) in sums.iter_mut().zip(row.as_chunks::<4>().0.chunks(less)) {
                for p in square {
                    (0..3).for_each(|c| sum[c] += p[c] as u32);
                }
            }
        }
        let tall = rows.len() / (w * 4);
        for (x, sum) in sums.iter().enumerate() {
            let n = (less.min(w - x * less) * tall) as u32;
            let [b, g, r] = sum.map(|s| (s / n) as u8);
            out.extend([b, g, r, 255]);
        }
    }
    Raw { pixels: out, size: (sw as u32, sh as u32), real: (w as u32, h as u32) }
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
}
