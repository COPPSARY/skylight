//! What plays, from any app that tells Windows about it. How it is read comes from
//! Skylight, see NOTICE.

use serde_json::{json, Value};
use std::sync::mpsc::{channel, sync_channel, Sender, SyncSender};
use std::time::Duration;
use windows::core::Result;
use windows::Media::Control::*;
use windows::Storage::Streams::IRandomAccessStreamReference;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;

type Manager = GlobalSystemMediaTransportControlsSessionManager;
type Session = GlobalSystemMediaTransportControlsSession;

/// How long a player may take. One that hangs must not hold up all the rest.
const PATIENCE: Duration = Duration::from_millis(1500);

enum Wish {
    Now(String, u32, Sender<Value>),
    Control(String),
}

/// Asks on a thread of its own: Windows answers there by itself, while a thread with
/// a window would have to be free to hear it.
#[derive(Default)]
pub struct Media {
    to: Option<SyncSender<Wish>>,
}

impl Media {
    fn wish(&mut self, wish: Wish) -> bool {
        let to = self.to.get_or_insert_with(|| {
            let (to, wishes) = sync_channel(4);
            std::thread::spawn(move || {
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let mut players = Players::default();
                for wish in wishes {
                    match wish {
                        Wish::Now(have, side, back) => { let _ = back.send(players.now(&have, side)); }
                        Wish::Control(what) => players.control(&what),
                    }
                }
            });
            to
        });
        // Full means that a player hangs, and more of them would not help.
        to.try_send(wish).is_ok()
    }

    /// `have` is the song that the asker has the picture of already. An answer that
    /// says nothing about a song means that nobody knows, and not that there is none.
    pub fn now(&mut self, have: &str, side: u32) -> Value {
        let (back, answer) = channel();
        let asked = self.wish(Wish::Now(have.into(), side, back));
        asked.then(|| answer.recv_timeout(PATIENCE).ok()).flatten().unwrap_or_else(|| json!({ "late": true }))
    }

    pub fn control(&mut self, what: &str) {
        self.wish(Wish::Control(what.into()));
    }
}

#[derive(Default)]
struct Players {
    all: Option<Manager>,
    /// The app that was told about last.
    last: String,
}

fn plays(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
}

impl Players {
    /// The one that plays, or the one that was there before: pausing must not swap it
    /// for another. Otherwise what Windows itself would show.
    fn session(&mut self) -> Result<Session> {
        if self.all.is_none() {
            self.all = Some(Manager::RequestAsync()?.join()?);
        }
        let all = self.all.as_ref().ok_or_else(windows::core::Error::empty)?;
        let first = all.GetCurrentSession();
        let same = all.GetSessions()?.into_iter().find(|s| s.SourceAppUserModelId().is_ok_and(|id| id.to_string_lossy() == self.last));
        let mut either = same.iter().chain(first.as_ref().ok());
        if let Some(s) = either.find(|s| plays(s)) {
            return Ok(s.clone());
        }
        all.GetSessions()?.into_iter().find(plays).or(same).map_or(first, Ok)
    }

    fn now(&mut self, have: &str, side: u32) -> Value {
        self.read(have, side).unwrap_or_else(|_| json!({ "song": { "none": true } }))
    }

    fn read(&mut self, have: &str, side: u32) -> Result<Value> {
        let s = self.session()?;
        let song = s.TryGetMediaPropertiesAsync()?.join()?;
        let title = song.Title()?.to_string_lossy();
        if title.trim().is_empty() {
            return Err(windows::core::Error::empty());
        }
        let artist = song.Artist()?.to_string_lossy();
        let app = s.SourceAppUserModelId()?.to_string_lossy();
        self.last.clone_from(&app);
        let id = format!("{app}|{title}|{artist}");
        let mut v = json!({ "song": { "title": title, "artist": artist, "app": app, "playing": plays(&s), "id": id } });
        if id != have {
            // A player may say what it plays a moment before it has the picture.
            let cover = song.Thumbnail().and_then(|t| decode(&t, side));
            v["song"]["cover"] = cover.map_or(Value::Null, |p| json!(crate::helper::hex(&p)));
            v["song"]["side"] = json!(side);
        }
        Ok(v)
    }

    fn control(&mut self, what: &str) {
        let Ok(s) = self.session() else { return };
        let _ = match what {
            "toggle" => s.TryTogglePlayPauseAsync().and_then(|a| a.join()),
            "next" => s.TrySkipNextAsync().and_then(|a| a.join()),
            _ => s.TrySkipPreviousAsync().and_then(|a| a.join()),
        };
    }
}

/// Decodes at display size, cropped to a centred square.
fn decode(from: &IRandomAccessStreamReference, side: u32) -> Result<Vec<u8>> {
    let stream = from.OpenReadAsync()?.join()?;
    picture(&unsafe { CreateStreamOverRandomAccessStream(&stream) }?, side)
}

/// The same for any picture.
pub fn picture(stream: &IStream, side: u32) -> Result<Vec<u8>> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let frame = wic.CreateDecoderFromStream(stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let short = w.min(h).max(1);
        let fit = |v: u32| ((v as u64 * side as u64).div_ceil(short as u64) as u32).max(side);
        let (w, h) = (fit(w), fit(h));
        let small = wic.CreateBitmapScaler()?;
        small.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
        let bgra = wic.CreateFormatConverter()?;
        bgra.Initialize(&small, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut pixels = vec![0; (side * side * 4) as usize];
        let area = WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 };
        bgra.CopyPixels(&area, side * 4, &mut pixels)?;
        Ok(pixels)
    }
}
