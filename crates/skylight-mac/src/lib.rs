//! The part of the Windows API that the island's views and app loop use,
//! provided by Core Animation, Core Graphics and AppKit. The Mac build of
//! `skylight` imports this crate under the name `windows`, so those files are
//! the same on both systems.
//!
//! Only what the island calls is here, and it behaves as the island expects.
//! This is not a general port of the Windows API.

#![cfg(target_os = "macos")]
// Macros here take each conversion as a closure.
#![allow(clippy::redundant_closure_call)]
#![allow(non_snake_case, non_camel_case_types, non_upper_case_globals, clippy::missing_safety_doc, clippy::too_many_arguments)]
// `Interface::cast` is bound by a trait that only this crate implements.
#![allow(private_bounds)]

pub mod board;
pub mod catching;
pub mod cf;
pub mod dragging;
mod comp;
/// Implemented by every compositor object.
pub use comp::Wrap;
mod d2d;
mod expr;
pub mod host;
mod layers;
mod types;
mod win32;

#[macro_export]
macro_rules! w {
    ($s:literal) => {{
        const S: &[u8] = $s.as_bytes();
        const WIDE: [u16; S.len() + 1] = $crate::core::utf16::<{ S.len() + 1 }>($s);
        $crate::core::PCWSTR(WIDE.as_ptr())
    }};
}

pub mod core {
    pub use crate::types::{utf16, Error, Interface, Param, ParamValue, Result, BOOL, HSTRING, PCWSTR};
    pub use crate::w;
}

pub mod Foundation {
    pub use crate::types::{IReference, TimeSpan};
    pub mod Numerics {
        pub use crate::types::{Matrix3x2, Vector2, Vector3};
    }
}

pub mod System {
    pub use crate::win32::DispatcherQueueController;
}

pub mod UI {
    pub use crate::types::Color;
    pub mod Composition {
        pub use crate::comp::api::*;
        pub mod Desktop {
            pub use crate::comp::api::DesktopWindowTarget;
        }
    }
}

pub mod Win32 {
    pub mod Foundation {
        pub use crate::win32::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    }
    pub mod Graphics {
        pub mod Direct2D {
            pub use crate::d2d::*;
            pub mod Common {
                pub use crate::d2d::common::*;
            }
        }
    }
    pub mod System {
        pub mod Registry {
            pub use crate::win32::registry::*;
        }
        pub mod WinRT {
            pub use crate::win32::winrt::*;
            pub mod Composition {
                pub use crate::comp::api::ICompositorDesktopInterop;
            }
        }
    }
    pub mod UI {
        pub mod WindowsAndMessaging {
            pub use crate::win32::messaging::*;
        }
        pub mod Input {
            pub mod KeyboardAndMouse {
                pub use crate::win32::input::*;
            }
        }
        pub mod Shell {
            pub use crate::win32::shell::*;
        }
    }
}
