//! Text through DirectWrite.

use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;

const FAMILY: &str = "Islet UI";
/// The signs of Windows itself. Older versions have the second one.
const SIGNS: [PCWSTR; 2] = [w!("Segoe Fluent Icons"), w!("Segoe MDL2 Assets")];
static FONT: &[u8] = include_bytes!("../../../skylight/assets/ui.ttf");
/// The other one has no Khmer.
static KHMER: &[u8] = include_bytes!("../../../skylight/assets/khmer.ttf");

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy)]
pub struct Style {
    pub size: f32,
    pub weight: f32,
    pub align: Align,
}

pub const fn style(size: f32, weight: f32, align: Align) -> Style {
    Style { size, weight, align }
}
/// Emoji are drawn in colour, as on elsewhere.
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
        let locale: HSTRING = "".into();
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

    /// Width of `text` on one line.
    pub fn width(&self, text: &str, s: Style) -> Result<f32> {
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { self.layout(text, Style { align: Align::Left, ..s }, 4000.0, 100.0)?.GetMetrics(&mut m)? };
        Ok(m.width)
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

    /// One sign of the icon font of Windows, in the middle of a box.
    pub fn sign(&self, dc: &ID2D1DeviceContext, sign: char, size: f32, (x, y, w, h): (f32, f32, f32, f32), brush: &ID2D1SolidColorBrush) -> Result<()> {
        let mut text = [0u16; 2];
        let text = sign.encode_utf16(&mut text);
        unsafe {
            let all = self.factory.GetSystemFontCollection(false, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC)?;
            let there = |name: PCWSTR| {
                let (mut at, mut found) = (0, false.into());
                all.FindFamilyName(name, &mut at, &mut found).is_ok() && found.as_bool()
            };
            let name = if there(SIGNS[0]) { SIGNS[0] } else { SIGNS[1] };
            let format = self.factory.cast::<IDWriteFactory>()?.CreateTextFormat(
                name, None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let layout = self.factory.CreateTextLayout(text, &format, w, h)?;
            dc.DrawTextLayout(Vector2 { x, y }, &layout, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
        Ok(())
    }
}
