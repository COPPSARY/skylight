//! One module per activity. Coordinates are DIPs on the shared canvas, where
//! the island hangs from the top and is centred horizontally.

pub mod ai;
pub mod calendar;
pub mod call;
#[cfg_attr(windows, path = "../windows/views/clock.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/views/clock.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/views/clock.rs")]
mod clock;
mod command;
pub mod clips;
pub mod closer;
pub mod connect;
pub mod controls;
pub mod device;
pub mod draft;
pub mod due;
pub mod edit;
pub mod extras;
pub mod focus;
pub mod keys;
pub mod guide;
pub mod held;
pub mod history;
pub mod lyrics;
pub mod mascot;
pub mod memory;
pub mod launcher;
pub mod menu;
pub mod music;
mod nature;
pub mod notice;
pub mod parts;
pub mod peek;
pub mod pet;
pub mod play;
pub mod plugin;
pub mod reminder;
pub mod roll;
pub mod run;
pub mod phone;
pub mod shelf;
pub mod status;
mod telling;
pub mod tick;
pub mod todo;
pub mod touch;
pub mod update;
pub mod visit;
pub mod voice;

use crate::ui::{Layer, Ui};
use crate::window::CANVAS;
use std::hash::{DefaultHasher, Hash, Hasher};
use windows::core::Result;

/// The time now, as the desktop writes it.
pub fn time() -> String {
    let now = crate::sources::ai::now();
    clock::moment(now, now)
}

/// The time then, with the day if that was another one.
pub fn moment(at: i64) -> String {
    clock::moment(at, crate::sources::ai::now())
}

/// Today, as the weekday and the day of the month.
pub fn date() -> String {
    clock::date(crate::sources::ai::now())
}

/// A camera housing at the top of the screen, which the island hangs from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Camera {
    pub width: f32,
    pub height: f32,
}

/// Height of the resting pill.
pub const PILL: f32 = 36.67;
/// Usual width of an open card. One opened from a longer bar is as wide as it.
pub const EXPANDED_WIDTH: f32 = 460.0;
/// Width of the open card with the lyrics beside the player, half for each.
pub const SONG_WIDTH: f32 = 700.0;

/// Where on the canvas an open view is laid out: usually one card in the
/// middle, or one side of a wide panel.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Column {
    pub from: f32,
    pub width: f32,
}

impl Column {
    pub fn card() -> Self {
        Self { from: left(EXPANDED_WIDTH), width: EXPANDED_WIDTH }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Form {
    Hidden,
    Compact,
    /// Part of the wide bar, starting at this canvas x.
    Bar(f32),
    /// The small pill spread round a camera, from one canvas x to another:
    /// what it has on the left at one end, the rest at the other.
    Wings(f32, f32),
    /// As high as the small pill, with a line about what a tool does.
    Step,
    Expanded,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pointer {
    Down,
    Move,
    Up,
}

/// Something that can be pressed. It lights up below the pointer, swells while it
/// is held, and counts when it is let go there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// Where it is on the open card.
    pub area: (f32, f32, f32, f32),
    /// How round it is at most.
    pub round: f32,
    /// Which thing it is. If another one is there once it is let go, nothing happens.
    pub key: u64,
    /// The view gets the pointer as it is, and decides itself what counts.
    pub own: bool,
}

impl Target {
    pub fn new(area: (f32, f32, f32, f32), what: impl Hash) -> Self {
        Self { area, round: f32::MAX, key: key(what), own: false }
    }

    /// Whether letting go at this place still means it.
    pub fn near(&self, x: f32, y: f32) -> bool {
        const FAR: f32 = 18.0;
        let (left, top, w, h) = self.area;
        (left - FAR..=left + w + FAR).contains(&x) && (top - FAR..=top + h + FAR).contains(&y)
    }
}

/// Tells one thing that can be pressed from all others.
pub fn key(what: impl Hash) -> u64 {
    let mut all = DefaultHasher::new();
    what.hash(&mut all);
    all.finish()
}

pub trait Activity {
    fn size(&self, form: Form) -> (f32, f32);
    /// Moves content to its place for `form`.
    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()>;
    /// Lays the open view out in `column`, before it is measured or arranged.
    /// Views with one size of their own ignore it.
    fn set_column(&mut self, _: &Ui, _: Column) -> Result<()> {
        Ok(())
    }
    /// Content of the detached circle.
    fn bubble(&self) -> &Layer;
    /// Width of the detached circle, for one that stretches.
    fn ball(&self) -> f32 {
        PILL
    }
    /// What answers a press on its buttons.
    fn bead(&self) -> Option<&touch::Bead> {
        None
    }
    /// What can be pressed at this place of the open view. The app does the rest,
    /// and only then passes the press on to `pointer`.
    fn target(&self, _: f32, _: f32) -> Option<Target> {
        None
    }
    /// Whether a list on it still glides.
    fn rolls(&self) -> bool {
        false
    }
    /// What answers a press on this one.
    fn bead_for(&self, _: &Target) -> Option<&touch::Bead> {
        self.bead()
    }
    /// Expanded view only, relative to its top-left. True if used.
    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool>;
    /// Moves content that is longer than the view. False when it cannot move.
    fn scroll(&mut self, _: &Ui, _: f32) -> Result<bool> {
        Ok(false)
    }
    /// Whether scrolling at this place, from the top left of the open view, is
    /// for what is in it. Elsewhere it pulls the island.
    fn scrolls_at(&self, _: f32, _: f32) -> bool {
        true
    }
    /// Draws everything again, after the words, the font or the ink changed.
    fn repaint(&mut self, ui: &Ui) -> Result<()>;
    /// Opens whatever this activity belongs to.
    fn open(&self);
}

/// Canvas x of the left edge of an island this wide.
pub fn left(width: f32) -> f32 {
    (CANVAS.0 - width) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_meant_as_long_as_the_pointer_stays_near() {
        let button = Target::new((100.0, 50.0, 40.0, 20.0), "copy");
        assert!([(100.0, 50.0), (120.0, 60.0), (83.0, 87.0), (157.0, 33.0)].iter().all(|p| button.near(p.0, p.1)));
        assert!([(81.0, 60.0), (159.0, 60.0), (120.0, 31.0), (120.0, 89.0)].iter().all(|p| !button.near(p.0, p.1)));
        // Another file in the same place is another thing.
        assert_ne!(Target::new(button.area, (1u64, "off")).key, Target::new(button.area, (2u64, "off")).key);
    }
}
