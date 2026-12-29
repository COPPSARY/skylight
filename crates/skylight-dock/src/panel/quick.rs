//! The control center: what plays on a pane of its own, and below it a grid of pieces
//! that the user can arrange. A piece that has more to show grows into a list out of its
//! own place.
//!
//! It is the capsule with the status items, grown: they stay where they are, as its
//! lowest row, and the rest unfolds above them.

mod cell;
mod edit;
mod top;

use crate::behind::Shot;
use crate::capsule::{self, Part, Parts, Word};
use crate::doing::Doing;
use crate::glass::{deep, Glass, Look, SECOND};
use crate::motion::{color, Layer, Rgb, Ui, CALM};
use crate::panel::piece::{self, face, Piece, Tile};
use crate::parts::{over, pixels, Area, More, Ring, Round, Slider, Thumb, SIGN};
use crate::render::text::{style, Align, Style};
use crate::render::Canvas;
use crate::scroll::{finger, Scroll};
use crate::stage;
use crate::status::Status;
use crate::stretch::Form;
use cell::{Cell, AIR, ROUNDING};
use edit::{Edit, DRAWER};
use top::Top;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use windows::core::{w, Interface, Result};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;

/// Room for the shadows around it, in DIPs.
const AROUND: f32 = 34.0;
pub const WIDE: f32 = 362.0;
/// It never gets higher, also while it is changed. What does not fit scrolls.
pub const MOST_HIGH: f32 = 720.0;
const GAP: f32 = 10.0;
const ROUND: f32 = 24.0;
/// At most, if it looks like the island.
const MOST: f32 = 28.0;
pub const PAD: f32 = 16.0;
/// The lowest row, and the air above it.
const LOW: f32 = 48.0;
const OVER: f32 = 10.0;
/// The most that what matters now can take.
const NOW: f32 = 128.0;
pub const COVER: f32 = 58.0;
/// A list: its upper end, an entry and a heading.
const HEAD: f32 = 60.0;
const ENTRY: f32 = 44.0;
const TITLE: f32 = 30.0;
/// How long a slider takes that the wheel or a key moves.
const GLIDE: u64 = 160;
const WHAT: Style = style(15.5, 640.0, Align::Left);
const TEXT: Style = style(13.5, 500.0, Align::Left);
const KIND: Style = style(12.0, 620.0, Align::Left);
const NOTE: Style = style(12.0, 480.0, Align::Right);
const JOIN: Style = style(13.0, 600.0, Align::Center);
const SMALL: Style = style(12.5, 480.0, Align::Left);
const BLUE: [Rgb; 2] = [(0.30, 0.76, 1.0), (0.0, 0.40, 0.75)];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slide {
    Screen,
    Sound,
}

/// What a piece can open into.
#[derive(Clone, Debug, PartialEq)]
pub enum List {
    Wifi,
    Blue,
    Sound,
    Screens,
    Awake,
    Timer,
    /// The power modes of Windows.
    Power,
    /// The buttons of a plugin.
    Card(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Turns on what is off, and the other way round.
    Turn(&'static str),
    Open(&'static str),
    List(List),
    Back,
    /// A network, by its name.
    Join(String),
    /// Asks for the password of one, shows what was typed, or joins with it.
    Key(String),
    KeySeen,
    KeyUse,
    /// One of the power modes, by its number.
    Mode(usize),
    Speaker(String),
    Level(Slide, f32),
    /// How loud an app is, by its program.
    Voice(String, f32),
    /// How bright another monitor is.
    Monitor(String, f32),
    Mute,
    Captions,
    Project,
    Capture,
    Lock,
    /// For so many minutes, until it is turned off, or not any more.
    Awake(Option<Option<u32>>),
    /// The focus timer: starts, pauses or goes on, and ends it.
    Timer,
    TimerStop,
    /// A card on the island.
    Island(&'static str),
    /// A plugin, and the button on its card.
    Button(String, String),
    Moment(String),
    /// Starts to change the grid, or ends that.
    Edit(bool),
    Layout(Vec<Tile>),
    /// For what plays: "toggle", "next" or "back".
    Play(&'static str),
    /// Brings up the app that plays.
    Player,
    /// Brings up the app that someone is talked to with.
    Talk,
    /// One of the status items, which are its lowest row.
    Part(Part),
    Louder(f32),
    Nothing,
}

/// The focus timer, in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clock {
    pub left: i64,
    pub length: i64,
    pub running: bool,
    pub started: bool,
    pub resting: bool,
}

/// What a plugin of Skylight shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub id: String,
    pub name: String,
    pub title: String,
    pub text: String,
    pub part: Option<f32>,
    /// Its buttons, by what they are called and what is written on them.
    pub actions: Vec<(String, String)>,
}

/// What plays, or would if it was not paused.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    /// The app, as Windows calls it and as people do.
    pub app: String,
    pub name: String,
    pub playing: bool,
}

/// Who is talked to: the app, its programs, and for how many seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Talk {
    pub name: String,
    pub pids: Vec<u32>,
    pub since: i64,
}

/// Headphones, with how full they are in percent. Some only tell that of all of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ears {
    pub name: String,
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    pub whole: Option<u8>,
}

/// What is known about the computer. None for what it does not have, or not yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    /// Windows was asked. Before that everything counts as there.
    pub asked: bool,
    pub wifi: Option<bool>,
    pub name: Option<String>,
    pub blue: Option<bool>,
    /// What they are doing right now.
    pub wifi_does: Option<Doing>,
    pub blue_does: Option<Doing>,
    /// The power mode, and the one that Windows was asked for.
    pub mode: Option<usize>,
    pub mode_to: Option<usize>,
    /// The Bluetooth device in use.
    pub near: Option<String>,
    pub air: Option<bool>,
    pub dark: bool,
    pub night: Option<bool>,
    pub quiet: Option<bool>,
    /// Whether nobody can hear the user.
    pub mic: Option<bool>,
    pub screen: Option<f32>,
    /// Others that can be set: which, its name, and how bright it is.
    pub monitors: Vec<(String, String, f32)>,
    /// How loud, and whether it is muted.
    pub sound: Option<(f32, bool)>,
    /// In minutes.
    pub left: Option<u32>,
    pub saver: bool,
    /// The seconds until it may sleep again. None in it until it is turned off.
    pub awake: Option<Option<i64>>,
    /// Percent of the processor, once that is known, and of the memory.
    pub load: (Option<u32>, u32),
    pub status: Status,
    pub song: Option<Song>,
    pub call: Option<Talk>,
    pub ears: Option<Ears>,
    /// Some app does not let the screen turn off.
    pub holds: bool,
    /// The user does not want to be told what matters now.
    pub no_cards: bool,
    pub timer: Option<Clock>,
    pub tasks: Option<usize>,
    /// Percent of the AI limit that is used.
    pub limit: Option<u32>,
    /// The cards on the island that can be opened, and whether there is anything on them.
    pub cards_there: Vec<(String, bool)>,
    pub cards: Vec<Card>,
    /// Those that are on.
    pub moments: Vec<String>,
    /// The colour that the user picked in Windows, over dark and over bright glass.
    pub hue: Option<[Rgb; 2]>,
}

impl Known {
    fn switch(&mut self, what: &str) -> Option<&mut bool> {
        match what {
            "wifi" => self.wifi.as_mut(),
            "blue" => self.blue.as_mut(),
            "air" => self.air.as_mut(),
            "night" => self.night.as_mut(),
            "quiet" => self.quiet.as_mut(),
            "mic" => self.mic.as_mut(),
            "dark" => Some(&mut self.dark),
            _ => None,
        }
    }

    pub fn on(&self, what: &str) -> bool {
        let is = |v: Option<bool>| v.unwrap_or(false);
        match what {
            "wifi" => is(self.wifi), "blue" => is(self.blue), "air" => is(self.air), "night" => is(self.night), "quiet" => is(self.quiet),
            "mic" => is(self.mic), "dark" => self.dark,
            _ => false,
        }
    }

    pub fn turn(&mut self, what: &str) {
        if let Some(v) = self.switch(what) {
            *v = !*v;
        }
    }

    /// Whether a card on the island can be opened. None if the user does not have it on.
    pub fn opens(&self, what: &str) -> Option<bool> {
        self.cards_there.iter().find(|c| c.0 == what).map(|c| c.1)
    }

    /// Whether this computer, and what the user has on, has something for a piece.
    pub fn has(&self, piece: &Piece) -> bool {
        match piece {
            Piece::Blue => !self.asked || self.blue.is_some(),
            Piece::Air => !self.asked || self.air.is_some(),
            Piece::Mic => !self.asked || self.mic.is_some(),
            Piece::Screen => self.screen.is_some() || !self.monitors.is_empty(),
            Piece::Sound => self.sound.is_some(),
            Piece::Battery | Piece::Saver => self.status.battery.is_some(),
            Piece::Timer => self.timer.is_some(),
            Piece::Tasks => self.opens("tasks").is_some(),
            Piece::Limits => self.opens("ai").is_some(),
            Piece::Clips => self.opens("clips").is_some(),
            Piece::Shelf => self.opens("shelf").is_some(),
            Piece::Moment(id) => !crate::moments::parts(id).is_empty(),
            Piece::Card(id) => self.cards.iter().any(|c| c.id == *id),
            _ => true,
        }
    }

    /// How bright the screen is that the slider is for.
    pub fn shine(&self) -> f32 {
        self.screen.or(self.monitors.first().map(|m| m.2)).unwrap_or(0.0)
    }

    pub fn hues(&self) -> [Rgb; 2] {
        self.hue.unwrap_or(BLUE)
    }
}

/// Where everything goes, in DIPs from the upper left corner of the window. Its lower end
/// stays where it is, whatever is above.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// The upper end of the pane, and of the grid on it.
    pub top: f32,
    pub grid: f32,
    /// How much of the grid can be seen, and how high all of it is.
    pub seen: f32,
    pub whole: f32,
    pub places: Vec<Area>,
}

impl Plan {
    fn song(&self) -> f32 {
        self.top - GAP - NOW
    }
}

/// `tall` is how high it can be at most.
pub fn plan(tiles: &[Tile], tall: f32, editing: bool) -> Plan {
    let (places, whole) = piece::arrange(tiles);
    let above = if editing { DRAWER } else { NOW + GAP + PAD };
    let seen = whole.min(tall - above - OVER - LOW).max(0.0);
    let grid = tall - LOW - OVER - seen;
    Plan { top: grid - if editing { DRAWER } else { PAD }, grid, seen, whole, places }
}

/// Which of them there is something for here.
fn there(all: &[Tile], k: &Known) -> Vec<usize> {
    (0..all.len()).filter(|i| k.has(&all[*i].piece)).collect()
}

/// An entry of a list.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub note: String,
    pub sign: char,
    pub on: bool,
    /// A ring turns in the place of its sign.
    pub busy: bool,
    pub kind: LineKind,
    pub act: Do,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LineKind {
    Entry,
    /// Only words above others.
    Title,
    /// With how loud it is, and the program it is for.
    Voice(f32, String),
    /// With how bright it is, and which monitor it is.
    Shine(f32, String),
    /// Where the password of the network above it is typed.
    Key(Secret),
}

/// A password while it is typed.
#[derive(Clone, Default, PartialEq)]
pub struct Secret {
    pub net: String,
    pub text: String,
    /// Whether it can be read, and not only how long it is.
    pub seen: bool,
    /// What was wrong with it.
    pub note: &'static str,
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

impl Secret {
    /// Takes a letter, if there can be such a one in it.
    pub fn put(&mut self, c: char) {
        self.note = match c {
            ' '..='~' if self.text.len() < 64 => {
                self.text.push(c);
                ""
            }
            ' '..='~' => "That is too long",
            // Such as while the keyboard is on another language.
            _ => "Only English letters",
        };
    }

    /// What is seen of it. The end, if there is no room for all.
    fn shows(&self, most: usize) -> String {
        let from = self.text.len().saturating_sub(most);
        if self.seen { self.text[from..].into() } else { "\u{2022}".repeat(self.text.len() - from) }
    }
}

/// The parts of a row for a password: the field, its eye and the button.
fn field((x, y, w, h): Area) -> [Area; 3] {
    let (from, high, join) = (x + 10.0, h - 10.0, 58.0);
    let end = x + w - 6.0 - join;
    [(from, y + 5.0, end - 8.0 - from, high), (end - 8.0 - 32.0, y + 5.0, 32.0, high), (end, y + 5.0, join, high)]
}

fn write_key(ui: &Ui, c: &Canvas, k: &Secret, at: Area, ink: Rgb, hue: Rgb) -> Result<()> {
    let (full, soft) = (c.color(ink, 0.95)?, c.color(ink, SECOND)?);
    let [on, eye, join] = field(at);
    c.card(on, 10.0, &c.color(ink, 0.10)?);
    let room = eye.0 - on.0 - 16.0;
    let mut most = 64;
    let mut text = k.shows(most);
    let mut wide = ui.text.width(&text, TEXT)?;
    while wide > room && most > 1 {
        most = most.min(text.chars().count()) - 1;
        text = k.shows(most);
        wide = ui.text.width(&text, TEXT)?;
    }
    if text.is_empty() {
        ui.text.draw(c.dc, "Password", TEXT, (on.0 + 18.0, on.1, room, on.3), &soft)?;
    } else {
        ui.text.draw(c.dc, &text, TEXT, (on.0 + 12.0, on.1, room + 8.0, on.3), &full)?;
    }
    c.card((on.0 + 12.0 + wide, on.1 + on.3 / 2.0 - 8.0, 1.5, 16.0), 0.7, &c.color(hue, 1.0)?);
    ui.text.sign(c.dc, if k.seen { '\u{ed1a}' } else { '\u{e7b3}' }, 14.0, eye, &soft)?;
    let ready = crate::ask::wifi::fits(&k.text);
    c.card(join, 10.0, &if ready { c.color(hue, 1.0)? } else { c.color(ink, 0.10)? });
    ui.text.draw(c.dc, "Join", JOIN, join, &if ready { c.color(over(hue), 1.0)? } else { soft })
}

pub fn line(text: &str, sign: char, act: Do) -> Line {
    Line { text: text.into(), note: String::new(), sign, on: false, busy: false, kind: LineKind::Entry, act }
}

pub fn title(text: &str) -> Line {
    Line { kind: LineKind::Title, ..line(text, ' ', Do::Nothing) }
}

/// One that says what goes on.
pub fn works(text: &str) -> Line {
    Line { busy: true, ..title(text) }
}

/// Draws an entry, or a title, from its own corner.
fn write(ui: &Ui, c: &Canvas, line: &Line, (x, h): (f32, f32), ink: Rgb, hue: Rgb) -> Result<()> {
    let (full, soft, w) = (c.color(ink, 0.95)?, c.color(ink, SECOND)?, WIDE - x * 2.0);
    match &line.kind {
        LineKind::Key(k) => write_key(ui, c, k, (x, 0.0, w, h), ink, hue),
        LineKind::Title => {
            let more = if line.busy { 24.0 } else { 0.0 };
            ui.text.draw(c.dc, &line.text, KIND, (x + 10.0 + more, 4.0, w - 20.0 - more, h - 4.0), &soft)
        }
        LineKind::Voice(..) | LineKind::Shine(..) => Ok(()),
        LineKind::Entry => {
            if !line.busy {
                ui.text.sign(c.dc, line.sign, 16.0, (x + 10.0, 0.0, 20.0, h), &full)?;
            }
            let end = if line.on { 34.0 } else { 14.0 };
            let note = if line.note.is_empty() { 0.0 } else { ui.text.width(&line.note, NOTE)?.ceil() + 12.0 };
            ui.text.draw(c.dc, &line.text, TEXT, (x + 42.0, 0.0, w - 42.0 - end - note, h), &full)?;
            ui.text.draw(c.dc, &line.note, NOTE, (x + w - end - note, 0.0, note, h), &soft)?;
            if line.on {
                ui.text.sign(c.dc, '\u{e73e}', 13.0, (x + w - 30.0, 0.0, 20.0, h), &c.color(hue, 1.0)?)?;
            }
            Ok(())
        }
    }
}

/// An entry as it is drawn. It moves as a whole when others come before it.
struct Row {
    layer: Layer,
    ring: Option<Ring>,
}

impl Row {
    fn new(ui: &Ui) -> Result<Self> {
        Ok(Self { layer: ui.blank((WIDE, 10.0))?, ring: None })
    }

    /// `melt` is for one that is seen already and says something else now.
    fn draw(&mut self, ui: &Ui, line: &Line, at: Area, ink: Rgb, hue: Rgb, melt: bool) -> Result<()> {
        if matches!(line.kind, LineKind::Voice(..) | LineKind::Shine(..)) {
            return Ok(());
        }
        let (size, x) = ((WIDE, at.3), at.0);
        let draw = |c: &Canvas| write(ui, c, line, (x, at.3), ink, hue);
        if melt { self.layer.melt(ui, size, draw)? } else { self.layer.redraw(ui, size, draw)? }
        if let Some(old) = self.ring.take() {
            self.layer.visual.Children()?.Remove(&old.0)?;
        }
        if line.busy {
            let down = if line.kind == LineKind::Title { 2.0 } else { 0.0 };
            let ring = Ring::new(ui, ink, (x + 20.0, at.3 / 2.0 + down))?;
            self.layer.visual.Children()?.InsertAtTop(&ring.0)?;
            self.ring = Some(ring);
        }
        Ok(())
    }
}

/// Which entry each one was before, so that it stays the same one wherever it goes.
fn again(old: &[Line], new: &[Line]) -> Vec<Option<usize>> {
    let mut taken = vec![false; old.len()];
    new.iter().map(|n| {
        let same = |o: &Line| o.text == n.text && std::mem::discriminant(&o.kind) == std::mem::discriminant(&n.kind);
        let found = old.iter().enumerate().position(|(i, o)| !taken[i] && same(o));
        found.inspect(|i| taken[*i] = true)
    }).collect()
}

/// Where the entries go below each other, and how high they are together.
fn below(lines: &[Line]) -> (Vec<Area>, f32) {
    let mut y = 0.0;
    let all = lines.iter().map(|l| {
        let high = if l.kind == LineKind::Title { TITLE } else { ENTRY };
        y += high;
        (8.0, y - high, WIDE - 16.0, high)
    }).collect();
    (all, y)
}

/// Something that can be pointed at.
#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Cell(usize),
    /// The arrow of a piece.
    More(usize),
    Slide(usize),
    Settings,
    Pencil,
    Part(Part),
    /// What plays: back, play and next.
    Key(usize),
    Song,
    /// A row above the grid, and the button on it.
    Now(usize),
    Act(usize),
    Back,
    Turn,
    Line(usize),
    Voice(usize),
    /// Shows a password, and joins with it.
    Eye,
    Join,
    /// While the grid is changed: takes one off, or changes its width.
    Remove(usize),
    Size(usize),
    /// In the drawer, and the buttons below.
    Extra(usize),
    Edit(usize),
}

struct Spot {
    at: Area,
    round: f32,
    what: What,
}

/// Which place is next in a direction, from the middle of one to that of another.
fn toward(all: &[Area], from: Option<usize>, (dx, dy): (f32, f32)) -> Option<usize> {
    let middle = |a: &Area| (a.0 + a.2 / 2.0, a.1 + a.3 / 2.0);
    let Some(from) = from.and_then(|i| all.get(i)) else { return (!all.is_empty()).then_some(0) };
    let at = middle(from);
    // Past the edge, as a small one below a wide one can still have its middle to the right.
    let past = |a: &Area| {
        let gap = if dx > 0.0 { a.0 - from.0 - from.2 } else if dx < 0.0 { from.0 - a.0 - a.2 } else if dy > 0.0 { a.1 - from.1 - from.3 } else { from.1 - a.1 - a.3 };
        gap > -2.0
    };
    let far = |a: &Area| {
        let to = middle(a);
        let (x, y) = (to.0 - at.0, to.1 - at.1);
        let along = x * dx + y * dy;
        // What is beside the way there counts more than how far it is.
        let across = (x * dy).abs() + (y * dx).abs();
        (along > 1.0 && past(a)).then_some(along + across * 2.0)
    };
    all.iter().enumerate().filter_map(|(i, a)| Some((i, far(a)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|a| a.0)
}

/// One pane of glass, and what is on it.
struct Sheet {
    group: ContainerVisual,
    glass: Glass,
    front: ContainerVisual,
    /// All that is on it at first, which steps back for a list.
    face: ContainerVisual,
    body: Layer,
}

fn everywhere(ui: &Ui) -> Result<ContainerVisual> {
    let v = ui.c.CreateContainerVisual()?;
    v.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
    Ok(v)
}

impl Sheet {
    fn new(ui: &Ui, root: &ContainerVisual, at: Area) -> Result<Self> {
        let (group, face) = (everywhere(ui)?, everywhere(ui)?);
        let glass = Glass::new(ui, ROUND, MOST)?;
        group.Children()?.InsertAtTop(&glass.root)?;
        let front = glass.front.clone();
        front.Children()?.InsertAtTop(&face)?;
        let px = pixels(ui, AROUND, at);
        face.SetCenterPoint(Vector3 { x: px.0 + (px.2 / 2.0).round(), y: px.1 + (px.3 / 2.0).round(), z: 0.0 })?;
        let body = ui.blank((at.2, at.3))?;
        body.fade(ui, true, 1)?;
        body.visual.SetOffset(Vector3 { x: px.0, y: px.1, z: 0.0 })?;
        face.Children()?.InsertAtTop(&body.visual)?;
        root.Children()?.InsertAtTop(&group)?;
        glass.place(px)?;
        group.SetScale(Vector3 { x: 0.88, y: 0.88, z: 1.0 })?;
        group.SetOpacity(0.0)?;
        Ok(Self { group, glass, front, face, body })
    }
}

/// A list that took the place of the switches. It grows out of one of them.
struct Open {
    which: List,
    group: ContainerVisual,
    /// `X`, `Y`, `W` and `H` of what is seen of it, in pixels.
    at: CompositionPropertySet,
    fill: (SpriteVisual, CompositionColorBrush),
    head: Layer,
    /// The place it grew out of.
    from: Area,
    back: Round,
    turn: Option<Round>,
    /// Everything below its upper end, which scrolls.
    inner: ContainerVisual,
    rows: Vec<Row>,
    /// The colours they are drawn in, and the name above them.
    drawn: Option<(Rgb, Rgb, String)>,
    thumb: Thumb,
    lines: Vec<Line>,
    boxes: Vec<Area>,
    voices: Vec<(usize, Slider)>,
    tall: f32,
    scroll: Scroll,
    leaving: bool,
}

struct Held {
    what: What,
    from: (f32, f32),
    moved: bool,
    /// Where on a piece it is held, and how the grid was before.
    grab: (f32, f32),
    before: Vec<Tile>,
}

/// The status items, which belong to it while it is open.
struct Items {
    layer: Layer,
    word: Word,
    parts: Parts,
    wide: f32,
    pad: f32,
    form: Form,
}

/// The window that is on its way back into the capsule. Clicks go through it.
pub static GONE: AtomicIsize = AtomicIsize::new(0);

pub struct Board {
    pub window: HWND,
    _target: DesktopWindowTarget,
    main: Sheet,
    song: Top,
    /// The most that it can take, in DIPs. Its window is always as high.
    tall: f32,
    plan: Plan,
    /// All pieces, and those of them that are shown.
    all: Vec<Tile>,
    shown: Vec<usize>,
    cells: Vec<Cell>,
    /// What scrolls in what is seen of the grid.
    view: ContainerVisual,
    inner: ContainerVisual,
    scroll: Scroll,
    /// What fades away, and where it is taken off from then.
    gone: Vec<(VisualCollection, ContainerVisual)>,
    settings: Round,
    pencil: Round,
    edit: Option<Edit>,
    list: Option<Open>,
    thumb: Thumb,
    pub known: Known,
    scale: f32,
    /// All of it on the screen, in pixels, without room for shadows.
    pub area: RECT,
    /// The capsule that it grows out of, in pixels of its window.
    home: Option<Area>,
    items: Option<Items>,
    dark: bool,
    look: Option<Look>,
    /// For the pane of what plays, which may come later.
    shot: Option<Shot>,
    pub shown_yet: bool,
    /// Who had the keyboard before.
    pub before: Option<HWND>,
    held: Option<Held>,
    lit: Option<What>,
}

/// The same place from the corner of the window.
fn far((x, y, w, h): Area) -> Area {
    (x + AROUND, y + AROUND, w, h)
}

/// How high it can be with its lower end at `y`, in DIPs.
fn room(ui: &Ui, y: i32) -> f32 {
    (y as f32 / ui.scale - 10.0).min(MOST_HIGH).floor()
}

impl Board {
    /// Where it would be, with its lower right corner at `x`, `y` on the screen.
    pub fn place(ui: &Ui, known: &Known, all: &[Tile], (x, y): (i32, i32)) -> RECT {
        let px = |v: f32| (v * ui.scale).round() as i32;
        let tall = room(ui, y);
        let shown: Vec<Tile> = there(all, known).into_iter().map(|i| all[i].clone()).collect();
        RECT { left: x - px(WIDE), top: y - px(tall - plan(&shown, tall, false).song()), right: x, bottom: y }
    }

    /// Its lower right corner goes to `x`, `y`, and it grows out of `from`. All in
    /// pixels of the screen. `home` is the capsule there, with the air at its ends.
    pub fn open(ui: &Ui, known: Known, all: Vec<Tile>, at: (i32, i32), from: i32, home: Option<(RECT, f32, Form)>) -> Result<Self> {
        let s = ui.scale;
        let shown = there(&all, &known);
        let tiles: Vec<Tile> = shown.iter().map(|i| all[*i].clone()).collect();
        let tall = room(ui, at.1);
        let plan = plan(&tiles, tall, false);
        let area = Self::place(ui, &known, &all, at);
        let around = (AROUND * s).round() as i32;
        // As high as it can ever get, so that nothing in it has to move when it does.
        let top = area.bottom - (tall * s).round() as i32;
        let window = stage::make("SkylightDockPanel", w!("Skylight Dock Quick Settings"), WS_EX_NOREDIRECTIONBITMAP)?;
        stage::put(window, RECT { left: area.left - around, top: top - around, right: area.right + around, bottom: area.bottom + around });
        let target = unsafe { ui.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, false)? };
        let root = everywhere(ui)?;
        target.SetRoot(&root)?;
        let below = ((area.bottom - top) + around) as f32 + ui.px(14.0).round();
        let start = |from_top: f32| Vector3 { x: (from - area.left + around) as f32, y: below - from_top, z: 0.0 };
        let main = Sheet::new(ui, &root, (0.0, plan.top, WIDE, tall - plan.top))?;
        main.body.visual.SetOffset(ui.v3((AROUND, AROUND + tall - LOW)))?;
        main.group.SetCenterPoint(start(0.0))?;
        let mut items = None;
        if let Some((_, pad, form)) = home {
            let layer = ui.blank((10.0, capsule::TALL))?;
            layer.fade(ui, true, 1)?;
            main.front.Children()?.InsertAtTop(&layer.visual)?;
            items = Some(Items { word: Word::new(ui, &layer)?, layer, parts: vec![], wide: 0.0, pad, form });
        }
        let home = home.map(|(r, ..)| {
            ((r.left - area.left + around) as f32, (r.top - top + around) as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
        });
        if let Some(home) = home {
            // It is there already, only small.
            main.glass.place(home)?;
            main.group.SetScale(Vector3 { x: 1.0, y: 1.0, z: 1.0 })?;
            main.group.SetOpacity(1.0)?;
            main.face.SetOpacity(0.0)?;
            main.face.SetScale(Vector3 { x: 0.94, y: 0.94, z: 1.0 })?;
        }
        let song = Top::new(ui, &root, &known)?;
        song.sheet.group.SetCenterPoint(start(song.y(plan.top) * s))?;
        let small = |sign, x| Round::new(ui, (sign, 16.0), far((x, tall - capsule::TALL / 2.0 - 16.0, 32.0, 32.0)))?.bare();
        let (settings, pencil) = (small('\u{e713}', 12.0)?, small('\u{e70f}', 48.0)?);
        for r in [&settings.root, &pencil.root] {
            main.face.Children()?.InsertAtTop(r)?;
        }
        let (view, inner) = (ui.c.CreateContainerVisual()?, ui.c.CreateContainerVisual()?);
        view.SetClip(&ui.c.CreateInsetClip()?)?;
        inner.SetSize(ui.v2((WIDE + AROUND * 2.0, 4000.0)))?;
        view.Children()?.InsertAtTop(&inner)?;
        main.face.Children()?.InsertAtTop(&view)?;
        let thumb = Thumb::new(ui, 14.0)?;
        root.Children()?.InsertAtTop(&thumb.root)?;
        let mut me = Self {
            window, _target: target, main, song, tall, plan, all, shown, cells: vec![], view, inner, scroll: Scroll::default(), gone: vec![], settings, pencil,
            edit: None, list: None, thumb, known, scale: s, area, home, items, dark: true, look: None, shot: None, shown_yet: false, before: None,
            held: None, lit: None,
        };
        me.reshape(ui, false)?;
        me.draw(ui, 1)?;
        Ok(me)
    }

    // ---- The grid ----

    /// What is shown, in its order.
    fn tiles(&self) -> Vec<Tile> {
        self.shown.iter().map(|i| self.all[*i].clone()).collect()
    }

    /// The same in another order or other widths. What is not shown stays where it is.
    fn put(&mut self, tiles: &[Tile]) {
        for (i, t) in self.shown.iter().zip(tiles) {
            self.all[*i] = t.clone();
        }
    }

    /// Finds out again what there is something for.
    fn sort(&mut self) {
        self.shown = there(&self.all, &self.known);
    }

    /// Where something in the grid is on the pane now.
    fn on_grid(&self, (x, y, w, h): Area) -> Area {
        (PAD + x, self.plan.grid + y - self.scroll.now(), w, h)
    }

    /// Puts everything where it belongs now. The lower end stays.
    fn reshape(&mut self, ui: &Ui, moving: bool) -> Result<()> {
        let tiles = self.tiles();
        self.plan = plan(&tiles, self.tall, self.edit.is_some());
        let (hues, ink, editing) = (self.known.hues(), self.ink(), self.edit.is_some());
        let held = match self.held.as_ref().map(|h| h.what) { Some(What::Cell(i)) if editing => Some(i), _ => None };
        let mut old = std::mem::take(&mut self.cells);
        for (i, (tile, at)) in tiles.iter().zip(&self.plan.places).enumerate() {
            let list = face(&self.known, &tile.piece).list.is_some();
            let cell = match old.iter().position(|c| c.piece == tile.piece) {
                Some(found) => {
                    let mut c = old.remove(found);
                    if c.fit(ui, *at, list, hues, held == Some(i))? {
                        edit::mark(ui, &mut c, editing, ink)?;
                    }
                    c
                }
                None => {
                    let mut c = Cell::new(ui, tile.piece.clone(), *at, list, hues)?;
                    self.inner.Children()?.InsertAtTop(&c.root)?;
                    edit::mark(ui, &mut c, editing, ink)?;
                    if moving {
                        c.rise(ui)?;
                    }
                    c
                }
            };
            self.cells.push(cell);
        }
        for c in old {
            c.leave(ui)?;
            self.gone.push((self.inner.Children()?, c.root));
        }
        // What was lit may be another one now.
        self.lit = self.lit.filter(|_| self.held.is_some());

        let was = self.area;
        let song = self.plan.song();
        let top = self.area.bottom - ui.px(self.tall - if editing { self.plan.top } else { song }).round() as i32;
        self.area.top = top;
        self.reach(top.min(was.top));
        self.view.SetSize(ui.v2((WIDE + AROUND * 2.0, self.plan.seen + AIR * 2.0)))?;
        let (x, y, w, h) = pixels(ui, AROUND, self.panes()[0]);
        self.main.face.SetCenterPoint(Vector3 { x: x + (w / 2.0).round(), y: y + (h / 2.0).round(), z: 0.0 })?;
        let (view, high) = (ui.px(AROUND + self.plan.grid - AIR).round(), ui.px(self.song.y(self.plan.top)).round());
        if moving {
            ui.glide(&self.view, "Offset.Y", view)?;
            ui.glide(&self.song.sheet.group, "Offset.Y", high)?;
            for (what, v) in [("X", x), ("Y", y), ("W", w), ("H", h)] {
                ui.glide(&self.main.glass.at, what, v)?;
            }
        } else {
            self.view.SetOffset(Vector3 { x: 0.0, y: view, z: 0.0 })?;
            self.song.sheet.group.SetOffset(Vector3 { x: 0.0, y: high, z: 0.0 })?;
        }
        self.move_drawer(ui)?;
        self.scroll_grid(ui, 0.0, false)
    }

    /// Only takes clicks from `top` on, in pixels of the screen. The window itself is
    /// higher, and would be in the way of what is behind it.
    fn reach(&self, top: i32) {
        let around = (AROUND * self.scale).round() as i32;
        let from = (top - around - self.origin().1).max(0);
        let (w, h) = (self.area.right - self.area.left + around * 2, self.area.bottom + around - self.origin().1);
        unsafe { SetWindowRgn(self.window, Some(CreateRectRgn(0, from, w, h)), false) };
    }

    fn scroll_grid(&mut self, ui: &Ui, by: f32, finger: bool) -> Result<()> {
        self.scroll.go(ui, &self.inner, self.scroll.to() + by, self.plan.whole - self.plan.seen, finger).map(|_| ())
    }

    /// The milliseconds until nothing scrolls any more.
    pub fn moves(&self) -> u32 {
        [Some(&self.scroll), self.list.as_ref().map(|l| &l.scroll), self.edit.as_ref().map(|e| &e.scroll)].into_iter().flatten().map(Scroll::left).max().unwrap_or(0)
    }

    /// Lights up what comes below the pointer.
    pub fn settle(&mut self, ui: &Ui, at: (i32, i32)) -> Result<()> {
        if self.held.is_some() || !self.holds(at) {
            return Ok(());
        }
        let what = self.at(self.within(at)).map(|s| s.what);
        self.lift(ui, what)
    }

    /// How far something still goes until it rests, down.
    fn ahead(&self, what: What) -> f32 {
        let scroll = match what {
            What::Line(_) | What::Voice(_) => self.list.as_ref().map(|l| &l.scroll),
            What::Extra(_) => self.edit.as_ref().map(|e| &e.scroll),
            What::Cell(_) | What::Slide(_) | What::More(_) | What::Remove(_) | What::Size(_) => Some(&self.scroll),
            _ => None,
        };
        scroll.map_or(0.0, |s| s.now() - s.to())
    }

    /// Comes up once the glass has something to show, or soon after.
    pub fn show(&mut self, ui: &Ui) -> Result<()> {
        if std::mem::replace(&mut self.shown_yet, true) {
            return Ok(());
        }
        let _ = unsafe { ShowWindow(self.window, SW_SHOWNOACTIVATE) };
        if self.home.is_some() {
            return self.grow(ui);
        }
        ui.rise(&self.main.group, 0)?;
        if self.song.on && self.edit.is_none() { ui.rise(&self.song.sheet.group, 24) } else { Ok(()) }
    }

    /// Whether the status items are a part of it now.
    pub fn grown(&self) -> bool {
        self.home.is_some() && self.shown_yet
    }

    /// The capsule becomes the pane. Its right and lower side stay where they are.
    pub fn grow(&mut self, ui: &Ui) -> Result<()> {
        GONE.store(0, Relaxed);
        let (x, y, w, h) = pixels(ui, AROUND, self.panes()[0]);
        for (what, v) in [("X", x), ("Y", y), ("W", w), ("H", h)] {
            ui.glide(&self.main.glass.at, what, v)?;
        }
        ui.rise(&self.main.face, 45)?;
        if self.song.on && self.edit.is_none() { ui.rise(&self.song.sheet.group, 60) } else { Ok(()) }
    }

    /// Goes back into the capsule, for which `true` says that it takes a moment.
    pub fn leave(&mut self, ui: &Ui) -> Result<bool> {
        let Some((x, y, w, h)) = self.home.filter(|_| self.shown_yet && ui.motion) else { return Ok(false) };
        GONE.store(self.window.0 as isize, Relaxed);
        self.lift(ui, None)?;
        self.held = None;
        if let Some(l) = &self.list {
            ui.ease(&l.group, "Opacity", 0.0, 90)?;
        }
        if let Some(e) = &self.edit {
            e.fade(ui, false, 90)?;
        }
        ui.ease(&self.main.face, "Opacity", 0.0, 90)?;
        ui.zoom(&self.main.face, 0.94, CALM)?;
        if let Some(i) = &self.items {
            i.layer.fade(ui, true, 90)?;
        }
        ui.ease(&self.song.sheet.group, "Opacity", 0.0, 110)?;
        ui.zoom(&self.song.sheet.group, 0.9, CALM)?;
        for (what, v) in [("X", x), ("Y", y), ("W", w), ("H", h)] {
            ui.spring(&self.main.glass.at, what, v, CALM)?;
        }
        Ok(true)
    }

    fn ink(&self) -> Rgb {
        if self.dark { (1.0, 1.0, 1.0) } else { (0.05, 0.05, 0.05) }
    }

    fn hue(&self) -> Rgb {
        self.known.hues()[!self.dark as usize]
    }

    /// Where something is on the screen, in pixels.
    fn on_screen(&self, a: Area) -> RECT {
        let (x, y, w, h) = crate::parts::whole(self.scale, a);
        let (x, y) = (self.area.left + x as i32, self.upper() + y as i32);
        RECT { left: x, top: y, right: x + w as i32, bottom: y + h as i32 }
    }

    fn panes(&self) -> [Area; 2] {
        [(0.0, self.plan.top, WIDE, self.tall - self.plan.top), (0.0, self.song.y(self.plan.top), WIDE, self.song.high)]
    }

    pub fn see(&mut self, ui: &Ui, shot: Option<Shot>, look: Look) -> Result<()> {
        // Both have the same words, or it would look like a mistake.
        let main = self.on_screen(self.panes()[0]);
        let part = shot.as_ref().map(|s| s.part(main));
        let dark = look.sure().unwrap_or_else(|| part.as_ref().map_or(self.dark, |p| deep(p.light(), self.dark)));
        let flipped = std::mem::replace(&mut self.dark, dark) != dark;
        let calm = Look { words: true, dark: Some(dark), ..look };
        self.main.glass.see(ui, part.as_ref(), self.origin(), main, calm)?;
        (self.look, self.shot) = (Some(calm), shot);
        self.see_song(ui)?;
        if flipped {
            self.draw(ui, 1)?;
        }
        self.show(ui)
    }

    /// What was behind it last.
    pub fn behind(&self) -> Option<Shot> {
        self.shot.clone()
    }

    /// Where its window is on the screen.
    fn origin(&self) -> (i32, i32) {
        let around = (AROUND * self.scale).round() as i32;
        (self.area.left - around, self.upper() - around)
    }

    /// Where the highest place is that it can get to, on the screen.
    fn upper(&self) -> i32 {
        self.area.bottom - (self.tall * self.scale).round() as i32
    }

    /// Takes over what is known now.
    pub fn know(&mut self, ui: &Ui, known: Known) -> Result<()> {
        if self.known == known {
            return Ok(());
        }
        self.known = known;
        // Nothing moves away below a finger.
        if self.held.is_none() {
            let was = self.panes()[1];
            self.sort();
            self.stack(ui)?;
            self.reshape(ui, self.shown_yet)?;
            if was != self.panes()[1] {
                self.see_song(ui)?;
            }
        }
        self.draw(ui, 160)
    }

    pub fn sound_sign(level: f32, muted: bool) -> char {
        Status { sound: (!muted).then_some((level * 100.0).round() as u8), ..Default::default() }.sound_sign()
    }

    fn draw(&mut self, ui: &Ui, time: u64) -> Result<()> {
        let ink = self.ink();
        let held = self.held.as_ref().map(|h| h.what);
        for (i, c) in self.cells.iter_mut().enumerate() {
            c.dress(ui, &self.known, ink, time, held == Some(What::Slide(i)))?;
        }
        self.settings.dress(ui, ink, false)?;
        self.pencil.dress(ui, ink, false)?;
        self.main.body.redraw(ui, (WIDE, 2.0), |c| {
            c.card((PAD, 0.0, WIDE - PAD * 2.0, 1.0 / ui.scale * ui.scale.floor().max(1.0)), 0.0, &c.color(ink, 0.12)?);
            Ok(())
        })?;
        self.draw_items(ui, ink)?;
        self.thumb.ink(ink)?;
        self.draw_edit(ui)?;
        self.draw_song(ui, ink)?;
        self.draw_list(ui, time)
    }

    /// The status items, right where they are in the capsule.
    fn draw_items(&mut self, ui: &Ui, ink: Rgb) -> Result<()> {
        let upper = self.upper();
        let Some(i) = &mut self.items else { return Ok(()) };
        let s = &self.known.status;
        let (parts, wide) = capsule::plan(ui, s, i.pad, i.form)?;
        i.layer.redraw(ui, (wide, capsule::TALL), |c| capsule::paint(ui, c, s, &parts, ink, i.form))?;
        i.word.show(ui, s, &parts, ink)?;
        let around = (AROUND * self.scale).round();
        let right = (self.area.right - self.area.left) as f32 + around;
        let low = (self.area.bottom - upper) as f32 + around;
        i.layer.visual.SetOffset(Vector3 { x: (right - ui.px(wide)).round(), y: (low - ui.px(capsule::TALL)).round(), z: 0.0 })?;
        (i.parts, i.wide) = (parts, wide);
        Ok(())
    }

    // ---- A list ----

    /// Lets a switch grow into a list.
    pub fn unfold(&mut self, ui: &Ui, which: List) -> Result<()> {
        let from = self.cells.iter().find(|c| face(&self.known, &c.piece).list.as_ref() == Some(&which)).map(|c| self.on_grid(c.at));
        let Some(from) = from.filter(|_| self.edit.is_none()) else { return Ok(()) };
        self.lift(ui, None)?;
        self.tidy(true)?;
        let whole = self.panes()[0];
        let group = everywhere(ui)?;
        let px = pixels(ui, AROUND, from);
        let at = ui.set(&[("X", px.0), ("Y", px.1), ("W", px.2), ("H", px.3)])?;
        let g = ui.c.CreateRoundedRectangleGeometry()?;
        ui.follow(&g, "Offset", "Vector2(b.X, b.Y)", &[("b", &at)])?;
        ui.follow(&g, "Size", "Vector2(b.W, b.H)", &[("b", &at)])?;
        g.SetCornerRadius(ui.v2((ROUND, ROUND)))?;
        group.SetClip(&ui.c.CreateGeometricClipWithGeometry(&g)?)?;
        self.main.front.Children()?.InsertAtTop(&group)?;
        // It starts as the button that it was.
        let brush = ui.c.CreateColorBrushWithColor(color(self.ink(), 1.0))?;
        let fill = ui.c.CreateSpriteVisual()?;
        fill.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        fill.SetBrush(&brush)?;
        fill.SetOpacity(0.12)?;
        ui.ease(&fill, "Opacity", 0.0, 260)?;
        group.Children()?.InsertAtTop(&fill)?;
        let words = everywhere(ui)?;
        words.SetOpacity(0.0)?;
        ui.ease(&words, "Opacity", 1.0, 200)?;
        group.Children()?.InsertAtTop(&words)?;
        let high = whole.3;
        let view = ui.c.CreateContainerVisual()?;
        view.SetSize(ui.v2((WIDE, high - HEAD - 8.0)))?;
        view.SetOffset(ui.v3((AROUND, AROUND + self.plan.top + HEAD)))?;
        view.SetClip(&ui.c.CreateInsetClip()?)?;
        words.Children()?.InsertAtTop(&view)?;
        let inner = ui.c.CreateContainerVisual()?;
        inner.SetSize(ui.v2((WIDE, 4000.0)))?;
        view.Children()?.InsertAtTop(&inner)?;
        let thumb = Thumb::new(ui, 13.0)?;
        thumb.ink(self.ink())?;
        inner.Children()?.InsertAtTop(&thumb.root)?;
        let layer = |to: &ContainerVisual| -> Result<Layer> {
            let l = ui.blank((WIDE, 10.0))?;
            l.fade(ui, true, 1)?;
            to.Children()?.InsertAtTop(&l.visual)?;
            Ok(l)
        };
        let head = layer(&words)?;
        head.visual.SetOffset(ui.v3((AROUND, AROUND + self.plan.top)))?;
        let top = self.plan.top;
        let small = |sign, x| Round::new(ui, (sign, 13.0), far((x, top + 14.0, 32.0, 32.0)));
        let back = small('\u{e76b}', 14.0)?;
        words.Children()?.InsertAtTop(&back.root)?;
        let turn = match which {
            List::Wifi => Some(small('\u{e701}', WIDE - 46.0)?.hued(self.known.hues())),
            List::Blue => Some(small('\u{e702}', WIDE - 46.0)?.hued(self.known.hues())),
            _ => None,
        };
        if let Some(t) = &turn {
            words.Children()?.InsertAtTop(&t.root)?;
        }
        ui.ease(&self.main.face, "Opacity", 0.0, 110)?;
        ui.zoom(&self.main.face, 0.95, CALM)?;
        if let Some(i) = &self.items {
            i.layer.fade(ui, false, 110)?;
        }
        let (x, y, w, h) = pixels(ui, AROUND, whole);
        for (what, v) in [("X", x), ("Y", y), ("W", w), ("H", h)] {
            ui.spring(&at, what, v, 0.86)?;
        }
        self.list = Some(Open {
            which, group, at, fill: (fill, brush), head, from, back, turn, inner, rows: vec![], drawn: None, thumb, lines: vec![], boxes: vec![], voices: vec![],
            tall: 0.0, scroll: Scroll::default(), leaving: false,
        });
        self.draw_list(ui, 1)
    }

    pub fn open_list(&self) -> Option<List> {
        self.list.as_ref().filter(|l| !l.leaving).map(|l| l.which.clone())
    }

    /// Goes back to the switches. False if they are there already.
    pub fn fold(&mut self, ui: &Ui) -> Result<bool> {
        if self.open_list().is_none() {
            return Ok(false);
        }
        self.lift(ui, None)?;
        let Some(l) = &mut self.list else { return Ok(false) };
        l.leaving = true;
        let (x, y, w, h) = pixels(ui, AROUND, l.from);
        for (what, v) in [("X", x), ("Y", y), ("W", w), ("H", h)] {
            ui.spring(&l.at, what, v, CALM)?;
        }
        ui.ease(&l.group, "Opacity", 0.0, 180)?;
        ui.ease(&self.main.face, "Opacity", 1.0, 180)?;
        ui.zoom(&self.main.face, 1.0, 0.8)?;
        if let Some(i) = &self.items {
            i.layer.fade(ui, true, 180)?;
        }
        Ok(true)
    }

    /// Takes off a list that has left, or any, and what else is gone.
    pub fn tidy(&mut self, any: bool) -> Result<()> {
        for (from, what) in self.gone.drain(..) {
            from.Remove(&what)?;
        }
        self.reach(self.area.top);
        if self.list.as_ref().is_some_and(|l| l.leaving || any) {
            if let Some(l) = self.list.take() {
                self.main.front.Children()?.Remove(&l.group)?;
            }
        }
        Ok(())
    }

    /// What is in the list now.
    pub fn fill(&mut self, ui: &Ui, lines: Vec<Line>) -> Result<bool> {
        let (ink, hue) = (self.ink(), self.hue());
        let held = self.held.as_ref().map(|h| h.what);
        let Some(l) = self.list.as_mut().filter(|l| l.lines != lines && !matches!(held, Some(What::Voice(_)))) else { return Ok(false) };
        let old = std::mem::replace(&mut l.lines, lines);
        let was = std::mem::take(&mut l.boxes);
        (l.boxes, l.tall) = below(&l.lines);
        let mut rows: Vec<Option<Row>> = std::mem::take(&mut l.rows).into_iter().map(Some).collect();
        let mut fresh = 0;
        for ((line, at), from) in l.lines.iter().zip(&l.boxes).zip(again(&old, &l.lines)) {
            let y = ui.px(at.1).round();
            if let Some((i, mut row)) = from.and_then(|i| Some((i, rows[i].take()?))) {
                let (o, n) = (&old[i], line);
                if let (LineKind::Key(a), LineKind::Key(b)) = (&o.kind, &n.kind) {
                    // Letters are there at once, or typing would feel slow.
                    if a != b {
                        row.draw(ui, line, *at, ink, hue, false)?;
                    }
                } else if (&o.note, o.on, o.busy, o.sign) != (&n.note, n.on, n.busy, n.sign) {
                    row.draw(ui, line, *at, ink, hue, true)?;
                }
                if was[i].1 != at.1 {
                    ui.spring(&row.layer.visual, "Offset.Y", y, CALM)?;
                }
                l.rows.push(row);
                continue;
            }
            let mut row = Row::new(ui)?;
            row.draw(ui, line, *at, ink, hue, false)?;
            row.layer.visual.SetOffset(Vector3 { x: 0.0, y, z: 0.0 })?;
            l.inner.Children()?.InsertAtTop(&row.layer.visual)?;
            // Those further down are out of sight anyway.
            ui.enter(&row.layer.visual, y, (fresh * 24).min(240))?;
            fresh += 1;
            l.rows.push(row);
        }
        for row in rows.into_iter().flatten() {
            row.layer.fade(ui, false, 120)?;
            self.gone.push((l.inner.Children()?, row.layer.visual.cast()?));
        }
        for (_, s) in l.voices.drain(..) {
            l.inner.Children()?.Remove(&s.root)?;
        }
        for (i, line) in l.lines.iter().enumerate() {
            if let LineKind::Voice(..) | LineKind::Shine(..) = line.kind {
                let (x, y, w, h) = l.boxes[i];
                let s = Slider::new(ui, (x + 4.0, y + 3.0, w - 8.0, h - 6.0), 13.0)?;
                l.inner.Children()?.InsertAtTop(&s.root)?;
                if old.is_empty() {
                    s.root.SetOpacity(0.0)?;
                    ui.ease(&s.root, "Opacity", 1.0, 260)?;
                }
                l.voices.push((i, s));
            }
        }
        self.draw_list(ui, 1)?;
        self.scroll(ui, 0.0, false)?;
        Ok(true)
    }

    fn draw_list(&mut self, ui: &Ui, time: u64) -> Result<()> {
        let (ink, hue) = (self.ink(), self.hue());
        let Some(l) = &mut self.list else { return Ok(()) };
        let (name, what) = match &l.which {
            List::Wifi => ("Wi-Fi", "wifi"),
            List::Blue => ("Bluetooth", "blue"),
            List::Sound => ("Sound", ""),
            List::Screens => ("Brightness", ""),
            List::Awake => ("Keep awake", ""),
            List::Timer => ("Focus timer", ""),
            List::Power => ("Power mode", ""),
            List::Card(id) => (self.known.cards.iter().find(|c| c.id == *id).map_or("", |c| &c.name), ""),
        };
        l.back.dress(ui, ink, false)?;
        let does = if what == "blue" { &self.known.blue_does } else { &self.known.wifi_does };
        if let Some(t) = &mut l.turn {
            t.work(matches!(does, Some(Doing::TurnOn | Doing::TurnOff)));
            t.dress(ui, ink, self.known.on(what))?;
        }
        l.thumb.ink(ink)?;
        l.fill.1.SetColor(color(ink, 1.0))?;
        // Only its upper end, so that nothing large is drawn for a few words.
        let drawn = Some((ink, hue, name.to_string()));
        if l.drawn != drawn {
            l.head.redraw(ui, (WIDE, HEAD), |c| ui.text.draw(c.dc, name, WHAT, (58.0, 0.0, 200.0, HEAD), &c.color(ink, 0.95)?))?;
            if l.drawn.replace((ink, hue, name.into())).is_some() {
                for ((row, line), at) in l.rows.iter_mut().zip(&l.lines).zip(&l.boxes) {
                    row.draw(ui, line, *at, ink, hue, false)?;
                }
            }
        }
        for (i, s) in &mut l.voices {
            match l.lines[*i].kind {
                LineKind::Voice(level, _) => s.go(ui, ink, Self::sound_sign(level, level <= 0.0), &l.lines[*i].text, level, time)?,
                LineKind::Shine(level, _) => s.go(ui, ink, '\u{e706}', &l.lines[*i].text, level, time)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Scrolls to where a password is typed, with the network above it.
    pub fn reveal(&mut self, ui: &Ui) -> Result<()> {
        let high = self.tall - self.plan.top - HEAD - 8.0;
        let Some(l) = &self.list else { return Ok(()) };
        let Some(i) = l.lines.iter().position(|l| matches!(l.kind, LineKind::Key(_))) else { return Ok(()) };
        let ((_, y, _, h), to) = (l.boxes[i], l.scroll.to());
        let by = (y - ENTRY - to).min(0.0) + (y + h + 6.0 - high - to).max(0.0);
        self.lift(ui, None)?;
        self.scroll(ui, by, false)
    }

    /// Moves a list by so many DIPs.
    pub fn scroll(&mut self, ui: &Ui, by: f32, finger: bool) -> Result<()> {
        let high = self.tall - self.plan.top - HEAD - 8.0;
        let Some(l) = &mut self.list else { return Ok(()) };
        l.scroll.go(ui, &l.inner, l.scroll.to() + by, l.tall - high, finger).map(|_| ())
    }

    // ---- What is pointed at ----

    fn spots(&self) -> Vec<Spot> {
        let spot = |at, round, what| Spot { at, round, what };
        let own = |r: &Round, what| spot((r.at.0 - AROUND, r.at.1 - AROUND, r.at.2, r.at.3), r.at.3 / 2.0, what);
        if self.edit.is_some() {
            return self.edit_spots();
        }
        let mut all = vec![];
        all.extend(self.song.spots(&self.known, self.plan.top));
        if let Some(l) = self.list.as_ref().filter(|l| !l.leaving) {
            all.push(own(&l.back, What::Back));
            all.extend(l.turn.iter().map(|t| own(t, What::Turn)));
            let now = |b: &Area| (b.0, b.1 + self.plan.top + HEAD - l.scroll.now(), b.2, b.3);
            if let Some((_, b)) = l.lines.iter().zip(&l.boxes).find(|(l, _)| matches!(l.kind, LineKind::Key(_))) {
                let [_, eye, join] = field(now(b));
                all.extend([spot(eye, 10.0, What::Eye), spot(join, 10.0, What::Join)]);
            }
            all.extend(l.lines.iter().zip(&l.boxes).enumerate().filter_map(|(i, (line, b))| {
                let at = now(b);
                match line.kind {
                    LineKind::Title | LineKind::Key(_) => None,
                    LineKind::Voice(..) | LineKind::Shine(..) => Some(spot(at, 13.0, What::Voice(i))),
                    LineKind::Entry => Some(spot(at, 13.0, What::Line(i))),
                }
            }));
            return all;
        }
        for (i, c) in self.cells.iter().enumerate() {
            let (x, y, w, h) = self.on_grid(c.at);
            // The arrow first, as it is on the piece.
            all.extend(c.arrow().map(|a| spot((x + a.0, y + a.1, a.2, a.3), ROUNDING, What::More(i))));
            let to = c.arrow().map_or(w, |a| a.0);
            all.push(spot((x, y, to, h), ROUNDING, if c.piece.slides() { What::Slide(i) } else { What::Cell(i) }));
        }
        all.push(own(&self.settings, What::Settings));
        all.push(own(&self.pencil, What::Pencil));
        if let Some(i) = &self.items {
            let from = (WIDE - i.wide, self.tall - capsule::TALL + 4.0);
            all.extend(i.parts.iter().map(|(part, x, w)| spot((from.0 + x, from.1, *w, capsule::TALL - 8.0), 10.0, What::Part(*part))));
        }
        all
    }

    fn within(&self, (x, y): (i32, i32)) -> (f32, f32) {
        ((x - self.area.left) as f32 / self.scale, (y - self.upper()) as f32 / self.scale)
    }

    /// Whether something is scrolled out of sight at this height.
    fn hidden(&self, what: What, y: f32) -> bool {
        match what {
            What::Line(_) | What::Voice(_) | What::Eye | What::Join => !(self.plan.top + HEAD..self.tall - 8.0).contains(&y),
            What::Cell(_) | What::Slide(_) | What::More(_) | What::Remove(_) | What::Size(_) =>
                !(self.plan.grid - 4.0..self.plan.grid + self.plan.seen + 4.0).contains(&y),
            What::Extra(_) => self.unseen(y),
            _ => false,
        }
    }

    fn at(&self, (x, y): (f32, f32)) -> Option<Spot> {
        self.spots().into_iter().find(|s| x >= s.at.0 && x < s.at.0 + s.at.2 && y >= s.at.1 && y < s.at.1 + s.at.3 && !self.hidden(s.what, y))
    }

    /// Whether a place on the screen is on one of the panes, and not between them.
    pub fn holds(&self, at: (i32, i32)) -> bool {
        let [main, song] = self.panes().map(|a| stage::inside(&self.on_screen(a), at));
        main || song && self.song.on && self.edit.is_none()
    }

    /// The button for something, with the part of it that is meant, and where it is.
    fn button(&mut self, what: What) -> Option<(&mut Round, (f32, f32), (f32, f32))> {
        let song = self.song.y(self.plan.top);
        let from = match what {
            What::Cell(i) | What::More(i) => {
                let at = self.on_grid(self.cells.get(i)?.at);
                let (r, part) = self.cells[i].button(matches!(what, What::More(_)))?;
                return Some((r, part, (at.0, at.1)));
            }
            What::Extra(_) => (-AROUND, self.plan.top - AROUND + 58.0),
            What::Key(_) | What::Act(_) => (-AROUND, song - AROUND),
            _ => (-AROUND, -AROUND),
        };
        let r = match what {
            What::Settings => &mut self.settings,
            What::Pencil => &mut self.pencil,
            What::Key(i) => &mut self.song.keys[i],
            What::Act(i) => &mut self.song.acts[i],
            What::Back => &mut self.list.as_mut()?.back,
            What::Turn => self.list.as_mut()?.turn.as_mut()?,
            What::Extra(i) => self.extra(i)?,
            What::Edit(i) => self.edit_button(i)?,
            _ => return None,
        };
        let wide = r.at.2;
        Some((r, (0.0, wide), from))
    }

    /// Lights up what the pointer is on, or nothing.
    fn lift(&mut self, ui: &Ui, to: Option<What>) -> Result<()> {
        if self.lit == to {
            return Ok(());
        }
        let was = std::mem::replace(&mut self.lit, to);
        if let Some((r, ..)) = was.and_then(|w| self.button(w)) {
            r.hover_part(ui, None)?;
        }
        if let Some((r, part, _)) = to.and_then(|w| self.button(w)) {
            r.hover_part(ui, Some(part))?;
        }
        let wide = self.spots().into_iter().find(|s| Some(s.what) == to && matches!(s.what, What::Song | What::Now(_) | What::Part(_) | What::Remove(_) | What::Size(_) | What::Eye | What::Join));
        self.mark(ui, wide)?;
        let line = match to { Some(What::Line(i)) => Some(i), _ => None };
        self.list.as_mut().map_or(Ok(()), |l| {
            let at = line.and_then(|i| l.boxes.get(i)).map(|b| pixels(ui, 0.0, (b.0, b.1 + 1.0, b.2, b.3 - 2.0)));
            l.thumb.go(ui, at, true)
        })
    }

    fn mark(&mut self, ui: &Ui, spot: Option<Spot>) -> Result<()> {
        if let Some(s) = &spot {
            self.thumb.round(ui, s.round)?;
        }
        self.thumb.go(ui, spot.map(|s| pixels(ui, AROUND, s.at)), true)
    }

    /// The pointer moved, or left. What is held follows it.
    pub fn over(&mut self, ui: &Ui, at: Option<(i32, i32)>) -> Result<Option<Do>> {
        let Some(to) = at.map(|a| self.within(a)) else {
            if self.held.is_none() {
                self.lift(ui, None)?;
            }
            return Ok(None);
        };
        let Some(h) = &mut self.held else {
            let what = self.at(to).map(|s| s.what);
            self.lift(ui, what)?;
            return Ok(None);
        };
        h.moved |= (to.0 - h.from.0).hypot(to.1 - h.from.1) > 4.0;
        let (what, from, moved) = (h.what, h.from, h.moved);
        if self.edit.is_some() && moved {
            match what {
                What::Cell(i) => return self.drag(ui, i, to).map(|_| None),
                What::Size(i) => return self.pull(ui, i, to.0 - from.0).map(|_| None),
                What::Extra(i) if to.1 > self.plan.grid - 30.0 => return self.draw_out(ui, i, to).map(|_| None),
                _ => {}
            }
        }
        match what {
            What::Slide(_) | What::Voice(_) if moved => self.slide(ui, what, to.0),
            _ => {
                self.give(ui, what, from, to)?;
                Ok(None)
            }
        }
    }

    /// Sets a slider to where the pointer is.
    fn slide(&mut self, ui: &Ui, what: What, x: f32) -> Result<Option<Do>> {
        let level = match what {
            What::Slide(i) => {
                let from = PAD + self.cells[i].at.0;
                self.cells[i].track().map_or(0.0, |t| t.value(x - from))
            }
            What::Voice(i) => self.voice(i).map_or(0.0, |s| s.value(x)),
            _ => return Ok(None),
        };
        self.set(ui, what, level, 45)
    }

    fn voice(&mut self, i: usize) -> Option<&mut Slider> {
        self.list.as_mut()?.voices.iter_mut().find(|v| v.0 == i).map(|v| &mut v.1)
    }

    /// Which slider a piece in the grid is.
    fn which(&self, i: usize) -> Slide {
        if self.cells[i].piece == Piece::Screen { Slide::Screen } else { Slide::Sound }
    }

    fn set(&mut self, ui: &Ui, what: What, level: f32, time: u64) -> Result<Option<Do>> {
        let (ink, hue) = (self.ink(), self.hue());
        let level = level.clamp(0.0, 1.0);
        match what {
            What::Slide(i) => {
                let which = self.which(i);
                let sign = match which { Slide::Screen => '\u{e706}', Slide::Sound => Self::sound_sign(level, false) };
                match which {
                    Slide::Sound => self.known.sound = Some((level, false)),
                    Slide::Screen => match &mut self.known.screen {
                        Some(s) => *s = level,
                        None => self.known.monitors.iter_mut().take(1).for_each(|m| m.2 = level),
                    },
                }
                if let Some(t) = self.cells[i].track() {
                    t.go(ui, ink, hue, sign, level, false, time)?;
                }
                Ok(Some(Do::Level(which, level)))
            }
            What::Voice(i) => {
                let Some(line) = self.list.as_mut().and_then(|l| l.lines.get_mut(i)) else { return Ok(None) };
                let name = line.text.clone();
                let (sign, does) = match &mut line.kind {
                    LineKind::Voice(now, exe) => {
                        *now = level;
                        (Self::sound_sign(level, level <= 0.0), Do::Voice(exe.clone(), level))
                    }
                    LineKind::Shine(now, id) => {
                        *now = level;
                        ('\u{e706}', Do::Monitor(id.clone(), level))
                    }
                    _ => return Ok(None),
                };
                if let Some(s) = self.voice(i) {
                    s.go(ui, ink, sign, &name, level, time)?;
                }
                Ok(Some(does))
            }
            _ => Ok(None),
        }
    }

    /// Something swells and gives way below the finger.
    fn give(&mut self, ui: &Ui, what: What, from: (f32, f32), to: (f32, f32)) -> Result<()> {
        if let What::Slide(i) = what {
            return self.cells[i].track().map_or(Ok(()), |t| t.hold(ui, true));
        }
        if self.edit.is_some() && matches!(what, What::Cell(_)) {
            return Ok(());
        }
        self.button(what).map_or(Ok(()), |(r, _, at)| r.press(ui, (from.0 - at.0, from.1 - at.1), (to.0 - at.0, to.1 - at.1)))
    }

    pub fn holding(&self) -> bool {
        self.held.is_some()
    }

    /// Whether a press is on the sign of the sound, which mutes it.
    fn mutes(&self, what: What, x: f32) -> bool {
        matches!(what, What::Slide(i) if self.which(i) == Slide::Sound && x - PAD - self.cells[i].at.0 < SIGN)
    }

    /// True if something was taken hold of. A slider goes there at once.
    pub fn down(&mut self, ui: &Ui, at: (i32, i32)) -> Result<(bool, Option<Do>)> {
        let at = self.within(at);
        let Some(spot) = self.at(at) else { return Ok((false, None)) };
        self.held = Some(Held { what: spot.what, from: at, moved: false, grab: (0.0, 0.0), before: self.all.clone() });
        if let (true, What::Cell(i)) = (self.edit.is_some(), spot.what) {
            self.take(ui, i, at)?;
            return Ok((true, None));
        }
        // Muting waits for what the finger does next.
        if self.mutes(spot.what, at.0) {
            return Ok((true, None));
        }
        self.give(ui, spot.what, at, at)?;
        Ok((true, self.slide(ui, spot.what, at.0)?))
    }

    pub fn up(&mut self, ui: &Ui, at: (i32, i32)) -> Result<Option<Do>> {
        let Some(h) = self.held.take() else { return Ok(None) };
        match h.what {
            What::Cell(_) | What::Size(_) if self.edit.is_some() => return self.drop_piece(ui, h),
            What::Slide(i) => {
                if let Some(t) = self.cells[i].track() {
                    t.hold(ui, false)?;
                }
                return Ok((self.mutes(h.what, h.from.0) && !h.moved).then_some(Do::Mute));
            }
            What::Voice(_) => return Ok(None),
            what => self.button(what).map_or(Ok(()), |(r, ..)| r.release(ui))?,
        }
        // Letting go far away means that one thought better of it.
        let (x, y) = self.within(at);
        let spot = self.spots().into_iter().find(|s| s.what == h.what);
        let counts = spot.is_some_and(|s| {
            x > s.at.0 - 18.0 && x < s.at.0 + s.at.2 + 18.0 && y > s.at.1 - 18.0 && y < s.at.1 + s.at.3 + 18.0
        });
        if self.edit.is_some() {
            return if counts { self.edits(ui, h.what) } else { Ok(None) };
        }
        Ok(self.does(h.what).filter(|_| counts))
    }

    fn does(&self, what: What) -> Option<Do> {
        Some(match what {
            What::Cell(i) => self.clicks(&self.cells.get(i)?.piece),
            What::More(i) => Do::List(face(&self.known, &self.cells.get(i)?.piece).list?),
            What::Settings => Do::Open("ms-settings:"),
            What::Pencil => Do::Edit(true),
            What::Part(p) => Do::Part(p),
            What::Key(i) => Do::Play(["back", "toggle", "next"][i]),
            What::Song => Do::Player,
            What::Now(i) | What::Act(i) => return self.now_does(i, matches!(what, What::Act(_))),
            What::Back => Do::Back,
            What::Turn => Do::Turn(if self.open_list() == Some(List::Blue) { "blue" } else { "wifi" }),
            What::Line(i) => self.list.as_ref()?.lines.get(i)?.act.clone(),
            What::Eye => Do::KeySeen,
            What::Join => Do::KeyUse,
            _ => return None,
        })
    }

    fn clicks(&self, piece: &Piece) -> Do {
        let k = &self.known;
        match piece {
            Piece::Wifi if piece::wired(k) => Do::Open("ms-settings:network"),
            Piece::Wifi => Do::Turn("wifi"),
            Piece::Blue => Do::Turn("blue"),
            Piece::Air => Do::Turn("air"),
            Piece::Dark => Do::Turn("dark"),
            Piece::Night if k.asked && k.night.is_none() => Do::Open("ms-settings:nightlight"),
            Piece::Night => Do::Turn("night"),
            Piece::Quiet if k.asked && k.quiet.is_none() => Do::Open("ms-settings:notifications"),
            Piece::Quiet => Do::Turn("quiet"),
            Piece::Mic => Do::Turn("mic"),
            Piece::Captions => Do::Captions,
            Piece::Access => Do::Open("ms-settings:easeofaccess"),
            Piece::Project => Do::Project,
            Piece::Battery => Do::List(List::Power),
            Piece::Saver => Do::Open("ms-settings:batterysaver"),
            Piece::Awake => Do::Awake(if k.awake.is_some() { None } else { Some(None) }),
            Piece::Load => Do::Open("taskmgr.exe"),
            Piece::Lock => Do::Lock,
            Piece::Shot => Do::Capture,
            Piece::Timer => Do::Timer,
            Piece::Tasks => Do::Island("tasks"),
            Piece::Limits => Do::Island("ai"),
            Piece::Clips => Do::Island("clips"),
            Piece::Shelf => Do::Island("shelf"),
            Piece::Moment(id) => Do::Moment(id.clone()),
            Piece::Card(id) => match k.cards.iter().find(|c| c.id == *id) {
                Some(c) if !c.actions.is_empty() => Do::List(List::Card(id.clone())),
                _ => Do::Nothing,
            },
            Piece::Screen | Piece::Sound => Do::Nothing,
        }
    }

    /// The wheel moves a list, or changes the slider below the pointer.
    pub fn wheel(&mut self, ui: &Ui, at: (i32, i32), by: f32) -> Result<Option<Do>> {
        let to = self.within(at);
        match self.at(to).map(|s| s.what) {
            Some(what @ What::Slide(_)) => return self.nudge(ui, what, by * 0.02, GLIDE),
            // The same as it does in the capsule.
            Some(What::Part(Part::Quick)) => return Ok(Some(Do::Louder(by))),
            _ if self.on_drawer(to.1) => self.scroll_drawer(ui, -by * 70.0, finger(by))?,
            _ if self.open_list().is_some() => {
                // Their light is not a part of the list, and would stay behind.
                if matches!(self.lit, Some(What::Eye | What::Join)) {
                    self.lift(ui, None)?;
                }
                return self.scroll(ui, -by * 66.0, finger(by)).map(|_| None);
            }
            _ => self.scroll_grid(ui, -by * 66.0, finger(by))?,
        }
        // What marks a piece does not move with it.
        if self.held.is_none() && self.moves() > 0 {
            self.lift(ui, None)?;
        }
        Ok(None)
    }

    fn nudge(&mut self, ui: &Ui, what: What, by: f32, time: u64) -> Result<Option<Do>> {
        let now = match what {
            What::Slide(i) => self.cells[i].track().map(|t| t.level),
            What::Voice(i) => self.voice(i).map(|s| s.level),
            _ => None,
        };
        now.map_or(Ok(None), |n| self.set(ui, what, n + by, time))
    }

    // ---- The keyboard ----

    /// Goes to what is next in a direction. A slider takes left and right itself.
    pub fn step(&mut self, ui: &Ui, (dx, dy): (f32, f32)) -> Result<Option<Do>> {
        if let Some(what @ (What::Slide(_) | What::Voice(_))) = self.lit.filter(|_| dx != 0.0) {
            return self.nudge(ui, what, dx * 0.05, GLIDE);
        }
        let all = self.stops();
        // The first press goes to the first piece, or the first entry of a list.
        let first = all.iter().position(|s| matches!(s.what, What::Cell(_) | What::Slide(_) | What::Back));
        let from = all.iter().position(|s| Some(s.what) == self.lit);
        let places: Vec<Area> = all.iter().map(|s| s.at).collect();
        let to = if from.is_none() { first } else { toward(&places, from, (dx, dy)) };
        if let Some(what) = to.map(|i| all[i].what) {
            self.focus(ui, what)?;
        }
        Ok(None)
    }

    /// What the keys go to. Taking off and resizing have keys of their own.
    fn stops(&self) -> Vec<Spot> {
        let mut all = self.spots();
        all.retain(|s| !matches!(s.what, What::Remove(_) | What::Size(_)));
        all
    }

    /// The next one, or the one before, all the way round.
    pub fn next(&mut self, ui: &Ui, by: i32) -> Result<()> {
        let all = self.stops();
        let from = all.iter().position(|s| Some(s.what) == self.lit);
        let n = all.len() as i32;
        if n > 0 {
            let to = from.map_or(if by > 0 { 0 } else { n - 1 }, |i| (i as i32 + by).rem_euclid(n));
            self.focus(ui, all[to as usize].what)?;
        }
        Ok(())
    }

    fn focus(&mut self, ui: &Ui, what: What) -> Result<()> {
        self.lift(ui, Some(what))?;
        let find = |me: &Self| me.spots().into_iter().find(|s| s.what == what);
        // It scrolls to where it can be seen.
        let (low, high) = match what {
            What::Line(_) | What::Voice(_) => (self.plan.top + HEAD + 4.0, self.tall - 12.0),
            What::Cell(_) | What::Slide(_) | What::More(_) => (self.plan.grid, self.plan.grid + self.plan.seen),
            What::Extra(_) => (self.plan.top + 58.0, self.plan.top + 58.0 + piece::HIGH * 2.0 + piece::GAP * 2.0),
            _ => (f32::MIN, f32::MAX),
        };
        let mut at = find(self).map_or((0.0, low, 0.0, 0.0), |s| s.at);
        at.1 += self.ahead(what);
        let by = (at.1 - low).min(0.0) + (at.1 + at.3 - high).max(0.0);
        match what {
            What::Line(_) | What::Voice(_) => self.scroll(ui, by, false)?,
            What::Extra(_) => self.scroll_drawer(ui, by, false)?,
            _ => self.scroll_grid(ui, by, false)?,
        }
        let ahead = self.ahead(what);
        let spot = find(self).filter(|s| !matches!(s.what, What::Line(_))).map(|s| Spot { at: (s.at.0, s.at.1 + ahead, s.at.2, s.at.3), ..s });
        self.mark(ui, spot)
    }

    /// What Enter does.
    pub fn enter(&mut self, ui: &Ui) -> Result<Option<Do>> {
        let Some(what) = self.lit else { return Ok(None) };
        if let What::Slide(i) = what {
            return Ok((self.which(i) == Slide::Sound).then_some(Do::Mute));
        }
        if self.edit.is_some() {
            if let What::Cell(i) = what {
                let h = Held { what: What::Size(i), from: (0.0, 0.0), moved: false, grab: (0.0, 0.0), before: self.all.clone() };
                let done = self.drop_piece(ui, h)?;
                self.lift(ui, Some(what))?;
                return Ok(done);
            }
            return self.edits(ui, what);
        }
        if let Some((r, ..)) = self.button(what) {
            r.tap(ui)?;
        }
        Ok(self.does(what))
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        let _ = GONE.compare_exchange(self.window.0 as isize, 0, Relaxed, Relaxed);
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Known {
        Known {
            asked: true, wifi: Some(true), blue: Some(false), air: Some(false), screen: Some(0.5), sound: Some((0.3, false)), timer: Some(Clock::default()),
            status: Status { battery: Some((80, false)), ..Default::default() }, ..Default::default()
        }
    }

    fn shown(k: &Known) -> Vec<Tile> {
        let all = piece::first();
        there(&all, k).into_iter().map(|i| all[i].clone()).collect()
    }

    #[test]
    fn it_fits_whatever_there_is_and_however_small_the_screen_is() {
        let less = [full(), Known { screen: None, ..full() }, Known { sound: None, timer: None, ..full() }, Known { blue: None, ..full() }, Known::default()];
        for k in less {
            for tall in [MOST_HIGH, 640.0, 560.0, 480.0] {
                for editing in [false, true] {
                    let p = plan(&shown(&k), tall, editing);
                    let above = if editing { p.top } else { p.song() };
                    assert!(above >= -0.01 && p.top < p.grid && p.seen <= p.whole, "{p:?}");
                    assert!((p.grid + p.seen + OVER + LOW - tall).abs() < 0.01, "its lower end stays");
                    assert!(p.seen == p.whole || tall < 660.0, "all of it at once on a usual screen: {tall} {editing} {p:?}");
                }
            }
        }
    }

    /// What is held must not move when the drawer comes.
    #[test]
    fn the_grid_stays_where_it_is_when_it_is_changed() {
        let tiles = shown(&full());
        let (a, b) = (plan(&tiles, MOST_HIGH, false), plan(&tiles, MOST_HIGH, true));
        assert_eq!((a.grid, a.places), (b.grid, b.places));
    }

    #[test]
    fn arrows_go_where_they_point() {
        let places = plan(&shown(&full()), MOST_HIGH, false).places;
        let go = |from: usize, way| toward(&places, Some(from), way);
        // Wi-Fi and Bluetooth, four small ones, then the sliders.
        assert_eq!((go(0, (1.0, 0.0)), go(0, (0.0, 1.0)), go(3, (-1.0, 0.0)), go(1, (1.0, 0.0))), (Some(1), Some(2), Some(2), None));
        assert_eq!((go(6, (0.0, 1.0)), toward(&places, None, (0.0, 1.0))), (Some(7), Some(0)));
    }

    #[test]
    fn names_say_what_it_is_connected_to() {
        let mut k = Known { name: Some("Home".into()), ..full() };
        let wifi = |k: &Known| {
            let f = face(k, &Piece::Wifi);
            (f.title, f.state, f.short, f.on)
        };
        let is = |a: &str, b: &str, c: &str, on| (a.to_string(), b.to_string(), c.to_string(), on);
        assert_eq!(wifi(&k), is("Wi-Fi", "Home", "Home", true));
        k.turn("wifi");
        assert_eq!(wifi(&k), is("Wi-Fi", "Off", "Wi-Fi", false));
        k.wifi = None;
        k.status.net = crate::status::Net::Wire;
        assert_eq!(wifi(&k), is("Network", "Connected", "Network", true));
        k.blue = None;
        assert!(!k.has(&Piece::Blue) && k.has(&Piece::Air));
    }

    #[test]
    fn a_password_is_typed_and_not_told() {
        let mut k = Secret::default();
        "secret 1".chars().for_each(|c| k.put(c));
        assert_eq!((k.text.as_str(), k.note, k.shows(64).as_str(), k.shows(3).as_str()), ("secret 1", "", "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}", "\u{2022}\u{2022}\u{2022}"));
        k.put('\u{1780}');
        assert_eq!((k.text.len(), k.note), (8, "Only English letters"));
        k.seen = true;
        assert_eq!(k.shows(3), "t 1");
        assert!(!format!("{:?}", LineKind::Key(k)).contains("secret"));
    }

    #[test]
    fn an_entry_stays_the_same_one_wherever_it_goes() {
        let l = |text: &str, on| Line { on, ..line(text, ' ', Do::Nothing) };
        let old = [l("Work", true), l("Home", false), l("Cafe", false), title("Cafe")];
        let new = [l("Home", true), l("Work", false), title("Cafe"), l("New", false), l("Home", false)];
        assert_eq!(again(&old, &new), [Some(1), Some(0), Some(3), None, None]);
    }

    #[test]
    fn entries_follow_each_other() {
        let (boxes, tall) = below(&[title("A"), line("b", ' ', Do::Nothing), line("c", ' ', Do::Nothing)]);
        assert_eq!((boxes[1].1, boxes[2].1, tall), (TITLE, TITLE + ENTRY, TITLE + ENTRY * 2.0));
    }
}
