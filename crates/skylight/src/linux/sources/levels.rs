//! Listens to what the default output plays, with `pw-record`.

use super::{analyse, Levels, BANDS, N};
use crate::sources::{post, Event};
use std::io::Read;
use std::process::{Child, Command, Stdio};

const RATE: f32 = 48_000.0;
/// Samples between two readings, about 30 a second.
const STEP: usize = 1600;

/// Stops the recorder however the listening ends.
struct Recorder(Child);

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Since PipeWire 1.4, `pw-record` needs `--raw` to write bare samples. Without it, newer
/// versions write an AU file with big-endian samples, which reads as silence here.
/// Older versions write bare samples anyway, and refuse the option.
fn has_raw() -> bool {
    Command::new("pw-record")
        .arg("--help")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("--raw"))
}

fn record() -> Option<Recorder> {
    let child = Command::new("pw-record")
        .args(has_raw().then_some("--raw"))
        .args(["-P", "{ stream.capture.sink = true stream.monitor = true node.name = skylight-levels }"])
        .args(["--format", "f32", "--rate", "48000", "--channels", "1", "--latency", "30ms", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    Some(Recorder(child))
}

/// Returns when another app is wanted, or the recorder stops.
fn capture(shared: &Levels, app: &str) -> Option<()> {
    let mut recorder = record()?;
    let mut from = recorder.0.stdout.take()?;
    let mut ring = [0f32; N];
    let mut shown = [0f32; BANDS];
    let mut peak = 0f32;
    let mut quiet = false;
    let mut raw = [0u8; STEP * 4];
    while shared.wants(app) {
        // Blocks while nothing plays, which costs nothing.
        from.read_exact(&mut raw).ok()?;
        let new: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let keep = new.len().min(N);
        ring.copy_within(keep.., 0);
        ring[N - keep..].copy_from_slice(&new[new.len() - keep..]);
        let bands = analyse(&ring, RATE);
        let loudest = bands.iter().copied().fold(0.0, f32::max);
        // Follow the song's own loudness so quiet tracks still move.
        peak = (peak * 0.99).max(loudest).max(0.0003);
        for (now, new) in shown.iter_mut().zip(bands) {
            let new = (new / peak).sqrt().min(1.0);
            *now = if new > *now { new } else { *now * 0.78 + new * 0.22 };
        }
        // Silence draws the same still dots again and again, so say it once.
        let still = shown.iter().all(|v| *v < 0.001);
        if !(still && quiet) {
            post(Event::Levels(shown));
        }
        quiet = still;
    }
    Some(())
}

impl Levels {
    pub fn start() -> Self {
        let me = Self::default();
        let shared = me.clone();
        crate::sources::work("levels", move || loop {
            let (app, wake) = &*shared.0;
            let app = wake.wait_while(app.lock().unwrap(), |app| app.is_none()).unwrap().clone();
            if capture(&shared, &app.unwrap_or_default()).is_none() {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        });
        me
    }
}
