//! The page of the plugins: a row of logos, and below it the card of the one that was
//! chosen. A card has words, controls and buttons, and the page around it tells what a
//! plugin cannot say itself: that it is at work, or what went wrong.

mod deck;
mod plan;

use super::ai::BODY;
use super::controls::{Slider, Switch, PILL as KNOB, SWITCH, TRACK};
use super::keys::{Key, Keys};
use super::mascot::spin;
use super::parts::{self, tinted};
use super::roll::Roll;
use super::shelf::BLUE;
use super::touch::{Bead, Thumb};
use super::{key, left, Activity, Column, Form, Pointer, Target, EXPANDED_WIDTH as W, PILL};
use crate::i18n::tr;
use crate::render::icons::{self, Icon};
use crate::render::text::{style, Align, Style};
use crate::shape::Shape;
use crate::sources::plugins::controls::{Control, Kind};
use crate::sources::plugins::{self, Card, Logo, News, On};
use crate::theme::{from_hsv, on_paper, to_hsv};
use crate::ui::{Canvas, Layer, Ui};
pub use deck::pinned;
use deck::{Deck, Entry, Trouble};
use plan::{inside, plan, Area, Need, Plan, Spot, HEAD, HEADING, PAD};
use serde_json::{json, Value};
use std::cell::Cell;
use std::ops::Range;
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::UI::Composition::*;

const COMPACT: f32 = 220.0;
/// Scrolling this far over the logos leads to the next one, and this soon to no further one.
const TURN: f32 = 40.0;
const REST: Duration = Duration::from_millis(140);
/// How far a notch of the wheel moves the card.
const SPEED: f32 = 1.6;
/// How far the pointer may go while it is pressed, for a click.
const STILL: f32 = 6.0;
/// The card is drawn in pieces of this height, and only those that are seen.
const PIECE: f32 = 320.0;
/// What is from before a failure is this faint.
const FAINT: f32 = 0.45;
/// A card older than this says when it came, in seconds.
const AGED: i64 = 60;
const NAME: Style = style(13.0, 600.0, Align::Left);
const WRONG: Style = style(13.0, 560.0, Align::Left);
const LABEL: Style = style(13.5, 540.0, Align::Left);
const OPTION: Style = style(13.0, 600.0, Align::Center);
type Rgb = (f32, f32, f32);
const SKY: Rgb = (0.45, 0.78, 1.0);
const ORANGE: Rgb = (1.0, 0.62, 0.2);

/// The icons a plugin can ask for by name.
pub(super) fn glyph(name: &str) -> &'static Icon {
    match name {
        "alert" => &icons::ALERT,
        "balance" => &icons::BALANCE,
        "battery" => &icons::BATTERY,
        "bell" => &icons::BELL,
        "bolt" => &icons::BOLT,
        "check" => &icons::CHECK,
        "cross" => &icons::CROSS,
        "download" => &icons::DOWNLOAD,
        "drop" => &icons::DROP,
        "gauge" => &icons::GAUGE,
        "keyboard" => &icons::KEYBOARD,
        "leaf" => &icons::LEAF,
        "mic" => &icons::MIC,
        "mic-off" => &icons::MIC_OFF,
        "moon" => &icons::MOON,
        "note" => &icons::NOTE,
        "pause" => &icons::PAUSE,
        "phone" => &icons::PHONE,
        "photo" => &icons::PHOTO,
        "plug" => &icons::PLUG,
        "repeat" => &icons::REPEAT,
        "screen" => &icons::SCREEN,
        "star" => &icons::STAR,
        "sun" => &icons::SUN,
        "timer" => &icons::TIMER,
        _ => &icons::PROMPT,
    }
}

/// Its colour, light enough to be seen on a dark island.
fn tint(card: &Card) -> Rgb {
    card.tint.map_or(SKY, light)
}

/// The colour of its icon, which is as white as the others unless it asks for one.
fn mark(card: &Card) -> Rgb {
    card.tint.map_or_else(crate::theme::ink, light)
}

pub(super) fn light(given: [u8; 3]) -> Rgb {
    let (h, s, v) = to_hsv(given);
    let [r, g, b] = from_hsv(h, s, v.max(0.6)).map(|v| v as f32 / 255.0);
    (r, g, b)
}

/// A plugin on the wide bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pinned {
    pub id: String,
    pub logo: Option<Logo>,
    pub icon: String,
    pub value: String,
    pub live: bool,
    /// It may not be true any more.
    pub old: bool,
}

/// What the user wants of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// The settings of this one.
    Settings(String),
    /// On the bar, or off it.
    Pin(String),
}

/// What can be pressed.
#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Logo(usize),
    Pin,
    Gear,
    Again,
    Button(usize),
    /// A control, and which of its options or rows.
    Choice(usize, usize),
    Row(usize, usize),
    Switch(usize),
    Slide(usize),
}

/// A button below the card.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Button {
    Again,
    Own(usize),
}

/// A slider that is held: of which control, where, and its value there.
struct Drag {
    id: String,
    track: Area,
    range: (u32, u32),
    now: u32,
}

/// What moves by itself on the card.
enum Part {
    Choice(Thumb),
    Slide(Slider),
    Switch(Switch),
}

/// What a logo shows. It is only drawn again when that changes.
#[derive(Clone, PartialEq)]
struct Face {
    name: Option<String>,
    wide: f32,
    logo: Option<*const (Vec<u8>, u32)>,
    icon: String,
    mark: Option<bool>,
}

struct Tab {
    id: String,
    layer: Layer,
    face: Option<Face>,
    /// Whether it has something to show.
    lit: Option<bool>,
}

/// The logos, which slide along under a window as wide as there is room.
struct Strip {
    window: ContainerVisual,
    outline: CompositionRoundedRectangleGeometry,
    sheet: ContainerVisual,
    thumb: Thumb,
    tabs: Vec<Tab>,
}

impl Strip {
    fn new(ui: &Ui, put: &VisualCollection) -> Result<Self> {
        let (window, sheet) = (ui.c.CreateContainerVisual()?, ui.c.CreateContainerVisual()?);
        let outline = ui.c.CreateRoundedRectangleGeometry()?;
        window.SetClip(&ui.c.CreateGeometricClipWithGeometry(&outline)?)?;
        window.Children()?.InsertAtTop(&sheet)?;
        put.InsertAtTop(&window)?;
        let thumb = Thumb::new(ui, &sheet, false)?;
        Ok(Self { window, outline, sheet, thumb, tabs: vec![] })
    }

    fn lay(&mut self, ui: &Ui, p: &Plan, deck: &Deck) -> Result<()> {
        self.window.SetOffset(ui.v3((p.row.0, p.row.1)))?;
        self.outline.SetSize(ui.v2((p.row.2, p.row.3)))?;
        self.outline.SetCornerRadius(ui.v2((12.0, 12.0)))?;
        ui.spring_v3(&self.sheet, "Offset", ui.v3((-p.from, 0.0)))?;
        self.thumb.go(ui, deck.at().and_then(|at| p.cells.get(at).copied()))?;
        let mut old = std::mem::take(&mut self.tabs);
        for ((e, area), named) in deck.all.iter().zip(&p.cells).zip(&p.named) {
            let (mut tab, new) = match old.iter().position(|t| t.id == e.is.id) {
                Some(at) => (old.swap_remove(at), false),
                None => {
                    let layer = ui.layer((1.0, 1.0), |_| Ok(()))?;
                    self.sheet.Children()?.InsertAtTop(&layer.visual)?;
                    (Tab { id: e.is.id.clone(), layer, face: None, lit: None }, true)
                }
            };
            let face = Face {
                name: named.then(|| e.is.name.clone()), wide: area.2, logo: e.logo().map(std::sync::Arc::as_ptr),
                icon: e.card.as_ref().map(|c| c.icon.clone()).filter(|_| e.logo().is_none()).unwrap_or_default(),
                mark: if e.failed() { Some(false) } else { e.live().then_some(true) },
            };
            if tab.face.as_ref() != Some(&face) {
                tab.layer.resize(ui, (area.2, area.3))?;
                tab.layer.redraw(ui, |c| draw_tab(ui, c, e, &face, area.3))?;
                tab.face = Some(face);
            }
            let to = ui.v3((area.0, area.1));
            if new { ui.put(&tab.layer.visual, to)? } else { ui.spring_v3(&tab.layer.visual, "Offset", to)? }
            // One without anything to show is there, only fainter. Not one in trouble, or its dot is missed.
            let lit = e.card.is_some() || !e.heard || e.failed();
            if tab.lit.replace(lit) != Some(lit) {
                tab.layer.look(ui, if lit { 1.0 } else { FAINT }, 0.0, 1.0, if new { 1 } else { 200 })?;
            }
            self.tabs.push(tab);
        }
        old.iter().try_for_each(|t| self.sheet.Children()?.Remove(&t.layer.visual))
    }
}

fn draw_tab(ui: &Ui, c: &Canvas, e: &Entry, face: &Face, high: f32) -> Result<()> {
    let at = (plan::CELL.0 / 2.0, high / 2.0);
    match e.logo() {
        Some(logo) => parts::logo(ui, c, logo, at, 22.0)?,
        None => parts::tile(c, glyph(&face.icon), at, 22.0)?,
    }
    if let Some(well) = face.mark {
        let corner = (at.0 + 9.5, at.1 + 9.0);
        c.disc(corner, 5.2, &c.color((0.0, 0.0, 0.0), 0.5)?);
        c.disc(corner, 3.6, &c.color(if well { BLUE } else { ORANGE }, 1.0)?);
    }
    match &face.name {
        Some(name) => c.text.draw(c.dc, name, NAME, (plan::CELL.0, 0.0, face.wide - plan::CELL.0 - 6.0, high), &c.white(0.92)?),
        None => Ok(()),
    }
}

/// What is wrong, in words.
fn wrong(e: &Entry) -> Option<String> {
    Some(match e.trouble.as_ref()? {
        Trouble::Failed(why, _) | Trouble::Refused(why) => why.clone(),
        Trouble::Silent => tr("It did not answer").into(),
    })
}

/// The buttons below the card, and what they say.
fn buttons(e: &Entry) -> Vec<(Button, String)> {
    let again = matches!(e.trouble, Some(Trouble::Failed(..) | Trouble::Silent)).then(|| (Button::Again, tr("Try again").to_owned()));
    let own = e.card.iter().flat_map(|c| &c.actions).enumerate().map(|(n, a)| (Button::Own(n), a.label.clone()));
    again.into_iter().chain(own).collect()
}

pub struct Plugins {
    deck: Deck,
    form: Form,
    width: f32,
    /// Where the open card starts on the canvas.
    from: f32,
    /// Size the card has now.
    size: (f32, f32),
    plan: Plan,
    /// Something changed since that was worked out.
    stale: bool,
    card: Layer,
    head: Layer,
    pill: Layer,
    bubble: Layer,
    /// Light on whatever has no glass of its own.
    bead: Bead,
    strip: Strip,
    roll: Roll,
    /// On what scrolls: glass below the words, the words, and what moves above them.
    below: ContainerVisual,
    paper: ContainerVisual,
    above: ContainerVisual,
    pieces: Vec<Option<Layer>>,
    parts: Vec<(String, Part)>,
    keys: Keys,
    /// Turns while something is at work.
    ring: Layer,
    ring_at: Option<(f32, f32)>,
    /// Where the card was pressed beside all that can be used, and which one.
    spot: Option<(String, f32, f32)>,
    drag: Option<Drag>,
    scrolled: f32,
    turned: Option<Instant>,
    /// The pointer is over the logos, so scrolling is for them.
    on_row: Cell<bool>,
    pins: Vec<String>,
    /// Those of them there was room for.
    on_bar: Vec<String>,
    want: Option<Want>,
}

impl Plugins {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape) -> Result<Self> {
        let size = (W, PILL);
        let layer = |size| ui.layer(size, |_| Ok(()));
        let (card, pill) = (layer(size)?, layer((COMPACT, PILL))?);
        for (layer, w) in [(&card, W), (&pill, COMPACT)] {
            layer.visual.SetOffset(ui.v3((left(w), 0.0)))?;
            main.content.Children()?.InsertAtTop(&layer.visual)?;
        }
        let container = card.visual.cast::<ContainerVisual>()?;
        let all = container.Children()?;
        let bead = Bead::new(ui, &container)?;
        bead.based(left(W));
        let head = layer((W, HEADING))?;
        head.visual.SetOffset(ui.v3((0.0, HEAD)))?;
        at_rest(ui, &head)?;
        all.InsertAtTop(&head.visual)?;
        let strip = Strip::new(ui, &all)?;
        let roll = Roll::new(ui, &all)?;
        let sheet = || -> Result<ContainerVisual> {
            let new = ui.c.CreateContainerVisual()?;
            roll.sheet.Children()?.InsertAtTop(&new)?;
            Ok(new)
        };
        let (below, paper, above) = (sheet()?, sheet()?, sheet()?);
        // Over the buttons, which are put into the card below it.
        let ring = ui.still((20.0, 20.0), |c| c.arc((10.0, 10.0), 7.5, 2.2, 0.7, &c.white(0.9)?))?;
        let me = Self {
            deck: Deck::default(), form: Form::Hidden, width: W, from: left(W), size, plan: Plan::default(), stale: true,
            card, head, pill, bubble: layer((PILL, PILL))?, bead, strip, roll, below, paper, above, pieces: vec![], parts: vec![],
            keys: Keys::default(), ring, ring_at: None, spot: None, drag: None, scrolled: 0.0, turned: None, on_row: Cell::new(false),
            pins: vec![], on_bar: vec![], want: None,
        };
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        Ok(me)
    }

    /// Those that are switched on now, the pinned ones first. True when that changed.
    pub fn list(&mut self, ui: &Ui, mut on: Vec<On>) -> Result<bool> {
        let place = |id: &str| self.pins.iter().position(|p| p == id).unwrap_or(usize::MAX);
        on.sort_by_key(|o| place(&o.id));
        let changed = self.deck.list(on);
        if changed {
            self.settle(ui)?;
        }
        Ok(changed)
    }

    /// Which ones are on the bar.
    pub fn pin(&mut self, ui: &Ui, pins: &[String]) -> Result<()> {
        if self.pins != pins {
            self.pins = pins.to_vec();
            let all = self.deck.all.iter().map(|e| e.is.clone()).collect();
            self.list(ui, all)?;
            self.settle(ui)?;
        }
        Ok(())
    }

    /// Those to put on the bar, in the order in which they were pinned.
    pub fn pinned(&self) -> Vec<Pinned> {
        self.pins.iter().filter_map(|id| self.deck.get(id)).map(|e| {
            let card = e.card.as_ref();
            Pinned {
                id: e.is.id.clone(), logo: e.logo().cloned(), icon: card.map(|c| c.icon.clone()).unwrap_or_default(),
                value: card.map(short).unwrap_or_default(), live: e.live(), old: e.old(),
            }
        }).collect()
    }

    /// Which of them there is room for. The others keep their bubble.
    pub fn on_bar(&mut self, ui: &Ui, ids: Vec<String>) -> Result<bool> {
        if self.on_bar == ids {
            return Ok(false);
        }
        self.on_bar = ids;
        self.draw(ui)?;
        Ok(true)
    }

    /// What came of a run. True when that changed anything.
    pub fn news(&mut self, ui: &Ui, news: News) -> Result<bool> {
        let words = |d: &Deck| d.entry().and_then(|e| e.card.as_ref()).map(|c| (c.title.clone(), c.long.clone()));
        let before = words(&self.deck);
        let changed = self.deck.news(&news.id, news.what, news.answers, crate::sources::ai::now());
        if changed {
            if words(&self.deck) != before {
                self.roll.jump(ui, 0.0)?;
            }
            self.settle(ui)?;
        }
        Ok(changed)
    }

    /// What they show, by plugin. Not what may not be true any more.
    pub fn cards(&self) -> impl Iterator<Item = (&str, &Card)> {
        let well = |e: &&Entry| !matches!(e.trouble, Some(Trouble::Failed(_, true)));
        self.deck.all.iter().filter(well).filter_map(|e| Some((e.is.id.as_str(), e.card.as_ref()?)))
    }

    /// Whether there is any, and one for the closed island that is not pinned there.
    pub fn state(&self) -> (bool, bool) {
        (!self.deck.all.is_empty(), self.shut().is_some())
    }

    /// The one that asked to be on the closed island, and is not on the bar already.
    fn shut(&self) -> Option<&Entry> {
        self.deck.closed(&self.on_bar)
    }

    /// Opens on this one next, or shows it now.
    pub fn show(&mut self, ui: &Ui, id: &str) -> Result<()> {
        if self.deck.show(id) { self.shown(ui) } else { Ok(()) }
    }

    /// The same for the one on the closed island, as that was pointed at.
    pub fn show_shut(&mut self, ui: &Ui) -> Result<()> {
        match self.shut().map(|e| e.is.id.clone()) {
            Some(id) => self.show(ui, &id),
            None => Ok(()),
        }
    }

    /// The one that was used last, to open on it again.
    pub fn last(&self) -> &str {
        self.deck.wanted()
    }

    /// When `beat` is due, if at all.
    pub fn next(&self) -> Option<Duration> {
        self.deck.next(Instant::now())
    }

    /// Something is at work for long enough to say so, or for too long.
    pub fn beat(&mut self, ui: &Ui) -> Result<bool> {
        let gave_up = self.deck.give_up(Instant::now());
        self.settle(ui)?;
        Ok(gave_up)
    }

    /// What was clicked that the app has to do.
    pub fn take(&mut self) -> Option<Want> {
        self.want.take()
    }

    /// Another one is on show.
    fn shown(&mut self, ui: &Ui) -> Result<()> {
        (self.spot, self.drag) = (None, None);
        self.roll.jump(ui, 0.0)?;
        self.settle(ui)?;
        if self.form == Form::Expanded {
            if let Some(e) = self.deck.entry() {
                plugins::look(&e.is.id);
            }
            if ui.motion {
                self.head.pulse(ui)?;
                self.pieces.iter().flatten().try_for_each(|p| p.pulse(ui))?;
            }
        }
        Ok(())
    }

    fn settle(&mut self, ui: &Ui) -> Result<()> {
        self.stale = true;
        self.draw(ui)
    }

    /// Works out where everything is.
    fn measure(&mut self, ui: &Ui) -> Result<()> {
        if !std::mem::take(&mut self.stale) {
            return Ok(());
        }
        let Some(e) = self.deck.entry() else {
            self.plan = Plan { tall: PILL, ..Plan::default() };
            return Ok(());
        };
        let wide = self.width - PAD * 2.0;
        let mut need = Need { width: self.width, now: self.deck.at().unwrap_or(0), ..Need::default() };
        for e in &self.deck.all {
            need.names.push(ui.text.width(&e.is.name, NAME)?.ceil());
        }
        if let Some(why) = wrong(e) {
            need.alarm = ui.text.height(&why, WRONG, wide - plan::ALARM * 2.0 - 24.0)?.ceil();
        }
        if let Some(card) = &e.card {
            (need.text, need.lines, need.progress) = (!card.text.is_empty(), card.lines.len(), card.progress >= 0.0);
            if !card.long.is_empty() {
                need.long = ui.text.height(&card.long, BODY, wide)?;
            }
            for control in &card.controls {
                need.controls.push(match control {
                    Control::Set { label, kind: Kind::Choice(options), .. } => {
                        let mut wish = vec![];
                        for o in options {
                            wish.push(ui.text.width(&o.1, OPTION)?.ceil() + 26.0);
                        }
                        plan::Shape::Choice(!label.is_empty(), wish)
                    }
                    Control::Set { label, kind: Kind::Number(..), .. } => plan::Shape::Slide(!label.is_empty()),
                    Control::Set { .. } => plan::Shape::Switch,
                    Control::Values(all) => plan::Shape::Tiles(all.len()),
                    Control::List(all) => plan::Shape::List(all.len()),
                });
            }
        }
        for (_, says) in buttons(e) {
            need.buttons.push((ui.text.width(&says, style(14.5, 620.0, Align::Left))?.ceil() + 30.0).max(64.0));
        }
        self.plan = plan(&need);
        Ok(())
    }

    /// The number a slider is at, also while it is held.
    fn number(&self, e: &Entry, id: &str, now: &Value) -> u32 {
        let held = self.drag.as_ref().filter(|d| d.id == id).map(|d| d.now);
        held.unwrap_or_else(|| e.value(id, now).as_u64().unwrap_or(0) as u32)
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        if self.form == Form::Expanded {
            self.measure(ui)?;
            return self.draw_page(ui);
        }
        // Closed there is room for one of them.
        let Some(card) = self.shut().and_then(|e| e.card.as_ref()) else { return Ok(()) };
        let (glyph, tint) = (glyph(&card.icon), tint(card));
        let logo = card.logo.as_ref().filter(|_| card.icon.is_empty());
        if self.form == Form::Compact {
            return self.pill.redraw(ui, |c| {
                let at = (PILL / 2.0 + 1.0, PILL / 2.0);
                match logo {
                    Some(logo) => parts::logo(ui, c, logo, at, 22.0)?,
                    None => tinted(c, glyph, at, 20.0, mark(card), 1.0)?,
                }
                let right = if !card.badge.is_empty() {
                    let bw = c.text.width(&card.badge, style(12.0, 700.0, Align::Right))? + 6.0;
                    let bx = COMPACT - 10.0 - bw;
                    c.text.draw(c.dc, &card.badge, style(12.0, 700.0, Align::Right), (bx, 0.0, bw, PILL), &c.color(tint, 0.95)?)?;
                    bx - 8.0
                } else {
                    COMPACT - 20.0
                };
                let area = (PILL + 4.0, 0.0, (right - (PILL + 4.0)).max(20.0), PILL);
                c.text.draw(c.dc, &card.bar, style(14.0, 600.0, Align::Left), area, &c.white(0.95)?)
            });
        }
        self.bubble.redraw(ui, |c| {
            let middle = (PILL / 2.0, PILL / 2.0);
            if let Some(logo) = logo {
                return parts::logo(ui, c, logo, middle, 24.0);
            }
            parts::tile(c, glyph, middle, 24.0)
        })
    }

    fn draw_page(&mut self, ui: &Ui) -> Result<()> {
        let Some(e) = self.deck.entry() else { return Ok(()) };
        let size = (self.width, self.plan.tall);
        if size != self.size {
            self.size = size;
            self.card.resize(ui, size)?;
            self.head.resize(ui, (size.0, HEADING))?;
            self.card.visual.SetOffset(ui.v3((self.from, 0.0)))?;
        }
        let p = &self.plan;
        self.strip.lay(ui, p, &self.deck)?;
        let faint = if e.old() { FAINT } else { 1.0 };
        let waits = !e.heard && e.trouble.is_none();
        let works = e.works(Instant::now()).map(String::from);
        // The heading, which never scrolls away. So no card passes for one of the island's own.
        self.head.redraw(ui, |c| {
            let mut name = format!("{} \u{b7} {}", tr("Plugin"), e.is.name);
            let aged = !e.is.stays && crate::sources::ai::now() - e.at >= AGED;
            if e.card.is_some() && (e.old() || aged) {
                name = format!("{name} \u{b7} {}", super::moment(e.at));
            }
            let empty = Card::default();
            let card = e.card.as_ref().unwrap_or(&empty);
            let tint = tint(card);
            let badge = if card.badge.is_empty() { 0.0 } else { 96.0 };
            c.text.draw(c.dc, &name, style(12.0, 560.0, Align::Left), (PAD, 0.0, p.name.2 - badge, p.name.3), &c.white(0.55)?)?;
            if badge > 0.0 {
                c.text.draw(c.dc, &card.badge, style(12.5, 700.0, Align::Right), (PAD + p.name.2 - 90.0, 0.0, 90.0, p.name.3), &c.color(tint, 0.95 * faint)?)?;
            }
            let (mut x, y) = (PAD, p.title.1 - HEAD);
            if !card.icon.is_empty() {
                // How things are, before the words.
                tinted(c, glyph(&card.icon), (x + 9.0, y + p.title.3 / 2.0), 18.0, mark(card), faint)?;
                x += 24.0;
            }
            let title = match &e.card {
                Some(card) => card.title.as_str(),
                None if waits => tr("Starting\u{2026}"),
                None if e.failed() => &e.is.name,
                None => tr("Nothing right now"),
            };
            let quiet = if e.card.is_some() { faint } else { 0.6 };
            c.text.draw(c.dc, title, style(16.0, 620.0, Align::Left), (x, y, PAD + p.title.2 - x - 26.0, p.title.3), &c.white(quiet)?)
        })?;
        self.roll.lay(ui, p.body, p.long, 0.0)?;
        // The buttons, and the two at the top.
        let id = e.is.id.as_str();
        let pinned = self.pins.iter().any(|p| p == id);
        let mut keys = vec![];
        for (what, area, icon) in [("pin", p.tools[0], if pinned { &icons::PIN } else { &icons::PIN_LINE }), ("gear", p.tools[1], &icons::GEAR)] {
            let tint = (what == "pin" && pinned).then_some(BLUE);
            keys.push(Key { icon: Some(icon), tint, alpha: 0.85, ..Key::word(key(what), area, "") });
        }
        let mut ring = (waits || works.is_some()).then_some((size.0 - PAD - 9.0, p.title.1 + p.title.3 / 2.0));
        for ((what, says), area) in buttons(e).into_iter().zip(&p.buttons) {
            let own = self.key_of(e, what);
            // The ring takes the place of the words.
            let busy = works.as_deref().is_some_and(|w| w == own);
            if busy {
                ring = Some((area.0 + area.2 / 2.0, area.1 + area.3 / 2.0));
            }
            keys.push(Key { alpha: 0.95, ..Key::word(key((id, &own)), *area, if busy { "" } else { &says }) });
        }
        let put = self.card.visual.cast()?;
        self.keys.lay(ui, &put, self.from, &keys)?;
        self.turn_ring(ui, ring)?;
        self.lay_parts(ui)?;
        self.lay_pieces(ui, true)
    }

    /// What a button is called, for the plugin and to tell it from the others.
    fn key_of(&self, e: &Entry, what: Button) -> String {
        match what {
            // No program can name one of its own like that.
            Button::Again => "\0again".into(),
            Button::Own(n) => e.card.as_ref().and_then(|c| c.actions.get(n)).map(|a| a.id.clone()).unwrap_or_default(),
        }
    }

    fn turn_ring(&mut self, ui: &Ui, at: Option<(f32, f32)>) -> Result<()> {
        if self.ring_at == at {
            return Ok(());
        }
        let all = self.card.visual.cast::<ContainerVisual>()?.Children()?;
        if self.ring_at.is_some() {
            all.Remove(&self.ring.visual)?;
        }
        self.ring_at = at;
        let Some((x, y)) = at else {
            self.ring.visual.StopAnimation(&"RotationAngleInDegrees".into())?;
            return self.ring.visual.SetOpacity(0.0);
        };
        all.InsertAtTop(&self.ring.visual)?;
        ui.put(&self.ring.visual, ui.v3((x - 10.0, y - 10.0)))?;
        self.ring.look(ui, 1.0, 0.0, 1.0, 120)?;
        if ui.motion { spin(ui, &self.ring.visual.cast()?, 900) } else { Ok(()) }
    }

    /// Brings switches, sliders and the glass on what is chosen in line with the card.
    fn lay_parts(&mut self, ui: &Ui) -> Result<()> {
        let mut old = std::mem::take(&mut self.parts);
        let Some(e) = self.deck.entry() else { return Ok(()) };
        let faint = if e.old() { FAINT } else { 1.0 };
        self.below.SetOpacity(faint)?;
        self.above.SetOpacity(faint)?;
        let mut all = vec![];
        for (control, spot) in e.card.iter().flat_map(|c| &c.controls).zip(&self.plan.controls) {
            let Control::Set { id, kind, now, .. } = control else { continue };
            let name = format!("{}\0{id}", e.is.id);
            let was = old.iter().position(|o| o.0 == name).map(|at| old.swap_remove(at).1);
            let now_is = e.value(id, now);
            let part = match (kind, spot) {
                (Kind::Choice(options), Spot::Choice { options: areas, .. }) => {
                    let at = options.iter().position(|o| *now_is == o.0).and_then(|n| areas.get(n));
                    let t = match was {
                        Some(Part::Choice(t)) => t,
                        other => {
                            self.remove(other)?;
                            Thumb::new(ui, &self.below, false)?
                        }
                    };
                    t.go(ui, at.map(|a| (a.0 + 2.0, a.1 + 2.0, a.2 - 4.0, a.3 - 4.0)))?;
                    Part::Choice(t)
                }
                (Kind::Number(from, to, _), Spot::Slide { track, .. }) => {
                    let part = (self.number(e, id, now).saturating_sub(*from)) as f32 / (to - from).max(1) as f32;
                    let mut s = match was {
                        Some(Part::Slide(s)) => s,
                        other => {
                            self.remove(other)?;
                            Slider::new(ui, &self.above, track.2, part, true, None)?
                        }
                    };
                    s.root.SetOffset(ui.v3((track.0, track.1 + (track.3 - KNOB.1) / 2.0)))?;
                    s.resize(ui, track.2)?;
                    s.set(ui, part, self.drag.as_ref().is_some_and(|d| d.id == *id))?;
                    Part::Slide(s)
                }
                (Kind::Switch, Spot::Switch { toggle, .. }) => {
                    let on = *now_is == true;
                    let mut s = match was {
                        Some(Part::Switch(s)) => s,
                        other => {
                            self.remove(other)?;
                            Switch::new(ui, &self.above, on, None)?
                        }
                    };
                    s.root.SetOffset(ui.v3((toggle.0, toggle.1)))?;
                    s.turn(ui, on)?;
                    Part::Switch(s)
                }
                _ => continue,
            };
            all.push((name, part));
        }
        for (_, part) in old {
            self.remove(Some(part))?;
        }
        self.parts = all;
        Ok(())
    }

    fn remove(&self, part: Option<Part>) -> Result<()> {
        match part {
            Some(Part::Choice(t)) => self.below.Children()?.Remove(&t.root),
            Some(Part::Slide(s)) => self.above.Children()?.Remove(&s.root),
            Some(Part::Switch(s)) => self.above.Children()?.Remove(&s.root),
            None => Ok(()),
        }
    }

    /// The pieces of the card that are seen until it rests. The others take no memory.
    fn lay_pieces(&mut self, ui: &Ui, anew: bool) -> Result<()> {
        let mut pieces = std::mem::take(&mut self.pieces);
        let long = self.plan.long;
        let count = if self.form == Form::Expanded { (long / PIECE).ceil() as usize } else { 0 };
        for gone in pieces.drain(count.min(pieces.len())..).flatten() {
            self.paper.Children()?.Remove(&gone.visual)?;
        }
        pieces.resize_with(count, || None);
        let seen = in_sight(self.roll.span(), count);
        for (n, piece) in pieces.iter_mut().enumerate() {
            if !seen.contains(&n) {
                if let Some(gone) = piece.take() {
                    self.paper.Children()?.Remove(&gone.visual)?;
                }
                continue;
            }
            let new = piece.is_none();
            if !new && !anew {
                continue;
            }
            let top = n as f32 * PIECE;
            // Whole pixels, or it is squeezed into them, sideways too.
            let whole = |v: f32| (v * ui.scale).ceil() / ui.scale;
            let size = (whole(self.width), whole((long - top).min(PIECE)));
            let layer = match piece {
                Some(layer) => layer,
                None => {
                    let layer = ui.layer((1.0, 1.0), |_| Ok(()))?;
                    self.paper.Children()?.InsertAtTop(&layer.visual)?;
                    ui.put(&layer.visual, ui.v3((0.0, top)))?;
                    at_rest(ui, &layer)?;
                    piece.insert(layer)
                }
            };
            layer.resize(ui, size)?;
            layer.redraw_from(ui, (0.0, top), |c| self.paint(c))?;
        }
        self.pieces = pieces;
        Ok(())
    }

    /// All of the card that scrolls, from its top.
    fn paint(&self, c: &Canvas) -> Result<()> {
        let Some(e) = self.deck.entry() else { return Ok(()) };
        let p = &self.plan;
        if let (Some(a), Some(why)) = (p.alarm, wrong(e)) {
            c.card(a, 11.0, &c.color(ORANGE, 0.16)?);
            tinted(c, &icons::ALERT, (a.0 + plan::ALARM + 7.0, a.1 + plan::ALARM + 9.0), 16.0, ORANGE, 1.0)?;
            c.text.wrap(c.dc, &why, WRONG, (a.0 + plan::ALARM + 24.0, a.1 + plan::ALARM, a.2 - plan::ALARM * 2.0 - 24.0, a.3 - plan::ALARM * 2.0 + 2.0), &c.white(0.92)?)?;
        }
        let Some(card) = &e.card else { return Ok(()) };
        let faint = if e.old() { FAINT } else { 1.0 };
        let tint = tint(card);
        // In a theme as light as paper, what is written has to be dark.
        let ink = if on_paper() { (tint.0 * 0.5, tint.1 * 0.5, tint.2 * 0.5) } else { tint };
        if let Some(area) = p.text {
            c.text.draw(c.dc, &card.text, style(14.0, 500.0, Align::Left), area, &c.color(ink, faint)?)?;
        }
        for (line, area) in card.lines.iter().zip(&p.lines) {
            c.text.draw(c.dc, line, style(13.0, 480.0, Align::Left), *area, &c.white(0.66 * faint)?)?;
        }
        for (control, spot) in card.controls.iter().zip(&p.controls) {
            self.paint_control(c, e, control, spot, (tint, faint))?;
        }
        if let Some(area) = p.progress {
            // The number is at its end, not above it, where the text is.
            let long = area.2 - 44.0;
            c.pill((area.0, area.1 + 1.0, long, 6.0), &c.white(0.12)?);
            c.pill((area.0, area.1 + 1.0, (long * card.progress).max(6.0), 6.0), &c.color(tint, 0.9 * faint)?);
            let part = format!("{}%", (card.progress * 100.0).round() as i32);
            c.text.draw(c.dc, &part, style(11.0, 700.0, Align::Right), (area.0 + area.2 - 40.0, area.1 - 3.0, 40.0, 14.0), &c.white(0.72 * faint)?)?;
        }
        match p.words {
            Some(area) => c.text.page(c.dc, &card.long, BODY, area, 0.0, &c.white(0.88 * faint)?),
            None => Ok(()),
        }
    }

    fn paint_control(&self, c: &Canvas, e: &Entry, control: &Control, spot: &Spot, (tint, faint): (Rgb, f32)) -> Result<()> {
        let label = |text: &str, area: Area| c.text.draw(c.dc, text, c.text.fit(text, LABEL, area.2)?, area, &c.white(0.82 * faint)?);
        match (control, spot) {
            (Control::Set { id, label: says, kind: Kind::Choice(options), now }, Spot::Choice { label: at, track, options: areas }) => {
                at.map_or(Ok(()), |a| label(says, a))?;
                c.card(*track, 14.0, &c.white(0.09)?);
                for ((id_of, says), a) in options.iter().zip(areas) {
                    let on = *e.value(id, now) == *id_of;
                    let room = a.2 - 10.0;
                    c.text.draw(c.dc, says, c.text.fit(says, OPTION, room)?, (a.0 + 5.0, a.1, room, a.3), &c.white(if on { 1.0 } else { 0.62 } * faint)?)?;
                }
                Ok(())
            }
            (Control::Set { id, label: says, kind: Kind::Number(_, _, unit), now }, Spot::Slide { label: at, track, value }) => {
                at.map_or(Ok(()), |a| label(says, a))?;
                c.pill((track.0, track.1 + (track.3 - TRACK) / 2.0, track.2, TRACK), &c.white(0.2 * faint)?);
                let says = format!("{}{unit}", self.number(e, id, now));
                c.text.draw(c.dc, &says, c.text.fit(&says, style(13.0, 620.0, Align::Right), value.2 - 6.0)?, *value, &c.white(0.92 * faint)?)
            }
            (Control::Set { label: says, .. }, Spot::Switch { label: at, toggle, .. }) => {
                label(says, *at)?;
                c.pill((toggle.0, toggle.1, SWITCH.0, SWITCH.1), &c.white(0.2 * faint)?);
                Ok(())
            }
            (Control::Values(all), Spot::Tiles(areas)) => {
                for (tile, a) in all.iter().zip(areas) {
                    c.card(*a, 11.0, &c.white(0.07)?);
                    let inner = a.2 - 18.0;
                    c.text.draw(c.dc, &tile.label, style(11.0, 560.0, Align::Left), (a.0 + 9.0, a.1 + 5.0, inner, 14.0), &c.white(0.58 * faint)?)?;
                    let look = c.text.fit(&tile.value, style(15.5, 640.0, Align::Left), inner)?;
                    c.text.draw(c.dc, &tile.value, look, (a.0 + 9.0, a.1 + 18.0, inner, 20.0), &c.white(0.96 * faint)?)?;
                    if tile.part >= 0.0 {
                        c.pill((a.0 + 9.0, a.1 + a.3 - 6.0, inner, 3.0), &c.white(0.14)?);
                        c.pill((a.0 + 9.0, a.1 + a.3 - 6.0, (inner * tile.part).max(3.0), 3.0), &c.color(tint, 0.95 * faint)?);
                    }
                }
                Ok(())
            }
            (Control::List(rows), Spot::List(areas)) => {
                for (row, a) in rows.iter().zip(areas) {
                    let (mut x, end) = (a.0 + 8.0, a.0 + a.2 - 8.0);
                    if !row.icon.is_empty() {
                        tinted(c, glyph(&row.icon), (x + 8.0, a.1 + a.3 / 2.0), 16.0, tint, 0.95 * faint)?;
                        x += 24.0;
                    }
                    let look = style(12.0, 540.0, Align::Right);
                    let note = if row.note.is_empty() { 0.0 } else { (c.text.width(&row.note, look)? + 4.0).min(a.2 * 0.4) };
                    c.text.draw(c.dc, &row.text, LABEL, (x, a.1, end - note - x - if note > 0.0 { 8.0 } else { 0.0 }, a.3), &c.white(0.9 * faint)?)?;
                    if note > 0.0 {
                        c.text.draw(c.dc, &row.note, look, (end - note, a.1, note, a.3), &c.white(0.55 * faint)?)?;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// What is at this place of the page and can be used now, and where that is.
    fn hit(&self, x: f32, y: f32) -> Option<(Hit, Area, f32)> {
        let e = self.deck.entry()?;
        let p = &self.plan;
        for (what, area) in [(Hit::Pin, p.tools[0]), (Hit::Gear, p.tools[1])] {
            if inside(area, x, y) {
                return Some((what, area, f32::MAX));
            }
        }
        if let Some((n, area)) = (0..p.cells.len()).filter_map(|n| Some((n, p.logo(n)?))).find(|l| inside(l.1, x, y)) {
            return Some((Hit::Logo(n), area, 13.0));
        }
        // One thing at a time. A control can be moved on, as only its last value counts.
        let free = e.busy.is_none();
        if let Some(((what, _), area)) = buttons(e).into_iter().zip(&p.buttons).find(|b| inside(*b.1, x, y)).filter(|_| free) {
            let what = match what { Button::Again => Hit::Again, Button::Own(n) => Hit::Button(n) };
            return Some((what, *area, f32::MAX));
        }
        if !inside(p.body, x, y) {
            return None;
        }
        let down = self.roll.now();
        let at = |a: Area| p.seen(a, down).filter(|a| inside(*a, x, y));
        for (n, (control, spot)) in e.card.as_ref()?.controls.iter().zip(&p.controls).enumerate() {
            match (control, spot) {
                (_, Spot::Choice { options, .. }) => {
                    if let Some((i, a)) = options.iter().enumerate().find_map(|(i, a)| Some((i, at(*a)?))) {
                        return Some((Hit::Choice(n, i), a, 13.0));
                    }
                }
                (_, Spot::Slide { track, .. }) => {
                    if let Some(a) = at((track.0 - 6.0, track.1, track.2 + 12.0, track.3)) {
                        return Some((Hit::Slide(n), a, f32::MAX));
                    }
                }
                (_, Spot::Switch { all, .. }) => {
                    if let Some(a) = at(*all) {
                        return Some((Hit::Switch(n), a, 12.0));
                    }
                }
                (Control::List(rows), Spot::List(areas)) => {
                    let used = |i: &usize| rows.get(*i).is_some_and(|r| !r.url.is_empty() || !r.id.is_empty() && free);
                    if let Some((i, a)) = areas.iter().enumerate().find_map(|(i, a)| Some((i, at(*a)?))).filter(|r| used(&r.0)) {
                        return Some((Hit::Row(n, i), a, 11.0));
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn control(&self, at: usize) -> Option<&Control> {
        self.deck.entry()?.card.as_ref()?.controls.get(at)
    }

    /// Tells one that can be pressed from what may take its place.
    fn name_of(&self, on: &Hit) -> Option<u64> {
        let e = self.deck.entry()?;
        let id = e.is.id.as_str();
        let control = |n: usize| match self.control(n) {
            Some(Control::Set { id, .. }) => id.clone(),
            _ => n.to_string(),
        };
        Some(match on {
            Hit::Pin => key("pin"),
            Hit::Gear => key("gear"),
            Hit::Logo(n) => key(("logo", &self.deck.all.get(*n)?.is.id)),
            Hit::Again => key((id, &self.key_of(e, Button::Again))),
            Hit::Button(n) => key((id, &self.key_of(e, Button::Own(*n)))),
            Hit::Choice(n, i) => {
                let Some(Control::Set { kind: Kind::Choice(all), .. }) = self.control(*n) else { return None };
                key((id, "choice", control(*n), &all.get(*i)?.0))
            }
            Hit::Row(n, i) => {
                let Some(Control::List(rows)) = self.control(*n) else { return None };
                let row = rows.get(*i)?;
                key((id, "row", *n, *i, &row.id, &row.url))
            }
            Hit::Switch(n) => key((id, "switch", control(*n))),
            Hit::Slide(n) => key((id, "slide", control(*n))),
        })
    }

    /// Does what was pressed.
    fn used(&mut self, ui: &Ui, on: Hit, x: f32) -> Result<()> {
        let Some(e) = self.deck.entry() else { return Ok(()) };
        let id = e.is.id.clone();
        match on {
            Hit::Logo(n) => {
                let other = self.deck.all.get(n).map(|e| e.is.id.clone());
                return other.map_or(Ok(()), |other| self.show(ui, &other));
            }
            Hit::Pin => self.want = Some(Want::Pin(id)),
            Hit::Gear => self.want = Some(Want::Settings(id)),
            Hit::Again => {
                if self.deck.use_it("\0again", Instant::now()) {
                    plugins::retry(&id);
                    return self.settle(ui);
                }
            }
            Hit::Button(n) => {
                let Some(action) = e.card.as_ref().and_then(|c| c.actions.get(n)).cloned() else { return Ok(()) };
                return self.act(ui, &id, &action.id, &action.url);
            }
            Hit::Row(n, i) => {
                let Some(Control::List(rows)) = self.control(n) else { return Ok(()) };
                let Some(row) = rows.get(i).cloned() else { return Ok(()) };
                return self.act(ui, &id, &row.id, &row.url);
            }
            Hit::Choice(n, i) => {
                let Some(Control::Set { id: what, kind: Kind::Choice(all), now, .. }) = self.control(n) else { return Ok(()) };
                let Some(to) = all.get(i).map(|o| json!(o.0)).filter(|to| e.value(what, now) != to) else { return Ok(()) };
                let what = what.clone();
                return self.set(ui, &id, &what, to);
            }
            Hit::Switch(n) => {
                let Some(Control::Set { id: what, now, .. }) = self.control(n) else { return Ok(()) };
                let (what, to) = (what.clone(), json!(*e.value(what, now) != true));
                return self.set(ui, &id, &what, to);
            }
            Hit::Slide(n) => {
                let (Some(Control::Set { id: what, kind: Kind::Number(from, to, _), now, .. }), Some(Spot::Slide { track, .. })) = (self.control(n), self.plan.controls.get(n)) else {
                    return Ok(());
                };
                let now = self.number(e, what, now);
                let drag = Drag { id: what.clone(), track: *track, range: (*from, *to), now };
                self.drag = Some(drag);
                self.hold(ui, true)?;
                return self.slide(ui, x);
            }
        }
        Ok(())
    }

    /// A button or a row, which opens a page of the web or is for the program.
    fn act(&mut self, ui: &Ui, id: &str, action: &str, url: &str) -> Result<()> {
        if !url.is_empty() {
            crate::launch::web(url);
            return Ok(());
        }
        // That one leads to the window, where nothing has to be waited for.
        if action != "settings" && !self.deck.use_it(action, Instant::now()) {
            return Ok(());
        }
        plugins::click(id, action, None);
        self.settle(ui)
    }

    fn set(&mut self, ui: &Ui, id: &str, what: &str, to: Value) -> Result<()> {
        if self.deck.set(what, to.clone(), Instant::now()) {
            plugins::click(id, what, Some(to));
        }
        self.settle(ui)
    }

    /// The slider that is held goes with the finger.
    fn slide(&mut self, ui: &Ui, x: f32) -> Result<()> {
        let Some(d) = &mut self.drag else { return Ok(()) };
        let part = Slider::at(d.track.2, x - d.track.0);
        let now = d.range.0 + ((d.range.1 - d.range.0) as f32 * part).round() as u32;
        if std::mem::replace(&mut d.now, now) == now {
            return Ok(());
        }
        // One that stays on hears of it on the way.
        let what = d.id.clone();
        if let Some(e) = self.deck.entry().filter(|e| e.is.stays) {
            plugins::click(&e.is.id, &what, Some(json!(now)));
        }
        self.lay_parts(ui)?;
        self.lay_pieces(ui, true)
    }

    fn hold(&self, ui: &Ui, on: bool) -> Result<()> {
        let (Some(d), Some(e)) = (&self.drag, self.deck.entry()) else { return Ok(()) };
        let name = format!("{}\0{}", e.is.id, d.id);
        match self.parts.iter().find(|p| p.0 == name) {
            Some((_, Part::Slide(s))) => s.hold(ui, on),
            _ => Ok(()),
        }
    }

    /// It is let go, and that is what counts.
    fn drop_slider(&mut self, ui: &Ui) -> Result<()> {
        self.hold(ui, false)?;
        let Some(d) = self.drag.take() else { return Ok(()) };
        let Some(e) = self.deck.entry() else { return Ok(()) };
        let id = e.is.id.clone();
        let was = e.card.iter().flat_map(|c| &c.controls).find_map(|c| match c {
            Control::Set { id, now, .. } if *id == d.id => Some(e.value(id, now).clone()),
            _ => None,
        });
        if was.is_some_and(|was| was != d.now) { self.set(ui, &id, &d.id, json!(d.now)) } else { self.settle(ui) }
    }
}

/// There at once and in its full size, instead of growing into it.
fn at_rest(ui: &Ui, layer: &Layer) -> Result<()> {
    layer.look(ui, 1.0, 0.0, 1.0, 1)?;
    ui.put_zoom(&layer.visual, 1.0)
}

/// What a card says in a few letters.
fn short(card: &Card) -> String {
    if card.badge.is_empty() && card.progress >= 0.0 { format!("{}%", (card.progress * 100.0).round() as i32) } else { card.badge.clone() }
}

/// Which pieces are seen between these two heights.
fn in_sight((from, to): (f32, f32), count: usize) -> Range<usize> {
    let first = (from.max(0.0) / PIECE) as usize;
    first.min(count)..((to / PIECE).ceil().max(0.0) as usize).min(count)
}

impl Activity for Plugins {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.keys.repaint();
        self.roll.repaint();
        self.strip.tabs.iter_mut().for_each(|t| t.face = None);
        self.settle(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.width, self.plan.tall.max(PILL)) } else { (COMPACT, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        let (was, is) = (self.form == Form::Expanded, form == Form::Expanded);
        self.form = form;
        if is && !was {
            if let Some(e) = self.deck.entry() {
                plugins::look(&e.is.id);
            }
            self.stale = true;
        } else if was && !is {
            // It keeps no pictures while nobody sees them.
            self.lay_pieces(ui, false)?;
            self.turn_ring(ui, None)?;
            self.roll.jump(ui, 0.0)?;
            self.deck.forget();
            (self.spot, self.drag) = (None, None);
        }
        self.draw(ui)?;
        self.pill.show(ui, form == Form::Compact)?;
        self.card.show(ui, is)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if (self.from, self.width) != (col.from, col.width) {
            (self.from, self.width) = (col.from, col.width);
            self.bead.based(col.from);
            // Laid out at its new place next.
            (self.size, self.stale) = ((0.0, 0.0), true);
        }
        self.measure(ui)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn bead(&self) -> Option<&Bead> {
        Some(&self.bead)
    }

    fn target(&self, x: f32, y: f32) -> Option<Target> {
        let (on, area, round) = self.hit(x, y)?;
        // A slider goes with the finger, and all else counts when it is let go.
        Some(Target { area, round, key: self.name_of(&on)?, own: matches!(on, Hit::Slide(_)) })
    }

    fn bead_for(&self, target: &Target) -> Option<&Bead> {
        if target.own { None } else { self.keys.get(target.key).or(Some(&self.bead)) }
    }

    fn rolls(&self) -> bool {
        self.roll.moves()
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        match what {
            Pointer::Down => {
                self.spot = None;
                if let Some((on, ..)) = self.hit(x, y) {
                    self.used(ui, on, x)?;
                    return Ok(true);
                }
                // Everywhere else it can be dragged, or clicked if the card is a link.
                self.spot = self.deck.entry().map(|e| (e.is.id.clone(), x, y));
                Ok(false)
            }
            Pointer::Move => {
                self.slide(ui, x)?;
                Ok(self.drag.is_some())
            }
            Pointer::Up if self.drag.is_some() => {
                self.drop_slider(ui)?;
                Ok(true)
            }
            Pointer::Up => {
                let Some((id, from_x, from_y)) = self.spot.take() else { return Ok(false) };
                let still = (x - from_x).hypot(y - from_y) < STILL && from_y > HEAD;
                let card = self.deck.entry().filter(|e| still && e.is.id == id).and_then(|e| e.card.as_ref());
                let Some(card) = card.filter(|c| !c.url.is_empty()) else { return Ok(false) };
                crate::launch::web(&card.url);
                Ok(true)
            }
        }
    }

    fn scrolls_at(&self, x: f32, y: f32) -> bool {
        self.on_row.set(y < HEAD && x > 0.0);
        true
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        if self.on_row.get() {
            // The rest of a long swipe.
            if self.turned.is_some_and(|at| at.elapsed() < REST) {
                return Ok(true);
            }
            self.scrolled = if self.scrolled * by < 0.0 { by } else { self.scrolled + by };
            if self.scrolled.abs() >= TURN {
                self.scrolled = 0.0;
                if self.deck.turn(if by > 0.0 { 1 } else { -1 }) {
                    self.turned = Some(Instant::now());
                    self.shown(ui)?;
                }
            }
            // At either end it does nothing, rather than close the island.
            return Ok(true);
        }
        if self.drag.is_some() || !self.roll.wheel(ui, by * SPEED)? {
            return Ok(false);
        }
        self.lay_pieces(ui, false)?;
        Ok(true)
    }

    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dark_colour_is_made_visible() {
        let c = Card { tint: Some([0, 0, 0]), ..Default::default() };
        let (r, g, b) = tint(&c);
        assert!(r > 0.55 && g > 0.55 && b > 0.55);
        assert_eq!(tint(&Card::default()), SKY);
    }

    #[test]
    fn only_the_pieces_that_are_seen_are_drawn() {
        assert_eq!(in_sight((0.0, 200.0), 1), 0..1);
        assert_eq!(in_sight((0.0, 300.0), 12), 0..1);
        assert_eq!(in_sight((PIECE - 1.0, PIECE + 200.0), 12), 0..2);
        // On its way it needs all it passes.
        assert_eq!(in_sight((10.0, PIECE * 3.5), 12), 0..4);
        assert_eq!(in_sight((PIECE * 11.5, PIECE * 13.0), 12), 11..12);
        assert_eq!(in_sight((0.0, 200.0), 0), 0..0);
        // However long a text may be, few are kept.
        assert!(in_sight((9000.0, 9300.0), 100).len() <= 2);
    }

    #[test]
    fn a_plugin_in_trouble_can_be_tried_again() {
        let mut e = Entry { is: On { id: "p".into(), name: "P".into(), logo: None, stays: false }, card: None, heard: true, trouble: None, at: 0, busy: None, set: vec![] };
        let says = |e: &Entry| buttons(e).into_iter().map(|b| b.0).collect::<Vec<_>>();
        assert!(says(&e).is_empty());
        let action = plugins::Action { id: "go".into(), label: "Go".into(), url: String::new() };
        e.card = Some(Card { actions: vec![action], ..Default::default() });
        assert_eq!(says(&e), [Button::Own(0)]);
        for (trouble, again) in [(Trouble::Failed("x".into(), false), true), (Trouble::Silent, true), (Trouble::Refused("x".into()), false)] {
            e.trouble = Some(trouble);
            assert_eq!((says(&e).contains(&Button::Again), wrong(&e).is_some()), (again, true));
        }
    }
}
