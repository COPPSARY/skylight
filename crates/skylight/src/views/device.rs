//! A Bluetooth device that comes or goes: the device itself, which moves, and
//! how full its batteries are. The picture is drawn again only while something
//! turns, by a thread that ends with it. Everything else moves by itself in the
//! compositor.

use super::parts::{color, tinted};
use super::status::{soft, Rgb, GREEN, RED};
use super::touch::pop;
use super::left;
use crate::i18n::tr;
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::sources::bluetooth::{Battery, Device, Kind, Level};
use crate::sources::{post, Event};
use crate::ui::{ms, Layer, Ui};
use skylight_model::{Film, Picture, Thing, Tone};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::Vector2;
use windows::UI::Composition::*;

pub const TALL: f32 = 104.0;
/// Earbuds have three levels, which need more room.
const WIDE: (f32, f32) = (392.0, 360.0);
/// The picture of the device, at the left.
const SIGHT: (f32, f32) = (140.0, 100.0);
const SIGHT_X: f32 = 8.0;
const TEXT_X: f32 = 158.0;
const PAD: f32 = 20.0;
/// The rings of three levels, and the one of a single level.
const SMALL: f32 = 28.0;
const LARGE: f32 = 46.0;
/// Pictures each second while something turns.
const RATE: f32 = 40.0;
/// When the rings begin to fill, and how long that takes, in seconds.
const FILL: (f32, f32) = (1.7, 0.75);
const STAYS: Duration = Duration::from_millis(5200);
const READ: Duration = Duration::from_millis(3600);
const LEAVES: Duration = Duration::from_millis(2600);

/// One picture of the movement of a card, or only that time has passed.
pub struct Frame {
    card: usize,
    picture: Option<Picture>,
}

/// Which battery a ring is about.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Left,
    Right,
    Case,
    Whole,
}

struct Gauge {
    part: Part,
    level: Level,
    ring: ShapeVisual,
    circle: CompositionEllipseGeometry,
    words: Layer,
    side: f32,
}

pub struct Card {
    device: Device,
    /// Only to show what it looks like.
    example: bool,
    root: ContainerVisual,
    sight: SpriteVisual,
    brush: CompositionSurfaceBrush,
    words: Layer,
    gauges: Vec<Gauge>,
    /// The thread that draws ends when this is gone.
    alive: Option<Arc<()>>,
    began: Instant,
    /// Since when the rings fill up.
    filling: Option<Instant>,
    floats: bool,
}

impl Card {
    pub fn new(ui: &Ui, on: &ContainerVisual, device: Device, example: bool) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2((WIDE.0, TALL)))?;
        root.SetOpacity(0.0)?;
        let (sight, brush) = (ui.c.CreateSpriteVisual()?, ui.c.CreateSurfaceBrush()?);
        sight.SetSize(ui.v2(SIGHT))?;
        sight.SetOffset(ui.v3((SIGHT_X, (TALL - SIGHT.1) / 2.0)))?;
        sight.SetBrush(&brush)?;
        root.Children()?.InsertAtTop(&sight)?;
        on.Children()?.InsertAtTop(&root)?;
        let words = ui.layer((WIDE.0 - TEXT_X - PAD, 44.0), |_| Ok(()))?;
        root.Children()?.InsertAtTop(&words.visual)?;
        let card = Self {
            device, example, root, sight, brush, words,
            gauges: vec![], alive: None, began: Instant::now(), filling: None, floats: false,
        };
        card.root.SetOffset(ui.v3((left(card.wide()), 0.0)))?;
        card.write(ui)?;
        Ok(card)
    }

    pub fn wide(&self) -> f32 {
        if self.device.kind == Kind::Earbuds { WIDE.0 } else { WIDE.1 }
    }

    pub fn stays(&self) -> Duration {
        // Levels that come late need a moment to be read.
        if self.device.on { STAYS.saturating_sub(self.began.elapsed()).max(READ) } else { LEAVES }
    }

    pub fn remove(&self, from: &ContainerVisual) -> Result<()> {
        from.Children()?.Remove(&self.root)
    }

    fn parts(&self) -> Vec<(Part, Level)> {
        let b: Battery = self.device.battery;
        let sides = [(Part::Left, b.left), (Part::Right, b.right), (Part::Case, b.case)];
        let sides: Vec<_> = sides.into_iter().filter_map(|(p, l)| Some((p, l?))).collect();
        match b.whole {
            Some(level) if sides.is_empty() => vec![(Part::Whole, level)],
            _ => sides,
        }
    }

    /// Room for the words, and how far up they are.
    fn place(&self) -> (f32, f32) {
        let single = self.gauges.iter().any(|g| g.part == Part::Whole);
        let room = self.wide() - TEXT_X - PAD - if single { LARGE + 8.0 } else { 0.0 };
        (room, if self.gauges.is_empty() || single { (TALL - 44.0) / 2.0 } else { 8.0 })
    }

    pub fn write(&self, ui: &Ui) -> Result<()> {
        let (room, up) = self.place();
        self.words.redraw(ui, |c| {
            c.text.draw(c.dc, &self.device.name, style(16.0, 640.0, Align::Left), (0.0, 0.0, room, 23.0), &c.white(1.0)?)?;
            let note = match self.device.on {
                _ if self.example => tr("Example"),
                true => tr("Connected"),
                false => tr("Disconnected"),
            };
            c.text.draw(c.dc, note, style(13.5, 520.0, Align::Left), (0.0, 22.0, room, 20.0), &c.white(0.55)?)
        })?;
        let to = ui.v3((TEXT_X, up));
        if self.gauges.is_empty() { self.words.visual.SetOffset(to) } else { ui.spring_v3(&self.words.visual, "Offset", to) }
    }

    /// Opens the card, and lets the device come or go.
    pub fn play(&mut self, ui: &Ui) -> Result<()> {
        self.began = Instant::now();
        ui.ease(&self.root, "Opacity", 1.0, 160)?;
        self.words.show(ui, true)?;
        let alive = Arc::new(());
        let (card, look) = (Arc::as_ptr(&alive) as usize, self.device.look());
        let size = ((SIGHT.0 * ui.scale).round() as u32, (SIGHT.1 * ui.scale).round() as u32);
        let (back, still, weak) = (!self.device.on, !ui.motion, Arc::downgrade(&alive));
        std::thread::spawn(move || film(card, &weak, look, size, back, still));
        self.alive = Some(alive);
        if still && self.device.battery.any() {
            self.fill(ui)?;
        }
        Ok(())
    }

    pub fn close(&mut self, ui: &Ui) -> Result<()> {
        self.alive = None;
        if std::mem::take(&mut self.floats) {
            self.sight.StopAnimation(&"Offset.Y".into())?;
        }
        ui.ease(&self.root, "Opacity", 0.0, 140)
    }

    /// The levels came after the card was opened.
    pub fn levels(&mut self, ui: &Ui, battery: Battery) -> Result<()> {
        self.device.battery = battery;
        if self.alive.is_none() || ui.motion && self.began.elapsed().as_secs_f32() < FILL.0 {
            return Ok(());
        }
        self.fill(ui)?;
        if let Some(alive) = self.alive.as_ref().filter(|_| ui.motion) {
            // The numbers need the time.
            let (card, weak) = (Arc::as_ptr(alive) as usize, Arc::downgrade(alive));
            std::thread::spawn(move || count(card, &weak, FILL.1 + 0.1));
        }
        Ok(())
    }

    pub fn frame(&mut self, ui: &Ui, frame: Frame) -> Result<()> {
        if self.alive.as_ref().is_none_or(|a| Arc::as_ptr(a) as usize != frame.card) {
            return Ok(());
        }
        if let Some(p) = &frame.picture {
            self.brush.SetSurface(&ui.gpu.picture(&p.pixels, p.size)?)?;
        } else if self.device.on && !self.floats && ui.motion && cfg!(windows) {
            // Costs nothing here, as the system moves it.
            self.floats = true;
            self.float(ui)?;
        }
        if self.device.on && self.filling.is_none() && self.device.battery.any() && self.began.elapsed().as_secs_f32() >= FILL.0 {
            self.fill(ui)?;
        }
        match self.filling {
            Some(since) if since.elapsed().as_secs_f32() < FILL.1 + 0.15 => self.gauges.iter().try_for_each(|g| g.write(ui, self.part_filled())),
            _ => Ok(()),
        }
    }

    fn float(&self, ui: &Ui) -> Result<()> {
        let a = ui.c.CreateScalarKeyFrameAnimation()?;
        let home = (TALL - SIGHT.1) / 2.0;
        let ease = ui.c.CreateCubicBezierEasingFunction(Vector2 { x: 0.45, y: 0.0 }, Vector2 { x: 0.55, y: 1.0 })?;
        for (at, y) in [(0.0, 0.0), (0.25, -1.8), (0.75, 1.8), (1.0, 0.0)] {
            a.InsertKeyFrameWithEasingFunction(at, (home + y) * ui.scale, &ease)?;
        }
        a.SetDuration(ms(3200))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        self.sight.StartAnimation(&"Offset.Y".into(), &a)
    }

    fn part_filled(&self) -> f32 {
        let t = self.filling.map_or(1.0, |s| (s.elapsed().as_secs_f32() / FILL.1).min(1.0));
        1.0 - (1.0 - t).powi(3)
    }

    /// Shows the rings and lets them fill up.
    fn fill(&mut self, ui: &Ui) -> Result<()> {
        let parts = self.parts();
        for old in self.gauges.drain(..) {
            self.root.Children()?.Remove(&old.ring)?;
            self.root.Children()?.Remove(&old.words.visual)?;
        }
        let single = parts.len() == 1 && parts[0].0 == Part::Whole;
        let step = (self.wide() - TEXT_X - PAD) / 3.0;
        for (i, (part, level)) in parts.into_iter().enumerate() {
            let at = if single {
                (self.wide() - PAD - LARGE, (TALL - LARGE) / 2.0)
            } else {
                (TEXT_X + i as f32 * step, 60.0)
            };
            let gauge = Gauge::new(ui, &self.root, part, level, at, if single { LARGE } else { SMALL }, step)?;
            gauge.play(ui, i as u64 * 90)?;
            self.gauges.push(gauge);
        }
        self.filling = Some(Instant::now());
        self.gauges.iter().try_for_each(|g| g.write(ui, if ui.motion { 0.0 } else { 1.0 }))?;
        self.write(ui)
    }
}

impl Gauge {
    fn new(ui: &Ui, on: &ContainerVisual, part: Part, level: Level, at: (f32, f32), side: f32, step: f32) -> Result<Self> {
        let (ring, circle, pen) = ring(ui, side, if side == LARGE { 3.6 } else { 2.8 })?;
        pen.SetColor(color(tint(level), 1.0))?;
        ring.SetOffset(ui.v3(at))?;
        ring.SetOpacity(1.0)?;
        let words = ui.layer((if side == LARGE { side } else { step }, side), |_| Ok(()))?;
        words.visual.SetOffset(ui.v3(at))?;
        on.Children()?.InsertAtTop(&words.visual)?;
        on.Children()?.InsertAtTop(&ring)?;
        Ok(Self { part, level, ring, circle, words, side })
    }

    fn play(&self, ui: &Ui, wait: u64) -> Result<()> {
        self.words.show(ui, true)?;
        let to = (self.level.percent as f32 / 100.0).max(0.02);
        if !ui.motion {
            return self.circle.SetTrimEnd(to);
        }
        let a = ui.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, 0.0)?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, &soft(ui)?)?;
        a.SetDuration(ms((FILL.1 * 1000.0) as u64 + 150))?;
        a.SetDelayTime(ms(wait))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
        self.circle.StartAnimation(&"TrimEnd".into(), &a)?;
        pop(ui, &self.ring.cast()?, 0.8)
    }

    /// The numbers count up with the ring.
    fn write(&self, ui: &Ui, part: f32) -> Result<()> {
        let (side, middle) = (self.side, self.side / 2.0);
        let text = format!("{}%", (self.level.percent as f32 * part).round());
        self.words.redraw(ui, |c| {
            let line = if side == LARGE { 3.6 } else { 2.8 };
            let edge = line / 2.0;
            c.frame((edge, edge, side - line, side - line), middle - edge, line, &c.white(0.16)?);
            let ink = if self.level.percent <= 20 && !self.level.charging { c.color(RED, 1.0)? } else { c.white(1.0)? };
            match self.part {
                Part::Whole => c.text.draw(c.dc, &text, style(12.5, 660.0, Align::Center), (0.0, middle - 10.0, side, 20.0), &ink)?,
                Part::Left | Part::Right => {
                    let letter = if self.part == Part::Left { tr("L") } else { tr("R") };
                    c.text.draw(c.dc, letter, style(12.0, 660.0, Align::Center), (0.0, middle - 9.0, side, 18.0), &c.white(0.85)?)?;
                }
                // A small case with its lid.
                Part::Case => {
                    let white = c.white(0.85)?;
                    c.frame((middle - 5.5, middle - 4.5, 11.0, 9.0), 3.0, 1.3, &white);
                    c.line((middle - 5.0, middle - 1.2), (middle + 5.0, middle - 1.2), 1.1, &white)?;
                }
            }
            if self.part != Part::Whole {
                let area = (side + 5.0, middle - 10.0, self.words_wide() - side - 5.0, 20.0);
                c.text.draw(c.dc, &text, style(13.0, 620.0, Align::Left), area, &ink)?;
            }
            if self.level.charging {
                let at = if side == LARGE { (middle, side - 10.0) } else { (side - 4.5, side - 4.5) };
                if side != LARGE {
                    c.disc(at, 6.0, &c.color((0.0, 0.0, 0.0), 1.0)?);
                }
                tinted(c, &icons::BOLT, at, 11.0, GREEN, 1.0)?;
            }
            Ok(())
        })
    }

    fn words_wide(&self) -> f32 {
        (WIDE.0 - TEXT_X - PAD) / 3.0
    }
}

fn tint(level: Level) -> Rgb {
    if level.percent <= 20 && !level.charging { RED } else { GREEN }
}

/// A ring that starts at the top, hidden at first.
pub fn ring(ui: &Ui, side: f32, line: f32) -> Result<(ShapeVisual, CompositionEllipseGeometry, CompositionColorBrush)> {
    let ring = ui.c.CreateShapeVisual()?;
    ring.SetSize(ui.v2((side, side)))?;
    ring.SetCenterPoint(ui.v3((side / 2.0, side / 2.0)))?;
    ring.SetRotationAngleInDegrees(-90.0)?;
    ring.SetOpacity(0.0)?;
    let circle = ui.c.CreateEllipseGeometry()?;
    circle.SetCenter(ui.v2((side / 2.0, side / 2.0)))?;
    circle.SetRadius(ui.v2(((side - line) / 2.0, (side - line) / 2.0)))?;
    let pen = ui.c.CreateColorBrush()?;
    let shape = ui.c.CreateSpriteShapeWithGeometry(&circle)?;
    shape.SetStrokeBrush(&pen)?;
    shape.SetStrokeThickness(line * ui.scale)?;
    shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
    shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
    ring.Shapes()?.Append(&shape)?;
    Ok((ring, circle, pen))
}

/// Draws the movement in time with the clock, and leaves out what is too late.
fn film(card: usize, alive: &Weak<()>, (thing, tone): (Thing, Tone), size: (u32, u32), back: bool, still: bool) {
    let long = {
        let model = thing.model(tone);
        let mut film = Film::new(size);
        // Going is coming, backwards and a little faster.
        let (long, speed) = if back { (model.long / 1.45, 1.45) } else { (model.long, 1.0) };
        let start = Instant::now();
        loop {
            let t = if still { long } else { start.elapsed().as_secs_f32().min(long) };
            model.draw(&mut film, if back && !still { model.long - t * speed } else { t });
            if alive.upgrade().is_none() {
                return;
            }
            post(Event::Frame(Frame { card, picture: Some(film.picture()) }));
            if t >= long {
                break long;
            }
            let next = ((t * RATE).floor() + 1.0) / RATE;
            std::thread::sleep(Duration::from_secs_f32((next - start.elapsed().as_secs_f32()).max(0.001)));
        }
    };
    if !still && !back {
        count(card, alive, FILL.0 + FILL.1 + 0.2 - long);
    }
}

/// Lets the card know that time passes.
fn count(card: usize, alive: &Weak<()>, long: f32) {
    let start = Instant::now();
    while start.elapsed().as_secs_f32() < long && alive.upgrade().is_some() {
        post(Event::Frame(Frame { card, picture: None }));
        std::thread::sleep(Duration::from_millis(40));
    }
}
