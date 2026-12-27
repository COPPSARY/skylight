//! Plays a GIF behind the island. The still picture shows its beginning; this
//! sends what comes after, as long as someone can see it.

use super::{post, Event};
use gif::{ColorOutput, DecodeOptions, Decoder, DisposalMethod, MemoryLimit};
use std::fs::File;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Longest side in pixels. Less than for a still one, as each is drawn anew.
const SIDE: usize = 720;
/// Pixels of the largest that plays. Others stay still.
const LARGE: usize = 4_200_000;
/// Shorter steps are taken together.
const LEAST: Duration = Duration::from_millis(30);
/// Files that ask for no time at all get this, as in browsers.
const USUAL: Duration = Duration::from_millis(100);

/// Premultiplied BGRA, and its size.
pub struct Frame {
    reel: usize,
    pub pixels: Vec<u8>,
    pub size: (u32, u32),
}

#[derive(Default)]
struct State {
    plays: bool,
    gone: bool,
    /// The last one was not shown yet.
    waits: bool,
    /// Room for the next one, from one that was shown.
    spare: Vec<u8>,
}

type Shared = Arc<(Mutex<State>, Condvar)>;

/// Stops for good when dropped.
pub struct Reel {
    id: usize,
    shared: Shared,
}

impl Reel {
    /// Of a file that may be a GIF. Nothing comes of any other. It stands still
    /// until told to play.
    pub fn open(path: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let me = Self { id: NEXT.fetch_add(1, Ordering::Relaxed), shared: Shared::default() };
        let (id, shared, path) = (me.id, me.shared.clone(), PathBuf::from(path));
        super::work("reel", move || run(id, &shared, &path));
        me
    }

    pub fn play(&self, on: bool) {
        self.tell(|s| {
            s.plays = on;
            if !on {
                s.spare = vec![];
            }
        });
    }

    /// Whether this one is of the reel.
    pub fn takes(&self, frame: &Frame) -> bool {
        frame.reel == self.id
    }

    /// It is on screen now, so the next may come, in the same room.
    pub fn shown(&self, frame: Frame) {
        self.tell(|s| {
            s.waits = false;
            if s.plays {
                s.spare = frame.pixels;
            }
        });
    }

    fn tell(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.shared.0.lock().unwrap());
        self.shared.1.notify_one();
    }
}

impl Drop for Reel {
    fn drop(&mut self) {
        self.tell(|s| s.gone = true);
    }
}

fn run(id: usize, shared: &Shared, path: &Path) {
    // Nothing is read before it has to be.
    if !pause(shared, Duration::ZERO) {
        return;
    }
    let mut first = true;
    loop {
        let Some(mut film) = Film::open(path) else { return };
        let (mut count, mut due, mut step) = (0, Instant::now(), Duration::ZERO);
        while let Some(long) = film.next() {
            count += 1;
            // The still picture is the first one already.
            if !(first && count == 1) && (step.is_zero() || step >= LEAST) {
                let room = std::mem::take(&mut shared.0.lock().unwrap().spare);
                let (pixels, size) = film.picture(room);
                let left = due.saturating_duration_since(Instant::now());
                if !pause(shared, left) {
                    return;
                }
                shared.0.lock().unwrap().waits = true;
                post(Event::Reel(Box::new(Frame { reel: id, pixels, size })));
                step = Duration::ZERO;
                // After a rest it goes on from here, without catching up.
                due = due.max(Instant::now() - LEAST);
            }
            step += long;
            due += long;
        }
        // One picture is no film.
        if count < 2 {
            return;
        }
        first = false;
        if !pause(shared, due.saturating_duration_since(Instant::now())) {
            return;
        }
    }
}

/// Waits this long, and for as long as nobody looks. False when it is over.
fn pause(shared: &Shared, long: Duration) -> bool {
    let (lock, wake) = &**shared;
    let end = Instant::now() + long;
    let mut state = lock.lock().unwrap();
    loop {
        let left = end.saturating_duration_since(Instant::now());
        state = match &*state {
            s if s.gone => return false,
            s if !s.plays || s.waits => wake.wait(state).unwrap(),
            _ if left.is_zero() => return true,
            _ => wake.wait_timeout(state, left).unwrap().0,
        };
    }
}

/// A box in pixels: left, top, right and bottom.
type Area = [usize; 4];

/// A GIF stores of each picture only what is new.
struct Film {
    from: Decoder<File>,
    size: (usize, usize),
    pixels: Vec<u8>,
    /// The new part, as numbers of colours.
    part: Vec<u8>,
    /// What to put back before the next one is drawn, and where.
    undo: Option<(Area, Vec<u8>)>,
}

impl Film {
    fn open(path: &Path) -> Option<Self> {
        let mut how = DecodeOptions::new();
        // Turned into colours only once, on the way to where they belong.
        how.set_color_output(ColorOutput::Indexed);
        how.set_memory_limit(MemoryLimit::Bytes(NonZeroU64::new(LARGE as u64 * 4)?));
        let from = how.read_info(File::open(path).ok()?).ok()?;
        let size = (from.width() as usize, from.height() as usize);
        let fits = (1..=LARGE).contains(&(size.0 * size.1));
        fits.then(|| Self { from, size, pixels: vec![0; size.0 * size.1 * 4], part: vec![], undo: None })
    }

    /// Draws the next one, and says how long it stays. None at the end, or where
    /// the file is broken.
    fn next(&mut self) -> Option<Duration> {
        let (w, h) = self.size;
        let new = self.from.next_frame_info().ok()??;
        let (left, top, wide, high) = (new.left as usize, new.top as usize, new.width as usize, new.height as usize);
        let (dispose, delay, clear) = (new.dispose, new.delay, new.transparent);
        // Each is either solid or not there at all, as are numbers without a colour.
        let mut colours = [[0u8; 4]; 256];
        for (to, [r, g, b]) in colours.iter_mut().zip(self.from.palette().ok()?.as_chunks::<3>().0) {
            *to = [*b, *g, *r, 255];
        }
        if let Some(clear) = clear {
            colours[clear as usize] = [0; 4];
        }
        self.part.resize(self.from.buffer_size(), 0);
        self.from.read_into_buffer(&mut self.part).ok()?;
        if let Some((area, old)) = self.undo.take() {
            for (y, row) in (area[1]..area[3]).zip(old.chunks_exact((area[2] - area[0]).max(1) * 4)) {
                let at = (y * w + area[0]) * 4;
                self.pixels[at..at + row.len()].copy_from_slice(row);
            }
        }
        let area = [left.min(w), top.min(h), (left + wide).min(w), (top + high).min(h)];
        let long = (area[2] - area[0]) * 4;
        self.undo = match dispose {
            DisposalMethod::Background => Some((area, vec![0; long * (area[3] - area[1])])),
            DisposalMethod::Previous => {
                let rows = (area[1]..area[3]).map(|y| (y * w + area[0]) * 4);
                Some((area, rows.flat_map(|at| &self.pixels[at..at + long]).copied().collect()))
            }
            _ => None,
        };
        for (y, row) in (area[1]..area[3]).zip(self.part.chunks_exact(wide.max(1))) {
            let at = (y * w + area[0]) * 4;
            let to = self.pixels[at..at + long].as_chunks_mut::<4>().0;
            for (to, number) in to.iter_mut().zip(row) {
                let colour = colours[*number as usize];
                if colour[3] > 0 {
                    *to = colour;
                }
            }
        }
        Some(if delay < 2 { USUAL } else { Duration::from_millis(delay as u64 * 10) })
    }

    /// What it looks like now, no side longer than `SIDE`, in the room of an older one.
    fn picture(&self, mut out: Vec<u8>) -> (Vec<u8>, (u32, u32)) {
        out.clear();
        let (w, h) = self.size;
        let long = w.max(h);
        if long <= SIDE {
            out.extend_from_slice(&self.pixels);
            return (out, (w as u32, h as u32));
        }
        let (to_w, to_h) = ((w * SIDE / long).max(1), (h * SIDE / long).max(1));
        out.reserve(to_w * to_h * 4);
        for y in 0..to_h {
            let rows = y * h / to_h..(y + 1) * h / to_h;
            for x in 0..to_w {
                let (from, to) = (x * w / to_w, (x + 1) * w / to_w);
                let mut sum = [0u32; 4];
                for row in rows.clone() {
                    for p in self.pixels[(row * w + from) * 4..(row * w + to) * 4].as_chunks::<4>().0 {
                        for (sum, v) in sum.iter_mut().zip(p) {
                            *sum += u32::from(*v);
                        }
                    }
                }
                let count = (rows.len() * (to - from)) as u32;
                out.extend(sum.map(|v| (v / count) as u8));
            }
        }
        (out, (to_w as u32, to_h as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gif::{Encoder, Frame as Part};

    const RED: [u8; 4] = [0, 0, 255, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const NONE: [u8; 4] = [0; 4];

    /// Left, top, width, height, colour in the palette, time and disposal.
    type Piece = (u16, u16, u16, u16, u8, u16, DisposalMethod);

    fn file(name: &str, size: (u16, u16), parts: &[Piece]) -> PathBuf {
        let path = std::env::temp_dir().join(format!("skylight-reel-{}-{name}.gif", std::process::id()));
        let mut to = Encoder::new(File::create(&path).unwrap(), size.0, size.1, &[255, 0, 0, 0, 255, 0]).unwrap();
        for (left, top, width, height, colour, delay, dispose) in parts.iter().copied() {
            let buffer = vec![colour; width as usize * height as usize].into();
            to.write_frame(&Part { left, top, width, height, delay, dispose, buffer, ..Default::default() }).unwrap();
        }
        path
    }

    fn corners(film: &Film) -> [[u8; 4]; 2] {
        let all = film.pixels.as_chunks::<4>().0;
        [all[0], all[all.len() - 1]]
    }

    #[test]
    fn each_picture_is_drawn_over_what_stays_of_the_last() {
        use DisposalMethod::*;
        let path = file("stays", (4, 4), &[
            (0, 0, 4, 4, 0, 5, Keep), (2, 2, 2, 2, 1, 0, Previous), (0, 0, 1, 1, 1, 5, Background), (1, 1, 1, 1, 1, 5, Keep),
        ]);
        let mut film = Film::open(&path).unwrap();
        assert_eq!((film.next(), corners(&film)), (Some(Duration::from_millis(50)), [RED, RED]));
        assert_eq!((film.next(), corners(&film)), (Some(USUAL), [RED, GREEN]));
        // The last one was only lent.
        assert_eq!((film.next().is_some(), corners(&film)), (true, [GREEN, RED]));
        assert_eq!((film.next().is_some(), corners(&film)), (true, [NONE, RED]));
        assert_eq!(film.next(), None);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn parts_outside_of_the_picture_are_left_out() {
        let path = file("outside", (4, 4), &[(3, 3, 9, 9, 1, 5, DisposalMethod::Previous), (9, 9, 2, 2, 0, 5, DisposalMethod::Background), (0, 0, 1, 1, 0, 5, DisposalMethod::Keep)]);
        let mut film = Film::open(&path).unwrap();
        assert_eq!((film.next().is_some(), corners(&film)), (true, [NONE, GREEN]));
        assert_eq!((film.next().is_some(), corners(&film)), (true, [NONE, NONE]));
        assert_eq!((film.next().is_some(), corners(&film)), (true, [RED, NONE]));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_large_one_is_made_smaller() {
        let path = file("large", (1500, 500), &[(0, 0, 1500, 500, 0, 5, DisposalMethod::Keep), (750, 0, 750, 500, 1, 5, DisposalMethod::Keep)]);
        let mut film = Film::open(&path).unwrap();
        film.next();
        film.next();
        let (pixels, size) = film.picture(vec![9; 7]);
        assert_eq!((size, pixels.len()), ((720, 240), 720 * 240 * 4));
        let all = pixels.as_chunks::<4>().0;
        assert_eq!([all[0], all[359], all[360], all[719]], [RED, RED, GREEN, GREEN]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn other_files_do_not_play() {
        assert!(Film::open(Path::new("nowhere.gif")).is_none());
        assert!(Film::open(Path::new("Cargo.toml")).is_none());
        // A single picture ends by itself, without ever being sent.
        let path = file("single", (4, 4), &[(0, 0, 4, 4, 0, 5, DisposalMethod::Keep)]);
        let shared = Shared::default();
        shared.0.lock().unwrap().plays = true;
        run(0, &shared, &path);
        assert!(!shared.0.lock().unwrap().waits);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn it_waits_while_nobody_looks_and_ends_when_dropped() {
        let path = file("waits", (4, 4), &[(0, 0, 4, 4, 0, 3, DisposalMethod::Keep), (0, 0, 4, 4, 1, 3, DisposalMethod::Keep)]);
        let reel = Reel::open(path.to_str().unwrap());
        let waits = || reel.shared.0.lock().unwrap().waits;
        let soon = |what: &dyn Fn() -> bool| (0..200).any(|_| { std::thread::sleep(Duration::from_millis(10)); what() });
        std::thread::sleep(Duration::from_millis(120));
        assert!(!waits());
        reel.play(true);
        assert!(soon(&waits));
        // The next comes only after this one was shown, and not while stopped.
        reel.play(false);
        let one = Frame { reel: reel.id, pixels: vec![], size: (0, 0) };
        assert!(reel.takes(&one));
        reel.shown(one);
        assert!(!reel.takes(&Frame { reel: reel.id + 1, pixels: vec![], size: (0, 0) }));
        std::thread::sleep(Duration::from_millis(120));
        assert!(!waits());
        reel.play(true);
        assert!(soon(&waits));
        let left = Arc::downgrade(&reel.shared);
        drop(reel);
        assert!(soon(&|| left.strong_count() == 0));
        std::fs::remove_file(path).unwrap();
    }
}
