//! Glass on a Mac needs no picture of the screen: the window server blurs what
//! is behind the island itself. This only says that the screen is wanted.

use super::{post, Event, Pane};
use std::cell::Cell;
use windows::Win32::Foundation::RECT;

#[derive(Clone, PartialEq)]
pub struct Shot {
    pub pixels: Vec<u8>,
    /// No size, which stands for what is behind the window.
    pub size: (u32, u32),
    /// Points on screen it stands for.
    pub real: (u32, u32),
}

/// The island never sees itself here.
pub fn hides() -> bool {
    false
}

#[derive(Clone)]
pub struct Behind(std::rc::Rc<Cell<Option<(u32, u32)>>>, Pane);

impl Behind {
    pub fn start(pane: Pane) -> Self {
        Self(Default::default(), pane)
    }

    /// Area that glass is wanted for, or None to stop.
    pub fn watch(&self, area: Option<RECT>) {
        let size = area.map(|a| ((a.right - a.left).max(0) as u32, (a.bottom - a.top).max(0) as u32));
        if size != self.0.replace(size) {
            if let Some(real) = size {
                post(Event::Behind(self.1, Box::new(Shot { pixels: vec![], size: (0, 0), real })));
            }
        }
    }
}
