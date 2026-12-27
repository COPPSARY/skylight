//! Live loudness per frequency band of the player on show.
//! Nothing is recorded: samples are reduced to six numbers and dropped.
//! A Mac is not listened to at all, and its bars move by themselves.

use std::f32::consts::PI;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[cfg_attr(windows, path = "../windows/sources/levels.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/levels.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/levels.rs")]
mod sys;

pub const BANDS: usize = 6;
#[cfg_attr(target_os = "macos", allow(dead_code))]
const N: usize = 1024;
#[cfg_attr(not(windows), allow(dead_code))]
const FRAME: Duration = Duration::from_millis(33);

/// The app to listen to, or none. Listening to nothing costs nothing.
#[derive(Clone, Default)]
pub struct Levels(Arc<(Mutex<Option<String>>, Condvar)>);

impl Levels {
    pub fn set(&self, app: Option<&str>) {
        let mut now = self.0 .0.lock().unwrap();
        if now.as_deref() != app {
            *now = app.map(Into::into);
            self.0 .1.notify_one();
        }
    }

    fn wants(&self, app: &str) -> bool {
        self.0 .0.lock().unwrap().as_deref() == Some(app)
    }
}

/// Average magnitude in six bands spaced by ear, roughly 60 Hz to 9 kHz.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn analyse(samples: &[f32; N], rate: f32) -> [f32; BANDS] {
    let mut re = [0f32; N];
    let mut im = [0f32; N];
    for (i, s) in samples.iter().enumerate() {
        let window = 0.5 - 0.5 * (2.0 * PI * i as f32 / N as f32).cos();
        re[(i as u32).reverse_bits() as usize >> (32 - N.ilog2())] = s * window;
    }
    let mut half = 1;
    while half < N {
        let (step_i, step_r) = (-PI / half as f32).sin_cos();
        for start in (0..N).step_by(half * 2) {
            let (mut wr, mut wi) = (1f32, 0f32);
            for a in start..start + half {
                let b = a + half;
                let (tr, ti) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                (re[a], im[a]) = (re[a] + tr, im[a] + ti);
                (wr, wi) = (wr * step_r - wi * step_i, wr * step_i + wi * step_r);
            }
        }
        half *= 2;
    }
    const EDGES: [f32; BANDS + 1] = [50.0, 130.0, 300.0, 700.0, 1600.0, 3800.0, 9000.0];
    std::array::from_fn(|band| {
        let bin = |hz: f32| (hz * N as f32 / rate).round() as usize;
        let low = bin(EDGES[band]).max(1);
        let high = bin(EDGES[band + 1]).clamp(low + 1, N / 2);
        let sum: f32 = (low..high).map(|i| re[i].hypot(im[i])).sum();
        // Highs carry less energy, so tilt them up.
        sum / (high - low) as f32 / N as f32 * (1.0 + band as f32 * 1.2)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32) -> [f32; N] {
        std::array::from_fn(|i| (2.0 * PI * hz * i as f32 / 48000.0).sin())
    }

    #[test]
    fn each_tone_lights_its_own_band() {
        for (band, hz) in [90.0, 210.0, 500.0, 1100.0, 2500.0, 6000.0].into_iter().enumerate() {
            let got = analyse(&tone(hz), 48000.0);
            let best = (0..BANDS).max_by(|a, b| got[*a].total_cmp(&got[*b])).unwrap();
            assert_eq!(best, band, "{hz} Hz gave {got:?}");
        }
    }

    #[test]
    fn silence_is_zero() {
        assert_eq!(analyse(&[0.0; N], 48000.0), [0.0; BANDS]);
    }
}
