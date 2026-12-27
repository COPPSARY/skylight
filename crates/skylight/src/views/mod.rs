//! One module per activity. Coordinates are DIPs on the shared canvas, where
//! the island hangs from the top and is centred horizontally.

pub mod ai;
pub mod call;
pub mod draft;
pub mod focus;
pub mod guide;
pub mod lyrics;
pub mod mascot;
pub mod memory;
pub mod launcher;
pub mod menu;
pub mod music;
pub mod notice;
pub mod parts;
pub mod run;
pub mod status;
pub mod tick;
pub mod touch;
pub mod voice;

use crate::ui::{Layer, Ui};
use crate::window::CANVAS;
use windows::core::Result;

/// A camera housing at the top of the screen, which the island hangs from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Camera {
    pub width: f32,
    pub height: f32,
}

/// Height of the resting pill.
pub const PILL: f32 = 36.67;
/// As wide as the bar gets, so opening it only makes it taller.
pub const EXPANDED_WIDTH: f32 = 460.0;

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
    Expanded,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pointer {
    Down,
    Move,
    Up,
}

pub trait Activity {
    fn size(&self, form: Form) -> (f32, f32);
    /// Moves content to its place for `form`.
    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()>;
    /// Lays the open view out in `column`, before it is measured or arranged.
    /// Only views that can be narrower or wider than a card do anything.
    fn set_column(&mut self, _: &Ui, _: Column) -> Result<()> {
        Ok(())
    }
    /// Content of the detached circle.
    fn bubble(&self) -> &Layer;
    /// Width of the detached circle, for one that stretches.
    fn ball(&self) -> f32 {
        PILL
    }
    /// Expanded view only, relative to its top-left. True if used.
    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool>;
    /// Moves content that is longer than the view. False when it cannot move.
    fn scroll(&mut self, _: &Ui, _: f32) -> Result<bool> {
        Ok(false)
    }
    /// Opens whatever this activity belongs to.
    fn open(&self);
}

/// Canvas x of the left edge of an island this wide.
pub fn left(width: f32) -> f32 {
    (CANVAS.0 - width) / 2.0
}
