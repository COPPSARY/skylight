//! Text shaped with `rustybuzz` and filled as outlines, so scripts such as
//! Khmer come out right. Behaves like the DirectWrite version.

use super::{Align, Style, FONT, KHMER};
use crate::render::{Brush, Dc};
use rustybuzz::{Direction, Face, Feature, UnicodeBuffer, Variation};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use tiny_skia::{FillRule, Mask, PathBuilder, Pixmap, Rect, Transform};
use ttf_parser::{GlyphId, Tag};
use unicode_bidi::BidiInfo;
use unicode_segmentation::UnicodeSegmentation;
use windows::core::{Error, Result};

const MAIN: usize = 0;
const OWN_KHMER: usize = 1;

/// Fonts tried before all others for characters the bundled ones lack.
const FIRST: [&str; 4] = ["Noto Sans", "Noto Sans CJK SC", "Noto Color Emoji", "DejaVu Sans"];

struct Fonts {
    /// Loaded faces. Font files are few and stay for the whole run.
    faces: Vec<Face<'static>>,
    /// The face for a character, once looked up.
    known: HashMap<char, usize>,
    ids: HashMap<fontdb::ID, usize>,
    /// The bold of a chosen font that has it in a file of its own.
    bold: Option<usize>,
    system: OnceCell<fontdb::Database>,
}

impl Fonts {
    fn load(&mut self, id: fontdb::ID) -> Option<usize> {
        if let Some(at) = self.ids.get(&id) {
            return Some(*at);
        }
        let (data, index) = self.system.get()?.with_face_data(id, |data, index| (data.to_vec(), index))?;
        let face = Face::from_slice(data.leak(), index)?;
        self.faces.push(face);
        self.ids.insert(id, self.faces.len() - 1);
        Some(self.faces.len() - 1)
    }

    fn database(&self) -> &fontdb::Database {
        self.system.get_or_init(|| {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            db
        })
    }

    /// The face that has a glyph for `c`, or the main one.
    fn face_for(&mut self, c: char) -> usize {
        if self.faces[MAIN].glyph_index(c).is_some() {
            return MAIN;
        }
        if ('\u{1780}'..='\u{17ff}').contains(&c) || ('\u{19e0}'..='\u{19ff}').contains(&c) {
            return OWN_KHMER;
        }
        if let Some(at) = self.known.get(&c) {
            return *at;
        }
        let db = self.database();
        let covers = |id: fontdb::ID| {
            db.with_face_data(id, |data, index| {
                ttf_parser::Face::parse(data, index).is_ok_and(|f| f.glyph_index(c).is_some())
            }) == Some(true)
        };
        let named = |name: &str| {
            db.faces()
                .filter(|f| f.families.iter().any(|x| x.0 == name))
                .min_by_key(|f| (f.style != fontdb::Style::Normal, f.weight.0.abs_diff(500)))
                .map(|f| f.id)
        };
        // Pictures first for the symbols that are meant to be pictures.
        let pictures = (c >= '\u{1f000}').then(|| named("Noto Color Emoji")).flatten();
        let first: [&str; 4] = if crate::i18n::current().code == "ja" {
            ["Noto Sans", "Noto Sans CJK JP", "Noto Color Emoji", "DejaVu Sans"]
        } else {
            FIRST
        };
        let found = pictures
            .filter(|id| covers(*id))
            .or_else(|| first.iter().filter_map(|n| named(n)).find(|id| covers(*id)))
            .or_else(|| db.faces().map(|f| f.id).find(|id| covers(*id)));
        let at = found.and_then(|id| self.load(id)).unwrap_or(MAIN);
        self.known.insert(c, at);
        at
    }
}

struct Glyph {
    face: usize,
    id: u16,
    x: f32,
    y: f32,
}

/// One shaped line.
#[derive(Default)]
struct Line {
    glyphs: Vec<Glyph>,
    width: f32,
}

pub struct Text {
    fonts: RefCell<Fonts>,
}

fn failed() -> Error {
    Error::new("the bundled font cannot be read")
}

fn variations(s: Style) -> [Variation; 2] {
    [
        Variation { tag: Tag::from_bytes(b"wght"), value: s.weight },
        Variation { tag: Tag::from_bytes(b"opsz"), value: s.size.clamp(14.0, 32.0) },
    ]
}

/// Characters that belong to whatever came before them.
fn sticks(c: char) -> bool {
    matches!(c, '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{300}'..='\u{36f}' | '\u{1f3fb}'..='\u{1f3ff}')
}

impl Text {
    /// `family` overrides the bundled font with an installed one.
    pub fn new(family: Option<&str>) -> Result<Self> {
        let mut fonts = Fonts {
            faces: vec![Face::from_slice(FONT, 0).ok_or_else(failed)?, Face::from_slice(KHMER, 0).ok_or_else(failed)?],
            known: HashMap::new(),
            ids: HashMap::new(),
            bold: None,
            system: OnceCell::new(),
        };
        if let Some(name) = family {
            let query = fontdb::Query { families: &[fontdb::Family::Name(name)], ..Default::default() };
            let regular = fonts.database().query(&query);
            let chosen = regular.and_then(|id| fonts.load(id));
            if let Some(at) = chosen {
                fonts.faces.swap(MAIN, at);
                fonts.ids.clear();
                fonts.faces.truncate(OWN_KHMER + 1);
                let heavy = fontdb::Query { weight: fontdb::Weight::BOLD, ..query };
                let bold = fonts.database().query(&heavy).filter(|id| regular != Some(*id));
                fonts.bold = bold.and_then(|id| fonts.load(id));
            }
        }
        Ok(Self { fonts: RefCell::new(fonts) })
    }

    fn shape(&self, text: &str, s: Style) -> Line {
        let mut line = Line::default();
        if text.is_empty() {
            return line;
        }
        let mut fonts = self.fonts.borrow_mut();
        // Equal-width digits keep timers from jittering.
        let clock = text.chars().all(|c| c.is_ascii_digit() || ":-%".contains(c));
        let digits = [Feature::new(Tag::from_bytes(b"tnum"), 1, ..)];
        let features: &[Feature] = if clock { &digits } else { &[] };
        let bidi = BidiInfo::new(text, None);
        for paragraph in &bidi.paragraphs {
            let (levels, runs) = bidi.visual_runs(paragraph, paragraph.range.clone());
            for run in runs {
                let backwards = levels[run.start].is_rtl();
                // Pieces of the run that one face can draw.
                let mut pieces: Vec<(usize, usize, usize)> = vec![];
                for (i, c) in text[run.clone()].char_indices() {
                    let face = match pieces.last() {
                        Some(last) if sticks(c) || c == ' ' => last.0,
                        _ => fonts.face_for(c),
                    };
                    let (from, to) = (run.start + i, run.start + i + c.len_utf8());
                    match pieces.last_mut() {
                        Some(last) if last.0 == face => last.2 = to,
                        _ => pieces.push((face, from, to)),
                    }
                }
                if backwards {
                    pieces.reverse();
                }
                for (at, from, to) in pieces {
                    let at = match fonts.bold {
                        Some(bold) if at == MAIN && s.weight >= 600.0 => bold,
                        _ => at,
                    };
                    let mut face = fonts.faces[at].clone();
                    face.set_variations(&variations(s));
                    let scale = s.size / face.units_per_em() as f32;
                    let mut buffer = UnicodeBuffer::new();
                    buffer.push_str(&text[from..to]);
                    buffer.set_direction(if backwards { Direction::RightToLeft } else { Direction::LeftToRight });
                    buffer.guess_segment_properties();
                    let shaped = rustybuzz::shape(&face, features, buffer);
                    for (g, p) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                        line.glyphs.push(Glyph {
                            face: at,
                            id: g.glyph_id as u16,
                            x: line.width + p.x_offset as f32 * scale,
                            y: -p.y_offset as f32 * scale,
                        });
                        line.width += p.x_advance as f32 * scale;
                    }
                }
            }
        }
        line
    }

    /// Ascent and full height of a line.
    fn metrics(&self, s: Style) -> (f32, f32) {
        let fonts = self.fonts.borrow();
        let face = &fonts.faces[MAIN];
        let scale = s.size / face.units_per_em() as f32;
        let ascent = face.ascender() as f32 * scale;
        let height = ascent + (face.line_gap() as f32 - face.descender() as f32) * scale;
        (ascent, height)
    }

    /// Shaped line, cut with an ellipsis if it is wider than `width`.
    fn trimmed(&self, text: &str, s: Style, width: f32) -> Line {
        let whole = self.shape(text, s);
        if whole.width <= width + 0.5 {
            return whole;
        }
        let cuts: Vec<usize> = text.grapheme_indices(true).map(|g| g.0).collect();
        let cut = |n: usize| self.shape(&format!("{}\u{2026}", &text[..cuts[n]]), s);
        // The longest start that still fits.
        let (mut low, mut high) = (0, cuts.len().saturating_sub(1));
        while low < high {
            let mid = (low + high + 1) / 2;
            if cut(mid).width <= width { low = mid } else { high = mid - 1 }
        }
        cut(low)
    }

    /// Breaks `text` into the lines it takes at this width.
    fn broken<'a>(&self, text: &'a str, s: Style, width: f32) -> Vec<&'a str> {
        let mut lines = vec![];
        let (mut start, mut end, mut long) = (0, 0, 0.0);
        for (stop, kind) in unicode_linebreak::linebreaks(text) {
            let part = &text[end..stop];
            let bare = self.shape(part.trim_end(), s).width;
            if long + bare > width && end > start {
                lines.push(&text[start..end]);
                (start, long) = (end, 0.0);
            }
            if bare > width {
                // One word longer than a line breaks between letters.
                for (i, letter) in part.grapheme_indices(true) {
                    let w = self.shape(letter, s).width;
                    if long + w > width && end + i > start {
                        lines.push(&text[start..end + i]);
                        (start, long) = (end + i, 0.0);
                    }
                    long += w;
                }
            } else {
                long += self.shape(part, s).width;
            }
            end = stop;
            let forced = kind == unicode_linebreak::BreakOpportunity::Mandatory;
            if forced && (stop < text.len() || text.ends_with('\n')) {
                lines.push(&text[start..stop]);
                (start, long) = (stop, 0.0);
            }
        }
        if start < text.len() || lines.is_empty() {
            lines.push(&text[start..]);
        }
        lines.into_iter().map(|l| l.trim_end()).collect()
    }

    /// Fills one line. `(x, y)` is the start of its baseline.
    fn paint(&self, dc: &Dc, line: &Line, s: Style, (x, y): (f32, f32), brush: &Brush, mask: Option<&Mask>) {
        let fonts = self.fonts.borrow();
        let mut face: Option<(usize, Face)> = None;
        for g in &line.glyphs {
            if face.as_ref().is_none_or(|f| f.0 != g.face) {
                let mut new = fonts.faces[g.face].clone();
                new.set_variations(&variations(s));
                face = Some((g.face, new));
            }
            let Some((_, face)) = &face else { continue };
            let scale = s.size / face.units_per_em() as f32;
            let mut outline = Outline(PathBuilder::new());
            let at = Transform::from_translate(x + g.x, y + g.y);
            if face.outline_glyph(GlyphId(g.id), &mut outline).is_some() {
                if let Some(path) = outline.0.finish() {
                    let at = at.pre_scale(scale, -scale);
                    dc.fill(&path, &brush.paint(at), FillRule::Winding, at, mask);
                }
            } else if let Some(image) = face.glyph_raster_image(GlyphId(g.id), u16::MAX) {
                // Colour pictures, such as emoji.
                let Ok(picture) = Pixmap::decode_png(image.data) else { continue };
                let scale = s.size / image.pixels_per_em as f32;
                let top = -(image.y as f32 + image.height as f32) * scale;
                let place = at.pre_translate(image.x as f32 * scale, top).pre_scale(scale, scale);
                dc.picture(picture.as_ref(), place, mask);
            }
        }
    }

    /// Where a line starts inside a box `width` wide.
    fn begin(line: &Line, s: Style, width: f32) -> f32 {
        match s.align {
            Align::Left => 0.0,
            Align::Center => (width - line.width) / 2.0,
            Align::Right => width - line.width,
        }
    }

    /// A clip for the box, in the pixels of the surface.
    fn clip(dc: &Dc, (x, y, w, h): (f32, f32, f32, f32)) -> Option<Mask> {
        let (width, height) = dc.size();
        let mut mask = Mask::new(width, height)?;
        let path = PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?);
        mask.fill_path(&path, FillRule::Winding, true, dc.transform());
        Some(mask)
    }

    /// Width of `text` on one line, without spaces at its end.
    pub fn width(&self, text: &str, s: Style) -> Result<f32> {
        Ok(self.shape(text.trim_end(), s).width)
    }

    /// How many lines `text` needs at this width.
    pub fn lines(&self, text: &str, s: Style, width: f32) -> Result<u32> {
        Ok(self.broken(text, s, width).len() as u32)
    }

    /// Height of `text` over as many lines as it needs.
    pub fn height(&self, text: &str, s: Style, width: f32) -> Result<f32> {
        Ok(self.broken(text, s, width).len() as f32 * self.metrics(s).1)
    }

    /// Height of each of the lines that `height` adds up.
    pub fn line_heights(&self, text: &str, s: Style, width: f32) -> Result<Vec<f32>> {
        Ok(vec![self.metrics(s).1; self.broken(text, s, width).len()])
    }

    /// Draws over several lines from the top of the box, trimmed to fit it.
    pub fn wrap(&self, dc: &Dc, text: &str, s: Style, area: (f32, f32, f32, f32), brush: &Brush) -> Result<()> {
        let (x, y, w, h) = area;
        let (ascent, height) = self.metrics(s);
        let lines = self.broken(text, s, w);
        let fit = ((h + 1.0) / height).floor().max(1.0) as usize;
        for (i, text) in lines.iter().take(fit).enumerate() {
            // More text than room is shown by an ellipsis.
            let line = if i + 1 == fit && lines.len() > fit {
                self.trimmed(&format!("{text}\u{2026}"), s, w)
            } else {
                self.shape(text, s)
            };
            let at = (x + Self::begin(&line, s, w), y + ascent + i as f32 * height);
            self.paint(dc, &line, s, at, brush, None);
        }
        Ok(())
    }

    /// Part of a long text, starting `from` DIPs down, cut to the box.
    pub fn page(
        &self, dc: &Dc, text: &str, s: Style, area: (f32, f32, f32, f32), from: f32, brush: &Brush,
    ) -> Result<()> {
        let (x, y, w, h) = area;
        let (ascent, height) = self.metrics(s);
        let mask = Self::clip(dc, area);
        for (i, text) in self.broken(text, s, w).iter().enumerate() {
            let top = i as f32 * height - from;
            if top + height < 0.0 || top > h {
                continue;
            }
            let line = self.shape(text, s);
            let at = (x + Self::begin(&line, s, w), y + top + ascent);
            self.paint(dc, &line, s, at, brush, mask.as_ref());
        }
        Ok(())
    }

    /// `s`, made up to a quarter smaller if that keeps `text` in one piece.
    pub fn fit(&self, text: &str, s: Style, width: f32) -> Result<Style> {
        let shrink = (width / self.shape(text, s).width.max(1.0) * 0.99).clamp(0.75, 1.0);
        Ok(Style { size: s.size * shrink, ..s })
    }

    /// One line, vertically centred in the box `(x, y, width, height)`.
    pub fn draw(&self, dc: &Dc, text: &str, s: Style, (x, y, w, h): (f32, f32, f32, f32), brush: &Brush) -> Result<()> {
        if w <= 0.0 {
            return Ok(());
        }
        let line = self.trimmed(text, s, w);
        let (ascent, height) = self.metrics(s);
        // A box too narrow even for the ellipsis shows nothing outside it.
        let mask = (line.width > w + 0.5).then(|| Self::clip(dc, (x, y, w, h))).flatten();
        let at = (x + Self::begin(&line, s, w), y + (h - height) / 2.0 + ascent);
        self.paint(dc, &line, s, at, brush, mask.as_ref());
        Ok(())
    }
}

/// Collects a glyph's outline.
struct Outline(PathBuilder);

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::text::style;

    #[test]
    fn measures_wraps_and_trims() {
        let t = Text::new(None).unwrap();
        let s = style(14.0, 500.0, Align::Left);
        let words = "one two three four five six seven eight nine ten";
        assert!(t.width(words, s).unwrap() > 200.0);
        assert!(t.lines(words, s, 100.0).unwrap() >= 3);
        assert_eq!(t.lines("a\nb", s, 400.0).unwrap(), 2);
        assert!(t.trimmed(words, s, 90.0).width <= 90.0);
        // A word longer than the line still breaks.
        assert!(t.lines(&"x".repeat(100), s, 100.0).unwrap() > 1);
        // Khmer is in the bundled fonts.
        assert!(t.shape("\u{1781}\u{17d2}\u{1798}\u{17c2}\u{179a}", s).glyphs.iter().all(|g| g.id != 0));
    }

    #[test]
    fn khmer_fits_its_buttons_and_breaks_between_words() {
        let t = Text::new(None).unwrap();
        let s = style(13.0, 560.0, Align::Left);
        let mut tight = vec![];
        for (en, own) in crate::i18n::khmer_words() {
            // One of them ends a line, which has no glyph.
            let own = own.trim_end();
            let line = t.shape(own, s);
            assert!(line.glyphs.iter().all(|g| g.id != 0), "no glyph: {own}");
            // Buttons are made as wide as this says, and have some room beside it.
            let (real, guess) = (line.width, crate::settings::units(own) * 7.1 + 16.0);
            if real > guess {
                tight.push(format!("{en}: {own} is {real}, not {guess}"));
            }
        }
        assert!(tight.is_empty(), "{}", tight.join("\n"));
        // Nothing is drawn where a line may break, and it breaks there.
        let (one, two) = ("\u{1780}\u{17b6}\u{179a}", "\u{1797}\u{17b6}\u{179f}\u{17b6}");
        let both = format!("{one}\u{200b}{two}");
        let width = t.width(&format!("{one}{two}"), s).unwrap();
        assert!((t.width(&both, s).unwrap() - width).abs() < 0.1);
        assert_eq!(t.broken(&both, s, width - 2.0), [format!("{one}\u{200b}").as_str(), two]);
    }

    #[test]
    fn heavier_text_is_wider() {
        let t = Text::new(None).unwrap();
        let width = |weight| t.width("Island", style(20.0, weight, Align::Left)).unwrap();
        assert!(width(800.0) > width(300.0));
    }
}
