//! Text through DirectWrite.

use super::{Align, Style, FONT, KHMER};
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;

const FAMILY: &str = "Islet UI";
/// Emoji are drawn in colour, as on the other systems.
const COLOUR: D2D1_DRAW_TEXT_OPTIONS = D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT;

pub struct Text {
    factory: IDWriteFactory6,
    fonts: Option<IDWriteFontCollection>,
    family: HSTRING,
    /// Which font takes over for other scripts.
    others: IDWriteFontFallback,
    _loader: IDWriteInMemoryFontFileLoader,
}

impl Text {
    /// `family` overrides the bundled font with an installed one.
    pub fn new(family: Option<&str>) -> Result<Self> {
        unsafe {
            let factory: IDWriteFactory6 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let loader = factory.CreateInMemoryFontFileLoader()?;
            factory.RegisterFontFileLoader(&loader)?;
            // The fonts are part of the program. Naming an owner says that they
            // stay, or each would be copied.
            let owner: windows::core::IUnknown = factory.cast()?;
            let load = |bytes: &'static [u8]| -> Result<IDWriteFontCollection> {
                let file = loader.CreateInMemoryFontFileReference(
                    &factory,
                    bytes.as_ptr().cast(),
                    bytes.len() as u32,
                    &owner,
                )?;
                let set = factory.CreateFontSetBuilder()?;
                set.cast::<IDWriteFontSetBuilder1>()?.AddFontFile(&file)?;
                let fonts = factory.CreateFontCollectionFromFontSet(
                    &set.CreateFontSet()?,
                    DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC,
                )?;
                fonts.cast()
            };
            let fonts = if family.is_none() { Some(load(FONT)?) } else { None };
            let fallback = factory.CreateFontFallbackBuilder()?;
            let khmer = [
                DWRITE_UNICODE_RANGE { first: 0x1780, last: 0x17ff },
                DWRITE_UNICODE_RANGE { first: 0x19e0, last: 0x19ff },
            ];
            fallback.AddMapping(
                &khmer, &[w!("Noto Sans Khmer").as_ptr()], &load(KHMER)?, PCWSTR::null(), PCWSTR::null(), 1.0,
            )?;
            fallback.AddMappings(&factory.GetSystemFontFallback()?)?;
            Ok(Self {
                factory,
                fonts,
                family: family.unwrap_or(FAMILY).into(),
                others: fallback.CreateFontFallback()?,
                _loader: loader,
            })
        }
    }

    /// One line, vertically centred in `height`, cut with an ellipsis.
    pub fn layout(&self, text: &str, s: Style, width: f32, height: f32) -> Result<IDWriteTextLayout> {
        let axis = |tag, value| DWRITE_FONT_AXIS_VALUE { axisTag: tag, value };
        let clock = text.chars().all(|c| c.is_ascii_digit() || ":-%".contains(c));
        let text: Vec<u16> = text.encode_utf16().collect();
        let locale: HSTRING = crate::i18n::current().text_locale.into();
        unsafe {
            let format = self.factory.CreateTextFormat(
                &self.family,
                self.fonts.as_ref(),
                &[
                    axis(DWRITE_FONT_AXIS_TAG_WEIGHT, s.weight),
                    axis(DWRITE_FONT_AXIS_TAG_OPTICAL_SIZE, s.size.clamp(14.0, 32.0)),
                ],
                s.size,
                &locale,
            )?;
            format.SetFontFallback(&self.others)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetTextAlignment(match s.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            };
            format.SetTrimming(&trim, &self.factory.CreateEllipsisTrimmingSign(&format)?)?;
            let layout = self.factory.CreateTextLayout(&text, &format, width, height)?;
            // Equal-width digits keep timers from jittering.
            if !clock {
                return Ok(layout);
            }
            let digits = self.factory.CreateTypography()?;
            digits.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            })?;
            let all = DWRITE_TEXT_RANGE { startPosition: 0, length: text.len() as u32 };
            layout.SetTypography(&digits, all)?;
            Ok(layout)
        }
    }

    fn wrapped(&self, text: &str, s: Style, width: f32, height: f32) -> Result<IDWriteTextLayout> {
        let layout = self.layout(text, s, width, height)?;
        unsafe {
            layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        }
        Ok(layout)
    }

    /// Width of `text` on one line.
    pub fn width(&self, text: &str, s: Style) -> Result<f32> {
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { self.layout(text, Style { align: Align::Left, ..s }, 4000.0, 100.0)?.GetMetrics(&mut m)? };
        Ok(m.width)
    }

    /// How many lines `text` needs at this width.
    pub fn lines(&self, text: &str, s: Style, width: f32) -> Result<u32> {
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { self.wrapped(text, s, width, 10_000.0)?.GetMetrics(&mut m)? };
        Ok(m.lineCount)
    }

    /// Height of each of the lines that `height` adds up. Other scripts can be
    /// taller.
    pub fn line_heights(&self, text: &str, s: Style, width: f32) -> Result<Vec<f32>> {
        let layout = self.wrapped(text, s, width, 1e6)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut m)? };
        let mut lines = vec![DWRITE_LINE_METRICS::default(); m.lineCount as usize];
        let mut count = 0;
        unsafe { layout.GetLineMetrics(Some(&mut lines), &mut count)? };
        Ok(lines.iter().map(|line| line.height).collect())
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
        let layout = self.wrapped(text, s, w, h)?;
        unsafe { dc.DrawTextLayout(Vector2 { x, y }, &layout, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP | COLOUR) };
        Ok(())
    }

    /// Height of `text` over as many lines as it needs.
    pub fn height(&self, text: &str, s: Style, width: f32) -> Result<f32> {
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { self.wrapped(text, s, width, 1e6)?.GetMetrics(&mut m)? };
        Ok(m.height)
    }

    /// Part of a long text, starting `from` DIPs down, cut to the box.
    pub fn page(
        &self,
        dc: &ID2D1DeviceContext,
        text: &str,
        s: Style,
        (x, y, w, h): (f32, f32, f32, f32),
        from: f32,
        brush: &ID2D1SolidColorBrush,
    ) -> Result<()> {
        let layout = self.wrapped(text, s, w, 1e6)?;
        let area = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        unsafe {
            dc.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            dc.DrawTextLayout(Vector2 { x, y: y - from }, &layout, brush, COLOUR);
            dc.PopAxisAlignedClip();
        }
        Ok(())
    }

    /// `s`, made up to a quarter smaller if that keeps `text` in one piece.
    pub fn fit(&self, text: &str, s: Style, width: f32) -> Result<Style> {
        let mut m = DWRITE_TEXT_METRICS::default();
        // Measured in a huge box, where nothing is trimmed.
        unsafe { self.layout(text, Style { align: Align::Left, ..s }, 10_000.0, 100.0)?.GetMetrics(&mut m)? };
        let shrink = (width / m.width.max(1.0) * 0.99).clamp(0.75, 1.0);
        Ok(Style { size: s.size * shrink, ..s })
    }

    /// Draws into the box `(x, y, width, height)`.
    pub fn draw(
        &self,
        dc: &ID2D1DeviceContext,
        text: &str,
        s: Style,
        (x, y, w, h): (f32, f32, f32, f32),
        brush: &ID2D1SolidColorBrush,
    ) -> Result<()> {
        let layout = self.layout(text, s, w, h)?;
        unsafe {
            dc.DrawTextLayout(Vector2 { x, y }, &layout, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP | COLOUR);
        }
        Ok(())
    }
}
