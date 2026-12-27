//! The settings window on Linux: glass without a title bar, which the desktop
//! manages like any other window.

use crate::i18n::tr;
use crate::ui::Ui;
use crate::window::{connection, failed, RECT, X};
use std::cell::Cell;
use std::sync::Arc;
use windows::core::Result;
use windows::Foundation::Numerics::Vector2;
use windows::UI::Composition::ContainerVisual;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;

/// The event loop knows the window by itself.
pub type Proc = ();

pub struct Frame {
    x: Arc<X>,
    pub window: Window,
    gc: Gcontext,
    pub size: (u16, u16),
    pub root: ContainerVisual,
    /// Ctrl, Alt, Shift and Win during the last key.
    pub mods: Cell<[bool; 4]>,
}

impl Frame {
    pub fn open(ui: &Ui, _: Proc, size: (f32, f32), _: f32, content: &ContainerVisual) -> Result<Self> {
        let x = connection()?;
        let px = |v: f32| (v * ui.scale).round();
        let (w, h) = (px(size.0), px(size.1));
        let screen = x.conn.setup().roots.iter().find(|s| s.root == x.root);
        let (sw, sh) = screen.map_or((w, h), |s| (f32::from(s.width_in_pixels), f32::from(s.height_in_pixels)));
        // Lower than the middle, so the island stays in view.
        let at = ((sw - w) / 2.0, ((sh - h) * 2.0 / 3.0).max(0.0));
        let events = EventMask::EXPOSURE | EventMask::POINTER_MOTION | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE
            | EventMask::LEAVE_WINDOW | EventMask::KEY_PRESS | EventMask::FOCUS_CHANGE | EventMask::STRUCTURE_NOTIFY;
        let window = x.managed(tr("Skylight settings"), (at.0 as i32, at.1 as i32, w as u16, h as u16), false, events)?;
        let gc = x.conn.generate_id().map_err(failed)?;
        x.conn.create_gc(gc, window, &CreateGCAux::new()).map_err(failed)?;
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(Vector2 { x: w, y: h })?;
        root.Children()?.InsertAtTop(content)?;
        let me = Self { x, window, gc, size: (w as u16, h as u16), root, mods: Cell::default() };
        me.front();
        Ok(me)
    }

    /// The desktop cannot say what is behind it without the window itself in it.
    pub fn area(&self) -> Option<RECT> {
        None
    }

    pub fn front(&self) {
        let _ = self.x.conn.map_window(self.window);
        let _ = self.x.conn.flush();
        crate::launch::show(self.window);
    }

    /// Changes the title bar after a language switch.
    pub fn set_title(&self, title: &str) {
        let _ = self.x.rename(self.window, title);
        let _ = self.x.conn.flush();
    }

    /// Whether Ctrl, Alt, Shift and Win are held.
    pub fn held(&self) -> [bool; 4] {
        self.mods.get()
    }

    /// Sends rows `from..to` of a picture of the window, as BGRA.
    pub fn present(&self, pixels: &[u8], width: u16, from: u16, to: u16) -> Result<()> {
        self.x.present((self.window, self.gc, 32), pixels, width, from, to)
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        let _ = self.x.conn.destroy_window(self.window);
        let _ = self.x.conn.flush();
    }
}
