//! Files, links and texts put down for a moment. Dropped here, they can be
//! dragged out again one by one or together, copied, pinned or taken off.

use super::closer::{self, Closer};
use super::keys::{self, Key, Keys};
use super::parts::{color, icon, tinted, title, title_style};
use super::peek::{self, Peek, Spot};
use super::phone::{self, Panel, Press};
use super::roll::Roll;
use super::touch::Bead;
use super::{key, left, Activity, Column, Form, Pointer, Target, EXPANDED_WIDTH as W, PILL};
use crate::i18n::{fill, tr};
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::favicon;
use crate::sources::peek::Peeked;
use crate::sources::phone::Stage;
use crate::sources::shelf::{Item, List, Thing, Thumb};
use crate::ui::{ms, Canvas, Kept, Layer, Ui};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::*;

pub const PAD: f32 = 20.0;
pub const HEAD: f32 = 44.0;
const COLS: usize = 5;
/// Height of a tile, and rows shown at once. The rest scroll.
const TILE: f32 = 92.0;
const ROWS: usize = 3;
const VIEW: f32 = TILE * ROWS as f32;
/// A notch of the wheel moves it by one row.
const SPEED: f32 = TILE / 48.0;
const THUMB: f32 = 48.0;
/// Least height while something is on its way, and the room around the place for it.
const WIDE_OPEN: f32 = 168.0;
const EDGE: f32 = 12.0;
/// Height while it is empty, without and with the button that connects a phone
/// below, and where the words beside the tray start.
const EMPTY: f32 = 80.0;
const EMPTY_TOO: f32 = 126.0;
const WORDS_X: f32 = PAD + THUMB + 14.0;
/// Corners of what is no picture of its own.
const ROUND: f32 = 11.0;
pub const BUTTON: f32 = 36.0;
pub const FOOT: f32 = 16.0;
const COMPACT: f32 = 118.0;
/// The button that clears it all: its top, height, and the room beside its text.
const CLEAR: (f32, f32, f32) = (11.0, 26.0, 13.0);
/// Between that and the button that connects a phone, right of it.
const BESIDE: f32 = 8.0;
/// A tile that was taken off has faded after this.
const FADED: Duration = Duration::from_millis(400);
/// How long something takes to fly up from where it was let go, fall into its
/// place and bounce, and when it lands. Of several, each waits a little longer.
const TOSS: u64 = 660;
const DOWN: f32 = 0.64;
pub const LANDS: u64 = (TOSS as f32 * DOWN) as u64;
const NEXT: u64 = 55;
/// How far up it goes, and how far it bounces.
const UP: f32 = 40.0;
const BOUNCE: f32 = 9.0;
/// A press that moves further than this is a drag.
const FAR: f32 = 6.0;
const TWICE: Duration = Duration::from_millis(450);
/// Most and fewest letters of a name below its picture. It is cut until it fits.
const TILE_ROUND: f32 = 14.0;
const LETTERS: std::ops::RangeInclusive<usize> = 8..=20;
/// Of a pin, as on the clipboard card.
pub const BLUE: (f32, f32, f32) = (0.39, 0.7, 1.0);
pub const RED: (f32, f32, f32) = (1.0, 0.27, 0.23);
pub const WHITE: (f32, f32, f32) = (1.0, 1.0, 1.0);
pub type Area = (f32, f32, f32, f32);

/// What the user wants done with some of them.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Copy(Vec<Thing>),
    Drag(Vec<Thing>),
    Open(Thing),
    Phone(Press),
}

/// Whether something is on its way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Haul {
    #[default]
    None,
    /// Dragged somewhere on the screen.
    Near,
    /// Right above the island.
    Above,
}

/// What was pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum On {
    Tile(u64),
    /// The button on it.
    Closer(u64),
    /// The one that is looked at.
    Peek,
}

pub struct Shelf {
    wide: f32,
    list: List,
    chosen: Vec<u64>,
    haul: Haul,
    /// Holds the tiles, each of which moves on its own, and scrolls them.
    roll: Roll,
    /// The button on the tile below the pointer.
    closer: Closer,
    /// The buttons of what is shown in place of the tiles, and the one that
    /// connects a phone, with its width in the heading.
    keys: Keys,
    dialed: f32,
    /// Width of the one that puts back what was taken off, or 0.
    undo: f32,
    /// Where the card starts on the canvas.
    at: f32,
    form: Form,
    card: Layer,
    pill: Layer,
    bubble: Layer,
    bead: Bead,
    held: Option<(On, (f32, f32))>,
    /// The tile below the pointer.
    under: Option<u64>,
    /// What of it is lit, on the canvas.
    plate: Option<(Area, f32)>,
    /// The last one that was clicked, for a second click.
    tapped: Option<(u64, Instant)>,
    want: Option<Want>,
    copied: bool,
    /// The button to clear it all was pressed once, and how wide it is.
    sure: bool,
    clear: f32,
    eraser: Eraser,
    tiles: Vec<Tile>,
    /// Those that were taken off, until they have faded.
    gone: Vec<(Instant, Tile)>,
    /// The place to drop on, which takes the whole card, and how it is once
    /// something is above the island.
    zone: Part,
    lit: Part,
    /// The top, and the words of an empty shelf.
    head: Part,
    intro: Part,
    /// The card only opens now, so all on it is just there.
    still: bool,
    /// Tiles come and go only because it is scrolled.
    rolls: bool,
    /// Something was let go: where on the card, and how many.
    landing: Option<(Option<(f32, f32)>, usize)>,
    /// A closer look at one of them, in place of all.
    peek: Option<Peek>,
    /// What there is to see of a phone, and whether one can be connected.
    phone: Panel,
    phones: bool,
}

/// What a tile shows. It is only drawn again when that changes.
#[derive(Clone, Copy, PartialEq)]
struct Face {
    chosen: bool,
    pinned: bool,
    missing: bool,
}

/// One of the things on the shelf, as it is on the card.
struct Tile {
    id: u64,
    /// Where it is, or on the way to.
    area: Area,
    /// This is what moves to its place, and the layer in it only while it lands.
    root: ContainerVisual,
    layer: Layer,
    face: Option<Face>,
}

/// A piece of the card that comes, goes and moves.
struct Part {
    layer: Layer,
    /// Whether it is there, and where. None before it is laid out.
    state: Option<(bool, (f32, f32))>,
}

impl Part {
    fn new(ui: &Ui, put: &VisualCollection) -> Result<Self> {
        let layer = ui.layer((1.0, 1.0), |_| Ok(()))?;
        put.InsertAtTop(&layer.visual)?;
        Ok(Self { layer, state: None })
    }

    /// Whether it is there now. `zoom` is its size when it is there, and once it
    /// is gone, and `time` how long it takes to come and to go.
    fn set(&mut self, ui: &Ui, on: bool, at: (f32, f32), zoom: (f32, f32), time: (u64, u64), still: bool) -> Result<()> {
        let was = self.state.replace((on, at));
        if was.is_none_or(|w| w.1 != at) {
            // It is only seen to move while it is there.
            let moves = !still && was.is_some_and(|w| w.0);
            if moves { ui.spring_v3(&self.layer.visual, "Offset", ui.v3(at))? } else { ui.put(&self.layer.visual, ui.v3(at))? }
        }
        if still || was.is_none_or(|w| w.0 != on) {
            let (seen, blur, zoom, time) = if on { (1.0, 0.0, zoom.0, time.0) } else { (0.0, 8.0, zoom.1, time.1) };
            self.layer.look(ui, seen, blur, zoom, if still { 1 } else { time })?;
        }
        Ok(())
    }
}

/// How words come and go.
const WORDS: ((f32, f32), (u64, u64)) = ((1.0, 0.96), (240, 120));

/// The button that clears it all. Asked once, it grows into a question.
struct Eraser {
    root: ContainerVisual,
    outline: CompositionRoundedRectangleGeometry,
    /// The pill, and what lies over it and turns it red.
    fills: [ShapeVisual; 2],
    /// What it says before and after the first press, with the width of each.
    says: [(Layer, f32); 2],
    /// What was written on them, to write it again only when that changes.
    written: [String; 2],
    /// Whether it is there, and whether it asks. None before it is laid out.
    state: Option<(bool, bool)>,
    _ink: Kept,
}

/// Room for the longest question.
const WIDEST: f32 = 240.0;

impl Eraser {
    fn new(ui: &Ui, put: &ContainerVisual) -> Result<Self> {
        let (root, outline) = (ui.c.CreateContainerVisual()?, ui.c.CreateRoundedRectangleGeometry()?);
        let round = CLEAR.1 / 2.0;
        outline.SetCornerRadius(ui.v2((round, round)))?;
        let (ink, kept) = ui.ink_brush(0.1)?;
        let warm = ui.c.CreateColorBrushWithColor(color(RED, 0.26))?;
        let fill = |brush: &CompositionColorBrush| -> Result<ShapeVisual> {
            let (body, shape) = (ui.c.CreateShapeVisual()?, ui.c.CreateSpriteShapeWithGeometry(&outline)?);
            shape.SetFillBrush(brush)?;
            body.SetSize(ui.v2((WIDEST, CLEAR.1)))?;
            body.Shapes()?.Append(&shape)?;
            root.Children()?.InsertAtTop(&body)?;
            Ok(body)
        };
        let fills = [fill(&ink)?, fill(&warm)?];
        fills[1].SetOpacity(0.0)?;
        let label = || ui.layer((1.0, CLEAR.1), |_| Ok(()));
        let says = [(label()?, 0.0), (label()?, 0.0)];
        for (layer, _) in &says {
            root.Children()?.InsertAtTop(&layer.visual)?;
        }
        root.SetOpacity(0.0)?;
        put.Children()?.InsertAtTop(&root)?;
        Ok(Self { root, outline, fills, says, written: Default::default(), state: None, _ink: kept })
    }

    /// Shows it as it should be now, with its right end at `right` of the card.
    /// Gives its width.
    fn set(&mut self, ui: &Ui, right: f32, there: bool, asks: bool) -> Result<f32> {
        let look = style(12.5, 600.0, Align::Center);
        for (i, text) in [tr("Clear all"), tr("Clear everything?")].into_iter().enumerate() {
            if self.written[i] == text {
                continue;
            }
            let wide = (ui.text.width(text, look)? + CLEAR.2 * 2.0).min(WIDEST);
            let (layer, width) = &mut self.says[i];
            *width = wide;
            layer.resize(ui, (wide, CLEAR.1))?;
            layer.redraw(ui, |c| {
                let ink = if i == 1 { c.color((1.0, 0.45, 0.42), 1.0)? } else { c.white(0.75)? };
                c.text.draw(c.dc, text, look, (0.0, 0.0, wide, CLEAR.1), &ink)
            })?;
            self.written[i] = text.into();
            self.state = None;
        }
        let wide = self.says[usize::from(asks)].1;
        self.root.SetOffset(ui.v3((right - WIDEST, CLEAR.0)))?;
        let was = self.state.replace((there, asks));
        if was != Some((there, asks)) {
            let size = ui.v2((wide, CLEAR.1));
            // Its words only move while it is seen, also as it goes.
            let moves = was.is_some_and(|w| w.0);
            if was.is_none() {
                self.outline.SetSize(size)?;
            }
            // Always by a spring, also unseen. Cleared by two quick clicks, one
            // still runs, and Windows ignores a size that is just set then.
            ui.spring_v2(&self.outline, "Size", size)?;
            // Its right end stays where it is.
            for fill in &self.fills {
                ui.spring_v3(fill, "Offset", ui.v3((WIDEST - wide, 0.0)))?;
            }
            for (i, (layer, own)) in self.says.iter().enumerate() {
                // Both keep to the middle of the pill as it grows.
                let to = ui.v3((WIDEST - (wide + own) / 2.0, 0.0));
                if moves { ui.spring_v3(&layer.visual, "Offset", to)? } else { ui.put(&layer.visual, to)? }
                let on = (i == 1) == asks;
                layer.look(ui, if on { 1.0 } else { 0.0 }, if on { 0.0 } else { 6.0 }, if on { 1.0 } else { 0.8 }, if on { 260 } else { 130 })?;
            }
            ui.ease(&self.fills[1], "Opacity", if asks { 1.0 } else { 0.0 }, 220)?;
            ui.ease(&self.root, "Opacity", if there { 1.0 } else { 0.0 }, 160)?;
        }
        Ok(if there { wide } else { 0.0 })
    }
}

fn lines(count: usize) -> usize {
    count.div_ceil(COLS)
}

fn tall(count: usize) -> f32 {
    if count == 0 {
        return EMPTY;
    }
    HEAD + lines(count).min(ROWS) as f32 * TILE + FOOT
}

/// Where the tile at this place of those shown is.
fn tile(at: usize, width: f32) -> Area {
    let w = (width - PAD * 2.0) / COLS as f32;
    (PAD + (at % COLS) as f32 * w, HEAD + (at / COLS) as f32 * TILE, w, TILE)
}

/// What lights up of a tile when it is scrolled this far down, as far as it is in sight.
fn plate((x, y, w, h): Area, down: f32) -> Area {
    let (top, end) = ((y - down + 2.0).max(HEAD), (y - down + h - 2.0).min(HEAD + VIEW));
    (x + 2.0, top, w - 4.0, (end - top).max(0.0))
}

/// How high all tiles are together.
fn long(count: usize) -> f32 {
    lines(count) as f32 * TILE
}

pub fn holds((left, top, w, h): Area, x: f32, y: f32) -> bool {
    (left..left + w).contains(&x) && (top..top + h).contains(&y)
}

/// A long name without its middle. Most of what is left is its end, which says what
/// kind of file it is and tells the photos of a phone apart.
fn short(name: &str, letters: usize) -> String {
    let all: Vec<char> = name.chars().collect();
    if all.len() <= letters {
        return name.into();
    }
    let end = letters - 1 - letters / 3;
    let start: String = all[..letters - end - 1].iter().collect();
    let rest: String = all[all.len() - end..].iter().collect();
    format!("{}\u{2026}{}", start.trim_end(), rest.trim_start())
}

pub fn count(n: usize) -> String {
    if n == 1 { tr("1 item").into() } else { fill(tr("{} items"), &[("", &n)]) }
}

impl Shelf {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape) -> Result<Self> {
        let card = ui.layer((W, tall(0)), |_| Ok(()))?;
        // From the lowest to the highest.
        let on = card.visual.cast::<ContainerVisual>()?.Children()?;
        let (zone, lit) = (Part::new(ui, &on)?, Part::new(ui, &on)?);
        let mut roll = Roll::new(ui, &on)?;
        roll.lay(ui, (0.0, HEAD, W, VIEW), 0.0, 0.0)?;
        let closer = Closer::new(ui, &card.visual.cast()?)?;
        let (head, intro) = (Part::new(ui, &on)?, Part::new(ui, &on)?);
        let me = Self {
            wide: W,
            list: List::default(),
            chosen: vec![],
            haul: Haul::None,
            roll,
            closer,
            keys: Keys::default(),
            dialed: 0.0,
            undo: 0.0,
            at: left(W),
            form: Form::Hidden,
            eraser: Eraser::new(ui, &card.visual.cast()?)?,
            tiles: vec![],
            gone: vec![],
            zone,
            lit,
            head,
            intro,
            still: true,
            rolls: false,
            landing: None,
            card,
            pill: ui.layer((COMPACT, PILL), |_| Ok(()))?,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
            bead: Bead::new(ui, &main.content)?,
            held: None,
            under: None,
            plate: None,
            tapped: None,
            want: None,
            copied: false,
            sure: false,
            clear: 0.0,
            peek: None,
            phone: Panel::default(),
            phones: false,
        };
        me.closer.bead.based(me.at);
        me.card.visual.SetOffset(ui.v3((left(W), 0.0)))?;
        me.pill.visual.SetOffset(ui.v3((left(COMPACT), 0.0)))?;
        for layer in [&me.card, &me.pill] {
            main.content.Children()?.InsertAtTop(&layer.visual)?;
        }
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        Ok(me)
    }

    pub fn items(&self) -> &[Item] {
        self.list.items()
    }

    /// Height of the open card.
    fn high(&self) -> f32 {
        let all = if self.items().is_empty() && (self.phones || self.list.off() > 0) { EMPTY_TOO } else { tall(self.items().len()) };
        match self.haul {
            _ if self.peek.is_some() => peek::TALL,
            Haul::None if self.phone.shown => phone::TALL,
            Haul::None => all,
            // Never smaller than it was, so what is above it stays above it.
            _ => all.max(WIDE_OPEN),
        }
    }

    /// Whether what is on it is seen, and nothing in its place.
    fn plain(&self) -> bool {
        self.haul == Haul::None && self.peek.is_none() && !self.phone.shown
    }

    /// Whether phones can be connected here.
    pub fn offer(&mut self, ui: &Ui, on: bool) -> Result<()> {
        if self.phones == on {
            return Ok(());
        }
        (self.phones, self.phone) = (on, Panel::default());
        self.draw(ui)
    }

    /// News of the phone. True if the user has to see it.
    pub fn phoned(&mut self, ui: &Ui, stage: Stage) -> Result<bool> {
        let knocks = self.phone.set(stage);
        // Opened again, there is what came.
        if self.form != Form::Expanded && self.phone.joined() && self.phone.progress().is_none() && !self.items().is_empty() {
            self.phone.shown = false;
        }
        if knocks {
            self.peek = None;
        }
        self.draw(ui)?;
        Ok(knocks)
    }

    pub fn phone(&self) -> &Panel {
        &self.phone
    }

    /// The button that puts back what was taken off, in the same places.
    fn back(&self) -> Option<Key> {
        if self.list.off() == 0 || !self.plain() {
            return None;
        }
        let area = if self.items().is_empty() {
            let (x, wide) = self.halves(0);
            (x, EMPTY - 6.0, wide, BUTTON)
        } else {
            (self.end() - self.undo, CLEAR.0, self.undo, CLEAR.1)
        };
        Some(Key { icon: Some(&icons::UNDO), ..Key::word(key("undo"), area, tr("Undo")) })
    }

    /// Where a large button of an empty shelf starts, and how wide it is.
    fn halves(&self, at: usize) -> (f32, f32) {
        let all = self.wide - PAD * 2.0;
        let both = self.phones && self.list.off() > 0;
        let wide = if both { (all - BESIDE) / 2.0 } else { all };
        (PAD + if both { (wide + BESIDE) * at as f32 } else { 0.0 }, wide)
    }

    /// The button that connects a phone: in the heading, or large on an empty shelf.
    fn dial(&self) -> Option<Key> {
        if !self.phones || !self.plain() {
            return None;
        }
        let (says, tint) = (self.phone.says(), self.phone.runs().then_some(BLUE));
        let made = if self.items().is_empty() {
            let says = if self.phone.joined() { says } else { tr("Connect a phone").into() };
            let (x, wide) = self.halves(1);
            Key { said: says, ..Key::word(key(Press::Start), (x, EMPTY - 6.0, wide, BUTTON), "") }
        } else {
            Key { said: says, ..Key::word(key(Press::Start), (self.wide - PAD - self.dialed, CLEAR.0, self.dialed, CLEAR.1), "") }
        };
        Some(Key { icon: Some(&icons::PHONE), tint, ..made })
    }

    /// Shows the code, or how it is with the phone that is connected.
    pub fn connect(&mut self, ui: &Ui) -> Result<()> {
        (self.sure, self.peek, self.under) = (false, None, None);
        if self.phone.open() {
            self.want = Some(Want::Phone(Press::Start));
        }
        self.draw(ui)
    }

    fn pressed_phone(&mut self, ui: &Ui, x: f32, y: f32) -> Result<bool> {
        let width = self.wide;
        let Some((press, _)) = self.phone.at(width, x, y) else { return Ok(false) };
        self.want = self.phone.press(press).map(Want::Phone);
        self.draw(ui)?;
        Ok(true)
    }

    /// Looks closer at one of them.
    fn look_at(&mut self, ui: &Ui, id: u64) -> Result<()> {
        let Some(item) = self.list.get(id) else { return Ok(()) };
        crate::sources::peek::open(id, item.what.clone(), peek::room(self.wide, ui.scale));
        self.peek = Some(Peek::new(id));
        (self.under, self.tapped, self.sure) = (None, None, false);
        self.draw(ui)
    }

    /// What there is to see of it was read.
    pub fn peeked(&mut self, ui: &Ui, seen: Peeked) -> Result<()> {
        // It may be another one by now.
        let Some(peek) = self.peek.as_mut().filter(|p| p.id == seen.id) else { return Ok(()) };
        peek.show(ui, self.wide, seen.look, seen.about)?;
        self.draw(ui)?;
        if ui.motion { self.card.pulse(ui) } else { Ok(()) }
    }

    /// A press while one of them is looked at.
    fn pressed_peek(&mut self, ui: &Ui, x: f32, y: f32) -> Result<bool> {
        let (width, many) = (self.wide, self.items().len() > 1);
        let Some(peek) = &mut self.peek else { return Ok(false) };
        let Some(at) = self.list.items().iter().position(|i| i.id == peek.id) else { return Ok(false) };
        let item = &self.list.items()[at];
        let Some((spot, _)) = peek.at(width, many, &item.what, x, y) else { return Ok(false) };
        let (what, there, n) = (item.what.clone(), !item.missing, self.list.items().len());
        match spot {
            Spot::Back => {
                self.peek = None;
                self.draw(ui)?;
                if ui.motion {
                    self.card.pulse(ui)?;
                }
            }
            Spot::Before | Spot::Next => {
                let to = (at + if spot == Spot::Next { 1 } else { n - 1 }) % n;
                self.look_at(ui, self.items()[to].id)?;
            }
            Spot::Pin => {
                let id = item.id;
                self.change(ui, |list| list.pin(id))?;
            }
            Spot::Remove => {
                let id = item.id;
                self.change(ui, |list| list.take_off(|i| i.id == id))?;
                if ui.motion {
                    self.card.pulse(ui)?;
                }
            }
            Spot::Body | Spot::Drag => self.held = Some((On::Peek, (x, y))),
            Spot::Open => self.want = there.then_some(Want::Open(what)),
            Spot::Copy => {
                peek.copied = there;
                self.want = there.then(|| Want::Copy(vec![what]));
                self.draw(ui)?;
            }
        }
        Ok(true)
    }

    /// Changes the list, and shows how it is now.
    pub fn change(&mut self, ui: &Ui, change: impl FnOnce(&mut List)) -> Result<()> {
        change(&mut self.list);
        self.chosen.retain(|id| self.list.get(*id).is_some());
        self.peek.take_if(|p| self.list.get(p.id).is_none());
        (self.sure, self.copied) = (false, false);
        self.draw(ui)
    }

    /// New ones arrived, which are the first now.
    pub fn arrived(&mut self, ui: &Ui) -> Result<()> {
        (self.peek, self.phone.shown) = (None, false);
        self.roll.jump(ui, 0.0)?;
        // What was dropped is seen to land.
        let fell = self.landing.take().is_some();
        self.draw(ui)?;
        if ui.motion && !fell && self.form == Form::Expanded { self.card.pulse(ui) } else { Ok(()) }
    }

    /// So many were let go here on the card. What is added next comes from there.
    pub fn land(&mut self, at: Option<(f32, f32)>, many: usize) {
        (self.haul, self.landing) = (Haul::None, Some((at, many)));
    }

    pub fn picture(&mut self, ui: &Ui, id: u64, thumb: Option<Thumb>) -> Result<()> {
        self.list.change(id, |i| i.thumb = thumb);
        if let Some(tile) = self.tiles.iter_mut().find(|t| t.id == id) {
            tile.face = None;
        }
        self.draw(ui)
    }

    /// Something is dragged somewhere, or no longer.
    pub fn near(&mut self, ui: &Ui, on: bool) -> Result<()> {
        self.set_haul(ui, if on { Haul::Near } else { Haul::None })
    }

    /// It is above the island, or left it.
    pub fn above(&mut self, ui: &Ui, on: bool) -> Result<()> {
        if self.haul == Haul::None && !on {
            return Ok(());
        }
        self.set_haul(ui, if on { Haul::Above } else { Haul::Near })
    }

    fn set_haul(&mut self, ui: &Ui, to: Haul) -> Result<()> {
        if self.haul == to {
            return Ok(());
        }
        self.haul = to;
        // All of them again from the start, to see where it goes.
        self.peek = None;
        self.roll.jump(ui, 0.0)?;
        self.draw(ui)
    }

    /// What was asked for since the last call.
    pub fn take(&mut self) -> Option<Want> {
        self.want.take()
    }

    pub fn unhover(&mut self, ui: &Ui) -> Result<()> {
        // It is not asked any more either.
        if self.under.take().is_some() | std::mem::take(&mut self.sure) { self.draw(ui) } else { Ok(()) }
    }

    /// The chosen ones in their order, without those that are gone.
    fn picked(&self) -> Vec<Thing> {
        let these = |i: &&Item| !i.missing && self.chosen.contains(&i.id);
        self.items().iter().filter(these).map(|i| i.what.clone()).collect()
    }

    /// Where the button that clears it all ends.
    fn end(&self) -> f32 {
        self.wide - PAD - if self.phones { self.dialed + BESIDE } else { 0.0 }
    }

    /// The tile at this place, and where it is.
    fn at(&self, x: f32, y: f32) -> Option<(u64, Area)> {
        // What slid under the heading is not there.
        if !self.plain() || !(HEAD..HEAD + VIEW).contains(&y) {
            return None;
        }
        let down = self.roll.now();
        self.seen().map(|i| (self.items()[i].id, tile(i, self.wide))).map(|(id, a)| (id, (a.0, a.1 - down, a.2, a.3))).find(|(_, area)| holds(*area, x, y))
    }

    /// Places on the list of all that is seen until it rests.
    fn seen(&self) -> std::ops::Range<usize> {
        let (top, end) = self.roll.span();
        let n = self.items().len();
        ((top / TILE).max(0.0) as usize * COLS).min(n)..((end / TILE).ceil() as usize * COLS).min(n)
    }

    /// The button on a tile at this place.
    fn closer(&self, x: f32, y: f32) -> Option<(u64, Area)> {
        let (id, area) = self.at(x, y)?;
        Some((id, closer::area(middle(area)))).filter(|(_, a)| holds(*a, x, y))
    }

    /// Looks closer at the one at this place, if there is one.
    pub fn look_there(&mut self, ui: &Ui, x: f32, y: f32) -> Result<bool> {
        let Some((id, _)) = self.at(x, y).filter(|_| self.form == Form::Expanded) else { return Ok(false) };
        self.held = None;
        self.look_at(ui, id)?;
        Ok(true)
    }

    /// Puts the button on the tile below the pointer, or nowhere.
    fn lay_closer(&mut self, ui: &Ui) -> Result<()> {
        let down = self.roll.goal();
        let on = self.under.filter(|_| self.plain()).and_then(|id| {
            let at = self.items().iter().position(|i| i.id == id)?;
            let (item, (x, y)) = (&self.items()[at], middle(tile(at, self.wide)));
            Some((id, (x, y - down), item.thumb.is_some()))
        });
        self.closer.show(ui, on)?;
        // It stays lit while the pointer is on that, which has a light of its own.
        let area = on.and_then(|(id, ..)| self.items().iter().position(|i| i.id == id)).map(|at| {
            let (x, y, w, h) = plate(tile(at, self.wide), down);
            ((self.at + x, y, w, h), TILE_ROUND)
        });
        let was = std::mem::replace(&mut self.plate, area);
        if area.is_some() || was.is_some() && self.bead.lit() == was { self.bead.hover(ui, area) } else { Ok(()) }
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        let n = self.items().len();
        match self.form {
            Form::Expanded => self.draw_card(ui),
            Form::Compact => self.pill.redraw(ui, |c| {
                let comes = self.phone.progress();
                icon(c, if comes.is_some() || self.phone.joined() { &icons::PHONE } else { &icons::SHELF }, (PILL / 2.0 + 2.0, PILL / 2.0), 19.0, 0.85)?;
                let area = (PILL + 4.0, 0.0, COMPACT - PILL - 18.0, PILL);
                // With nothing on it, it is there for the phone.
                let said = if comes.is_some() || n == 0 { self.phone.says() } else { count(n) };
                c.text.draw(c.dc, &said, style(14.0, 600.0, Align::Right), area, &c.white(0.95)?)
            }),
            _ => self.bubble.redraw(ui, |c| {
                icon(c, &icons::SHELF, (PILL / 2.0 - 1.0, PILL / 2.0 + 1.0), 18.0, 0.85)?;
                // A phone may send the first one just now.
                if n == 0 {
                    return Ok(());
                }
                let at = (PILL - 11.0, 11.5);
                c.disc(at, 6.6, &c.white(1.0)?);
                let area = (at.0 - 8.0, at.1 - 6.6, 16.0, 13.2);
                let said = if n > 9 { "9+".into() } else { n.to_string() };
                c.text.draw(c.dc, &said, style(if n > 9 { 7.5 } else { 9.5 }, 700.0, Align::Center), area, &c.color(crate::theme::inverse(), 1.0)?)
            }),
        }
    }

    fn draw_card(&mut self, ui: &Ui) -> Result<()> {
        let (n, width) = (self.items().len(), self.wide);
        self.dialed = if self.phones { keys::wide(ui, &self.phone.says(), CLEAR.1)? } else { 0.0 };
        let undoes = self.plain() && self.list.off() > 0;
        self.undo = if undoes { keys::wide(ui, tr("Undo"), CLEAR.1)? } else { 0.0 };
        // One of the two is in the same place.
        let clears = self.plain() && !undoes && self.items().iter().any(|i| !i.pinned);
        self.clear = self.eraser.set(ui, self.end(), clears, self.sure)?;
        let named = ui.text.width(tr("Shelf"), title_style())?;
        self.card.resize(ui, (width, self.high()))?;
        self.card.redraw(ui, |c| {
            if let Some((peek, item)) = self.peek.as_ref().and_then(|p| Some((p, self.list.get(p.id)?))) {
                return peek.draw(ui, c, item, width);
            }
            if self.haul == Haul::None && self.phone.shown {
                return self.phone.draw(ui, c, width);
            }
            Ok(())
        })?;
        let keys = match self.peek.as_ref().and_then(|p| Some((p, self.list.get(p.id)?))) {
            Some((peek, item)) => peek.keys(item, width, n > 1),
            None if self.haul == Haul::None && self.phone.shown => self.phone.keys(width),
            None => self.dial().into_iter().chain(self.back()).collect(),
        };
        self.keys.lay(ui, &self.card.visual.cast()?, self.at, &keys)?;
        // While something falls into its place it is seen above the list as well.
        let loose = if self.landing.is_some() { HEAD } else { 0.0 };
        self.roll.lay(ui, (0.0, HEAD, width, VIEW), long(n), loose)?;
        self.lay_closer(ui)?;
        self.lay_parts(ui, named)?;
        self.lay_tiles(ui)?;
        self.still = false;
        Ok(())
    }

    /// Everything but the tiles, each where it is now or on its way there.
    fn lay_parts(&mut self, ui: &Ui, named: f32) -> Result<()> {
        let (n, width, high, still) = (self.items().len(), self.wide, self.high(), self.still);
        let (hauls, open) = (self.haul != Haul::None, self.plain());
        for (part, high) in [(&mut self.head, HEAD), (&mut self.intro, EMPTY)] {
            part.layer.resize(ui, (width, high))?;
        }
        if open && n > 0 {
            let copied = self.copied;
            self.head.layer.redraw(ui, |c| {
                title(c, tr("Shelf"), (PAD + 2.0, 14.0, 160.0, 20.0))?;
                let chosen = self.chosen.len();
                // A second click on a text copies it, which is told here.
                let said = match chosen {
                    _ if copied => tr("Copied").into(),
                    0 => count(n),
                    _ => fill(tr("{} chosen"), &[("", &chosen)]),
                };
                c.text.draw(c.dc, &said, style(12.5, 520.0, Align::Left), (PAD + 12.0 + named, 14.5, 130.0, 20.0), &c.white(0.5)?)
            })?;
        } else if open {
            self.intro.layer.redraw(ui, |c| self.draw_empty(c))?;
        }
        let (zoom, time) = WORDS;
        self.head.set(ui, open && n > 0, (0.0, 0.0), zoom, time, still)?;
        self.intro.set(ui, open && n == 0, (0.0, 0.0), zoom, time, still)?;

        let size = (width - EDGE * 2.0, high - EDGE * 2.0);
        if hauls {
            let looks = [(&mut self.zone, 0.07, 0.6, tr("Drop here")), (&mut self.lit, 0.17, 1.0, tr("Let go to keep it here"))];
            for (part, fill, ink, said) in looks {
                part.layer.resize(ui, size)?;
                part.layer.redraw(ui, |c| draw_zone(c, size, fill, ink, said))?;
            }
        }
        // It swells a little below what comes, and draws back once it has it.
        let above = self.haul == Haul::Above;
        self.zone.set(ui, hauls && !above, (EDGE, EDGE), (1.0, 0.97), (200, 150), still)?;
        self.lit.set(ui, above, (EDGE, EDGE), (1.015, 0.97), (150, 190), still)
    }

    /// Every tile where it is now, or on its way there.
    fn lay_tiles(&mut self, ui: &Ui) -> Result<()> {
        let on = self.roll.sheet.Children()?;
        // They have faded by now.
        for (_, tile) in self.gone.extract_if(.., |g| g.0.elapsed() > FADED) {
            on.Remove(&tile.root)?;
        }
        let shown: Vec<(u64, Area)> = if self.plain() {
            self.seen().map(|i| (self.items()[i].id, tile(i, self.wide))).collect()
        } else {
            vec![]
        };
        let mut before = std::mem::take(&mut self.tiles);
        for tile in before.extract_if(.., |t| !shown.iter().any(|s| s.0 == t.id)) {
            if self.rolls {
                // It is out of sight.
                on.Remove(&tile.root)?;
                continue;
            }
            tile.layer.look(ui, 0.0, 8.0, 0.85, 140)?;
            self.gone.push((Instant::now(), tile));
        }
        let mut now = Vec::with_capacity(shown.len());
        for (i, (id, area)) in shown.into_iter().enumerate() {
            let (home, size) = (ui.v3((area.0, area.1 - HEAD)), (area.2, area.3));
            let mut tile = match before.iter().position(|t| t.id == id) {
                Some(at) => {
                    let mut tile = before.swap_remove(at);
                    if tile.area != area {
                        if (tile.area.2, tile.area.3) != size {
                            tile.layer.resize(ui, size)?;
                            tile.face = None;
                        }
                        ui.spring_v3(&tile.root, "Offset", home)?;
                        tile.area = area;
                    }
                    tile
                }
                None => {
                    let (root, layer) = (ui.c.CreateContainerVisual()?, ui.layer(size, |_| Ok(()))?);
                    root.Children()?.InsertAtTop(&layer.visual)?;
                    root.SetOffset(home)?;
                    layer.look(ui, 1.0, 0.0, 1.0, if self.still || self.rolls { 1 } else { 220 })?;
                    // The newest are the first.
                    match self.landing.filter(|l| i < l.1 && ui.motion && !self.still) {
                        Some((from, _)) => {
                            on.InsertAtTop(&root)?;
                            let (x, y) = middle(area);
                            let from = from.map_or((0.0, 0.0), |f| (f.0 - x, f.1 - y));
                            toss(ui, &layer.visual.cast()?, from, area.1, NEXT * i.min(6) as u64)?;
                        }
                        // Those that are only back again stay below.
                        None => on.InsertAtBottom(&root)?,
                    }
                    Tile { id, area, root, layer, face: None }
                }
            };
            if let Some(item) = self.list.get(id) {
                let face = Face { chosen: self.chosen.contains(&id), pinned: item.pinned, missing: item.missing };
                if tile.face != Some(face) {
                    tile.layer.redraw(ui, |c| self.draw_tile(ui, c, item, face, (0.0, 0.0, size.0, size.1)))?;
                    tile.face = Some(face);
                }
            }
            now.push(tile);
        }
        self.tiles = now;
        Ok(())
    }

    /// Forgets how it was, as it was closed since.
    fn anew(&mut self) -> Result<()> {
        self.roll.sheet.Children()?.RemoveAll()?;
        self.tiles.clear();
        self.gone.clear();
        (self.still, self.landing) = (true, None);
        Ok(())
    }

    /// Nothing is on it: a tray, with words beside it as on other cards.
    fn draw_empty(&self, c: &Canvas) -> Result<()> {
        let at = (PAD + THUMB / 2.0, EMPTY / 2.0);
        c.card(back(at), ROUND, &c.white(0.1)?);
        icon(c, &icons::SHELF, at, 25.0, 0.6)?;
        let w = self.wide - PAD - WORDS_X;
        c.text.draw(c.dc, tr("Shelf"), style(16.0, 620.0, Align::Left), (WORDS_X, 17.0, w, 24.0), &c.white(1.0)?)?;
        let said = tr("Drag files, links or pictures onto the island");
        c.text.draw(c.dc, said, style(14.0, 450.0, Align::Left), (WORDS_X, 40.0, w, 20.0), &c.white(0.6)?)
    }

    fn draw_tile(&self, ui: &Ui, c: &Canvas, item: &Item, face: Face, area: Area) -> Result<()> {
        let (x, y, w, h) = area;
        let chosen = face.chosen;
        if chosen {
            c.card((x + 2.0, y + 2.0, w - 4.0, h - 4.0), TILE_ROUND, &c.white(0.18)?);
        }
        let middle = middle(area);
        match &item.what {
            Thing::File(_) => match &item.thumb {
                Some((pixels, side)) => ui.gpu.rounded(c.dc, pixels, *side, middle, THUMB, 9.0)?,
                None => icon(c, &icons::TEXT, middle, 30.0, 0.4)?,
            },
            Thing::Link { url, .. } => draw_link(ui, c, url, item.thumb.as_ref(), middle)?,
            Thing::Text(text) => draw_note(c, text, middle)?,
        }
        if chosen {
            let sign = (middle.0 + 20.0, middle.1 + 20.0);
            c.disc(sign, 9.0, &c.white(1.0)?);
            tinted(c, &icons::CHECK, sign, 13.0, crate::theme::inverse(), 1.0)?;
        }
        if item.missing {
            let mark = (middle.0 - 28.0, middle.1 - 9.0, 56.0, 18.0);
            c.pill(mark, &c.color(RED, 0.95)?);
            c.text.draw(c.dc, tr("Missing"), style(10.5, 650.0, Align::Center), mark, &c.color(WHITE, 1.0)?)?;
        }
        let ink = c.white(if item.missing { 0.4 } else { 0.85 })?;
        let (mut look, name) = (style(11.0, 520.0, Align::Center), item.what.name());
        // A little too long, it is only written a little smaller.
        if ui.text.width(&name, look)? > w - 14.0 {
            look = style(10.3, 520.0, Align::Center);
        }
        let mut said = name.clone();
        // Only the end of a file's name says something. The rest is cut there.
        for letters in LETTERS.rev().filter(|_| item.what.path().is_some()) {
            said = short(&name, letters);
            if ui.text.width(&said, look)? <= w - 14.0 {
                break;
            }
        }
        // Within what lies behind one that is chosen.
        c.text.draw(c.dc, &said, look, (x + 7.0, y + 67.0, w - 14.0, 16.0), &ink)?;
        if item.pinned {
            tinted(c, &icons::PIN, (x + 13.0, y + 13.0), 13.0, BLUE, 1.0)?;
        }
        Ok(())
    }

    fn pressed(&mut self, ui: &Ui, x: f32, y: f32) -> Result<bool> {
        if self.peek.is_some() {
            return self.pressed_peek(ui, x, y);
        }
        if self.phone.shown {
            return self.pressed_phone(ui, x, y);
        }
        if self.dial().is_some_and(|k| holds(k.area, x, y)) {
            self.connect(ui)?;
            return Ok(true);
        }
        if self.back().is_some_and(|k| holds(k.area, x, y)) {
            self.change(ui, List::put_back)?;
            return Ok(true);
        }
        let sure = std::mem::take(&mut self.sure);
        let clear = (self.end() - self.clear, CLEAR.0, self.clear, CLEAR.1);
        if self.clear > 0.0 && holds(clear, x, y) {
            // The first press only asks.
            if sure {
                self.change(ui, |list| list.take_off(|i| !i.pinned))?;
            } else {
                self.sure = true;
                self.draw(ui)?;
            }
            return Ok(true);
        }
        if sure {
            self.draw(ui)?;
        }
        let Some((id, _)) = self.at(x, y) else {
            // Beside the tiles nothing stays chosen.
            let some = !self.chosen.is_empty();
            self.chosen.clear();
            if some {
                self.draw(ui)?;
            }
            return Ok(some);
        };
        // Also from the button it can be dragged.
        let on = if self.closer(x, y).is_some() { On::Closer(id) } else { On::Tile(id) };
        self.held = Some((on, (x, y)));
        Ok(true)
    }

    /// This one alone, unless it is gone.
    fn one(&self, id: u64) -> Vec<Thing> {
        self.list.get(id).filter(|i| !i.missing).map(|i| i.what.clone()).into_iter().collect()
    }

    /// Takes what is held out of the island.
    fn drag(&mut self, on: On) {
        let some = match on {
            // One that is not chosen goes alone.
            On::Tile(id) | On::Closer(id) if !self.chosen.contains(&id) => self.one(id),
            On::Tile(_) | On::Closer(_) => self.picked(),
            On::Peek => self.peek.as_ref().map(|p| self.one(p.id)).unwrap_or_default(),
        };
        self.tapped = None;
        self.want = (!some.is_empty()).then_some(Want::Drag(some));
    }

    fn tap(&mut self, ui: &Ui, id: u64) -> Result<()> {
        let again = self.tapped.take().is_some_and(|(last, at)| last == id && at.elapsed() < TWICE);
        if again {
            self.chosen.retain(|c| *c != id);
            self.want = self.list.get(id).filter(|i| !i.missing).map(|i| match &i.what {
                // There is nothing to open.
                Thing::Text(_) => Want::Copy(vec![i.what.clone()]),
                what => Want::Open(what.clone()),
            });
            self.copied = matches!(self.want, Some(Want::Copy(_)));
            return self.draw(ui);
        } else {
            self.tapped = Some((id, Instant::now()));
            match self.chosen.iter().position(|c| *c == id) {
                Some(at) => _ = self.chosen.remove(at),
                None => self.chosen.push(id),
            }
        }
        self.copied = false;
        self.draw(ui)
    }
}

/// The place to drop on: a wide, soft field with words in its middle.
fn draw_zone(c: &Canvas, (w, h): (f32, f32), fill: f32, ink: f32, said: &str) -> Result<()> {
    c.card((0.0, 0.0, w, h), 20.0, &c.white(fill)?);
    let middle = h / 2.0;
    icon(c, &icons::SHELF, (w / 2.0, middle - 15.0), 32.0, ink)?;
    c.text.draw(c.dc, said, style(16.0, 620.0, Align::Center), (0.0, middle + 10.0, w, 24.0), &c.white(ink)?)
}

/// Lets something fly up from where it was let go, seen from its place, fall
/// into it and bounce once. `top` is how far below the top of the card it is.
fn toss(ui: &Ui, on: &Visual, (x, y): (f32, f32), top: f32, wait: u64) -> Result<()> {
    let curve = |a: (f32, f32), b: (f32, f32)| ui.c.CreateCubicBezierEasingFunction(Vector2 { x: a.0, y: a.1 }, Vector2 { x: b.0, y: b.1 });
    // Slower the higher it is, as anything that is thrown.
    let (rise, fall) = (curve((0.2, 0.7), (0.45, 1.0))?, curve((0.55, 0.0), (0.85, 0.45))?);
    let even = curve((0.3, 0.1), (0.6, 0.95))?;
    // Not out of the island, unless it was let go up there.
    let peak = (y.min(0.0) - UP).max(-top - 8.0).min(y);
    let late = |a: &CompositionAnimation, what: &str| on.StartAnimation(&what.into(), a);
    for (what, steps) in [
        ("Offset.X", vec![(0.0, x, &even), (DOWN, 0.0, &even), (1.0, 0.0, &even)]),
        ("Offset.Y", vec![(0.0, y, &rise), (0.32, peak, &rise), (DOWN, 0.0, &fall), (0.8, -BOUNCE, &rise), (0.95, 0.0, &fall), (1.0, 0.0, &even)]),
    ] {
        let a = ui.c.CreateScalarKeyFrameAnimation()?;
        for (at, to, ease) in steps {
            a.InsertKeyFrameWithEasingFunction(at, to * ui.scale, ease)?;
        }
        a.SetDuration(ms(TOSS))?;
        a.SetDelayTime(ms(wait))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
        late(&a.cast()?, what)?;
    }
    // Nearer while it is up, and pressed flat for a moment as it lands.
    let a = ui.c.CreateVector3KeyFrameAnimation()?;
    for (at, wide, high, ease) in [(0.0, 1.12, 1.12, &rise), (0.32, 1.32, 1.32, &rise), (DOWN, 1.0, 1.0, &fall), (0.7, 1.07, 0.91, &rise), (0.82, 0.98, 1.03, &even), (1.0, 1.0, 1.0, &even)] {
        a.InsertKeyFrameWithEasingFunction(at, Vector3 { x: wide, y: high, z: 1.0 }, ease)?;
    }
    a.SetDuration(ms(TOSS))?;
    a.SetDelayTime(ms(wait))?;
    a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    late(&a.cast()?, "Scale")
}

/// Middle of the picture on a tile.
fn middle((x, y, w, _): Area) -> (f32, f32) {
    (x + w / 2.0, y + 38.0)
}

/// The square behind what is no picture of its own.
fn back((x, y): (f32, f32)) -> Area {
    (x - THUMB / 2.0, y - THUMB / 2.0, THUMB, THUMB)
}

/// Whether an icon fills its square, like those made for a home screen.
fn fills((pixels, side): &Thumb) -> bool {
    let at = |x: u32, y: u32| pixels.get(((y * side + x) * 4 + 3) as usize).is_some_and(|a| *a > 250);
    *side >= 48 && [at(0, 0), at(side - 1, 0), at(0, side - 1), at(side - 1, side - 1)].into_iter().all(|solid| solid)
}

/// The icon of a website, or its first letter, and a sign that it is a link.
pub fn draw_link(ui: &Ui, c: &Canvas, url: &str, thumb: Option<&Thumb>, middle: (f32, f32)) -> Result<()> {
    match thumb {
        Some(icon) if fills(icon) => ui.gpu.rounded(c.dc, &icon.0, icon.1, middle, THUMB, ROUND)?,
        Some((pixels, side)) => {
            c.card(back(middle), ROUND, &c.color((0.97, 0.97, 0.98), 1.0)?);
            ui.gpu.rounded(c.dc, pixels, *side, middle, 30.0, 4.0)?;
        }
        None => {
            let host = favicon::host(url).unwrap_or(url);
            let host = host.strip_prefix("www.").unwrap_or(host);
            c.card(back(middle), ROUND, &c.white(0.14)?);
            let first: String = host.chars().take(1).flat_map(char::to_uppercase).collect();
            c.text.draw(c.dc, &first, style(23.0, 700.0, Align::Center), (middle.0 - 24.0, middle.1 - 15.0, 48.0, 30.0), &c.white(0.95)?)?;
        }
    }
    let sign = (middle.0 + 20.0, middle.1 + 20.0);
    c.disc(sign, 8.5, &c.color((0.16, 0.16, 0.18), 1.0)?);
    tinted(c, &icons::LINK, sign, 11.0, WHITE, 0.95)
}

/// The start of a text, small.
fn draw_note(c: &Canvas, text: &str, middle: (f32, f32)) -> Result<()> {
    let area = back(middle);
    c.card(area, ROUND, &c.white(0.14)?);
    let start: String = text.trim().chars().take(140).collect();
    let inside = (area.0 + 6.0, area.1 + 5.0, area.2 - 11.0, area.3 - 10.0);
    c.text.wrap(c.dc, &start, style(7.0, 520.0, Align::Left), inside, &c.white(0.85)?)
}

impl Activity for Shelf {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        // The ink may be another one.
        self.eraser.written = Default::default();
        self.keys.repaint();
        self.closer.repaint();
        self.roll.repaint();
        self.tiles.iter_mut().for_each(|t| t.face = None);
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide, self.high()) } else { (COMPACT, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        if form == Form::Expanded && self.form != Form::Expanded {
            crate::sources::shelf::look(self.items());
            self.anew()?;
        } else if form != Form::Expanded && self.form == Form::Expanded {
            // Opened again, it starts anew.
            self.chosen.clear();
            self.peek = None;
            self.list.forget();
            (self.held, self.under, self.tapped, self.copied, self.sure) = (None, None, None, false, false);
            self.roll.jump(ui, 0.0)?;
        }
        self.form = form;
        self.draw(ui)?;
        self.pill.show(ui, form == Form::Compact)?;
        self.card.show(ui, form == Form::Expanded)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if (self.wide, self.at) == (col.width, col.from) {
            return Ok(());
        }
        (self.wide, self.at) = (col.width, col.from);
        self.closer.bead.based(col.from);
        self.card.resize(ui, (col.width, self.high()))?;
        if let Some(peek) = &mut self.peek {
            peek.measure(ui, col.width)?;
        }
        self.card.visual.SetOffset(ui.v3((col.from, 0.0)))?;
        self.draw(ui)
    }

    fn bead(&self) -> Option<&Bead> {
        Some(&self.bead)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn target(&self, x: f32, y: f32) -> Option<Target> {
        if self.haul != Haul::None {
            return None;
        }
        if let Some((peek, item)) = self.peek.as_ref().and_then(|p| Some((p, self.list.get(p.id)?))) {
            return peek.target(item, self.wide, self.items().len() > 1, x, y);
        }
        if self.phone.shown {
            return self.phone.target(self.wide, x, y);
        }
        if let Some(dial) = self.dial().filter(|k| holds(k.area, x, y)) {
            return Some(Target { key: dial.id, ..Target::new(dial.area, ()) });
        }
        let clear = (self.end() - self.clear, CLEAR.0, self.clear, CLEAR.1);
        if self.clear > 0.0 && holds(clear, x, y) {
            return Some(Target::new(clear, ("clear", self.sure)));
        }
        if let Some(back) = self.back().filter(|k| holds(k.area, x, y)) {
            return Some(Target { key: back.id, ..Target::new(back.area, ()) });
        }
        if let Some((id, area)) = self.closer(x, y) {
            return Some(Target { own: true, ..Target::new(area, (id, "closer")) });
        }
        let (id, area) = self.at(x, y)?;
        Some(Target { round: TILE_ROUND, own: true, ..Target::new(plate(area, 0.0), id) })
    }

    fn rolls(&self) -> bool {
        self.roll.moves()
    }

    fn bead_for(&self, target: &Target) -> Option<&Bead> {
        let closer = self.items().iter().any(|i| key((i.id, "closer")) == target.key);
        if closer { Some(&self.closer.bead) } else { self.keys.get(target.key).or(Some(&self.bead)) }
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        match what {
            Pointer::Down => return self.pressed(ui, x, y),
            Pointer::Move => {
                if let Some((on, from)) = self.held {
                    if (x - from.0).hypot(y - from.1) > FAR {
                        self.held = None;
                        self.drag(on);
                    }
                    return Ok(true);
                }
                self.under = self.at(x, y).map(|t| t.0);
                self.lay_closer(ui)?;
                Ok(false)
            }
            Pointer::Up => {
                let Some((on, _)) = self.held.take() else { return Ok(false) };
                match on {
                    On::Tile(id) => self.tap(ui, id)?,
                    // Not when it was let go beside it.
                    On::Closer(id) if self.closer(x, y).is_some_and(|c| c.0 == id) => self.look_at(ui, id)?,
                    On::Closer(_) | On::Peek => {}
                }
                Ok(true)
            }
        }
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        if self.phone.shown {
            return Ok(false);
        }
        if let Some(peek) = &mut self.peek {
            let moved = peek.scroll(by);
            if moved {
                self.draw(ui)?;
            }
            return Ok(moved);
        }
        if !self.plain() || !self.roll.wheel(ui, by * SPEED)? {
            return Ok(false);
        }
        // Another one is below the pointer once it rests.
        (self.under, self.held) = (None, None);
        self.lay_closer(ui)?;
        self.rolls = true;
        let done = self.lay_tiles(ui);
        self.rolls = false;
        done?;
        Ok(true)
    }

    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_grows_with_the_files_up_to_a_limit() {
        assert_eq!(tall(COLS * ROWS), HEAD + VIEW + FOOT);
        assert_eq!(tall(1), tall(COLS));
        assert!(tall(COLS + 1) > tall(COLS));
        assert_eq!(tall(COLS * ROWS), tall(COLS * ROWS * 3));
        // It never needs more room than there always is.
        assert!(tall(60) < crate::window::CANVAS.1 - 40.0);
    }

    #[test]
    fn nothing_on_it_overlaps() {
        for width in [W, W * 1.4] {
            let last = tile(COLS * ROWS - 1, width);
            assert!(last.0 + last.2 <= width - PAD + 0.1);
            assert!(last.1 + last.3 <= tall(COLS * ROWS));
            // The button stays on its tile, with room to press beside it.
            let (area, a) = (tile(0, width), closer::area(middle(tile(0, width))));
            assert!(a.0 >= area.0 + 12.0 && a.0 + a.2 <= area.0 + area.2 - 12.0 && a.1 >= area.1 && a.1 + a.3 <= area.1 + area.3 - 12.0);
        }
    }

    #[test]
    fn a_long_name_keeps_its_end() {
        assert_eq!(short("notes.txt", 13), "notes.txt");
        let cut = short("holiday photos from the beach.jpeg", 13);
        assert!(cut.starts_with("holi") && cut.ends_with(".jpeg") && cut.contains('\u{2026}'), "{cut}");
        assert!(cut.chars().count() <= 13);
        for letters in LETTERS {
            assert!(short("\u{1f338}a very long name indeed.tar.gz", letters).chars().count() <= letters);
        }
    }
    /// The open card with these files, and what it is drawn on.
    #[cfg(target_os = "linux")]
    fn open(names: &[&str]) -> (Ui, Shape, Shelf) {
        let ui = Ui::new(windows::UI::Composition::Compositor::new().unwrap(), 1.0, false, None).unwrap();
        let canvas = crate::window::CANVAS;
        let main = Shape::new(&ui, canvas, canvas.0 / 2.0, (W, 260.0)).unwrap();
        let mut card = Shelf::new(&ui, &main, &main).unwrap();
        card.change(&ui, |list| list.add(names.iter().map(|n| path(n)).collect(), false)).unwrap();
        card.arrange(&ui, Form::Expanded).unwrap();
        (ui, main, card)
    }

    #[cfg(target_os = "linux")]
    fn path(name: &str) -> Thing {
        Thing::File(std::path::Path::new("/shelf").join(name))
    }

    #[cfg(target_os = "linux")]
    fn press(card: &mut Shelf, ui: &Ui, at: (f32, f32), to: (f32, f32)) {
        card.pointer(ui, Pointer::Down, at.0, at.1).unwrap();
        card.pointer(ui, Pointer::Move, to.0, to.1).unwrap();
        card.pointer(ui, Pointer::Up, to.0, to.1).unwrap();
    }

    /// The name on the tile at this place.
    #[cfg(target_os = "linux")]
    fn on(at: usize) -> (f32, f32) {
        let (x, y, w, _) = tile(at, W);
        (x + w / 2.0, y + 75.0)
    }


    #[cfg(target_os = "linux")]
    #[test]
    fn one_goes_alone_and_chosen_ones_go_together() {
        let (ui, _main, mut card) = open(&["a", "b", "c"]);
        let away = (300.0, 390.0);
        press(&mut card, &ui, on(1), away);
        assert_eq!((card.take(), card.take()), (Some(Want::Drag(vec![path("b")])), None));
        for at in [0, 2] {
            press(&mut card, &ui, on(at), on(at));
        }
        assert_eq!(card.take(), None);
        press(&mut card, &ui, on(2), away);
        assert_eq!(card.take(), Some(Want::Drag(vec![path("a"), path("c")])));
        // One that is not chosen still goes alone.
        press(&mut card, &ui, on(1), away);
        assert_eq!(card.take(), Some(Want::Drag(vec![path("b")])));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_second_click_opens_and_what_is_missing_stays() {
        let (ui, _main, mut card) = open(&["a", "b"]);
        press(&mut card, &ui, on(0), on(0));
        press(&mut card, &ui, on(0), on(0));
        assert_eq!(card.take(), Some(Want::Open(path("a"))));
        let gone = card.items()[0].id;
        card.change(&ui, |list| list.missing(&[gone])).unwrap();
        press(&mut card, &ui, on(0), (300.0, 390.0));
        assert_eq!(card.take(), None);
        // Chosen together with another, it is left behind.
        press(&mut card, &ui, on(0), on(0));
        press(&mut card, &ui, on(1), on(1));
        press(&mut card, &ui, on(1), (300.0, 390.0));
        assert_eq!(card.take(), Some(Want::Drag(vec![path("b")])));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_link_opens_and_a_text_is_copied() {
        let (ui, _main, mut card) = open(&[]);
        let (link, text) = (Thing::link("https://example.com/a", "").unwrap(), Thing::Text("some words".into()));
        card.change(&ui, |list| list.add(vec![link.clone(), text.clone()], false)).unwrap();
        for (at, want) in [(0, Want::Open(link)), (1, Want::Copy(vec![text]))] {
            press(&mut card, &ui, on(at), on(at));
            press(&mut card, &ui, on(at), on(at));
            assert_eq!(card.take(), Some(want));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_closer_look_leads_to_the_others_and_back() {
        let (ui, _main, mut card) = open(&["a", "b"]);
        let eye = middle(tile(0, W));
        press(&mut card, &ui, eye, eye);
        assert_eq!((card.high(), card.take()), (peek::TALL, None));
        let id = card.peek.as_ref().unwrap().id;
        card.peeked(&ui, Peeked { id, look: crate::sources::peek::Look::Text("words\n".repeat(99)), about: "TXT".into() }).unwrap();
        assert!(card.scroll(&ui, 40.0).unwrap());
        // From its middle it can be dragged out.
        press(&mut card, &ui, (W / 2.0, 150.0), (W / 2.0, 390.0));
        assert_eq!(card.take(), Some(Want::Drag(vec![path("a")])));
        let next = (W - PAD - 20.0, HEAD + 108.0);
        for name in ["b", "a"] {
            press(&mut card, &ui, next, next);
            let id = card.peek.as_ref().unwrap().id;
            assert_eq!(card.list.get(id).unwrap().what, path(name));
        }
        // What comes late is for another one.
        card.peeked(&ui, Peeked { id: 999, look: crate::sources::peek::Look::Nothing, about: "late".into() }).unwrap();
        assert_eq!(card.peek.as_ref().unwrap().about, "");
        press(&mut card, &ui, (PAD, 24.0), (PAD, 24.0));
        assert_eq!(card.high(), tall(2));
        // Something new is on its way.
        press(&mut card, &ui, eye, eye);
        card.near(&ui, true).unwrap();
        assert!(card.peek.is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_whole_card_is_there_to_drop_on() {
        for names in [&[][..], &["a", "b"], &["a", "b", "c", "d", "e", "f"]] {
            let (ui, _main, mut card) = open(names);
            let before = card.high();
            card.near(&ui, true).unwrap();
            // It never gets smaller below what is dragged.
            assert!(card.high() >= before.max(WIDE_OPEN) && card.tiles.is_empty());
            card.above(&ui, true).unwrap();
            card.land(Some((200.0, 90.0)), 1);
            card.change(&ui, |list| list.add(vec![path("new")], false)).unwrap();
            card.arrived(&ui).unwrap();
            assert_eq!((card.tiles.len(), card.high()), (names.len() + 1, tall(names.len() + 1)));
            assert!(card.landing.is_none());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn clearing_takes_two_presses_and_leaves_what_is_pinned() {
        let (ui, _main, mut card) = open(&["a", "b", "c"]);
        let closer = middle(tile(1, W));
        // Let go beside it, nothing happens, and dragged from it the file goes.
        press(&mut card, &ui, closer, (closer.0 - 5.0, closer.1 + 20.0));
        assert!(card.peek.is_none());
        press(&mut card, &ui, closer, (300.0, 390.0));
        assert_eq!(card.take(), Some(Want::Drag(vec![path("b")])));
        // Taken off by mistake, it comes back.
        let ids: Vec<u64> = card.items().iter().map(|i| i.id).collect();
        card.change(&ui, |list| list.take_off(|i| i.id == ids[2])).unwrap();
        let undo = card.back().unwrap().area;
        press(&mut card, &ui, (undo.0 + 9.0, undo.1 + 9.0), (undo.0 + 9.0, undo.1 + 9.0));
        assert_eq!((card.items().len(), card.back().is_none()), (3, true));
        card.change(&ui, |list| { list.pin(ids[1]); list.remove(|i| i.id == ids[2]) }).unwrap();
        let clear = (W - PAD - 10.0, CLEAR.0 + 8.0);
        press(&mut card, &ui, clear, clear);
        assert_eq!(card.items().len(), 2);
        press(&mut card, &ui, clear, clear);
        assert_eq!(card.items().iter().map(|i| i.what.clone()).collect::<Vec<_>>(), [path("b")]);
        assert_eq!(card.take(), None);
    }
}
