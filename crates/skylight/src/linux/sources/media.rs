//! Players that speak MPRIS, the desktop's media interface.

use super::{accent, pick, Art, Choice, Command, Player, Track, What, Wishes, GRACE};
use crate::sources::apps::{exe, Browsers, Face, Faces};
use crate::sources::{bus, post, web, Event};
use std::collections::HashMap;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{Error, Result};
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::zvariant::{ObjectPath, OwnedValue};
use zbus::MatchRule;

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

struct Held {
    /// Name on the bus.
    service: String,
    /// Number of the connection behind it.
    number: usize,
    browser: bool,
    face: Face,
    title: String,
    playing: bool,
    stopped: Option<Instant>,
    /// When it last started playing.
    since: Option<Instant>,
}

/// `side` and `icon` are the artwork and app icon sizes to decode, in pixels.
pub fn start(side: u32, icon: u32, favourite: Option<String>) -> Sender<Command> {
    let (send, receive) = channel();
    let me = send.clone();
    crate::sources::work("media", move || {
        let Some(bus) = bus::session() else { return };
        // Listening starts before the first look, so nothing falls between.
        listen(me);
        let mut desk = Desk {
            bus,
            side,
            browsers: Browsers::load(),
            faces: Faces::new(icon),
            held: vec![],
            shown: None,
            wishes: Wishes { favourite, ..Default::default() },
            art: None,
            art_url: String::new(),
        };
        desk.sync();
        desk.report(true);
        loop {
            // Players fire several events per change, so gather them.
            let mut next = match desk.grace() {
                Some(wait) => match receive.recv_timeout(wait) {
                    Err(RecvTimeoutError::Disconnected) => return,
                    other => other.ok(),
                },
                None => match receive.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                },
            };
            let mut song = false;
            while let Some(command) = next {
                song |= desk.handle(command);
                next = receive.recv_timeout(Duration::from_millis(60)).ok();
            }
            desk.report(song);
        }
    });
    send
}

/// Turns signals from players into commands for the media thread.
fn listen(tell: Sender<Command>) {
    let rules = [
        MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .path(PATH)
            .map(|b| b.build()),
        MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")
            .and_then(|b| b.member("NameOwnerChanged"))
            .and_then(|b| b.arg0ns("org.mpris.MediaPlayer2"))
            .map(|b| b.build()),
    ];
    for rule in rules.into_iter().flatten() {
        let Some(bus) = bus::session() else { return };
        let Ok(signals) = MessageIterator::for_match_rule(rule, &bus, Some(64)) else { continue };
        let tell = tell.clone();
        std::thread::spawn(move || {
            for message in signals.flatten() {
                let header = message.header();
                let member = header.member().map(|m| m.as_str()).unwrap_or_default();
                let number = header.sender().map(|s| number(s.as_str())).unwrap_or_default();
                let command = match member {
                    "NameOwnerChanged" => Some(Command::Sessions),
                    "Seeked" => Some(Command::Refresh(number, What::Time)),
                    "PropertiesChanged" => {
                        let body = message.body();
                        let changed: Option<(String, HashMap<String, OwnedValue>, Vec<String>)> = body.deserialize().ok();
                        changed.map(|(_, changed, _)| {
                            let what = if changed.contains_key("Metadata") {
                                What::Song
                            } else if changed.contains_key("PlaybackStatus") {
                                What::State
                            } else {
                                What::Time
                            };
                            Command::Refresh(number, what)
                        })
                    }
                    _ => None,
                };
                if let Some(command) = command {
                    if tell.send(command).is_err() {
                        return;
                    }
                }
            }
        });
    }
}

/// A connection name such as ":1.42" as a number.
fn number(unique: &str) -> usize {
    unique.rsplit('.').next().and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// Every player and the one on show. Lives on the media thread.
struct Desk {
    bus: Connection,
    side: u32,
    browsers: Browsers,
    faces: Faces,
    held: Vec<(String, Held)>,
    shown: Option<String>,
    wishes: Wishes,
    art: Option<Arc<Art>>,
    art_url: String,
}

/// The pid behind a name on the bus, and the number of its connection.
fn owner(bus: &Connection, service: &str) -> Option<(u32, usize)> {
    let dbus = bus::proxy(bus, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus")?;
    let unique: String = dbus.call("GetNameOwner", &(service,)).ok()?;
    let pid: u32 = dbus.call("GetConnectionUnixProcessID", &(&unique,)).ok()?;
    Some((pid, number(&unique)))
}

/// Player id from its bus name, without the part that tells runs apart.
pub(crate) fn player_id(service: &str) -> String {
    let name = service.strip_prefix(PREFIX).unwrap_or(service);
    name.split(".instance").next().unwrap_or(name).into()
}

fn players(bus: &Connection) -> Vec<String> {
    let dbus = bus::proxy(bus, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus");
    let names: Option<Vec<String>> = dbus.and_then(|d| d.call("ListNames", &()).ok());
    let mut all = names.unwrap_or_default();
    // The last of these only repeats what another player says.
    all.retain(|n| n.starts_with(PREFIX) && !n.ends_with(".playerctld"));
    all.sort();
    all
}

impl Desk {
    /// Follows every player that exists now, and only those.
    fn sync(&mut self) {
        let mut old = std::mem::take(&mut self.held);
        for service in players(&self.bus) {
            let Some((pid, number)) = owner(&self.bus, &service) else { continue };
            let base = player_id(&service);
            let mut id = base.clone();
            let mut twin = 1;
            while self.held.iter().any(|(i, _)| *i == id) {
                twin += 1;
                id = format!("{base}.{twin}");
            }
            let before = old.iter().position(|(_, h)| h.service == service).map(|i| old.remove(i).1);
            let face = match &before {
                Some(b) => b.face.clone(),
                None => self.face(&service, &base, pid),
            };
            let mut held = Held {
                browser: self.browsers.has(&base),
                face,
                number,
                title: before.as_ref().map(|b| b.title.clone()).unwrap_or_default(),
                playing: before.as_ref().is_some_and(|b| b.playing),
                stopped: before.as_ref().and_then(|b| b.stopped),
                since: before.as_ref().and_then(|b| b.since),
                service,
            };
            held.look(&self.bus, true);
            self.held.push((id, held));
        }
        let gone = |id: &String| !self.held.iter().any(|(i, _)| i == id);
        if self.wishes.clicked.as_ref().is_some_and(gone) {
            self.wishes.clicked = None;
        }
    }

    fn face(&mut self, service: &str, id: &str, pid: u32) -> Face {
        let said: Option<(String, String)> = bus::proxy(&self.bus, service, PATH, "org.mpris.MediaPlayer2").map(|p| {
            let get = |name| p.get_property::<String>(name).unwrap_or_default();
            (get("DesktopEntry"), get("Identity"))
        });
        let (entry, name) = said.unwrap_or_default();
        let path = exe(pid);
        let mut face = self.faces.get(if entry.is_empty() { id } else { &entry }, path.as_deref());
        if !name.is_empty() {
            face.name = name;
        }
        face
    }

    /// Returns true when the song on show may have changed.
    fn handle(&mut self, command: Command) -> bool {
        match command {
            Command::Sessions => {
                self.sync();
                return true;
            }
            Command::Refresh(number, what) => {
                let mut shown = false;
                for (id, held) in self.held.iter_mut().filter(|(_, h)| h.number == number) {
                    if what != What::Time {
                        held.look(&self.bus, what == What::Song);
                    }
                    shown |= self.shown.as_ref() == Some(id);
                }
                return what == What::Song && shown;
            }
            Command::Show(id) => {
                self.wishes.touched = None;
                self.wishes.clicked = Some(id);
            }
            Command::ShowNext => {
                let named: Vec<_> = self.held.iter().filter(|(_, h)| !h.title.is_empty()).map(|(id, _)| id).collect();
                let at = named.iter().position(|id| Some(*id) == self.shown.as_ref()).map_or(0, |i| i + 1);
                self.wishes.touched = None;
                self.wishes.clicked = named.get(at % named.len().max(1)).map(|id| id.to_string());
            }
            Command::Favour(id) => {
                let same = self.wishes.favourite.as_ref() == Some(&id);
                self.wishes.favourite = (!same).then_some(id);
                self.wishes.fav_ack.user_rev = self.wishes.fav_ack.user_rev.wrapping_add(1);
            }
            Command::SetFavourite(id, seq) => {
                if seq >= self.wishes.fav_ack.set_seq {
                    self.wishes.favourite = id;
                    self.wishes.fav_ack.set_seq = seq;
                }
            }
            Command::ToggleIn(id) => {
                if let Some((_, held)) = self.held.iter().find(|(i, _)| *i == id) {
                    control(&self.bus, &held.service, Command::Toggle);
                }
            }
            command => {
                let Some(id) = self.shown.clone() else { return false };
                if let Some((_, held)) = self.held.iter().find(|(i, _)| *i == id) {
                    control(&self.bus, &held.service, command);
                    // Pausing from the island must not swap the player away.
                    self.wishes.touched = Some((id, Instant::now()));
                }
            }
        }
        false
    }

    /// Time until a player that just stopped counts as stopped.
    fn grace(&self) -> Option<Duration> {
        let left = |(_, h): &(String, Held)| GRACE.checked_sub(h.stopped?.elapsed());
        self.held.iter().filter_map(left).min().map(|d| d + Duration::from_millis(10))
    }

    fn report(&mut self, song: bool) {
        let named: Vec<&(String, Held)> = self.held.iter().filter(|(_, h)| !h.title.is_empty()).collect();
        let choices: Vec<_> = named
            .iter()
            .map(|(id, h)| Choice {
                id,
                playing: h.playing || h.stopped.is_some_and(|s| s.elapsed() < GRACE),
                browser: h.browser,
                since: h.since,
            })
            .collect();
        let at = pick(&choices, &self.wishes, self.shown.as_deref());
        let shown = at.map(|i| named[i]);
        let new = shown.map(|s| s.0.clone());
        let fresh = song || new != self.shown;
        self.shown = new;
        let favourite = self.wishes.favourite.clone();
        let track = shown.and_then(|(id, h)| {
            let player = bus::proxy(&self.bus, &h.service, PATH, PLAYER)?;
            let song = Song::read(&player)?;
            if fresh && (song.art != self.art_url || self.art.is_none()) {
                self.art = picture(&song.art, self.side).ok().map(Arc::new);
                self.art_url.clone_from(&song.art);
            }
            let position = player.get_property::<i64>("Position").unwrap_or(0).max(0) as f64 / 1e6;
            Some(Box::new(Track {
                title: song.title,
                artist: song.artist,
                app: id.clone(),
                playing: h.playing,
                seekable: player.get_property::<bool>("CanSeek").unwrap_or(false),
                length: song.length,
                position,
                at: Instant::now(),
                // Titles of web videos are nobody else's business.
                public: !h.browser || favourite.as_ref() == Some(id),
                art: self.art.clone(),
            }))
        });
        let players = named
            .iter()
            .map(|(id, h)| Player {
                id: id.clone(),
                name: h.face.name.clone(),
                icon: h.face.icon.clone(),
                title: h.title.clone(),
                playing: h.playing,
                shown: self.shown.as_ref() == Some(id),
                favourite: favourite.as_ref() == Some(id),
            })
            .collect();
        post(Event::Media(track, players, favourite, self.wishes.fav_ack));
    }
}

impl Held {
    fn look(&mut self, bus: &Connection, song: bool) {
        let Some(player) = bus::proxy(bus, &self.service, PATH, PLAYER) else { return };
        if song {
            if let Some(song) = Song::read(&player) {
                self.title = song.title;
            }
        }
        let playing = player.get_property::<String>("PlaybackStatus").is_ok_and(|s| s == "Playing");
        if playing != self.playing {
            let now = Instant::now();
            if playing {
                // Back within the grace time is still the same run.
                if self.stopped.is_none_or(|s| s.elapsed() > GRACE) {
                    self.since = Some(now);
                }
                self.stopped = None;
            } else {
                self.stopped = Some(now);
            }
            self.playing = playing;
        }
    }
}

/// What a player says about the current song.
#[derive(Default)]
struct Song {
    title: String,
    artist: String,
    /// Address of the artwork.
    art: String,
    /// Seconds.
    length: f64,
    /// The song's own name on the bus, needed to jump within it.
    id: String,
}

impl Song {
    fn read(player: &Proxy) -> Option<Self> {
        let all: HashMap<String, OwnedValue> = player.get_property("Metadata").ok()?;
        let text = |key: &str| all.get(key).and_then(bus::text).unwrap_or_default();
        Some(Self {
            title: text("xesam:title"),
            artist: all.get("xesam:artist").and_then(bus::list).unwrap_or_default(),
            art: text("mpris:artUrl"),
            length: all.get("mpris:length").and_then(bus::number).unwrap_or(0).max(0) as f64 / 1e6,
            id: text("mpris:trackid"),
        })
    }
}

fn control(bus: &Connection, service: &str, command: Command) {
    let Some(player) = bus::proxy(bus, service, PATH, PLAYER) else { return };
    let _ = match command {
        Command::Toggle => player.call_method("PlayPause", &()),
        Command::Next => player.call_method("Next", &()),
        Command::Previous => player.call_method("Previous", &()),
        Command::Seek(to) => {
            let to = (to * 1e6) as i64;
            let id = Song::read(&player).map(|s| s.id).unwrap_or_default();
            match ObjectPath::try_from(id.as_str()) {
                Ok(id) => player.call_method("SetPosition", &(id, to)),
                Err(_) => {
                    let at = player.get_property::<i64>("Position").unwrap_or(0);
                    player.call_method("Seek", &(to - at,))
                }
            }
        }
        _ => return,
    };
}

/// The bus name of the player called `id`.
fn service(bus: &Connection, id: &str) -> Option<String> {
    let base = id.split('.').next().unwrap_or(id);
    players(bus).into_iter().find(|s| player_id(s) == base)
}

/// The process of the player called `id`.
pub fn pid(id: &str) -> Option<u32> {
    let bus = bus::session()?;
    let service = service(&bus, id)?;
    owner(&bus, &service).map(|o| o.0)
}

/// Asks the player called `id` to show itself. False when there is none.
pub fn raise(id: &str) -> bool {
    let Some(bus) = bus::session() else { return false };
    let Some(service) = service(&bus, id) else { return false };
    let player = bus::proxy(&bus, &service, PATH, "org.mpris.MediaPlayer2");
    player.is_some_and(|p| p.call_method("Raise", &()).is_ok())
}

/// The picture behind an address a player gave.
fn picture(url: &str, side: u32) -> Result<Art> {
    let bytes = if let Some(path) = url.strip_prefix("file://") {
        std::fs::read(unescape(path))?
    } else if url.starts_with("https://") || url.starts_with("http://") {
        web::request(url, None)?
    } else {
        return Err(Error::new("no artwork"));
    };
    decode(&bytes, side)
}

/// A path as it was before it went into an address.
fn unescape(path: &str) -> std::path::PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let raw = path.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < raw.len() {
        let code = (raw[i] == b'%')
            .then(|| path.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match code {
            Some(byte) => (out.push(byte), i += 3),
            None => (out.push(raw[i]), i += 1),
        };
    }
    std::ffi::OsString::from_vec(out).into()
}

/// Decodes at display size, cropped to a centred square.
pub fn decode(bytes: &[u8], side: u32) -> Result<Art> {
    use image::imageops::FilterType;
    let full = image::load_from_memory(bytes).map_err(Error::new)?;
    let square = full.resize_to_fill(side, side, FilterType::CatmullRom).into_rgba8();
    Ok(art(square.into_raw(), side, false))
}

/// Makes `Art` of square RGBA pixels.
pub fn art(mut pixels: Vec<u8>, side: u32, premultiplied: bool) -> Art {
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
        if !premultiplied {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
    }
    let accent = accent(&pixels);
    Art { pixels, side, accent }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_addresses_are_read() {
        assert_eq!(player_id("org.mpris.MediaPlayer2.firefox.instance_1_23"), "firefox");
        assert_eq!(player_id("org.mpris.MediaPlayer2.spotify"), "spotify");
        assert_eq!(unescape("/a%20b/%E2%99%AA%").to_str(), Some("/a b/\u{266a}%"));
        assert_eq!(number(":1.42"), 42);
    }
}
