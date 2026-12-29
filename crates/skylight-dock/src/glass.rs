//! A pane of glass: what is behind it, blurred and bent along the edge, a colour
//! over that, light on the edge and a shadow below. Everything is drawn when it
//! changes. In between there are only still pictures, which the compositor
//! stretches while the pane grows.

use crate::behind::Shot;
use crate::lens;
use crate::look::{bright, Corner, CUT};
pub use crate::look::Look;
use crate::motion::{color, Rgb, Ui};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Win32::Foundation::RECT;
use windows::UI::Composition::*;

const WHITE: Rgb = (1.0, 1.0, 1.0);
const BLACK: Rgb = (0.0, 0.0, 0.0);
/// Light along the edge, which comes from above on the left and leaves on the
/// other side: places from corner to corner, and how strong it is there.
const GLINT: [(f32, f32); 5] = [(0.0, 0.42), (0.2, 0.14), (0.5, 0.03), (0.8, 0.08), (1.0, 0.30)];
/// The light from above on the dock's own glass, and on a plain colour, where it is
/// as on the island.
const ABOVE: [(f32, f32, f32); 4] = [(0.0, 0.05, 0.34), (0.3, 0.01, 0.12), (0.8, 0.0, 0.02), (1.0, 0.02, 0.0)];
/// An outline and a light of this strength look like those of the dock's own glass.
const USUAL: (f32, f32) = (0.5, 0.4);
/// The shadow, in DIPs: how far down, how soft, and how strong.
const DOWN: f32 = 5.0;
const SOFT: f32 = 10.0;
const DARK: f32 = 0.34;
/// How round something is, from what the user wants and what there is room for.
const ROUND: &str = "Min(Min(b.W, b.H) / 2, b.Round)";

const SIDES: [&str; 4] = ["LeftInsetScale", "TopInsetScale", "RightInsetScale", "BottomInsetScale"];
/// The shadow is drawn for corners no rounder than this, in DIPs.
const CAST: f32 = 24.0;

/// What needs new parts when it changes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Form {
    corner: Corner,
    /// One plain colour, without the dark line around it.
    plain: bool,
}

pub struct Glass {
    pub root: ContainerVisual,
    /// `X`, `Y`, `W` and `H` in pixels. May be animated. Then `Round`, `Soft` (0 for
    /// corners that are not round), `Pen` and `Edge`, how high it was when
    /// its edge was drawn.
    pub at: CompositionPropertySet,
    /// What is on the glass goes in here if it may not stick out, even while it grows.
    pub front: ContainerVisual,
    /// Cut to the corners.
    trim: ContainerVisual,
    lines: ShapeVisual,
    shade: CompositionSurfaceBrush,
    shade_in: CompositionNineGridBrush,
    body: SpriteVisual,
    seen: CompositionSurfaceBrush,
    rim: (CompositionNineGridBrush, CompositionSurfaceBrush, SpriteVisual),
    tint: CompositionColorBrush,
    light: Vec<CompositionColorGradientStop>,
    edge: (CompositionLinearGradientBrush, Vec<CompositionColorGradientStop>),
    wire: CompositionColorBrush,
    /// A spot of light where it is touched: `X`, `Y` and `Glow`.
    pub touch: CompositionPropertySet,
    /// In DIPs: how round it is as the dock's own glass, and at most as that of the
    /// island.
    round: (f32, f32),
    form: Option<Form>,
    /// What the shadow was drawn for, and the edge.
    cast: Option<(f32, Corner)>,
    polished: bool,
    /// Whether what is on it has to be white.
    pub dark: bool,
}

impl Glass {
    /// `round` and `most` are in DIPs: how round it is, and may be if it looks like
    /// the island.
    pub fn new(ui: &Ui, round: f32, most: f32) -> Result<Self> {
        let c = &ui.c;
        let root = c.CreateContainerVisual()?;
        let at = ui.set(&[
            ("X", 0.0), ("Y", 0.0), ("W", 0.0), ("H", 0.0), ("Round", ui.px(round)), ("Soft", 1.0), ("Pen", ui.px(1.0)), ("Edge", 0.0),
            ("Keep", 0.0), ("Cast", 1.0), ("Bent", 1.0), ("Per", 1.0),
        ])?;
        let touch = ui.set(&[("X", 0.0), ("Y", 0.0), ("Glow", 0.0)])?;
        let sets = [("b", &at)];
        let whole = Vector2 { x: 1.0, y: 1.0 };

        // Shadow.
        let shade_in = c.CreateNineGridBrush()?;
        let shade = c.CreateSurfaceBrush()?;
        shade.SetStretch(CompositionStretch::Fill)?;
        shade_in.SetSource(&shade)?;
        // Drawn once for all sizes. Its corners get larger and smaller with those of the
        // pane, and it as much softer.
        let part = format!("({ROUND} / b.Cast)");
        for side in SIDES {
            ui.follow(&shade_in, side, &format!("{FINE} * {part}"), &sets)?;
        }
        let v = c.CreateSpriteVisual()?;
        v.SetBrush(&shade_in)?;
        let m = margin(ui.px(SOFT), ui.px(DOWN));
        ui.follow(&v, "Size", &format!("Vector2(b.W + {0} * {part}, b.H + {0} * {part})", m * 2.0), &sets)?;
        ui.follow(&v, "Offset", &format!("Vector3(b.X - {m} * {part}, b.Y - {m} * {part}, 0)"), &sets)?;
        root.Children()?.InsertAtTop(&v)?;

        let outline = c.CreateRoundedRectangleGeometry()?;
        ui.follow(&outline, "CornerRadius", &format!("Vector2({ROUND} * b.Soft, {ROUND} * b.Soft)"), &sets)?;
        ui.follow(&outline, "Offset", "Vector2(b.X, b.Y)", &sets)?;
        ui.follow(&outline, "Size", "Vector2(b.W, b.H)", &sets)?;
        let trim = c.CreateContainerVisual()?;
        trim.SetRelativeSizeAdjustment(whole)?;
        let inside = c.CreateContainerVisual()?;
        inside.SetRelativeSizeAdjustment(whole)?;
        inside.SetClip(&c.CreateGeometricClipWithGeometry(&outline)?)?;
        trim.Children()?.InsertAtTop(&inside)?;
        root.SetRelativeSizeAdjustment(whole)?;
        root.Children()?.InsertAtTop(&trim)?;
        let put = inside.Children()?;
        let filling = |brush: &CompositionBrush| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(brush)?;
            ui.follow(&v, "Size", "Vector2(b.W, b.H)", &sets)?;
            ui.follow(&v, "Offset", "Vector3(b.X, b.Y, 0)", &sets)?;
            put.InsertAtTop(&v)?;
            Ok(v)
        };

        // What is behind stays where the screen is while the pane moves over it.
        let seen = c.CreateSurfaceBrush()?;
        seen.SetStretch(CompositionStretch::Fill)?;
        let body = c.CreateSpriteVisual()?;
        body.SetBrush(&seen)?;
        put.InsertAtTop(&body)?;
        let bent = c.CreateSurfaceBrush()?;
        // Otherwise its middle keeps its size, and the ends of a wider pane stay bare.
        bent.SetStretch(CompositionStretch::Fill)?;
        let rim = c.CreateNineGridBrush()?;
        rim.SetSource(&bent)?;
        let curve = filling(&rim.cast()?)?;
        // In a pane that has yet to grow it shows what is behind some other place, and
        // its corners lie on each other.
        ui.follow(&curve, "Opacity", "Max(b.Keep, Clamp((b.H - b.Edge * 0.7) / Max(b.Edge * 0.3 - 2, 1), 0, 1))", &sets)?;
        for side in SIDES {
            ui.follow(&rim, side, &format!("b.Per * {ROUND} / b.Bent"), &sets)?;
        }
        let tint = c.CreateColorBrushWithColor(color((0.1, 0.1, 0.12), 0.9))?;
        filling(&tint.cast()?)?;

        // Light from above.
        let fade = c.CreateLinearGradientBrush()?;
        fade.SetEndPoint(Vector2 { x: 0.0, y: 1.0 })?;
        let mut light = vec![];
        for (at, a, _) in ABOVE {
            let stop = c.CreateColorGradientStopWithOffsetAndColor(at, color(WHITE, a))?;
            fade.ColorStops()?.Append(&stop)?;
            light.push(stop);
        }
        filling(&fade.cast()?)?;

        // Light below a finger, which spreads inside the pane.
        let spot = c.CreateRadialGradientBrush()?;
        for (at, a) in [(0.0, 1.0), (0.4, 0.42), (1.0, 0.0)] {
            spot.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, color(WHITE, a))?)?;
        }
        let v = c.CreateSpriteVisual()?;
        v.SetBrush(&spot)?;
        let side = ui.px(170.0);
        v.SetSize(Vector2 { x: side, y: side })?;
        ui.follow(&v, "Offset", &format!("Vector3(t.X - {0}, t.Y - {0}, 0)", side / 2.0), &[("t", &touch)])?;
        ui.follow(&v, "Opacity", "t.Glow", &[("t", &touch)])?;
        put.InsertAtTop(&v)?;
        let front = c.CreateContainerVisual()?;
        front.SetRelativeSizeAdjustment(whole)?;
        put.InsertAtTop(&front)?;

        let glint = c.CreateLinearGradientBrush()?;
        glint.SetEndPoint(whole)?;
        let mut edge = vec![];
        for (at, a) in GLINT {
            let stop = c.CreateColorGradientStopWithOffsetAndColor(at, color(WHITE, a * 0.7))?;
            glint.ColorStops()?.Append(&stop)?;
            edge.push(stop);
        }
        let lines = c.CreateShapeVisual()?;
        lines.SetRelativeSizeAdjustment(whole)?;
        root.Children()?.InsertAtTop(&lines)?;
        let wire = c.CreateColorBrush()?;
        let mut me = Self {
            root, at, front, trim, lines, shade, shade_in, body, seen, rim: (rim, bent, curve), tint, light, edge: (glint, edge), wire, touch,
            round: (round, most), form: None, cast: None, polished: false, dark: true,
        };
        me.shape(ui, Form { corner: Corner::Round, plain: false })?;
        Ok(me)
    }

    /// Takes on other corners.
    fn shape(&mut self, ui: &Ui, form: Form) -> Result<()> {
        let was = self.form.replace(form);
        if was == self.form {
            return Ok(());
        }
        let (c, sets) = (&ui.c, [("b", &self.at)]);
        let round = form.corner == Corner::Round;
        self.at.InsertScalar(&"Soft".into(), round as u8 as f32)?;
        if form.corner != was.map_or(Corner::Round, |w| w.corner) {
            // The compositor can only move boxes by itself, not other outlines. So this
            // is a second box, turned by an eighth, that takes the corners off the
            // first one.
            let half = std::f32::consts::FRAC_1_SQRT_2;
            let clip: CompositionClip = match form.corner.cuts() {
                // One can be exchanged, but not taken off.
                (None, None) => c.CreateInsetClipWithInsets(-9999.0, -9999.0, -9999.0, -9999.0)?.cast()?,
                (one, other) => {
                    let side = |cut: Option<f32>| match cut {
                        Some(cut) => format!("Max(0, b.W + b.H - 2 * {}) * {half}", self.reach(form, cut)),
                        // Clear of the corners, which stay square.
                        None => format!("(b.W + b.H + {}) * {half}", ui.px(16.0)),
                    };
                    let turned = c.CreateRoundedRectangleGeometry()?;
                    let (w, h) = (side(one), side(other));
                    ui.follow(&turned, "Size", &format!("Vector2({w}, {h})"), &sets)?;
                    ui.follow(&turned, "Offset", &format!("Vector2(-({w}) / 2, -({h}) / 2)"), &sets)?;
                    let clip = c.CreateGeometricClipWithGeometry(&turned)?;
                    clip.SetRotationAngleInDegrees(45.0)?;
                    ui.follow(&clip, "Offset", "Vector2(b.X + b.W / 2, b.Y + b.H / 2)", &sets)?;
                    clip.cast()?
                }
            };
            self.trim.SetClip(&clip)?;
        }
        self.lines.Shapes()?.Clear()?;
        if !round {
            return self.wires(ui, form);
        }
        // A dark line outside of a bright one, which sets glass apart from anything
        // behind. A plain colour does not need it.
        let g = c.CreateRoundedRectangleGeometry()?;
        if !form.plain {
            let out = ui.px(0.5);
            ui.follow(&g, "CornerRadius", &format!("Vector2({ROUND} + {out}, {ROUND} + {out})"), &sets)?;
            ui.follow(&g, "Offset", &format!("Vector2(b.X - {out}, b.Y - {out})"), &sets)?;
            ui.follow(&g, "Size", &format!("Vector2(b.W + {0}, b.H + {0})", out * 2.0), &sets)?;
            let shape = c.CreateSpriteShapeWithGeometry(&g)?;
            shape.SetStrokeThickness(ui.px(1.0))?;
            shape.SetStrokeBrush(&c.CreateColorBrushWithColor(color(BLACK, 0.30))?)?;
            self.lines.Shapes()?.Append(&shape)?;
        }
        // This one is all inside, however wide it is.
        let g = c.CreateRoundedRectangleGeometry()?;
        let less = format!("Max({ROUND} - b.Pen / 2, 0)");
        ui.follow(&g, "CornerRadius", &format!("Vector2({less}, {less})"), &sets)?;
        ui.follow(&g, "Offset", "Vector2(b.X + b.Pen / 2, b.Y + b.Pen / 2)", &sets)?;
        ui.follow(&g, "Size", "Vector2(Max(b.W - b.Pen, 0), Max(b.H - b.Pen, 0))", &sets)?;
        let shape = c.CreateSpriteShapeWithGeometry(&g)?;
        ui.follow(&shape, "StrokeThickness", "b.Pen", &sets)?;
        shape.SetStrokeBrush(&self.edge.0)?;
        self.lines.Shapes()?.Append(&shape)
    }

    /// How far a corner is cut along each side, for a round one of 1.
    fn reach(&self, form: Form, cut: f32) -> String {
        // Something tall would be nothing but its two points.
        if form.corner == Corner::Hex && self.round.1 > 50.0 {
            return "(Min(b.W, b.H) / 2)".into();
        }
        format!("({ROUND} * {})", cut.min(CUT))
    }

    /// Lines along the sides and across the cut corners.
    fn wires(&self, ui: &Ui, form: Form) -> Result<()> {
        let sets = [("b", &self.at)];
        let (one, other) = form.corner.cuts();
        // Further inside, a cut is shorter.
        let inner = |cut: Option<f32>| cut.map_or("0".to_string(), |c| format!("Max(0, {} - b.Pen / 2 * {CUT})", self.reach(form, c)));
        let (a, b) = (inner(one), inner(other));
        let (left, right) = ("b.X + b.Pen / 2", "b.X + b.W - b.Pen / 2");
        let (top, bottom) = ("b.Y + b.Pen / 2", "b.Y + b.H - b.Pen / 2");
        let at = |x: &str, y: &str| format!("Vector2({x}, {y})");
        let mut lines = vec![
            (at(right, &format!("{top} + {b}")), at(right, &format!("{bottom} - {a}"))),
            (at(left, &format!("{bottom} - {b}")), at(left, &format!("{top} + {a}"))),
        ];
        if form.corner == Corner::Bracket {
            let arm = format!("Min(b.W * 0.16, {})", ui.px(22.0));
            for y in [top, bottom] {
                lines.push((at(left, y), at(&format!("{left} + {arm}"), y)));
                lines.push((at(right, y), at(&format!("{right} - {arm}"), y)));
            }
        } else {
            lines.push((at(&format!("{right} - {a}"), bottom), at(&format!("{left} + {b}"), bottom)));
            lines.push((at(&format!("{left} + {a}"), top), at(&format!("{right} - {b}"), top)));
        }
        if one.is_some() {
            lines.push((at(left, &format!("{top} + {a}")), at(&format!("{left} + {a}"), top)));
            lines.push((at(right, &format!("{bottom} - {a}")), at(&format!("{right} - {a}"), bottom)));
        }
        if other.is_some() {
            lines.push((at(&format!("{right} - {b}"), top), at(right, &format!("{top} + {b}"))));
            lines.push((at(&format!("{left} + {b}"), bottom), at(left, &format!("{bottom} - {b}"))));
        }
        for (from, to) in lines {
            let g = ui.c.CreateLineGeometry()?;
            ui.follow(&g, "Start", &from, &sets)?;
            ui.follow(&g, "End", &to, &sets)?;
            let shape = ui.c.CreateSpriteShapeWithGeometry(&g)?;
            ui.follow(&shape, "StrokeThickness", "b.Pen", &sets)?;
            shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            shape.SetStrokeBrush(&self.wire)?;
            self.lines.Shapes()?.Append(&shape)?;
        }
        Ok(())
    }

    /// Its edge is there in any size, not only in the one that it was drawn for.
    pub fn keep(&self) -> Result<()> {
        self.at.InsertScalar(&"Keep".into(), 1.0)
    }

    /// Puts it in its place at once, in pixels.
    pub fn place(&self, (x, y, w, h): (f32, f32, f32, f32)) -> Result<()> {
        for (name, v) in [("X", x), ("Y", y), ("W", w), ("H", h)] {
            self.at.InsertScalar(&name.into(), v)?;
        }
        Ok(())
    }

    /// Takes on a look, and shows what is behind now if that can be seen through it.
    /// `origin` is where the window is on the screen, and `rest` the pane at rest on
    /// the screen. The picture starts where it does. True if what is on it has to
    /// change between black and white.
    pub fn see(&mut self, ui: &Ui, shot: Option<&Shot>, origin: (i32, i32), rest: RECT, look: Look) -> Result<bool> {
        let was = self.dark;
        let shot = shot.filter(|_| !look.flat());
        let light = shot.map_or(0.0, Shot::light);
        self.dark = look.sure().unwrap_or_else(|| deep(light, self.dark));
        let size = ((rest.right - rest.left) as f32, (rest.bottom - rest.top) as f32);
        let corner = look.corner();
        let round = look.skin.map_or(self.round.0, |s| s.round.min(self.round.1));
        self.shape(ui, Form { corner, plain: look.flat() })?;
        self.at.InsertScalar(&"Round".into(), ui.px(round))?;
        self.at.InsertScalar(&"Pen".into(), ui.px(look.skin.map_or(1.0, |s| s.pen)))?;
        let cast = ui.px(round.clamp(1.0, CAST));
        self.at.InsertScalar(&"Cast".into(), cast)?;
        let round = ui.px(round).min(size.0.min(size.1) / 2.0);
        if self.cast.replace((cast, corner)) != Some((cast, corner)) {
            let shade = shadow(cast, corner, ui.px(SOFT), ui.px(DOWN));
            self.shade.SetSurface(&ui.gpu.picture(&shade.pixels, (shade.side, shade.side))?)?;
            self.shade_in.SetInsetsWithValues(shade.inset, shade.inset, shade.inset, shade.inset)?;
        }

        let tint = look.tint(self.dark);
        let mut cover = 1.0;
        if let Some(shot) = shot {
            let frost = look.frost.clamp(0.0, 1.0);
            let per = (
                (shot.area.right - shot.area.left) as f32 / shot.size.0 as f32,
                (shot.area.bottom - shot.area.top) as f32 / shot.size.1 as f32,
            );
            // Nothing behind may be read together with what is on it.
            let blur = match look.skin {
                Some(s) => if look.words { s.blur.max(12.0) } else { s.blur },
                None => if look.words { 12.0 + 8.0 * frost } else { 0.4 + 12.0 * frost.powf(2.6) },
            };
            let blur = ui.px(blur) / per.0;
            let clear = if look.words { 0.42 } else { lens::RIM };
            let mut worst = light;
            let vivid = look.skin.map_or(1.5 + 0.3 * frost, |s| s.vivid);
            if !look.solid {
                let soft = lens::soften(&shot.pixels, shot.size, blur, vivid);
                worst = extreme(&soft, self.dark);
                self.seen.SetSurface(&ui.gpu.picture(&soft, shot.size)?)?;
                self.body.SetOffset(Vector3 {
                    x: (shot.area.left - origin.0) as f32, y: (shot.area.top - origin.1) as f32, z: 0.0,
                })?;
                self.body.SetSize(Vector2 {
                    x: (shot.area.right - shot.area.left) as f32, y: (shot.area.bottom - shot.area.top) as f32,
                })?;
            }
            // Corners that are cut have edges like cut glass, without a curve.
            self.polished = !look.solid && corner == Corner::Round;
            if self.polished {
                let pane = lens::Pane { pixels: lens::soften(&shot.pixels, shot.size, blur * clear, vivid), size: shot.size, per };
                let body = lens::Body {
                    left: (rest.left - shot.area.left) as f32, size, up: 0.0, round, scale: ui.scale, calm: look.words,
                };
                let shine = look.skin.map_or(1.0, |s| (s.edge / USUAL.0).min(1.6)) * if self.dark { 0.8 } else { 1.0 };
                let lit = look.skin.map_or(WHITE, |s| s.line);
                let part = |v: f32| (v * 255.0 + 0.5) as u8;
                let f = lens::frame(&pane, &body, [part(lit.2), part(lit.1), part(lit.0)], shine);
                self.rim.1.SetSurface(&ui.gpu.picture(&f.pixels, f.size)?)?;
                self.rim.0.SetInsetsWithValues(f.inset, f.inset, f.inset, f.inset)?;
                self.at.InsertScalar(&"Per".into(), f.per)?;
                self.at.InsertScalar(&"Bent".into(), round.max(1.0))?;
                self.at.InsertScalar(&"Edge".into(), size.1)?;
            }
            // Brighter things behind need more of it before anything can be read.
            let need = if self.dark { light * 0.45 } else { (1.0 - light) * 0.5 };
            cover = match look {
                Look { solid: true, .. } => 1.0,
                Look { words: true, .. } => self::cover(worst, bright(tint), self.dark).max(look.skin.map_or(0.34 + 0.3 * frost, |s| s.cover)),
                _ => look.skin.map_or(0.02 + 0.6 * frost.powf(2.5), |s| s.cover).max(0.0) + need * 0.5,
            }.min(if look.words { 1.0 } else { 0.94 });
        }
        for v in [&self.body, &self.rim.2] {
            v.SetIsVisible(shot.is_some() && !look.solid)?;
        }
        self.rim.2.SetIsVisible(self.polished && shot.is_some() && !look.solid)?;
        self.tint.SetColor(color(tint, cover))?;

        let strong = if self.dark { 1.0 } else { 1.7 };
        let (line, lit, edge) = match look.skin {
            Some(s) => (s.line, s.shine / if look.flat() { 1.0 } else { USUAL.1 }, s.edge),
            None => (WHITE, strong, 0.0),
        };
        for (stop, (_, own, plain)) in self.light.iter().zip(ABOVE) {
            stop.SetColor(color(line, if look.flat() { plain } else { own } * lit))?;
        }
        for (stop, (_, a)) in self.edge.1.iter().zip(GLINT) {
            let a = match look.skin {
                // The same all the way round, as on the island.
                Some(_) if look.flat() => edge,
                Some(_) => a * 0.7 * edge / USUAL.0 + (edge - USUAL.0).max(0.0),
                None => a * 0.7 * strong,
            };
            stop.SetColor(color(line, a))?;
        }
        self.wire.SetColor(color(line, edge))?;
        Ok(was != self.dark)
    }

    /// Lights up at a place in pixels, or goes dark again.
    pub fn glow(&self, ui: &Ui, at: Option<(f32, f32)>, strength: f32) -> Result<()> {
        if let Some((x, y)) = at {
            self.touch.InsertScalar(&"X".into(), x)?;
            self.touch.InsertScalar(&"Y".into(), y)?;
        }
        ui.ease(&self.touch, "Glow", strength, if strength > 0.0 { 140 } else { 420 })
    }
}

/// How strong the second line of something is, over the glass.
pub const SECOND: f32 = 0.74;

/// How much of the colour it takes until even small words can be read over the worst
/// part of what is behind.
fn cover(worst: f32, tint: f32, dark: bool) -> f32 {
    let most = if dark { 0.35 } else { 0.66 };
    let far = if dark { worst - most } else { most - worst };
    if far <= 0.0 { 0.0 } else { (far / (worst - tint).abs()).clamp(0.0, 1.0) }
}

/// How bright the brightest part of a blurred picture is, or the darkest one for
/// black words. A few single pixels do not count.
fn extreme(pixels: &[u8], dark: bool) -> f32 {
    let mut count = [0u32; 256];
    let all = pixels.as_chunks::<4>().0;
    all.iter().for_each(|p| count[(0.0722 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.2126 * p[2] as f32) as usize] += 1);
    let mut left = (all.len() / 200) as u32;
    let mut ends = |v: &usize| {
        let over = count[*v] > left;
        left = left.saturating_sub(count[*v]);
        over
    };
    let found = if dark { (0..256).rev().find(&mut ends) } else { (0..256).find(&mut ends) };
    found.unwrap_or(if dark { 0 } else { 255 }) as f32 / 255.0
}

/// Whether something is dark enough for white words. It takes a clear change to
/// flip, so that it does not flicker.
pub fn deep(light: f32, before: bool) -> bool {
    light < if before { 0.62 } else { 0.48 }
}

/// Every so many pixels of the shadow become one.
const FINE: f32 = 2.0;

struct Shade {
    pixels: Vec<u8>,
    side: u32,
    inset: f32,
}

/// How far a shadow reaches past its pane.
fn margin(soft: f32, down: f32) -> f32 {
    (soft * 2.4 + down).ceil()
}

/// The shadow of a pane, with a hole where the pane is, as that is see-through.
/// Lengths are in pixels. Its middle may be stretched.
fn shadow(round: f32, corner: Corner, soft: f32, down: f32) -> Shade {
    let margin = margin(soft, down);
    let inset = ((margin + round) / FINE).ceil() + 1.0;
    let side = inset as u32 * 2 + 1;
    let half = side as f32 * FINE / 2.0;
    let pane = half - margin;
    let cuts = corner.cuts();
    let curve = if corner == Corner::Round { round } else { 0.0 };
    // How far outside of the pane a place is.
    let away = |x: f32, y: f32| {
        let (a, b) = (x.abs() - (pane - curve), y.abs() - (pane - curve));
        let out = a.max(0.0).hypot(b.max(0.0)) + a.max(b).min(0.0) - curve;
        let cut = if (x < 0.0) == (y < 0.0) { cuts.0 } else { cuts.1 };
        cut.map_or(out, |c| out.max((a + b + round * c.min(1.0)) * std::f32::consts::FRAC_1_SQRT_2))
    };
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for i in 0..side * side {
        let x = ((i % side) as f32 + 0.5) * FINE - half;
        let y = ((i / side) as f32 + 0.5) * FINE - half;
        let out = (away(x, y) / FINE + 0.5).clamp(0.0, 1.0);
        // Half as dark right at the edge of what casts it.
        let far = away(x, y - down) / soft;
        let fall = 0.5 - 0.5 * (far * 1.1).tanh();
        pixels.extend([0, 0, 0, (255.0 * DARK * 1.5 * fall * out).min(255.0) as u8]);
    }
    Shade { pixels, side, inset }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At least 4.5 to 1, as is asked of small words, for the dock's own glass and
    /// for every theme of the island.
    #[test]
    fn words_can_be_read_over_anything() {
        let line = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let seen = |c: Rgb| 0.2126 * line(c.0) + 0.7152 * line(c.1) + 0.0722 * line(c.2);
        let mix = |a: Rgb, b: Rgb, part: f32| (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part, a.2 + (b.2 - a.2) * part);
        let looks = crate::look::tests::themes().into_iter().map(|s| (Some(s), !s.paper)).chain([(None, true), (None, false)]);
        for (skin, dark) in looks {
            let look = Look { frost: 0.0, words: true, solid: false, dark: Some(dark), skin };
            let tint = look.tint(dark);
            for worst in (0..=20).map(|v| v as f32 / 20.0) {
                let c = if look.flat() { 1.0 } else { cover(worst, bright(tint), dark).max(skin.map_or(0.34, |s| s.cover)) };
                let back = mix((worst, worst, worst), tint, c);
                let ink = if dark { WHITE } else { (0.05, 0.05, 0.05) };
                let word = mix(back, ink, SECOND);
                let (a, b) = (seen(word).max(seen(back)) + 0.05, seen(word).min(seen(back)) + 0.05);
                assert!(a / b >= 4.5, "{:.2} over {worst}, dark {dark}, {skin:?}", a / b);
            }
        }
    }

    #[test]
    fn the_worst_part_counts_and_not_a_speck() {
        let mut p = [30, 30, 30, 255].repeat(1000);
        p[0..4].fill(255);
        assert!((extreme(&p, true) - 30.0 / 255.0).abs() < 0.01);
        p[0..200].fill(255);
        assert_eq!(extreme(&p, true), 1.0);
        assert!((extreme(&p, false) - 30.0 / 255.0).abs() < 0.01);
    }

    #[test]
    fn the_shadow_is_only_outside_and_ends_before_its_border() {
        let s = shadow(30.0, Corner::Round, 15.0, 7.0);
        let at = |x: u32, y: u32| s.pixels[((y * s.side + x) * 4 + 3) as usize];
        let (middle, last) = (s.side / 2, s.side - 1);
        let edge = (margin(15.0, 7.0) / FINE) as u32;
        assert_eq!(at(middle, middle), 0);
        assert!(at(middle, last - edge + 2) > 20, "below it");
        assert!(at(middle, last - edge + 2) > at(middle, edge - 2), "less above");
        assert!(at(0, 0) == 0 && at(middle, 0) <= 1 && at(middle, last) <= 6, "{}", at(middle, last));
    }

    #[test]
    fn a_corner_that_is_cut_has_its_shadow_right_beside_it() {
        let hole = |corner| {
            let s = shadow(30.0, corner, 15.0, 7.0);
            let edge = (margin(15.0, 7.0) / FINE) as u32;
            let at = |x: u32, y: u32| s.pixels[((y * s.side + x) * 4 + 3) as usize] == 0;
            let far = s.side - 1 - edge - 2;
            // The lower corners, right and left, just inside of a square.
            (at(far, far), at(edge + 2, far))
        };
        assert_eq!((hole(Corner::Sharp), hole(Corner::Cut), hole(Corner::Slash)), ((true, true), (false, false), (false, true)));
        assert_eq!((hole(Corner::Round), hole(Corner::Backslash)), ((false, false), (true, false)));
    }
}
