//! What is on screen behind the island, for glass. It never leaves memory.
//! The desktop leaves the island itself out of it. Where the desktop does not
//! tell, glass is clear: the window lets through what is below, without blur.

use super::{post, Event, Pane};
use crate::desk;
use crate::window::RECT;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const LIVELY: Duration = Duration::from_millis(70);
const CALM: Duration = Duration::from_millis(350);
/// Without a change for this long it looks less often.
const STILL: Duration = Duration::from_secs(2);

/// Small opaque BGRA image.
#[derive(Clone, PartialEq)]
pub struct Shot {
    pub pixels: Vec<u8>,
    pub size: (u32, u32),
    /// Pixels on screen it stands for.
    pub real: (u32, u32),
}

/// The desktop leaves the island out of what it shows it.
pub fn hides() -> bool {
    false
}

#[derive(Clone)]
pub struct Behind(Arc<(Mutex<Option<RECT>>, Condvar)>);

impl Behind {
    pub fn start(pane: Pane) -> Self {
        let me = Self(Arc::new((Mutex::new(None), Condvar::new())));
        let mine = me.clone();
        crate::sources::work("behind", move || mine.run(pane));
        me
    }

    /// Area to look at in screen pixels, or None to stop.
    pub fn watch(&self, area: Option<RECT>) {
        let mut now = self.0 .0.lock().unwrap();
        if *now != area {
            *now = area;
            self.0 .1.notify_one();
        }
    }

    fn run(&self, pane: Pane) {
        let (lock, wake) = &*self.0;
        let (mut last, mut changed) = (None, Instant::now());
        let mut area = None;
        loop {
            let mut want = lock.lock().unwrap();
            if *want == area {
                let pause = if changed.elapsed() < STILL { LIVELY } else { CALM };
                want = if want.is_none() { wake.wait(want).unwrap() } else { wake.wait_timeout(want, pause).unwrap().0 };
            }
            area = *want;
            drop(want);
            let Some(area) = area else { continue };
            // An old picture would stay behind the island, so clear it.
            let shot = grab(&area).unwrap_or_else(|| clear(&area));
            if last.as_ref() != Some(&shot) {
                changed = Instant::now();
                post(Event::Behind(pane, Box::new(shot.clone())));
                last = Some(shot);
            }
        }
    }
}

fn real(area: &RECT) -> (u32, u32) {
    ((area.right - area.left).max(1) as u32, (area.bottom - area.top).max(1) as u32)
}

fn clear(area: &RECT) -> Shot {
    Shot { pixels: vec![0; 4], size: (1, 1), real: real(area) }
}

fn grab(area: &RECT) -> Option<Shot> {
    let picture = image::load_from_memory(&desk::look(area)?).ok()?.into_rgba8();
    let size = picture.dimensions();
    let mut pixels = picture.into_raw();
    for p in pixels.as_chunks_mut::<4>().0 {
        *p = [p[2], p[1], p[0], 255];
    }
    Some(Shot { pixels, size, real: real(area) })
}
