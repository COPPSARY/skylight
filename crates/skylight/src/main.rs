#![windows_subsystem = "windows"]

// Stand in for the parts of Windows that the shared code draws with: in
// software on Linux, with Core Animation on a Mac.
#[cfg(target_os = "linux")]
extern crate skylight_compose as windows;
#[cfg(target_os = "macos")]
extern crate skylight_mac as windows;

mod app;
#[cfg_attr(windows, path = "windows/autostart.rs")]
#[cfg_attr(target_os = "macos", path = "mac/autostart.rs")]
#[cfg_attr(target_os = "linux", path = "linux/autostart.rs")]
mod autostart;
#[cfg_attr(windows, path = "windows/boot.rs")]
#[cfg_attr(target_os = "macos", path = "mac/boot.rs")]
#[cfg_attr(target_os = "linux", path = "linux/boot.rs")]
mod boot;
#[cfg_attr(windows, path = "windows/catch.rs")]
#[cfg_attr(target_os = "macos", path = "mac/catch.rs")]
#[cfg_attr(target_os = "linux", path = "linux/catch.rs")]
mod catch;
mod angel;
mod angel_word;
mod config;
mod connect;
mod custom;
#[cfg_attr(windows, path = "windows/drag.rs")]
#[cfg_attr(target_os = "macos", path = "mac/drag.rs")]
#[cfg_attr(target_os = "linux", path = "linux/drag.rs")]
mod drag;
mod guide;
mod i18n;
mod island;
#[cfg_attr(windows, path = "windows/keys.rs")]
#[cfg_attr(target_os = "macos", path = "mac/keys.rs")]
#[cfg_attr(target_os = "linux", path = "linux/keys.rs")]
mod keys;
#[cfg_attr(windows, path = "windows/launch.rs")]
#[cfg_attr(target_os = "macos", path = "mac/launch.rs")]
#[cfg_attr(target_os = "linux", path = "linux/launch.rs")]
mod launch;
mod render;
mod settings;
mod shape;
mod snow;
mod ribbon;
mod pets;
mod tree;
mod sources;
mod theme;
#[cfg_attr(windows, path = "windows/thrift.rs")]
#[cfg_attr(target_os = "macos", path = "mac/thrift.rs")]
#[cfg_attr(target_os = "linux", path = "linux/thrift.rs")]
mod thrift;
#[cfg(target_os = "linux")]
#[path = "linux/caelestia.rs"]
mod caelestia;
#[cfg(target_os = "linux")]
#[path = "linux/desk.rs"]
mod desk;
#[cfg(target_os = "linux")]
#[path = "linux/hyprland.rs"]
mod hyprland;
#[cfg(target_os = "linux")]
#[path = "linux/kde.rs"]
mod kde;
#[cfg(target_os = "linux")]
#[path = "linux/wayland.rs"]
mod wayland;
#[cfg(target_os = "linux")]
#[path = "linux/typing.rs"]
mod typing;
mod ui;
mod views;
#[cfg_attr(windows, path = "windows/window.rs")]
#[cfg_attr(target_os = "macos", path = "mac/window.rs")]
#[cfg_attr(target_os = "linux", path = "linux/window.rs")]
mod window;

#[cfg(windows)]
use skylight_lens as lens;

fn main() -> windows::core::Result<()> {
    boot::main()
}
