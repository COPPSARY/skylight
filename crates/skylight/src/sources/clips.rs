//! What the user copies. Nothing is looked at before that is switched on, and
//! nothing here is written to a file or sent anywhere.

use super::{picture, post, Event};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::Arc;

#[cfg_attr(windows, path = "../windows/sources/clips.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/clips.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/clips.rs")]
pub mod os;
/// `put` places something on the clipboard. `LOOKS` is how often `look` has to
/// be called, on a system that does not say when something was copied.
pub use os::{look, put, LOOKS};

/// Longest text that is kept, in bytes.
const TEXT: usize = 1024 * 1024;
/// Largest picture that is kept, as a PNG.
const PNG: usize = 12 * 1024 * 1024;
/// Most dots of a picture, which can be large in memory and small as a PNG.
const DOTS: u64 = 50_000_000;

/// Something that can be copied, or dragged into another app.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Text(Arc<str>),
    /// As a PNG.
    Picture(Arc<[u8]>),
}

impl What {
    pub fn bytes(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Picture(png) => png.len(),
        }
    }

    /// The address, if that is all there is.
    pub fn link(&self) -> Option<&str> {
        let Self::Text(text) = self else { return None };
        let text = text.trim();
        let rest = text.strip_prefix("https://").or(text.strip_prefix("http://"))?;
        let whole = !rest.is_empty() && text.len() <= 4000 && !text.contains(|c: char| c.is_whitespace() || c.is_control());
        whole.then_some(text)
    }
}

/// Something that was copied, with what is needed to show it.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub what: What,
    /// How large a picture is.
    pub size: (u32, u32),
    /// A small square of it, and the side of that.
    pub thumb: Option<(Vec<u8>, u32)>,
}

impl Clip {
    /// None for what is empty or too large to keep. Reading a picture takes a
    /// moment, and a thread that `picture::prepare` was called on.
    pub fn new(what: What) -> Option<Self> {
        let mut clip = Self { what, size: (0, 0), thumb: None };
        match &clip.what {
            What::Text(text) => (text.len() <= TEXT && !text.trim().is_empty()).then_some(clip),
            What::Picture(png) => {
                clip.size = picture::png(png).filter(|_| png.len() <= PNG)?;
                let dots = u64::from(clip.size.0) * u64::from(clip.size.1);
                clip.thumb = Some(picture::thumb(png).filter(|_| (1..=DOTS).contains(&dots))?);
                Some(clip)
            }
        }
    }

    pub fn bytes(&self) -> usize {
        self.what.bytes() + self.thumb.as_ref().map_or(0, |t| t.0.len())
    }
}

/// Counts how often this was switched on or off, so that whoever still listens
/// for an earlier time knows to stop.
static TURN: AtomicU32 = AtomicU32::new(0);

/// Whether what began with this turn is still wanted.
fn wanted(turn: u32) -> bool {
    TURN.load(SeqCst) == turn
}

/// Posts whatever is copied from now on. What was copied before is left alone.
pub fn watch() {
    os::watch(TURN.fetch_add(1, SeqCst) + 1);
}

pub fn unwatch() {
    TURN.fetch_add(1, SeqCst);
    os::unwatch();
}

/// Posts what was copied, unless that was switched off by now.
fn tell(turn: u32, what: What) {
    if let Some(clip) = Clip::new(what).filter(|_| wanted(turn)) {
        post(Event::Clip(Box::new(clip)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> What {
        What::Text(text.into())
    }

    #[test]
    fn only_a_whole_address_is_a_link() {
        assert_eq!(text(" https://example.com/a?b=c\n").link(), Some("https://example.com/a?b=c"));
        for other in ["https://", "see https://example.com", "https://a.com https://b.com", "example.com", "file:///etc/passwd", ""] {
            assert_eq!(text(other).link(), None, "{other}");
        }
        assert_eq!(What::Picture(Arc::from([])).link(), None);
    }

    #[test]
    fn what_is_empty_or_too_large_is_not_kept() {
        assert!(Clip::new(text(" \r\n")).is_none());
        assert!(Clip::new(text(&"x".repeat(TEXT + 1))).is_none());
        // Kept just as it was copied.
        assert_eq!(Clip::new(text("  a\r\n")).unwrap().what, text("  a\r\n"));
    }

    #[test]
    fn a_picture_comes_with_a_small_one() {
        picture::prepare();
        let png = include_bytes!("../../../../examples/plugins/hello/logo.png");
        let clip = Clip::new(What::Picture(Arc::from(&png[..]))).unwrap();
        let (pixels, side) = clip.thumb.as_ref().unwrap();
        assert!(clip.size.0 > 0 && *side > 0 && *side <= 64 && pixels.len() == (side * side * 4) as usize);
        assert!(clip.bytes() > png.len());
        assert!(Clip::new(What::Picture(Arc::from(&b"not a picture"[..]))).is_none());
        // Only its start is there.
        assert!(Clip::new(What::Picture(Arc::from(&png[..40]))).is_none());
    }
}
