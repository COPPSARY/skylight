//! Icons on a 24 x 24 grid, filled and edged with a round pen so
//! corners stay soft at any size.

#[cfg_attr(windows, path = "../windows/render/icons.rs")]
#[cfg_attr(target_os = "macos", path = "../windows/render/icons.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/render/icons.rs")]
mod pen;
pub use pen::draw;

/// The icon the Ribbon theme shows instead, if it has one of its own.
pub fn themed(usual: &Icon) -> &Icon {
    let is = |other: &Icon| (usual.fill, usual.line) == (other.fill, other.line);
    match () {
        _ if !crate::theme::cute() => usual,
        _ if is(&GEAR) => &BOW,
        _ if is(&BELL) => &CAT,
        _ if is(&NOTE) || is(&STAR) => &HEART,
        _ if is(&STAR_LINE) => &HEART_LINE,
        _ => usual,
    }
}

pub struct Icon {
    /// Absolute `M`, `L`, `C` and `Z` commands.
    pub(super) fill: &'static str,
    /// Open strokes, same commands.
    pub(super) line: &'static str,
    /// Edge pen for `fill`, stroke pen for `line`.
    pub(super) pen: (f32, f32),
}

/// The app's own mark: two window panes with a line of light between them.
pub const LOGO: Icon = Icon {
    fill: "M21.5 2.5 L21.5 6.375 C21.5 8.86 19.485 10.875 17 10.875 L2.5 10.875 C2.5 6.249 6.529 2.5 11.5 2.5 Z \
           M2.5 21.5 L2.5 17.625 C2.5 15.14 4.515 13.125 7 13.125 L21.5 13.125 C21.5 17.751 17.471 21.5 12.5 21.5 Z",
    line: "", pen: (0.0, 0.0),
};
/// An arrow that turns back.
pub const UNDO: Icon = Icon {
    fill: "", line: "M9 5.5 L4 10.5 L9 15.5 M4 10.5 L14.5 10.5 C18 10.5 20 12.7 20 15.5 C20 17 19.5 18 18.8 19",
    pen: (0.0, 1.9),
};
pub const PLAY: Icon = Icon { fill: "M7.5 5 L19 12 L7.5 19 Z", line: "", pen: (2.6, 0.0) };
pub const PAUSE: Icon = Icon {
    fill: "M7.2 5.2 L8.8 5.2 L8.8 18.8 L7.2 18.8 Z M15.2 5.2 L16.8 5.2 L16.8 18.8 L15.2 18.8 Z",
    line: "", pen: (2.4, 0.0),
};
pub const NEXT: Icon = Icon {
    fill: "M3.4 7 L11.2 12 L3.4 17 Z M12.8 7 L20.6 12 L12.8 17 Z", line: "", pen: (2.0, 0.0),
};
pub const SPEAKER: Icon = Icon {
    fill: "M3.5 9.8 L6.5 9.8 L10.8 6 L10.8 18 L6.5 14.2 L3.5 14.2 Z",
    line: "M14.4 9 C16 10.7 16 13.3 14.4 15 M17.2 6.6 C20.3 9.6 20.3 14.4 17.2 17.4",
    pen: (1.6, 1.8),
};
pub const SPEAKER_OFF: Icon = Icon {
    fill: "M3.5 9.8 L6.5 9.8 L10.8 6 L10.8 18 L6.5 14.2 L3.5 14.2 Z", line: "M15 9.4 L20.2 14.6 M20.2 9.4 L15 14.6", pen: (1.6, 1.8),
};
pub const HEADPHONES: Icon = Icon {
    fill: "M5 14 L7 14 L7 18.6 L5 18.6 Z M17 14 L19 14 L19 18.6 L17 18.6 Z",
    line: "M4.4 15 C3.4 1.8 20.6 1.8 19.6 15", pen: (2.2, 1.9),
};
pub const HEADPHONES_OFF: Icon = Icon {
    fill: "M5 14 L7 14 L7 18.6 L5 18.6 Z M17 14 L19 14 L19 18.6 L17 18.6 Z",
    line: "M4.4 15 C3.4 1.8 20.6 1.8 19.6 15 M4 3.5 L20 20.5", pen: (2.2, 1.9),
};
pub const BELL: Icon = Icon {
    fill: "M6.4 16 C7.8 14 7.4 12.4 7.6 10.2 C7.9 4.6 16.1 4.6 16.4 10.2 C16.6 12.4 16.2 14 17.6 16 Z",
    line: "M10.6 19.6 C11.4 20.4 12.6 20.4 13.4 19.6", pen: (1.6, 1.8),
};
pub const CHECK: Icon = Icon { fill: "", line: "M5.5 12.8 L10 17.2 L18.5 7.2", pen: (0.0, 2.6) };
pub const ALERT: Icon = Icon {
    fill: "M12 18.7 L12.01 18.7 L12 18.71 Z", line: "M12 5.2 L12 13", pen: (3.9, 3.5),
};
pub const NOTE: Icon = Icon {
    fill: "M9.4 17.4 C9.4 20 4.8 20.4 4.8 17.8 C4.8 15.6 9.4 15 9.4 17.4 Z \
           M18.6 15.4 C18.6 18 14 18.4 14 15.8 C14 13.6 18.6 13 18.6 15.4 Z",
    line: "M9.4 17.4 L9.4 6.4 L18.6 4.4 L18.6 15.4", pen: (0.8, 1.8),
};
/// Settings.
pub const GEAR: Icon = Icon {
    fill: "", pen: (0.0, 3.0),
    line: "M17.3 12 C17.3 14.93 14.93 17.3 12 17.3 C9.07 17.3 6.7 14.93 6.7 12 C6.7 9.07 9.07 6.7 12 6.7 C14.93 6.7 17.3 9.07 17.3 12 Z \
           M18 12 L19.7 12 M16.24 16.24 L17.44 17.44 M12 18 L12 19.7 M7.76 16.24 L6.56 17.44 M6 12 L4.3 12 M7.76 7.76 L6.56 6.56 M12 6 L12 4.3 M16.24 7.76 L17.44 6.56",
};
/// Three sliders, for the sound list.
pub const MIXER: Icon = Icon {
    fill: "M8.2 5.2 L8.2 7.8 L9 7.8 L9 5.2 Z M15 10.7 L15 13.3 L15.8 13.3 L15.8 10.7 Z M10.2 16.2 L10.2 18.8 L11 18.8 L11 16.2 Z",
    line: "M4 6.5 L20 6.5 M4 12 L20 12 M4 17.5 L20 17.5", pen: (2.6, 1.7),
};
/// A Christmas tree in three layers, from the lowest, and what is on it.
pub const TREE_LOW: Icon = Icon {
    fill: "M12 9 L20.2 19.8 C18.6 21.6 16.8 19.9 15.2 21 C13.6 22 10.4 22 8.8 21 C7.2 19.9 5.4 21.6 3.8 19.8 Z", line: "", pen: (0.8, 0.0),
};
pub const TREE_MIDDLE: Icon = Icon {
    fill: "M12 5.4 L17.9 14.4 C16.6 16 15.2 14.6 14 15.5 C13 16.2 11 16.2 10 15.5 C8.8 14.6 7.4 16 6.1 14.4 Z", line: "", pen: (0.8, 0.0),
};
pub const TREE_TOP: Icon = Icon {
    fill: "M12 2.4 L15.9 9.2 C14.8 10.6 13.9 9.5 13 10.1 C12.4 10.5 11.6 10.5 11 10.1 C10.1 9.5 9.2 10.6 8.1 9.2 Z", line: "", pen: (0.8, 0.0),
};
pub const TREE_GARLAND: Icon = Icon {
    fill: "", pen: (0.0, 0.36),
    line: "M10.2 6.6 C11.4 8 13.2 7.9 14.6 7.2 M8.3 11.4 C10.6 13.6 14 13.2 16.4 12.3 M6.1 17 C9.4 19.2 14.6 18.4 18.4 17.4",
};
pub const TREE_SNOW: Icon = Icon {
    fill: "", pen: (0.0, 1.1),
    line: "M12 2.6 L13.6 5.4 M12 2.6 L10.4 5.4 M8.1 9.2 C9.2 10.6 10.1 9.5 11 10.1 M13 10.1 C13.9 9.5 14.8 10.6 15.9 9.2 \
           M6.1 14.4 C7.4 16 8.8 14.6 10 15.5 M14 15.5 C15.2 14.6 16.6 16 17.9 14.4 \
           M3.8 19.8 C5.4 21.6 7.2 19.9 8.8 21 M15.2 21 C16.8 19.9 18.6 21.6 20.2 19.8",
};
/// The two loops of a bow, and the line round them.
const BOW_SHAPE: &str = "M12 10.6 C9.6 6.6 4.4 3.6 2.4 6.6 C0.8 9.4 0.8 15 2.6 17.4 C4.8 20 9.6 16.8 12 13.4 \
    C14.4 16.8 19.2 20 21.4 17.4 C23.2 15 23.2 9.4 21.6 6.6 C19.6 3.6 14.4 6.6 12 10.6 Z";
pub const BOW: Icon = Icon { fill: BOW_SHAPE, line: "", pen: (0.6, 0.0) };
pub const BOW_LINE: Icon = Icon { fill: "", line: BOW_SHAPE, pen: (0.0, 1.3) };
/// Shapes for the Ribbon theme's pattern.
pub const HEART: Icon = Icon {
    fill: "M12 20 C5 15.2 3 12 3 8.8 C3 6 5.2 4.2 7.6 4.2 C9.6 4.2 11.2 5.4 12 7 C12.8 5.4 14.4 4.2 16.4 4.2 \
           C18.8 4.2 21 6 21 8.8 C21 12 19 15.2 12 20 Z",
    line: "", pen: (0.0, 0.0),
};
pub const HEART_LINE: Icon = Icon { fill: "", line: HEART.fill, pen: (0.0, 1.6) };
/// A cat's face: eyes shut, a little mouth and whiskers.
pub const CAT: Icon = Icon {
    fill: "", pen: (0.0, 1.1),
    line: "M5.5 9.5 L5.8 3.5 L9.6 6.4 C11.2 6 12.8 6 14.4 6.4 L18.2 3.5 L18.5 9.5 C20 15 16.5 19 12 19 C7.5 19 4 15 5.5 9.5 Z \
           M7.8 11.5 C8.5 12.5 9.7 12.5 10.4 11.5 M13.6 11.5 C14.3 12.5 15.5 12.5 16.2 11.5 \
           M10.4 14.6 C10.8 15.5 11.7 15.5 12 14.6 C12.3 15.5 13.2 15.5 13.6 14.6 \
           M6 13.2 L1.2 12.4 M6.2 15.2 L1.6 16.4 M18 13.2 L22.8 12.4 M17.8 15.2 L22.4 16.4",
};
pub const PAW: Icon = Icon {
    fill: "M12 11.5 C15 11.5 18 15.5 17 18.2 C16 20.8 13.8 19 12 19 C10.2 19 8 20.8 7 18.2 C6 15.5 9 11.5 12 11.5 Z",
    line: "M5.4 11.2 L5.8 12 M9 6.4 L9.3 7.6 M15 6.4 L14.7 7.6 M18.6 11.2 L18.2 12", pen: (0.8, 3.6),
};
/// Snowy hills in the lower part of a theme's sample, behind and in front.
pub const HILL_BACK: Icon = Icon {
    fill: "M0.3 14.6 C3.5 12.4 6.5 13 9.5 14.8 C13.5 13 19 11.8 23.7 14 L23.7 17.9 C23.7 19.2 22.7 20.1 21.5 20.1 L2.5 20.1 C1.3 20.1 0.3 19.2 0.3 17.9 Z",
    line: "", pen: (0.0, 0.0),
};
pub const HILL: Icon = Icon {
    fill: "M0.3 17.2 C4 15.8 8 17 12 17.9 C16 17.6 20 15.8 23.7 16.8 L23.7 17.9 C23.7 19.2 22.7 20.1 21.5 20.1 L2.5 20.1 C1.3 20.1 0.3 19.2 0.3 17.9 Z",
    line: "", pen: (0.0, 0.0),
};
const STAR_SHAPE: &str = "M12 4.4 L14.3 9.3 L19.6 10 L15.7 13.7 L16.7 19 L12 16.4 L7.3 19 L8.3 13.7 L4.4 10 L9.7 9.3 Z";
pub const STAR: Icon = Icon { fill: STAR_SHAPE, line: "", pen: (1.6, 0.0) };
pub const STAR_LINE: Icon = Icon { fill: "", line: STAR_SHAPE, pen: (0.0, 1.6) };
pub const BACK: Icon = Icon { fill: "", line: "M14.6 5.6 L8.2 12 L14.6 18.4", pen: (0.0, 2.4) };
pub const DOWN: Icon = Icon { fill: "", line: "M5.6 9.4 L12 15.8 L18.4 9.4", pen: (0.0, 2.4) };
pub const MORE: Icon = Icon { fill: "", line: "M9.4 5.6 L15.8 12 L9.4 18.4", pen: (0.0, 2.2) };
pub const GO: Icon = Icon {
    fill: "", line: "M7 17 L17 7 M9 7 L17 7 L17 15", pen: (0.0, 2.2),
};
/// Speech bubble with quotation marks, for lyrics.
pub const QUOTE: Icon = Icon {
    fill: "M7.9 8.4 L10.6 8.4 L10.6 10.9 C10.6 12.3 9.8 13.2 8.5 13.5 L8.5 12.4 C9.1 12.1 9.3 11.7 9.3 11.1 L7.9 11.1 Z \
           M13.4 8.4 L16.1 8.4 L16.1 10.9 C16.1 12.3 15.3 13.2 14 13.5 L14 12.4 C14.6 12.1 14.8 11.7 14.8 11.1 L13.4 11.1 Z",
    line: "M7 4 L17 4 C19.3 4 20.8 5.5 20.8 7.8 L20.8 13.6 C20.8 15.9 19.3 17.4 17 17.4 L12.4 17.4 L8.4 20.8 \
           L8.4 17.4 L7 17.4 C4.7 17.4 3.2 15.9 3.2 13.6 L3.2 7.8 C3.2 5.5 4.7 4 7 4 Z",
    pen: (0.5, 1.8),
};
pub const MIC: Icon = Icon { fill: MIC_BODY, line: MIC_STAND, pen: (0.6, 1.9) };
pub const MIC_OFF: Icon = Icon {
    fill: MIC_BODY,
    line: "M6 11.5 C6 15 8.7 17.5 12 17.5 C15.3 17.5 18 15 18 11.5 M12 17.5 L12 20.5 M4.5 4 L19.5 20",
    pen: (0.6, 1.9),
};
const MIC_BODY: &str = "M12 3.5 C10.3 3.5 9 4.8 9 6.5 L9 11.5 C9 13.2 10.3 14.5 12 14.5 \
    C13.7 14.5 15 13.2 15 11.5 L15 6.5 C15 4.8 13.7 3.5 12 3.5 Z";
const MIC_STAND: &str = "M6 11.5 C6 15 8.7 17.5 12 17.5 C15.3 17.5 18 15 18 11.5 M12 17.5 L12 20.5";
pub const BOLT: Icon = Icon { fill: "M13.4 3.4 L6 13.4 L11.2 13.4 L10.6 20.6 L18 10.6 L12.8 10.6 Z", line: "", pen: (1.4, 0.0) };
pub const LEAF: Icon = Icon {
    fill: "M19.4 4.6 C10 4.6 5 8.4 5 13.4 C5 16.6 7.4 18.6 10.4 18.6 C16.4 18.6 19.4 13 19.4 4.6 Z",
    line: "M4.4 20.4 C6 16.6 9 13 13.4 10.6", pen: (0.8, 1.6),
};
pub const SCREEN: Icon = Icon {
    fill: "", pen: (0.0, 1.9),
    line: "M5.4 4.6 L18.6 4.6 C20.2 4.6 21 5.4 21 7 L21 13.6 C21 15.2 20.2 16 18.6 16 L5.4 16 C3.8 16 3 15.2 3 13.6 L3 7 C3 5.4 3.8 4.6 5.4 4.6 Z M8.4 19.6 L15.6 19.6 M12 16 L12 19.6",
};
pub const BATTERY: Icon = Icon {
    fill: "M6.6 10.4 L13 10.4 L13 13.6 L6.6 13.6 Z", pen: (1.6, 1.8),
    line: "M5.6 6.8 L16.2 6.8 C17.8 6.8 18.8 7.8 18.8 9.4 L18.8 14.6 C18.8 16.2 17.8 17.2 16.2 17.2 L5.6 17.2 C4 17.2 3 16.2 3 14.6 L3 9.4 C3 7.8 4 6.8 5.6 6.8 Z M21.4 10.6 L21.4 13.4",
};
pub const PLUG: Icon = Icon {
    fill: "M7.4 9.6 L16.6 9.6 L16.6 11.4 C16.6 14.2 14.8 16 12 16 C9.2 16 7.4 14.2 7.4 11.4 Z",
    line: "M9.4 4 L9.4 9 M14.6 4 L14.6 9 M12 16 L12 20.6", pen: (1.4, 2.0),
};
pub const MOON: Icon = Icon {
    fill: "M10 4.4 C8.4 9.6 12.6 15.8 19.2 15 C17.6 18.2 14.8 19.8 11.8 19.6 C7.6 19.4 4.4 16 4.4 11.8 C4.4 8.4 6.6 5.4 10 4.4 Z", line: "", pen: (1.4, 0.0),
};
/// Two sides that weigh the same.
pub const BALANCE: Icon = Icon {
    fill: "M2.8 13.6 L9 13.6 C8.6 15.4 7.4 16.2 5.9 16.2 C4.4 16.2 3.2 15.4 2.8 13.6 Z M15 13.6 L21.2 13.6 C20.8 15.4 19.6 16.2 18.1 16.2 C16.6 16.2 15.4 15.4 15 13.6 Z",
    line: "M12 4 L12 19.8 M8.6 19.8 L15.4 19.8 M5.4 6.8 L18.6 6.8 M5.9 6.8 L3 13.4 M5.9 6.8 L8.8 13.4 M18.1 6.8 L15.2 13.4 M18.1 6.8 L21 13.4", pen: (0.8, 1.6),
};
pub const SUN: Icon = Icon {
    fill: "M12 8.4 C14 8.4 15.6 10 15.6 12 C15.6 14 14 15.6 12 15.6 C10 15.6 8.4 14 8.4 12 C8.4 10 10 8.4 12 8.4 Z", pen: (0.6, 2.0),
    line: "M12 3 L12 4.6 M12 19.4 L12 21 M3 12 L4.6 12 M19.4 12 L21 12 M5.6 5.6 L6.8 6.8 M17.2 17.2 L18.4 18.4 M18.4 5.6 L17.2 6.8 M6.8 17.2 L5.6 18.4",
};
pub const DOWNLOAD: Icon = Icon { fill: "", line: "M12 4 L12 14.6 M7.2 10.2 L12 15 L16.8 10.2 M5 19.4 L19 19.4", pen: (0.0, 2.2) };
/// Dial, for the power mode.
pub const GAUGE: Icon = Icon {
    fill: "M12 13.4 L12.01 13.4 L12 13.41 Z",
    line: "M5.6 18.4 C2.6 15 3 9.6 6.6 6.8 C10 4.2 14.6 4.2 17.6 7 C21 10.2 21.2 15 18.4 18.4 M12 13.4 L15.4 9.6",
    pen: (3.0, 1.9),
};
/// A memory chip: a square with its legs.
pub const MEMORY: Icon = Icon {
    fill: "",
    line: "M7 7 L17 7 L17 17 L7 17 Z M10 3.5 L10 7 M14 3.5 L14 7 M10 17 L10 20.5 M14 17 L14 20.5 \
           M3.5 10 L7 10 M3.5 14 L7 14 M17 10 L20.5 10 M17 14 L20.5 14",
    pen: (0.0, 2.0),
};
pub const BLUETOOTH: Icon = Icon { fill: "", line: "M7 8 L17 16 L12 20.4 L12 3.6 L17 8 L7 16", pen: (0.0, 1.9) };
pub const KEYBOARD: Icon = Icon {
    fill: "", pen: (0.0, 1.8),
    line: "M5 6.6 L19 6.6 C20.4 6.6 21 7.4 21 8.6 L21 15.4 C21 16.6 20.4 17.4 19 17.4 L5 17.4 C3.6 17.4 3 16.6 3 15.4 L3 8.6 C3 7.4 3.6 6.6 5 6.6 Z \
           M6.8 10.2 L6.81 10.2 M10.2 10.2 L10.21 10.2 M13.6 10.2 L13.61 10.2 M17 10.2 L17.01 10.2 M8.6 14 L15.4 14",
};
/// A padlock, shut and open.
pub const LOCK: Icon = Icon {
    fill: "M7 11.4 L17 11.4 L17 18.8 L7 18.8 Z", line: "M8.6 11 L8.6 8 C8.6 3.4 15.4 3.4 15.4 8 L15.4 11", pen: (2.4, 1.9),
};
pub const UNLOCK: Icon = Icon {
    fill: "M7 11.4 L17 11.4 L17 18.8 L7 18.8 Z", line: "M8.6 11 L8.6 7 C8.6 2.8 14.4 2.4 15.3 6.2", pen: (2.4, 1.9),
};
pub const PHONE: Icon = Icon {
    fill: "", line: "M9 3 L15 3 C16.6 3 17.4 3.8 17.4 5.4 L17.4 18.6 C17.4 20.2 16.6 21 15 21 L9 21 C7.4 21 6.6 20.2 6.6 18.6 L6.6 5.4 C6.6 3.8 7.4 3 9 3 Z M11 5.6 L13 5.6",
    pen: (0.0, 1.9),
};
pub const SEARCH: Icon = Icon {
    fill: "", pen: (0.0, 2.1),
    line: "M10.6 4.8 C13.8 4.8 16.4 7.4 16.4 10.6 C16.4 13.8 13.8 16.4 10.6 16.4 C7.4 16.4 4.8 13.8 4.8 10.6 C4.8 7.4 7.4 4.8 10.6 4.8 Z M15 15 L19.4 19.4",
};
pub const DROP: Icon = Icon { fill: "M12 3.8 C15.4 8 17.8 11 17.8 14.4 C17.8 17.8 15.2 20.2 12 20.2 C8.8 20.2 6.2 17.8 6.2 14.4 C6.2 11 8.6 8 12 3.8 Z", line: "", pen: (1.0, 0.0) };
/// The island with cut corners, filled and as an outline, for a size of 72.
pub const CUT: Icon = Icon {
    fill: "M2.6 7.5 L21.4 7.5 L24 10.1 L24 13.9 L21.4 16.5 L2.6 16.5 L0 13.9 L0 10.1 Z", line: "", pen: (0.0, 0.0),
};
pub const CUT_LINE: Icon = Icon {
    fill: "", line: "M2.6 7.5 L21.4 7.5 L24 10.1 L24 13.9 L21.4 16.5 L2.6 16.5 L0 13.9 L0 10.1 Z", pen: (0.0, 0.6),
};
/// The same with only two of them cut.
pub const SLASH: Icon = Icon {
    fill: "M2.6 7.5 L24 7.5 L24 13.9 L21.4 16.5 L0 16.5 L0 10.1 Z", line: "", pen: (0.0, 0.0),
};
pub const SLASH_LINE: Icon = Icon {
    fill: "", line: "M2.6 7.5 L24 7.5 L24 13.9 L21.4 16.5 L0 16.5 L0 10.1 Z", pen: (0.0, 0.6),
};
pub const PHOTO: Icon = Icon {
    fill: "M5 17.6 L9.4 12.4 L12.2 15.4 L15 12.4 L19 17.6 Z M8.4 8.6 L8.41 8.6 L8.4 8.61 Z", pen: (1.8, 1.8),
    line: "M6 4.6 L18 4.6 C20 4.6 20.8 5.4 20.8 7.4 L20.8 16.6 C20.8 18.6 20 19.4 18 19.4 L6 19.4 C4 19.4 3.2 18.6 3.2 16.6 L3.2 7.4 C3.2 5.4 4 4.6 6 4.6 Z",
};
pub const TIMER: Icon = Icon {
    fill: "", line: "M12 6 C16.4 6 19.4 9 19.4 13.2 C19.4 17.4 16.4 20.4 12 20.4 C7.6 20.4 4.6 17.4 4.6 13.2 C4.6 9 7.6 6 12 6 Z M12 9.6 L12 13.2 L14.4 14.8 M10 3.4 L14 3.4",
    pen: (0.0, 1.9),
};
/// The island itself.
pub const ISLAND: Icon = Icon { fill: "M8 9 L16 9 C20 9 20 15 16 15 L8 15 C4 15 4 9 8 9 Z", line: "", pen: (1.6, 0.0) };
/// Two arrows going round, for what comes back every day.
pub const REPEAT: Icon = Icon { fill: "", line: "M5 11.4 C5 8.6 6.8 7 9.4 7 L18 7 M15.4 4.4 L18 7 L15.4 9.6 M19 12.6 C19 15.4 17.2 17 14.6 17 L6 17 M8.6 14.4 L6 17 L8.6 19.6", pen: (0.0, 2.0) };
pub const CROSS: Icon = Icon { fill: "", line: "M7 7 L17 17 M17 7 L7 17", pen: (0.0, 2.6) };
/// The arrow of a mouse, its tip at the upper left.
pub const POINTER: Icon = Icon { fill: "M5 3 L5 19 L9.4 15.2 L12.2 21 L14.8 19.8 L12 14.2 L18 13.8 Z", line: "", pen: (1.2, 0.0) };
/// Command prompt, for builds.
pub const PROMPT: Icon = Icon { fill: "", line: "M5.5 7 L10.5 12 L5.5 17 M13 17.5 L19 17.5", pen: (0.0, 2.4) };
/// Sends what was written.
pub const SEND: Icon = Icon { fill: "", line: "M12 19 L12 5.4 M6 11.2 L12 5.2 L18 11.2", pen: (0.0, 2.4) };
/// Mark of the third AI tool.
pub const ARCH: Icon = Icon {
    fill: "M21.751 22.607 C23.091 23.612 25.101 22.942 23.259 21.099 C17.73 15.74 18.904 1 12.037 1 \
           C5.17 1 6.342 15.74 0.815 21.1 C-1.195 23.109 0.982 23.611 2.322 22.606 \
           C7.514 19.089 7.179 12.892 12.037 12.892 C16.894 12.892 16.559 19.089 21.751 22.607 Z",
    line: "", pen: (0.0, 0.0),
};
/// Mark of the fourth AI tool, from a public domain icon set.
pub const FRAME: Icon = Icon {
    fill: "M22 24 L2 24 L2 0 L22 0 Z M17 4.8 L7 4.8 L7 19.2 L17 19.2 Z", line: "", pen: (0.0, 0.0),
};
/// Marks of the AI tools, from a public domain icon set.
pub const SPARK: Icon = Icon {
    fill: "M4.714 15.956 L9.432 13.308 L9.511 13.078 L9.432 12.95 L9.201 12.95 L8.412 12.902 L5.716 12.829 \
           L3.379 12.732 L1.114 12.61 L0.543 12.489 L0.009 11.785 L0.064 11.432 L0.543 11.111 L1.229 \
           11.171 L2.747 11.275 L5.024 11.432 L6.675 11.53 L9.122 11.785 L9.511 11.785 L9.565 11.627 \
           L9.432 11.53 L9.329 11.432 L6.973 9.836 L4.423 8.148 L3.087 7.176 L2.365 6.684 L2.001 6.223 \
           L1.843 5.215 L2.498 4.493 L3.379 4.553 L3.603 4.614 L4.496 5.3 L6.402 6.776 L8.892 8.609 L9.256 \
           8.913 L9.402 8.809 L9.42 8.737 L9.256 8.463 L7.902 6.017 L6.457 3.527 L5.813 2.495 L5.643 1.876 \
           C5.583 1.621 5.54 1.409 5.54 1.147 L6.287 0.134 L6.7 0 L7.695 0.134 L8.114 0.498 L8.734 1.913 \
           L9.735 4.141 L11.29 7.17 L11.745 8.069 L11.988 8.901 L12.079 9.156 L12.237 9.156 L12.237 9.01 \
           L12.364 7.304 L12.601 5.209 L12.832 2.514 L12.911 1.755 L13.287 0.844 L14.034 0.352 L14.617 \
           0.631 L15.096 1.317 L15.03 1.761 L14.744 3.612 L14.186 6.515 L13.821 8.457 L14.034 8.457 \
           L14.277 8.215 L15.26 6.909 L16.912 4.845 L17.64 4.025 L18.49 3.121 L19.037 2.69 L20.069 2.69 \
           L20.828 3.819 L20.488 4.985 L19.425 6.332 L18.545 7.474 L17.282 9.174 L16.493 10.534 L16.566 \
           10.643 L16.754 10.625 L19.607 10.018 L21.149 9.738 L22.989 9.423 L23.821 9.811 L23.912 10.206 \
           L23.584 11.013 L21.617 11.499 L19.31 11.961 L15.874 12.774 L15.831 12.805 L15.88 12.865 L17.428 \
           13.011 L18.09 13.047 L19.711 13.047 L22.728 13.272 L23.517 13.794 L23.991 14.432 L23.912 14.917 \
           L22.698 15.537 L21.058 15.148 L17.233 14.237 L15.922 13.909 L15.74 13.909 L15.74 14.019 L16.833 \
           15.087 L18.836 16.897 L21.344 19.228 L21.471 19.805 L21.15 20.26 L20.81 20.212 L18.606 18.554 \
           L17.756 17.807 L15.831 16.186 L15.704 16.186 L15.704 16.356 L16.147 17.006 L18.49 20.527 \
           L18.612 21.608 L18.442 21.96 L17.835 22.173 L17.167 22.051 L15.795 20.127 L14.38 17.959 L13.239 \
           16.016 L13.099 16.095 L12.425 23.35 L12.109 23.721 L11.381 24 L10.774 23.539 L10.452 22.792 \
           L10.774 21.316 L11.162 19.392 L11.478 17.862 L11.763 15.961 L11.933 15.33 L11.921 15.288 \
           L11.781 15.306 L10.349 17.273 L8.169 20.218 L6.445 22.063 L6.032 22.227 L5.316 21.857 L5.382 \
           21.195 L5.783 20.606 L8.169 17.57 L9.608 15.688 L10.537 14.602 L10.531 14.444 L10.476 14.444 \
           L4.138 18.56 L3.008 18.706 L2.523 18.25 L2.583 17.504 L2.814 17.261 L4.721 15.949 L4.714 15.956 \
           Z",
    line: "", pen: (0.0, 0.0),
};
/// The other one.
pub const KNOT: Icon = Icon {
    fill: "M22.282 9.821 C22.825 8.186 22.637 6.397 21.766 4.91 C20.457 2.632 17.826 1.46 15.256 2.01 \
           C13.808 0.4 11.611 -0.317 9.492 0.131 C7.373 0.579 5.653 2.123 4.981 4.182 C3.293 4.528 1.836 \
           5.585 0.983 7.082 C-0.34 9.357 -0.04 12.227 1.726 14.178 C1.181 15.812 1.367 17.602 2.237 \
           19.089 C3.547 21.369 6.18 22.541 8.751 21.989 C9.895 23.277 11.538 24.01 13.26 24 C15.894 \
           24.002 18.227 22.302 19.032 19.794 C20.719 19.447 22.176 18.391 23.029 16.894 C24.337 14.623 \
           24.035 11.769 22.282 9.821 L22.282 9.821 Z M13.26 22.429 C12.209 22.431 11.19 22.062 10.383 \
           21.388 L10.525 21.308 L15.304 18.55 C15.546 18.408 15.695 18.149 15.696 17.869 L15.696 11.132 \
           L17.716 12.3 C17.737 12.31 17.751 12.33 17.754 12.352 L17.754 17.935 C17.749 20.415 15.74 \
           22.424 13.26 22.429 Z M3.599 18.304 C3.072 17.393 2.883 16.326 3.065 15.29 L3.207 15.375 L7.99 \
           18.134 C8.231 18.275 8.529 18.275 8.77 18.134 L14.613 14.765 L14.613 17.097 C14.612 17.122 14.6 \
           17.145 14.58 17.159 L9.74 19.95 C7.589 21.189 4.842 20.452 3.599 18.304 Z M2.341 7.896 C2.872 \
           6.979 3.71 6.281 4.706 5.923 L4.706 11.6 C4.703 11.879 4.851 12.139 5.094 12.277 L10.909 15.631 \
           L8.889 16.799 C8.866 16.811 8.84 16.811 8.818 16.799 L3.987 14.013 C1.841 12.769 1.105 10.023 \
           2.341 7.872 L2.341 7.896 Z M18.937 11.751 L13.104 8.364 L15.119 7.2 C15.141 7.188 15.168 7.188 \
           15.19 7.2 L20.02 9.991 C21.528 10.861 22.398 12.523 22.253 14.258 C22.108 15.993 20.975 17.488 \
           19.344 18.096 L19.344 12.418 C19.335 12.14 19.181 11.886 18.937 11.751 L18.937 11.751 Z M20.948 \
           8.728 L20.806 8.643 L16.032 5.861 C15.79 5.719 15.489 5.719 15.247 5.861 L9.409 9.23 L9.409 \
           6.897 C9.406 6.873 9.417 6.85 9.437 6.836 L14.268 4.049 C15.779 3.179 17.657 3.26 19.088 4.258 \
           C20.518 5.256 21.243 6.99 20.948 8.709 L20.948 8.728 Z M8.306 12.863 L6.287 11.699 C6.266 \
           11.687 6.252 11.666 6.248 11.643 L6.248 6.074 C6.251 4.33 7.26 2.745 8.84 2.005 C10.419 1.266 \
           12.283 1.506 13.624 2.621 L13.482 2.701 L8.704 5.459 C8.462 5.601 8.313 5.86 8.311 6.14 L8.306 \
           12.863 Z M9.404 10.498 L12.006 8.998 L14.613 10.498 L14.613 13.497 L12.016 14.997 L9.409 13.497 \
           L9.404 10.498 Z",
    line: "", pen: (0.0, 0.0),
};
pub const COPY: Icon = Icon {
    fill: "",
    line: "M10 8.6 L16.8 8.6 C18.2 8.6 19 9.4 19 10.8 L19 17.4 C19 18.8 18.2 19.6 16.8 19.6 L10 19.6 C8.6 19.6 7.8 18.8 7.8 17.4 L7.8 10.8 C7.8 9.4 8.6 8.6 10 8.6 Z M5 15 L5 7 C5 5.4 5.9 4.4 7.6 4.4 L14.6 4.4",
    pen: (0.0, 1.7),
};
pub const TRASH: Icon = Icon {
    fill: "",
    line: "M4.5 7 L19.5 7 M9 7 L9 4.8 C9 4.3 9.4 4 9.9 4 L14.1 4 C14.6 4 15 4.3 15 4.8 L15 7 \
           M6.5 7 L7.3 18.8 C7.3 19.5 7.9 20 8.6 20 L15.4 20 C16.1 20 16.7 19.5 16.7 18.8 L17.5 7 \
           M10.2 10.8 L10.2 16.2 M13.8 10.8 L13.8 16.2",
    pen: (0.0, 1.9),
};
/// An eye, for a closer look.
pub const EYE: Icon = Icon {
    fill: "", pen: (0.0, 1.9),
    line: "M2.8 12 C5.2 7.8 8.4 5.8 12 5.8 C15.6 5.8 18.8 7.8 21.2 12 C18.8 16.2 15.6 18.2 12 18.2 C8.4 18.2 5.2 16.2 2.8 12 Z \
           M14.8 12 C14.8 13.6 13.6 14.8 12 14.8 C10.4 14.8 9.2 13.6 9.2 12 C9.2 10.4 10.4 9.2 12 9.2 C13.6 9.2 14.8 10.4 14.8 12 Z",
};
/// A tray to put things in.
pub const SHELF: Icon = Icon {
    fill: "", pen: (0.0, 1.9),
    line: "M4 13.4 L6.6 6.6 C7 5.6 7.6 5.2 8.6 5.2 L15.4 5.2 C16.4 5.2 17 5.6 17.4 6.6 L20 13.4 L20 16.8 \
           C20 18.2 19.2 19 17.8 19 L6.2 19 C4.8 19 4 18.2 4 16.8 L4 13.4 L8.8 13.4 L10 15.6 L14 15.6 L15.2 13.4 L20 13.4",
};
/// Lines of text.
pub const TEXT: Icon = Icon { fill: "", line: "M5 7 L19 7 M5 12 L19 12 M5 17 L13.4 17", pen: (0.0, 2.1) };
/// Two links of a chain.
pub const LINK: Icon = Icon {
    fill: "", pen: (0.0, 2.0),
    line: "M9.4 14.6 L14.6 9.4 \
           M11.2 7.8 L13 6 C14.6 4.4 16.8 4.4 18.2 5.8 C19.6 7.2 19.6 9.4 18 11 L16.2 12.8 \
           M12.8 16.2 L11 18 C9.4 19.6 7.2 19.6 5.8 18.2 C4.4 16.8 4.4 14.6 6 13 L7.8 11.2",
};
/// A pin seen from the side, and the same pressed in.
const PIN_SHAPE: &str = "M9 4.4 L15 4.4 L14.2 10.4 L17 13.6 L7 13.6 L9.8 10.4 Z";
pub const PIN: Icon = Icon { fill: PIN_SHAPE, line: "M12 13.6 L12 20", pen: (1.6, 1.9) };
pub const PIN_LINE: Icon = Icon {
    fill: "", line: "M9 4.4 L15 4.4 L14.2 10.4 L17 13.6 L7 13.6 L9.8 10.4 Z M12 13.6 L12 20", pen: (0.0, 1.7),
};
pub const PLUS: Icon = Icon {
    fill: "",
    line: "M12 5.2 L12 18.8 M5.2 12 L18.8 12",
    pen: (0.0, 2.3),
};
pub const BACKSLASH: Icon = Icon {
    fill: "M2 7 L17 7 L22 12 L22 17 L7 17 L2 12 Z",
    line: "",
    pen: (0.0, 0.0),
};
pub const BACKSLASH_LINE: Icon = Icon {
    fill: "",
    line: "M2 7 L17 7 L22 12 L22 17 L7 17 L2 12 Z",
    pen: (0.0, 1.1),
};
pub const SHARP: Icon = Icon {
    fill: "M2 7 L22 7 L22 17 L2 17 Z",
    line: "",
    pen: (0.0, 0.0),
};
pub const SHARP_LINE: Icon = Icon {
    fill: "",
    line: "M2 7 L22 7 L22 17 L2 17 Z",
    pen: (0.0, 1.1),
};
pub const HEX: Icon = Icon {
    fill: "M6.5 7 L17.5 7 L22.5 12 L17.5 17 L6.5 17 L1.5 12 Z",
    line: "",
    pen: (0.0, 0.0),
};
pub const HEX_LINE: Icon = Icon {
    fill: "",
    line: "M6.5 7 L17.5 7 L22.5 12 L17.5 17 L6.5 17 L1.5 12 Z",
    pen: (0.0, 1.1),
};
pub const BRACKET: Icon = Icon {
    fill: "M3 7 L21 7 L21 17 L3 17 Z",
    line: "",
    pen: (0.0, 0.0),
};
pub const BRACKET_LINE: Icon = Icon {
    fill: "",
    line: "M6.2 7 L2.4 7 L2.4 17 L6.2 17 M17.8 7 L21.6 7 L21.6 17 L17.8 17",
    pen: (0.0, 2.0),
};
