//! What opens above the dock: a menu, pictures of windows, or the search. Its
//! window is only there while it is open.

mod bands;
pub mod day;
mod now;
pub mod piece;
pub mod power;
pub mod quick;
pub mod search;
pub mod start;

use crate::behind::Shot;
use crate::glass::{Glass, Look};
use crate::motion::{Layer, Rgb, Ui, CALM};
use crate::parts::{pixels, Round, Thumb};
use crate::render::text::{style, Align, Style};
use crate::render::Canvas;
use crate::scroll::finger;
use crate::slot::{Key, RED};
use crate::stage;
use bands::Bands;
pub use day::Day;
use power::Power;
pub use search::{Only, Search};
pub use start::{Shelf, Start};
use serde_json::Value;
use windows::core::{w, Interface, Result};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;

/// Room for the shadow around the pane, in DIPs.
const AROUND: f32 = 34.0;
const PAD: f32 = 6.0;
const ROW: f32 = 32.0;
const TEXT: Style = style(13.5, 500.0, Align::Left);
const NOTE: Style = style(11.5, 480.0, Align::Left);
/// Pictures of windows.
const TALL: f32 = 124.0;
const HEAD: f32 = 32.0;
const LETTER: Style = style(11.5, 560.0, Align::Center);

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Front(HWND),
    New,
    Keep,
    CloseAll,
    Mute(bool),
    /// An app leaves its group, by its id. Then all of them do.
    TakeOut(String),
    Split,
    /// An icon that Windows hides, by its text and its place among those with the same.
    Tray(String, usize),
    /// One of the settings, by its name.
    Turn(&'static str, bool),
    End,
    Empty,
    /// Something the shell can open.
    Open(String),
    /// The same with all rights, for which Windows asks.
    Admin(String),
    Find,
    Run,
    Desktop,
    /// The panels of Windows itself.
    Quick,
    Start,
    News,
    /// Something from Start gets a place in the dock, by its id and name.
    Pin(String, String),
    /// Shows the ways to leave.
    More,
    Power(Power),
    /// Types with this keyboard.
    Tongue(crate::tongue::Keyboard),
    Hide,
    /// Those of the dock, which Skylight shows.
    Settings,
    Quit,
    /// One that is away, by its id.
    App(String),
    /// All get a place again.
    Unfold,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub text: String,
    pub sign: char,
    pub act: Act,
    /// A line goes above it.
    pub apart: bool,
    /// The key that picks it.
    pub letter: Option<char>,
    /// It is what is in use now.
    pub on: bool,
    /// Instead of the sign.
    pub pic: Option<CompositionSurfaceBrush>,
}

pub fn row(text: &str, sign: char, act: Act) -> Row {
    Row { text: text.into(), sign, act, apart: false, letter: None, on: false, pic: None }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub kind: String,
    pub name: String,
    pub id: String,
}

pub enum Kind {
    Menu(Vec<Row>),
    /// Windows with their titles, and how wide each picture is.
    Shots(Vec<(HWND, String, f32)>),
    Search(Search),
    /// Icons with their names below. One that is apart goes below all of them.
    Grid(Vec<Row>),
    /// What came in, and the month.
    Day(Day),
}

/// A place in a grid of icons, and the picture in it.
const CELL: (f32, f32) = (88.0, 86.0);
const PICTURE: f32 = 44.0;
pub const TRAY: f32 = 26.0;
const NAMED: Style = style(12.0, 500.0, Align::Center);

/// How many stand beside each other.
fn columns(all: &[Row]) -> usize {
    let n = all.iter().filter(|r| !r.apart).count();
    (1..=5).find(|c| c * c >= n).unwrap_or(5).max(2)
}

/// Where each one is, and how large all of it gets.
fn cells(all: &[Row]) -> (Vec<(f32, f32, f32, f32)>, (f32, f32)) {
    let cols = columns(all);
    let n = all.iter().filter(|r| !r.apart).count();
    let wide = CELL.0 * cols as f32;
    let mut y = PAD + n.div_ceil(cols) as f32 * CELL.1;
    let boxes = all.iter().enumerate().map(|(i, r)| {
        if r.apart {
            y += ROW + if n > 0 { 9.0 } else { 0.0 };
            return (PAD, y - ROW, wide, ROW);
        }
        (PAD + (i % cols) as f32 * CELL.0, PAD + (i / cols) as f32 * CELL.1, CELL.0, CELL.1)
    }).collect();
    (boxes, (wide + PAD * 2.0, y + PAD))
}

/// Where an arrow key leads to from `at`, in a grid of `n` with `cols` beside each
/// other, of which the last `below` go over the whole width.
fn beside(at: Option<usize>, (x, y): (i32, i32), n: usize, cols: usize, below: usize) -> usize {
    let Some(at) = at else { return if y < 0 || x < 0 { n - 1 } else { 0 } };
    let grid = n - below;
    if x != 0 || at >= grid {
        return (at as i32 + x + y).rem_euclid(n as i32) as usize;
    }
    let to = at as i32 + y * cols as i32;
    match to {
        _ if to < 0 => if below > 0 { n - 1 } else { at },
        _ if (to as usize) < grid => to as usize,
        // The last row may be shorter.
        _ if at / cols < (grid - 1) / cols => grid - 1,
        _ if below > 0 => grid,
        _ => at,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Row(usize),
    /// The button that closes a window.
    Close(usize),
    Inside,
}

pub struct Panel {
    pub window: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    pub glass: Glass,
    body: Layer,
    pics: ContainerVisual,
    thumb: Thumb,
    /// The buttons of the search, and the one that is held with where that began.
    chips: Vec<Round>,
    held: Option<(usize, (f32, f32))>,
    pub kind: Kind,
    /// What it belongs to.
    pub key: Key,
    /// In DIPs.
    size: (f32, f32),
    /// Where the pane is on the screen, in pixels.
    pub area: RECT,
    origin: (i32, i32),
    scale: f32,
    pub sel: Option<usize>,
    boxes: Vec<(f32, f32, f32, f32)>,
    /// What scrolls in it, if something does.
    bands: Option<Bands>,
    thumbs: Vec<isize>,
    shot: Option<Shot>,
    look: Option<Look>,
    /// How far the wheel is on its way to another month.
    turned: f32,
    /// The colour of the words that scroll.
    inked: Option<Rgb>,
    pub shown: bool,
    /// Who had the keyboard before.
    pub before: Option<HWND>,
}

/// Where a pane of this size goes, which belongs to `x` and ends at `y`.
pub fn spot(scale: f32, (w, h): (f32, f32), (x, y): (f32, f32)) -> RECT {
    let (w, h, edge) = (w * scale, h * scale, 10.0 * scale);
    let left = (x - w / 2.0).min(stage::screen().0 as f32 - edge - w).max(edge).round() as i32;
    let top = (y - h).max(edge).round() as i32;
    RECT { left, top, right: left + w as i32, bottom: top + h as i32 }
}

impl Panel {
    /// Its middle goes to `x`, and its lower end to `y`, in pixels of the screen.
    pub fn open(ui: &Ui, kind: Kind, key: Key, (x, y): (f32, f32)) -> Result<Self> {
        let searching = matches!(kind, Kind::Search(_));
        let (size, most) = match &kind {
            Kind::Menu(rows) => {
                let wide = rows.iter().map(|r| ui.text.width(&r.text, TEXT).unwrap_or(0.0)).fold(120.0, f32::max).min(320.0);
                let high = rows.iter().map(|r| ROW + if r.apart { 9.0 } else { 0.0 }).sum::<f32>();
                let keys = if rows.iter().any(|r| r.letter.is_some() || r.on) { 26.0 } else { 0.0 };
                ((wide + 62.0 + keys, high + PAD * 2.0), None)
            }
            Kind::Shots(all) => {
                ((all.iter().map(|s| s.2 + 12.0).sum::<f32>() + PAD * 2.0, TALL + HEAD + 12.0 + PAD * 2.0), None)
            }
            Kind::Search(Search { start: Some(start), .. }) => ((search::WIDE, start.high), None),
            Kind::Search(_) => ((search::WIDE, search::FIELD), Some(search::most())),
            Kind::Day(d) => ((day::WIDE, d.high), None),
            Kind::Grid(all) => (cells(all).1, None),
        };
        let s = ui.scale;
        // The search has its own place, whatever is in the dock.
        let (left, top) = if most.is_some() { search::middle(stage::screen(), s) } else {
            let at = spot(s, size, (x, y));
            (at.left, at.top)
        };
        let around = (AROUND * s).round() as i32;
        let origin = (left - around, top - around);
        let whole = RECT {
            left: origin.0, top: origin.1,
            right: left + (size.0 * s) as i32 + around, bottom: top + (most.unwrap_or(size.1) * s) as i32 + around,
        };
        let window = stage::make("SkylightDockPanel", w!("Skylight Dock Panel"), WS_EX_NOREDIRECTIONBITMAP | match kind {
            Kind::Shots(_) => WS_EX_NOACTIVATE,
            _ => WINDOW_EX_STYLE(0),
        })?;
        stage::put(window, whole);
        // Below what Windows draws itself, which are the pictures of windows.
        let target = unsafe { ui.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, false)? };
        let root = ui.c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        root.SetOpacity(0.0)?;
        target.SetRoot(&root)?;
        let glass = if most.is_some() { Glass::new(ui, search::FIELD / 2.0, search::FIELD / 2.0) } else if searching || matches!(kind, Kind::Day(_)) { Glass::new(ui, 24.0, 24.0) } else { Glass::new(ui, 16.0, 20.0) }?;
        root.Children()?.InsertAtTop(&glass.root)?;
        let front = glass.front.clone();
        let thumb = Thumb::new(ui, if most.is_some() { 20.0 } else if searching || matches!(kind, Kind::Day(_)) { 14.0 } else { 10.0 })?;
        front.Children()?.InsertAtTop(&thumb.root)?;
        let body = ui.blank(size)?;
        body.show(ui, true)?;
        front.Children()?.InsertAtTop(&body.visual)?;
        let pics = ui.c.CreateContainerVisual()?;
        front.Children()?.InsertAtTop(&pics)?;
        let bands = match &kind {
            Kind::Search(Search { start: Some(s), .. }) => {
                let mut b = Bands::new(ui, search::shelf(s.high), AROUND)?;
                b.set(ui, s.heights())?;
                Some(b)
            }
            Kind::Day(d) => {
                let mut b = Bands::new(ui, d.view(), AROUND)?;
                b.set(ui, d.heights())?;
                Some(b)
            }
            _ => None,
        };
        if let Some(b) = &bands {
            front.Children()?.InsertAtTop(&b.root)?;
        }
        let mut chips = vec![];
        if searching {
            for ((_, sign), (x, y, w, h)) in Only::CHIPS.into_iter().zip(search::chips()) {
                let chip = Round::new(ui, (sign, 15.0), (AROUND + x, AROUND + y, w, h))?;
                front.Children()?.InsertAtTop(&chip.root)?;
                chips.push(chip);
            }
        }
        // Grows out of what it belongs to.
        root.SetCenterPoint(Vector3 {
            x: if most.is_some() { left as f32 + size.0 * s / 2.0 - origin.0 as f32 } else { x - origin.0 as f32 },
            y: if most.is_some() { around as f32 } else { y - origin.1 as f32 },
            z: 0.0,
        })?;
        // What is large comes from further.
        let from = if bands.is_some() { 0.8 } else { 0.9 };
        root.SetScale(Vector3 { x: from, y: from, z: 1.0 })?;
        let mut me = Self {
            window, _target: target, root, glass, body, pics, thumb, chips, held: None, kind, key, size, area: RECT::default(), origin, scale: s, sel: None,
            boxes: vec![], bands, thumbs: vec![], shot: None, look: None, turned: 0.0, inked: None, shown: false, before: None,
        };
        me.fit(ui, false)?;
        me.draw(ui)?;
        Ok(me)
    }

    fn fit(&mut self, ui: &Ui, moving: bool) -> Result<()> {
        let around = (AROUND * self.scale).round();
        let (w, h) = (self.size.0 * self.scale, self.size.1 * self.scale);
        let (x, y) = (self.origin.0 + around as i32, self.origin.1 + around as i32);
        self.area = RECT { left: x, top: y, right: x + w as i32, bottom: y + h as i32 };
        if moving {
            ui.spring(&self.glass.at, "H", h, CALM)
        } else {
            self.glass.place((around, around, w, h))
        }
    }

    /// What to look at for the glass: all of the space it may get.
    pub fn space(&self) -> RECT {
        let high = if matches!(self.kind, Kind::Search(Search { start: None, .. })) { search::most() } else { self.size.1 };
        RECT { bottom: self.area.top + (high * self.scale) as i32, ..self.area }
    }

    pub fn see(&mut self, ui: &Ui, shot: Option<Shot>, look: Look) -> Result<()> {
        // Larger glass is thicker, and there is more to read on it.
        let thick = Look { frost: 0.5 + 0.45 * look.frost, words: true, ..look };
        let flipped = self.glass.see(ui, shot.as_ref().map(|s| s.part(self.area)).as_ref(), self.origin, self.area, thick)?;
        (self.shot, self.look) = (shot, Some(look));
        if flipped {
            self.draw(ui)?;
        }
        self.show(ui)
    }

    /// Comes up once the glass has something to show, or soon after.
    pub fn show(&mut self, ui: &Ui) -> Result<()> {
        if std::mem::replace(&mut self.shown, true) {
            return Ok(());
        }
        let _ = unsafe { ShowWindow(self.window, SW_SHOWNOACTIVATE) };
        ui.ease(&self.root, "Opacity", 1.0, 110)?;
        ui.zoom(&self.root, 1.0, 0.82)?;
        if let Kind::Shots(all) = &self.kind {
            for (i, (window, ..)) in all.iter().enumerate() {
                let Ok(thumb) = (unsafe { DwmRegisterThumbnail(self.window, *window) }) else { continue };
                let (x, y, w, h) = self.boxes[i];
                let px = |v: f32| ((v + AROUND) * self.scale).round() as i32;
                let about = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY | DWM_TNP_OPACITY,
                    rcDestination: RECT { left: px(x + 6.0), top: px(y + HEAD), right: px(x + w - 6.0), bottom: px(y + h - 6.0) },
                    fVisible: true.into(),
                    opacity: 255,
                    ..Default::default()
                };
                let _ = unsafe { DwmUpdateThumbnailProperties(thumb, &about) };
                self.thumbs.push(thumb);
            }
        }
        Ok(())
    }

    fn ink(&self) -> Rgb {
        if self.glass.dark { (1.0, 1.0, 1.0) } else { (0.05, 0.05, 0.07) }
    }

    /// Where everything is that scrolls, with what is below it at its end.
    fn long(&self) -> Option<(Vec<search::Area>, Vec<search::Area>)> {
        let b = self.bands.as_ref()?;
        match &self.kind {
            Kind::Search(s) if s.resting() => s.start.as_ref().map(|t| (t.places(b.at.2), t.feet(search::WIDE).to_vec())),
            Kind::Day(d) => Some((d.places(), d.buttons().to_vec())),
            _ => None,
        }
    }

    /// Where all of it rests, as far as it is seen then.
    fn place(&mut self) {
        if let (Some((all, fixed)), Some(b)) = (self.long(), &self.bands) {
            self.boxes = all.into_iter().map(|a| b.seen(a, b.scroll.to())).chain(fixed).collect();
        }
    }

    /// The milliseconds until nothing scrolls any more.
    pub fn moves(&self) -> u32 {
        self.bands.as_ref().map_or(0, |b| b.scroll.left())
    }

    /// Lights up what came below the pointer.
    pub fn settle(&mut self, ui: &Ui, at: (i32, i32)) -> Result<()> {
        if self.long().is_none() || self.sel.is_some() {
            return Ok(());
        }
        self.sel = match self.hit(at) { Some(Hit::Row(i) | Hit::Close(i)) => Some(i), _ => None };
        self.light(ui, false)
    }

    /// Draws what scrolled into sight.
    fn fill(&mut self, ui: &Ui) -> Result<()> {
        let ink = self.ink();
        let Some(b) = &mut self.bands else { return Ok(()) };
        let wide = b.at.2;
        match &self.kind {
            Kind::Search(Search { start: Some(t), pics, .. }) => {
                b.fill(ui, |i, c| t.paint(ui, c, ink, i, wide, |id| pics.contains_key(id)), |i| pasted(t.pictures(i, wide), pics))
            }
            Kind::Day(d) => b.fill(ui, |i, c| d.paint_note(ui, c, ink, i), |i| {
                let at = (12.0, 14.0, day::PICTURE, day::PICTURE);
                pasted(d.notes.get(i).map(|n| (at, n.app.as_str())).into_iter().collect(), &d.pics)
            }),
            _ => Ok(()),
        }
    }

    /// The wheel. True if something else is in sight now.
    pub fn wheel(&mut self, ui: &Ui, at: (i32, i32), by: f32) -> Result<bool> {
        if self.long().is_none() {
            return Ok(false);
        }
        let y = (at.1 - self.area.top) as f32 / self.scale;
        if let (Kind::Day(d), Some(b)) = (&mut self.kind, &self.bands) {
            // Over the month it goes to the next one.
            if y > b.at.1 + b.at.3 {
                // A touchpad gets there in many small steps.
                self.turned = if self.turned * by < 0.0 { by } else { self.turned + by };
                let whole = self.turned.trunc();
                if whole != 0.0 {
                    self.turned -= whole;
                    d.turn(-whole as i32);
                    self.draw(ui)?;
                }
                return Ok(false);
            }
        }
        let Some(b) = &mut self.bands else { return Ok(false) };
        if !b.go(ui, b.scroll.to() - by * 92.0, finger(by))? {
            return Ok(false);
        }
        self.fill(ui)?;
        self.place();
        // What is below the pointer lights up once it rests there.
        self.sel = None;
        self.light(ui, false)?;
        Ok(true)
    }

    /// Other things are in Start, or came in.
    pub fn renew(&mut self, ui: &Ui) -> Result<()> {
        if let Some(b) = &mut self.bands {
            match &self.kind {
                Kind::Search(Search { start: Some(t), .. }) => b.set(ui, t.heights())?,
                Kind::Day(d) => b.set(ui, d.heights())?,
                _ => {}
            }
        }
        self.sel = None;
        self.draw(ui)
    }

    pub fn redraw(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        let (ink, size, sel) = (self.ink(), self.size, self.sel);
        let places = if let Kind::Search(s) = &self.kind { search::places(&s.found) } else { Default::default() };
        self.boxes = match &self.kind {
            Kind::Menu(rows) => {
                let mut y = PAD;
                rows.iter().map(|r| {
                    y += ROW + if r.apart { 9.0 } else { 0.0 };
                    (PAD, y - ROW, size.0 - PAD * 2.0, ROW)
                }).collect()
            }
            Kind::Shots(all) => {
                let mut x = PAD;
                all.iter().map(|s| {
                    x += s.2 + 12.0;
                    (x - s.2 - 12.0, PAD, s.2 + 12.0, TALL + HEAD + 6.0)
                }).collect()
            }
            Kind::Search(_) => places.boxes.clone(),
            Kind::Grid(all) => cells(all).0,
            Kind::Day(_) => vec![],
        };
        self.place();
        let (kind, boxes) = (&self.kind, &self.boxes);
        let paint = |c: &Canvas| -> Result<()> {
            let (full, soft, faint) = (c.color(ink, 0.95)?, c.color(ink, 0.5)?, c.color(ink, 0.16)?);
            match kind {
                Kind::Menu(rows) => {
                    for (r, (x, y, w, h)) in rows.iter().zip(boxes) {
                        if r.apart {
                            c.card((x + 10.0, y - 5.0, w - 20.0, 1.0), 0.0, &faint);
                        }
                        let brush = if r.act == Act::End { c.color(RED, 1.0)? } else { c.color(ink, 0.95)? };
                        if r.pic.is_none() {
                            ui.text.sign(c.dc, r.sign, 14.0, (x + 9.0, *y, 18.0, *h), &brush)?;
                        }
                        ui.text.draw(c.dc, &r.text, TEXT, (x + 36.0, *y, w - 46.0, *h), &brush)?;
                        let end = (x + w - 30.0, *y, 20.0, *h);
                        if r.on {
                            ui.text.sign(c.dc, '\u{e73e}', 13.0, end, &full)?;
                        } else if let Some(l) = r.letter {
                            ui.text.draw(c.dc, &l.to_string(), LETTER, end, &soft)?;
                        }
                    }
                }
                Kind::Shots(all) => {
                    for (i, ((_, title, _), (x, y, w, _))) in all.iter().zip(boxes).enumerate() {
                        let over = sel == Some(i);
                        ui.text.draw(c.dc, title, NOTE, (x + 9.0, *y, w - if over { 40.0 } else { 16.0 }, HEAD), &full)?;
                        if over {
                            ui.text.sign(c.dc, '\u{e8bb}', 9.5, (x + w - 30.0, y + 3.0, 26.0, 26.0), &full)?;
                        }
                    }
                }
                Kind::Grid(all) => {
                    for (r, (x, y, w, h)) in all.iter().zip(boxes) {
                        if r.apart {
                            if *y > PAD {
                                c.card((x + 10.0, y - 5.0, w - 20.0, 1.0), 0.0, &faint);
                            }
                            ui.text.sign(c.dc, r.sign, 14.0, (x + 9.0, *y, 18.0, *h), &full)?;
                            ui.text.draw(c.dc, &r.text, TEXT, (x + 36.0, *y, w - 46.0, *h), &full)?;
                            continue;
                        }
                        if r.pic.is_none() {
                            ui.text.sign(c.dc, r.sign, 30.0, (*x, y + 8.0, *w, PICTURE), &soft)?;
                        }
                        ui.text.draw(c.dc, &r.text, NAMED, (x + 5.0, y + 54.0, w - 10.0, 20.0), &full)?;
                        if r.on {
                            c.disc((x + w / 2.0, y + 79.0), 1.8, &full);
                        }
                    }
                }
                Kind::Search(s) => s.paint(ui, c, ink, sel, &places)?,
                Kind::Day(d) => d.paint(ui, c, ink)?,
            }
            Ok(())
        };
        let brush = &mut self.body;
        brush.redraw(ui, size, paint)?;
        let around = AROUND * self.scale;
        self.body.visual.SetOffset(Vector3 { x: around.round(), y: around.round(), z: 0.0 })?;
        self.pics.Children()?.RemoveAll()?;
        if let Kind::Menu(rows) = &self.kind {
            for (brush, (x, y, _, h)) in rows.iter().zip(&self.boxes).filter_map(|(r, b)| Some((r.pic.as_ref()?, b))) {
                let v = ui.c.CreateSpriteVisual()?;
                v.SetSize(ui.v2((20.0, 20.0)))?;
                v.SetOffset(ui.v3((AROUND + x + 8.0, AROUND + y + (h - 20.0) / 2.0)))?;
                v.SetBrush(brush)?;
                self.pics.Children()?.InsertAtTop(&v)?;
            }
        }
        if let Kind::Grid(rows) = &self.kind {
            // Those are made for the taskbar, and not sharp if they are larger.
            let side = if matches!(rows.first(), Some(Row { act: Act::Tray(..), .. })) { TRAY } else { PICTURE };
            for (brush, (x, y, w, _)) in rows.iter().zip(&self.boxes).filter_map(|(r, b)| Some((r.pic.as_ref()?, b))) {
                let v = ui.c.CreateSpriteVisual()?;
                v.SetSize(ui.v2((side, side)))?;
                v.SetOffset(ui.v3((AROUND + x + (w - side) / 2.0, AROUND + y + 8.0 + (PICTURE - side) / 2.0)))?;
                v.SetBrush(brush)?;
                self.pics.Children()?.InsertAtTop(&v)?;
            }
        }
        if let Some(b) = &mut self.bands {
            let resting = !matches!(&self.kind, Kind::Search(s) if !s.resting());
            b.root.SetIsVisible(resting)?;
            // The words may have another colour now.
            if self.inked != Some(ink) {
                b.forget()?;
                self.inked = Some(ink);
            }
        }
        self.fill(ui)?;
        if let Kind::Search(s) = &self.kind {
            for (f, at) in s.found.iter().zip(&self.boxes) {
                let (x, y, side, _) = search::picture(*at);
                let Some(brush) = s.pics.get(&f.id) else { continue };
                let v = ui.c.CreateSpriteVisual()?;
                v.SetSize(ui.v2((side, side)))?;
                v.SetOffset(ui.v3((AROUND + x, AROUND + y)))?;
                v.SetBrush(brush)?;
                self.pics.Children()?.InsertAtTop(&v)?;
            }
        }
        self.thumb.ink(ink)?;
        if let Kind::Search(s) = &self.kind {
            for (chip, (only, _)) in self.chips.iter_mut().zip(Only::CHIPS) {
                chip.dress(ui, ink, s.only == only)?;
            }
            if !s.resting() {
                return Ok(());
            }
        }
        self.light(ui, false)
    }

    /// Moves the thumb to what is selected.
    fn light(&mut self, ui: &Ui, moving: bool) -> Result<()> {
        let to = self.sel.and_then(|i| self.boxes.get(i)).filter(|b| b.3 > 0.0).map(|b| pixels(ui, AROUND, *b));
        self.thumb.go(ui, to, moving)
    }

    /// Where the pointer is, in DIPs from the corner of the window.
    fn within(&self, (x, y): (i32, i32)) -> (f32, f32) {
        ((x - self.origin.0) as f32 / self.scale, (y - self.origin.1) as f32 / self.scale)
    }

    /// The buttons light up below the pointer, and give way while they are held.
    pub fn over(&mut self, ui: &Ui, at: Option<(i32, i32)>) -> Result<()> {
        let to = at.map(|a| self.within(a));
        if let (Some((i, from)), Some(to)) = (self.held, to) {
            return self.chips[i].press(ui, from, to);
        }
        self.chips.iter_mut().try_for_each(|c| {
            let on = to.is_some_and(|t| c.holds(t, 0.0));
            c.hover(ui, on)
        })
    }

    /// True if a button was taken hold of.
    pub fn down(&mut self, ui: &Ui, at: (i32, i32)) -> Result<bool> {
        let at = self.within(at);
        self.held = self.chips.iter().position(|c| c.holds(at, 0.0)).map(|i| (i, at));
        if let Some((i, _)) = self.held {
            self.chips[i].press(ui, at, at)?;
        }
        Ok(self.held.is_some())
    }

    /// Lets go of the button. Which one, and whether it counts: far away means that
    /// one thought better of it.
    pub fn up(&mut self, ui: &Ui, at: (i32, i32)) -> Result<Option<(Only, bool)>> {
        let Some((i, _)) = self.held.take() else { return Ok(None) };
        self.chips[i].release(ui)?;
        let counts = self.chips[i].holds(self.within(at), 18.0);
        self.over(ui, Some(at))?;
        Ok(Some((Only::CHIPS[i].0, counts)))
    }

    /// A button answers to the keyboard as well.
    pub fn tap(&self, ui: &Ui, only: Only) -> Result<()> {
        let one = Only::CHIPS.iter().position(|c| c.0 == only).and_then(|i| self.chips.get(i));
        one.map_or(Ok(()), |c| c.tap(ui))
    }

    pub fn select(&mut self, ui: &Ui, to: Option<usize>) -> Result<()> {
        if self.sel == to {
            return Ok(());
        }
        self.sel = to;
        if !matches!(self.kind, Kind::Menu(_) | Kind::Grid(_)) && self.long().is_none() {
            self.draw(ui)?;
        }
        self.light(ui, true)
    }

    pub fn step(&mut self, ui: &Ui, by: i32) -> Result<()> {
        let n = self.boxes.len() as i32;
        if n == 0 {
            return Ok(());
        }
        let to = match self.sel { Some(i) => (i as i32 + by).rem_euclid(n), None if by > 0 => 0, None => n - 1 };
        self.select(ui, Some(to as usize))
    }

    /// The arrows go in all four ways among icons. False if there is only up and down.
    pub fn walk(&mut self, ui: &Ui, way: (i32, i32)) -> Result<bool> {
        if let Some((mut all, fixed)) = self.long() {
            // The buttons above what scrolls, or below it.
            let Some(b) = &self.bands else { return Ok(false) };
            let (tall, scrolls) = (b.tall(), all.len());
            all.extend(fixed.into_iter().map(|a| (a.0 - b.at.0, if a.1 < b.at.1 { a.1 - b.at.1 } else { tall + a.1 }, a.2, a.3)));
            if all.is_empty() {
                return Ok(true);
            }
            let to = start::nearest(&all, self.sel, way);
            if let (true, Some(b)) = (to < scrolls, &mut self.bands) {
                b.go(ui, b.reach(all[to]), false)?;
                self.fill(ui)?;
            }
            self.place();
            self.select(ui, Some(to))?;
            return Ok(true);
        }
        let Kind::Grid(all) = &self.kind else { return Ok(false) };
        if !all.is_empty() {
            let to = beside(self.sel, way, all.len(), columns(all), all.iter().filter(|r| r.apart).count());
            self.select(ui, Some(to))?;
        }
        Ok(true)
    }

    /// What is at a place on the screen.
    pub fn hit(&self, (x, y): (i32, i32)) -> Option<Hit> {
        if !stage::inside(&self.area, (x, y)) {
            return None;
        }
        let (x, y) = ((x - self.area.left) as f32 / self.scale, (y - self.area.top) as f32 / self.scale);
        // While it moves they are not yet where they will rest.
        let moving = if self.moves() > 0 { self.long().zip(self.bands.as_ref()) } else { None };
        let now: Option<Vec<_>> = moving.map(|((all, fixed), b)| all.into_iter().map(|a| b.seen(a, b.scroll.now())).chain(fixed).collect());
        let boxes = now.as_ref().unwrap_or(&self.boxes);
        let i = boxes.iter().position(|b| x >= b.0 && x < b.0 + b.2 && y >= b.1 && y < b.1 + b.3);
        Some(match (i, &self.kind) {
            (Some(i), Kind::Shots(_)) if y < self.boxes[i].1 + HEAD && x > self.boxes[i].0 + self.boxes[i].2 - 34.0 => Hit::Close(i),
            (Some(i), Kind::Day(d)) if i < d.notes.len() && self.bands.as_ref().is_some_and(|b| {
                let top = b.at.1 + d.places()[i].1 - b.scroll.now();
                day::on_cross(b.at.2, (x - b.at.0, y - top))
            }) => Hit::Close(i),
            (Some(i), _) => Hit::Row(i),
            _ => Hit::Inside,
        })
    }

    pub fn typed(&self) -> Option<String> {
        if let Kind::Search(s) = &self.kind { Some(s.text.iter().collect()) } else { None }
    }

    /// Changes what is typed.
    pub fn edit(&mut self, ui: &Ui, change: impl FnOnce(&mut Vec<char>, &mut usize)) -> Result<()> {
        let Kind::Search(s) = &mut self.kind else { return Ok(()) };
        change(&mut s.text, &mut s.caret);
        s.text.truncate(200);
        s.caret = s.caret.min(s.text.len());
        if s.start.is_some() && s.found.is_empty() {
            // It is not about the apps in Start any more.
            self.sel = None;
            self.light(ui, false)?;
        }
        self.draw(ui)
    }

    /// Shows what was found. Apps come first, and files when they are there.
    pub fn found(&mut self, ui: &Ui, v: &Value, files: bool) -> Result<()> {
        let Kind::Search(s) = &mut self.kind else { return Ok(()) };
        let read = |f: &Value| {
            let text = |w: &str| f[w].as_str().unwrap_or_default().to_string();
            Found { kind: text("kind"), name: text("name"), id: text("id") }
        };
        let new: Vec<Found> = v.as_array().into_iter().flatten().map(read).collect();
        if files {
            s.files = new;
        } else {
            s.quick = new;
        }
        self.sort(ui, files)
    }

    /// Shows only one kind, or everything again.
    pub fn only(&mut self, ui: &Ui, to: Only) -> Result<()> {
        let Kind::Search(s) = &mut self.kind else { return Ok(()) };
        s.only = if s.only == to { Only::All } else { to };
        self.sort(ui, false)
    }

    fn sort(&mut self, ui: &Ui, files: bool) -> Result<()> {
        let typed = self.typed().unwrap_or_default();
        let Kind::Search(s) = &mut self.kind else { return Ok(()) };
        let had = !s.found.is_empty();
        s.sort(crate::search::sum(&typed), !typed.trim().is_empty());
        let first = s.first();
        let high = self.size.1;
        if s.start.is_none() {
            self.size.1 = search::places(&s.found).high;
        }
        // Whoever moved on already keeps their place.
        if !files || self.sel.is_none() || !had {
            self.sel = first;
        }
        if self.size.1 != high {
            self.fit(ui, true)?;
            // The glass is another size now, with the same behind it.
            let shot = self.shot.take();
            if let Some(look) = self.look.filter(|l| shot.is_some() || l.flat()) {
                self.see(ui, shot, look)?;
            }
        }
        self.draw(ui)?;
        self.light(ui, had)
    }

    /// Nothing is typed, so there is nothing to find.
    pub fn clear(&mut self, ui: &Ui) -> Result<()> {
        if let Kind::Search(s) = &mut self.kind {
            (s.quick, s.files) = (vec![], vec![]);
        }
        self.sort(ui, false)
    }

    /// What still needs a picture.
    pub fn bare(&self) -> Vec<Found> {
        if let Kind::Grid(all) = &self.kind {
            let file = |r: &Row| match &r.act { Act::Open(id) if !r.apart && r.pic.is_none() => Some(Found { kind: "file".into(), name: r.text.clone(), id: id.clone() }), _ => None };
            return all.iter().filter_map(file).collect();
        }
        let near = |b: &Bands| b.near();
        if let (Kind::Day(d), Some(b)) = (&self.kind, &self.bands) {
            return near(b).filter_map(|i| d.notes.get(i)).filter(|n| !d.pics.contains_key(&n.app))
                .map(|n| Found { kind: "app".into(), name: String::new(), id: n.app.clone() }).collect();
        }
        let Kind::Search(s) = &self.kind else { return vec![] };
        if let (Some(t), Some(b), true) = (&s.start, &self.bands, s.resting()) {
            return near(b).flat_map(|i| t.band(i)).filter(|f| !s.pics.contains_key(&f.id)).cloned().collect();
        }
        s.found.iter().filter(|f| matches!(f.kind.as_str(), "app" | "file") && !s.pics.contains_key(&f.id)).cloned().collect()
    }

    pub fn picture(&mut self, ui: &Ui, id: &str, pixels: &[u8], side: u32) -> Result<()> {
        let brush = ui.c.CreateSurfaceBrushWithSurface(&ui.gpu.image(pixels, side)?)?;
        brush.SetStretch(CompositionStretch::Uniform)?;
        if let Kind::Day(d) = &mut self.kind {
            d.pics.insert(id.into(), brush);
            return self.pictured(ui, id);
        }
        if let Kind::Search(s) = &mut self.kind {
            s.pics.insert(id.into(), brush);
            if s.resting() && s.start.is_some() {
                return self.pictured(ui, id);
            }
        } else if let Kind::Grid(all) = &mut self.kind {
            all.iter_mut().filter(|r| !r.apart && r.act == Act::Open(id.into())).for_each(|r| r.pic = Some(brush.clone()));
        }
        self.draw(ui)
    }

    /// Draws only what waited for a picture.
    fn pictured(&mut self, ui: &Ui, id: &str) -> Result<()> {
        let Some(b) = &mut self.bands else { return Ok(()) };
        for i in b.there() {
            let has = match &self.kind {
                Kind::Search(Search { start: Some(t), .. }) => t.band(i).iter().any(|f| f.id == id),
                Kind::Day(d) => d.notes.get(i).is_some_and(|n| n.app == id),
                _ => false,
            };
            if has {
                b.lose(i)?;
            }
        }
        self.fill(ui)
    }

    /// Takes a window out that was closed. False if none is left.
    pub fn drop_window(&mut self, window: HWND) -> bool {
        matches!(&self.kind, Kind::Shots(all) if all.iter().any(|s| s.0 != window))
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        for t in &self.thumbs {
            let _ = unsafe { DwmUnregisterThumbnail(*t) };
        }
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

/// Those pictures that are there.
fn pasted(all: Vec<(search::Area, &str)>, pics: &std::collections::HashMap<String, CompositionSurfaceBrush>) -> Vec<(search::Area, CompositionSurfaceBrush)> {
    all.into_iter().filter_map(|(at, id)| Some((at, pics.get(id)?.clone()))).collect()
}

/// How wide the picture of a window is, in DIPs.
pub fn wide(window: HWND) -> f32 {
    let mut about = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    let mut r = RECT::default();
    unsafe {
        // While it is minimised, only this knows how large it is.
        if IsIconic(window).as_bool() && GetWindowPlacement(window, &mut about).is_ok() {
            r = about.rcNormalPosition;
        } else {
            let _ = GetWindowRect(window, &mut r);
        }
    }
    let (w, h) = ((r.right - r.left).max(1) as f32, (r.bottom - r.top).max(1) as f32);
    (TALL * w / h).clamp(96.0, 236.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_is_about_as_wide_as_high() {
        let grid = |n: usize, below: usize| {
            let mut all: Vec<Row> = (0..n).map(|i| row(&i.to_string(), ' ', Act::New)).collect();
            all.extend((0..below).map(|_| Row { apart: true, ..row("all", ' ', Act::New) }));
            (columns(&all), cells(&all))
        };
        assert_eq!([0, 1, 4, 5, 9, 10, 19, 25].map(|n| grid(n, 1).0), [2, 2, 2, 3, 3, 4, 5, 5]);
        for (n, below) in [(0, 1), (3, 0), (19, 1)] {
            let (_, (boxes, size)) = grid(n, below);
            assert_eq!(boxes.len(), n + below);
            assert!(boxes.iter().all(|b| b.0 >= PAD && b.0 + b.2 <= size.0 - PAD + 0.1 && b.1 + b.3 <= size.1 - PAD + 0.1), "{boxes:?} {size:?}");
        }
    }

    #[test]
    fn arrows_go_through_all_icons() {
        let go = |at, way| beside(at, way, 8, 3, 1);
        assert_eq!((go(None, (0, 1)), go(None, (0, -1))), (0, 7));
        assert_eq!([(1, 0), (0, 1), (0, -1)].map(|w| go(Some(1), w)), [2, 4, 7]);
        // The last row has only one, and below is the button.
        assert_eq!((go(Some(5), (0, 1)), go(Some(6), (0, 1)), go(Some(7), (0, 1)), go(Some(7), (0, -1))), (6, 7, 0, 6));
        assert_eq!(beside(Some(2), (0, 1), 4, 2, 0), 2, "nothing is below");
    }
}
