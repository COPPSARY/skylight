//! Two panels: a click-through one for pixels and an invisible one for input
//! that always matches the island, so nothing around it blocks the desktop.

use crate::views::Camera;
use std::io::Write;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use windows::core::Result;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{WM_APP, WM_USER, WNDPROC};
use skylight_mac::{cf, host};

/// Canvas in points. Large enough for the biggest view plus spring overshoot.
/// That is a bar split round a camera, with every AI tool on it, the user's own
/// things at both ends and the pet.
pub const CANVAS: (f32, f32) = (1420.0, 400.0);
/// Air above the island when it floats.
const TOP: f32 = 4.0;
/// Posted when a fullscreen app comes or goes.
pub const WM_SHELL: u32 = WM_USER + 1;

/// Sent by a second start of the program, which means the user looks for it.
pub const WM_AGAIN: u32 = WM_APP + 1;

/// Where the island that runs can be reached.
fn door() -> PathBuf {
    crate::boot::own().join("app.sock")
}

/// Asks the island that already runs to open its settings.
pub fn call_running() {
    if let Ok(mut running) = UnixStream::connect(door()) {
        let _ = running.write_all(b"again");
    }
}

/// Lets a second start of the program reach this one.
fn answer() {
    let path = door();
    let _ = std::fs::create_dir_all(crate::boot::own());
    // Only the one instance gets here, so what is there was left behind.
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(path) else { return };
    std::thread::spawn(move || {
        for _ in listener.incoming().flatten() {
            host::reopened();
        }
    });
}

/// Text on the clipboard.
pub fn clipboard(_: HWND) -> Option<String> {
    host::clipboard()
}

/// Puts text on the clipboard.
pub fn copy(_: HWND, text: &str) {
    host::copy(text)
}

/// Tallest an island may get: down to the Dock, with some air.
pub fn tallest(scale: f32) -> f32 {
    let screen = host::screen();
    let room = (screen.bottom - screen.top) as f32 / scale;
    (room - TOP - 24.0).max(CANVAS.1 - 40.0)
}

/// Lets a development build try the notches of other Macs, as
/// `SKYLIGHT_NOTCH=200x38`.
fn pretended() -> Option<(f64, f64)> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let set = std::env::var("SKYLIGHT_NOTCH").ok()?;
    let (width, height) = set.split_once('x')?;
    Some((width.parse().ok()?, height.parse().ok()?))
}

fn connected() -> Vec<crate::screen::Screen> {
    host::screens().into_iter().enumerate().map(|(n, (id, d))| crate::screen::Screen {
        id, x: d.x as i32, y: d.y as i32, width: d.width as i32, height: d.height as i32,
        scale: d.scale as f32, main: n == 0,
    }).collect()
}

/// Picks the screen before there are windows to move.
pub fn prepare(choice: &str) {
    let at = host::pointer();
    crate::screen::choose(&connected(), choice, Some((at.x, at.y)), true);
}

pub struct Windows {
    pub visual: HWND,
    pub input: HWND,
    pub scale: f32,
    /// Height of the canvas now. Grows only for a tall view.
    pub room: f32,
    /// Hangs from the edge of the screen.
    notch: bool,
    /// Sharpness everything was drawn for.
    drawn_for: f64,
}

impl Windows {
    pub fn create(proc: WNDPROC) -> Result<Self> {
        let visual = host::create(host::Role::Visual, None);
        let input = host::create(host::Role::Input, proc);
        host::on_reopen(WM_AGAIN);
        answer();
        host::use_screen(&crate::screen::on());
        // Sizes are in points, which already stand for sharp or plain screens.
        let drawn_for = host::screen().scale;
        let me = Self { visual, input, scale: 1.0, room: CANVAS.1, notch: false, drawn_for };
        me.join();
        me.place()?;
        me.show(true);
        Ok(me)
    }

    /// Joined to the edge in the notch style. Floating, it stays below the
    /// camera housing and the menu bar beside it.
    pub fn top(&self) -> f32 {
        if self.notch {
            return 0.0;
        }
        let screen = host::screen();
        let edge = if screen.notched { screen.top as f32 } else { 0.0 };
        edge + TOP
    }

    /// The camera housing to hang from: in the notch style, on a main screen
    /// that has one.
    pub fn camera(&self) -> Option<Camera> {
        if !self.notch {
            return None;
        }
        let screen = host::screen();
        let (width, height) = pretended().or(screen.notched.then_some(screen.camera))?;
        Some(Camera { width: width as f32, height: height as f32 })
    }

    /// Changes between floating and hanging from the edge.
    pub fn hang(&mut self, notch: bool) -> Result<()> {
        self.notch = notch;
        self.place()
    }

    /// Part of the canvas on the screen.
    pub fn on_screen(&self, left: f32, width: f32, height: f32) -> RECT {
        let (x, y) = (self.origin() + self.px(left), self.edge_y() + self.px(self.top()));
        RECT { left: x, top: y, right: x + self.px(width), bottom: y + self.px(height) }
    }

    /// True while an app window covers part of `area`.
    pub fn covered(&self, area: RECT) -> bool {
        windows_on_screen().iter().any(|w| w.layer == 0 && w.pid != std::process::id() && meets(&w.frame, &area))
    }

    /// Starts to watch for apps that fill the screen. There is no notice of
    /// that itself, so it looks after a change of desktop or app, which is when
    /// it happens, and now and then for what changes without one.
    pub fn join(&self) {
        static ONCE: std::sync::Once = std::sync::Once::new();
        let input = self.input.0 as usize;
        ONCE.call_once(|| {
            let (moved, moves) = std::sync::mpsc::channel();
            host::on_space_change(move || {
                let _ = moved.send(());
            });
            std::thread::spawn(move || {
                use std::sync::mpsc::RecvTimeoutError;
                use std::time::Duration;
                let (mut was, mut wait) = (false, Duration::from_secs(1));
                loop {
                    wait = match moves.recv_timeout(wait) {
                        Ok(()) => {
                            // Give the animation time, then look once more.
                            std::thread::sleep(Duration::from_millis(400));
                            while moves.try_recv().is_ok() {}
                            Duration::from_secs(1)
                        }
                        Err(RecvTimeoutError::Timeout) => Duration::from_secs(5),
                        // Nothing will tell of changes any more.
                        Err(RecvTimeoutError::Disconnected) => {
                            std::thread::sleep(Duration::from_secs(1));
                            Duration::from_secs(1)
                        }
                    };
                    let screen = skylight_mac::host::main_bounds();
                    let is = windows_on_screen().iter().any(|w| w.layer == 0 && fills(&w.frame, &screen));
                    if is != was {
                        was = is;
                        host::post(
                            HWND(input as _),
                            WM_SHELL,
                            windows::Win32::Foundation::WPARAM(2),
                            windows::Win32::Foundation::LPARAM(is as isize),
                        );
                    }
                }
            });
        });
    }

    /// Sharpness of the screen now, compared with what was drawn for.
    pub fn real_scale(&self) -> f32 {
        (host::screen().scale / self.drawn_for) as f32 * self.scale
    }

    pub fn screens(&self) -> Vec<crate::screen::Screen> {
        connected()
    }

    pub fn pointer_anywhere(&self) -> Option<(i32, i32)> {
        let at = host::pointer();
        Some((at.x, at.y))
    }

    /// Pointer height on the top edge of the island's screen.
    pub fn edge_y(&self) -> i32 {
        host::screen().y as i32
    }

    /// Puts the canvas at the top centre of its screen.
    pub fn place(&self) -> Result<()> {
        host::use_screen(&crate::screen::on());
        let (left, top) = (self.origin(), self.edge_y() + self.px(self.top()));
        let to = RECT { left, top, right: left + self.px(CANVAS.0), bottom: top + self.px(self.room) };
        host::set_frame(self.visual, to);
        Ok(())
    }

    /// Covers `width` x `height` starting at canvas x `left`.
    /// With `edge` also the air above it.
    pub fn fit_input(&self, left: f32, width: f32, height: f32, edge: bool) -> Result<()> {
        // A hidden island leaves a thin strip on the screen edge to find it by.
        // Behind a notch that strip is as tall as the camera housing.
        let screen = host::screen();
        let strip = if screen.notched { screen.top as i32 } else { 2 };
        let (top, height) = match (height > 0.0, edge) {
            (false, _) => (0, strip),
            (true, true) => (0, self.px(self.top() + height)),
            (true, false) => (self.px(self.top()), self.px(height)),
        };
        let x = self.origin() + self.px(left);
        let top = self.edge_y() + top;
        host::set_frame(self.input, RECT { left: x, top, right: x + self.px(width), bottom: top + height });
        Ok(())
    }

    /// Leaves the island out of screenshots and screen sharing, as far as macOS
    /// still honours that.
    pub fn private(&self, on: bool) {
        host::private(self.visual, on);
    }

    pub fn show(&self, show: bool) {
        for w in [self.visual, self.input] {
            host::show(w, show);
        }
    }

    /// Lets every click through to what is below, or takes them again.
    pub fn listen(&self, on: bool) {
        if host::visible(self.input) != on {
            host::show(self.input, on);
        }
    }

    /// True while the user works in a window of this app.
    pub fn in_front(&self) -> bool {
        host::in_front()
    }

    fn origin(&self) -> i32 {
        let screen = host::screen();
        screen.x as i32 + (screen.width as i32 - self.px(CANVAS.0)) / 2
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }
}

/// A window of any app, as the window server tells of it.
pub struct Seen {
    pub pid: u32,
    pub layer: i32,
    pub frame: RECT,
}

/// Windows that can be seen now, front first.
pub fn windows_on_screen() -> Vec<Seen> {
    let mut all = vec![];
    unsafe {
        // On screen only, and not the desktop.
        let Some(list) = cf::Owned::new(cf::CGWindowListCopyWindowInfo(1 | 16, 0)) else { return all };
        for i in 0..cf::CFArrayGetCount(list.0) {
            let entry = cf::CFArrayGetValueAtIndex(list.0, i);
            let number = |key| {
                let value = cf::CFDictionaryGetValue(entry, key);
                let mut out = 0f64;
                let read = !value.is_null() && cf::CFNumberGetValue(value, cf::NUMBER_F64, (&raw mut out).cast()) != 0;
                read.then_some(out)
            };
            let bounds = cf::CFDictionaryGetValue(entry, cf::kCGWindowBounds);
            let mut r = cf::CGRect::default();
            if bounds.is_null() || !cf::CGRectMakeWithDictionaryRepresentation(bounds, &mut r) {
                continue;
            }
            // Some apps keep clear windows around.
            if number(cf::kCGWindowAlpha).is_some_and(|a| a < 0.05) {
                continue;
            }
            all.push(Seen {
                pid: number(cf::kCGWindowOwnerPID).unwrap_or(0.0) as u32,
                layer: number(cf::kCGWindowLayer).unwrap_or(0.0) as i32,
                frame: RECT {
                    left: r.origin.x as i32,
                    top: r.origin.y as i32,
                    right: (r.origin.x + r.size.width) as i32,
                    bottom: (r.origin.y + r.size.height) as i32,
                },
            });
        }
    }
    all
}

fn meets(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// A fullscreen window covers the whole screen, up to the edge above it.
fn fills(window: &RECT, screen: &RECT) -> bool {
    window.left <= screen.left && window.right >= screen.right && window.bottom >= screen.bottom
        // On a Mac with a notch it may stop below the camera.
        && window.top <= screen.top + 40
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn windows_that_only_touch_are_not_in_the_way() {
        let island = r(700, 8, 1200, 45);
        assert!(meets(&r(0, 0, 1920, 1040), &island));
        assert!(meets(&r(1100, 40, 1300, 300), &island));
        assert!(!meets(&r(0, 45, 1920, 1040), &island));
        assert!(!meets(&r(1200, 0, 1920, 1040), &island));
    }

    #[test]
    fn only_a_window_over_everything_counts_as_fullscreen() {
        let screen = r(0, 0, 1728, 1117);
        assert!(fills(&r(0, 0, 1728, 1117), &screen));
        assert!(fills(&r(0, 38, 1728, 1117), &screen));
        // A zoomed window stops at the menu bar and the Dock.
        assert!(!fills(&r(0, 38, 1728, 1040), &screen));
        assert!(!fills(&r(0, 60, 1728, 1117), &screen));
    }
}
