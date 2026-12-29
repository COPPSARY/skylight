//! What the dock is made of: the material of Skylight's island, so that both look
//! like one, or glass of its own.

use crate::motion::Rgb;
use serde_json::Value;

/// How far a cut corner reaches along each side, for a round one of 1. Like this
/// the cut touches the curve in its middle, and what fits beside one fits beside
/// the other.
pub const CUT: f32 = 0.586;
/// The colour over what is behind a pane of the dock's own glass with words on it.
const OWN: [f32; 2] = [0.15, 0.965];
/// Colours below white words are no brighter than this, or small ones get lost.
const BRIGHT: f32 = 0.30;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Corner {
    #[default]
    Round,
    /// Straight across.
    Cut,
    /// The upper left and lower right one straight across, and the others square.
    Slash,
    Backslash,
    Sharp,
    /// Pointed ends.
    Hex,
    /// Square, with lines only at both ends.
    Bracket,
}

impl Corner {
    fn read(name: &str) -> Self {
        match name {
            "cut" => Self::Cut,
            "slash" => Self::Slash,
            "backslash" => Self::Backslash,
            "sharp" => Self::Sharp,
            "hex" => Self::Hex,
            "bracket" => Self::Bracket,
            _ => Self::Round,
        }
    }

    /// How far the upper left and lower right corners are cut, and the two others,
    /// for a round corner of 1. None stays square.
    pub fn cuts(self) -> (Option<f32>, Option<f32>) {
        match self {
            Self::Round | Self::Sharp | Self::Bracket => (None, None),
            Self::Cut => (Some(CUT), Some(CUT)),
            Self::Slash => (Some(CUT), None),
            Self::Backslash => (None, Some(CUT)),
            // Here round is half the height, whatever the theme says.
            Self::Hex => (Some(1.0), Some(1.0)),
        }
    }
}

/// The material of the island, as Skylight tells it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skin {
    /// Otherwise one colour. The dock leaves pictures to the island, as nobody could
    /// make out icons on them, and takes their colour.
    pub glass: bool,
    pub tint: Rgb,
    /// How much of the colour covers the glass, and how strong the outline and the
    /// light from above are, from 0 to 1.
    pub cover: f32,
    pub edge: f32,
    pub shine: f32,
    /// In DIPs.
    pub blur: f32,
    pub vivid: f32,
    pub line: Rgb,
    pub pen: f32,
    pub corner: Corner,
    pub round: f32,
    /// White, with dark words.
    pub paper: bool,
}

impl Skin {
    /// None for what is not a theme.
    pub fn read(v: &Value) -> Option<Self> {
        let number = |what: &str, high: f32| v[what].as_f64().map(|n| (n as f32).clamp(0.0, high));
        let part = |what| number(what, 100.0).map(|n| n / 100.0);
        Some(Self {
            glass: v["back"].as_str()? == "glass",
            tint: rgb(v["tint"].as_str()?)?,
            line: rgb(v["line"].as_str()?)?,
            cover: part("cover")?, edge: part("edge")?, shine: part("shine")?,
            blur: number("blur", 60.0)?, vivid: number("vivid", 200.0)? / 100.0,
            pen: number("pen", 4.0)?.max(1.0),
            corner: Corner::read(v["corner"].as_str()?), round: number("round", 60.0)?,
            paper: v["paper"].as_bool()?,
        })
    }
}

impl Skin {
    /// The colour for what is switched on, if the outline has one that is worth it.
    pub fn accent(&self) -> Option<Rgb> {
        let (r, g, b) = self.line;
        let strong = r.max(g).max(b) - r.min(g).min(b) > 0.25;
        strong.then(|| if self.paper { dimmed(self.line, 0.5) } else { self.line })
    }
}

/// What a pane looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// From 0 for clear to 1 for hardly see-through. Only for the dock's own glass.
    pub frost: f32,
    /// Words are on it, which have to be readable over anything.
    pub words: bool,
    /// Windows was told not to show anything see-through.
    pub solid: bool,
    /// Whether what is on it is white, for panes that belong together. Otherwise it
    /// goes by what is behind.
    pub dark: Option<bool>,
    /// Like the island, if that is wanted and known.
    pub skin: Option<Skin>,
}

impl Look {
    /// Nothing of what is behind can be seen, so nobody has to look at it.
    pub fn flat(&self) -> bool {
        self.skin.is_some_and(|s| !s.glass || self.solid)
    }

    /// Whether white can be read on it, where that does not depend on what is behind.
    pub fn sure(&self) -> Option<bool> {
        self.skin.map(|s| !s.paper).or(self.dark)
    }

    /// The colour over what is behind.
    pub fn tint(&self, dark: bool) -> Rgb {
        match self.skin {
            Some(s) if self.words && dark => dimmed(s.tint, BRIGHT),
            Some(s) => s.tint,
            None => {
                let v = if self.words { OWN[!dark as usize] } else if dark { 0.085 } else { 0.965 };
                (v, v, v + 0.015)
            }
        }
    }

    pub fn corner(&self) -> Corner {
        self.skin.map_or(Corner::Round, |s| s.corner)
    }

    /// More air at the ends of something `high`, in DIPs, so that what is there stays
    /// clear of the corners.
    pub fn pad(&self, high: f32) -> f32 {
        let Some(s) = self.skin else { return 0.0 };
        let round = s.round.min(high / 2.0);
        match s.corner {
            Corner::Round => (round - 16.0).max(0.0) * 0.6,
            Corner::Hex => high * 0.26,
            Corner::Cut | Corner::Slash | Corner::Backslash => round * 0.2,
            Corner::Sharp | Corner::Bracket => 1.0,
        }
    }
}

fn rgb(text: &str) -> Option<Rgb> {
    let n = u32::from_str_radix(text.strip_prefix('#').filter(|t| t.len() == 6)?, 16).ok()?;
    let part = |by: u32| (n >> by & 255) as f32 / 255.0;
    Some((part(16), part(8), part(0)))
}

fn light(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// The grey that is as bright as a colour is to the eye.
pub fn bright((r, g, b): Rgb) -> f32 {
    let v = 0.2126 * light(r) + 0.7152 * light(g) + 0.0722 * light(b);
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// The same colour, but no brighter than `most`.
fn dimmed(c: Rgb, most: f32) -> Rgb {
    let part = (most / bright(c).max(0.001)).min(1.0);
    (c.0 * part, c.1 * part, c.2 * part)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    /// The colours of all themes that come with Skylight, as they are told.
    pub fn themes() -> Vec<Skin> {
        [
            ("solid", "#000000", 100, 0, 100, 13, 0, "#ffffff", 1, "round"), ("glass", "#101116", 34, 9, 150, 50, 40, "#ffffff", 1, "round"),
            ("glass", "#1e222a", 56, 30, 125, 34, 24, "#ffffff", 1, "round"), ("glass", "#000000", 18, 3, 120, 62, 48, "#ffffff", 1, "round"),
            ("solid", "#1e1e21", 100, 0, 100, 16, 10, "#ffffff", 1, "round"), ("solid", "#0a1230", 100, 0, 100, 20, 16, "#ffffff", 1, "round"),
            ("solid", "#260e34", 100, 0, 100, 20, 16, "#ffffff", 1, "round"), ("solid", "#09241a", 100, 0, 100, 20, 16, "#ffffff", 1, "round"),
            ("solid", "#36100c", 100, 0, 100, 20, 16, "#ffffff", 1, "round"), ("picture", "#000000", 38, 0, 100, 24, 0, "#ffffff", 1, "round"),
            ("picture", "#240d03", 60, 0, 125, 100, 0, "#fcee0a", 2, "cut"), ("picture", "#060312", 48, 0, 120, 100, 0, "#ff243c", 2, "slash"),
            ("picture", "#040e05", 54, 0, 115, 100, 0, "#a8ff20", 2, "cut"), ("solid", "#620a16", 100, 0, 100, 70, 22, "#ffcd6e", 1, "round"),
            ("solid", "#fffafa", 100, 0, 100, 100, 0, "#da1028", 3, "round"), ("solid", "#fffafa", 100, 0, 100, 100, 0, "#84b2ec", 3, "round"),
            // The brightest that can be made, and one right through.
            ("glass", "#737373", 15, 0, 200, 0, 0, "#ffffff", 1, "hex"), ("glass", "#00a000", 100, 60, 0, 100, 100, "#ffffff", 4, "bracket"),
        ].into_iter().map(|(back, tint, cover, blur, vivid, edge, shine, line, pen, corner)| {
            Skin::read(&json!({
                "back": back, "tint": tint, "cover": cover, "blur": blur, "vivid": vivid, "edge": edge, "shine": shine,
                "line": line, "pen": pen, "corner": corner, "round": 42, "paper": tint == "#fffafa",
            })).unwrap()
        }).collect()
    }

    #[test]
    fn a_theme_is_understood_and_nonsense_is_not() {
        let all = themes();
        assert_eq!((all[1].glass, all[1].cover, all[1].vivid, all[1].blur), (true, 0.34, 1.5, 9.0));
        assert_eq!((all[10].glass, all[10].corner, all[10].pen), (false, Corner::Cut, 2.0));
        assert_eq!((all[0].accent(), all[10].accent()), (None, Some(all[10].line)));
        assert!(bright(all[15].accent().unwrap()) < 0.55, "to be seen on white");
        for odd in [json!(null), json!({}), json!({ "back": "glass" }), json!([1])] {
            assert!(Skin::read(&odd).is_none());
        }
        assert_eq!((rgb("#ff8000"), rgb("ff8000"), rgb("#ff80"), rgb("#zz8000")), (Some((1.0, 128.0 / 255.0, 0.0)), None, None, None));
    }

    #[test]
    fn a_colour_is_as_bright_as_its_grey() {
        for v in [0.0, 0.2, 0.5, 1.0] {
            assert!((bright((v, v, v)) - v).abs() < 0.002);
        }
        assert!(bright((0.0, 1.0, 0.0)) > bright((0.0, 0.0, 1.0)));
        assert!((bright(dimmed((0.0, 0.9, 0.2), 0.3)) - 0.3).abs() < 0.04);
        assert_eq!(dimmed((0.1, 0.0, 0.0), 0.3), (0.1, 0.0, 0.0));
    }

    #[test]
    fn only_what_is_seen_through_is_looked_at() {
        let look = |skin| Look { frost: 0.5, words: false, solid: false, dark: None, skin };
        assert!(!look(None).flat() && look(None).sure().is_none());
        for s in themes() {
            assert_eq!(look(Some(s)).flat(), !s.glass);
            assert_eq!(look(Some(s)).sure(), Some(!s.paper));
            assert!((0.0..16.0).contains(&look(Some(s)).pad(48.0)));
        }
    }
}
