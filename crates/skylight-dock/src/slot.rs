//! One thing in the dock: an app, Start, search, a line or the bin.

use crate::helper::unhex;
use crate::layout::text;
use crate::motion::{color, Rgb, Ui, Way, LIVELY};
use crate::render::text::{style, Align};
use crate::wave::Wave;
use std::path::PathBuf;
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Win32::Foundation::HWND;
use windows::UI::Composition::*;

pub const RED: Rgb = (1.0, 0.27, 0.23);
const BLUE: Rgb = (0.38, 0.72, 1.0);
const DEEP: Rgb = (0.0, 0.42, 0.88);
const WHITE: Rgb = (1.0, 1.0, 1.0);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Start,
    /// Not in the dock, but what the search belongs to.
    Search,
    /// Id of the app in lower case.
    App(String),
    Line(u8),
    /// Those that there is no place for.
    More,
    Bin,
}

/// What an AI tool does in a window of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Job {
    Works,
    Done,
    /// It asks something. This matters most, so it is last.
    Waits,
}

impl Job {
    pub fn read(text: &str) -> Self {
        match text { "waiting" => Self::Waits, "done" => Self::Done, _ => Self::Works }
    }

    fn hue(self) -> Rgb {
        match self { Self::Works => (0.25, 0.6, 1.0), Self::Done => (0.2, 0.8, 0.38), Self::Waits => (1.0, 0.62, 0.12) }
    }
}

/// An app that is open or kept in the dock.
#[derive(Clone, Debug, Default)]
pub struct App {
    pub id: String,
    pub name: String,
    pub exe: String,
    pub run: String,
    /// Where its own icon is, if it says so.
    pub icon: String,
    pub pinned: bool,
    /// The one used last is first.
    pub windows: Vec<HWND>,
    pub badge: String,
    /// It asked for attention, and was not looked at since.
    pub needs: bool,
    /// It can be heard, and whether it would be if it was not muted.
    pub heard: Option<bool>,
    pub job: Option<Job>,
    /// The group that it is in.
    pub group: Option<Key>,
}

impl App {
    pub fn key(&self) -> Key {
        Key::App(self.id.to_lowercase())
    }
}

/// What a badge says, such as 172K for "172270 unread". Every language writes the
/// number in digits, so the words around it do not matter. "•" for one without.
pub fn badge(says: &str) -> String {
    let digits: String = says.chars()
        .skip_while(|c| !c.is_numeric())
        .take_while(|c| c.is_numeric() || matches!(c, ',' | '.' | '\u{a0}' | '\u{202f}' | '\u{2019}'))
        .filter_map(|c| c.to_digit(10).or_else(|| other_digit(c)))
        .map(|d| char::from_digit(d, 10).unwrap_or('0'))
        .collect();
    match digits.parse::<u64>() {
        Ok(0) => String::new(),
        Ok(n @ 1..=999) => n.to_string(),
        Ok(n @ 1000..=9999) if n % 1000 >= 100 => format!("{}.{}K", n / 1000, n % 1000 / 100),
        Ok(n @ 1000..=999_999) => format!("{}K", n / 1000),
        Ok(n) => format!("{}M", n / 1_000_000),
        Err(_) if says.trim().is_empty() => String::new(),
        Err(_) => "•".into(),
    }
}

/// Khmer, Arabic, Hindi and other digits come in runs of ten.
fn other_digit(c: char) -> Option<u32> {
    [0x0660, 0x06f0, 0x0966, 0x09e6, 0x0ae6, 0x0be6, 0x0c66, 0x0ce6, 0x0e50, 0x17e0, 0xff10]
        .iter().find_map(|zero| (c as u32).checked_sub(*zero).filter(|d| *d < 10))
}

pub struct Slot {
    pub key: Key,
    /// Place at rest `U`, and size `Z`, which is 0 for one that is not there yet.
    pub set: CompositionPropertySet,
    /// What that place comes from: `A` times from one icon to the next, and `B` more.
    /// While it is dragged it is at `X`, as far as `M` says.
    own: CompositionPropertySet,
    pub root: ContainerVisual,
    /// Below the icon, and in place while that grows.
    pub foot: ContainerVisual,
    hop: ContainerVisual,
    face: SpriteVisual,
    tile: SpriteVisual,
    round: CompositionRoundedRectangleGeometry,
    note: SpriteVisual,
    mark: SpriteVisual,
    /// In the lower corners: that it can be heard, and what an AI tool does there.
    corners: [Option<SpriteVisual>; 2],
    /// Middle and width at rest, in pixels.
    pub at: f32,
    pub wide: f32,
    of: (f32, f32),
    /// It has come up.
    there: bool,
    /// Its badge is only drawn anew, which nobody has to notice.
    quiet: bool,
    /// What is drawn now, to draw only what changes.
    drawn: (String, u32, bool, bool, bool, Option<Rgb>),
    cornered: (Option<bool>, Option<Job>),
    pub pictured: bool,
}

impl Slot {
    /// `sets` has the wave as `p`, the size as `z` and the left end as `r`. `of` is
    /// where it appears, `ground` where icons stand, `foot` where dots go, and `icon`
    /// how large it is drawn. All in pixels.
    pub fn new(ui: &Ui, key: Key, sets: &[(&str, &CompositionPropertySet); 3], of: (f32, f32), (ground, foot, icon): (f32, f32, f32)) -> Result<Self> {
        let c = &ui.c;
        let own = ui.set(&[("A", of.0), ("B", of.1), ("X", 0.0), ("M", 0.0)])?;
        let set = ui.set(&[("U", 0.0), ("Z", 0.0)])?;
        let [p, z, r] = *sets;
        ui.follow(&set, "U", &format!("Lerp({}, o.X, o.M)", text::MIDDLE), &[z, r, ("o", &own)])?;
        let sets = [p, z, ("s", &set)];
        let (root, below, hop) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let place = Wave::place_text("s.U");
        // Drawn in one size, and shown in any. It stands on its lower edge.
        ui.follow(&root, "Offset", &format!("Vector3({place} - z.I / 2, {ground} - z.I, 0)"), &sets)?;
        let part = "s.Z * z.S / z.I";
        let (x, y) = if matches!(key, Key::Line(_)) {
            ("s.Z".into(), part.into())
        } else {
            let size = format!("{} * {part}", Wave::size_text("s.U"));
            (size.clone(), size)
        };
        ui.follow(&root, "Scale", &format!("Vector3({x}, {y}, 1)"), &sets)?;
        ui.follow(&below, "Offset", &format!("Vector3({place}, {foot}, 0)"), &sets)?;
        ui.follow(&below, "Opacity", "Clamp(s.Z, 0, 1)", &sets)?;
        root.Children()?.InsertAtTop(&hop)?;

        let tile = c.CreateSpriteVisual()?;
        tile.SetOpacity(0.0)?;
        let round = c.CreateRoundedRectangleGeometry()?;
        tile.SetClip(&c.CreateGeometricClipWithGeometry(&round)?)?;
        // Not part of the hop: the icon jumps, and what is behind it stays.
        root.Children()?.InsertAtBottom(&tile)?;

        let face = c.CreateSpriteVisual()?;
        hop.Children()?.InsertAtTop(&face)?;
        let note = c.CreateSpriteVisual()?;
        hop.Children()?.InsertAtTop(&note)?;
        let mark = c.CreateSpriteVisual()?;
        below.Children()?.InsertAtTop(&mark)?;
        let mut me = Self {
            key, set, own, root, foot: below, hop, face, tile, round, note, mark, corners: [None, None], cornered: (None, None), at: 0.0, wide: icon, of, there: false, quiet: false,
            drawn: Default::default(), pictured: false,
        };
        me.fit(ui, icon)?;
        Ok(me)
    }

    /// Is drawn for icons of `icon` pixels from now on. It looks the same at first, as
    /// long as `z.I` changes with it.
    pub fn fit(&mut self, ui: &Ui, icon: f32) -> Result<()> {
        let (whole, half) = (Vector2 { x: icon, y: icon }, icon / 2.0);
        self.root.SetSize(whole)?;
        self.root.SetCenterPoint(Vector3 { x: half, y: icon, z: 0.0 })?;
        self.hop.SetSize(whole)?;
        let wide = icon * 1.16;
        self.tile.SetSize(Vector2 { x: wide, y: wide })?;
        self.tile.SetOffset(Vector3 { x: (icon - wide) / 2.0, y: (icon - wide) / 2.0, z: 0.0 })?;
        self.round.SetSize(Vector2 { x: wide, y: wide })?;
        self.round.SetCornerRadius(Vector2 { x: icon * 0.25, y: icon * 0.25 })?;
        self.face.SetSize(whole)?;
        self.face.SetCenterPoint(Vector3 { x: half, y: half, z: 0.0 })?;
        self.pictured = false;
        self.cornered = (None, None);
        self.quiet = !std::mem::take(&mut self.drawn.0).is_empty();
        self.paint(ui, icon)
    }

    /// What is not an app is drawn here.
    fn paint(&self, ui: &Ui, icon: f32) -> Result<()> {
        let dip = icon / ui.scale;
        // Twice as fine, as it may be shown larger.
        let draw = |f: &dyn Fn(&crate::render::Canvas) -> Result<()>| -> Result<()> {
            let s = ui.gpu.surface((dip, dip), ui.scale * 2.0, |dc| f(&crate::render::Canvas { dc }))?;
            self.face.SetBrush(&ui.c.CreateSurfaceBrushWithSurface(&s)?)
        };
        match &self.key {
            Key::Start => draw(&|c| {
                // The four panes, as Windows has them.
                let (edge, gap) = (dip * 0.08, dip * 0.045);
                let side = (dip - 2.0 * edge - gap) / 2.0;
                for (i, tone) in [(0.47, 0.86, 1.0), (0.32, 0.77, 0.99), (0.24, 0.7, 0.97), (0.07, 0.55, 0.9)].into_iter().enumerate() {
                    let (x, y) = ((i % 2) as f32, (i / 2) as f32);
                    c.card((edge + x * (side + gap), edge + y * (side + gap), side, side), dip * 0.05, &c.color(tone, 1.0)?);
                }
                Ok(())
            }),
            _ => Ok(()),
        }
    }

    /// A line has the colour of what is written on the glass.
    pub fn line(&self, ui: &Ui, ink: Rgb, icon: f32) -> Result<()> {
        if matches!(self.key, Key::Line(_)) {
            self.face.SetBrush(&ui.c.CreateColorBrushWithColor(color(ink, 0.24))?)?;
            let (w, h) = (ui.scale.max(1.0).round(), icon * 0.86);
            self.face.SetSize(Vector2 { x: w, y: h })?;
            self.face.SetOffset(Vector3 { x: (icon - w) / 2.0, y: icon * 0.07, z: 0.0 })?;
        }
        Ok(())
    }

    /// Its first letter, until there is an icon.
    pub fn letter(&self, ui: &Ui, name: &str, icon: f32) -> Result<()> {
        let dip = icon / ui.scale;
        let first: String = name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().collect();
        let s = ui.gpu.surface((dip, dip), ui.scale * 2.0, |dc| {
            let c = crate::render::Canvas { dc };
            c.card((dip * 0.05, dip * 0.05, dip * 0.9, dip * 0.9), dip * 0.22, &c.color((0.42, 0.45, 0.52), 1.0)?);
            ui.text.draw(dc, &first, style(dip * 0.5, 640.0, Align::Center), (0.0, 0.0, dip, dip), &c.color(WHITE, 1.0)?)
        })?;
        self.face.SetBrush(&ui.c.CreateSurfaceBrushWithSurface(&s)?)
    }

    pub fn picture(&mut self, ui: &Ui, pixels: &[u8], side: u32) -> Result<()> {
        self.pictured = true;
        let brush = ui.c.CreateSurfaceBrushWithSurface(&ui.gpu.image(pixels, side)?)?;
        brush.SetStretch(CompositionStretch::Uniform)?;
        self.face.SetBrush(&brush)
    }

    /// Shows what is away: its icons, and how many more there are.
    pub fn minis(&mut self, ui: &Ui, pics: &[(Vec<u8>, u32)], more: usize, icon: f32) -> Result<()> {
        const EDGE: f32 = 0.12;
        const SIDE: f32 = 0.35;
        self.pictured = true;
        let dip = icon / ui.scale;
        let at = |i: usize| (EDGE + (i % 2) as f32 * (1.0 - 2.0 * EDGE - SIDE), EDGE + (i / 2) as f32 * (1.0 - 2.0 * EDGE - SIDE));
        let s = ui.gpu.surface((dip, dip), ui.scale * 2.0, |dc| {
            let c = crate::render::Canvas { dc };
            c.card((dip * 0.02, dip * 0.02, dip * 0.96, dip * 0.96), dip * 0.24, &c.color((0.3, 0.32, 0.38), 0.72)?);
            if more > 0 {
                let ((x, y), text) = (at(3), format!("+{more}"));
                ui.text.draw(dc, &text, style(dip * 0.24, 660.0, Align::Center), ((x - 0.06) * dip, y * dip, (SIDE + 0.12) * dip, SIDE * dip), &c.color(WHITE, 0.95)?)?;
            }
            Ok(())
        })?;
        self.face.SetBrush(&ui.c.CreateSurfaceBrushWithSurface(&s)?)?;
        self.face.Children()?.RemoveAll()?;
        for (i, (pixels, side)) in pics.iter().enumerate() {
            let (pixels, side) = half(pixels, *side);
            let brush = ui.c.CreateSurfaceBrushWithSurface(&ui.gpu.image(&pixels, side)?)?;
            brush.SetStretch(CompositionStretch::Uniform)?;
            let v = ui.c.CreateSpriteVisual()?;
            let (x, y) = at(i);
            v.SetSize(Vector2 { x: icon * SIDE, y: icon * SIDE })?;
            v.SetOffset(Vector3 { x: icon * x, y: icon * y, z: 0.0 })?;
            v.SetBrush(&brush)?;
            self.face.Children()?.InsertAtTop(&v)?;
        }
        Ok(())
    }

    /// There at once, without growing.
    pub fn whole(&mut self) -> Result<()> {
        self.there = true;
        self.set.InsertScalar(&"Z".into(), 1.0)
    }

    /// Takes its place at rest, as many icons and as much more from the left end as
    /// `of` says.
    pub fn go(&mut self, ui: &Ui, of: (f32, f32)) -> Result<()> {
        if of != self.of {
            self.of = of;
            ui.glide(&self.own, "A", of.0)?;
            ui.glide(&self.own, "B", of.1)?;
        }
        if !std::mem::replace(&mut self.there, true) { ui.spring(&self.set, "Z", 1.0, 0.7) } else { Ok(()) }
    }

    /// Shrinks away where it is.
    pub fn vanish(&self, ui: &Ui) -> Result<()> {
        ui.spring(&self.set, "Z", 0.0, 1.0)
    }

    /// Follows the pointer at once, while it is dragged.
    pub fn drag(&self, ui: &Ui, at: f32, up: f32, fade: f32) -> Result<()> {
        self.own.InsertScalar(&"X".into(), at)?;
        self.own.InsertScalar(&"M".into(), 1.0)?;
        ui.ease(&self.hop, "Offset.Y", -up, 1)?;
        ui.ease(&self.face, "Opacity", fade, 90)
    }

    pub fn drop(&self, ui: &Ui) -> Result<()> {
        ui.glide(&self.own, "M", 0.0)?;
        ui.glide(&self.hop, "Offset.Y", 0.0)?;
        ui.ease(&self.face, "Opacity", 1.0, 120)
    }

    pub fn press(&self, ui: &Ui, on: bool) -> Result<()> {
        ui.zoom(&self.face, if on { 0.88 } else { 1.0 }, LIVELY)?;
        ui.ease(&self.face, "Opacity", if on { 0.72 } else { 1.0 }, if on { 60 } else { 160 })
    }

    /// Jumps once, `high` pixels, like a ball.
    pub fn bounce(&self, ui: &Ui, high: f32, time: u64) -> Result<()> {
        ui.play(&self.hop, "Offset.Y", &[(0.0, 0.0, Way::Both), (0.48, -high, Way::Out), (1.0, 0.0, Way::In)], time, 1)
    }

    /// A short squeeze, as a window goes into it.
    pub fn catch(&self, ui: &Ui) -> Result<()> {
        for axis in ["Scale.X", "Scale.Y"] {
            ui.play(&self.face, axis, &[(0.0, 1.0, Way::Both), (0.35, 0.86, Way::Out), (0.7, 1.05, Way::Both), (1.0, 1.0, Way::Both)], 380, 1)?;
        }
        Ok(())
    }

    /// Dots, badge and what is behind the icon. `dark` is the glass below.
    pub fn show(&mut self, ui: &Ui, app: &App, active: bool, (dark, hue): (bool, Option<Rgb>), icon: f32, large: bool) -> Result<()> {
        if self.cornered != (app.heard, app.job) {
            self.corner(ui, app, icon)?;
        }
        // More than three dots nobody counts, so a large dock says how many.
        let count = app.windows.len().min(if large { 99 } else { 3 }) as u32;
        let new = (app.badge.clone(), count, active, app.needs, dark, hue);
        if self.drawn == new && self.pictured {
            return Ok(());
        }
        let (tint, strength) = if app.needs { (RED, 0.42) } else { (WHITE, if dark { 0.15 } else { 0.5 }) };
        self.tile.SetBrush(&ui.c.CreateColorBrushWithColor(color(tint, 1.0))?)?;
        ui.ease(&self.tile, "Opacity", if active || app.needs { strength } else { 0.0 }, 160)?;
        if (count, active, app.needs, dark, hue) != (self.drawn.1, self.drawn.2, self.drawn.3, self.drawn.4, self.drawn.5) {
            let size = (24.0, if count > 3 { 11.0 } else { 5.0 });
            let s = ui.draw(size, |c| {
                let ink = if dark { WHITE } else { (0.0, 0.0, 0.0) };
                if count > 3 {
                    let ink = if app.needs { RED } else if active { hue.unwrap_or(if dark { BLUE } else { DEEP }) } else { ink };
                    return ui.text.draw(c.dc, &count.to_string(), style(9.5, 700.0, Align::Center), (0.0, 0.0, size.0, size.1), &c.color(ink, 0.95)?);
                }
                if active && count > 0 {
                    let wide = 14.0 + 2.0 * (count - 1) as f32;
                    c.pill((12.0 - wide / 2.0, 0.75, wide, 3.5), &c.color(hue.unwrap_or(if dark { BLUE } else { DEEP }), 1.0)?);
                    return Ok(());
                }
                let brush = if app.needs { c.color(RED, 1.0)? } else { c.color(ink, 0.78)? };
                let from = 12.0 - (count as f32 - 1.0) * 3.25;
                (0..count).for_each(|i| c.disc((from + i as f32 * 6.5, 2.5), 2.0, &brush));
                Ok(())
            })?;
            self.mark.SetBrush(&ui.c.CreateSurfaceBrushWithSurface(&s)?)?;
            self.mark.SetSize(ui.v2(size))?;
            self.mark.SetOffset(ui.v3((-size.0 / 2.0, (5.0 - size.1) / 2.0)))?;
        }
        if app.badge != self.drawn.0 {
            self.badge(ui, &app.badge, icon)?;
        }
        self.drawn = new;
        self.quiet = false;
        Ok(())
    }

    /// Small signs that say what goes on in the app.
    fn corner(&mut self, ui: &Ui, app: &App, icon: f32) -> Result<()> {
        let was = std::mem::replace(&mut self.cornered, (app.heard, app.job));
        let dip = icon / ui.scale;
        let side = (dip * 0.36).max(11.0);
        let signs = [(app.heard.is_some(), was.0 != app.heard), (app.job.is_some(), was.1 != app.job)];
        for (i, (on, new)) in signs.into_iter().enumerate() {
            if !on {
                if let Some(v) = &self.corners[i] {
                    ui.ease(v, "Opacity", 0.0, 200)?;
                }
                continue;
            }
            if !new {
                continue;
            }
            let picture = ui.gpu.surface((side, side), ui.scale * 2.0, |dc| {
                let c = crate::render::Canvas { dc };
                let mid = (side / 2.0, side / 2.0);
                if let (1, Some(job)) = (i, app.job) {
                    // A dark line sets it apart from an icon of the same colour.
                    c.disc(mid, side * 0.36, &c.color((0.0, 0.0, 0.0), 0.45)?);
                    c.disc(mid, side * 0.28, &c.color(job.hue(), 1.0)?);
                    return Ok(());
                }
                c.disc(mid, side / 2.0, &c.color((0.08, 0.08, 0.1), 0.82)?);
                let sign = if app.heard == Some(false) { '\u{e74f}' } else { '\u{e767}' };
                ui.text.sign(dc, sign, side * 0.56, (0.0, 0.0, side, side), &c.color(WHITE, 0.95)?)
            })?;
            if self.corners[i].is_none() {
                let v = ui.c.CreateSpriteVisual()?;
                v.SetOpacity(0.0)?;
                self.hop.Children()?.InsertAtTop(&v)?;
                self.corners[i] = Some(v);
            }
            let Some(v) = &self.corners[i] else { continue };
            v.SetBrush(&ui.c.CreateSurfaceBrushWithSurface(&picture)?)?;
            v.SetSize(ui.v2((side, side)))?;
            let x = if i == 0 { -dip * 0.08 } else { dip * 1.08 - side };
            v.SetOffset(ui.v3((x, dip * 1.04 - side)))?;
            ui.ease(v, "Opacity", 1.0, 160)?;
            if app.job == Some(Job::Works) && i == 1 {
                // Only a few times, as the screen is drawn anew for as long as it goes on.
                ui.play(v, "Opacity", &[(0.0, 1.0, Way::Both), (0.5, 0.35, Way::Both), (1.0, 1.0, Way::Both)], 1300, 4)?;
            }
        }
        Ok(())
    }

    fn badge(&self, ui: &Ui, says: &str, icon: f32) -> Result<()> {
        if says.is_empty() {
            return ui.ease(&self.note, "Opacity", 0.0, 140);
        }
        let dip = icon / ui.scale;
        let high = dip * 0.38;
        let s = style(high * 0.68, 680.0, Align::Center);
        let wide = if says == "•" { high } else { (ui.text.width(says, s)? + high * 0.62).max(high) };
        let size = (wide + 3.0, high + 3.0);
        let picture = ui.gpu.surface(size, ui.scale * 2.0, |dc| {
            let c = crate::render::Canvas { dc };
            // A thin dark line sets it apart from an icon that is red itself.
            c.pill((0.0, 0.0, size.0, size.1), &c.color((0.0, 0.0, 0.0), 0.28)?);
            c.pill((1.5, 1.5, wide, high), &c.color(RED, 1.0)?);
            if says == "•" {
                c.disc((size.0 / 2.0, size.1 / 2.0), high * 0.17, &c.color(WHITE, 1.0)?);
                return Ok(());
            }
            ui.text.draw(dc, says, s, (0.0, 0.0, size.0, size.1), &c.color(WHITE, 1.0)?)
        })?;
        self.note.SetBrush(&ui.c.CreateSurfaceBrushWithSurface(&picture)?)?;
        self.note.SetSize(ui.v2(size))?;
        self.note.SetCenterPoint(ui.v3((size.0 / 2.0, size.1 / 2.0)))?;
        // Its right end stays near the corner of the icon, however long it is.
        self.note.SetOffset(ui.v3((dip + dip * 0.13 - size.0, -dip * 0.11)))?;
        ui.ease(&self.note, "Opacity", 1.0, 100)?;
        if self.quiet {
            return Ok(());
        }
        for axis in ["Scale.X", "Scale.Y"] {
            ui.play(&self.note, axis, &[(0.0, 0.4, Way::Both), (0.6, 1.14, Way::Out), (1.0, 1.0, Way::Both)], 320, 1)?;
        }
        Ok(())
    }

    /// Takes everything of it off the glass.
    pub fn leave(&self) -> Result<()> {
        for v in [&self.root, &self.foot] {
            v.Parent()?.cast::<ContainerVisual>()?.Children()?.Remove(v)?;
        }
        Ok(())
    }
}

/// Half as large, so that a small picture of it has no rough edges.
fn half(pixels: &[u8], side: u32) -> (Vec<u8>, u32) {
    let (from, to) = (side as usize, side as usize / 2);
    if to == 0 {
        return (pixels.to_vec(), side);
    }
    let at = |x: usize, y: usize, c: usize| pixels[(y * from + x) * 4 + c] as u32;
    let all = (0..to * to * 4).map(|i| {
        let (x, y, c) = (i / 4 % to * 2, i / 4 / to * 2, i % 4);
        ((at(x, y, c) + at(x + 1, y, c) + at(x, y + 1, c) + at(x + 1, y + 1, c) + 2) / 4) as u8
    });
    (all.collect(), to as u32)
}

/// Icons are kept as files, so the dock is there at once the next time.
pub fn stored(app: &str, side: u32) -> PathBuf {
    crate::config::home().join("icons").join(format!("{}{side}", stem(app)))
}

fn stem(app: &str) -> String {
    // FNV, which stays the same from one version to the next.
    let sum = app.to_lowercase().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("{sum:016x}-")
}

/// Files with the same icon in any size.
fn others(app: &str) -> impl Iterator<Item = PathBuf> {
    let stem = stem(app);
    std::fs::read_dir(crate::config::home().join("icons")).into_iter().flatten().flatten()
        .filter(move |f| f.file_name().to_str().is_some_and(|n| n.starts_with(&stem))).map(|f| f.path())
}

/// The icon of an app, in another size if there is none in this one.
pub fn load(app: &str, side: u32) -> Option<(Vec<u8>, u32)> {
    let exact = std::fs::read(stored(app, side)).ok();
    let mut all = exact.or_else(|| others(app).find_map(|f| std::fs::read(f).ok()))?;
    let own = u32::from_le_bytes(all.get(..4)?.try_into().ok()?);
    all.drain(..4);
    (own > 0 && own <= 1024 && all.len() == (own * own * 4) as usize).then_some((all, own))
}

pub fn store(app: &str, side: u32, pixels: &[u8], own: u32) {
    let to = stored(app, side);
    let _ = to.parent().map(std::fs::create_dir_all);
    // One size is enough.
    others(app).filter(|f| *f != to).for_each(|f| drop(std::fs::remove_file(f)));
    let _ = std::fs::write(to, [&own.to_le_bytes()[..], pixels].concat());
}

/// An icon from the helper.
pub fn told(v: &serde_json::Value) -> Option<(Vec<u8>, u32)> {
    let side = v["side"].as_u64().filter(|s| (1..=1024).contains(s))? as u32;
    let pixels = unhex(v["pixels"].as_str()?)?;
    (pixels.len() == (side * side * 4) as usize).then_some((pixels, side))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_are_short_in_any_language() {
        for (says, is) in [
            ("172270 Unread Messages", "172K"), ("9 notifications", "9"), ("", ""), ("0 new", ""), ("99+ unread", "99"),
            ("1.234 ungelesene Nachrichten", "1.2K"), ("4,000 items", "4K"), ("Recording", "•"), ("សារមិនទាន់អាន ៤២", "42"),
            ("٣ رسائل", "3"), ("3 000 000 x", "3"), ("12500000", "12M"),
        ] {
            assert_eq!(badge(says), is, "{says}");
        }
    }

    #[test]
    fn stored_icons_have_plain_names() {
        let a = stored("C:\\A\\b.exe", 100);
        assert_eq!(a, stored("c:\\a\\B.EXE", 100));
        assert_ne!(a, stored("c:\\a\\c.exe", 100));
        assert!(a.file_name().unwrap().to_str().unwrap().chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    }
}
