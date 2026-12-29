//! What the island is made of: a plain colour, glass, or a picture. What is on
//! it is white, so no setting may make it bright. Only its outline may be.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    Solid,
    /// Blurs what is behind the island.
    Glass,
    Picture,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    Round,
    /// Straight across.
    Cut,
    /// Top-left and bottom-right straight across, and the others square.
    Slash,
    /// Top-right and bottom-left straight across, and the others square.
    Backslash,
    /// Crisp square corners.
    Sharp,
    /// Hexagonal pointed left and right ends.
    Hex,
    /// Sharp rectangular body framed by architectural bracket end-caps.
    Bracket,
}

/// A theme that comes with a picture and corners of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kit {
    Edgerunners,
    Spider,
    Hunter,
}

impl Kit {
    pub const ALL: [Self; 3] = [Self::Edgerunners, Self::Spider, Self::Hunter];

    /// Where its own picture looks best.
    fn spot(self) -> Spot {
        match self {
            Self::Edgerunners => Spot { zoom: 125, across: 4, down: 35 },
            Self::Spider => Spot { zoom: 100, across: 50, down: 30 },
            Self::Hunter => Spot { zoom: 130, across: 0, down: 35 },
        }
    }
}

/// How a picture sits in the island.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    /// In percent. At 100 it just fills the island.
    pub zoom: u32,
    /// Which part shows where it is larger than that, from the left and from
    /// the top in percent.
    pub across: u32,
    pub down: u32,
}

impl Default for Spot {
    fn default() -> Self {
        Self { zoom: 100, across: 50, down: 50 }
    }
}

/// What is shown as the background picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Art {
    File(String),
    /// The one that comes with a theme.
    Own(Kit),
}

/// Themes with a picture each: the user's own, the kits, and the custom theme
/// in use, so that one never takes the place of the user's picture.
pub const SLOTS: usize = 2 + Kit::ALL.len();
pub const LENT: usize = SLOTS - 1;

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub back: Back,
    pub tint: [u8; 3],
    /// How much of the colour covers the glass or the picture, in percent.
    pub cover: u32,
    /// In DIPs, for glass and pictures.
    pub blur: u32,
    /// Colour strength of what is behind, in percent. 100 leaves it alone.
    pub vivid: u32,
    /// Outline and the light from above, in percent, and the colour of both.
    pub edge: u32,
    pub shine: u32,
    pub line: [u8; 3],
    /// Width of the outline in DIPs.
    pub pen: u32,
    /// Snow inside, behind what is written there.
    pub snow: bool,
    /// Christmas trees and a string of lights, likewise.
    pub tree: bool,
    /// A bow on the corner, with a pattern inside.
    pub ribbon: bool,
    /// Wings at the sides, with a pearly inside.
    pub angel: bool,
    /// Corners of the open island, and their size in DIPs.
    pub corner: Corner,
    pub round: u32,
    /// The user's corners, to go back to after a kit, which has its own.
    pub kept: Option<(Corner, u32)>,
    pub kit: Option<Kit>,
    /// The picture is that of a custom theme.
    pub lent: bool,
    /// Files the user chose, by slot. Kept when another theme is chosen. A kit
    /// shows its own picture without one.
    pub pictures: [Option<String>; SLOTS],
    pub spots: [Spot; SLOTS],
}

pub const BLUR: (u32, u32) = (0, 60);
/// Below this, white text gets lost over a bright window.
pub const COVER: (u32, u32) = (15, 100);
pub const VIVID: (u32, u32) = (0, 200);
pub const ROUND: (u32, u32) = (0, 42);
pub const PEN: (u32, u32) = (1, 4);
pub const ZOOM: (u32, u32) = (100, 300);
/// Brightest colour, for the same reason.
pub const LIGHT: f32 = 0.45;

/// The white of a paper island, which has dark writing instead of white.
pub const PAPER: [u8; 3] = [255, 250, 250];

/// Whether what is drawn now goes on paper.
static ON_PAPER: AtomicBool = AtomicBool::new(false);

/// Whether the Ribbon theme's own icons take the place of the usual ones.
static CUTE: AtomicBool = AtomicBool::new(false);

pub fn set_cute(on: bool) {
    CUTE.store(on, Relaxed);
}

pub fn cute() -> bool {
    CUTE.load(Relaxed)
}

/// Whether the Angel theme's to-do marks and bolder card are used.
static ANGEL: AtomicBool = AtomicBool::new(false);

pub fn set_angel(on: bool) {
    ANGEL.store(on, Relaxed);
}

pub fn angel() -> bool {
    ANGEL.load(Relaxed)
}

/// Whether a picture or a tree is behind what is drawn, where clear buttons
/// would be hard to read.
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn set_busy(on: bool) {
    BUSY.store(on, Relaxed);
}

pub fn busy() -> bool {
    BUSY.load(Relaxed)
}

/// The colour of the outline, as last set.
pub fn line() -> (f32, f32, f32) {
    let [_, r, g, b] = ACCENT.load(Relaxed).to_be_bytes();
    rgb([r, g, b])
}

/// The Ribbon theme's colour, which is that of its outline.
static ACCENT: AtomicU32 = AtomicU32::new(0);

pub fn set_accent([r, g, b]: [u8; 3]) {
    ACCENT.store(u32::from_be_bytes([0, r, g, b]), Relaxed);
}

pub fn set_paper(on: bool) {
    ON_PAPER.store(on, Relaxed);
}

pub fn on_paper() -> bool {
    ON_PAPER.load(Relaxed)
}

/// Draws for a dark background, such as the settings window, whatever the
/// island is made of.
pub fn in_the_dark<T>(draw: impl FnOnce() -> T) -> T {
    let was = (ON_PAPER.swap(false, Relaxed), CUTE.swap(false, Relaxed), ANGEL.swap(false, Relaxed));
    let out = draw();
    ON_PAPER.store(was.0, Relaxed);
    CUTE.store(was.1, Relaxed);
    ANGEL.store(was.2, Relaxed);
    out
}

/// What text and icons are drawn with.
pub fn ink() -> (f32, f32, f32) {
    if on_paper() { (0.17, 0.09, 0.11) } else { (1.0, 1.0, 1.0) }
}

/// What is drawn on a patch of ink.
pub fn inverse() -> (f32, f32, f32) {
    if on_paper() { (1.0, 1.0, 1.0) } else { (0.0, 0.0, 0.0) }
}

/// A colour taken from a cover, which is too bright to read on paper.
pub fn accent(of: (f32, f32, f32)) -> (f32, f32, f32) {
    if !on_paper() {
        return of;
    }
    let [_, r, g, b] = ACCENT.load(Relaxed).to_be_bytes();
    let (r, g, b) = rgb([r, g, b]);
    // A pale one is deepened, to stay legible.
    let light = 0.3 * r + 0.6 * g + 0.1 * b;
    let part = (0.4 / light.max(0.01)).min(1.0);
    (r * part, g * part, b * part)
}

/// Minimum/maximum WCAG relative luminance for dynamic cover colours on dark
/// islands so dark covers stay visible on black (≥ 3.4:1) and bright covers
/// keep white text readable even under maximum top glow (≥ 4.6:1 on black,
/// ≥ 3.0:1 on the brightest allowed tint `[115, 115, 115]`).
const DARK_MIN_LUM: f32 = 0.12;
const DARK_MAX_LUM: f32 = 0.52;
/// Maximum relative luminance on paper islands (≥ 3.5:1 against `PAPER`).
const PAPER_MAX_LUM: f32 = 0.24;

fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn relative_luminance((r, g, b): (f32, f32, f32)) -> f32 {
    0.2126 * to_linear(r) + 0.7152 * to_linear(g) + 0.0722 * to_linear(b)
}

#[cfg(test)]
fn contrast_ratio(l1: f32, l2: f32) -> f32 {
    (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
}

/// Scales an sRGB colour in linear light to reach `target_lum`, blending toward
/// white only if lifting would push a channel past `1.0`.
fn scale_luminance((r, g, b): (f32, f32, f32), target_lum: f32) -> (f32, f32, f32) {
    let (lr, lg, lb) = (to_linear(r), to_linear(g), to_linear(b));
    let lum = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
    if lum <= f32::EPSILON {
        let v = to_srgb(target_lum);
        return (v, v, v);
    }
    let scale = target_lum / lum;
    let max_c = lr.max(lg).max(lb);
    if max_c * scale <= 1.0 {
        (to_srgb(lr * scale), to_srgb(lg * scale), to_srgb(lb * scale))
    } else {
        // Bring the brightest channel to 1.0, then mix toward white to reach `target_lum`.
        let lift = 1.0 / max_c;
        let (br, bg, bb) = (lr * lift, lg * lift, lb * lift);
        let base_lum = 0.2126 * br + 0.7152 * bg + 0.0722 * bb;
        let mix = ((target_lum - base_lum) / (1.0 - base_lum).max(f32::EPSILON)).clamp(0.0, 1.0);
        let blend = |c: f32| to_srgb(c + (1.0 - c) * mix);
        (blend(br), blend(bg), blend(bb))
    }
}

/// Minimum channel spread required to treat an extracted accent as coloured.
/// `media::accent()` rejects pixels with spread < 0.08 before lifting/softening
/// (which preserves spread >= ~0.065 for real colours).
const MIN_SPREAD: f32 = 0.05;

/// Converts a cover's extracted accent colour into an outline/light colour, or
/// `None` when the cover carries no colour (white, black, greyscale, or very
/// low saturation) or invalid values. Clamps WCAG relative luminance in linear
/// light so dark, bright, and pastel covers stay legible on both dark and paper
/// islands without dulling vivid colours.
pub fn cover_line(of: (f32, f32, f32), paper: bool) -> Option<[u8; 3]> {
    let (r, g, b) = of;
    if !r.is_finite() || !g.is_finite() || !b.is_finite() {
        return None;
    }
    let clamped = (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
    let spread = clamped.0.max(clamped.1).max(clamped.2) - clamped.0.min(clamped.1).min(clamped.2);
    if spread < MIN_SPREAD {
        return None;
    }
    let lum = relative_luminance(clamped);
    let adjusted = if paper {
        if lum > PAPER_MAX_LUM { scale_luminance(clamped, PAPER_MAX_LUM) } else { clamped }
    } else if lum > DARK_MAX_LUM {
        scale_luminance(clamped, DARK_MAX_LUM)
    } else if lum < DARK_MIN_LUM {
        scale_luminance(clamped, DARK_MIN_LUM)
    } else {
        clamped
    };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some([byte(adjusted.0), byte(adjusted.1), byte(adjusted.2)])
}

/// Default blend strength (percent) for dynamic album-cover background tinting.
pub const COVER_TINT_DEFAULT: u32 = 20;

/// Blends `strength` percent (clamped to `0..=100`) of the cover's validated
/// accent colour into `base`:
/// - `0` returns `None` (caller keeps the original theme background unchanged).
/// - `50` produces an equal blend between `base` and the album accent.
/// - `100` produces the solid album-derived accent colour.
///
/// Returns `None` when the cover carries no valid colour (white, black,
/// greyscale, very low saturation, or non-finite values).
pub fn cover_tint(of: (f32, f32, f32), base: [u8; 3], strength: u32, paper: bool) -> Option<[u8; 3]> {
    let strength = strength.min(100);
    if strength == 0 {
        return None;
    }
    let accent = cover_line(of, paper)?;
    let mix = strength as f32 / 100.0;
    let blend = |b: u8, a: u8| (b as f32 + (a as f32 - b as f32) * mix).round().clamp(0.0, 255.0) as u8;
    Some([blend(base[0], accent[0]), blend(base[1], accent[1]), blend(base[2], accent[2])])
}

pub struct Preset {
    pub name: &'static str,
    pub back: Back,
    pub tint: [u8; 3],
    pub cover: u32,
    pub line: [u8; 3],
    pub kit: Option<Kit>,
    pub snow: bool,
    pub tree: bool,
    pub ribbon: bool,
    pub angel: bool,
    blur: u32,
    vivid: u32,
    edge: u32,
    shine: u32,
    pen: u32,
    corners: Option<(Corner, u32)>,
}

impl Preset {
    pub fn corner(&self) -> Corner {
        self.corners.map_or(Corner::Round, |c| c.0)
    }
}

/// Name, back, tint, cover, blur, vivid, edge, shine.
#[allow(clippy::too_many_arguments)]
const fn plain(
    name: &'static str, back: Back, tint: [u8; 3], cover: u32, blur: u32, vivid: u32, edge: u32, shine: u32,
) -> Preset {
    Preset { name, back, tint, cover, blur, vivid, edge, shine, line: [255; 3], pen: 1, corners: None, kit: None, snow: false, tree: false, ribbon: false, angel: false }
}

pub const PRESETS: [Preset; 16] = [
    plain("Black", Back::Solid, [0, 0, 0], 100, 0, 100, 13, 0),
    plain("Glass", Back::Glass, [16, 17, 22], 34, 9, 150, 50, 40),
    plain("Frosted", Back::Glass, [30, 34, 42], 56, 30, 125, 34, 24),
    plain("Clear", Back::Glass, [0, 0, 0], 18, 3, 120, 62, 48),
    plain("Graphite", Back::Solid, [30, 30, 33], 100, 0, 100, 16, 10),
    plain("Midnight", Back::Solid, [10, 18, 48], 100, 0, 100, 20, 16),
    plain("Plum", Back::Solid, [38, 14, 52], 100, 0, 100, 20, 16),
    plain("Forest", Back::Solid, [9, 36, 26], 100, 0, 100, 20, 16),
    plain("Ember", Back::Solid, [54, 16, 12], 100, 0, 100, 20, 16),
    plain("Picture", Back::Picture, [0, 0, 0], 38, 0, 100, 24, 0),
    Preset {
        name: "Edgerunners", back: Back::Picture, tint: [36, 13, 3], cover: 60, blur: 0, vivid: 125, edge: 100, shine: 0,
        line: [252, 238, 10], pen: 2, corners: Some((Corner::Cut, 42)), kit: Some(Kit::Edgerunners), snow: false, tree: false, ribbon: false, angel: false,
    },
    Preset {
        name: "Spider-Man", back: Back::Picture, tint: [6, 3, 18], cover: 48, blur: 0, vivid: 120, edge: 100, shine: 0,
        line: [255, 36, 60], pen: 2, corners: Some((Corner::Slash, 42)), kit: Some(Kit::Spider), snow: false, tree: false, ribbon: false, angel: false,
    },
    Preset {
        name: "Hunter x Hunter", back: Back::Picture, tint: [4, 14, 5], cover: 54, blur: 0, vivid: 115, edge: 100, shine: 0,
        line: [168, 255, 32], pen: 2, corners: Some((Corner::Cut, 42)), kit: Some(Kit::Hunter), snow: false, tree: false, ribbon: false, angel: false,
    },
    Preset {
        name: "Christmas", back: Back::Solid, tint: [98, 10, 22], cover: 100, blur: 0, vivid: 100, edge: 70, shine: 22,
        line: [255, 205, 110], pen: 1, corners: None, kit: None, snow: true, tree: true, ribbon: false, angel: false,
    },
    Preset {
        name: "Ribbon", back: Back::Solid, tint: PAPER, cover: 100, blur: 0, vivid: 100, edge: 100, shine: 0,
        line: [218, 16, 40], pen: 3, corners: None, kit: None, snow: false, tree: false, ribbon: true, angel: false,
    },
    Preset {
        name: "Angel", back: Back::Solid, tint: PAPER, cover: 100, blur: 0, vivid: 100, edge: 100, shine: 0,
        line: [132, 178, 236], pen: 3, corners: None, kit: None, snow: false, tree: false, ribbon: false, angel: true,
    },
];

impl Default for Theme {
    fn default() -> Self {
        let p = &PRESETS[0];
        Self {
            back: p.back, tint: p.tint, cover: p.cover, blur: p.blur, vivid: p.vivid, edge: p.edge, shine: p.shine,
            line: p.line, pen: p.pen, snow: p.snow, tree: p.tree, ribbon: p.ribbon, angel: p.angel, corner: Corner::Round, round: 42, kept: None, kit: None, lent: false,
            pictures: Default::default(),
            spots: [Spot::default(), Kit::ALL[0].spot(), Kit::ALL[1].spot(), Kit::ALL[2].spot(), Spot::default()],
        }
    }
}

impl Theme {
    /// Takes over a preset, but keeps the pictures. The corners stay too, except
    /// that a kit brings its own.
    pub fn apply(&mut self, preset: usize) {
        let p = &PRESETS[preset.min(PRESETS.len() - 1)];
        let now = (self.corner, self.round);
        let (corners, kept) = match p.corners {
            Some(own) => (own, self.kept.or(Some(now))),
            None => (self.kept.unwrap_or(now), None),
        };
        (self.corner, self.round) = corners;
        self.kept = kept;
        self.lent = false;
        (self.back, self.tint, self.cover, self.blur, self.vivid) = (p.back, p.tint, p.cover, p.blur, p.vivid);
        (self.edge, self.shine, self.line, self.pen, self.kit) = (p.edge, p.shine, p.line, p.pen, p.kit);
        (self.snow, self.tree, self.ribbon, self.angel) = (p.snow, p.tree, p.ribbon, p.angel);
    }

    /// White, with dark writing.
    pub fn paper(&self) -> bool {
        self.back == Back::Solid && self.tint == PAPER
    }

    /// The preset this still is, if nothing was changed since. A kit stays
    /// itself, as its picture does.
    pub fn preset(&self) -> Option<usize> {
        PRESETS.iter().position(|p| {
            // The Ribbon theme stays itself in any colour.
            let line = if p.ribbon { self.line } else { p.line };
            p.kit == self.kit
                && (p.kit.is_some()
                    || (p.back, p.tint, p.cover, p.blur, p.vivid, p.edge, p.shine, line, p.pen, (p.snow, p.tree, p.ribbon, p.angel))
                        == (self.back, self.tint, self.cover, self.blur, self.vivid, self.edge, self.shine, self.line, self.pen, (self.snow, self.tree, self.ribbon, self.angel)))
        })
    }

    /// Which of the pictures belongs to this theme.
    pub fn slot(&self) -> usize {
        if self.lent {
            return LENT;
        }
        self.kit.map_or(0, |k| 1 + k as usize)
    }

    /// The picture it shows, if it has one.
    pub fn art(&self) -> Option<Art> {
        if self.back != Back::Picture {
            return None;
        }
        self.pictures[self.slot()].clone().map(Art::File).or(self.kit.map(Art::Own))
    }

    pub fn spot(&self) -> Spot {
        self.spots[self.slot()]
    }

    /// Puts the picture of a slot back to where it looks best at first. That is
    /// the middle for one the user chose.
    pub fn centre(&mut self, slot: usize) {
        let own = Kit::ALL.get(slot.wrapping_sub(1)).filter(|_| self.pictures[slot].is_none());
        self.spots[slot] = own.map_or(Spot::default(), |k| k.spot());
    }

    /// The tint, and the colour of the outline, as the sliders have them.
    pub fn shades(&self) -> [(f32, f32, f32); 2] {
        [to_hsv(self.tint), to_hsv(self.line)]
    }


    /// The three themes of glass as they were before their edge was real, which a
    /// settings file has in numbers, are the ones of today.
    pub fn renewed(mut self) -> Self {
        let old = [(1, [42, 26, 150, 42, 30]), (2, [64, 46, 125, 30, 18]), (3, [26, 7, 125, 58, 42])];
        let now = [self.cover, self.blur, self.vivid, self.edge, self.shine];
        if let Some(p) = old.iter().find(|o| o.1 == now).map(|o| &PRESETS[o.0]).filter(|p| (p.back, p.tint) == (self.back, self.tint)) {
            [self.cover, self.blur, self.vivid, self.edge, self.shine] = [p.cover, p.blur, p.vivid, p.edge, p.shine];
        }
        self
    }

    /// Puts values from a file edited by hand back into range.
    pub fn tidy(mut self) -> Self {
        let within = |v: u32, (from, to): (u32, u32)| v.clamp(from, to);
        self.blur = within(self.blur, BLUR);
        self.cover = within(self.cover, COVER);
        self.vivid = within(self.vivid, VIVID);
        self.round = within(self.round, ROUND);
        self.edge = self.edge.min(100);
        self.shine = self.shine.min(100);
        self.pen = within(self.pen, PEN);
        self.kept = self.kept.filter(|_| self.kit.is_some()).map(|(corner, size)| (corner, within(size, ROUND)));
        // A kit is its picture.
        if self.kit.is_some() {
            self.back = Back::Picture;
            self.lent = false;
        }
        for s in &mut self.spots {
            *s = Spot { zoom: within(s.zoom, ZOOM), across: s.across.min(100), down: s.down.min(100) };
        }
        let (h, s, v) = to_hsv(self.tint);
        if v > LIGHT + 0.01 && !self.paper() {
            self.tint = from_hsv(h, s, LIGHT);
        }
        self
    }
}

/// A colour in parts from 0 to 1, for drawing.
pub fn rgb(of: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = of.map(|v| v as f32 / 255.0);
    (r, g, b)
}

pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub fn unhex(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().trim_start_matches('#');
    let all = u32::from_str_radix(digits, 16).ok().filter(|_| digits.len() == 6)?;
    Some([(all >> 16) as u8, (all >> 8) as u8, all as u8])
}

/// Hue, richness and lightness, each from 0 to 1.
pub fn to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = rgb.map(|v| v as f32 / 255.0);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let span = high - low;
    if span <= 0.0 {
        return (0.0, 0.0, high);
    }
    let sixth = if high == r {
        ((g - b) / span).rem_euclid(6.0)
    } else if high == g {
        (b - r) / span + 2.0
    } else {
        (r - g) / span + 4.0
    };
    (sixth / 6.0, span / high, high)
}

pub fn from_hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
    let part = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    [part(5.0), part(3.0), part(1.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_know_themselves_and_are_in_range() {
        for (i, p) in PRESETS.iter().enumerate() {
            let mut t = Theme { pictures: [Some("a.png".into()), None, None, None, None], ..Default::default() };
            t.apply(i);
            assert_eq!((t.preset(), t.pictures[0].as_deref()), (Some(i), Some("a.png")));
            assert_eq!(t.clone().tidy(), t, "{}", p.name);
            t.edge = 77;
            assert_eq!(t.preset(), p.kit.map(|_| i));
        }
    }

    #[test]
    fn a_kit_gives_the_corners_back() {
        let kits: Vec<usize> = (0..PRESETS.len()).filter(|i| PRESETS[*i].kit.is_some()).collect();
        assert_eq!(kits.len(), Kit::ALL.len());
        let mut t = Theme { round: 20, ..Default::default() };
        t.apply(1);
        assert_eq!((t.corner, t.round), (Corner::Round, 20));
        // From one to the other, with a change in between.
        t.apply(kits[0]);
        assert_eq!((t.corner, t.round), PRESETS[kits[0]].corners.unwrap());
        t.round = 5;
        t.apply(kits[1]);
        assert_eq!((t.corner, t.round), PRESETS[kits[1]].corners.unwrap());
        t.apply(0);
        assert_eq!((t.corner, t.round, t.kept), (Corner::Round, 20, None));
    }

    #[test]
    fn each_theme_remembers_its_own_picture() {
        let mut t = Theme::default();
        assert_eq!(t.art(), None);
        for (n, kit) in Kit::ALL.into_iter().enumerate() {
            t.apply(PRESETS.iter().position(|p| p.kit == Some(kit)).unwrap());
            assert_eq!((t.slot(), t.art(), t.spot()), (n + 1, Some(Art::Own(kit)), kit.spot()));
        }
        t.apply(11);
        t.pictures[2] = Some("b.png".into());
        t.centre(2);
        assert_eq!((t.art(), t.spot()), (Some(Art::File("b.png".into())), Spot::default()));
        t.apply(9);
        assert_eq!((t.slot(), t.art()), (0, None));
        t.apply(11);
        assert_eq!(t.art(), Some(Art::File("b.png".into())));
        t.pictures[2] = None;
        t.centre(2);
        assert_eq!((t.art(), t.spot()), (Some(Art::Own(Kit::Spider)), Kit::Spider.spot()));
    }

    #[test]
    fn colours_survive_the_sliders() {
        for rgb in [[0, 0, 0], [54, 16, 12], [9, 36, 26], [10, 18, 48], [40, 40, 40], [100, 0, 90]] {
            let (h, s, v) = to_hsv(rgb);
            assert_eq!(from_hsv(h, s, v), rgb);
            assert_eq!(unhex(&hex(rgb)), Some(rgb));
        }
        assert_eq!((unhex("#12345"), unhex("nothex"), unhex("")), (None, None, None));
    }

    #[test]
    fn nothing_gets_too_bright_to_read_on() {
        let t = Theme { tint: [255, 255, 255], cover: 0, blur: 900, round: 90, pen: 0, ..Default::default() }.tidy();
        assert_eq!((t.tint, t.cover, t.blur, t.round, t.pen), ([115, 115, 115], 15, 60, 42, 1));
        // The outline has nothing written on it.
        assert_eq!(t.line, [255; 3]);
    }

    #[test]
    fn cover_line_enforces_wcag_contrast_without_dulling_vivid_colours() {
        let max_tint_lum = relative_luminance(rgb([115, 115, 115]));
        let paper_lum = relative_luminance(rgb(PAPER));
        let lum_of = |c: [u8; 3]| relative_luminance(rgb(c));

        // Representative vivid colours remain untouched on dark islands.
        for sample in [
            (0.95, 0.18, 0.18), // red
            (0.18, 0.45, 0.95), // blue
            (0.15, 0.85, 0.40), // green
            (0.65, 0.20, 0.95), // purple
            (0.95, 0.55, 0.15), // orange
        ] {
            let out = cover_line(sample, false).unwrap();
            let expected = [
                (sample.0 * 255.0).round() as u8,
                (sample.1 * 255.0).round() as u8,
                (sample.2 * 255.0).round() as u8,
            ];
            assert_eq!(out, expected, "vivid colour should stay untouched: {sample:?}");
            let l = lum_of(out);
            assert!(contrast_ratio(1.0, 0.34 * l) >= 4.5, "white text contrast on black glow for {sample:?}");
            assert!(contrast_ratio(1.0, 0.34 * l + 0.66 * max_tint_lum) >= 3.0, "worst-case glow contrast for {sample:?}");
        }

        // Bright/pastel colours are gently capped so white text remains readable under full top glow.
        for bright in [(0.95, 0.95, 0.15), (0.15, 0.95, 0.95), (0.95, 0.75, 0.82)] {
            let out = cover_line(bright, false).unwrap();
            let l = lum_of(out);
            assert!(l <= DARK_MAX_LUM + 0.02, "bright colour too luminous: {bright:?} -> {out:?} (L={l})");
            assert!(contrast_ratio(1.0, 0.34 * l) >= 4.5, "white text AA contrast on black glow for {bright:?}");
            assert!(contrast_ratio(1.0, 0.34 * l + 0.66 * max_tint_lum) >= 3.0, "worst-case glow contrast for {bright:?}");
        }

        // Dark coloured covers are lifted so the outline stays clearly visible against black.
        for dark in [(0.06, 0.09, 0.22), (0.20, 0.04, 0.05)] {
            let out = cover_line(dark, false).unwrap();
            let l = lum_of(out);
            assert!(l >= DARK_MIN_LUM - 0.01, "dark colour too dim: {dark:?} -> {out:?} (L={l})");
            assert!(contrast_ratio(l, 0.0) >= 3.3, "outline contrast vs black for {dark:?} -> {out:?}");
        }

        // Paper islands deepen bright colours for crisp contrast against PAPER.
        for bright in [(0.95, 0.92, 0.30), (0.15, 0.95, 0.95), (0.15, 0.85, 0.40)] {
            let on_paper = cover_line(bright, true).unwrap();
            let l = lum_of(on_paper);
            assert!(contrast_ratio(paper_lum, l) >= 3.4, "paper contrast too low: {bright:?} -> {on_paper:?}");
        }

        // White, black, greyscale, low-saturation, and invalid floats keep theme's own line.
        for none_case in [
            (1.0, 1.0, 1.0),
            (0.0, 0.0, 0.0),
            (0.5, 0.5, 0.5),
            (0.92, 0.90, 0.90),
            (f32::NAN, 0.5, 0.2),
            (0.2, f32::INFINITY, 0.2),
        ] {
            assert_eq!(cover_line(none_case, false), None, "{none_case:?}");
            assert_eq!(cover_line(none_case, true), None, "{none_case:?} (paper)");
            assert_eq!(cover_tint(none_case, [0, 0, 0], COVER_TINT_DEFAULT, false), None, "tint {none_case:?}");
            assert_eq!(cover_tint(none_case, PAPER, COVER_TINT_DEFAULT, true), None, "paper tint {none_case:?}");
        }
    }

    #[test]
    fn cover_tint_interpolates_from_zero_to_solid_accent_and_falls_back() {
        assert_eq!(COVER_TINT_DEFAULT, 20);
        let red_sample = (0.95, 0.18, 0.18);
        let red_accent = cover_line(red_sample, false).unwrap();
        let black = [0, 0, 0];
        let slate = [30, 30, 33];

        // 0% keeps the original background unchanged.
        assert_eq!(cover_tint(red_sample, black, 0, false), None);
        assert_eq!(cover_tint(red_sample, slate, 0, false), None);
        assert_eq!(cover_tint(red_sample, PAPER, 0, true), None);

        // 20% applies a subtle album-derived tint while staying restrained.
        assert_eq!(cover_tint(red_sample, black, 20, false), Some([48, 9, 9]));
        let slate_20 = cover_tint(red_sample, slate, 20, false).unwrap();
        assert_ne!(slate_20, slate);
        assert_ne!(slate_20, red_accent);

        // 50% produces an equal midpoint blend between base and album accent.
        assert_eq!(cover_tint(red_sample, black, 50, false), Some([121, 23, 23]));
        let expected_mid = [
            ((slate[0] as f32 + red_accent[0] as f32) * 0.5).round() as u8,
            ((slate[1] as f32 + red_accent[1] as f32) * 0.5).round() as u8,
            ((slate[2] as f32 + red_accent[2] as f32) * 0.5).round() as u8,
        ];
        assert_eq!(cover_tint(red_sample, slate, 50, false), Some(expected_mid));

        // 100% produces the solid album-derived accent colour (and values > 100 clamp to 100).
        assert_eq!(cover_tint(red_sample, black, 100, false), Some(red_accent));
        assert_eq!(cover_tint(red_sample, slate, 100, false), Some(red_accent));
        assert_eq!(cover_tint(red_sample, slate, 150, false), Some(red_accent));

        // Paper themes interpolate smoothly from PAPER to the paper-adjusted accent.
        let paper_accent = cover_line(red_sample, true).unwrap();
        let paper_20 = cover_tint(red_sample, PAPER, 20, true).unwrap();
        let paper_50 = cover_tint(red_sample, PAPER, 50, true).unwrap();
        assert_ne!(paper_20, PAPER);
        assert_ne!(paper_20, paper_50);
        assert_eq!(cover_tint(red_sample, PAPER, 100, true), Some(paper_accent));
        // Red channel changes monotonically as intensity rises.
        assert!(paper_20[1] > paper_50[1] && paper_50[1] > paper_accent[1]);

        // Invalid, greyscale, white, black, and low-saturation covers return None.
        for none_case in [(1.0, 1.0, 1.0), (0.0, 0.0, 0.0), (0.5, 0.5, 0.5), (0.92, 0.90, 0.90), (f32::NAN, 0.2, 0.3)] {
            assert_eq!(cover_tint(none_case, black, 20, false), None);
            assert_eq!(cover_tint(none_case, PAPER, 100, true), None);
        }
    }

    #[test]
    fn old_glass_is_todays_glass() {
        let old = Theme { back: Back::Glass, tint: [16, 17, 22], cover: 42, blur: 26, vivid: 150, edge: 42, shine: 30, ..Default::default() };
        assert_eq!(old.clone().renewed().preset(), Some(1));
        // One that the user changed stays theirs.
        let own = Theme { blur: 20, ..old };
        assert_eq!(own.clone().renewed(), own);
    }
}
