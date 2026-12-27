//! The system's media sessions.

use super::{accent, pick, Art, Choice, Command, Player, Track, What, Wishes, GRACE};
use crate::sources::apps::{Browsers, Face, Faces};
use crate::sources::{post, Event};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::IRandomAccessStreamReference;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;

type Manager = GlobalSystemMediaTransportControlsSessionManager;
type Session = GlobalSystemMediaTransportControlsSession;
const PLAYING: GlobalSystemMediaTransportControlsSessionPlaybackStatus =
    GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;

struct Held {
    session: Session,
    tokens: [i64; 3],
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
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let Ok(manager) = Manager::RequestAsync().and_then(|m| m.join()) else { return };
        let tell = me.clone();
        let _ = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tell.send(Command::Sessions);
            Ok(())
        }));
        let mut desk = Desk {
            manager, tell: me, side,
            browsers: Browsers::load(),
            faces: Faces::new(icon),
            held: vec![],
            shown: None,
            wishes: Wishes { favourite, ..Default::default() },
            art: None,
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

/// Every player and the one on show. Lives on the media thread.
struct Desk {
    manager: Manager,
    tell: Sender<Command>,
    side: u32,
    browsers: Browsers,
    faces: Faces,
    held: Vec<(String, Held)>,
    shown: Option<String>,
    wishes: Wishes,
    art: Option<Arc<Art>>,
}

impl Desk {
    /// Follows every session that exists now, and only those.
    fn sync(&mut self) {
        let old = std::mem::take(&mut self.held);
        for (_, h) in &old {
            let _ = h.session.RemoveMediaPropertiesChanged(h.tokens[0]);
            let _ = h.session.RemovePlaybackInfoChanged(h.tokens[1]);
            let _ = h.session.RemoveTimelinePropertiesChanged(h.tokens[2]);
        }
        let Ok(sessions) = self.manager.GetSessions() else { return };
        for session in &sessions {
            let Ok(id) = session.SourceAppUserModelId().map(|s| s.to_string_lossy()) else { continue };
            if self.held.iter().any(|(i, _)| *i == id) {
                continue;
            }
            let number = self.held.len();
            let send = |what| {
                let tell = self.tell.clone();
                move || { let _ = tell.send(Command::Refresh(number, what)); }
            };
            let (song, state, time) = (send(What::Song), send(What::State), send(What::Time));
            let tokens = [
                session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { song(); Ok(()) })),
                session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { state(); Ok(()) })),
                session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| { time(); Ok(()) })),
            ]
            .map(Result::unwrap_or_default);
            let before = old.iter().find(|(i, _)| *i == id).map(|(_, h)| h);
            let path = crate::sources::mixer::process(&id).map(|p| p.1);
            let mut held = Held {
                browser: self.browsers.has(&id),
                face: self.faces.get(&id, path.as_deref()),
                title: before.map(|b| b.title.clone()).unwrap_or_default(),
                playing: before.is_some_and(|b| b.playing),
                stopped: before.and_then(|b| b.stopped),
                since: before.and_then(|b| b.since),
                session, tokens,
            };
            held.look(true);
            self.held.push((id, held));
        }
        let gone = |id: &String| !self.held.iter().any(|(i, _)| i == id);
        if self.wishes.clicked.as_ref().is_some_and(gone) {
            self.wishes.clicked = None;
        }
    }

    /// Returns true when the song on show may have changed.
    fn handle(&mut self, command: Command) -> bool {
        match command {
            Command::Sessions => {
                self.sync();
                return true;
            }
            Command::Refresh(number, what) => {
                let Some((id, held)) = self.held.get_mut(number) else { return false };
                if what != What::Time {
                    held.look(what == What::Song);
                }
                return what == What::Song && self.shown.as_ref() == Some(id);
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
                    let _ = control(&held.session, Command::Toggle);
                }
            }
            command => {
                let Some(id) = self.shown.clone() else { return false };
                if let Some((_, held)) = self.held.iter().find(|(i, _)| *i == id) {
                    let _ = control(&held.session, command);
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
            let mut track = read(&h.session, self.side, fresh, &mut self.art).ok()?;
            // Titles of web videos are nobody else's business.
            track.public = !h.browser || favourite.as_ref() == Some(id);
            Some(Box::new(track))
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
    fn look(&mut self, song: bool) {
        if song {
            let title = self.session.TryGetMediaPropertiesAsync().and_then(|p| p.join()).and_then(|p| p.Title());
            if let Ok(title) = title {
                self.title = title.to_string_lossy();
            }
        }
        let playing = self.session.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|s| s == PLAYING);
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

fn control(s: &Session, command: Command) -> Result<()> {
    match command {
        Command::Toggle => s.TryTogglePlayPauseAsync()?.join()?,
        Command::Next => s.TrySkipNextAsync()?.join()?,
        Command::Previous => s.TrySkipPreviousAsync()?.join()?,
        Command::Seek(to) => s.TryChangePlaybackPositionAsync((to * 1e7) as i64)?.join()?,
        _ => true,
    };
    Ok(())
}

fn read(
    s: &Session,
    side: u32,
    fresh: bool,
    art: &mut Option<Arc<Art>>,
) -> Result<Track> {
    let song = s.TryGetMediaPropertiesAsync()?.join()?;
    let info = s.GetPlaybackInfo()?;
    let time = s.GetTimelineProperties()?;
    if fresh {
        *art = song.Thumbnail().and_then(|t| decode(&t, side)).ok().map(Into::into);
    }
    let playing = info.PlaybackStatus()? == PLAYING;
    let mut position = time.Position()?.duration as f64 / 1e7;
    if playing {
        // The report may be old; players only refresh it now and then.
        let now = unsafe { GetSystemTimeAsFileTime() };
        let now = ((now.dwHighDateTime as i64) << 32) | now.dwLowDateTime as i64;
        let age = (now - time.LastUpdatedTime()?.universal_time) as f64 / 1e7;
        if (0.0..36000.0).contains(&age) {
            position += age;
        }
    }
    Ok(Track {
        title: song.Title()?.to_string_lossy(),
        artist: song.Artist()?.to_string_lossy(),
        app: s.SourceAppUserModelId()?.to_string_lossy(),
        playing,
        seekable: info.Controls()?.IsPlaybackPositionEnabled().unwrap_or(false),
        length: (time.EndTime()?.duration - time.StartTime()?.duration) as f64 / 1e7,
        position,
        at: Instant::now(),
        public: false,
        art: art.clone(),
    })
}

/// Decodes at display size, cropped to a centred square.
pub fn decode(from: &IRandomAccessStreamReference, side: u32) -> Result<Art> {
    let stream = from.OpenReadAsync()?.join()?;
    unsafe {
        let stream: IStream = CreateStreamOverRandomAccessStream(&stream)?;
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let frame = wic
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?
            .GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let short = w.min(h).max(1);
        let fit = |v: u32| ((v as u64 * side as u64).div_ceil(short as u64) as u32).max(side);
        let (w, h) = (fit(w), fit(h));
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
        let bgra = wic.CreateFormatConverter()?;
        bgra.Initialize(
            &scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut pixels = vec![0; (side * side * 4) as usize];
        let area = WICRect {
            X: ((w - side) / 2) as i32,
            Y: ((h - side) / 2) as i32,
            Width: side as i32,
            Height: side as i32,
        };
        bgra.cast::<IWICBitmapSource>()?.CopyPixels(&area, side * 4, &mut pixels)?;
        let accent = accent(&pixels);
        Ok(Art { pixels, side, accent })
    }
}
