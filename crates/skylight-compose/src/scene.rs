//! The visual tree and its animations. Everything lives on the UI thread.

use crate::core::{Result, HSTRING};
use crate::expression::{self, Node, Value};
use crate::Foundation::Numerics::{Vector2, Vector3};
use crate::Foundation::{IReference, TimeSpan};
use crate::UI::Color;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Deref;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};
use tiny_skia::{Path, Pixmap};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    Container,
    /// A container drawn as one picture when it has an effect.
    Layer,
    Sprite,
    ShapeVisual,
    Shape,
    RoundedRect,
    Ellipse,
    Line,
    Path,
    GeometricClip,
    InsetClip,
    ColorBrush,
    GradientBrush,
    ColorStop,
    SurfaceBrush,
    EffectBrush,
    Properties,
}

pub(crate) struct Obj {
    pub kind: Kind,
    props: RefCell<HashMap<String, [f32; 4]>>,
    pub children: RefCell<Vec<Rc<Obj>>>,
    /// Shapes of a shape visual, or the colours of a gradient.
    pub shapes: RefCell<Vec<Rc<Obj>>>,
    parent: RefCell<Weak<Obj>>,
    /// Brush of a sprite or fill of a shape.
    pub brush: RefCell<Option<Rc<Obj>>>,
    pub stroke: RefCell<Option<Rc<Obj>>>,
    pub clip: RefCell<Option<Rc<Obj>>>,
    /// Outline of a shape or a geometric clip.
    pub geometry: RefCell<Option<Rc<Obj>>>,
    /// Picture behind an effect, or the effect on a layer.
    pub source: RefCell<Option<Rc<Obj>>>,
    pub surface: RefCell<Option<Rc<Pixmap>>>,
    pub stretch: Cell<CompositionStretch>,
    pub round_caps: Cell<bool>,
    /// Outline of a path geometry.
    pub path: RefCell<Option<Rc<Path>>>,
    /// Gradient points are pixels, not parts of what is painted.
    pub absolute: Cell<bool>,
    /// The effect keeps the edges of its picture solid.
    pub hard: Cell<bool>,
    /// The blurred picture made last: of which surface, how much, how strong
    /// its colours are, and the result.
    pub blurred: RefCell<Option<((usize, u32, u32), Rc<Pixmap>)>>,
    anims: RefCell<Vec<(String, Running)>>,
    /// The number of its last change.
    stamp: Cell<u64>,
}

thread_local! {
    static ANIMATED: RefCell<Vec<Weak<Obj>>> = const { RefCell::new(Vec::new()) };
    /// Counts every change to anything.
    static CLOCK: Cell<u64> = const { Cell::new(1) };
}

/// The number of the last change.
pub(crate) fn clock() -> u64 {
    CLOCK.get()
}

fn tick() -> u64 {
    CLOCK.set(CLOCK.get() + 1);
    CLOCK.get()
}

fn split(path: &str) -> (&str, Option<usize>) {
    match path.rsplit_once('.') {
        Some((base, "X" | "x")) => (base, Some(0)),
        Some((base, "Y" | "y")) => (base, Some(1)),
        Some((base, "Z" | "z")) => (base, Some(2)),
        // An effect property such as "Blur.BlurAmount".
        _ => (path, None),
    }
}

fn unset(name: &str) -> [f32; 4] {
    match name {
        "Scale" => [1.0, 1.0, 1.0, 0.0],
        "Opacity" | "TrimEnd" | "StrokeThickness" | "Colour.Saturation" => [1.0, 0.0, 0.0, 0.0],
        _ => [0.0; 4],
    }
}

fn width(name: &str) -> usize {
    match name {
        "Scale" | "Offset" | "CenterPoint" => 3,
        "Size" | "CornerRadius" | "Center" | "Radius" | "Start" | "End" => 2,
        "Color" => 4,
        _ => 1,
    }
}

impl Obj {
    fn new(kind: Kind) -> Rc<Self> {
        Rc::new(Self {
            kind,
            props: Default::default(),
            children: Default::default(),
            shapes: Default::default(),
            parent: Default::default(),
            brush: Default::default(),
            stroke: Default::default(),
            clip: Default::default(),
            geometry: Default::default(),
            source: Default::default(),
            surface: Default::default(),
            stretch: Cell::new(CompositionStretch::Uniform),
            round_caps: Cell::new(false),
            path: Default::default(),
            absolute: Cell::new(false),
            hard: Cell::new(false),
            blurred: Default::default(),
            anims: Default::default(),
            stamp: Cell::new(tick()),
        })
    }

    fn touch(&self) {
        self.stamp.set(tick());
    }

    /// Too faint or too small to be drawn, with all that is in it.
    pub fn hidden(&self) -> bool {
        let scale = self.get("Scale");
        self.one("Opacity") < 0.004 || scale[0].abs() < 0.001 || scale[1].abs() < 0.001
    }

    /// The number of the last change that shows, here or in anything below.
    pub fn newest(&self) -> u64 {
        let own = self.stamp.get();
        if self.hidden() {
            return own;
        }
        let one = [&self.brush, &self.stroke, &self.clip, &self.geometry, &self.source];
        let one = one.into_iter().filter_map(|o| o.borrow().as_ref().map(|o| o.newest()));
        let many = [&self.shapes, &self.children];
        let many = many.into_iter().filter_map(|all| all.borrow().iter().map(|o| o.newest()).max());
        one.chain(many).fold(own, u64::max)
    }

    pub fn get(&self, name: &str) -> [f32; 4] {
        self.props.borrow().get(name).copied().unwrap_or_else(|| unset(name))
    }

    pub fn one(&self, name: &str) -> f32 {
        self.get(name)[0]
    }

    fn read(&self, path: &str) -> Value {
        match split(path) {
            (base, Some(i)) => Value::scalar(self.get(base)[i]),
            // Lower-case letters name entries of a property set.
            (base, None) => Value { v: self.get(base), n: width(base) },
        }
    }

    /// Writes a property without ending its animation.
    fn put(&self, path: &str, value: [f32; 4]) {
        let (base, part) = split(path);
        let mut new = self.get(base);
        match part {
            Some(i) => new[i] = value[0],
            None => new = value,
        }
        if self.props.borrow_mut().insert(base.into(), new) != Some(new) {
            self.touch();
        }
    }

    /// Ends animations of this property and of its parts.
    fn halt(&self, path: &str) {
        self.anims.borrow_mut().retain(|(p, _)| p != path && split(p).0 != path);
    }

    fn set(&self, path: &str, value: [f32; 4]) {
        self.halt(path);
        self.put(path, value);
    }

    /// Advances this object. True while something still moves by itself.
    fn advance(&self, now: Instant) -> bool {
        let mut moving = false;
        let mut done = vec![];
        let mut writes = vec![];
        for (path, run) in self.anims.borrow_mut().iter_mut() {
            if let Running::Expression(..) = run {
                continue;
            }
            let (value, finished) = run.value(now);
            writes.push((path.clone(), value));
            if finished {
                done.push(path.clone());
            } else {
                moving |= !run.paused();
            }
        }
        for (path, value) in writes {
            self.put(&path, value);
        }
        self.anims.borrow_mut().retain(|(p, _)| !done.contains(p));
        moving
    }

    fn follow(self: &Rc<Self>) {
        for (path, run) in self.anims.borrow().iter() {
            let Running::Expression(node, refs, scalars) = run else { continue };
            let value = node.eval(&|name, path| {
                if name == "this" {
                    return self.read(path);
                }
                match refs.get(name).and_then(Weak::upgrade) {
                    Some(o) => o.read(path),
                    None => Value::scalar(scalars.get(name).copied().unwrap_or(0.0)),
                }
            });
            // At once, as the next one may refer to it.
            self.put(path, value.v);
        }
    }

    fn start(self: &Rc<Self>, path: &str, spec: &Spec) {
        let now = Instant::now();
        let (base, part) = split(path);
        let from = match part {
            Some(i) => [self.get(base)[i], 0.0, 0.0, 0.0],
            None => self.get(base),
        };
        // A spring that is sent somewhere else keeps its speed.
        let speed = self.anims.borrow().iter().find(|(p, _)| p == path).and_then(|(_, r)| r.speed(now));
        let run = match spec {
            Spec::Spring { to, period, damping, push } => Running::Spring {
                from,
                to: *to,
                speed: push.or(speed).unwrap_or_default(),
                period: period.as_secs_f32().max(0.001),
                damping: damping.max(0.05),
                at: now,
            },
            Spec::Frames { frames, time, delay, early, times } => Running::Frames {
                from,
                frames: frames.clone(),
                time: time.as_secs_f32().max(0.001),
                delay: delay.as_secs_f32(),
                early: *early,
                times: *times,
                at: now,
                paused: None,
            },
            Spec::Expression { node, refs, scalars } => {
                Running::Expression(node.clone(), refs.clone(), scalars.clone())
            }
        };
        self.halt(path);
        self.anims.borrow_mut().push((path.into(), run));
        ANIMATED.with_borrow_mut(|all| {
            if !all.iter().any(|w| w.as_ptr() == Rc::as_ptr(self)) {
                all.push(Rc::downgrade(self));
            }
        });
        // Show the first value at once.
        self.advance(now);
        self.follow();
        self.touch();
    }
}

/// Moves every animation to `now`. True while another frame will differ.
pub(crate) fn advance(now: Instant) -> bool {
    let all: Vec<Rc<Obj>> = ANIMATED.with_borrow_mut(|all| {
        all.retain(|w| w.upgrade().is_some_and(|o| !o.anims.borrow().is_empty()));
        all.iter().filter_map(Weak::upgrade).collect()
    });
    let mut moving = false;
    for o in &all {
        moving |= o.advance(now);
    }
    // Expressions read what the others just wrote, and each other.
    for _ in 0..2 {
        for o in &all {
            o.follow();
        }
    }
    moving
}

/// True while something moves that the eye follows. What goes on forever, or
/// takes long to arrive, is too slow for that.
pub(crate) fn lively() -> bool {
    ANIMATED.with_borrow(|all| {
        all.iter().filter_map(Weak::upgrade).any(|o| {
            o.anims.borrow().iter().any(|(_, run)| match run {
                Running::Spring { .. } => true,
                Running::Frames { time, times, paused, .. } => {
                    paused.is_none() && times.is_finite() && *time < LONG
                }
                Running::Expression(..) => false,
            })
        })
    })
}

/// Seconds from which on a movement is slow, such as that of a song's position.
const LONG: f32 = 8.0;
/// Steps a slow movement is made of. Each is a fraction of a pixel on anything
/// the island shows, and between two of them nothing has to be drawn.
const STEPS: f32 = 2000.0;

pub(crate) enum Running {
    Spring { from: [f32; 4], to: [f32; 4], speed: [f32; 4], period: f32, damping: f32, at: Instant },
    Frames {
        from: [f32; 4],
        frames: Vec<Frame>,
        time: f32,
        delay: f32,
        early: bool,
        /// How often it plays, which may be endless.
        times: f32,
        at: Instant,
        paused: Option<Instant>,
    },
    Expression(Rc<Node>, HashMap<String, Weak<Obj>>, HashMap<String, f32>),
}

/// Position and speed of one component of a damped spring.
fn spring(from: f32, to: f32, speed: f32, period: f32, damping: f32, t: f32) -> (f32, f32, f32) {
    // Read as the time for one radian, not one full turn. A full turn in the
    // 62 ms the island asks for would be over in four frames, long before the
    // fades that go with it; this way it glides for about 0.4 s.
    let w = 1.0 / period;
    let a = from - to;
    if damping < 1.0 {
        let wd = w * (1.0 - damping * damping).sqrt();
        let b = (speed + damping * w * a) / wd;
        let fall = (-damping * w * t).exp();
        let (sin, cos) = (wd * t).sin_cos();
        let x = fall * (a * cos + b * sin);
        let v = -damping * w * x + fall * wd * (b * cos - a * sin);
        (to + x, v, fall * (a.abs() + b.abs()))
    } else {
        let b = speed + w * a;
        let fall = (-w * t).exp();
        let x = fall * (a + b * t);
        (to + x, fall * b - w * x, fall * (a.abs() + (b * t).abs()))
    }
}

impl Running {
    fn paused(&self) -> bool {
        matches!(self, Running::Frames { paused: Some(_), .. })
    }

    fn speed(&self, now: Instant) -> Option<[f32; 4]> {
        let Running::Spring { from, to, speed, period, damping, at } = self else { return None };
        let t = now.duration_since(*at).as_secs_f32();
        Some(std::array::from_fn(|i| spring(from[i], to[i], speed[i], *period, *damping, t).1))
    }

    fn value(&self, now: Instant) -> ([f32; 4], bool) {
        match self {
            Running::Spring { from, to, speed, period, damping, at } => {
                let t = now.duration_since(*at).as_secs_f32();
                let all: [(f32, f32, f32); 4] =
                    std::array::from_fn(|i| spring(from[i], to[i], speed[i], *period, *damping, t));
                if t > 0.0 && all.iter().all(|a| a.2 < 0.002) {
                    (*to, true)
                } else {
                    (all.map(|a| a.0), false)
                }
            }
            Running::Frames { from, frames, time, delay, early, times, at, paused } => {
                let spent = paused.unwrap_or(now).duration_since(*at).as_secs_f32() - delay;
                if spent < 0.0 {
                    let first = frames.first().filter(|f| *early && f.at <= 0.0);
                    return (first.map_or(*from, |f| f.value), false);
                }
                let mut t = spent / time;
                let done = t >= *times;
                t = if done { 1.0 } else { t.fract() };
                if *time >= LONG && times.is_finite() {
                    t = (t * STEPS).floor() / STEPS;
                }
                let (mut before, mut start) = (*from, 0.0);
                for f in frames {
                    if t <= f.at {
                        let span = f.at - start;
                        let part = if span > 0.0 { f.ease.apply((t - start) / span) } else { 1.0 };
                        return (std::array::from_fn(|i| before[i] + (f.value[i] - before[i]) * part), done);
                    }
                    (before, start) = (f.value, f.at);
                }
                (before, done)
            }
            Running::Expression(..) => ([0.0; 4], false),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Ease {
    Linear,
    /// Control points of a cubic Bezier from (0, 0) to (1, 1).
    Cubic(f32, f32, f32, f32),
}

/// What a keyframe gets when it names no easing.
const SMOOTH: Ease = Ease::Cubic(0.25, 0.1, 0.25, 1.0);

impl Ease {
    fn apply(self, x: f32) -> f32 {
        let Ease::Cubic(x1, y1, x2, y2) = self else { return x };
        let at = |a: f32, b: f32, t: f32| {
            let u = 1.0 - t;
            3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
        };
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..20 {
            let mid = (low + high) / 2.0;
            if at(x1, x2, mid) < x { low = mid } else { high = mid }
        }
        at(y1, y2, (low + high) / 2.0)
    }
}

#[derive(Clone)]
pub(crate) struct Frame {
    at: f32,
    value: [f32; 4],
    ease: Ease,
}

pub(crate) enum Spec {
    /// `push` is the speed it starts with, if that was said.
    Spring { to: [f32; 4], period: Duration, damping: f32, push: Option<[f32; 4]> },
    Frames { frames: Vec<Frame>, time: Duration, delay: Duration, early: bool, times: f32 },
    Expression { node: Rc<Node>, refs: HashMap<String, Weak<Obj>>, scalars: HashMap<String, f32> },
}

/// What a wrapper holds, for casting between them.
#[derive(Clone)]
pub enum Handle {
    #[doc(hidden)]
    Object(ObjectRef),
    #[doc(hidden)]
    Animation(AnimationRef),
}

#[derive(Clone)]
pub struct ObjectRef(pub(crate) Rc<Obj>);
#[derive(Clone)]
pub struct AnimationRef(pub(crate) Rc<RefCell<Spec>>);

pub trait Wrapper: Sized {
    fn handle(&self) -> Handle;
    fn from_handle(h: Handle) -> Option<Self>;
}

pub trait Interface: Wrapper {
    fn cast<T: Wrapper>(&self) -> Result<T> {
        T::from_handle(self.handle()).ok_or_else(|| crate::core::Error::new("not that kind of object"))
    }
}

impl<T: Wrapper> Interface for T {}

/// Lets a generic caller pass any composition object by reference.
pub trait Param<T> {
    /// # Safety
    /// Always safe here; the Windows original is not.
    unsafe fn param(self) -> Borrowed<T>;
}

pub struct Borrowed<T>(T);

impl<T> Borrowed<T> {
    pub fn borrow(&self) -> Option1<&T> {
        Option1(&self.0)
    }
}

/// The shape of Windows' borrowed-or-nothing value.
pub struct Option1<T>(T);

impl<T> Option1<T> {
    pub fn ok(self) -> Result<T> {
        Ok(self.0)
    }
}

impl<T: Wrapper> Param<CompositionObject> for &T {
    unsafe fn param(self) -> Borrowed<CompositionObject> {
        match self.handle() {
            Handle::Object(o) => Borrowed(CompositionObject(o)),
            Handle::Animation(_) => unreachable!("animations are not animated"),
        }
    }
}

/// A wrapper around any object; the parent type of all the others.
#[derive(Clone)]
pub struct CompositionObject(ObjectRef);

impl Wrapper for CompositionObject {
    fn handle(&self) -> Handle {
        Handle::Object(self.0.clone())
    }
    fn from_handle(h: Handle) -> Option<Self> {
        match h {
            Handle::Object(o) => Some(Self(o)),
            Handle::Animation(_) => None,
        }
    }
}

impl CompositionObject {
    fn make(kind: Kind) -> Self {
        Self(ObjectRef(Obj::new(kind)))
    }

    pub(crate) fn obj(&self) -> &Rc<Obj> {
        &self.0 .0
    }

    pub fn StartAnimation(&self, what: &HSTRING, a: &CompositionAnimation) -> Result<()> {
        self.obj().start(&what.0, &a.0 .0.borrow());
        Ok(())
    }

    pub fn StopAnimation(&self, what: &HSTRING) -> Result<()> {
        self.obj().halt(&what.0);
        Ok(())
    }

    pub fn TryGetAnimationController(&self, what: &HSTRING) -> Result<AnimationController> {
        let known = self.obj().anims.borrow().iter().any(|(p, _)| *p == what.0);
        if !known {
            return Err(crate::core::Error::new("nothing is animating"));
        }
        Ok(AnimationController { on: self.obj().clone(), path: what.0.clone() })
    }
}

pub struct AnimationController {
    on: Rc<Obj>,
    path: String,
}

impl AnimationController {
    fn each(&self, f: impl FnOnce(&mut Instant, &mut Option<Instant>)) -> Result<()> {
        for (p, run) in self.on.anims.borrow_mut().iter_mut() {
            if let (true, Running::Frames { at, paused, .. }) = (*p == self.path, run) {
                f(at, paused);
                self.on.touch();
                break;
            }
        }
        Ok(())
    }

    pub fn Pause(&self) -> Result<()> {
        self.each(|_, paused| {
            paused.get_or_insert_with(Instant::now);
        })
    }

    pub fn Resume(&self) -> Result<()> {
        self.each(|at, paused| {
            if let Some(since) = paused.take() {
                *at += since.elapsed();
            }
        })
    }
}

/// A wrapper type that behaves as its parent type too.
macro_rules! kind {
    ($($name:ident: $parent:ty),* $(,)?) => {$(
        #[derive(Clone)]
        pub struct $name($parent);

        impl Deref for $name {
            type Target = $parent;
            fn deref(&self) -> &$parent {
                &self.0
            }
        }

        impl Wrapper for $name {
            fn handle(&self) -> Handle {
                self.0.handle()
            }
            fn from_handle(h: Handle) -> Option<Self> {
                <$parent>::from_handle(h).map(Self)
            }
        }
    )*};
}

kind! {
    Visual: CompositionObject,
    ContainerVisual: Visual,
    LayerVisual: ContainerVisual,
    SpriteVisual: Visual,
    ShapeVisual: ContainerVisual,
    CompositionPropertySet: CompositionObject,
    CompositionSpriteShape: CompositionObject,
    CompositionGeometry: CompositionObject,
    CompositionRoundedRectangleGeometry: CompositionGeometry,
    CompositionEllipseGeometry: CompositionGeometry,
    CompositionLineGeometry: CompositionGeometry,
    CompositionPathGeometry: CompositionGeometry,
    CompositionClip: CompositionObject,
    CompositionGeometricClip: CompositionClip,
    InsetClip: CompositionClip,
    CompositionBrush: CompositionObject,
    CompositionColorBrush: CompositionBrush,
    CompositionLinearGradientBrush: CompositionBrush,
    CompositionColorGradientStop: CompositionObject,
    CompositionSurfaceBrush: CompositionBrush,
    CompositionEffectBrush: CompositionBrush,
}

/// The Windows methods take a parent type or anything below it. Spelled out,
/// so it also works on a value still being unwrapped with `?`.
macro_rules! parents {
    ($parent:ty: $($name:ident),*) => {
        impl AsRef<$parent> for $parent {
            fn as_ref(&self) -> &$parent {
                self
            }
        }
        $(impl AsRef<$parent> for $name {
            fn as_ref(&self) -> &$parent {
                &self.0
            }
        })*
    };
}

parents!(CompositionBrush: CompositionColorBrush, CompositionLinearGradientBrush, CompositionSurfaceBrush, CompositionEffectBrush);
parents!(CompositionClip: CompositionGeometricClip, InsetClip);
parents!(CompositionEasingFunction: LinearEasingFunction, CubicBezierEasingFunction);

fn v2(v: Vector2) -> [f32; 4] {
    [v.x, v.y, 0.0, 0.0]
}
fn v3(v: Vector3) -> [f32; 4] {
    [v.x, v.y, v.z, 0.0]
}
fn rgba(c: Color) -> [f32; 4] {
    [c.R, c.G, c.B, c.A].map(|v| v as f32 / 255.0)
}

fn keep(on: &Obj, slot: &RefCell<Option<Rc<Obj>>>, o: &CompositionObject) -> Result<()> {
    *slot.borrow_mut() = Some(o.obj().clone());
    on.touch();
    Ok(())
}

impl Visual {
    pub fn SetOffset(&self, v: Vector3) -> Result<()> {
        self.obj().set("Offset", v3(v));
        Ok(())
    }
    pub fn SetSize(&self, v: Vector2) -> Result<()> {
        self.obj().set("Size", v2(v));
        Ok(())
    }
    /// Part of the parent's size that is added to its own.
    pub fn SetRelativeSizeAdjustment(&self, v: Vector2) -> Result<()> {
        self.obj().set("RelativeSizeAdjustment", v2(v));
        Ok(())
    }
    pub fn SetScale(&self, v: Vector3) -> Result<()> {
        self.obj().set("Scale", v3(v));
        Ok(())
    }
    pub fn SetCenterPoint(&self, v: Vector3) -> Result<()> {
        self.obj().set("CenterPoint", v3(v));
        Ok(())
    }
    pub fn SetOpacity(&self, v: f32) -> Result<()> {
        self.obj().set("Opacity", [v, 0.0, 0.0, 0.0]);
        Ok(())
    }
    pub fn SetRotationAngleInDegrees(&self, v: f32) -> Result<()> {
        self.obj().set("RotationAngleInDegrees", [v, 0.0, 0.0, 0.0]);
        Ok(())
    }
    pub fn SetClip(&self, clip: &impl AsRef<CompositionClip>) -> Result<()> {
        keep(self.obj(), &self.obj().clip, clip.as_ref())
    }
    pub fn Parent(&self) -> Result<ContainerVisual> {
        let parent = self.obj().parent.borrow().upgrade();
        let parent = parent.ok_or_else(|| crate::core::Error::new("no parent"))?;
        Ok(ContainerVisual(Visual(CompositionObject(ObjectRef(parent)))))
    }
}

impl ContainerVisual {
    pub fn Children(&self) -> Result<VisualCollection> {
        Ok(VisualCollection(self.obj().clone()))
    }
}

impl LayerVisual {
    /// Draws everything in it through `effect`, or as usual without one.
    pub fn SetEffect<'a>(&self, effect: impl Into<Option<&'a CompositionEffectBrush>>) -> Result<()> {
        *self.obj().source.borrow_mut() = effect.into().map(|e| e.obj().clone());
        self.obj().touch();
        Ok(())
    }
}

impl SpriteVisual {
    pub fn SetBrush(&self, brush: &impl AsRef<CompositionBrush>) -> Result<()> {
        keep(self.obj(), &self.obj().brush, brush.as_ref())
    }
}

impl ShapeVisual {
    pub fn Shapes(&self) -> Result<ShapeCollection> {
        Ok(ShapeCollection(self.obj().clone()))
    }
}

pub struct VisualCollection(Rc<Obj>);

impl VisualCollection {
    fn take(child: &Rc<Obj>) {
        let parent = std::mem::take(&mut *child.parent.borrow_mut()).upgrade();
        if let Some(parent) = parent {
            parent.children.borrow_mut().retain(|c| !Rc::ptr_eq(c, child));
            parent.touch();
        }
    }

    fn insert(&self, v: &Visual, top: bool) -> Result<()> {
        let child = v.obj();
        Self::take(child);
        *child.parent.borrow_mut() = Rc::downgrade(&self.0);
        let mut all = self.0.children.borrow_mut();
        let at = if top { all.len() } else { 0 };
        all.insert(at, child.clone());
        self.0.touch();
        Ok(())
    }

    pub fn InsertAtTop(&self, v: &Visual) -> Result<()> {
        self.insert(v, true)
    }
    pub fn InsertAtBottom(&self, v: &Visual) -> Result<()> {
        self.insert(v, false)
    }
    pub fn Remove(&self, v: &Visual) -> Result<()> {
        Self::take(v.obj());
        Ok(())
    }
    pub fn RemoveAll(&self) -> Result<()> {
        for child in self.0.children.borrow_mut().drain(..) {
            *child.parent.borrow_mut() = Weak::new();
        }
        self.0.touch();
        Ok(())
    }
}

pub struct ShapeCollection(Rc<Obj>);

impl ShapeCollection {
    pub fn Append(&self, shape: &CompositionSpriteShape) -> Result<()> {
        self.0.shapes.borrow_mut().push(shape.obj().clone());
        self.0.touch();
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub enum CompositionStrokeCap {
    Flat,
    Round,
}

#[derive(Clone, Copy, PartialEq)]
pub enum CompositionMappingMode {
    Absolute,
    Relative,
}

#[derive(Clone, Copy, PartialEq)]
pub enum CompositionStretch {
    Fill,
    Uniform,
    UniformToFill,
}

#[derive(Clone, Copy)]
pub enum AnimationIterationBehavior {
    Count,
    Forever,
}

#[derive(Clone, Copy)]
pub enum AnimationDelayBehavior {
    SetInitialValueAfterDelay,
    SetInitialValueBeforeDelay,
}

impl CompositionSpriteShape {
    pub fn SetFillBrush(&self, brush: &impl AsRef<CompositionBrush>) -> Result<()> {
        keep(self.obj(), &self.obj().brush, brush.as_ref())
    }
    pub fn SetStrokeBrush(&self, brush: &impl AsRef<CompositionBrush>) -> Result<()> {
        keep(self.obj(), &self.obj().stroke, brush.as_ref())
    }
    pub fn SetStrokeThickness(&self, v: f32) -> Result<()> {
        self.obj().set("StrokeThickness", [v, 0.0, 0.0, 0.0]);
        Ok(())
    }
    pub fn SetStrokeStartCap(&self, cap: CompositionStrokeCap) -> Result<()> {
        self.obj().round_caps.set(matches!(cap, CompositionStrokeCap::Round));
        self.obj().touch();
        Ok(())
    }
    pub fn SetStrokeEndCap(&self, cap: CompositionStrokeCap) -> Result<()> {
        self.SetStrokeStartCap(cap)
    }
}

impl CompositionClip {
    /// Turns the outline about the origin. Its offset comes after that.
    pub fn SetRotationAngleInDegrees(&self, v: f32) -> Result<()> {
        self.obj().set("RotationAngleInDegrees", [v, 0.0, 0.0, 0.0]);
        Ok(())
    }
}

impl CompositionRoundedRectangleGeometry {
    pub fn SetSize(&self, v: Vector2) -> Result<()> {
        self.obj().set("Size", v2(v));
        Ok(())
    }
    pub fn SetCornerRadius(&self, v: Vector2) -> Result<()> {
        self.obj().set("CornerRadius", v2(v));
        Ok(())
    }
}

impl CompositionGeometry {
    /// Draws the outline only up to this part of its length.
    pub fn SetTrimEnd(&self, v: f32) -> Result<()> {
        self.obj().set("TrimEnd", [v, 0.0, 0.0, 0.0]);
        Ok(())
    }
}

impl CompositionEllipseGeometry {
    pub fn SetCenter(&self, v: Vector2) -> Result<()> {
        self.obj().set("Center", v2(v));
        Ok(())
    }
    pub fn SetRadius(&self, v: Vector2) -> Result<()> {
        self.obj().set("Radius", v2(v));
        Ok(())
    }
}

impl CompositionLineGeometry {
    pub fn SetStart(&self, v: Vector2) -> Result<()> {
        self.obj().set("Start", v2(v));
        Ok(())
    }
    pub fn SetEnd(&self, v: Vector2) -> Result<()> {
        self.obj().set("End", v2(v));
        Ok(())
    }
}

impl CompositionColorBrush {
    pub fn SetColor(&self, color: Color) -> Result<()> {
        self.obj().set("Color", rgba(color));
        Ok(())
    }
}

impl CompositionColorGradientStop {
    pub fn SetColor(&self, color: Color) -> Result<()> {
        self.obj().set("Color", rgba(color));
        Ok(())
    }
}

impl CompositionLinearGradientBrush {
    pub fn SetMappingMode(&self, mode: CompositionMappingMode) -> Result<()> {
        self.obj().absolute.set(mode == CompositionMappingMode::Absolute);
        self.obj().touch();
        Ok(())
    }
    pub fn SetStartPoint(&self, v: Vector2) -> Result<()> {
        self.obj().set("Start", v2(v));
        Ok(())
    }
    pub fn SetEndPoint(&self, v: Vector2) -> Result<()> {
        self.obj().set("End", v2(v));
        Ok(())
    }
    pub fn ColorStops(&self) -> Result<StopCollection> {
        Ok(StopCollection(self.obj().clone()))
    }
}

pub struct StopCollection(Rc<Obj>);

impl StopCollection {
    pub fn Append(&self, stop: &CompositionColorGradientStop) -> Result<()> {
        self.0.shapes.borrow_mut().push(stop.obj().clone());
        self.0.touch();
        Ok(())
    }
}

impl CompositionPropertySet {
    pub fn InsertVector2(&self, name: &HSTRING, v: Vector2) -> Result<()> {
        self.obj().set(&name.0, v2(v));
        Ok(())
    }
    pub fn InsertScalar(&self, name: &HSTRING, v: f32) -> Result<()> {
        self.obj().set(&name.0, [v, 0.0, 0.0, 0.0]);
        Ok(())
    }
}

impl CompositionSurfaceBrush {
    pub fn SetSurface(&self, surface: &CompositionDrawingSurface) -> Result<()> {
        *self.obj().surface.borrow_mut() = Some(surface.0.clone());
        self.obj().touch();
        Ok(())
    }
    pub fn SetStretch(&self, stretch: CompositionStretch) -> Result<()> {
        self.obj().stretch.set(stretch);
        self.obj().touch();
        Ok(())
    }
}

impl CompositionEffectBrush {
    pub fn SetSourceParameter(&self, _: &HSTRING, source: &CompositionBrush) -> Result<()> {
        keep(self.obj(), &self.obj().source, source)
    }
    /// The amounts of the effect live on the brush itself.
    pub fn Properties(&self) -> Result<CompositionPropertySet> {
        Ok(CompositionPropertySet((***self).clone()))
    }
}

/// A drawn picture, in physical pixels.
#[derive(Clone)]
pub struct CompositionDrawingSurface(pub(crate) Rc<Pixmap>);

impl CompositionDrawingSurface {
    /// Linux only: wraps a picture the app has drawn.
    pub fn new(pixels: Pixmap) -> Self {
        Self(Rc::new(pixels))
    }
}

/// Makes brushes that blur the surface behind them and change how strong its
/// colours are. With `hard` the edges of the surface stay solid.
#[derive(Clone, Default)]
pub struct CompositionEffectFactory {
    pub hard: bool,
}

impl CompositionEffectFactory {
    pub fn CreateBrush(&self) -> Result<CompositionEffectBrush> {
        let brush = brush(Kind::EffectBrush);
        brush.obj().hard.set(self.hard);
        Ok(CompositionEffectBrush(brush))
    }
}

/// An animation that has not been started on anything yet.
#[derive(Clone)]
pub struct CompositionAnimation(AnimationRef);

impl Wrapper for CompositionAnimation {
    fn handle(&self) -> Handle {
        Handle::Animation(self.0.clone())
    }
    fn from_handle(h: Handle) -> Option<Self> {
        match h {
            Handle::Animation(a) => Some(Self(a)),
            Handle::Object(_) => None,
        }
    }
}

impl CompositionAnimation {
    fn make(spec: Spec) -> Self {
        Self(AnimationRef(Rc::new(RefCell::new(spec))))
    }

    fn edit(&self, f: impl FnOnce(&mut Spec)) -> Result<()> {
        f(&mut self.0 .0.borrow_mut());
        Ok(())
    }

    pub fn SetReferenceParameter(&self, name: &HSTRING, o: &CompositionObject) -> Result<()> {
        self.edit(|s| {
            if let Spec::Expression { refs, .. } = s {
                refs.insert(name.0.clone(), Rc::downgrade(o.obj()));
            }
        })
    }

    pub fn SetScalarParameter(&self, name: &HSTRING, v: f32) -> Result<()> {
        self.edit(|s| {
            if let Spec::Expression { scalars, .. } = s {
                scalars.insert(name.0.clone(), v);
            }
        })
    }
}

kind! {
    ExpressionAnimation: CompositionAnimation,
    SpringScalarNaturalMotionAnimation: CompositionAnimation,
    SpringVector2NaturalMotionAnimation: CompositionAnimation,
    SpringVector3NaturalMotionAnimation: CompositionAnimation,
    KeyFrameAnimation: CompositionAnimation,
    ScalarKeyFrameAnimation: KeyFrameAnimation,
    Vector2KeyFrameAnimation: KeyFrameAnimation,
    Vector3KeyFrameAnimation: KeyFrameAnimation,
    ColorKeyFrameAnimation: KeyFrameAnimation,
    CompositionEasingFunction: CompositionObject,
    LinearEasingFunction: CompositionEasingFunction,
    CubicBezierEasingFunction: CompositionEasingFunction,
}

macro_rules! spring {
    ($($name:ident($value:ty, $into:expr)),*) => {$(
        impl $name {
            pub fn SetPeriod(&self, t: TimeSpan) -> Result<()> {
                self.edit(|s| if let Spec::Spring { period, .. } = s { *period = t.0 })
            }
            pub fn SetDampingRatio(&self, d: f32) -> Result<()> {
                self.edit(|s| if let Spec::Spring { damping, .. } = s { *damping = d })
            }
            pub fn SetFinalValue(&self, v: &IReference<$value>) -> Result<()> {
                let convert: fn($value) -> [f32; 4] = $into;
                self.edit(|s| if let Spec::Spring { to, .. } = s { *to = convert(v.0) })
            }
        }
    )*};
}

spring!(
    SpringScalarNaturalMotionAnimation(f32, |v| [v, 0.0, 0.0, 0.0]),
    SpringVector2NaturalMotionAnimation(Vector2, v2),
    SpringVector3NaturalMotionAnimation(Vector3, v3)
);

impl SpringScalarNaturalMotionAnimation {
    pub fn SetInitialVelocity(&self, v: f32) -> Result<()> {
        self.edit(|s| if let Spec::Spring { push, .. } = s { *push = Some([v, 0.0, 0.0, 0.0]) })
    }
}

impl KeyFrameAnimation {
    fn frame(&self, at: f32, value: [f32; 4], ease: Ease) -> Result<()> {
        self.edit(|s| {
            if let Spec::Frames { frames, .. } = s {
                let spot = frames.partition_point(|f| f.at <= at);
                frames.insert(spot, Frame { at, value, ease });
            }
        })
    }

    pub fn SetDuration(&self, t: TimeSpan) -> Result<()> {
        self.edit(|s| if let Spec::Frames { time, .. } = s { *time = t.0 })
    }
    pub fn SetDelayTime(&self, t: TimeSpan) -> Result<()> {
        self.edit(|s| if let Spec::Frames { delay, .. } = s { *delay = t.0 })
    }
    pub fn SetDelayBehavior(&self, b: AnimationDelayBehavior) -> Result<()> {
        let before = matches!(b, AnimationDelayBehavior::SetInitialValueBeforeDelay);
        self.edit(|s| if let Spec::Frames { early, .. } = s { *early = before })
    }
    pub fn SetIterationBehavior(&self, b: AnimationIterationBehavior) -> Result<()> {
        let to = if matches!(b, AnimationIterationBehavior::Forever) { f32::INFINITY } else { 1.0 };
        self.edit(|s| if let Spec::Frames { times, .. } = s { *times = to })
    }
    pub fn SetIterationCount(&self, count: i32) -> Result<()> {
        self.edit(|s| if let Spec::Frames { times, .. } = s { *times = count.max(1) as f32 })
    }
}

macro_rules! frames {
    ($($name:ident($value:ty, $into:expr)),*) => {$(
        impl $name {
            pub fn InsertKeyFrame(&self, at: f32, v: $value) -> Result<()> {
                let convert: fn($value) -> [f32; 4] = $into;
                self.frame(at, convert(v), SMOOTH)
            }
            pub fn InsertKeyFrameWithEasingFunction(
                &self, at: f32, v: $value, ease: &impl AsRef<CompositionEasingFunction>,
            ) -> Result<()> {
                let convert: fn($value) -> [f32; 4] = $into;
                self.frame(at, convert(v), ease.as_ref().ease())
            }
        }
    )*};
}

frames!(
    ScalarKeyFrameAnimation(f32, |v| [v, 0.0, 0.0, 0.0]),
    Vector2KeyFrameAnimation(Vector2, v2),
    Vector3KeyFrameAnimation(Vector3, v3),
    ColorKeyFrameAnimation(Color, rgba)
);

impl CompositionEasingFunction {
    fn ease(&self) -> Ease {
        match self.obj().props.borrow().get("Curve") {
            Some([a, b, c, d]) => Ease::Cubic(*a, *b, *c, *d),
            None => Ease::Linear,
        }
    }
}

#[derive(Clone, Default)]
pub struct Compositor;

macro_rules! create {
    ($($method:ident => $name:ident = $make:expr),* $(,)?) => {$(
        pub fn $method(&self) -> Result<$name> {
            Ok($make)
        }
    )*};
}

fn visual(kind: Kind) -> Visual {
    Visual(CompositionObject::make(kind))
}

fn geometry(kind: Kind) -> CompositionGeometry {
    CompositionGeometry(CompositionObject::make(kind))
}

fn brush(kind: Kind) -> CompositionBrush {
    CompositionBrush(CompositionObject::make(kind))
}

fn keyed() -> KeyFrameAnimation {
    KeyFrameAnimation(CompositionAnimation::make(Spec::Frames {
        frames: vec![],
        time: Duration::from_millis(250),
        delay: Duration::ZERO,
        early: false,
        times: 1.0,
    }))
}

fn sprung() -> CompositionAnimation {
    CompositionAnimation::make(Spec::Spring { to: [0.0; 4], period: Duration::from_millis(50), damping: 0.6, push: None })
}

impl Compositor {
    pub fn new() -> Result<Self> {
        Ok(Self)
    }

    create! {
        CreateContainerVisual => ContainerVisual = ContainerVisual(visual(Kind::Container)),
        CreateLayerVisual => LayerVisual = LayerVisual(ContainerVisual(visual(Kind::Layer))),
        CreateSpriteVisual => SpriteVisual = SpriteVisual(visual(Kind::Sprite)),
        CreateShapeVisual => ShapeVisual = ShapeVisual(ContainerVisual(visual(Kind::ShapeVisual))),
        CreateColorBrush => CompositionColorBrush = CompositionColorBrush(brush(Kind::ColorBrush)),
        CreateLinearGradientBrush => CompositionLinearGradientBrush = {
            let b = brush(Kind::GradientBrush);
            b.obj().set("End", [1.0, 0.0, 0.0, 0.0]);
            CompositionLinearGradientBrush(b)
        },
        CreateSurfaceBrush => CompositionSurfaceBrush = CompositionSurfaceBrush(brush(Kind::SurfaceBrush)),
        CreateRoundedRectangleGeometry => CompositionRoundedRectangleGeometry =
            CompositionRoundedRectangleGeometry(geometry(Kind::RoundedRect)),
        CreateEllipseGeometry => CompositionEllipseGeometry = CompositionEllipseGeometry(geometry(Kind::Ellipse)),
        CreateLineGeometry => CompositionLineGeometry = CompositionLineGeometry(geometry(Kind::Line)),
        CreateInsetClip => InsetClip = InsetClip(CompositionClip(CompositionObject::make(Kind::InsetClip))),
        CreatePropertySet => CompositionPropertySet =
            CompositionPropertySet(CompositionObject::make(Kind::Properties)),
        CreateSpringScalarAnimation => SpringScalarNaturalMotionAnimation =
            SpringScalarNaturalMotionAnimation(sprung()),
        CreateSpringVector2Animation => SpringVector2NaturalMotionAnimation =
            SpringVector2NaturalMotionAnimation(sprung()),
        CreateSpringVector3Animation => SpringVector3NaturalMotionAnimation =
            SpringVector3NaturalMotionAnimation(sprung()),
        CreateScalarKeyFrameAnimation => ScalarKeyFrameAnimation = ScalarKeyFrameAnimation(keyed()),
        CreateVector2KeyFrameAnimation => Vector2KeyFrameAnimation = Vector2KeyFrameAnimation(keyed()),
        CreateVector3KeyFrameAnimation => Vector3KeyFrameAnimation = Vector3KeyFrameAnimation(keyed()),
        CreateColorKeyFrameAnimation => ColorKeyFrameAnimation = ColorKeyFrameAnimation(keyed()),
        CreateLinearEasingFunction => LinearEasingFunction = LinearEasingFunction(CompositionEasingFunction(
            CompositionObject::make(Kind::Properties))),
    }

    pub fn CreateColorBrushWithColor(&self, color: Color) -> Result<CompositionColorBrush> {
        let b = brush(Kind::ColorBrush);
        b.obj().set("Color", rgba(color));
        Ok(CompositionColorBrush(b))
    }

    pub fn CreateColorGradientStopWithOffsetAndColor(&self, at: f32, color: Color) -> Result<CompositionColorGradientStop> {
        let stop = CompositionObject::make(Kind::ColorStop);
        stop.obj().set("Offset", [at, 0.0, 0.0, 0.0]);
        stop.obj().set("Color", rgba(color));
        Ok(CompositionColorGradientStop(stop))
    }

    /// Cuts so much off each side of a visual.
    pub fn CreateInsetClipWithInsets(&self, left: f32, top: f32, right: f32, bottom: f32) -> Result<InsetClip> {
        let clip = self.CreateInsetClip()?;
        clip.obj().set("Insets", [left, top, right, bottom]);
        Ok(clip)
    }

    /// Linux only: takes the outline itself instead of a Direct2D geometry.
    pub fn CreatePathGeometryWithPath(&self, path: Path) -> Result<CompositionPathGeometry> {
        let g = geometry(Kind::Path);
        *g.obj().path.borrow_mut() = Some(Rc::new(path));
        Ok(CompositionPathGeometry(g))
    }

    pub fn CreateGeometricClipWithGeometry(&self, g: &CompositionGeometry) -> Result<CompositionGeometricClip> {
        let clip = CompositionClip(CompositionObject::make(Kind::GeometricClip));
        keep(clip.obj(), &clip.obj().geometry, g)?;
        Ok(CompositionGeometricClip(clip))
    }

    pub fn CreateSpriteShapeWithGeometry(&self, g: &impl Interface) -> Result<CompositionSpriteShape> {
        let shape = CompositionSpriteShape(CompositionObject::make(Kind::Shape));
        let g: CompositionGeometry = g.cast()?;
        keep(shape.obj(), &shape.obj().geometry, &g)?;
        Ok(shape)
    }

    pub fn CreateCubicBezierEasingFunction(&self, a: Vector2, b: Vector2) -> Result<CubicBezierEasingFunction> {
        let o = CompositionObject::make(Kind::Properties);
        o.obj().set("Curve", [a.x, a.y, b.x, b.y]);
        Ok(CubicBezierEasingFunction(CompositionEasingFunction(o)))
    }

    pub fn CreateExpressionAnimationWithExpression(&self, text: &HSTRING) -> Result<ExpressionAnimation> {
        Ok(ExpressionAnimation(CompositionAnimation::make(Spec::Expression {
            node: Rc::new(expression::parse(&text.0)),
            refs: Default::default(),
            scalars: Default::default(),
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_arrives_and_stops() {
        let c = Compositor::new().unwrap();
        let v = c.CreateContainerVisual().unwrap();
        let a = c.CreateSpringScalarAnimation().unwrap();
        a.SetFinalValue(&IReference(10.0)).unwrap();
        v.StartAnimation(&"Opacity".into(), &a).unwrap();
        assert!(advance(Instant::now() + Duration::from_millis(5)));
        assert!(!advance(Instant::now() + Duration::from_secs(2)));
        assert_eq!(v.obj().one("Opacity"), 10.0);
    }

    #[test]
    fn the_islands_spring_glides() {
        let at = |ms: u32| spring(0.0, 1.0, 0.0, 0.062, 0.76, ms as f32 / 1000.0).0;
        assert!(at(50) < 0.4 && (0.4..0.7).contains(&at(100)), "{} {}", at(50), at(100));
        assert!((at(450) - 1.0).abs() < 0.01);
        // No visible jump between two frames at 60 a second.
        let steps = (0..40).map(|i| (at((i + 1) * 16) - at(i * 16)).abs());
        assert!(steps.fold(0.0, f32::max) < 0.15);
    }

    #[test]
    fn a_slow_movement_rests_between_steps_and_arrives() {
        let c = Compositor::new().unwrap();
        let v = c.CreateContainerVisual().unwrap();
        let a = c.CreateScalarKeyFrameAnimation().unwrap();
        a.InsertKeyFrameWithEasingFunction(1.0, 380.0, &c.CreateLinearEasingFunction().unwrap()).unwrap();
        a.SetDuration(TimeSpan::from(Duration::from_secs(200))).unwrap();
        v.StartAnimation(&"Offset.X".into(), &a).unwrap();
        let (start, x) = (Instant::now(), || v.obj().get("Offset")[0]);
        let (mut changes, mut last) = (0, x());
        for frame in 1..=600 {
            assert!(advance(start + Duration::from_millis(frame * 10)));
            assert!(x() - last < 0.25);
            changes += (x() != last) as u32;
            last = x();
        }
        assert!((55..=65).contains(&changes), "{changes}");
        advance(start + Duration::from_secs(201));
        assert_eq!(x(), 380.0);
    }

    #[test]
    fn a_push_carries_a_spring_away_first() {
        let c = Compositor::new().unwrap();
        let v = c.CreateContainerVisual().unwrap();
        let a = c.CreateSpringScalarAnimation().unwrap();
        a.SetFinalValue(&IReference(0.0)).unwrap();
        a.SetInitialVelocity(900.0).unwrap();
        v.StartAnimation(&"Offset.X".into(), &a).unwrap();
        advance(Instant::now() + Duration::from_millis(20));
        assert!(v.obj().get("Offset")[0] > 4.0);
        advance(Instant::now() + Duration::from_secs(2));
        assert_eq!(v.obj().get("Offset")[0], 0.0);
    }

    #[test]
    fn a_part_of_a_property_can_move_alone() {
        let c = Compositor::new().unwrap();
        let v = c.CreateContainerVisual().unwrap();
        v.SetOffset(Vector3 { x: 3.0, y: 0.0, z: 0.0 }).unwrap();
        let a = c.CreateScalarKeyFrameAnimation().unwrap();
        a.InsertKeyFrame(1.0, -8.0).unwrap();
        a.SetDuration(TimeSpan(Duration::from_millis(100))).unwrap();
        v.StartAnimation(&"Offset.Y".into(), &a).unwrap();
        advance(Instant::now() + Duration::from_secs(1));
        assert_eq!(v.obj().get("Offset"), [3.0, -8.0, 0.0, 0.0]);
    }

    #[test]
    fn expressions_follow_what_they_refer_to() {
        let c = Compositor::new().unwrap();
        let (set, v) = (c.CreatePropertySet().unwrap(), c.CreateContainerVisual().unwrap());
        set.InsertScalar(&"x".into(), 50.0).unwrap();
        let e = c.CreateExpressionAnimationWithExpression(&"Vector3(p.x - half, 0, 0)".into()).unwrap();
        e.SetReferenceParameter(&"p".into(), &set).unwrap();
        e.SetScalarParameter(&"half".into(), 10.0).unwrap();
        v.StartAnimation(&"Offset".into(), &e).unwrap();
        assert_eq!(v.obj().get("Offset")[0], 40.0);
        set.InsertScalar(&"x".into(), 70.0).unwrap();
        advance(Instant::now());
        assert_eq!(v.obj().get("Offset")[0], 60.0);
    }

    #[test]
    fn the_body_follows_its_size_through_several_steps() {
        // As in the island: a size that moves, a body from it, a place from that.
        let c = Compositor::new().unwrap();
        let (m, p) = (c.CreatePropertySet().unwrap(), c.CreatePropertySet().unwrap());
        m.InsertVector2(&"to".into(), Vector2 { x: 100.0, y: 40.0 }).unwrap();
        for (name, v) in [("x", 200.0), ("wide", 10.0), ("up", 60.0), ("round", 42.0)] {
            p.InsertScalar(&name.into(), v).unwrap();
        }
        let b = c.CreateRoundedRectangleGeometry().unwrap();
        let tie = |on: &CompositionObject, what: &str, how: &str| {
            let e = c.CreateExpressionAnimationWithExpression(&how.into()).unwrap();
            for (name, o) in [("m", &*m), ("p", &*p), ("b", &**b)] {
                e.SetReferenceParameter(&name.into(), o).unwrap();
            }
            on.StartAnimation(&what.into(), &e).unwrap();
        };
        tie(&b, "Size", "Vector2(Max(0, m.to.X + p.wide), Max(0, m.to.Y) + p.up)");
        tie(&b, "Offset", "Vector2(p.x - b.Size.X / 2, -p.up)");
        tie(&b, "CornerRadius", "Vector2(Min((b.Size.Y - p.up) / 2, p.round), Min((b.Size.Y - p.up) / 2, p.round))");
        m.InsertVector2(&"to".into(), Vector2 { x: 290.0, y: 200.0 }).unwrap();
        advance(Instant::now());
        let get = |what| { let v = b.obj().get(what); (v[0], v[1]) };
        assert_eq!((get("Size"), get("Offset"), get("CornerRadius")), ((300.0, 260.0), (50.0, -60.0), (42.0, 42.0)));
    }

    #[test]
    fn only_what_shows_counts_as_new() {
        let c = Compositor::new().unwrap();
        let (one, other) = (c.CreateContainerVisual().unwrap(), c.CreateContainerVisual().unwrap());
        let (child, brush) = (c.CreateSpriteVisual().unwrap(), c.CreateColorBrush().unwrap());
        child.SetBrush(&brush).unwrap();
        one.Children().unwrap().InsertAtTop(&child).unwrap();
        let red = Color { A: 255, R: 255, G: 0, B: 0 };
        let news = |v: &ContainerVisual| v.obj().newest();
        // A brush deep inside belongs to its own tree alone.
        let (a, b) = (news(&one), news(&other));
        brush.SetColor(red).unwrap();
        assert!(news(&one) > a && news(&other) == b);
        // The same value again is no change.
        let a = news(&one);
        brush.SetColor(red).unwrap();
        assert_eq!(news(&one), a);
        // What is hidden may change unseen, but hiding and showing count.
        child.SetOpacity(0.0).unwrap();
        let hidden = news(&one);
        assert!(hidden > a);
        brush.SetColor(Color { A: 255, R: 0, G: 0, B: 0 }).unwrap();
        assert_eq!(news(&one), hidden);
        child.SetOpacity(1.0).unwrap();
        assert!(news(&one) > hidden);
        let shown = news(&one);
        one.Children().unwrap().Remove(&child).unwrap();
        assert!(news(&one) > shown);
    }
}
