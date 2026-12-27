//! The settings window on a Mac: glass without a title bar.

use crate::i18n::tr;
use crate::ui::Ui;
use skylight_mac::host;
use windows::core::{Interface, Result};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::WNDPROC;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::ContainerVisual;

/// What is called with messages for the window.
pub type Proc = WNDPROC;

pub struct Frame {
    window: HWND,
    _target: DesktopWindowTarget,
}

impl Frame {
    pub fn open(ui: &Ui, proc: Proc, size: (f32, f32), _: f32, root: &ContainerVisual) -> Result<Self> {
        let role = host::Role::Titled(tr("Skylight settings"), size.0 as f64, size.1 as f64);
        let window = host::create(role, proc);
        host::center(window);
        let target = unsafe { ui.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, false)? };
        target.SetRoot(root)?;
        host::show(window, true);
        host::focus(window);
        Ok(Self { window, _target: target })
    }

    /// Where it is on the screen.
    pub fn area(&self) -> Option<RECT> {
        host::frame(self.window)
    }

    pub fn front(&self) {
        host::show(self.window, true);
        host::focus(self.window);
    }

    /// Changes the title bar after a language switch.
    pub fn set_title(&self, title: &str) {
        host::set_title(self.window, title);
    }

    /// Whether Control, Option, Shift and Command are held.
    pub fn held(&self) -> [bool; 4] {
        [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN].map(|k| unsafe { GetKeyState(k.0 as i32) } < 0)
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        host::destroy(self.window);
    }
}
