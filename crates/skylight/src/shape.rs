//! The island's body, morphed by compositor springs, and what it is made of.

use crate::island::pull::Bend;
#[cfg(windows)]
use crate::lens;
use crate::render::{blur, path};
use crate::angel::Angel;
use crate::ribbon::Ribbon;
use crate::snow::Snow;
use crate::tree::Tree;
use crate::theme::{rgb, Back, Corner, Theme};
use crate::ui::{ms, Ui};
use crate::views::parts::color;
use crate::views::{EXPANDED_WIDTH, PILL};
use std::cell::Cell;
use windows::core::{Interface, Result, HSTRING};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::*;

/// Curve from the edge of the screen into the side of the notch.
pub const EAR: f32 = 9.0;
/// Part of a notch above the edge of the screen, which hides its round top.
const ABOVE: f32 = 60.0;
/// How far below a camera the black of an open island fades out.
const FADE: f32 = 56.0;
/// Smallest area a picture fills, so it does not zoom while the island opens.
const PICTURE: (f32, f32) = (EXPANDED_WIDTH, 252.0);
const WHITE: (f32, f32, f32) = (1.0, 1.0, 1.0);
/// How far a cut corner reaches along each side, for a round one of 1. Like
/// this the cut touches the curve in its middle, so what fits beside a round
/// corner fits beside a cut one.
const CUT: f32 = 0.586;
/// How strong the light from above is, from top to bottom, and beside a notch.
const LIGHT: [(f32, f32); 3] = [(0.0, 0.34), (0.45, 0.07), (1.0, 0.0)];
const BESIDE: f32 = 0.32;
/// Light on the edge of glass from above on the left, and what comes out on the
/// other side: places from corner to corner, and how strong it is there.
pub const GLINT: [(f32, f32); 5] = [(0.0, 1.0), (0.22, 0.38), (0.5, 0.12), (0.8, 0.22), (1.0, 0.62)];
/// How long an outline and light colour fade takes when the song changes.
const LINE_FADE_MS: u64 = 400;

pub struct Shape {
    /// Size at rest, which the springs move.
    size: CompositionPropertySet,
    /// Horizontal centre, what a pull adds, and what the style asks for.
    place: CompositionPropertySet,
    body: CompositionRoundedRectangleGeometry,
    pub root: ContainerVisual,
    /// Everything below the views.
    skin: ContainerVisual,
    /// The views, cut to the box of the body, and in `hold` to its corners.
    frame: ContainerVisual,
    hold: ContainerVisual,
    corner: Corner,
    paint: Option<Paint>,
    /// Children here are clipped to the outline.
    pub content: ContainerVisual,
    /// The same for what stays put when the views slide.
    pub lodge: ContainerVisual,
    /// Pill-sized box that stays centred on the shape as it slides.
    pub pinned: ContainerVisual,
    /// How far the content sits below its usual place, and to the side of it.
    low: f32,
    aside: f32,
    /// Corner radius of the theme, and the one in use.
    corners: (f32, f32),
    /// Height of the camera housing it hangs against, and whether it is black
    /// all over to match, as it is while closed.
    camera: Option<f32>,
    sealed: bool,
    /// Size and middle it was last asked to take, for the snow and the glass.
    rest: (f32, f32),
    center: f32,
    /// What the edge of the glass was last drawn for.
    #[cfg(windows)]
    polished: Option<(lens::Look, lens::Body)>,
}

/// What lies under the colour, if anything does.
#[derive(Clone, Copy)]
pub enum Under<'a> {
    Nothing,
    /// The screen behind the island, which on Windows is blurred already. It has
    /// a brush for this, but that stays black on some computers and its blur
    /// cannot be changed.
    Screen(&'a CompositionSurfaceBrush),
    /// And its height for a width of 1.
    Picture(&'a CompositionSurfaceBrush, f32),
}

/// What can be changed without building the skin again.
struct Paint {
    back: Back,
    notch: bool,
    corner: Corner,
    /// These show the screen behind the island.
    screens: Vec<SpriteVisual>,
    tints: Vec<CompositionColorBrush>,
    /// The picture or what is behind the glass, and what blurs it.
    behind: Option<CompositionBrush>,
    haze: Option<CompositionEffectBrush>,
    /// The curve along the edge of glass, and the picture of it.
    #[cfg(windows)]
    rim: Option<(CompositionNineGridBrush, CompositionSurfaceBrush)>,
    /// Light on the edge of glass, and how strong it is.
    glint: Vec<(CompositionColorGradientStop, f32)>,
    /// Outline from top to bottom, and the light from above.
    edge: [CompositionColorGradientStop; 2],
    /// The same around cut corners, where it is as strong all over, except
    /// below a camera.
    wire: [CompositionColorGradientStop; 2],
    strokes: Vec<CompositionSpriteShape>,
    /// Lines beside a notch, and which way is inside.
    curves: Vec<(ShapeVisual, f32)>,
    ears: Vec<CompositionColorBrush>,
    shine: Vec<SpriteVisual>,
    /// The colours of that light, and how strong each is.
    light: Vec<(CompositionColorGradientStop, f32)>,
    beside: Vec<CompositionColorBrush>,
    /// Against a camera: the black that covers it all while closed, and the
    /// outline that shows only when open.
    camera: Option<f32>,
    black: Vec<SpriteVisual>,
    lines: Vec<ShapeVisual>,
    snow: Option<Snow>,
    tree: Option<Tree>,
    ribbon: Option<Ribbon>,
    angel: Option<Angel>,
    /// Last applied outline parameters so unchanged refreshes do not restart an
    /// in-flight colour transition.
    line_state: Cell<Option<LineState>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct LineState {
    line: [u8; 3],
    tint: [u8; 3],
    edge: u32,
    shine: u32,
    cover: u32,
    apple: bool,
}

/// Size of a corner. In a low body it is half the height.
const ROUND: &str = "Min((b.Size.Y - p.up) / 2, p.round)";

/// Whether the glass is Apple's own, which darkens what is behind it and lights
/// its rim by itself.
pub fn apple_glass() -> bool {
    #[cfg(target_os = "macos")]
    return skylight_mac::host::liquid_glass();
    #[cfg(not(target_os = "macos"))]
    false
}

/// How far inside the edge the middle of the outline is. The usual one is on it.
fn inset(theme: &Theme) -> f32 {
    (theme.pen as f32 - 1.0) / 2.0
}

/// How far the corners are cut, if they are: the upper left and lower right
/// one, and the two others. None stays square.
fn cuts(corner: Corner) -> Option<(Option<String>, Option<String>)> {
    let cut = || Some(format!("{ROUND} * {CUT}"));
    let hex = || Some("Min((b.Size.Y - p.up) / 2, b.Size.X / 2)".to_owned());
    match corner {
        Corner::Round => None,
        Corner::Cut => Some((cut(), cut())),
        Corner::Slash => Some((cut(), None)),
        Corner::Backslash => Some((None, cut())),
        Corner::Sharp | Corner::Bracket => Some((None, None)),
        Corner::Hex => Some((hex(), hex())),
    }
}

/// Which part of the skin a stack of layers is for.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Body,
    Left,
    Right,
}

impl Shape {
    /// All sizes in DIPs; `center` is measured from the canvas left edge.
    pub fn new(ui: &Ui, canvas: (f32, f32), center: f32, size: (f32, f32)) -> Result<Self> {
        let c = &ui.c;
        let (to, place) = (c.CreatePropertySet()?, c.CreatePropertySet()?);
        to.InsertVector2(&"to".into(), ui.v2(size))?;
        for (name, value) in [("x", center), ("wide", 0.0), ("tall", 0.0), ("up", 0.0), ("round", 42.0)] {
            place.InsertScalar(&name.into(), value * ui.scale)?;
        }
        // Round corners in full or not at all, how far inside the outline runs,
        // and how a picture sits.
        for (name, value) in [("soft", 1.0), ("in", 0.0), ("aspect", 1.0), ("zoom", 1.0), ("across", 0.5), ("down", 0.5)] {
            place.InsertScalar(&name.into(), value)?;
        }
        let body = c.CreateRoundedRectangleGeometry()?;
        let root = c.CreateContainerVisual()?;
        root.SetSize(ui.v2(canvas))?;
        let (skin, hold, frame) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let content = c.CreateContainerVisual()?;
        for (v, on) in [(&skin, &root), (&hold, &root), (&frame, &hold)] {
            v.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            on.Children()?.InsertAtTop(v)?;
        }
        content.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        frame.Children()?.InsertAtTop(&content)?;
        let lodge = c.CreateContainerVisual()?;
        lodge.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        frame.Children()?.InsertAtTop(&lodge)?;
        frame.SetClip(&c.CreateGeometricClipWithGeometry(&body)?)?;
        let pinned = c.CreateContainerVisual()?;
        pinned.SetSize(ui.v2((PILL, PILL)))?;
        content.Children()?.InsertAtTop(&pinned)?;
        let me = Self {
            size: to, place, body, root, skin, frame, hold, corner: Corner::Round, paint: None, content, lodge, pinned,
            low: 0.0, aside: 0.0, corners: (42.0, 42.0), camera: None, sealed: false, rest: size, center,
            #[cfg(windows)]
            polished: None,
        };

        // Everything follows the animated values every frame.
        let size = "Vector2(Max(0, m.to.X + p.wide), Max(0, m.to.Y + p.tall) + p.up)";
        me.follow(ui, &me.body, "Size", size)?;
        me.follow(ui, &me.body, "Offset", "Vector2(p.x - b.Size.X / 2, -p.up)")?;
        me.follow(ui, &me.body, "CornerRadius", &format!("Vector2({ROUND} * p.soft, {ROUND} * p.soft)"))?;
        me.follow(ui, &me.skin, "Opacity", "Clamp((b.Size.Y - p.up) / 8, 0, 1)")?;
        let half = PILL / 2.0 * ui.scale;
        me.follow(ui, &me.pinned, "Offset", &format!("Vector3(p.x - {half}, 0, 0)"))?;
        Ok(me)
    }

    /// Ties a property to the animated values: `m.to` is the size at rest, `p`
    /// the placement and `b` the body as it is drawn.
    fn follow<T: Interface>(&self, ui: &Ui, on: &T, what: &str, how: &str) -> Result<()> {
        let e = ui.c.CreateExpressionAnimationWithExpression(&how.into())?;
        e.SetReferenceParameter(&"m".into(), &self.size)?;
        e.SetReferenceParameter(&"p".into(), &self.place)?;
        e.SetReferenceParameter(&"b".into(), &self.body)?;
        on.cast::<CompositionObject>()?.StartAnimation(&HSTRING::from(what), &e)
    }

    /// Box that stays at the left end while the shape stretches.
    pub fn left_box(&self, ui: &Ui) -> Result<ContainerVisual> {
        let v = ui.c.CreateContainerVisual()?;
        self.follow(ui, &v, "Offset", "Vector3(p.x - b.Size.X / 2, 0, 0)")?;
        self.content.Children()?.InsertAtTop(&v)?;
        Ok(v)
    }

    /// Makes room for a taller or shorter canvas.
    pub fn reach(&self, ui: &Ui, canvas: (f32, f32)) -> Result<()> {
        self.root.SetSize(ui.v2(canvas))
    }

    pub fn morph(&mut self, ui: &Ui, size: (f32, f32)) -> Result<()> {
        self.rest = size;
        self.fall(ui)?;
        ui.spring_v2(&self.size, "to", ui.v2(size))
    }

    pub fn slide(&mut self, ui: &Ui, center: f32) -> Result<()> {
        self.center = center;
        ui.spring(&self.place, "x", center * ui.scale)
    }

    /// Follows the fingers. `ms` is how quickly.
    pub fn bend(&self, ui: &Ui, to: Bend, ms: u64) -> Result<()> {
        ui.ease(&self.root, "Offset.X", to.shift * ui.scale, ms)?;
        ui.ease(&self.place, "wide", to.wide * ui.scale, ms)?;
        ui.ease(&self.place, "tall", to.tall * ui.scale, ms)?;
        ui.ease(&self.content, "Opacity", 1.0 - to.fade, ms)
    }

    /// Springs back from a pull. `speed` is what it had, in DIPs a second.
    pub fn relax(&mut self, ui: &Ui, speed: f32) -> Result<()> {
        // A gentle push only stirs up the snow.
        if speed.abs() > 60.0 {
            self.jolt(ui, speed / 900.0, 0.35 + speed.abs() / 1500.0)?;
        }
        ui.spring_on(&self.root, "Offset.X", 0.0, speed * ui.scale)?;
        ui.spring(&self.place, "wide", 0.0)?;
        ui.spring(&self.place, "tall", 0.0)?;
        ui.ease(&self.content, "Opacity", 1.0, 240)
    }

    /// Gives a little below what lands in it, after `wait` milliseconds.
    pub fn catch(&self, ui: &Ui, wait: u64) -> Result<()> {
        if !ui.motion {
            return Ok(());
        }
        let a = ui.c.CreateScalarKeyFrameAnimation()?;
        for (at, by) in [(0.0, 0.0), (0.3, 5.0), (0.7, -1.0), (1.0, 0.0)] {
            a.InsertKeyFrame(at, by * ui.scale)?;
        }
        a.SetDuration(ms(300))?;
        a.SetDelayTime(ms(wait))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
        self.place.StartAnimation(&HSTRING::from("tall"), &a)
    }

    /// Shakes the snow, if there is any.
    fn jolt(&mut self, ui: &Ui, push: f32, force: f32) -> Result<()> {
        self.snow().map_or(Ok(()), |s| s.shake(ui, push, force))
    }

    /// Leans to the side, for a pointer that only hovers.
    pub fn lean(&self, ui: &Ui, to: f32) -> Result<()> {
        ui.ease(&self.root, "Offset.X", to * ui.scale, 180)
    }

    /// Brings the next view in from the right, or from the left with -1.
    pub fn enter(&mut self, ui: &Ui, way: f32) -> Result<()> {
        if !ui.motion {
            return Ok(());
        }
        // The snow goes along with the cards.
        self.jolt(ui, -way, 1.0)?;
        self.content.StopAnimation(&"Offset.X".into())?;
        self.content.SetOffset(Vector3 { x: (self.aside + way * 54.0) * ui.scale, y: self.low * ui.scale, z: 0.0 })?;
        ui.spring(&self.content, "Offset.X", self.aside * ui.scale)
    }

    /// Fades a body that hides behind another one, which glass would show.
    pub fn appear(&self, ui: &Ui, on: bool) -> Result<()> {
        ui.ease(&self.root, "Opacity", if on { 1.0 } else { 0.0 }, if on { 90 } else { 260 })
    }

    /// Moves the content down, or up with less than zero.
    pub fn lower(&mut self, ui: &Ui, by: f32) -> Result<()> {
        if self.low == by {
            return Ok(());
        }
        self.low = by;
        ui.spring(&self.content, "Offset.Y", by * ui.scale)
    }

    /// Moves the content to the side, by whole pixels so that text stays sharp.
    pub fn shift(&mut self, ui: &Ui, by: f32) -> Result<()> {
        let by = (by * ui.scale).round() / ui.scale;
        if self.aside == by {
            return Ok(());
        }
        self.aside = by;
        ui.spring(&self.content, "Offset.X", by * ui.scale)
    }

    /// Moves the whole shape down.
    pub fn hang(&self, ui: &Ui, by: f32) -> Result<()> {
        ui.spring(&self.root, "Offset.Y", by * ui.scale)
    }

    /// Tighter corners than the theme's, or the theme's again.
    pub fn tighten(&mut self, ui: &Ui, to: Option<f32>) -> Result<()> {
        let round = to.map_or(self.corners.0, |r| r.min(self.corners.0));
        if self.corners.1 == round {
            return Ok(());
        }
        self.corners.1 = round;
        ui.ease(&self.place, "round", round * ui.scale, 180)
    }

    /// Takes on a look. Small changes happen in place, so sliders stay smooth.
    pub fn dress(&mut self, ui: &Ui, theme: &Theme, fill: [u8; 3], notch: bool, under: Under) -> Result<()> {
        self.place.InsertScalar(&"up".into(), if notch { ABOVE * ui.scale } else { 0.0 })?;
        self.place.InsertScalar(&"round".into(), theme.round as f32 * ui.scale)?;
        self.corners = (theme.round as f32, theme.round as f32);
        // A wide outline grows inwards, as there is no room above the island.
        self.place.InsertScalar(&"in".into(), inset(theme) * ui.scale)?;
        self.cut(ui, theme.corner)?;
        let spot = theme.spot();
        for (name, value) in [("zoom", spot.zoom), ("across", spot.across), ("down", spot.down)] {
            self.place.InsertScalar(&name.into(), value as f32 / 100.0)?;
        }
        if let Under::Picture(_, aspect) = under {
            self.place.InsertScalar(&"aspect".into(), aspect)?;
        }
        // Without its picture that theme is a plain colour.
        let back = match under {
            Under::Nothing => Back::Solid,
            Under::Screen(_) => Back::Glass,
            Under::Picture(..) => Back::Picture,
        };
        // The brush stays the same when its picture changes.
        let same = self.paint.as_ref().is_some_and(|p| {
            (p.back, p.notch, p.corner, p.camera, p.snow.is_some(), p.tree.is_some(), p.ribbon.is_some(), p.angel.is_some())
                == (back, notch, self.corner, self.camera, theme.snow, theme.tree, theme.ribbon, theme.angel)
        });
        if !same {
            self.skin.Children()?.RemoveAll()?;
            let paint = self.build(ui, back, notch, theme, under)?;
            paint.seal(ui, self.sealed, None)?;
            self.paint = Some(paint);
            self.fall(ui)?;
        }
        match &self.paint {
            Some(paint) => paint.tune(ui, theme, fill, false),
            None => Ok(()),
        }
    }

    /// Updates only the outline, light colour, and optional cover background tint
    /// in place, optionally fading over when animations are enabled.
    pub fn set_line(&self, ui: &Ui, theme: &Theme, fill: [u8; 3], animate: bool) -> Result<()> {
        match &self.paint {
            Some(paint) => paint.tune_line(ui, theme, fill, animate),
            None => Ok(()),
        }
    }

    /// Tells the snow and the trees what they are in.
    fn fall(&mut self, ui: &Ui) -> Result<()> {
        let (size, open) = (self.rest, !self.sealed);
        if let Some(tree) = self.paint.as_mut().and_then(|p| p.tree.as_mut()) {
            tree.fit(ui, open)?;
        }
        if let Some(ribbon) = self.paint.as_mut().and_then(|p| p.ribbon.as_mut()) {
            ribbon.fit(ui, open)?;
        }
        if let Some(angel) = self.paint.as_mut().and_then(|p| p.angel.as_mut()) {
            angel.fit(ui, open)?;
        }
        self.snow().map_or(Ok(()), |s| s.fit(ui, size, open))
    }

    fn snow(&mut self) -> Option<&mut Snow> {
        self.paint.as_mut().and_then(|p| p.snow.as_mut())
    }

    /// Changes the style of the corners, for the views as well.
    fn cut(&mut self, ui: &Ui, to: Corner) -> Result<()> {
        if self.corner == to {
            return Ok(());
        }
        self.corner = to;
        self.place.InsertScalar(&"soft".into(), if to == Corner::Round { 1.0 } else { 0.0 })?;
        // A clip cannot be taken off again, so the views move to a new box.
        let hold = ui.c.CreateContainerVisual()?;
        hold.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        self.trim(ui, &hold)?;
        self.hold.Children()?.Remove(&self.frame)?;
        self.root.Children()?.Remove(&self.hold)?;
        hold.Children()?.InsertAtTop(&self.frame)?;
        self.root.Children()?.InsertAtTop(&hold)?;
        self.hold = hold;
        Ok(())
    }

    /// Cuts the corners off everything in `on`, if that is the style.
    ///
    /// The compositor can only move boxes by itself, not other outlines. So
    /// this is a second box, turned by an eighth, that takes the corners off
    /// the first one.
    fn trim(&self, ui: &Ui, on: &ContainerVisual) -> Result<()> {
        let Some((one, other)) = cuts(self.corner) else { return Ok(()) };
        let (c, half) = (&ui.c, std::f32::consts::FRAC_1_SQRT_2);
        let side = |cut: Option<String>| match cut {
            Some(cut) => format!("Max(0, b.Size.X + b.Size.Y - 2 * {cut}) * {half}"),
            // Clear of the corners, which stay square.
            None => format!("(b.Size.X + b.Size.Y + {}) * {half}", 16.0 * ui.scale),
        };
        let turned = c.CreateRoundedRectangleGeometry()?;
        self.follow(ui, &turned, "Size", &format!("Vector2({}, {})", side(one), side(other)))?;
        self.follow(ui, &turned, "Offset", "Vector2(-this.Target.Size.X / 2, -this.Target.Size.Y / 2)")?;
        let clip = c.CreateGeometricClipWithGeometry(&turned)?;
        clip.SetRotationAngleInDegrees(45.0)?;
        self.follow(ui, &clip, "Offset", "Vector2(p.x, b.Size.Y / 2 - p.up)")?;
        on.SetClip(&clip)
    }

    /// Lines along the sides and across the cut corners.
    fn wire(&self, ui: &Ui, on: &ShapeVisual, ink: &CompositionLinearGradientBrush, paint: &mut Paint) -> Result<()> {
        let Some((one, other)) = cuts(self.corner) else { return Ok(()) };
        // Further inside, a cut is shorter.
        let inner = |cut: &Option<String>| cut.as_ref().map_or("0".into(), |c| format!("Max(0, {c} - p.in * {CUT})"));
        let (a, b) = (inner(&one), inner(&other));
        let (left, right) = ("p.x - b.Size.X / 2 + p.in", "p.x + b.Size.X / 2 - p.in");
        let (top, bottom) = ("p.in - p.up", "b.Size.Y - p.up - p.in");
        let at = |x: &str, y: &str| format!("Vector2({x}, {y})");
        let lines = if self.corner == Corner::Bracket {
            let arm = format!("Min(b.Size.X * 0.16, {})", 22.0 * ui.scale);
            let mut segs = vec![
                // Left vertical cap and bottom arm.
                (at(left, top), at(left, bottom)),
                (at(left, bottom), at(&format!("{left} + {arm}"), bottom)),
                // Right vertical cap and bottom arm.
                (at(right, top), at(right, bottom)),
                (at(right, bottom), at(&format!("{right} - {arm}"), bottom)),
            ];
            if !paint.notch {
                segs.push((at(left, top), at(&format!("{left} + {arm}"), top)));
                segs.push((at(right, top), at(&format!("{right} - {arm}"), top)));
            }
            segs
        } else {
            let mut segs = vec![
                (at(right, &format!("{top} + {b}")), at(right, &format!("{bottom} - {a}"))),
                (at(&format!("{right} - {a}"), bottom), at(&format!("{left} + {b}"), bottom)),
                (at(left, &format!("{bottom} - {b}")), at(left, &format!("{top} + {a}"))),
            ];
            if one.is_some() {
                segs.push((at(right, &format!("{bottom} - {a}")), at(&format!("{right} - {a}"), bottom)));
            }
            if other.is_some() {
                segs.push((at(&format!("{left} + {b}"), bottom), at(left, &format!("{bottom} - {b}"))));
            }
            // The top of a notch is above the screen.
            if !paint.notch {
                segs.push((at(&format!("{left} + {a}"), top), at(&format!("{right} - {b}"), top)));
                if one.is_some() {
                    segs.push((at(left, &format!("{top} + {a}")), at(&format!("{left} + {a}"), top)));
                }
                if other.is_some() {
                    segs.push((at(&format!("{right} - {b}"), top), at(right, &format!("{top} + {b}"))));
                }
            }
            segs
        };
        for (from, to) in lines {
            let line = ui.c.CreateLineGeometry()?;
            self.follow(ui, &line, "Start", &from)?;
            self.follow(ui, &line, "End", &to)?;
            let shape = ui.c.CreateSpriteShapeWithGeometry(&line)?;
            shape.SetStrokeBrush(ink)?;
            shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            on.Shapes()?.Append(&shape)?;
            paint.strokes.push(shape);
        }
        Ok(())
    }

    /// Takes note of the camera housing it hangs against, by its height. True
    /// when it has to be dressed again for that.
    pub fn meet(&mut self, camera: Option<f32>) -> bool {
        let changed = self.camera != camera;
        self.camera = camera;
        changed
    }

    /// Against a camera it is black while closed, whatever it is made of, so
    /// that the two read as one. Open, only its top stays black.
    pub fn seal(&mut self, ui: &Ui, closed: bool) -> Result<()> {
        if self.sealed == closed {
            return Ok(());
        }
        self.sealed = closed;
        self.paint.as_ref().map_or(Ok(()), |p| p.seal(ui, closed, Some(220)))
    }

    /// What was seen of the screen covers this many pixels.
    pub fn seen(&self, size: (u32, u32)) -> Result<()> {
        for v in self.paint.iter().flat_map(|p| &p.screens) {
            v.SetSize(Vector2 { x: size.0 as f32, y: size.1 as f32 })?;
        }
        Ok(())
    }

    fn build(&self, ui: &Ui, back: Back, notch: bool, theme: &Theme, under: Under) -> Result<Paint> {
        let c = &ui.c;
        let (behind, haze) = match under {
            Under::Nothing => (None, None),
            Under::Screen(image) if cfg!(windows) => (Some(image.cast()?), None),
            Under::Screen(image) | Under::Picture(image, _) => {
                let haze = blur::brush(&blur::backdrop(c)?, image)?;
                (Some(haze.cast()?), Some(haze))
            }
        };
        let stop = |at| c.CreateColorGradientStopWithOffsetAndColor(at, color(WHITE, 0.0));
        let mut paint = Paint {
            back, notch, behind, haze, corner: self.corner,
            screens: vec![], glint: vec![],
            #[cfg(windows)]
            rim: None,
            tints: vec![], ears: vec![], shine: vec![], light: vec![], beside: vec![],
            wire: [stop(0.0)?, stop(1.0)?], strokes: vec![], curves: vec![],
            edge: [stop(0.0)?, stop(1.0)?],
            camera: self.camera, black: vec![], lines: vec![],
            snow: if theme.snow { Some(Snow::new(ui)?) } else { None },
            tree: if theme.tree { Some(Tree::new(ui)?) } else { None },
            angel: if theme.angel { Some(Angel::new(ui, [theme.tint, theme.line])?) } else { None },
            ribbon: if theme.ribbon { Some(Ribbon::new(ui, notch, theme.line)?) } else { None },
            line_state: Cell::new(None),
        };
        // Cut corners have edges like cut glass, without a curve.
        #[cfg(windows)]
        if back == Back::Glass && self.corner == Corner::Round {
            let (brush, image) = (c.CreateNineGridBrush()?, c.CreateSurfaceBrush()?);
            image.SetStretch(CompositionStretch::Fill)?;
            brush.SetSource(&image)?;
            brush.SetIsCenterHollow(true)?;
            paint.rim = Some((brush, image));
        }
        let put = self.skin.Children()?;
        let fill = c.CreateContainerVisual()?;
        fill.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        self.trim(ui, &fill)?;
        put.InsertAtTop(&fill)?;
        self.stack(ui, &fill, &self.body.cast()?, Part::Body, &mut paint)?;

        let outline = c.CreateShapeVisual()?;
        outline.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        // Outline, fading downwards like light from above.
        let line = c.CreateLinearGradientBrush()?;
        line.SetMappingMode(CompositionMappingMode::Absolute)?;
        line.SetStartPoint(Vector2 { x: 0.0, y: 0.0 })?;
        line.SetEndPoint(Vector2 { x: 0.0, y: 130.0 * ui.scale })?;
        for stop in if self.corner == Corner::Round { &paint.edge } else { &paint.wire } {
            line.ColorStops()?.Append(stop)?;
        }
        if self.corner == Corner::Round {
            let rim = c.CreateRoundedRectangleGeometry()?;
            self.follow(ui, &rim, "Size", "Vector2(Max(0, b.Size.X - 2 * p.in), Max(0, b.Size.Y - 2 * p.in))")?;
            self.follow(ui, &rim, "Offset", "Vector2(p.x - b.Size.X / 2 + p.in, p.in - p.up)")?;
            let round = format!("Max(0, {ROUND} - p.in)");
            self.follow(ui, &rim, "CornerRadius", &format!("Vector2({round}, {round})"))?;
            let shape = c.CreateSpriteShapeWithGeometry(&rim)?;
            shape.SetStrokeBrush(&line)?;
            outline.Shapes()?.Append(&shape)?;
            paint.strokes.push(shape);
            if back == Back::Glass {
                // The light comes from above on the left, and some goes right through.
                let light = c.CreateLinearGradientBrush()?;
                light.SetStartPoint(Vector2 { x: 0.0, y: 0.0 })?;
                light.SetEndPoint(Vector2 { x: 1.0, y: 1.0 })?;
                for (at, part) in GLINT {
                    let stop = stop(at)?;
                    light.ColorStops()?.Append(&stop)?;
                    paint.glint.push((stop, part));
                }
                let shape = c.CreateSpriteShapeWithGeometry(&rim)?;
                shape.SetStrokeBrush(&light)?;
                outline.Shapes()?.Append(&shape)?;
                paint.strokes.push(shape);
            }
        } else {
            self.wire(ui, &outline, &line, &mut paint)?;
        }
        put.InsertAtTop(&outline)?;
        paint.lines.push(outline.clone());
        if let Some(ribbon) = &paint.ribbon {
            self.follow(ui, &ribbon.bow, "Offset", "Vector3(p.x - b.Size.X / 2, 0, 0)")?;
            put.InsertAtTop(&ribbon.bow)?;
        }
        if let Some(angel) = &paint.angel {
            for (corner, way) in angel.corners.iter().zip(["-", "+"]) {
                self.follow(ui, corner, "Offset", &format!("Vector3(p.x {way} b.Size.X / 2, 0, 0)"))?;
                put.InsertAtTop(corner)?;
            }
        }
        if !notch {
            return Ok(paint);
        }

        // The sides start below the ears.
        let ear = EAR * ui.scale;
        outline.SetClip(&c.CreateInsetClipWithInsets(0.0, ear, 0.0, 0.0)?)?;
        for part in [Part::Left, Part::Right] {
            let left = part == Part::Left;
            let holder = c.CreateContainerVisual()?;
            holder.SetSize(Vector2 { x: ear, y: ear })?;
            holder.SetCenterPoint(Vector3 { x: if left { ear } else { 0.0 }, y: 0.0, z: 0.0 })?;
            // Plain colour may overlap the body, which hides the seam.
            let lap = if back == Back::Solid { 1.0 } else { 0.0 };
            let at = if left { format!("- b.Size.X / 2 - {}", ear - lap) } else { format!("+ b.Size.X / 2 - {lap}") };
            self.follow(ui, &holder, "Offset", &format!("Vector3(p.x {at}, 0, 0)"))?;
            let zoom = format!("Clamp((b.Size.Y - p.up) / {}, 0, 1)", 22.0 * ui.scale);
            self.follow(ui, &holder, "Scale", &format!("Vector3({zoom}, {zoom}, 1)"))?;
            put.InsertAtTop(&holder)?;
            let fill = c.CreateContainerVisual()?;
            fill.SetSize(Vector2 { x: ear, y: ear })?;
            holder.Children()?.InsertAtTop(&fill)?;
            let cut = self.corner != Corner::Round;
            self.stack(ui, &fill, &path::corner(c, ear, left, false, cut)?.cast()?, part, &mut paint)?;

            let brush = c.CreateColorBrush()?;
            let curve = c.CreateSpriteShapeWithGeometry(&path::corner(c, ear, left, true, cut)?)?;
            curve.SetStrokeBrush(&brush)?;
            let line = c.CreateShapeVisual()?;
            line.SetSize(Vector2 { x: ear, y: ear })?;
            line.Shapes()?.Append(&curve)?;
            holder.Children()?.InsertAtTop(&line)?;
            paint.ears.push(brush);
            paint.strokes.push(curve);
            paint.curves.push((line, if left { 1.0 } else { -1.0 }));
        }
        Ok(paint)
    }

    /// Draws the edge of the glass again, if it changed or what is behind it did.
    /// Windows only: a Mac blurs what is behind a window by itself and does not
    /// say what that is, and on Linux all of it is drawn by the processor.
    #[cfg(windows)]
    pub fn polish(&mut self, ui: &Ui, pane: &lens::Pane, theme: &Theme, fill: [u8; 3], fresh: bool) -> Result<()> {
        let Some((brush, image)) = self.paint.as_ref().and_then(|p| p.rim.as_ref()) else { return Ok(()) };
        let px = |v: f32| v * ui.scale;
        let body = lens::Body {
            left: px(self.center - self.rest.0 / 2.0),
            size: (px(self.rest.0), px(self.rest.1)),
            up: if self.paint.as_ref().is_some_and(|p| p.notch) { px(ABOVE) } else { 0.0 },
            round: px(self.corners.1),
            scale: ui.scale,
        };
        let turned = |[r, g, b]: [u8; 3]| [b, g, r];
        let part = |percent: u32| percent as f32 / 100.0;
        let look = lens::Look {
            tint: turned(fill), cover: part(theme.cover),
            light: turned(theme.line), edge: part(theme.edge), pen: px(theme.pen as f32), shine: part(theme.shine),
            fine: 1.0,
        };
        if self.rest.1 <= 0.0 || (!fresh && self.polished == Some((look, body))) {
            return Ok(());
        }
        let f = lens::frame(pane, &body, &look);
        image.SetSurface(&ui.gpu.picture(&f.pixels, f.size)?)?;
        brush.SetInsetsWithValues(f.inset, f.inset, f.inset, f.inset)?;
        brush.SetInsetScales(f.per)?;
        self.polished = Some((look, body));
        Ok(())
    }

    /// Layers of one part: what is behind, the colour over it, and the light.
    fn stack(&self, ui: &Ui, on: &ContainerVisual, outline: &CompositionGeometry, part: Part, paint: &mut Paint) -> Result<()> {
        let c = &ui.c;
        let all = Vector2 { x: 1.0, y: 1.0 };
        let tint = c.CreateColorBrush()?;
        if paint.back == Back::Solid {
            // A filled shape has smoother edges than a clip.
            let shape = c.CreateSpriteShapeWithGeometry(outline)?;
            shape.SetFillBrush(&tint)?;
            let v = c.CreateShapeVisual()?;
            v.SetRelativeSizeAdjustment(all)?;
            v.Shapes()?.Append(&shape)?;
            on.Children()?.InsertAtTop(&v)?;
        }
        let clipped = c.CreateContainerVisual()?;
        clipped.SetRelativeSizeAdjustment(all)?;
        clipped.SetClip(&c.CreateGeometricClipWithGeometry(outline)?)?;
        on.Children()?.InsertAtTop(&clipped)?;
        let put = clipped.Children()?;
        if let Some(behind) = &paint.behind {
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(behind)?;
            if paint.back == Back::Glass {
                // Stays where the screen is while the parts move over it.
                match part {
                    Part::Body => {}
                    Part::Left => self.follow(ui, &v, "Offset", &format!("Vector3(b.Size.X / 2 + {} - p.x, 0, 0)", EAR * ui.scale))?,
                    Part::Right => self.follow(ui, &v, "Offset", "Vector3(-b.Size.X / 2 - p.x, 0, 0)")?,
                }
                paint.screens.push(v.clone());
            } else {
                let (w, h, ear) = (PICTURE.0 * ui.scale, PICTURE.1 * ui.scale, EAR * ui.scale);
                // What it has to fill, and how wide it is for that.
                let wide = format!("(Max(b.Size.X, {w}) + {})", ear * 2.0);
                let tall = format!("Max(b.Size.Y - p.up, {h})");
                let full = format!("Max({wide}, {tall} / p.aspect) * p.zoom");
                self.follow(ui, &v, "Size", &format!("Vector2({full}, {full} * p.aspect)"))?;
                // Middle of the body, seen from this part.
                let middle = match part {
                    Part::Body => "p.x".into(),
                    Part::Left => format!("{ear} + b.Size.X / 2"),
                    Part::Right => "-b.Size.X / 2".into(),
                };
                let at = format!(
                    "Vector3({middle} - {wide} / 2 - (this.Target.Size.X - {wide}) * p.across, \
                     (b.Size.Y - p.up - {tall}) / 2 - (this.Target.Size.Y - {tall}) * p.down, 0)"
                );
                self.follow(ui, &v, "Offset", &at)?;
            }
            put.InsertAtTop(&v)?;
            let v = c.CreateSpriteVisual()?;
            v.SetRelativeSizeAdjustment(all)?;
            v.SetBrush(&tint)?;
            put.InsertAtTop(&v)?;
            // It has the colour of the glass in it already.
            #[cfg(windows)]
            if let (Some((rim, _)), Part::Body) = (&paint.rim, part) {
                let v = c.CreateSpriteVisual()?;
                v.SetBrush(rim)?;
                self.follow(ui, &v, "Size", "b.Size")?;
                self.follow(ui, &v, "Offset", "Vector3(p.x - b.Size.X / 2, -p.up, 0)")?;
                put.InsertAtTop(&v)?;
            }
        }
        paint.tints.push(tint);

        let light = c.CreateSpriteVisual()?;
        if part == Part::Body {
            let fade = c.CreateLinearGradientBrush()?;
            fade.SetEndPoint(Vector2 { x: 0.0, y: 1.0 })?;
            for (at, alpha) in LIGHT {
                let stop = c.CreateColorGradientStopWithOffsetAndColor(at, color(WHITE, alpha))?;
                fade.ColorStops()?.Append(&stop)?;
                paint.light.push((stop, alpha));
            }
            light.SetBrush(&fade)?;
            self.follow(ui, &light, "Size", "Vector2(b.Size.X, b.Size.Y - p.up)")?;
            self.follow(ui, &light, "Offset", "Vector3(p.x - b.Size.X / 2, 0, 0)")?;
        } else {
            let brush = c.CreateColorBrushWithColor(color(WHITE, BESIDE))?;
            light.SetBrush(&brush)?;
            paint.beside.push(brush);
            light.SetRelativeSizeAdjustment(all)?;
        }
        put.InsertAtTop(&light)?;
        paint.shine.push(light);
        if let Some(tree) = paint.tree.as_ref().filter(|_| part == Part::Body) {
            self.follow(ui, &tree.top, "Offset", "Vector3(p.x, 0, 0)")?;
            self.follow(ui, &tree.floor, "Offset", "Vector3(p.x, b.Size.Y - p.up, 0)")?;
            put.InsertAtTop(&tree.root)?;
        }
        if let Some(ribbon) = paint.ribbon.as_ref().filter(|_| part == Part::Body) {
            self.follow(ui, &ribbon.middle, "Offset", "Vector3(p.x, 0, 0)")?;
            put.InsertAtTop(&ribbon.inside)?;
        }
        if let Some(angel) = paint.angel.as_ref().filter(|_| part == Part::Body) {
            self.follow(ui, &angel.middle, "Offset", "Vector3(p.x, 0, 0)")?;
            self.follow(ui, &angel.heart, "Offset", "Vector3(p.x, (b.Size.Y - p.up) / 2, 0)")?;
            put.InsertAtTop(&angel.inside)?;
        }
        if let Some(snow) = paint.snow.as_ref().filter(|_| part == Part::Body) {
            self.follow(ui, &snow.sky, "Offset", "Vector3(p.x, 0, 0)")?;
            self.follow(ui, &snow.floor, "Offset", "Vector3(p.x, b.Size.Y - p.up, 0)")?;
            put.InsertAtTop(&snow.root)?;
        }

        let Some(camera) = paint.camera else { return Ok(()) };
        let black = |alpha| color((0.0, 0.0, 0.0), alpha);
        let whole = c.CreateSpriteVisual()?;
        whole.SetRelativeSizeAdjustment(all)?;
        whole.SetBrush(&c.CreateColorBrushWithColor(black(1.0))?)?;
        put.InsertAtTop(&whole)?;
        // The ears are at the very top, so they stay black.
        if part != Part::Body {
            return Ok(());
        }
        paint.black.push(whole);
        // Open, the top stays black and fades into the theme below.
        let deep = camera + FADE;
        let fade = c.CreateLinearGradientBrush()?;
        fade.SetEndPoint(Vector2 { x: 0.0, y: 1.0 })?;
        for (at, alpha) in [(0.0, 1.0), (camera / deep, 1.0), (1.0, 0.0)] {
            fade.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, black(alpha))?)?;
        }
        let top = c.CreateSpriteVisual()?;
        top.SetBrush(&fade)?;
        self.follow(ui, &top, "Size", &format!("Vector2(b.Size.X, {})", deep * ui.scale))?;
        self.follow(ui, &top, "Offset", "Vector3(p.x - b.Size.X / 2, 0, 0)")?;
        put.InsertAtTop(&top)?;
        Ok(())
    }
}

impl Paint {
    /// Black all over, or back to the theme. `ms` is how quickly, if not at once.
    fn seal(&self, ui: &Ui, closed: bool, ms: Option<u64>) -> Result<()> {
        if self.camera.is_none() {
            return Ok(());
        }
        let (black, rest) = if closed { (1.0, 0.0) } else { (0.0, 1.0) };
        for v in &self.black {
            match ms {
                Some(ms) => ui.ease(v, "Opacity", black, ms)?,
                None => v.SetOpacity(black)?,
            }
        }
        // Glass that nobody sees is not worth the blur, and would fringe the edge.
        for v in &self.screens {
            match ms {
                Some(ms) => ui.ease(v, "Opacity", rest, ms)?,
                None => v.SetOpacity(rest)?,
            }
        }
        for v in &self.lines {
            match ms {
                Some(ms) => ui.ease(v, "Opacity", rest, ms)?,
                None => v.SetOpacity(rest)?,
            }
        }
        Ok(())
    }

    /// Whether its edge is drawn from what is behind, light and all.
    fn bends(&self) -> bool {
        #[cfg(windows)]
        return self.rim.is_some();
        #[cfg(not(windows))]
        false
    }

    fn tune(&self, ui: &Ui, theme: &Theme, fill: [u8; 3], animate: bool) -> Result<()> {
        // The outline and shine go lightly over Apple's glass, so that its own rim
        // shows. A part squared is lighter, and can still be turned all the way up.
        let apple = self.back == Back::Glass && apple_glass();
        if let Some(haze) = &self.haze {
            let set = haze.Properties()?;
            set.InsertScalar(&blur::AMOUNT.into(), theme.blur as f32 * ui.scale)?;
            set.InsertScalar(&blur::COLOUR.into(), theme.vivid as f32 / 100.0)?;
        }
        for shape in &self.strokes {
            shape.SetStrokeThickness(theme.pen as f32 * ui.scale)?;
        }
        for (line, way) in &self.curves {
            line.SetOffset(Vector3 { x: way * inset(theme) * ui.scale, y: 0.0, z: 0.0 })?;
        }
        let part = |percent: u32| {
            let v = percent as f32 / 100.0;
            if apple { v * v } else { v }
        };
        for light in &self.shine {
            light.SetOpacity(if self.bends() { 0.0 } else { part(theme.shine) })?;
        }
        if let Some(angel) = &self.angel {
            angel.recolour_fill(ui, theme.tint)?;
        }
        self.tune_line(ui, theme, fill, animate)
    }

    fn tune_line(&self, ui: &Ui, theme: &Theme, fill: [u8; 3], animate: bool) -> Result<()> {
        let apple = self.back == Back::Glass && apple_glass();
        let next = LineState { line: theme.line, tint: fill, edge: theme.edge, shine: theme.shine, cover: theme.cover, apple };
        let prev = self.line_state.replace(Some(next));
        if prev == Some(next) {
            return Ok(());
        }
        let fade = should_fade_line(prev, next, animate, ui.motion);
        let fade_ms = fade.then_some(LINE_FADE_MS);
        let tint_changed = prev.is_none_or(|p| p.tint != next.tint || p.cover != next.cover);
        let line_changed = prev.is_none_or(|p| p.line != next.line || (p.edge, p.shine, p.apple) != (next.edge, next.shine, next.apple));
        if tint_changed {
            let cover = if self.back == Back::Solid { 1.0 } else { theme.cover as f32 / 100.0 };
            let tint = rgb(fill);
            for brush in &self.tints {
                paint_brush(ui, brush, tint, cover, fade)?;
            }
        }
        if !line_changed {
            return Ok(());
        }
        if let Some(ribbon) = &self.ribbon {
            ribbon.recolour(ui, theme.line, fade_ms)?;
        }
        if let Some(angel) = &self.angel {
            angel.recolour(ui, [theme.tint, theme.line], fade_ms)?;
        }
        let part = |percent: u32| {
            let v = percent as f32 / 100.0;
            if apple { v * v } else { v }
        };
        // Apple's rim goes round corners only, so cut ones keep the whole line.
        let edge = if self.corner == Corner::Round { part(theme.edge) } else { theme.edge as f32 / 100.0 };
        // Drawn light would lie on the real one.
        let edge = if self.bends() { 0.0 } else { edge };
        // Nothing outlines it where it meets a camera.
        let top = if self.camera.is_some() { 0.0 } else { edge };
        let line = rgb(theme.line);
        paint_stop(ui, &self.edge[0], line, top, fade)?;
        // On a camera it would begin with a hard end.
        let lit = if self.camera.is_some() { 0.0 } else { edge };
        for (stop, part) in &self.glint {
            paint_stop(ui, stop, line, lit * part, fade)?;
        }
        paint_stop(ui, &self.edge[1], line, edge * if self.back == Back::Solid { 1.0 } else { 0.4 }, fade)?;
        paint_stop(ui, &self.wire[0], line, top, fade)?;
        paint_stop(ui, &self.wire[1], line, edge, fade)?;
        for brush in &self.ears {
            paint_brush(ui, brush, line, top, fade)?;
        }
        for (stop, alpha) in &self.light {
            paint_stop(ui, stop, line, *alpha, fade)?;
        }
        for brush in &self.beside {
            paint_brush(ui, brush, line, BESIDE, fade)?;
        }
        Ok(())
    }
}

/// Animates only when the line or background tint colour changed while motion
/// is enabled and edge/shine/cover/glass parameters stayed constant.
fn should_fade_line(prev: Option<LineState>, next: LineState, animate: bool, motion: bool) -> bool {
    animate
        && motion
        && prev.is_some_and(|p| {
            (p.line != next.line || p.tint != next.tint)
                && (p.edge, p.shine, p.cover, p.apple) == (next.edge, next.shine, next.cover, next.apple)
        })
}

fn paint_stop(ui: &Ui, stop: &CompositionColorGradientStop, rgb: (f32, f32, f32), alpha: f32, fade: bool) -> Result<()> {
    let target = color(rgb, alpha);
    if fade {
        let anim = ui.c.CreateColorKeyFrameAnimation()?;
        anim.InsertKeyFrame(1.0, target)?;
        anim.SetDuration(ms(LINE_FADE_MS))?;
        stop.StartAnimation(&"Color".into(), &anim)
    } else {
        stop.StopAnimation(&"Color".into())?;
        stop.SetColor(target)
    }
}

fn paint_brush(ui: &Ui, brush: &CompositionColorBrush, rgb: (f32, f32, f32), alpha: f32, fade: bool) -> Result<()> {
    let target = color(rgb, alpha);
    if fade {
        let anim = ui.c.CreateColorKeyFrameAnimation()?;
        anim.InsertKeyFrame(1.0, target)?;
        anim.SetDuration(ms(LINE_FADE_MS))?;
        brush.StartAnimation(&"Color".into(), &anim)
    } else {
        brush.StopAnimation(&"Color".into())?;
        brush.SetColor(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_fade_line_only_animates_colour_changes_with_motion() {
        let white = LineState { line: [255, 255, 255], tint: [0, 0, 0], edge: 40, shine: 20, cover: 100, apple: false };
        let red = LineState { line: [242, 51, 51], tint: [0, 0, 0], edge: 40, shine: 20, cover: 100, apple: false };
        let red_tinted = LineState { line: [242, 51, 51], tint: [27, 6, 6], edge: 40, shine: 20, cover: 100, apple: false };
        let blue_tinted = LineState { line: [51, 153, 242], tint: [6, 17, 27], edge: 40, shine: 20, cover: 100, apple: false };
        let stronger = LineState { line: [242, 51, 51], tint: [0, 0, 0], edge: 65, shine: 20, cover: 100, apple: false };
        let covered = LineState { line: [242, 51, 51], tint: [27, 6, 6], edge: 40, shine: 20, cover: 60, apple: false };
        // First apply never fades from an uninitialized brush.
        assert!(!should_fade_line(None, red, true, true));
        // Song change with motion enabled fades smoothly.
        assert!(should_fade_line(Some(white), red, true, true));
        // Background tint toggling on/off fades smoothly.
        assert!(should_fade_line(Some(red), red_tinted, true, true));
        // Song change with both outline and background tint fades together.
        assert!(should_fade_line(Some(red_tinted), blue_tinted, true, true));
        // Animations disabled snaps immediately.
        assert!(!should_fade_line(Some(white), red, true, false));
        assert!(!should_fade_line(Some(red_tinted), blue_tinted, true, false));
        // Explicit non-animated update snaps immediately.
        assert!(!should_fade_line(Some(white), red, false, true));
        // Identical state never restarts an animation.
        assert!(!should_fade_line(Some(red), red, true, true));
        assert!(!should_fade_line(Some(red_tinted), red_tinted, true, true));
        // Edge/shine/cover slider changes snap immediately.
        assert!(!should_fade_line(Some(white), stronger, true, true));
        assert!(!should_fade_line(Some(red_tinted), covered, true, true));
    }
}
