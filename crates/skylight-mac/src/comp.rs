//! A retained tree of visuals and the animations that move them, with the names
//! of `Windows.UI.Composition`. `layers` puts the tree on screen.

use crate::cf;
use crate::expr::{self, Expr, Out};
use crate::types::{Color, Interface, Param, ParamValue, Result, Vector2, Vector3};
use std::cell::{Cell, Ref, RefCell, RefMut};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

pub type Handle = Rc<Object>;

pub struct Object {
    pub id: u64,
    data: RefCell<Data>,
}

impl Object {
    pub fn get(&self) -> Ref<'_, Data> {
        self.data.borrow()
    }
    pub fn set(&self) -> RefMut<'_, Data> {
        self.data.borrow_mut()
    }
    /// Changes something and asks for it to be drawn.
    fn edit(&self, f: impl FnOnce(&mut Data)) -> Result<()> {
        f(&mut self.data.borrow_mut());
        crate::host::wake();
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Kind {
    #[default]
    Other,
    Compositor,
    Container,
    Sprite,
    ShapeVisual,
    LayerVisual,
    SurfaceBrush,
    ColorBrush,
    GradientBrush,
    EffectBrush,
    ColorStop,
    RoundedRect,
    Ellipse,
    Line,
    PathShape,
    SpriteShape,
    GeometricClip,
    InsetClip,
    PropertySet,
}

/// A picture that was drawn once.
pub struct Surface {
    pub image: cf::CGImageRef,
}

impl Drop for Surface {
    fn drop(&mut self) {
        if !self.image.is_null() {
            unsafe { cf::CGImageRelease(self.image) }
        }
    }
}

#[derive(Default)]
pub struct Data {
    pub kind: Kind,
    pub offset: [f32; 3],
    pub size: [f32; 2],
    pub scale: [f32; 3],
    pub center: [f32; 3],
    pub rotation: f32,
    pub opacity: f32,
    /// Part of the parent's size that is added to the own size.
    pub relative: [f32; 2],
    pub children: Vec<Handle>,
    pub parent: Weak<Object>,
    pub clip: Option<Handle>,
    pub brush: Option<Handle>,
    pub effect: Option<Handle>,
    pub shapes: Vec<Handle>,
    pub geometry: Option<Handle>,
    pub fill: Option<Handle>,
    pub stroke: Option<Handle>,
    pub thickness: f32,
    pub round_caps: bool,
    pub trim: f32,
    /// Corner radius, or the radius of an ellipse.
    pub radius: [f32; 2],
    pub middle: [f32; 2],
    pub from: [f32; 2],
    pub to: [f32; 2],
    /// Red, green, blue, alpha.
    pub color: [f32; 4],
    pub stops: Vec<Handle>,
    pub stop: f32,
    pub absolute: bool,
    pub surface: Option<Rc<Surface>>,
    pub stretch: CompositionStretchKind,
    pub source: Option<Handle>,
    pub backdrop: bool,
    pub blur: f32,
    pub saturation: f32,
    /// Left, top, right, bottom.
    pub insets: [f32; 4],
    pub path: Option<Rc<PathData>>,
    scalars: HashMap<String, f32>,
    vectors: HashMap<String, [f32; 2]>,
    anims: Vec<(Prop, Running)>,
    listed: bool,
    spec: Spec,
}

pub struct PathData(pub cf::CGPathRef);

impl Drop for PathData {
    fn drop(&mut self) {
        unsafe { cf::CGPathRelease(self.0) }
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum CompositionStretchKind {
    #[default]
    Uniform,
    Fill,
    UniformToFill,
}

#[derive(Clone, PartialEq, Debug)]
enum Prop {
    Offset,
    OffsetX,
    OffsetY,
    Size,
    SizeX,
    Scale,
    Rotation,
    Opacity,
    CornerRadius,
    /// Ends of a line.
    Start,
    End,
    TrimEnd,
    Thickness,
    Color,
    Blur,
    Saturation,
    Named(String),
}

impl Prop {
    fn of(name: &str) -> Self {
        match name {
            "Offset" => Self::Offset,
            "Offset.X" => Self::OffsetX,
            "Offset.Y" => Self::OffsetY,
            "Size" => Self::Size,
            "Size.X" => Self::SizeX,
            "Scale" => Self::Scale,
            "RotationAngleInDegrees" => Self::Rotation,
            "Opacity" => Self::Opacity,
            "CornerRadius" => Self::CornerRadius,
            "Start" => Self::Start,
            "End" => Self::End,
            "TrimEnd" => Self::TrimEnd,
            "StrokeThickness" => Self::Thickness,
            "Color" => Self::Color,
            "Blur.BlurAmount" => Self::Blur,
            "Colour.Saturation" => Self::Saturation,
            other => Self::Named(other.into()),
        }
    }

    /// True when the two move at least one number in common.
    fn overlaps(&self, other: &Prop) -> bool {
        use Prop::*;
        self == other
            || matches!(
                (self, other),
                (Offset, OffsetX | OffsetY) | (OffsetX | OffsetY, Offset) | (Size, SizeX) | (SizeX, Size)
            )
    }

    /// Closeness at which a spring counts as arrived.
    fn near(&self) -> f32 {
        match self {
            Self::Opacity | Self::Scale => 0.0015,
            _ => 0.08,
        }
    }
}

type Value = [f32; 4];

/// The app's spring periods were tuned to the Windows compositor. Taken here as
/// the time of one swing they are over in three or four frames, so they are
/// stretched to the length Apple uses for its own springs: 0.43 s for the usual
/// 62 ms.
const STRETCH: f32 = 7.0;

impl Data {
    fn read(&self, p: &Prop) -> Value {
        let one = |v| [v, 0.0, 0.0, 0.0];
        let two = |v: [f32; 2]| [v[0], v[1], 0.0, 0.0];
        let three = |v: [f32; 3]| [v[0], v[1], v[2], 0.0];
        match p {
            Prop::Offset => three(self.offset),
            Prop::OffsetX => one(self.offset[0]),
            Prop::OffsetY => one(self.offset[1]),
            Prop::Size => two(self.size),
            Prop::SizeX => one(self.size[0]),
            Prop::Scale => three(self.scale),
            Prop::Rotation => one(self.rotation),
            Prop::Opacity => one(self.opacity),
            Prop::CornerRadius => two(self.radius),
            Prop::Start => two(self.from),
            Prop::End => two(self.to),
            Prop::TrimEnd => one(self.trim),
            Prop::Thickness => one(self.thickness),
            Prop::Color => self.color,
            Prop::Blur => one(self.blur),
            Prop::Saturation => one(self.saturation),
            Prop::Named(n) => match self.vectors.get(n) {
                Some(v) => two(*v),
                None => one(self.scalars.get(n).copied().unwrap_or(0.0)),
            },
        }
    }

    fn write(&mut self, p: &Prop, v: Value) {
        match p {
            Prop::Offset => self.offset = [v[0], v[1], v[2]],
            Prop::OffsetX => self.offset[0] = v[0],
            Prop::OffsetY => self.offset[1] = v[0],
            Prop::Size => self.size = [v[0], v[1]],
            Prop::SizeX => self.size[0] = v[0],
            Prop::Scale => self.scale = [v[0], v[1], v[2]],
            Prop::Rotation => self.rotation = v[0],
            Prop::Opacity => self.opacity = v[0],
            Prop::CornerRadius => self.radius = [v[0], v[1]],
            Prop::Start => self.from = [v[0], v[1]],
            Prop::End => self.to = [v[0], v[1]],
            Prop::TrimEnd => self.trim = v[0],
            Prop::Thickness => self.thickness = v[0],
            Prop::Color => self.color = v,
            Prop::Blur => self.blur = v[0],
            Prop::Saturation => self.saturation = v[0],
            Prop::Named(n) => match self.vectors.get_mut(n) {
                Some(to) => *to = [v[0], v[1]],
                None => {
                    self.scalars.insert(n.clone(), v[0]);
                }
            },
        }
    }
}

#[derive(Clone, Copy)]
enum Ease {
    Linear,
    Bezier([f32; 2], [f32; 2]),
}

impl Ease {
    /// What a change that names no easing gets: Core Animation's own default
    /// curve, unless it is so short that easing would only make it late.
    fn unnamed(seconds: f32) -> Self {
        if seconds < 0.1 { Self::Linear } else { Self::Bezier([0.25, 0.1], [0.25, 1.0]) }
    }

    fn at(self, x: f32) -> f32 {
        let Ease::Bezier(a, b) = self else { return x };
        let curve = |p: f32, q: f32, t: f32| {
            let u = 1.0 - t;
            3.0 * u * u * t * p + 3.0 * u * t * t * q + t * t * t
        };
        let (mut low, mut high) = (0.0f32, 1.0f32);
        for _ in 0..24 {
            let t = (low + high) / 2.0;
            if curve(a[0], b[0], t) < x { low = t } else { high = t }
        }
        curve(a[1], b[1], (low + high) / 2.0)
    }
}

/// What an animation object was told before it is started.
#[derive(Clone, Default)]
struct Spec {
    spring: bool,
    period: f32,
    damping: f32,
    velocity: Option<f32>,
    goal: Value,
    frames: Vec<(f32, Value, Option<EaseSpec>)>,
    duration: f32,
    delay: f32,
    hold_first: bool,
    forever: bool,
    /// Times key frames run, where zero means once.
    times: u32,
    formula: Option<Rc<Expr>>,
    scalars: HashMap<String, f32>,
    objects: HashMap<String, Weak<Object>>,
    ease: Option<EaseSpec>,
}

#[derive(Clone, Copy)]
struct EaseSpec(Ease);

enum Running {
    Spring { goal: Value, speed: Value, period: f32, damping: f32 },
    Frames { spec: Box<Spec>, start: Value, time: f32, paused: bool },
    Formula { spec: Box<Spec> },
}

thread_local! {
    static NEXT: Cell<u64> = const { Cell::new(1) };
    /// Objects with springs or key frames.
    static MOVING: RefCell<Vec<Weak<Object>>> = const { RefCell::new(Vec::new()) };
    /// Formulas in the order they were started, as later ones read earlier.
    static FORMULAS: RefCell<Vec<(Weak<Object>, Prop)>> = const { RefCell::new(Vec::new()) };
}

fn new_object(kind: Kind) -> Handle {
    let id = NEXT.get();
    NEXT.set(id + 1);
    let data = Data {
        kind,
        scale: [1.0; 3],
        opacity: 1.0,
        saturation: 1.0,
        trim: 1.0,
        thickness: 1.0,
        ..Default::default()
    };
    Rc::new(Object { id, data: RefCell::new(data) })
}

/// Moves every spring and key frame on by `dt` seconds. Says whether any is
/// still under way, and whether a value changed: drawings shown one after the
/// other hold each for many frames.
pub fn advance(dt: f32) -> (bool, bool) {
    let moving: Vec<Handle> = MOVING.with_borrow_mut(|all| {
        all.retain(|o| o.upgrade().is_some_and(|o| o.get().listed));
        all.iter().filter_map(Weak::upgrade).collect()
    });
    let (mut busy, mut changed) = (false, false);
    for object in moving {
        let mut data = object.set();
        let mut anims = std::mem::take(&mut data.anims);
        anims.retain_mut(|(prop, anim)| match anim {
            Running::Formula { .. } => true,
            Running::Spring { goal, speed, period, damping } => {
                let mut now = data.read(prop);
                let omega = std::f32::consts::TAU / period.max(0.001);
                let steps = (dt / 0.001).ceil().max(1.0) as usize;
                let h = dt / steps as f32;
                let mut rest = true;
                for i in 0..4 {
                    for _ in 0..steps {
                        let pull = -omega * omega * (now[i] - goal[i]) - 2.0 * *damping * omega * speed[i];
                        speed[i] += pull * h;
                        now[i] += speed[i] * h;
                    }
                    rest &= (now[i] - goal[i]).abs() < prop.near() && speed[i].abs() < prop.near() * 20.0;
                }
                data.write(prop, if rest { *goal } else { now });
                changed = true;
                busy |= !rest;
                !rest
            }
            Running::Frames { spec, start, time, paused } => {
                if *paused {
                    return true;
                }
                *time += dt;
                let (value, done) = frame_at(spec, *start, *time);
                if let Some(v) = value.filter(|v| *v != data.read(prop)) {
                    data.write(prop, v);
                    changed = true;
                }
                busy |= !done;
                !done
            }
        });
        data.listed = anims.iter().any(|a| !matches!(a.1, Running::Formula { .. }));
        data.anims = anims;
    }
    (busy, changed)
}

/// Value of key frames `time` seconds after the start, and whether they ended.
fn frame_at(spec: &Spec, start: Value, time: f32) -> (Option<Value>, bool) {
    if spec.frames.is_empty() {
        return (None, true);
    }
    if time < spec.delay {
        return (spec.hold_first.then(|| spec.frames[0].1), false);
    }
    let mut part = (time - spec.delay) / spec.duration.max(0.001);
    let times = spec.times.max(1) as f32;
    let done = !spec.forever && part >= times;
    part = if done { 1.0 } else if spec.forever || times > 1.0 { part.fract() } else { part.min(1.0) };
    let (mut at, mut from) = (0.0, start);
    for (t, to, ease) in &spec.frames {
        if part <= *t {
            let span = t - at;
            // Shorter than any frame, it is a jump. Halfway through one, two
            // drawings of a flipbook would show at once.
            let x = if span * spec.duration < 0.001 { 1.0 } else { (part - at) / span };
            let x = ease.map_or_else(|| Ease::unnamed(spec.duration), |e| e.0).at(x);
            return (Some(std::array::from_fn(|i| from[i] + (to[i] - from[i]) * x)), done);
        }
        (at, from) = (*t, *to);
    }
    (Some(from), done)
}

/// Works out every formula from what the others are now.
pub fn settle() {
    let all: Vec<(Handle, Prop)> = FORMULAS.with_borrow_mut(|all| {
        all.retain(|(o, p)| {
            o.upgrade().is_some_and(|o| o.get().anims.iter().any(|a| a.0 == *p && matches!(a.1, Running::Formula { .. })))
        });
        all.iter().filter_map(|(o, p)| Some((o.upgrade()?, p.clone()))).collect()
    });
    for (object, prop) in all {
        let value = {
            let data = object.get();
            let Some((_, Running::Formula { spec })) = data.anims.iter().find(|a| a.0 == prop) else { continue };
            let Some(formula) = &spec.formula else { continue };
            formula.eval(&|names| look(spec, &object, names))
        };
        let value = match value {
            Some(Out::One(v)) => [v, 0.0, 0.0, 0.0],
            Some(Out::Two(v)) => [v[0], v[1], 0.0, 0.0],
            Some(Out::Three(v)) => [v[0], v[1], v[2], 0.0],
            None => continue,
        };
        object.set().write(&prop, value);
    }
}

/// The value of a name in a formula: a number given to it, or a property of an
/// object, maybe with `.X` or `.Y` after it.
fn look(spec: &Spec, target: &Handle, names: &[String]) -> Option<Out> {
    let first = names.first()?;
    if names.len() == 1 {
        return spec.scalars.get(first).map(|v| Out::One(*v));
    }
    let (object, rest) = if first == "this" && names.get(1).is_some_and(|n| n == "Target") {
        (target.clone(), &names[2..])
    } else {
        (spec.objects.get(first)?.upgrade()?, &names[1..])
    };
    let part = match rest.last()?.as_str() {
        "X" => Some(0),
        "Y" => Some(1),
        _ => None,
    };
    let name = rest[..rest.len() - part.is_some() as usize].join(".");
    let value = object.get().read(&Prop::of(&name));
    Some(Out::One(value[part.unwrap_or(0)]))
}

fn start(object: &Handle, what: &str, anim: &Handle) -> Result<()> {
    let prop = Prop::of(what);
    let spec = anim.get().spec.clone();
    let mut data = object.set();
    // A spring that takes over keeps the speed of the one before.
    let mut speed = [0.0; 4];
    data.anims.retain(|(p, a)| {
        let same = p.overlaps(&prop);
        if let (true, Running::Spring { speed: v, .. }) = (p == &prop, a) {
            speed = *v;
        }
        !same
    });
    let running = if spec.formula.is_some() {
        FORMULAS.with_borrow_mut(|all| {
            all.retain(|(o, p)| !(o.as_ptr() == Rc::as_ptr(object) && *p == prop));
            all.push((Rc::downgrade(object), prop.clone()));
        });
        Running::Formula { spec: Box::new(spec) }
    } else if spec.spring {
        if let Some(v) = spec.velocity {
            speed = [v, 0.0, 0.0, 0.0];
        }
        Running::Spring { goal: spec.goal, speed, period: spec.period, damping: spec.damping }
    } else {
        let start = data.read(&prop);
        if spec.hold_first && spec.delay > 0.0 {
            if let Some(first) = spec.frames.first() {
                data.write(&prop, first.1);
            }
        }
        Running::Frames { spec: Box::new(spec), start, time: 0.0, paused: false }
    };
    if !matches!(running, Running::Formula { .. }) && !data.listed {
        data.listed = true;
        MOVING.with_borrow_mut(|all| all.push(Rc::downgrade(object)));
    }
    data.anims.push((prop, running));
    drop(data);
    crate::host::wake();
    Ok(())
}

pub trait Wrap {
    fn wrap(handle: Handle) -> Self;
    fn handle(&self) -> &Handle;
}

impl<X: Wrap> Interface for X {
    fn cast<T: Wrap>(&self) -> Result<T> {
        Ok(T::wrap(self.handle().clone()))
    }
}

pub mod api {
    use super::*;
    use crate::types::{HSTRING, IReference, TimeSpan};

    /// An object that may be used where a `B` is asked for.
    pub trait IsA<B>: Wrap {}

    macro_rules! object {
        ($name:ident) => {
            impl IsA<$name> for $name {}
            #[repr(transparent)]
            #[derive(Clone)]
            pub struct $name(pub(crate) Handle);
            impl Wrap for $name {
                fn wrap(handle: Handle) -> Self {
                    Self(handle)
                }
                fn handle(&self) -> &Handle {
                    &self.0
                }
            }
        };
        ($name:ident : $parent:ident $(, $above:ident)*) => {
            object!($name);
            impl IsA<$parent> for $name {}
            $(impl IsA<$above> for $name {})*
            impl std::ops::Deref for $name {
                type Target = $parent;
                fn deref(&self) -> &$parent {
                    // Both are nothing but the same handle.
                    unsafe { &*(self as *const Self as *const $parent) }
                }
            }
        };
    }

    object!(CompositionObject);
    object!(Visual: CompositionObject);
    object!(ContainerVisual: Visual, CompositionObject);
    object!(SpriteVisual: ContainerVisual, Visual, CompositionObject);
    object!(ShapeVisual: ContainerVisual, Visual, CompositionObject);
    object!(LayerVisual: ContainerVisual, Visual, CompositionObject);
    object!(CompositionBrush: CompositionObject);
    object!(CompositionSurfaceBrush: CompositionBrush, CompositionObject);
    object!(CompositionColorBrush: CompositionBrush, CompositionObject);
    object!(CompositionLinearGradientBrush: CompositionBrush, CompositionObject);
    object!(CompositionEffectBrush: CompositionBrush, CompositionObject);
    object!(CompositionColorGradientStop: CompositionObject);
    object!(CompositionGeometry: CompositionObject);
    object!(CompositionRoundedRectangleGeometry: CompositionGeometry, CompositionObject);
    object!(CompositionEllipseGeometry: CompositionGeometry, CompositionObject);
    object!(CompositionLineGeometry: CompositionGeometry, CompositionObject);
    object!(CompositionPathGeometry: CompositionGeometry, CompositionObject);
    object!(CompositionSpriteShape: CompositionObject);
    object!(CompositionClip: CompositionObject);
    object!(CompositionGeometricClip: CompositionClip, CompositionObject);
    object!(InsetClip: CompositionClip, CompositionObject);
    object!(CompositionPropertySet: CompositionObject);
    object!(CompositionAnimation: CompositionObject);
    object!(SpringScalarNaturalMotionAnimation: CompositionAnimation, CompositionObject);
    object!(SpringVector2NaturalMotionAnimation: CompositionAnimation, CompositionObject);
    object!(SpringVector3NaturalMotionAnimation: CompositionAnimation, CompositionObject);
    object!(ScalarKeyFrameAnimation: CompositionAnimation, CompositionObject);
    object!(Vector2KeyFrameAnimation: CompositionAnimation, CompositionObject);
    object!(Vector3KeyFrameAnimation: CompositionAnimation, CompositionObject);
    object!(ColorKeyFrameAnimation: CompositionAnimation, CompositionObject);
    object!(ExpressionAnimation: CompositionAnimation, CompositionObject);
    object!(CompositionEasingFunction: CompositionObject);
    object!(CubicBezierEasingFunction: CompositionEasingFunction, CompositionObject);
    object!(LinearEasingFunction: CompositionEasingFunction, CompositionObject);
    object!(Compositor: CompositionObject);
    object!(CompositionEffectFactory);
    object!(ICompositorDesktopInterop);

    impl<T: Wrap> Param<CompositionObject> for &T {
        unsafe fn param(self) -> ParamValue<CompositionObject> {
            ParamValue(Some(CompositionObject(self.handle().clone())))
        }
    }

    #[derive(Clone, Copy)]
    pub enum CompositionStretch {
        Fill,
        UniformToFill,
        Uniform,
    }
    #[derive(Clone, Copy)]
    pub enum CompositionStrokeCap {
        Flat,
        Round,
    }
    #[derive(Clone, Copy)]
    pub enum CompositionMappingMode {
        Absolute,
        Relative,
    }
    #[derive(Clone, Copy)]
    pub enum AnimationDelayBehavior {
        SetInitialValueAfterDelay,
        SetInitialValueBeforeDelay,
    }
    #[derive(Clone, Copy)]
    pub enum AnimationIterationBehavior {
        Count,
        Forever,
    }

    #[derive(Clone)]
    pub struct CompositionDrawingSurface(pub Rc<Surface>);

    impl CompositionDrawingSurface {
        /// Stands for whatever is behind the window.
        pub fn behind() -> Self {
            Self(Rc::new(Surface { image: std::ptr::null() }))
        }

        /// Takes over the picture.
        pub fn from_image(image: cf::CGImageRef) -> Self {
            Self(Rc::new(Surface { image }))
        }
    }

    fn make<T: Wrap>(kind: Kind) -> Result<T> {
        Ok(T::wrap(new_object(kind)))
    }

    fn rgba(c: Color) -> [f32; 4] {
        [c.R, c.G, c.B, c.A].map(|v| v as f32 / 255.0)
    }

    impl Compositor {
        pub fn new() -> Result<Self> {
            make(Kind::Compositor)
        }
        pub fn CreateContainerVisual(&self) -> Result<ContainerVisual> {
            make(Kind::Container)
        }
        pub fn CreateSpriteVisual(&self) -> Result<SpriteVisual> {
            make(Kind::Sprite)
        }
        pub fn CreateShapeVisual(&self) -> Result<ShapeVisual> {
            make(Kind::ShapeVisual)
        }
        pub fn CreateLayerVisual(&self) -> Result<LayerVisual> {
            make(Kind::LayerVisual)
        }
        pub fn CreateSurfaceBrush(&self) -> Result<CompositionSurfaceBrush> {
            make(Kind::SurfaceBrush)
        }
        pub fn CreateColorBrush(&self) -> Result<CompositionColorBrush> {
            make(Kind::ColorBrush)
        }
        pub fn CreateColorBrushWithColor(&self, c: Color) -> Result<CompositionColorBrush> {
            let brush = self.CreateColorBrush()?;
            brush.SetColor(c)?;
            Ok(brush)
        }
        pub fn CreateLinearGradientBrush(&self) -> Result<CompositionLinearGradientBrush> {
            let brush: CompositionLinearGradientBrush = make(Kind::GradientBrush)?;
            brush.0.set().to = [1.0, 0.0];
            Ok(brush)
        }
        pub fn CreateColorGradientStopWithOffsetAndColor(&self, at: f32, c: Color) -> Result<CompositionColorGradientStop> {
            let stop: CompositionColorGradientStop = make(Kind::ColorStop)?;
            stop.0.set().stop = at;
            stop.SetColor(c)?;
            Ok(stop)
        }
        pub fn CreateRoundedRectangleGeometry(&self) -> Result<CompositionRoundedRectangleGeometry> {
            make(Kind::RoundedRect)
        }
        pub fn CreateEllipseGeometry(&self) -> Result<CompositionEllipseGeometry> {
            make(Kind::Ellipse)
        }
        pub fn CreateLineGeometry(&self) -> Result<CompositionLineGeometry> {
            make(Kind::Line)
        }
        /// An outline of any shape. Takes over the path.
        pub fn CreatePathGeometryFrom(&self, path: cf::CGPathRef) -> Result<CompositionPathGeometry> {
            let geometry: CompositionPathGeometry = make(Kind::PathShape)?;
            geometry.0.set().path = Some(Rc::new(PathData(path)));
            Ok(geometry)
        }
        pub fn CreateSpriteShapeWithGeometry(&self, g: &impl IsA<CompositionGeometry>) -> Result<CompositionSpriteShape> {
            let shape: CompositionSpriteShape = make(Kind::SpriteShape)?;
            shape.0.set().geometry = Some(g.handle().clone());
            Ok(shape)
        }
        pub fn CreateGeometricClipWithGeometry(&self, g: &impl IsA<CompositionGeometry>) -> Result<CompositionGeometricClip> {
            let clip: CompositionGeometricClip = make(Kind::GeometricClip)?;
            clip.0.set().geometry = Some(g.handle().clone());
            Ok(clip)
        }
        pub fn CreateInsetClip(&self) -> Result<InsetClip> {
            make(Kind::InsetClip)
        }
        pub fn CreateInsetClipWithInsets(&self, left: f32, top: f32, right: f32, bottom: f32) -> Result<InsetClip> {
            let clip: InsetClip = make(Kind::InsetClip)?;
            clip.0.set().insets = [left, top, right, bottom];
            Ok(clip)
        }
        pub fn CreatePropertySet(&self) -> Result<CompositionPropertySet> {
            make(Kind::PropertySet)
        }
        /// A blur of whatever it is given.
        pub fn CreateBlurFactory(&self, backdrop: bool) -> Result<CompositionEffectFactory> {
            let factory: CompositionEffectFactory = make(Kind::Other)?;
            factory.0.set().backdrop = backdrop;
            Ok(factory)
        }
        fn spring<T: Wrap>(&self) -> Result<T> {
            let a: T = make(Kind::Other)?;
            {
                let mut data = a.handle().set();
                data.spec.spring = true;
                data.spec.period = 0.05 * super::STRETCH;
                data.spec.damping = 1.0;
            }
            Ok(a)
        }
        pub fn CreateSpringScalarAnimation(&self) -> Result<SpringScalarNaturalMotionAnimation> {
            self.spring()
        }
        pub fn CreateSpringVector2Animation(&self) -> Result<SpringVector2NaturalMotionAnimation> {
            self.spring()
        }
        pub fn CreateSpringVector3Animation(&self) -> Result<SpringVector3NaturalMotionAnimation> {
            self.spring()
        }
        pub fn CreateScalarKeyFrameAnimation(&self) -> Result<ScalarKeyFrameAnimation> {
            make(Kind::Other)
        }
        pub fn CreateVector2KeyFrameAnimation(&self) -> Result<Vector2KeyFrameAnimation> {
            make(Kind::Other)
        }
        pub fn CreateVector3KeyFrameAnimation(&self) -> Result<Vector3KeyFrameAnimation> {
            make(Kind::Other)
        }
        pub fn CreateColorKeyFrameAnimation(&self) -> Result<ColorKeyFrameAnimation> {
            make(Kind::Other)
        }
        pub fn CreateCubicBezierEasingFunction(&self, a: Vector2, b: Vector2) -> Result<CubicBezierEasingFunction> {
            let f: CubicBezierEasingFunction = make(Kind::Other)?;
            f.0.set().spec.ease = Some(EaseSpec(Ease::Bezier([a.x, a.y], [b.x, b.y])));
            Ok(f)
        }
        pub fn CreateLinearEasingFunction(&self) -> Result<LinearEasingFunction> {
            let f: LinearEasingFunction = make(Kind::Other)?;
            f.0.set().spec.ease = Some(EaseSpec(Ease::Linear));
            Ok(f)
        }
        pub fn CreateExpressionAnimationWithExpression(&self, text: &HSTRING) -> Result<ExpressionAnimation> {
            let a: ExpressionAnimation = make(Kind::Other)?;
            let formula = expr::parse(&text.0).ok_or_else(|| crate::types::Error::new(format!("bad formula: {}", text.0)))?;
            a.0.set().spec.formula = Some(Rc::new(formula));
            Ok(a)
        }
    }

    impl CompositionEffectFactory {
        pub fn CreateBrush(&self) -> Result<CompositionEffectBrush> {
            let brush: CompositionEffectBrush = make(Kind::EffectBrush)?;
            brush.0.set().backdrop = self.0.get().backdrop;
            Ok(brush)
        }
    }

    impl CompositionEffectBrush {
        pub fn SetSourceParameter(&self, _: &HSTRING, source: &impl IsA<CompositionBrush>) -> Result<()> {
            self.0.edit(|d| d.source = Some(source.handle().clone()))
        }
        /// The blur and colour of the effect, which can be set and animated.
        pub fn Properties(&self) -> Result<CompositionPropertySet> {
            Ok(CompositionPropertySet(self.0.clone()))
        }
    }

    impl CompositionObject {
        pub fn StartAnimation(&self, what: &HSTRING, anim: &impl IsA<CompositionAnimation>) -> Result<()> {
            start(&self.0, &what.0, anim.handle())
        }
        pub fn StopAnimation(&self, what: &HSTRING) -> Result<()> {
            let prop = Prop::of(&what.0);
            self.0.edit(|d| d.anims.retain(|a| !a.0.overlaps(&prop)))
        }
        pub fn TryGetAnimationController(&self, what: &HSTRING) -> Result<AnimationController> {
            let prop = Prop::of(&what.0);
            let found = self.0.get().anims.iter().any(|a| a.0 == prop);
            if found {
                Ok(AnimationController(self.0.clone(), what.0.clone()))
            } else {
                Err(crate::types::Error::new("no such animation"))
            }
        }
    }

    pub struct AnimationController(Handle, String);

    impl AnimationController {
        fn pause(&self, on: bool) -> Result<()> {
            let prop = Prop::of(&self.1);
            self.0.edit(|d| {
                for (p, a) in &mut d.anims {
                    if let (true, Running::Frames { paused, .. }) = (*p == prop, a) {
                        *paused = on;
                    }
                }
            })
        }
        pub fn Pause(&self) -> Result<()> {
            self.pause(true)
        }
        pub fn Resume(&self) -> Result<()> {
            self.pause(false)
        }
    }

    impl Visual {
        pub fn SetSize(&self, v: Vector2) -> Result<()> {
            self.0.edit(|d| d.size = [v.x, v.y])
        }
        pub fn SetOffset(&self, v: Vector3) -> Result<()> {
            self.0.edit(|d| d.offset = [v.x, v.y, v.z])
        }
        pub fn SetScale(&self, v: Vector3) -> Result<()> {
            self.0.edit(|d| d.scale = [v.x, v.y, v.z])
        }
        pub fn SetCenterPoint(&self, v: Vector3) -> Result<()> {
            self.0.edit(|d| d.center = [v.x, v.y, v.z])
        }
        pub fn SetOpacity(&self, v: f32) -> Result<()> {
            self.0.edit(|d| d.opacity = v)
        }
        pub fn SetRotationAngleInDegrees(&self, v: f32) -> Result<()> {
            self.0.edit(|d| d.rotation = v)
        }
        pub fn SetRelativeSizeAdjustment(&self, v: Vector2) -> Result<()> {
            self.0.edit(|d| d.relative = [v.x, v.y])
        }
        pub fn SetClip(&self, clip: &impl IsA<CompositionClip>) -> Result<()> {
            self.0.edit(|d| d.clip = Some(clip.handle().clone()))
        }
        pub fn Parent(&self) -> Result<ContainerVisual> {
            let parent = self.0.get().parent.upgrade();
            parent.map(ContainerVisual).ok_or_else(|| crate::types::Error::new("no parent"))
        }
    }

    impl ContainerVisual {
        pub fn Children(&self) -> Result<VisualCollection> {
            Ok(VisualCollection(self.0.clone()))
        }
    }

    #[derive(Clone)]
    pub struct VisualCollection(Handle);

    impl VisualCollection {
        fn insert(&self, child: &Handle, top: bool) -> Result<()> {
            child.set().parent = Rc::downgrade(&self.0);
            self.0.edit(|d| {
                if top {
                    d.children.push(child.clone());
                } else {
                    d.children.insert(0, child.clone());
                }
            })
        }
        pub fn InsertAtTop(&self, child: &impl IsA<Visual>) -> Result<()> {
            self.insert(child.handle(), true)
        }
        pub fn InsertAtBottom(&self, child: &impl IsA<Visual>) -> Result<()> {
            self.insert(child.handle(), false)
        }
        pub fn Remove(&self, child: &impl IsA<Visual>) -> Result<()> {
            let child = child.handle();
            child.set().parent = Weak::new();
            self.0.edit(|d| d.children.retain(|c| !Rc::ptr_eq(c, child)))
        }
        pub fn RemoveAll(&self) -> Result<()> {
            let gone = std::mem::take(&mut self.0.set().children);
            for child in &gone {
                child.set().parent = Weak::new();
            }
            crate::host::wake();
            Ok(())
        }
    }

    impl SpriteVisual {
        pub fn SetBrush(&self, brush: &impl IsA<CompositionBrush>) -> Result<()> {
            self.0.edit(|d| d.brush = Some(brush.handle().clone()))
        }
    }

    impl ShapeVisual {
        pub fn Shapes(&self) -> Result<CompositionShapeCollection> {
            Ok(CompositionShapeCollection(self.0.clone()))
        }
    }

    pub struct CompositionShapeCollection(Handle);

    impl CompositionShapeCollection {
        pub fn Append(&self, shape: &CompositionSpriteShape) -> Result<()> {
            self.0.edit(|d| d.shapes.push(shape.0.clone()))
        }
    }

    impl LayerVisual {
        pub fn SetEffect<'a>(&self, effect: impl Into<Option<&'a CompositionEffectBrush>>) -> Result<()> {
            let effect = effect.into().map(|e| e.0.clone());
            self.0.edit(|d| d.effect = effect)
        }
    }

    impl CompositionSurfaceBrush {
        pub fn SetSurface(&self, surface: &CompositionDrawingSurface) -> Result<()> {
            self.0.edit(|d| d.surface = Some(surface.0.clone()))
        }
        pub fn SetStretch(&self, how: CompositionStretch) -> Result<()> {
            self.0.edit(|d| {
                d.stretch = match how {
                    CompositionStretch::Fill => CompositionStretchKind::Fill,
                    CompositionStretch::UniformToFill => CompositionStretchKind::UniformToFill,
                    CompositionStretch::Uniform => CompositionStretchKind::Uniform,
                }
            })
        }
    }

    impl CompositionColorBrush {
        pub fn SetColor(&self, c: Color) -> Result<()> {
            self.0.edit(|d| d.color = rgba(c))
        }
    }

    impl CompositionColorGradientStop {
        pub fn SetColor(&self, c: Color) -> Result<()> {
            self.0.edit(|d| d.color = rgba(c))
        }
    }

    impl CompositionLinearGradientBrush {
        pub fn SetStartPoint(&self, v: Vector2) -> Result<()> {
            self.0.edit(|d| d.from = [v.x, v.y])
        }
        pub fn SetEndPoint(&self, v: Vector2) -> Result<()> {
            self.0.edit(|d| d.to = [v.x, v.y])
        }
        pub fn SetMappingMode(&self, mode: CompositionMappingMode) -> Result<()> {
            self.0.edit(|d| d.absolute = matches!(mode, CompositionMappingMode::Absolute))
        }
        pub fn ColorStops(&self) -> Result<CompositionColorGradientStopCollection> {
            Ok(CompositionColorGradientStopCollection(self.0.clone()))
        }
    }

    pub struct CompositionColorGradientStopCollection(Handle);

    impl CompositionColorGradientStopCollection {
        pub fn Append(&self, stop: &CompositionColorGradientStop) -> Result<()> {
            self.0.edit(|d| d.stops.push(stop.0.clone()))
        }
    }

    impl CompositionGeometry {
        pub fn SetTrimEnd(&self, v: f32) -> Result<()> {
            self.0.edit(|d| d.trim = v)
        }
    }

    impl CompositionClip {
        /// Turns the outline about the origin. Its offset comes after that.
        pub fn SetRotationAngleInDegrees(&self, v: f32) -> Result<()> {
            self.0.edit(|d| d.rotation = v)
        }
    }

    impl CompositionRoundedRectangleGeometry {
        pub fn SetSize(&self, v: Vector2) -> Result<()> {
            self.0.edit(|d| d.size = [v.x, v.y])
        }
        pub fn SetCornerRadius(&self, v: Vector2) -> Result<()> {
            self.0.edit(|d| d.radius = [v.x, v.y])
        }
    }

    impl CompositionEllipseGeometry {
        pub fn SetCenter(&self, v: Vector2) -> Result<()> {
            self.0.edit(|d| d.middle = [v.x, v.y])
        }
        pub fn SetRadius(&self, v: Vector2) -> Result<()> {
            self.0.edit(|d| d.radius = [v.x, v.y])
        }
    }

    impl CompositionLineGeometry {
        pub fn SetStart(&self, v: Vector2) -> Result<()> {
            self.0.edit(|d| d.from = [v.x, v.y])
        }
        pub fn SetEnd(&self, v: Vector2) -> Result<()> {
            self.0.edit(|d| d.to = [v.x, v.y])
        }
    }

    impl CompositionSpriteShape {
        pub fn SetFillBrush(&self, brush: &impl IsA<CompositionBrush>) -> Result<()> {
            self.0.edit(|d| d.fill = Some(brush.handle().clone()))
        }
        pub fn SetStrokeBrush(&self, brush: &impl IsA<CompositionBrush>) -> Result<()> {
            self.0.edit(|d| d.stroke = Some(brush.handle().clone()))
        }
        pub fn SetStrokeThickness(&self, v: f32) -> Result<()> {
            self.0.edit(|d| d.thickness = v)
        }
        pub fn SetStrokeStartCap(&self, cap: CompositionStrokeCap) -> Result<()> {
            self.0.edit(|d| d.round_caps = matches!(cap, CompositionStrokeCap::Round))
        }
        pub fn SetStrokeEndCap(&self, cap: CompositionStrokeCap) -> Result<()> {
            self.SetStrokeStartCap(cap)
        }
    }

    impl CompositionPropertySet {
        pub fn InsertScalar(&self, name: &HSTRING, v: f32) -> Result<()> {
            let prop = Prop::of(&name.0);
            self.0.edit(|d| d.write(&prop, [v, 0.0, 0.0, 0.0]))
        }
        pub fn InsertVector2(&self, name: &HSTRING, v: Vector2) -> Result<()> {
            self.0.edit(|d| {
                d.vectors.insert(name.0.clone(), [v.x, v.y]);
            })
        }
    }

    macro_rules! springs {
        ($name:ident, $goal:ty, $to:expr) => {
            impl $name {
                pub fn SetPeriod(&self, t: TimeSpan) -> Result<()> {
                    self.0.set().spec.period = t.0.as_secs_f32() * STRETCH;
                    Ok(())
                }
                pub fn SetDampingRatio(&self, v: f32) -> Result<()> {
                    self.0.set().spec.damping = v;
                    Ok(())
                }
                pub fn SetFinalValue(&self, v: &IReference<$goal>) -> Result<()> {
                    let to: fn($goal) -> [f32; 4] = $to;
                    self.0.set().spec.goal = to(v.0);
                    Ok(())
                }
            }
        };
    }
    springs!(SpringScalarNaturalMotionAnimation, f32, |v| [v, 0.0, 0.0, 0.0]);
    springs!(SpringVector2NaturalMotionAnimation, Vector2, |v| [v.x, v.y, 0.0, 0.0]);
    springs!(SpringVector3NaturalMotionAnimation, Vector3, |v| [v.x, v.y, v.z, 0.0]);

    impl SpringScalarNaturalMotionAnimation {
        pub fn SetInitialVelocity(&self, v: f32) -> Result<()> {
            self.0.set().spec.velocity = Some(v);
            Ok(())
        }
    }

    macro_rules! key_frames {
        ($name:ident, $value:ty, $to:expr) => {
            impl $name {
                fn key(&self, at: f32, v: $value, ease: Option<EaseSpec>) -> Result<()> {
                    let to: fn($value) -> [f32; 4] = $to;
                    let mut data = self.0.set();
                    data.spec.frames.push((at, to(v), ease));
                    data.spec.frames.sort_by(|a, b| a.0.total_cmp(&b.0));
                    Ok(())
                }
                pub fn InsertKeyFrame(&self, at: f32, v: $value) -> Result<()> {
                    self.key(at, v, None)
                }
                pub fn InsertKeyFrameWithEasingFunction(
                    &self, at: f32, v: $value, ease: &impl IsA<CompositionEasingFunction>,
                ) -> Result<()> {
                    let ease = ease.handle().get().spec.ease;
                    self.key(at, v, ease)
                }
                pub fn SetIterationCount(&self, count: i32) -> Result<()> {
                    self.0.set().spec.times = count.max(1) as u32;
                    Ok(())
                }
                pub fn SetDuration(&self, t: TimeSpan) -> Result<()> {
                    self.0.set().spec.duration = t.0.as_secs_f32();
                    Ok(())
                }
                pub fn SetDelayTime(&self, t: TimeSpan) -> Result<()> {
                    self.0.set().spec.delay = t.0.as_secs_f32();
                    Ok(())
                }
                pub fn SetDelayBehavior(&self, how: AnimationDelayBehavior) -> Result<()> {
                    self.0.set().spec.hold_first = matches!(how, AnimationDelayBehavior::SetInitialValueBeforeDelay);
                    Ok(())
                }
                pub fn SetIterationBehavior(&self, how: AnimationIterationBehavior) -> Result<()> {
                    self.0.set().spec.forever = matches!(how, AnimationIterationBehavior::Forever);
                    Ok(())
                }
            }
        };
    }
    key_frames!(ScalarKeyFrameAnimation, f32, |v| [v, 0.0, 0.0, 0.0]);
    key_frames!(Vector2KeyFrameAnimation, Vector2, |v| [v.x, v.y, 0.0, 0.0]);
    key_frames!(Vector3KeyFrameAnimation, Vector3, |v| [v.x, v.y, v.z, 0.0]);
    key_frames!(ColorKeyFrameAnimation, Color, |c| rgba(c));

    impl ExpressionAnimation {
        pub fn SetReferenceParameter(&self, name: &HSTRING, object: &impl IsA<CompositionObject>) -> Result<()> {
            self.0.set().spec.objects.insert(name.0.clone(), Rc::downgrade(object.handle()));
            Ok(())
        }
        pub fn SetScalarParameter(&self, name: &HSTRING, v: f32) -> Result<()> {
            self.0.set().spec.scalars.insert(name.0.clone(), v);
            Ok(())
        }
    }

    impl ICompositorDesktopInterop {
        pub unsafe fn CreateDesktopWindowTarget(
            &self, window: crate::win32::HWND, _topmost: bool,
        ) -> Result<DesktopWindowTarget> {
            Ok(DesktopWindowTarget(window))
        }
    }

    /// The tree a window shows, for as long as this is kept.
    pub struct DesktopWindowTarget(crate::win32::HWND);

    impl DesktopWindowTarget {
        pub fn SetRoot(&self, root: &impl IsA<Visual>) -> Result<()> {
            crate::host::set_root(self.0, Some(root.handle().clone()));
            Ok(())
        }
    }

    impl Drop for DesktopWindowTarget {
        fn drop(&mut self) {
            crate::host::set_root(self.0, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::api::*;
    use super::*;
    use crate::types::{IReference, TimeSpan};
    use std::time::Duration;

    fn run(seconds: f32) {
        for _ in 0..(seconds * 120.0) as usize {
            advance(1.0 / 120.0);
            settle();
        }
    }

    #[test]
    fn a_spring_arrives_and_a_formula_follows_it() {
        let c = Compositor::new().unwrap();
        let (set, v) = (c.CreatePropertySet().unwrap(), c.CreateContainerVisual().unwrap());
        set.InsertScalar(&"x".into(), 10.0).unwrap();
        let formula = c.CreateExpressionAnimationWithExpression(&"Vector3(p.x * 2, 0, 0)".into()).unwrap();
        formula.SetReferenceParameter(&"p".into(), &set).unwrap();
        v.StartAnimation(&"Offset".into(), &formula).unwrap();
        let spring = c.CreateSpringScalarAnimation().unwrap();
        spring.SetPeriod(TimeSpan(Duration::from_millis(62))).unwrap();
        spring.SetDampingRatio(0.76).unwrap();
        spring.SetFinalValue(&IReference::from(100.0)).unwrap();
        set.StartAnimation(&"x".into(), &spring).unwrap();
        // A tenth of a second in it is about half-way, not already there.
        run(0.1);
        let half_way = v.0.get().offset[0];
        assert!((60.0..140.0).contains(&half_way), "{half_way}");
        run(1.0);
        assert_eq!(v.0.get().offset[0], 200.0);
        assert!(!advance(0.01).0);
    }

    #[test]
    fn a_flipbook_changes_only_from_drawing_to_drawing() {
        let c = Compositor::new().unwrap();
        let v = c.CreateContainerVisual().unwrap();
        let a = c.CreateScalarKeyFrameAnimation().unwrap();
        let steady = c.CreateLinearEasingFunction().unwrap();
        // Two drawings of half a second each, as the pet's films are made.
        for (at, x) in [(0.0, 0.0), (0.5, 0.0), (0.50001, -40.0), (1.0, -40.0)] {
            a.InsertKeyFrameWithEasingFunction(at, x, &steady).unwrap();
        }
        a.SetDuration(TimeSpan(Duration::from_secs(1))).unwrap();
        a.SetIterationBehavior(AnimationIterationBehavior::Forever).unwrap();
        v.StartAnimation(&"Offset.X".into(), &a).unwrap();
        assert_eq!(advance(0.25), (true, false));
        assert_eq!(advance(0.2), (true, false));
        // In the middle of the jump it is already over.
        assert_eq!(advance(0.050005), (true, true));
        assert_eq!(v.0.get().offset[0], -40.0);
        assert_eq!(advance(0.25), (true, false));
        // Round again.
        assert_eq!(advance(0.5), (true, true));
        assert_eq!(v.0.get().offset[0], 0.0);
    }

    #[test]
    fn key_frames_wait_move_and_stop() {
        let c = Compositor::new().unwrap();
        let v = c.CreateContainerVisual().unwrap();
        let a = c.CreateScalarKeyFrameAnimation().unwrap();
        a.InsertKeyFrame(0.0, 0.2).unwrap();
        a.InsertKeyFrame(1.0, 0.8).unwrap();
        a.SetDuration(TimeSpan(Duration::from_millis(100))).unwrap();
        a.SetDelayTime(TimeSpan(Duration::from_millis(100))).unwrap();
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay).unwrap();
        v.StartAnimation(&"Opacity".into(), &a).unwrap();
        assert_eq!(v.0.get().opacity, 0.2);
        run(0.5);
        assert!((v.0.get().opacity - 0.8).abs() < 1e-5);
    }
}
