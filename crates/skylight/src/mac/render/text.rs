//! Text in the bundled UI font, drawn with Core Text, with system fallback for
//! other scripts.

use super::{Align, Style, FONT, KHMER};
use skylight_mac::cf::{self, Owned};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, ID2D1SolidColorBrush};

/// Size, weight and whether digits are all as wide.
type Key = (u32, u32, bool);

pub struct Text {
    /// An installed family that takes the place of the bundled font.
    family: Option<String>,
    bundled: Owned,
    khmer: Owned,
    fonts: RefCell<HashMap<Key, Owned>>,
}

fn descriptor(bytes: &[u8]) -> Result<Owned> {
    let made = unsafe {
        let data = Owned(cf::CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize));
        cf::CTFontManagerCreateFontDescriptorFromData(data.0)
    };
    Owned::new(made).ok_or_else(|| windows::core::Error::new("the bundled font is broken"))
}

fn units(text: &str) -> isize {
    text.encode_utf16().count() as isize
}

/// Text ready to be measured and drawn.
fn attributed(text: &str, font: &Owned) -> Owned {
    let text = cf::string(text);
    unsafe {
        let attributes = cf::dictionary(&[
            (cf::kCTFontAttributeName, font.0),
            (cf::kCTForegroundColorFromContextAttributeName, cf::kCFBooleanTrue),
        ]);
        Owned(cf::CFAttributedStringCreate(std::ptr::null(), text.0, attributes.0))
    }
}

struct Line {
    line: Owned,
    width: f64,
}

fn measure(line: Owned) -> Line {
    let width = unsafe {
        let none = std::ptr::null_mut();
        cf::CTLineGetTypographicBounds(line.0, none, none, none) - cf::CTLineGetTrailingWhitespaceWidth(line.0)
    };
    Line { line, width: width.max(0.0) }
}

fn single(text: &str, font: &Owned) -> Line {
    let text = attributed(text, font);
    measure(Owned(unsafe { cf::CTLineCreateWithAttributedString(text.0) }))
}

/// `line` cut with an ellipsis to fit into `width`.
fn cut(line: Line, font: &Owned, width: f64) -> Line {
    if line.width <= width + 0.5 {
        return line;
    }
    let dots = single("\u{2026}", font);
    let short = unsafe { cf::CTLineCreateTruncatedLine(line.line.0, width, 1, dots.line.0) };
    Owned::new(short).map_or(dots, measure)
}

/// Height above and below the baseline, and between lines.
fn metrics(font: &Owned) -> (f64, f64, f64) {
    unsafe { (cf::CTFontGetAscent(font.0), cf::CTFontGetDescent(font.0), cf::CTFontGetLeading(font.0)) }
}

fn step(font: &Owned) -> f64 {
    let (up, down, gap) = metrics(font);
    up + down + gap
}

/// The stretches of `text`, in UTF-16 units, that fill lines of `width`.
fn breaks(text: &str, font: &Owned, width: f64) -> Vec<(isize, isize)> {
    let all = units(text);
    let text = attributed(text, font);
    let setter = Owned(unsafe { cf::CTTypesetterCreateWithAttributedString(text.0) });
    let (mut from, mut lines) = (0, vec![]);
    while from < all {
        let long = unsafe { cf::CTTypesetterSuggestLineBreak(setter.0, from, width.max(1.0)) }.max(1);
        lines.push((from, long.min(all - from)));
        from += long;
    }
    lines
}

fn part(text: &[u16], (from, long): (isize, isize)) -> String {
    String::from_utf16_lossy(&text[from as usize..(from + long) as usize]).trim_end_matches(['\n', '\r']).into()
}

/// Draws with the left end of the baseline at `(x, y)`.
fn put(dc: &ID2D1DeviceContext, line: &Line, x: f64, y: f64, brush: &ID2D1SolidColorBrush) {
    let c = dc.context();
    let k = brush.color();
    unsafe {
        cf::CGContextSaveGState(c);
        cf::CGContextSetRGBFillColor(c, k.r as f64, k.g as f64, k.b as f64, k.a as f64);
        // The bitmap counts downward, and letters would stand on their heads.
        cf::CGContextSetTextMatrix(c, cf::CGAffineTransform { d: -1.0, ..cf::IDENTITY });
        cf::CGContextSetTextPosition(c, x, y);
        cf::CTLineDraw(line.line.0, c);
        cf::CGContextRestoreGState(c);
    }
}

fn clip(dc: &ID2D1DeviceContext, (x, y, w, h): (f32, f32, f32, f32), draw: impl FnOnce()) {
    let c = dc.context();
    unsafe {
        cf::CGContextSaveGState(c);
        cf::CGContextClipToRect(c, cf::rect(x as f64, y as f64, w.max(0.0) as f64, h.max(0.0) as f64));
        draw();
        cf::CGContextRestoreGState(c);
    }
}

fn start(s: Style, x: f64, width: f64, line: f64) -> f64 {
    match s.align {
        Align::Left => x,
        Align::Center => x + (width - line) / 2.0,
        Align::Right => x + width - line,
    }
}

impl Text {
    /// `family` overrides the bundled font with an installed one.
    pub fn new(family: Option<&str>) -> Result<Self> {
        Ok(Self {
            family: family.map(str::to_owned),
            bundled: descriptor(FONT)?,
            khmer: descriptor(KHMER)?,
            fonts: RefCell::default(),
        })
    }

    fn font(&self, s: Style, clock: bool) -> Owned {
        let key = ((s.size * 100.0) as u32, s.weight as u32, clock);
        self.fonts.borrow_mut().entry(key).or_insert_with(|| self.make(s, clock)).clone()
    }

    fn make(&self, s: Style, clock: bool) -> Owned {
        unsafe {
            let mut extra = vec![];
            let khmer = cf::array(&[self.khmer.0]);
            extra.push((cf::kCTFontCascadeListAttribute, khmer.0));
            // Keeps what the pairs point at alive until they are used.
            let mut kept = vec![];
            if let Some(family) = &self.family {
                let weight = match s.weight as u32 {
                    0..=350 => -0.4,
                    351..=450 => 0.0,
                    451..=550 => 0.23,
                    551..=650 => 0.3,
                    _ => 0.4,
                };
                let weight = cf::float(weight);
                let traits = cf::dictionary(&[(cf::kCTFontWeightTrait, weight.0)]);
                let name = cf::string(family);
                extra.push((cf::kCTFontTraitsAttribute, traits.0));
                extra.push((cf::kCTFontFamilyNameAttribute, name.0));
                kept.extend([weight, traits, name]);
            } else {
                let axis = |tag: &[u8; 4]| cf::integer(u32::from_be_bytes(*tag) as i64);
                let (wght, opsz) = (axis(b"wght"), axis(b"opsz"));
                let weight = cf::float(s.weight as f64);
                let size = cf::float(s.size.clamp(14.0, 32.0) as f64);
                let axes = cf::dictionary(&[(wght.0, weight.0), (opsz.0, size.0)]);
                extra.push((cf::kCTFontVariationAttribute, axes.0));
                kept.extend([wght, opsz, weight, size, axes]);
            }
            // Equal-width digits keep timers from jittering.
            if clock {
                let (kind, choice) = (cf::integer(6), cf::integer(0));
                let feature = cf::dictionary(&[
                    (cf::kCTFontFeatureTypeIdentifierKey, kind.0),
                    (cf::kCTFontFeatureSelectorIdentifierKey, choice.0),
                ]);
                let features = cf::array(&[feature.0]);
                extra.push((cf::kCTFontFeatureSettingsAttribute, features.0));
                kept.extend([kind, choice, feature, features]);
            }
            let extra = cf::dictionary(&extra);
            let wanted = if self.family.is_some() {
                Owned(cf::CTFontDescriptorCreateWithAttributes(extra.0))
            } else {
                Owned(cf::CTFontDescriptorCreateCopyWithAttributes(self.bundled.0, extra.0))
            };
            Owned(cf::CTFontCreateWithFontDescriptor(wanted.0, s.size as f64, std::ptr::null()))
        }
    }

    fn line(&self, text: &str, s: Style) -> (Line, Owned) {
        let clock = text.chars().all(|c| c.is_ascii_digit() || ":-%".contains(c));
        let font = self.font(s, clock);
        (single(text, &font), font)
    }

    /// Width of `text` on one line.
    pub fn width(&self, text: &str, s: Style) -> Result<f32> {
        Ok(self.line(text, s).0.width as f32)
    }

    /// How many lines `text` needs at this width.
    pub fn lines(&self, text: &str, s: Style, width: f32) -> Result<u32> {
        let font = self.font(s, false);
        Ok(breaks(text, &font, width as f64).len().max(1) as u32)
    }

    /// Height of `text` over as many lines as it needs.
    pub fn height(&self, text: &str, s: Style, width: f32) -> Result<f32> {
        let font = self.font(s, false);
        Ok((breaks(text, &font, width as f64).len().max(1) as f64 * step(&font)) as f32)
    }

    /// Height of each of the lines that `height` adds up.
    pub fn line_heights(&self, text: &str, s: Style, width: f32) -> Result<Vec<f32>> {
        let font = self.font(s, false);
        Ok(vec![step(&font) as f32; breaks(text, &font, width as f64).len().max(1)])
    }

    /// Draws over several lines from the top of the box, trimmed to fit it.
    pub fn wrap(
        &self,
        dc: &ID2D1DeviceContext,
        text: &str,
        s: Style,
        (x, y, w, h): (f32, f32, f32, f32),
        brush: &ID2D1SolidColorBrush,
    ) -> Result<()> {
        let font = self.font(s, false);
        let all: Vec<u16> = text.encode_utf16().collect();
        let lines = breaks(text, &font, w as f64);
        let (up, high) = (metrics(&font).0, step(&font));
        let room = ((h as f64 + 0.5) / high).floor().max(1.0) as usize;
        clip(dc, (x, y, w, h), || {
            for (i, at) in lines.iter().take(room).enumerate() {
                let line = if i + 1 == room && lines.len() > room {
                    // What does not fit is said with an ellipsis.
                    let rest = part(&all, (at.0, all.len() as isize - at.0)).replace('\n', " ");
                    cut(single(&rest, &font), &font, w as f64)
                } else {
                    single(&part(&all, *at), &font)
                };
                let left = start(s, x as f64, w as f64, line.width);
                put(dc, &line, left, y as f64 + up + i as f64 * high, brush);
            }
        });
        Ok(())
    }

    /// Part of a long text, starting `from` down, cut to the box.
    pub fn page(
        &self,
        dc: &ID2D1DeviceContext,
        text: &str,
        s: Style,
        (x, y, w, h): (f32, f32, f32, f32),
        from: f32,
        brush: &ID2D1SolidColorBrush,
    ) -> Result<()> {
        let font = self.font(s, false);
        let all: Vec<u16> = text.encode_utf16().collect();
        let (up, high) = (metrics(&font).0, step(&font));
        clip(dc, (x, y, w, h), || {
            for (i, at) in breaks(text, &font, w as f64).into_iter().enumerate() {
                let top = i as f64 * high - from as f64;
                // Only the lines that show are set.
                if top + high < 0.0 || top > h as f64 {
                    continue;
                }
                let line = single(&part(&all, at), &font);
                put(dc, &line, start(s, x as f64, w as f64, line.width), y as f64 + top + up, brush);
            }
        });
        Ok(())
    }

    /// `s`, made up to a quarter smaller if that keeps `text` in one piece.
    pub fn fit(&self, text: &str, s: Style, width: f32) -> Result<Style> {
        let whole = self.width(text, s)?;
        let shrink = (width / whole.max(1.0) * 0.99).clamp(0.75, 1.0);
        Ok(Style { size: s.size * shrink, ..s })
    }

    /// Draws into the box `(x, y, width, height)`: one line, vertically
    /// centred, cut with an ellipsis.
    pub fn draw(
        &self,
        dc: &ID2D1DeviceContext,
        text: &str,
        s: Style,
        (x, y, w, h): (f32, f32, f32, f32),
        brush: &ID2D1SolidColorBrush,
    ) -> Result<()> {
        let (line, font) = self.line(&text.replace(['\r', '\n'], " "), s);
        let line = cut(line, &font, w as f64);
        let (up, down, _) = metrics(&font);
        let base = y as f64 + (h as f64 - up - down) / 2.0 + up;
        clip(dc, (x, y, w, h), || put(dc, &line, start(s, x as f64, w as f64, line.width), base, brush));
        Ok(())
    }
}
