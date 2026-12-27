//! Draws the tree into a picture, in software. Stands where the Windows
//! compositor process stands.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use crate::scene::{self, CompositionStretch, Kind, Obj, Visual};
use std::rc::Rc;
use std::time::Instant;
use tiny_skia::*;

const BLUR: &str = "Blur.BlurAmount";
const COLOUR: &str = "Colour.Saturation";

/// Linux only: what the app needs to put frames on screen.
impl crate::scene::Compositor {
    /// Moves animations to now. True while the next frame will differ.
    pub fn advance(&self) -> bool {
        scene::advance(Instant::now())
    }

    /// True while something moves that the eye follows.
    pub fn lively(&self) -> bool {
        scene::lively()
    }

    /// Counts up with every change to anything, seen or not.
    pub fn clock(&self) -> u64 {
        scene::clock()
    }

    /// Goes up when what `root` shows has changed.
    pub fn version(&self, root: &Visual) -> u64 {
        root.obj().newest()
    }

    /// Draws `root` and everything on it over `target`.
    pub fn render(&self, root: &Visual, target: &mut Pixmap) {
        let (w, h) = (target.width(), target.height());
        // What the last frame did not use is let go.
        CLIPS.with_borrow_mut(|clips| clips.before = std::mem::take(&mut clips.now));
        draw(root.obj(), target, Transform::identity(), 1.0, None, (w, h), (0.0, 0.0));
    }
}

const KAPPA: f32 = 0.552_285;

/// A box with elliptical corners.
pub(crate) fn rounded(x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32) -> Option<Path> {
    if !(w > 0.0 && h > 0.0) {
        return None;
    }
    let (rx, ry) = (rx.clamp(0.0, w / 2.0), ry.clamp(0.0, h / 2.0));
    if rx <= 0.0 || ry <= 0.0 {
        return Some(PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?));
    }
    let (kx, ky, r, b) = (rx * KAPPA, ry * KAPPA, x + w, y + h);
    let mut p = PathBuilder::new();
    p.move_to(x + rx, y);
    p.line_to(r - rx, y);
    p.cubic_to(r - rx + kx, y, r, y + ry - ky, r, y + ry);
    p.line_to(r, b - ry);
    p.cubic_to(r, b - ry + ky, r - rx + kx, b, r - rx, b);
    p.line_to(x + rx, b);
    p.cubic_to(x + rx - kx, b, x, b - ry + ky, x, b - ry);
    p.line_to(x, y + ry);
    p.cubic_to(x, y + ry - ky, x + rx - kx, y, x + rx, y);
    p.close();
    p.finish()
}

/// Outline of a geometry, up to the share given by its trim.
fn outline(g: &Obj) -> Option<Path> {
    let trim = g.one("TrimEnd").clamp(0.0, 1.0);
    let at = g.get("Offset");
    match g.kind {
        Kind::RoundedRect => {
            let (size, round) = (g.get("Size"), g.get("CornerRadius"));
            rounded(at[0], at[1], size[0], size[1], round[0], round[1])
        }
        Kind::Ellipse => {
            let (c, r) = (g.get("Center"), g.get("Radius"));
            let (cx, cy) = (c[0] + at[0], c[1] + at[1]);
            if trim >= 0.999 {
                return PathBuilder::from_oval(Rect::from_xywh(cx - r[0], cy - r[1], r[0] * 2.0, r[1] * 2.0)?);
            }
            if trim <= 0.0 {
                return None;
            }
            const STEPS: usize = 72;
            let mut p = PathBuilder::new();
            p.move_to(cx + r[0], cy);
            let steps = (STEPS as f32 * trim).ceil() as usize;
            for i in 1..=steps {
                let (sin, cos) = (trim * std::f32::consts::TAU * i as f32 / steps as f32).sin_cos();
                p.line_to(cx + r[0] * cos, cy + r[1] * sin);
            }
            p.finish()
        }
        Kind::Line => {
            let (a, b) = (g.get("Start"), g.get("End"));
            if trim <= 0.0 {
                return None;
            }
            let mut p = PathBuilder::new();
            p.move_to(a[0] + at[0], a[1] + at[1]);
            p.line_to(a[0] + (b[0] - a[0]) * trim + at[0], a[1] + (b[1] - a[1]) * trim + at[1]);
            p.finish()
        }
        Kind::Path => {
            let path = g.path.borrow().as_deref().cloned();
            path.and_then(|p| p.transform(Transform::from_translate(at[0], at[1])))
        }
        _ => None,
    }
}

/// The outline of a clip where the clip puts it.
fn turned(path: Path, clip: &Obj) -> Option<Path> {
    let (at, angle) = (clip.get("Offset"), clip.one("RotationAngleInDegrees"));
    if at[0] == 0.0 && at[1] == 0.0 && angle == 0.0 {
        return Some(path);
    }
    path.transform(Transform::from_translate(at[0], at[1]).pre_concat(Transform::from_rotate(angle)))
}

/// What a brush paints with, on something `size` large.
fn ink(brush: &Obj, opacity: f32, (w, h): (f32, f32)) -> Option<Paint<'static>> {
    if brush.kind != Kind::GradientBrush {
        return Some(paint(brush.get("Color"), opacity));
    }
    let c = |v: f32| v.clamp(0.0, 1.0);
    let stops = brush.shapes.borrow();
    let stops = stops.iter().filter_map(|s| {
        let [r, g, b, a] = s.get("Color");
        Some(GradientStop::new(s.one("Offset"), Color::from_rgba(c(r), c(g), c(b), c(a * opacity))?))
    });
    let (w, h) = if brush.absolute.get() { (1.0, 1.0) } else { (w, h) };
    let at = |name| { let p = brush.get(name); Point::from_xy(p[0] * w, p[1] * h) };
    let shader = LinearGradient::new(at("Start"), at("End"), stops.collect(), SpreadMode::Pad, Transform::identity())?;
    Some(Paint { shader, anti_alias: true, ..Default::default() })
}

fn paint(rgba: [f32; 4], opacity: f32) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    let c = |v: f32| v.clamp(0.0, 1.0);
    let color = Color::from_rgba(c(rgba[0]), c(rgba[1]), c(rgba[2]), c(rgba[3] * opacity));
    p.set_color(color.unwrap_or(Color::TRANSPARENT));
    p
}

/// A mask that cuts drawing to a shape, and to what was cut around it.
struct Clip {
    id: u64,
    mask: Mask,
    /// Nothing outside of this can be seen: left, top, right and bottom.
    bounds: [f32; 4],
}

/// Masks used by the last frame and by this one. Most stay the same from one
/// frame to the next, and drawing one costs more than finding it again.
#[derive(Default)]
struct Clips {
    before: HashMap<u64, Rc<Clip>>,
    now: HashMap<u64, Rc<Clip>>,
    made: u64,
}

thread_local!(static CLIPS: RefCell<Clips> = RefCell::default());

fn narrowed(within: Option<&Clip>, path: &Path, t: Transform, size: (u32, u32)) -> Option<Rc<Clip>> {
    let mut key = DefaultHasher::new();
    (within.map(|c| c.id), size, path.verbs().len()).hash(&mut key);
    let points = path.points().iter().flat_map(|p| [p.x, p.y]);
    for v in points.chain([t.sx, t.kx, t.ky, t.sy, t.tx, t.ty]) {
        v.to_bits().hash(&mut key);
    }
    let key = key.finish();
    CLIPS.with_borrow_mut(|clips| {
        if let Some(clip) = clips.now.get(&key) {
            return Some(clip.clone());
        }
        let clip = match clips.before.remove(&key) {
            Some(clip) => clip,
            None => {
                let mask = match within {
                    Some(c) => {
                        let mut mask = c.mask.clone();
                        mask.intersect_path(path, FillRule::Winding, true, t);
                        mask
                    }
                    None => {
                        let mut mask = Mask::new(size.0, size.1)?;
                        mask.fill_path(path, FillRule::Winding, true, t);
                        mask
                    }
                };
                clips.made += 1;
                let b = path.bounds().transform(t)?;
                let outer = within.map_or([0.0, 0.0, size.0 as f32, size.1 as f32], |c| c.bounds);
                let bounds = [
                    outer[0].max(b.left()), outer[1].max(b.top()), outer[2].min(b.right()), outer[3].min(b.bottom()),
                ];
                Rc::new(Clip { id: clips.made, mask, bounds })
            }
        };
        clips.now.insert(key, clip.clone());
        Some(clip)
    })
}

/// `parent` is the size of the visual this one is in.
#[allow(clippy::too_many_arguments)]
fn draw(
    o: &Rc<Obj>, to: &mut Pixmap, t: Transform, opacity: f32, clip: Option<&Clip>, size: (u32, u32), parent: (f32, f32),
) {
    let opacity = opacity * o.one("Opacity").clamp(0.0, 1.0);
    let scale = o.get("Scale");
    if opacity < 0.004 || o.hidden() {
        return;
    }
    let (fixed, part) = (o.get("Size"), o.get("RelativeSizeAdjustment"));
    let own_size = (fixed[0] + part[0] * parent.0, fixed[1] + part[1] * parent.1);
    let (offset, center) = (o.get("Offset"), o.get("CenterPoint"));
    let angle = o.one("RotationAngleInDegrees");
    let mut t = t.pre_translate(offset[0], offset[1]);
    if scale[0] != 1.0 || scale[1] != 1.0 || angle != 0.0 {
        t = t
            .pre_translate(center[0], center[1])
            .pre_concat(Transform::from_rotate(angle))
            .pre_scale(scale[0], scale[1])
            .pre_translate(-center[0], -center[1]);
    }
    let own = o.clip.borrow().as_ref().map(|clip| match clip.kind {
        Kind::InsetClip => {
            let [left, top, right, bottom] = clip.get("Insets");
            rounded(left, top, own_size.0 - left - right, own_size.1 - top - bottom, 0.0, 0.0)
        }
        _ => clip.geometry.borrow().as_ref().and_then(|g| outline(g)).and_then(|path| turned(path, clip)),
    });
    let narrow;
    let clip = match own {
        // Clipped to nothing.
        Some(None) => return,
        Some(Some(path)) => {
            narrow = narrowed(clip, &path, t, size);
            narrow.as_deref()
        }
        None => clip,
    };
    let mask = clip.map(|c| &c.mask);
    match o.kind {
        Kind::Sprite => sprite(o, own_size, to, t, opacity, mask),
        Kind::ShapeVisual => {
            for s in o.shapes.borrow().iter() {
                shape(s, to, t, opacity, mask);
            }
        }
        Kind::Layer => {
            let amount = o.source.borrow().as_ref().map_or(0.0, |e| e.one(BLUR));
            if amount >= 0.25 {
                return soft(o, amount, to, t, opacity, clip, own_size);
            }
        }
        _ => {}
    }
    for child in o.children.borrow().iter() {
        draw(child, to, t, opacity, clip, size, own_size);
    }
}

/// Draws a layer into a picture of its own and blurs that.
fn soft(o: &Obj, amount: f32, to: &mut Pixmap, t: Transform, opacity: f32, clip: Option<&Clip>, own: (f32, f32)) {
    let whole = [0.0, 0.0, to.width() as f32, to.height() as f32];
    let [left, top, right, bottom] = clip.map_or(whole, |c| c.bounds);
    let (left, top) = (left.floor(), top.floor());
    let (w, h) = ((right - left).ceil(), (bottom - top).ceil());
    if w < 1.0 || h < 1.0 {
        return;
    }
    let Some(mut picture) = Pixmap::new(w as u32, h as u32) else { return };
    for child in o.children.borrow().iter() {
        draw(child, &mut picture, t.post_translate(-left, -top), 1.0, None, (w as u32, h as u32), own);
    }
    let Some(blurred) = blur(&picture, amount) else { return };
    let radius = box_radius(amount);
    let part = if halved(radius) { 2.0 } else { 1.0 };
    let place = Transform::from_translate(left, top);
    let mask = clip.map(|c| &c.mask);
    let grown = margin(radius) as f32;
    put(to, &blurred, (w, h), (w / part, h / part), grown, CompositionStretch::Fill, place, opacity, mask);
}

fn shape(s: &Obj, to: &mut Pixmap, t: Transform, opacity: f32, mask: Option<&Mask>) {
    let Some(geometry) = s.geometry.borrow().clone() else { return };
    let Some(path) = outline(&geometry) else { return };
    let bounds = (path.bounds().right(), path.bounds().bottom());
    if let Some(brush) = s.brush.borrow().as_ref() {
        if let Some(ink) = ink(brush, opacity, bounds) {
            to.fill_path(&path, &ink, FillRule::Winding, t, mask);
        }
    }
    let width = s.one("StrokeThickness");
    if let Some(brush) = s.stroke.borrow().as_ref().filter(|_| width > 0.01) {
        let cap = if s.round_caps.get() { LineCap::Round } else { LineCap::Butt };
        let pen = Stroke { width, line_cap: cap, line_join: LineJoin::Round, ..Default::default() };
        if let Some(ink) = ink(brush, opacity, bounds) {
            to.stroke_path(&path, &ink, &pen, t, mask);
        }
    }
}

fn sprite(o: &Obj, (w, h): (f32, f32), to: &mut Pixmap, t: Transform, opacity: f32, mask: Option<&Mask>) {
    let Some(brush) = o.brush.borrow().clone() else { return };
    if !(w > 0.0 && h > 0.0) {
        return;
    }
    match brush.kind {
        Kind::ColorBrush | Kind::GradientBrush => {
            if let (Some(rect), Some(ink)) = (Rect::from_xywh(0.0, 0.0, w, h), ink(&brush, opacity, (w, h))) {
                to.fill_rect(rect, &ink, t, mask);
            }
        }
        Kind::SurfaceBrush => {
            let Some(picture) = brush.surface.borrow().clone() else { return };
            put(to, &picture, (w, h), whole(&picture), 0.0, brush.stretch.get(), t, opacity, mask);
        }
        Kind::EffectBrush => {
            let Some(source) = brush.source.borrow().clone() else { return };
            let Some(picture) = source.surface.borrow().clone() else { return };
            let stretch = source.stretch.get();
            let (pw, ph) = whole(&picture);
            // The amount is in pixels on screen, whatever size the picture is.
            let zoom = match stretch {
                CompositionStretch::Uniform => (w / pw).min(h / ph),
                _ => (w / pw).max(h / ph),
            };
            let amount = brush.one(BLUR).max(0.0) / if (zoom - 1.0).abs() < 0.05 { 1.0 } else { zoom };
            let vivid = brush.one(COLOUR).clamp(0.0, 2.0);
            let (still, plain) = (amount < 0.25, (vivid - 1.0).abs() < 0.005);
            if still && plain {
                return put(to, &picture, (w, h), (pw, ph), 0.0, stretch, t, opacity, mask);
            }
            // Amounts that lead to the same radius give the same picture.
            let radius = if still { 0 } else { box_radius(amount) };
            let key = (Rc::as_ptr(&picture) as usize, radius as u32, vivid.to_bits());
            let known = brush.blurred.borrow().as_ref().filter(|b| b.0 == key).map(|b| b.1.clone());
            let done = match known {
                Some(done) => done,
                None => {
                    let made = match (still, brush.hard.get()) {
                        (true, _) => Some((*picture).clone()),
                        (_, true) => blur_solid(&picture, amount),
                        _ => blur(&picture, amount),
                    };
                    let Some(mut made) = made else { return };
                    if !plain {
                        saturate(&mut made, vivid);
                    }
                    let made = Rc::new(made);
                    *brush.blurred.borrow_mut() = Some((key, made.clone()));
                    made
                }
            };
            let part = if halved(radius) { 2.0 } else { 1.0 };
            let grown = if still || brush.hard.get() { 0.0 } else { margin(radius) as f32 };
            put(to, &done, (w, h), (pw / part, ph / part), grown, stretch, t, opacity, mask);
        }
        _ => {}
    }
}

fn whole(picture: &Pixmap) -> (f32, f32) {
    (picture.width() as f32, picture.height() as f32)
}

/// Puts a picture of `pw` x `ph` into the box `w` x `h`. `grown` is the margin
/// blurring added around it, which reaches outside the box.
#[allow(clippy::too_many_arguments)]
fn put(
    to: &mut Pixmap, picture: &Pixmap, (w, h): (f32, f32), (pw, ph): (f32, f32), grown: f32, stretch: CompositionStretch,
    t: Transform, opacity: f32, mask: Option<&Mask>,
) {
    let (mut sx, mut sy) = (w / pw, h / ph);
    match stretch {
        CompositionStretch::Fill => {}
        CompositionStretch::Uniform => (sx, sy) = (sx.min(sy), sx.min(sy)),
        CompositionStretch::UniformToFill => (sx, sy) = (sx.max(sy), sx.max(sy)),
    }
    // Surfaces are rounded up to whole pixels; do not shrink them for that.
    if (sx - 1.0).abs() * pw < 1.5 && (sy - 1.0).abs() * ph < 1.5 {
        (sx, sy) = (1.0, 1.0);
    }
    let mut t = t.pre_translate((w - pw * sx) / 2.0, (h - ph * sy) / 2.0).pre_scale(sx, sy).pre_translate(-grown, -grown);
    // Text stays crisp when it sits on whole pixels.
    if t.sx == 1.0 && t.sy == 1.0 && t.kx == 0.0 && t.ky == 0.0 {
        (t.tx, t.ty) = (t.tx.round(), t.ty.round());
    }
    let paint = PixmapPaint { opacity, blend_mode: BlendMode::SourceOver, quality: FilterQuality::Bilinear };
    // Cropped pictures must not spill out of their box.
    let cropped = stretch == CompositionStretch::UniformToFill && (pw * sx > w + 0.5 || ph * sy > h + 0.5);
    let own;
    let mask = if cropped && mask.is_none() {
        own = rounded(0.0, 0.0, pw, ph, 0.0, 0.0).and_then(|p| narrowed(None, &p, t, (to.width(), to.height())));
        own.as_deref().map(|c| &c.mask)
    } else {
        mask
    };
    to.draw_pixmap(0, 0, picture.as_ref(), &paint, t, mask);
}

/// Radius of each box blur for a Gaussian of `sigma`.
fn box_radius(sigma: f32) -> usize {
    ((sigma * 3.0 * std::f32::consts::TAU.sqrt() / 4.0 + 0.5) / 2.0).floor().max(1.0) as usize
}

/// Strong blurs are made at half the size, for a quarter of the work. No
/// detail is left by then that would show it.
fn halved(radius: usize) -> bool {
    radius >= 4
}

/// Room around a blurred picture, in its own pixels.
fn margin(radius: usize) -> usize {
    if halved(radius) { radius.div_ceil(2) * 3 } else { radius * 3 }
}

/// Half the size, each pixel the mean of four.
fn half(from: &Pixmap) -> Option<Pixmap> {
    let (w, h) = (from.width() as usize, from.height() as usize);
    let mut out = Pixmap::new(w.div_ceil(2) as u32, h.div_ceil(2) as u32)?;
    let row = out.width() as usize * 4;
    let data: &[[u8; 4]] = from.data().as_chunks().0;
    for (y, line) in out.data_mut().chunks_exact_mut(row).enumerate() {
        let upper = &data[y * 2 * w..][..w];
        // Past an odd edge counts as empty.
        let lower = data.get((y * 2 + 1) * w..(y * 2 + 2) * w);
        for (x, p) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let at = |line: Option<&[[u8; 4]]>, x: usize| line.and_then(|l| l.get(x)).copied().unwrap_or_default();
            let four = [at(Some(upper), x * 2), at(Some(upper), x * 2 + 1), at(lower, x * 2), at(lower, x * 2 + 1)];
            *p = std::array::from_fn(|c| ((four.iter().map(|q| q[c] as u32).sum::<u32>() + 2) / 4) as u8);
        }
    }
    Some(out)
}

/// Three box blurs, which come close to a Gaussian. The result is larger by
/// a margin, so that soft edges are not cut off.
fn blur(from: &Pixmap, sigma: f32) -> Option<Pixmap> {
    let radius = box_radius(sigma);
    let margin = margin(radius);
    let small;
    let (from, radius) = if halved(radius) {
        small = half(from)?;
        (&small, radius.div_ceil(2))
    } else {
        (from, radius)
    };
    let (w, h) = (from.width() as usize + margin * 2, from.height() as usize + margin * 2);
    let mut out = Pixmap::new(w as u32, h as u32)?;
    out.draw_pixmap(margin as i32, margin as i32, from.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    let mut across = vec![0u8; w * h * 4];
    for _ in 0..3 {
        blur_rows(out.data(), &mut across, w, radius);
        blur_columns(&across, out.data_mut(), w, radius);
    }
    Some(out)
}

/// The same, as if the colours at the edges went on forever. No margin.
fn blur_solid(from: &Pixmap, sigma: f32) -> Option<Pixmap> {
    let radius = box_radius(sigma);
    let part = if halved(radius) { 2 } else { 1 };
    let pad = margin(radius) * part;
    let (w, h) = (from.width() as usize, from.height() as usize);
    let mut wide = Pixmap::new((w + pad * 2) as u32, (h + pad * 2) as u32)?;
    let row = wide.width() as usize;
    let source: &[[u8; 4]] = from.data().as_chunks().0;
    for (i, p) in wide.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let near = |v: usize, most: usize| v.saturating_sub(pad).min(most - 1);
        *p = source[near(i / row, h) * w + near(i % row, w)];
    }
    let all = blur(&wide, sigma)?;
    let off = (margin(radius) + pad / part) as i32;
    let mut out = Pixmap::new(w.div_ceil(part) as u32, h.div_ceil(part) as u32)?;
    out.draw_pixmap(-off, -off, all.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    Some(out)
}

/// Makes colours stronger or weaker. 1 leaves them alone.
fn saturate(picture: &mut Pixmap, amount: f32) {
    for p in picture.data_mut().as_chunks_mut::<4>().0 {
        let [r, g, b] = [p[0], p[1], p[2]].map(f32::from);
        let grey = r * 0.213 + g * 0.715 + b * 0.072;
        let alpha = f32::from(p[3]);
        for (out, v) in p.iter_mut().zip([r, g, b]) {
            *out = (grey + (v - grey) * amount).clamp(0.0, alpha).round() as u8;
        }
    }
}

/// Averages each pixel with `radius` neighbours on both sides in its row.
/// Past the edges counts as empty.
fn blur_rows(from: &[u8], to: &mut [u8], width: usize, radius: usize) {
    let part = share(radius);
    for (from, to) in from.chunks_exact(width * 4).zip(to.chunks_exact_mut(width * 4)) {
        let from: &[[u8; 4]] = from.as_chunks().0;
        let mut sum = [0u32; 4];
        for p in &from[..(radius + 1).min(width)] {
            sum = std::array::from_fn(|c| sum[c] + p[c] as u32);
        }
        for (i, out) in to.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *out = std::array::from_fn(|c| ((sum[c] * part + HALF) >> 24) as u8);
            if let Some(p) = from.get(i + radius + 1) {
                sum = std::array::from_fn(|c| sum[c] + p[c] as u32);
            }
            if i >= radius {
                let p = from[i - radius];
                sum = std::array::from_fn(|c| sum[c] - p[c] as u32);
            }
        }
    }
}

/// The same down the columns, a whole row at a time, which memory likes.
fn blur_columns(from: &[u8], to: &mut [u8], width: usize, radius: usize) {
    let (part, row) = (share(radius), width * 4);
    let height = from.len() / row;
    let line = |y: usize| &from[y * row..][..row];
    let mut sums = vec![0u32; row];
    for y in 0..(radius + 1).min(height) {
        sums.iter_mut().zip(line(y)).for_each(|(s, p)| *s += *p as u32);
    }
    for (y, to) in to.chunks_exact_mut(row).enumerate() {
        to.iter_mut().zip(&sums).for_each(|(out, s)| *out = ((s * part + HALF) >> 24) as u8);
        if y + radius + 1 < height {
            sums.iter_mut().zip(line(y + radius + 1)).for_each(|(s, p)| *s += *p as u32);
        }
        if y >= radius {
            sums.iter_mut().zip(line(y - radius)).for_each(|(s, p)| *s -= *p as u32);
        }
    }
}

/// One share of a window of `radius`, in 24-bit fractions, to divide by
/// multiplying.
fn share(radius: usize) -> u32 {
    let size = radius as u32 * 2 + 1;
    ((1 << 24) + size / 2) / size
}

const HALF: u32 = 1 << 23;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_spreads_evenly_and_keeps_solid_parts_solid() {
        let mut solid = Pixmap::new(82, 82).unwrap();
        solid.fill(Color::WHITE);
        for (sigma, inner) in [(2.0, 82), (8.0, 41)] {
            check(&blur(&solid, sigma).unwrap(), inner);
        }
    }

    #[test]
    fn solid_edges_stay_solid_and_grey_has_no_colour() {
        let mut p = Pixmap::new(61, 40).unwrap();
        p.fill(Color::from_rgba8(200, 40, 40, 255));
        for sigma in [2.0, 9.0] {
            let mut soft = blur_solid(&p, sigma).unwrap();
            let (w, h) = (soft.width(), soft.height());
            for (x, y) in [(0, 0), (w / 2, 0), (0, h - 1), (w / 2, h / 2)] {
                assert!(soft.pixel(x, y).unwrap().alpha() >= 254, "{sigma} {x} {y}");
            }
            saturate(&mut soft, 0.0);
            let c = soft.pixel(w / 2, h / 2).unwrap();
            assert!(c.red() == c.green() && c.green() == c.blue());
        }
    }

    #[test]
    fn a_box_takes_its_size_from_its_parent() {
        use crate::{Foundation::Numerics::Vector2, UI::Color};
        let c = crate::scene::Compositor::new().unwrap();
        let (root, all) = (c.CreateContainerVisual().unwrap(), c.CreateSpriteVisual().unwrap());
        root.SetSize(Vector2 { x: 20.0, y: 10.0 }).unwrap();
        all.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 }).unwrap();
        let fade = c.CreateLinearGradientBrush().unwrap();
        fade.SetEndPoint(Vector2 { x: 0.0, y: 1.0 }).unwrap();
        for (at, a) in [(0.0, 255), (1.0, 0)] {
            let stop = c.CreateColorGradientStopWithOffsetAndColor(at, Color { A: a, R: 255, G: 255, B: 255 }).unwrap();
            fade.ColorStops().unwrap().Append(&stop).unwrap();
        }
        all.SetBrush(&fade).unwrap();
        all.SetClip(&c.CreateInsetClipWithInsets(5.0, 0.0, 0.0, 0.0).unwrap()).unwrap();
        root.Children().unwrap().InsertAtTop(&all).unwrap();
        let mut to = Pixmap::new(30, 20).unwrap();
        c.render(&root, &mut to);
        let at = |x, y| to.pixel(x, y).unwrap().alpha();
        assert!(at(10, 0) > 230 && at(10, 9) < 25 && at(10, 12) == 0);
        assert_eq!((at(2, 0), at(25, 0)), (0, 0));
    }

    #[test]
    fn a_turned_clip_takes_the_corners_off() {
        use crate::{Foundation::Numerics::Vector2, UI::Color};
        let c = crate::scene::Compositor::new().unwrap();
        let all = c.CreateSpriteVisual().unwrap();
        all.SetSize(Vector2 { x: 60.0, y: 40.0 }).unwrap();
        let white = Color { A: 255, R: 255, G: 255, B: 255 };
        all.SetBrush(&c.CreateColorBrushWithColor(white).unwrap()).unwrap();
        // Two corners cut by 10, and two left alone, as on the island.
        let (cut, whole) = ((100.0 - 20.0) * std::f32::consts::FRAC_1_SQRT_2, 100.0);
        let turned = c.CreateRoundedRectangleGeometry().unwrap();
        turned.SetSize(Vector2 { x: cut, y: whole }).unwrap();
        let tie = |on: &crate::scene::CompositionObject, how: &str| {
            on.StartAnimation(&"Offset".into(), &c.CreateExpressionAnimationWithExpression(&how.into()).unwrap()).unwrap();
        };
        tie(&turned, "Vector2(-this.Target.Size.X / 2, -this.Target.Size.Y / 2)");
        let clip = c.CreateGeometricClipWithGeometry(&turned).unwrap();
        clip.SetRotationAngleInDegrees(45.0).unwrap();
        tie(&clip, "Vector2(30, 20)");
        all.SetClip(&clip).unwrap();
        let mut to = Pixmap::new(60, 40).unwrap();
        c.render(&all, &mut to);
        let at = |x, y| to.pixel(x, y).unwrap().alpha();
        assert_eq!((at(0, 0), at(3, 3), at(59, 39), at(56, 36)), (0, 0, 0, 0));
        assert_eq!((at(6, 6), at(53, 33), at(59, 0), at(0, 39), at(30, 20)), (255, 255, 255, 255, 255));
    }

    fn check(soft: &Pixmap, inner: u32) {
        let (w, h) = (soft.width(), soft.height());
        let at = |x, y| soft.pixel(x, y).unwrap().alpha();
        // Solid in the middle, fading to nothing at the grown edge.
        assert_eq!(at(w / 2, h / 2), 255);
        assert!(at(0, h / 2) < 3);
        assert!((1..255).contains(&at((w - inner) / 2, h / 2)));
        for x in 0..w {
            assert_eq!(at(x, h / 2), at(w - 1 - x, h / 2), "{x}");
            assert!(at(x, h / 2).abs_diff(at(h / 2, x)) <= 1, "{x}");
        }
    }
}
