//! Moves the level bars while something plays. Nothing is listened to: hearing
//! what a Mac plays takes a Core Audio tap, and macOS shows a purple dot in the
//! menu bar for as long as one runs. So here the bars dance by themselves.

use super::{Levels, BANDS, FRAME};
use crate::sources::{post, Event};

/// Heights of the bars, from 0 to 1, after `frame` frames. Each is made of a
/// quick and a slow wave of its own, so the whole does not seem to repeat.
fn dance(frame: u32) -> [f32; BANDS] {
    const QUICK: [f64; BANDS] = [7.1, 9.3, 8.2, 11.0, 9.9, 12.4];
    const SLOW: [f64; BANDS] = [3.1, 4.3, 2.6, 5.2, 3.7, 4.9];
    /// The middle ones reach highest, as with most music.
    const REACH: [f64; BANDS] = [0.8, 0.95, 1.0, 0.9, 0.8, 0.7];
    let time = f64::from(frame) * FRAME.as_secs_f64();
    std::array::from_fn(|i| {
        let quick = (time * QUICK[i] + i as f64).sin();
        let slow = (time * SLOW[i]).sin();
        ((0.5 + 0.3 * quick + 0.2 * slow) * REACH[i]) as f32
    })
}

impl Levels {
    pub fn start() -> Self {
        let me = Self::default();
        let shared = me.clone();
        crate::sources::work("levels", move || {
            let mut frame = 0u32;
            loop {
                let (app, wake) = &*shared.0;
                let app = wake.wait_while(app.lock().unwrap(), |app| app.is_none()).unwrap().clone();
                let app = app.unwrap_or_default();
                while shared.wants(&app) {
                    post(Event::Levels(dance(frame)));
                    frame = frame.wrapping_add(1);
                    std::thread::sleep(FRAME);
                }
            }
        });
        me
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bar_moves_and_stays_in_range() {
        let frames: Vec<_> = (0..300).map(dance).collect();
        for band in 0..BANDS {
            let heights = frames.iter().map(|f| f[band]);
            let (low, high) = heights.fold((1f32, 0f32), |(low, high), h| (low.min(h), high.max(h)));
            assert!(low >= 0.0 && high <= 1.0, "bar {band} leaves its place: {low} to {high}");
            assert!(high - low > 0.5, "bar {band} barely moves: {low} to {high}");
        }
    }
}
