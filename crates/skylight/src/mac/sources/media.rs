//! Now playing, as MediaRemote has it. See `media.m` for how it is asked.
//! macOS names one player at a time, so there is no list to choose from.

use super::{accent, Art, Command, FavouriteAck, Player, Track};
use crate::sources::apps::{Browsers, Face, Faces};
use crate::sources::{audio, post, Event};
use serde_json::Value;
use skylight_mac::{cf, host};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command as Run, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::Thread;
use std::time::{Duration, Instant, SystemTime};

static HELPER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/media.dylib"));

// The helper costs a few megabytes, so it runs only while there is something to
// tell: sound is coming out, or there is a song to show, playing or paused.
const LOOK: Duration = Duration::from_secs(1);
/// How long it stays with no song to show.
const EMPTY: Duration = Duration::from_secs(30);

static ASKED: AtomicBool = AtomicBool::new(false);
static KEEPER: OnceLock<Thread> = OnceLock::new();

/// The user is looking or has asked for something, so a helper should run.
pub fn wake() {
    ASKED.store(true, Ordering::Relaxed);
    if let Some(keeper) = KEEPER.get() {
        keeper.unpark();
    }
}

/// Loads the library and runs it.
const LOADER: &str = r#"
use DynaLoader;
my $lib = DynaLoader::dl_load_file($ARGV[0], 0) or die DynaLoader::dl_error();
my $sym = DynaLoader::dl_find_symbol($lib, "skylight_media") or die DynaLoader::dl_error();
DynaLoader::dl_install_xsub("main::run", $sym);
&main::run();
"#;

/// Decodes at display size, cropped to a centred square.
pub fn decode(bytes: &[u8], side: u32) -> Option<Art> {
    let pixels = cf::square(bytes, side)?;
    let accent = accent(&pixels);
    Some(Art { pixels, side, accent })
}

fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits) = (0u32, 0);
    for c in text.bytes().filter(|c| *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = (held << 6 | v as u32) & 0xffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    Some(out)
}

struct Desk {
    side: u32,
    browsers: Browsers,
    faces: Faces,
    favourite: Option<String>,
    fav_ack: FavouriteAck,
    /// The picture that came last, by the name the helper gave it.
    art: Option<(String, Arc<Art>)>,
    shown: Option<(Box<Track>, Face)>,
    input: Option<ChildStdin>,
    /// The running helper has said what is playing.
    told: bool,
    /// A command that came before one did.
    waiting: Option<Command>,
}

impl Desk {
    fn line(&mut self, line: &str) {
        if let Some(rest) = line.strip_prefix("art ") {
            let art = rest.split_once(' ').and_then(|(key, data)| {
                let art = decode(&unbase64(data)?, self.side)?;
                Some((key.to_owned(), Arc::new(art)))
            });
            self.art = art.or_else(|| self.art.take());
            return;
        }
        let Ok(said) = serde_json::from_str::<Value>(line) else { return };
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
        let art = self.art.as_ref().filter(|(key, _)| said["art"].as_str() == Some(key)).map(|a| a.1.clone());
        self.shown = track(&said, now).map(|mut track| {
            let pid = said["pid"].as_u64().unwrap_or(0) as u32;
            let path = crate::sources::apps::exe(pid);
            let face = self.faces.get(&track.app, path.as_deref());
            // Titles of web videos are nobody else's business.
            track.public = !self.browsers.has(&track.app) || self.favourite.as_ref() == Some(&track.app);
            track.art = art;
            (Box::new(track), face)
        });
        self.report();
        self.told = true;
        if let Some(command) = self.waiting.take() {
            self.handle(command);
        }
    }

    fn report(&mut self) {
        let players = self
            .shown
            .iter()
            .map(|(track, face)| Player {
                id: track.app.clone(),
                name: face.name.clone(),
                icon: face.icon.clone(),
                title: track.title.clone(),
                playing: track.playing,
                shown: true,
                favourite: self.favourite.as_ref() == Some(&track.app),
            })
            .collect();
        post(Event::Media(self.shown.as_ref().map(|s| s.0.clone()), players, self.favourite.clone(), self.fav_ack));
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Favour(id) => {
                let same = self.favourite.as_ref() == Some(&id);
                self.favourite = (!same).then_some(id);
                self.fav_ack.user_rev = self.fav_ack.user_rev.wrapping_add(1);
                self.report();
                return;
            }
            Command::SetFavourite(id, seq) => {
                if seq >= self.fav_ack.set_seq {
                    self.favourite = id;
                    self.fav_ack.set_seq = seq;
                }
                self.report();
                return;
            }
            _ => {}
        }
        if !self.told {
            // No helper to tell yet. It is done once one has said what is
            // playing, so that a player that was closed is not opened again.
            self.waiting = Some(command);
            wake();
            return;
        }
        let word = match command {
            Command::Toggle => "toggle".to_owned(),
            Command::Next => "next".into(),
            Command::Previous => "previous".into(),
            Command::Seek(to) => format!("seek {to}"),
            Command::ToggleIn(id) if self.shown.as_ref().is_some_and(|s| s.0.app == id) => "toggle".into(),
            // There is one player to choose from.
            _ => return,
        };
        if let Some(input) = &mut self.input {
            let _ = writeln!(input, "{word}");
        }
    }

    /// The helper is gone.
    fn lost(&mut self) {
        self.input = None;
        self.told = false;
    }

    /// The helper was stopped, so what it told is no longer kept up.
    fn forget(&mut self) {
        self.lost();
        self.art = None;
        if self.shown.take().is_some() {
            self.report();
        }
    }
}

/// Runs one helper until it ends or there is no more need for it. True when
/// it was stopped from here.
fn run(desk: &Arc<Mutex<Desk>>) -> bool {
    let Some(mut child) = helper() else { return false };
    let out = child.stdout.take();
    desk.lock().unwrap().input = child.stdin.take();
    let heard = desk.clone();
    let reader = std::thread::spawn(move || {
        for line in out.into_iter().flat_map(|o| BufReader::new(o).lines()) {
            let Ok(line) = line else { break };
            heard.lock().unwrap().line(&line);
        }
    });
    let mut busy = Instant::now();
    let stopped = loop {
        std::thread::sleep(LOOK);
        if reader.is_finished() {
            break false;
        }
        let wanted = audio::sounding() || ASKED.swap(false, Ordering::Relaxed);
        let desk = desk.lock().unwrap();
        // A song that is listed, paused or not, keeps it.
        if wanted || desk.shown.is_some() {
            busy = Instant::now();
        } else if busy.elapsed() >= EMPTY {
            break true;
        }
    };
    if stopped {
        let _ = child.kill();
    }
    let _ = reader.join();
    let _ = child.wait();
    stopped
}

/// What the helper said, as a track. `now` is in seconds since 1970.
fn track(said: &Value, now: f64) -> Option<Track> {
    let text = |key: &str| said[key].as_str().unwrap_or("").to_owned();
    let title = said["title"].as_str()?.to_owned();
    let playing = said["playing"].as_bool().unwrap_or(false);
    let length = said["length"].as_f64().unwrap_or(0.0);
    let mut position = said["position"].as_f64().unwrap_or(0.0);
    if playing {
        // The report may be old; players only refresh it now and then.
        let age = now - said["stamp"].as_f64().unwrap_or(now);
        if (0.0..36000.0).contains(&age) {
            position += age;
        }
    }
    Some(Track {
        title,
        artist: text("artist"),
        app: text("app"),
        playing,
        seekable: length > 0.0,
        length,
        position,
        at: Instant::now(),
        public: false,
        art: None,
    })
}

fn helper() -> Option<Child> {
    let folder = crate::boot::own();
    let path = folder.join("media.dylib");
    std::fs::create_dir_all(&folder).ok()?;
    if std::fs::read(&path).ok().as_deref() != Some(HELPER) {
        // Replaced whole, so one that is loaded now is left as it is.
        let new = folder.join("media.dylib.new");
        std::fs::write(&new, HELPER).ok()?;
        std::fs::rename(new, &path).ok()?;
    }
    Run::new("/usr/bin/perl")
        .arg("-e")
        .arg(LOADER)
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

/// `side` and `icon` are the artwork and app icon sizes, in points.
pub fn start(side: u32, icon: u32, favourite: Option<String>) -> Sender<Command> {
    let sharp = host::backing();
    let (send, receive) = channel();
    let desk = Arc::new(Mutex::new(Desk {
        side: (side as f64 * sharp) as u32,
        browsers: Browsers::load(),
        faces: Faces::new((icon as f64 * sharp) as u32),
        favourite,
        fav_ack: FavouriteAck::default(),
        art: None,
        shown: None,
        input: None,
        told: false,
        waiting: None,
    }));
    let shared = desk.clone();
    let keeper = crate::sources::work("media", move || {
        // A helper that keeps ending early means macOS no longer allows it.
        let mut early = 0;
        // It looks once at the start, for a song that is already paused.
        while early < 3 {
            let began = Instant::now();
            if run(&shared) {
                shared.lock().unwrap().forget();
                early = 0;
                while !audio::sounding() && !ASKED.load(Ordering::Relaxed) {
                    std::thread::park_timeout(LOOK);
                }
            } else {
                shared.lock().unwrap().lost();
                early = if began.elapsed() < Duration::from_secs(30) { early + 1 } else { 0 };
                std::thread::sleep(LOOK);
            }
        }
    });
    let _ = KEEPER.set(keeper.thread().clone());
    std::thread::spawn(move || {
        while let Ok(command) = receive.recv() {
            desk.lock().unwrap().handle(command);
        }
    });
    send
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_come_back_from_text() {
        assert_eq!(unbase64("c2t5bGlnaHQ=").unwrap(), b"skylight");
        assert!(unbase64("no spaces").is_none());
    }

    #[test]
    fn a_report_becomes_a_track_that_has_run_on() {
        let said = serde_json::json!({
            "title": "Song", "artist": "Band", "app": "com.example.player", "playing": true,
            "length": 180, "position": 10, "stamp": 1000,
        });
        let track = track(&said, 1005.0).unwrap();
        assert_eq!((track.title.as_str(), track.artist.as_str()), ("Song", "Band"));
        assert!(track.playing && track.seekable);
        assert!((track.position() - 15.0).abs() < 0.5);
        assert!(super::track(&serde_json::json!({ "art": "" }), 0.0).is_none());
    }
}
