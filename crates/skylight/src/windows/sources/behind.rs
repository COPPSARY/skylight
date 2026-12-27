//! What is on screen behind the island, for glass. It never leaves memory.

mod below;

use super::{post, Event, Pane};
use below::Below;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;

/// Every so many pixels become one. It is blurred anyway.
const LESS: usize = 4;
const LIVELY: Duration = Duration::from_millis(70);
const CALM: Duration = Duration::from_millis(350);
/// Without a change for this long it looks less often.
const STILL: Duration = Duration::from_secs(2);
/// The settings are large, so they are looked behind only for so long after they
/// opened, moved or came to the front. Nothing of it stays in memory after that.
const GLANCE: Duration = Duration::from_millis(1200);

/// Small opaque BGRA image.
#[derive(Clone, PartialEq)]
pub struct Shot {
    pub pixels: Vec<u8>,
    pub size: (u32, u32),
    /// Pixels on screen it stands for.
    pub real: (u32, u32),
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
    /// The picture may be an old one.
    again: bool,
}

impl Behind {
    pub fn start(pane: Pane) -> Self {
        let me = Self(Arc::default());
        let mine = me.clone();
        crate::sources::work("behind", move || mine.run(pane));
        me
    }

    /// Area to look at in screen pixels, or None to stop.
    pub fn watch(&self, area: Option<RECT>) {
        let mut now = self.0 .0.lock().unwrap();
        if now.area != area {
            now.area = area;
            self.0 .1.notify_one();
        }
    }

    /// Looks once more at the same area.
    pub fn again(&self) {
        self.0 .0.lock().unwrap().again = true;
        self.0 .1.notify_one();
    }

    fn run(&self, pane: Pane) {
        let (lock, wake) = &*self.0;
        let (mut last, mut changed) = (None, Instant::now());
        let (mut area, mut below) = (None, None);
        let (mut card, mut asked) = (false, Instant::now());
        loop {
            let mut want = lock.lock().unwrap();
            if want.area == area && !want.again {
                let pause = if changed.elapsed() < STILL { LIVELY } else { CALM };
                let done = pane == Pane::Settings && asked.elapsed() > GLANCE;
                if done && below.take().is_some() {
                    crate::thrift::rest();
                }
                want = if done || want.area.is_none() { wake.wait(want).unwrap() } else { wake.wait_timeout(want, pause).unwrap().0 };
            }
            let new = std::mem::take(&mut want.again) | (want.area != area);
            area = want.area;
            drop(want);
            if new {
                asked = Instant::now();
            } else if pane == Pane::Settings && asked.elapsed() > GLANCE {
                continue;
            }
            let shot = match area {
                Some(area) if hides() => grab(area),
                Some(area) => match look(&mut below, &mut card, area, pane) {
                    None => continue,
                    shot => shot,
                },
                None => {
                    below = None;
                    None
                }
            };
            if let Some(new) = shot.as_ref().filter(|_| shot != last) {
                changed = Instant::now();
                post(Event::Behind(pane, Box::new(new.clone())));
            }
            last = shot;
        }
    }
}

/// Puts part of the screen together from the windows there. None if nothing
/// changed, or after trouble. Then it starts anew, as with a graphics driver that was replaced,
/// and with the graphics card, in case it could not see without.
fn look(below: &mut Option<Below>, card: &mut bool, area: RECT, pane: Pane) -> Option<Shot> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    if w <= 0 || h <= 0 {
        return None;
    }
    if below.is_none() {
        *below = Below::new(*card, pane).ok();
    }
    let seen = below.as_mut()?.look(area);
    if seen.is_err() {
        *below = None;
        *card = true;
    }
    Some(shrink(&seen.ok()??, w as usize, h as usize))
}

/// Copies part of the screen.
fn grab(area: RECT) -> Option<Shot> {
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
        done.then(|| shrink(&pixels, w as usize, h as usize))
    }
}

/// Averages squares of pixels.
fn shrink(pixels: &[u8], w: usize, h: usize) -> Shot {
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
    Shot { pixels: out, size: (sw as u32, sh as u32), real: (w as u32, h as u32) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_averages_and_covers_the_edges() {
        // Left four columns black, the rest white: 6 x 5 pixels.
        let pixels: Vec<u8> = (0..30).flat_map(|i| if i % 6 < 4 { [0, 0, 0, 9] } else { [255, 255, 255, 9] }).collect();
        let s = shrink(&pixels, 6, 5);
        assert_eq!((s.size, s.real), ((2, 2), (6, 5)));
        assert_eq!(s.pixels, [[0, 0, 0, 255], [255, 255, 255, 255]].concat().repeat(2));
    }
}
