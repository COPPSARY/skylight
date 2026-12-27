//! Ties state, views and windows together on the UI thread.

use crate::config::{Config, Hide, Memory as Shown, Motion};
use crate::guide::{self, Stage};
use crate::island::pull::{self, Bend, Pull, Step};
use crate::island::state::{Edge, Kind, State, View};
use crate::settings::Settings;
use crate::shape::Shape;
use crate::sources::levels::Levels;
use crate::sources::voice::Trouble;
use crate::sources::{self, ai, behind, lyrics, media, memory, notices, power, Event};
use crate::render::icons;
use crate::ui::{Layer, Ui};
use crate::views::parts::icon;
use crate::views::ai::Ai;
use crate::views::call::{self, Call};
use crate::views::focus::{Change, Focus};
use crate::views::memory::{Memory, CALM, HIGH};
use crate::views::menu::{Menu, Page};
use crate::views::music::Music;
use crate::views::notice::{Notice, ICON};
use crate::views::launcher::LauncherView;
use crate::views::run::Runs;
use crate::views::status::{Status, StatusView};
use crate::views::voice::Voice;
use crate::views::{left, Activity, Camera, Column, Form, Pointer, EXPANDED_WIDTH, PILL};
use crate::window::{self, Windows, CANVAS};
use crate::{connect, launch};
use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::UI::Composition::{CompositionStretch, CompositionSurfaceBrush};

#[path = "options.rs"]
mod options;
// A Mac offers the calls of Windows, so it runs the same file.
#[cfg_attr(any(windows, target_os = "macos"), path = "windows/app.rs")]
#[cfg_attr(target_os = "linux", path = "linux/app.rs")]
mod os;

/// Argument that lets a new process wait for the old one.
pub const AGAIN: &str = "--again";
const IDLE: (f32, f32) = (126.0, PILL);
const GAP: f32 = 8.0;
/// Canvas below the island, for springs that overshoot.
const SPARE: f32 = 40.0;
/// Pause before opening, so passing over does not count.
const OPEN: Duration = Duration::from_millis(110);
/// Pause before closing, so slipping off the edge does not count.
const CLOSE: Duration = Duration::from_millis(300);
/// Paused music leaves the island after this long.
const REST: Duration = Duration::from_secs(90);
/// How long a shortcut keeps the island open.
const KEYED: Duration = Duration::from_secs(6);
const ALERT: Duration = Duration::from_secs(5);
/// Chargers and headsets say less.
const BRIEF: Duration = Duration::from_millis(3600);
/// Called back over an app window, it opens only after this long.
const LINGER: Duration = Duration::from_millis(550);
const LOOK: Duration = Duration::from_millis(250);
/// Height of a bar split round a camera: the camera's, unless that is too low
/// for the artwork.
fn row(camera: f32) -> f32 {
    camera.max(28.0)
}
/// What was last laid out: the view, the widths of the bar's parts, the camera,
/// whether the bar is split round it and the card that opened from it.
type Laid = (View, (f32, f32), Option<Camera>, bool, Option<Opened>);
/// Least width of one side of the card that opens from a split bar.
const SIDE: f32 = 310.0;
/// Length of each side of the short split bar, with one thing on it, and with
/// two.
const WING_ALONE: f32 = 44.0;
const WING: f32 = 72.0;
/// Air above and below the line between its two sides.
const SEAM_GAP: f32 = 14.0;
/// Corners of a bar beside a camera, like the camera's own.
const NOTCH_ROUND: f32 = 12.0;
/// Enough when nothing waits on the answer.
#[cfg(target_os = "macos")]
const GLANCE: Duration = Duration::from_secs(3);
/// How long it stays when called without the pointer reaching it.
const CALLED: Duration = Duration::from_millis(1500);
/// Part of the top edge that calls the island.
const CALL: f32 = 200.0;

#[derive(Clone, Copy)]
#[repr(usize)]
enum Timer {
    Open = 1,
    Close,
    Alert,
    Trim,
    /// Clock and lyrics while music is open.
    Tick,
    /// Music paused for a while.
    Rest,
    /// Clears finished AI sessions.
    Tidy,
    /// Watches questions waiting for an answer.
    Asks,
    /// Watches a finished session that waits for a reply.
    Desks,
    /// Someone in the call stopped talking.
    Talk,
    /// Builds and the focus timer.
    Second,
    /// Keeps limits and their age honest while nothing happens.
    Minute,
    /// The fingers left the touchpad.
    Quiet,
    /// A pull has sprung back.
    Still,
    /// Looks for app windows in the way.
    Look,
    /// Reads memory use.
    Memory,
}

pub struct App {
    ui: Ui,
    windows: Windows,
    main: Shape,
    bubble: Shape,
    views: Views,
    state: State,
    shown: Option<Laid>,
    /// The card open below a split bar.
    opened: Option<Opened>,
    /// The camera housing the island hangs from, showing its bar below.
    camera: Option<Camera>,
    /// How often it looks around now.
    #[cfg(target_os = "macos")]
    looking: Duration,
    config: Config,
    events: Receiver<Event>,
    player: Sender<media::Command>,
    levels: Levels,
    notices: notices::Notices,
    chat: Option<sources::voice::Remote>,
    /// The chat app was asked, and has not answered.
    waiting: bool,
    /// Why it is not connected.
    trouble: Option<Trouble>,
    /// The step of the guide the Calls page shows, and whether the website of
    /// that step was opened.
    step: Option<guide::Step>,
    gone: bool,
    hover: bool,
    /// The keyboard is ours, and the window that had it before.
    keys: Option<os::Before>,
    pressed: bool,
    /// The current press already did something, so its release must not.
    spent: bool,
    fullscreen: bool,
    /// The gesture that moves the island now.
    pull: Pull,
    /// Where on the screen the island was grabbed.
    press: Option<(i32, i32)>,
    lean: f32,
    edge: Edge,
    /// Width of the bar when it was last seen.
    usual: f32,
    /// Width of the island when it was last closed.
    rested: f32,
    /// What is drawn and what takes input, as canvas (left, right, bottom).
    /// Input keeps covering what shrank away under the pointer.
    drawn: Area,
    area: Area,
    /// Canvas x where the shown view starts.
    start_x: f32,
    /// Where the pointer was when the island closed under it.
    parked: Option<(i32, i32)>,
    /// Alerts waiting until the island is free.
    later: Vec<Kind>,
    /// Player the focus timer paused for a break.
    hushed: Option<String>,
    /// Shortcuts another app already has.
    taken: Vec<String>,
    power: power::Power,
    /// Memory is low, until it is well below that again.
    tight: bool,
    beat: u32,
    settings: Option<Settings>,
    /// Colour as the sliders have it. Black alone would forget its hue.
    hsv: (f32, f32, f32),
    /// The screen behind the island, for glass, and its size in pixels.
    screen: CompositionSurfaceBrush,
    seen: Option<(u32, u32)>,
    behind: Option<behind::Behind>,
    /// The user's picture, and the file it came from.
    picture: CompositionSurfaceBrush,
    loaded: Option<String>,
    choosing: bool,
    /// Leads to the settings. Sits in the bubble beside the open island.
    gear: Layer,
    /// Line between the two sides of a card, and how long it was drawn.
    seam: Layer,
    ruled: f32,
    geared: bool,
    /// The pointer is on it.
    lit: bool,
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    host: os::Host,
}

/// Every activity the app knows, separate from `App` so views and drawing
/// tools can be borrowed at the same time.
#[derive(Default)]
struct Views {
    music: Option<Music>,
    ai: Option<Ai>,
    notice: Option<Notice>,
    call: Option<Call>,
    /// A call the chat app tells more about. Shown instead of `call`.
    voice: Option<Voice>,
    runs: Option<Runs>,
    focus: Option<Focus>,
    status: Option<StatusView>,
    memory: Option<Memory>,
    launcher: Option<LauncherView>,
    menu: Option<Menu>,
}

impl Views {
    fn get(&mut self, kind: Kind) -> Option<&mut dyn Activity> {
        match kind {
            Kind::Music => self.music.as_mut().map(|v| v as _),
            Kind::Ai => self.ai.as_mut().map(|v| v as _),
            Kind::Notice => self.notice.as_mut().map(|v| v as _),
            Kind::Call => match &mut self.voice {
                Some(v) => Some(v as _),
                None => self.call.as_mut().map(|v| v as _),
            },
            Kind::Run => self.runs.as_mut().map(|v| v as _),
            Kind::Focus => self.focus.as_mut().map(|v| v as _),
            Kind::Status => self.status.as_mut().map(|v| v as _),
            Kind::Memory => self.memory.as_mut().map(|v| v as _),
            Kind::Launcher => self.launcher.as_mut().map(|v| v as _),
            Kind::Menu => self.menu.as_mut().map(|v| v as _),
        }
    }
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

/// Runs `f` unless the app is already busy further up the stack.
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn run() -> Result<()> {
    APP.set(Some(App::new()?));
    with(|a| {
        a.windows.hang(a.config.notch)?;
        a.dress()?;
        a.start(Timer::Minute, Duration::from_secs(60));
        a.start(Timer::Look, LOOK);
        let _ = power::start(a.windows.input);
        a.powered()?;
        sources::bluetooth::start();
        a.measure()?;
        sources::calls::start((call::ICON * a.ui.scale) as u32);
        a.set_keys();
        a.views.focus = Focus::new(&a.ui, &a.main, &a.bubble, a.config.focus, a.config.rest).ok();
        a.state.set_ready(Kind::Focus, a.config.focus_card);
        // To see how a trouble looks without being in a call.
        if guide::pretended().is_some() {
            let found = sources::calls::running().into_iter().find(|p| sources::voice::is(&p.1));
            a.call(found.map(|(pid, path)| sources::calls::Call {
                name: sources::voice::name(), icon: None, path, pids: vec![pid], since: ai::now(),
            }))?;
        }
        a.refresh()
    });
    // After the island is up, so the first readings have somewhere to go.
    with(|a| {
        for (tool, on) in [a.config.hooked, a.config.logged, a.config.agent].into_iter().enumerate() {
            if on && connect::available(tool) {
                // If this fails, the switch in settings stays off and says why
                // when clicked.
                let _ = connect::renew(tool, a.config.commands);
            }
        }
        ai::follow(a.config.logged);
        // Starting up leaves a lot behind.
        a.start(Timer::Trim, Duration::from_secs(8));
    });
    ai::start();
    let done = os::listen();
    APP.set(None);
    done
}

/// Canvas left, right and bottom.
type Area = (f32, f32, f32);

/// Input area of an open island, so shrinking never drops the pointer.
/// Places a long bar split round a camera, from the widths of its two parts and
/// the lengths of its two sides: where each part starts, and how far the middle
/// of the whole is from that of the camera. What is in a side keeps to its
/// outer end.
fn split_bar((_, second): (f32, f32), (one, other): (f32, f32), camera: f32) -> (f32, f32, f32) {
    let edge = (CANVAS.0 - camera) / 2.0;
    (edge - one, edge + camera + other - second, (other - one) / 2.0)
}

/// The card a split bar opens into.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Opened {
    /// Left edge and width on the canvas.
    from: f32,
    width: f32,
    /// Music on the left of the camera and the AI tools on the right.
    pair: bool,
    /// The full lyrics are open and take the AI tools' side.
    sung: bool,
}

/// Places that card, from how far the bar reaches to each side of the camera's
/// middle, and whether it has `both` music and AI on it. It only opens
/// outwards: no edge of the bar ends up outside it.
fn opened((left, right): (f32, f32), both: bool) -> Opened {
    let middle = CANVAS.0 / 2.0;
    if both {
        let (left, right) = (left.max(SIDE), right.max(SIDE));
        return Opened { from: middle - left, width: left + right, pair: true, sung: false };
    }
    // One card alone opens under its own side of the bar.
    let width = (left + right).max(EXPANDED_WIDTH);
    Opened { from: middle + (right - left - width) / 2.0, width, pair: false, sung: false }
}

fn cover(old: Area, new: Area) -> Area {
    (old.0.min(new.0), old.1.max(new.1), old.2.max(new.2))
}

impl App {
    fn new() -> Result<Self> {
        let config = Config::load();
        let mut state = State::new(config.wide, config.hide_when_idle);
        state.no_ai = !config.usage;
        let (windows, compositor, host) = os::open()?;
        let ui = Ui::new(compositor, windows.scale, moves(&config), config.font.as_deref())?;
        let (screen, picture) = (ui.c.CreateSurfaceBrush()?, ui.c.CreateSurfaceBrush()?);
        screen.SetStretch(CompositionStretch::Fill)?;
        picture.SetStretch(CompositionStretch::UniformToFill)?;
        let middle = CANVAS.0 / 2.0;
        let main = Shape::new(&ui, CANVAS, middle, IDLE)?;
        let bubble = Shape::new(&ui, CANVAS, middle, (PILL, PILL))?;
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2(CANVAS))?;
        // The bubble waits behind the main pill and slides out from under it.
        root.Children()?.InsertAtTop(&bubble.root)?;
        root.Children()?.InsertAtTop(&main.root)?;
        host.show(&root)?;
        let gear = ui.layer((PILL, PILL), |c| icon(c, &icons::GEAR, (PILL / 2.0, PILL / 2.0), 22.0, 0.85))?;
        bubble.pinned.Children()?.InsertAtTop(&gear.visual)?;
        let seam = ui.layer((1.0, 1.0), |_| Ok(()))?;
        main.content.Children()?.InsertAtTop(&seam.visual)?;
        Ok(Self {
            events: sources::connect(host.waker(&windows)),
            player: media::start((60.0 * windows.scale) as u32, (26.0 * windows.scale) as u32, config.favourite.clone()),
            chat: sources::voice::start((26.0 * windows.scale) as u32, &config.discord_app).ok(),
            waiting: false,
            trouble: guide::pretended(),
            step: None,
            gone: false,
            levels: Levels::start(),
            notices: notices::Notices::start(config.notify.clone(), (ICON * windows.scale) as u32),
            hsv: crate::theme::to_hsv(config.theme.tint),
            ui, windows, main, bubble, screen, picture,
            views: Views::default(),
            state,
            config,
            shown: None,
            opened: None,
            camera: None,
            #[cfg(target_os = "macos")]
            looking: LOOK,
            hover: false,
            keys: None,
            pressed: false,
            spent: false,
            fullscreen: false,
            pull: Pull::default(),
            press: None,
            lean: 0.0,
            edge: Edge::default(),
            usual: 0.0,
            power: power::Power::default(),
            tight: false,
            beat: 0,
            settings: None,
            seen: None,
            behind: None,
            loaded: None,
            choosing: false,
            rested: 0.0,
            drawn: (0.0, 0.0, 0.0),
            area: (0.0, 0.0, 0.0),
            start_x: 0.0,
            parked: None,
            later: vec![],
            hushed: None,
            taken: vec![],
            gear,
            seam,
            ruled: 0.0,
            geared: false,
            lit: false,
            host,
        })
    }

    /// Widths of the music and AI parts of the wide bar.
    fn parts(&mut self, view: View) -> (f32, f32) {
        let View::Bar { music, ai, .. } = view else { return (0.0, 0.0) };
        let mut wide = |on: bool, kind| {
            let part = self.views.get(kind).filter(|_| on);
            part.map_or(0.0, |a| a.size(Form::Bar(0.0)).0)
        };
        (wide(music, Kind::Music), wide(ai, Kind::Ai))
    }

    /// How long each side of the split bar is, left and right of the camera.
    /// With something on both, they are as long as each other.
    fn wings(&mut self, view: View) -> (f32, f32) {
        let View::Bar { music, ai, .. } = view else { return (0.0, 0.0) };
        if !self.config.split_long {
            let each = match (music, ai) {
                (true, true) => WING,
                (false, false) => 0.0,
                _ => WING_ALONE,
            };
            return (each, each);
        }
        let (first, second) = self.parts(view);
        if music && ai { (first.max(second), first.max(second)) } else { (first, second) }
    }

    /// How far a split bar reaches to each side of the camera's middle.
    fn reach(&mut self, camera: f32) -> (f32, f32) {
        let (music, ai) = self.state.sides();
        let (one, other) = self.wings(View::Bar { music, ai, bubble: None });
        (camera / 2.0 + one, camera / 2.0 + other)
    }

    /// Puts the views of an open card in their places, before they are
    /// measured, as their height hangs on their width.
    fn lay_out(&mut self, view: View) -> Result<Option<Opened>> {
        let View::Expanded(kind) = view else { return Ok(None) };
        let camera = self.camera.filter(|_| self.split() && matches!(kind, Kind::Music | Kind::Ai));
        let card = camera.map(|c| {
            let reach = self.reach(c.width);
            let both = self.state.sides() == (true, true);
            // A question or a piece of news has both sides to itself.
            let sung = self.state.paired && self.views.music.as_ref().is_some_and(Music::sings);
            Opened { pair: self.state.paired, sung, ..opened(reach, both) }
        });
        let column = |from, width| Column { from, width };
        let at = match card {
            Some(o) if o.pair => {
                let middle = CANVAS.0 / 2.0;
                let right = column(middle, o.from + o.width - middle);
                [(Kind::Music, Some(column(o.from, middle - o.from))), (Kind::Ai, Some(right))]
            }
            _ => {
                let one = card.map_or(Column::card(), |o| column(o.from, o.width));
                [(kind, Some(one)), (kind, None)]
            }
        };
        for (kind, at) in at {
            if let (Some(view), Some(at)) = (self.views.get(kind), at) {
                view.set_column(&self.ui, at)?;
            }
        }
        if let Some(music) = &mut self.views.music {
            music.set_beside(&self.ui, at[1].1.filter(|_| card.is_some_and(|o| o.pair)))?;
        }
        Ok(card)
    }

    /// Which side of the open card `x` is on, if it has two.
    fn side(&self, x: f32) -> Option<Kind> {
        let card = self.opened.filter(|o| o.pair)?;
        Some(if card.sung || card.from + x < CANVAS.0 / 2.0 { Kind::Music } else { Kind::Ai })
    }

    /// Where the view of `kind` starts within the open card.
    fn inset(&self, kind: Kind) -> f32 {
        let right = self.opened.filter(|o| o.pair && kind == Kind::Ai);
        right.map_or(0.0, |o| CANVAS.0 / 2.0 - o.from)
    }

    fn size(&mut self, view: View) -> (f32, f32) {
        let usual = self.usual_size(view);
        match self.camera {
            None => usual,
            // With nothing to say it is just the camera.
            Some(c) if view == View::Hidden => (c.width, 0.0),
            Some(c) if view == View::Idle => (c.width, c.height),
            // Split, the bar is in line with the camera.
            Some(c) if self.split() && matches!(view, View::Bar { .. }) => {
                let (one, other) = self.wings(view);
                (c.width + one + other, row(c.height))
            }
            Some(c) => match self.opened.filter(|o| o.pair && matches!(view, View::Expanded(_))) {
                // As tall as the taller of its two sides.
                Some(card) => {
                    let mut tall = |kind| self.views.get(kind).map_or(0.0, |a| a.size(Form::Expanded).1);
                    (card.width, tall(Kind::Music).max(tall(Kind::Ai)) + c.height)
                }
                None => (usual.0.max(c.width), usual.1 + c.height),
            },
        }
    }

    fn usual_size(&mut self, view: View) -> (f32, f32) {
        match view {
            View::Hidden => (IDLE.0, 0.0),
            View::Idle if self.state.quiet => (IDLE.0, 0.0),
            View::Idle => IDLE,
            View::Compact { main, .. } => self.views.get(main).map_or(IDLE, |a| a.size(Form::Compact)),
            View::Bar { .. } => {
                let (music, ai) = self.parts(view);
                if music + ai > 0.0 { (music + ai, PILL) } else { IDLE }
            }
            View::Expanded(kind) => self.views.get(kind).map_or(IDLE, |a| a.size(Form::Expanded)),
        }
    }

    /// The closed bar has a part on each side of the camera.
    fn split(&self) -> bool {
        self.camera.is_some() && self.config.notch_split
    }

    /// How far everything sits below its usual place, to clear a camera.
    fn below(&self) -> f32 {
        self.camera.map_or(0.0, |c| c.height)
    }

    /// Brings the screen in line with the state.
    fn refresh(&mut self) -> Result<()> {
        self.camera = self.windows.camera();
        let below = self.below();
        let split = self.split();
        // Its two sides are those of the wide bar.
        self.state.wide = self.config.wide || split;
        // A question or a piece of news takes the whole card.
        let news = self.views.ai.as_ref().is_some_and(Ai::has_news);
        self.state.paired = split && self.state.sides() == (true, true) && !news;
        let view = self.state.view();
        self.opened = self.lay_out(view)?;
        let card = self.opened;
        let size = self.size(view);
        let old = self.area;
        let parts = self.parts(view);
        // Where the two parts of the wide bar start, and how far the middle of
        // the island is from the middle of the screen.
        let (first, second, shift) = match self.camera {
            Some(c) if split && matches!(view, View::Bar { .. }) => split_bar(parts, self.wings(view), c.width),
            // Under a camera, the two may be narrower than what they hang from.
            _ => {
                let start = left(if parts.0 + parts.1 > 0.0 { parts.0 + parts.1 } else { size.0 });
                (start, start + parts.0, 0.0)
            }
        };
        let changed = self.shown != Some((view, parts, self.camera, split, card));
        if changed {
            self.shown = Some((view, parts, self.camera, split, card));
            let (shown, bubble) = match view {
                View::Hidden | View::Idle => (None, None),
                View::Compact { main, bubble } => (Some((main, Form::Compact)), bubble),
                View::Expanded(kind) => (Some((kind, Form::Expanded)), None),
                View::Bar { bubble, .. } => (None, bubble),
            };
            // Split and short, each side is half of the small pill, or with one
            // thing to show, the whole of it spread round the camera.
            let (music_part, ai_part) = match (view, self.camera) {
                (View::Bar { music, ai, .. }, Some(c)) if split && !self.config.split_long => {
                    let wing = self.wings(view).0;
                    let edge = (CANVAS.0 - c.width) / 2.0;
                    let (from, to) = (edge - wing, edge + c.width + wing);
                    if music && ai {
                        (Form::Wings(from, edge), Form::Wings(edge + c.width, to))
                    } else {
                        (Form::Wings(from, to), Form::Wings(from, to))
                    }
                }
                _ => (Form::Bar(first), Form::Bar(second)),
            };
            for kind in [Kind::Music, Kind::Ai, Kind::Notice, Kind::Call, Kind::Run, Kind::Focus, Kind::Status, Kind::Memory, Kind::Launcher, Kind::Menu] {
                if let Some(a) = self.views.get(kind) {
                    let form = match (view, kind) {
                        (View::Bar { music: true, .. }, Kind::Music) => music_part,
                        (View::Bar { ai: true, .. }, Kind::Ai) => ai_part,
                        (_, Kind::Ai) if card.is_some_and(|o| o.sung) => Form::Hidden,
                        (_, Kind::Music | Kind::Ai) if card.is_some_and(|o| o.pair) => Form::Expanded,
                        _ => shown.filter(|s| s.0 == kind).map_or(Form::Hidden, |s| s.1),
                    };
                    a.arrange(&self.ui, form)?;
                    a.bubble().show(&self.ui, bubble == Some(kind))?;
                }
            }
            if view == View::Expanded(Kind::Memory) {
                self.beat = 0;
                self.start(Timer::Memory, Duration::from_millis(10));
            }
            self.start(Timer::Trim, Duration::from_secs(3));
            // Come back above anything else that claimed the top.
            self.windows.place()?;
        }

        let pair = card.is_some_and(|o| o.pair);
        if pair {
            let tall = (size.1 - below - SEAM_GAP * 2.0).max(1.0);
            if tall != self.ruled {
                self.ruled = tall;
                self.seam.resize(&self.ui, (1.0, tall))?;
                self.seam.visual.SetOffset(self.ui.v3((CANVAS.0 / 2.0 - 0.5, SEAM_GAP)))?;
                self.seam.redraw(&self.ui, |c| c.line((0.5, 0.0), (0.5, tall), 1.0, &c.white(0.12)?))?;
            }
        }
        self.seam.show(&self.ui, pair)?;

        let open = matches!(view, View::Expanded(_));
        // Split and closed, everything is in the row of the camera. Else it is
        // below it.
        let beside = split && !open;
        let lift = if beside { (row(below) - PILL) / 2.0 } else { below };
        self.main.lower(&self.ui, lift)?;
        self.bubble.hang(&self.ui, if beside { 0.0 } else { below })?;
        self.bubble.lower(&self.ui, if beside { lift } else { 0.0 })?;
        // Under the camera the closed bar keeps the pill's round, though the
        // body is taller. Beside it, the corners are like the camera's.
        let round = if beside { NOTCH_ROUND } else { PILL / 2.0 };
        self.main.tighten(&self.ui, self.camera.filter(|_| !open).map(|_| round))?;
        // Opening never makes it narrower, or its ends would slip away from
        // under the pointer.
        let brief = view == View::Expanded(Kind::Status);
        // Where the content begins, and the width and shift of the body.
        let (start, wide, shift) = match self.camera {
            // The ends of a split bar are not evenly placed round the camera, so
            // what opens from it has to reach both, and hold its own content.
            Some(c) if split && open => match card {
                Some(o) => (o.from, o.width, o.from + o.width / 2.0 - CANVAS.0 / 2.0),
                None => {
                    let (one, other) = self.reach(c.width);
                    let (one, other) = (one.max(size.0 / 2.0), other.max(size.0 / 2.0));
                    (left(size.0), one + other, (other - one) / 2.0)
                }
            },
            _ => {
                let wide = if open && !brief { size.0.max(self.rested) } else { size.0 };
                (left(size.0) + shift, wide, shift)
            }
        };
        self.start_x = start;
        if !open {
            self.rested = size.0;
            if size.1 > 0.0 {
                self.usual = size.0;
            }
        }
        let grow = if self.hover && !open { 6.0 } else { 0.0 };
        let drawn = if size.1 > 0.0 { (wide + grow, size.1 + grow / 2.0) } else { size };
        if size.1 + SPARE > self.windows.room {
            self.make_room(size.1 + SPARE)?;
        } else if size.1 != self.drawn.2 && self.windows.room > CANVAS.1 {
            self.start(Timer::Trim, Duration::from_secs(3));
        }
        // Against a camera it is black, whatever the theme is made of.
        let camera = self.camera.map(|c| c.height);
        if self.main.meet(camera) | self.bubble.meet(camera) {
            self.dress()?;
        }
        self.main.seal(&self.ui, !matches!(view, View::Expanded(_)))?;
        self.bubble.seal(&self.ui, true)?;

        self.main.morph(&self.ui, drawn)?;
        let middle = CANVAS.0 / 2.0;
        self.main.slide(&self.ui, middle + shift)?;
        // The quick menu leads to the settings by itself.
        let geared = open && self.state.wanted() && view != View::Expanded(Kind::Menu);
        if geared != self.geared {
            self.geared = geared;
            self.gear.show(&self.ui, geared)?;
        }
        let out = geared || matches!(view, View::Compact { bubble: Some(_), .. } | View::Bar { bubble: Some(_), .. });
        let long = match view {
            View::Compact { bubble: Some(kind), .. } | View::Bar { bubble: Some(kind), .. } => {
                self.views.get(kind).map_or(PILL, |a| a.ball())
            }
            _ => PILL,
        };
        let width = if open { wide } else { size.0 };
        let reach = if out { width / 2.0 + GAP + long / 2.0 } else { 0.0 };
        self.bubble.slide(&self.ui, middle + shift + reach)?;
        // Smaller while hidden, so its outline never peeks out.
        // Beside the camera it is no taller than the camera's row.
        let full = if beside { PILL.min(row(below)) } else { PILL };
        let ball = if out { full } else { (size.1 - below - 10.0).clamp(0.0, PILL - 10.0) };
        self.bubble.morph(&self.ui, (if out { long } else { ball }, ball))?;

        // Glass would show what waits behind the main pill.
        self.bubble.appear(&self.ui, out)?;

        self.follow_music();

        let from = left(wide) + shift;
        let end = from + wide + if out { GAP + long } else { 0.0 };
        self.drawn = (from, end, size.1);
        self.area = if open && self.hover { cover(old, self.drawn) } else { self.drawn };
        self.watch();
        #[cfg(target_os = "macos")]
        self.follow_look();
        // Out of the way means that even clicks at the very top get through.
        let gone = self.gone();
        if gone {
            self.hover = false;
        }
        self.windows.listen(!gone && !self.unseen());
        self.follow_keys();
        self.fit()
    }

    /// Made way, and nothing of it shows.
    fn gone(&self) -> bool {
        self.state.away() && self.state.view() == View::Hidden
    }

    /// Looking a few times a second keeps the processor from resting, so only
    /// while auto hide or the edge of the screen depends on it.
    #[cfg(target_os = "macos")]
    fn follow_look(&mut self) {
        let waiting = self.config.hide != Hide::Off || self.state.away() || (self.config.edge && self.gone());
        let every = if waiting { LOOK } else { GLANCE };
        if every != self.looking {
            self.looking = every;
            self.start(Timer::Look, every);
        }
    }

    /// Height of the canvas. The large one costs memory, so it is never kept.
    fn make_room(&mut self, height: f32) -> Result<()> {
        self.windows.room = height;
        self.main.reach(&self.ui, (CANVAS.0, height))?;
        self.windows.place()
    }

    fn fit(&self) -> Result<()> {
        let (from, to, height) = self.area;
        self.windows.fit_input(from, to - from, height, self.state.peeking())
    }

    /// Under a fullscreen app.
    fn unseen(&self) -> bool {
        self.fullscreen && !self.config.fullscreen
    }

    /// Runs the clock and the audio meter only while they are visible.
    fn follow_music(&self) {
        let music = self.views.music.as_ref();
        let heard = music.filter(|m| !self.unseen() && m.wants_levels());
        self.levels.set(heard.map(|m| m.track().app.as_str()));
        match music.and_then(Music::next_tick) {
            Some(after) if !self.unseen() => self.start(Timer::Tick, after),
            _ => self.stop(Timer::Tick),
        }
    }

    fn drain(&mut self) -> Result<()> {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Media(track, players, favourite) => self.media(track.map(|t| *t), players, favourite)?,
                Event::Levels(levels) => {
                    if let Some(m) = &self.views.music {
                        m.levels(&self.ui, &levels)?;
                    }
                }
                Event::Lyrics(key, lines) => {
                    if let Some(m) = &mut self.views.music {
                        if lyrics_key(m.track()) == key {
                            m.set_lyrics(&self.ui, lines)?;
                            self.refresh()?;
                        }
                    }
                }
                Event::Call(call) => self.call(call.map(|c| *c))?,
                Event::Voice(room) => self.voice(room.map(|r| *r))?,
                Event::Linked(trouble) => self.linked(trouble)?,
                Event::Run(run) => self.run(run)?,
                Event::Notice(n) => self.notice(*n)?,
                Event::Ai(tool, update) => self.ai(tool, update)?,
                Event::Ask(ask) => self.ask(*ask)?,
                Event::Desk(desk) => self.desk(desk)?,
                Event::Unsent(session, text) => {
                    if self.views.ai.as_mut().map_or(Ok(false), |v| v.unsent(&self.ui, session, text))? {
                        self.alert(Kind::Ai)?;
                    }
                }
                Event::Device(device) => {
                    if self.config.devices {
                        self.status(Status::Device(device))?;
                    }
                }
                Event::PowerMode(mode) => {
                    let change = self.power.mode(mode, Instant::now());
                    if let Some(change) = change.filter(|_| self.config.power) {
                        self.status(Status::Power(change))?;
                    }
                }
                Event::Memory(apps) => {
                    if let Some(view) = &mut self.views.memory {
                        view.list(&self.ui, apps)?;
                    }
                }
                #[cfg(target_os = "linux")]
                Event::Desktop(news) => self.desktop(news)?,
                Event::Picture(got) => self.pictured(got.map(|p| *p))?,
                Event::Behind(shot) => {
                    self.screen.SetSurface(&self.ui.gpu.picture(&shot.pixels, shot.size)?)?;
                    if self.seen.replace(shot.real) != Some(shot.real) {
                        self.main.seen(shot.real)?;
                        self.bubble.seen(shot.real)?;
                    }
                }
                Event::Volume => {
                    if let Some(m) = &self.views.music {
                        m.volume_changed(&self.ui)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn ai(&mut self, tool: usize, mut update: ai::Update) -> Result<()> {
        // Sent before the user switched it off.
        if !self.wanted(tool) {
            return Ok(());
        }
        if let ai::Update::Activity(a) = &mut update {
            a.reply = a.reply.take().filter(|_| self.config.replies);
        }
        if self.views.ai.is_none() {
            let mut view = Ai::new(&self.ui, &self.main, &self.bubble)?;
            view.numbers = self.config.numbers;
            self.views.ai = Some(view);
        }
        let Some(view) = &mut self.views.ai else { return Ok(()) };
        let first = !view.heard(tool);
        let news = view.apply(&self.ui, tool, update)?;
        self.sync_ai();
        if first
            && self.views.menu.as_ref().is_some_and(|m| m.page == Page::Ai)
            && self.state.view() == View::Expanded(Kind::Menu)
        {
            self.fill_menu(Page::Ai, None)?;
        }
        if first {
            self.fill_settings(Some(Page::Ai), None)?;
        }
        // No need to announce what the user is already looking at.
        let seen = self.state.view() == View::Expanded(Kind::Ai) || self.opened.is_some_and(|o| o.pair);
        let reading = (self.hover || self.typing()) && seen;
        if let Some(news) = news.filter(|n| !launch::in_front(&n.pids) && (n.waiting || !reading)) {
            if let Some(view) = &mut self.views.ai {
                view.announce(&self.ui, Some(news))?;
            }
            return self.alert(Kind::Ai);
        }
        if self.views.ai.as_ref().is_some_and(Ai::answered) {
            return self.end_alert();
        }
        self.shown = None;
        self.refresh()
    }

    fn wanted(&self, tool: usize) -> bool {
        match tool {
            1 => self.config.logged,
            2 => self.config.agent,
            _ => true,
        }
    }

    fn desk(&mut self, desk: ai::Desk) -> Result<()> {
        if !self.config.replies || !self.wanted(desk.from) {
            return Ok(());
        }
        let Some(view) = &mut self.views.ai else { return Ok(()) };
        view.seat(&self.ui, desk)?;
        self.desks()
    }

    /// Follows finished sessions that wait for a reply.
    fn desks(&mut self) -> Result<()> {
        let Some(view) = &mut self.views.ai else { return Ok(()) };
        let (left, watch) = view.sort_desks(&self.ui)?;
        if watch { self.start(Timer::Desks, Duration::from_secs(1)) } else { self.stop(Timer::Desks) }
        if left { self.refresh() } else { Ok(()) }
    }

    fn typing(&self) -> bool {
        self.views.ai.as_ref().is_some_and(Ai::typing)
    }

    fn typed(&mut self, unit: u16) -> Result<()> {
        let Some(view) = &mut self.views.ai else { return Ok(()) };
        let asked = view.has_asks();
        if view.key(&self.ui, unit)? {
            if let Some(text) = window::clipboard(self.windows.input) {
                view.paste(&self.ui, &text)?;
            }
        }
        if asked && !view.has_asks() {
            return self.asked();
        }
        self.refresh()
    }

    /// The user went to another window. What was written stays.
    fn unfocused(&mut self) -> Result<()> {
        self.keys = None;
        let Some(view) = self.views.ai.as_mut().filter(|v| v.typing()) else { return Ok(()) };
        view.stop_typing(&self.ui)?;
        if !self.hover {
            self.start(Timer::Close, CLOSE);
        }
        self.refresh()
    }

    fn ask(&mut self, ask: ai::Ask) -> Result<()> {
        if !self.wanted(ask.from) {
            return Ok(());
        }
        // With its window in front the tool's own prompt is right there.
        // Not keeping the question leaves the decision to that prompt.
        if launch::in_front(&ask.pids) {
            return Ok(());
        }
        let Some(view) = &mut self.views.ai else { return Ok(()) };
        view.ask(&self.ui, ask)?;
        self.start(Timer::Asks, Duration::from_secs(1));
        self.alert(Kind::Ai)
    }

    /// Follows questions that were answered here or elsewhere.
    fn asked(&mut self) -> Result<()> {
        let Some(view) = &mut self.views.ai else { return Ok(()) };
        let changed = view.sort_asks(&self.ui)?;
        if !view.has_asks() {
            self.stop(Timer::Asks);
            return self.end_alert();
        }
        if changed {
            self.shown = None;
            self.refresh()?;
        }
        Ok(())
    }

    fn call(&mut self, data: Option<sources::calls::Call>) -> Result<()> {
        if let Some(old) = self.views.call.take() {
            old.remove(&self.main, &self.bubble)?;
        }
        if self.views.voice.is_none() {
            self.state.set_live(Kind::Call, false);
        }
        self.shown = None;
        if let Some(data) = data.filter(|_| self.config.calls) {
            let call = Call::new(&self.ui, &self.main, &self.bubble, data, self.stage())?;
            let first = call.offers() && !self.config.offered;
            self.views.call = Some(call);
            self.state.set_live(Kind::Call, true);
            self.start(Timer::Second, Duration::from_secs(1));
            if first {
                // Nobody would look for this, so the first call opens once.
                self.config.offered = true;
                let _ = self.config.save();
                return self.alert(Kind::Call);
            }
        }
        self.refresh()
    }

    /// The voice channel changed, or the user left it.
    fn voice(&mut self, room: Option<sources::voice::Room>) -> Result<()> {
        let room = room.filter(|_| self.config.calls);
        match (room, &mut self.views.voice) {
            (Some(room), Some(view)) => {
                if view.update(&self.ui, room)? {
                    self.shown = None;
                    self.refresh()?;
                }
            }
            (Some(room), None) => {
                if let Some(call) = &mut self.views.call {
                    call.arrange(&self.ui, Form::Hidden)?;
                    call.bubble().show(&self.ui, false)?;
                }
                let remote = self.chat.clone();
                self.views.voice = Some(Voice::new(&self.ui, &self.main, &self.bubble, room, remote)?);
                self.state.set_live(Kind::Call, true);
                self.start(Timer::Second, Duration::from_secs(1));
                self.shown = None;
                self.refresh()?;
            }
            (None, None) => return Ok(()),
            (None, Some(view)) => {
                view.remove(&self.main, &self.bubble)?;
                self.views.voice = None;
                self.state.set_live(Kind::Call, self.views.call.is_some());
                self.shown = None;
                self.refresh()?;
            }
        }
        self.quieten()
    }

    /// Lets the faces of those who stopped talking go.
    fn quieten(&mut self) -> Result<()> {
        let Some(view) = &mut self.views.voice else { return Ok(()) };
        let changed = view.settle(&self.ui)?;
        if let Some(after) = view.next() {
            self.start(Timer::Talk, after);
        }
        if changed { self.refresh() } else { Ok(()) }
    }

    fn run(&mut self, run: crate::sources::run::Run) -> Result<()> {
        if self.views.runs.is_none() {
            self.views.runs = Some(Runs::new(&self.ui, &self.main, &self.bubble)?);
        }
        let Some(view) = &mut self.views.runs else { return Ok(()) };
        let news = view.apply(&self.ui, run)?;
        self.state.set_live(Kind::Run, true);
        self.start(Timer::Second, Duration::from_secs(1));
        self.shown = None;
        if news { self.alert(Kind::Run) } else { self.refresh() }
    }

    /// Once a second while a build or the focus timer runs.
    fn second(&mut self) -> Result<()> {
        let mut busy = false;
        if let Some(view) = &mut self.views.runs {
            view.tick(&self.ui)?;
            busy |= view.live();
            self.state.set_live(Kind::Run, view.live());
        }
        let gone = match &mut self.views.call {
            Some(view) => !view.tick(&self.ui)?,
            None => false,
        };
        if gone {
            self.call(None)?;
        }
        if let Some(view) = &mut self.views.voice {
            view.tick(&self.ui)?;
            busy = true;
            // People talking keep putting off the usual clean-up.
            if ai::now() % 5 == 0 {
                self.ui.gpu.trim();
            }
        }
        busy |= self.views.call.is_some();
        let mut change = None;
        if let Some(view) = &mut self.views.focus {
            change = view.tick(&self.ui)?;
            busy |= view.running();
            self.state.set_live(Kind::Focus, view.live());
        }
        if !busy {
            self.stop(Timer::Second);
        }
        if let Some(change) = change {
            self.round(change);
            return self.alert(Kind::Focus);
        }
        self.refresh()
    }

    /// Work or a break begins.
    fn round(&mut self, change: Change) {
        if change == Change::Work {
            // Only what the timer paused itself, and only if still paused.
            let still = |id: &String| {
                self.views.music.as_ref().is_some_and(|m| m.track().app == *id && !m.track().playing)
            };
            if let Some(id) = self.hushed.take().filter(still) {
                let _ = self.player.send(media::Command::ToggleIn(id));
            }
        } else if self.config.quiet_break {
            let playing = self.views.music.as_ref().map(Music::track).filter(|t| t.playing);
            if let Some(id) = playing.map(|t| t.app.clone()) {
                let _ = self.player.send(media::Command::ToggleIn(id.clone()));
                self.hushed = Some(id);
            }
        }
    }

    /// Follows the buttons of the focus timer.
    fn focus_changed(&mut self) {
        let Some(view) = &mut self.views.focus else { return };
        let (live, running, change) = (view.live(), view.running(), view.take_change());
        self.state.set_live(Kind::Focus, live);
        if running {
            self.start(Timer::Second, Duration::from_secs(1));
        }
        if let Some(change) = change {
            self.round(change);
        }
    }

    /// Shows a message about power or a device.
    fn status(&mut self, status: Status) -> Result<()> {
        let news = match &mut self.views.status {
            Some(view) => view.replace(&self.ui, status)?,
            None => {
                self.views.status = Some(StatusView::new(&self.ui, &self.main, status)?);
                true
            }
        };
        if news { self.alert(Kind::Status) } else { Ok(()) }
    }

    /// The charger or the battery may have changed.
    fn powered(&mut self) -> Result<()> {
        let Some(now) = power::read() else { return Ok(()) };
        match self.power.look(now, self.config.low, Instant::now()) {
            Some(change) if self.config.power => self.status(Status::Power(change)),
            _ => Ok(()),
        }
    }

    /// Reads memory use, and again soon while someone looks at it.
    fn measure(&mut self) -> Result<()> {
        let on = self.config.memory != Shown::Off;
        self.state.set_ready(Kind::Memory, on);
        if !on {
            self.stop(Timer::Memory);
            self.state.set_live(Kind::Memory, false);
            return self.refresh();
        }
        let now = memory::now();
        self.tight = now.part() >= if self.tight { CALM } else { HIGH };
        match &mut self.views.memory {
            Some(view) => view.set(&self.ui, now)?,
            None => self.views.memory = Some(Memory::new(&self.ui, &self.main, &self.bubble, now)?),
        }
        let live = self.tight || self.config.memory == Shown::Bar;
        self.state.set_live(Kind::Memory, live);
        let open = self.state.view() == View::Expanded(Kind::Memory);
        if open {
            if self.beat % 4 == 0 {
                memory::look((18.0 * self.ui.scale).ceil() as u32);
            }
            self.beat += 1;
        }
        self.start(Timer::Memory, Duration::from_secs(if open { 2 } else if live { 5 } else { 20 }));
        self.refresh()
    }

    /// Makes way for app windows, and comes back when they are gone.
    fn look(&mut self) -> Result<()> {
        let wide = self.usual.max(IDLE.0);
        // The settings window is about the island, so it stays while the user
        // is in there, and only then.
        let shown = self.fullscreen || self.settings.is_some() && self.windows.in_front();
        let over = !shown
            && match self.config.hide {
                Hide::Off => false,
                Hide::Apps => self.windows.covered(self.windows.on_screen(left(wide), wide, PILL)),
                Hide::Always => true,
            };
        if !self.state.tuck(over) {
            return self.called();
        }
        // Not from under the pointer.
        self.state.peek(over && (self.hover || self.typing()));
        self.refresh()
    }

    /// Shows the bar when the pointer waits on the edge of the screen.
    fn called(&mut self) -> Result<()> {
        // Asked for even when not needed, as it tells about clicks since then.
        let pressed = os::clicked();
        let zone = self.windows.on_screen(left(CALL), CALL, 1.0);
        let on = os::pointer().is_some_and(|(x, y)| y <= 1 && (zone.left..zone.right).contains(&x));
        if !self.edge.look(on && self.config.edge && self.gone(), pressed) {
            return Ok(());
        }
        self.state.reveal();
        self.state.peek(true);
        self.start(Timer::Close, CALLED);
        self.refresh()
    }

    /// Opens the settings, or closes them again.
    fn settings(&mut self) -> Result<()> {
        // A question must stay up until it is answered.
        if self.views.ai.as_ref().is_some_and(Ai::has_asks) {
            return Ok(());
        }
        self.stop(Timer::Open);
        if self.state.view() == View::Expanded(Kind::Menu) {
            self.state.close();
            return self.refresh();
        }
        if self.views.menu.is_none() {
            self.views.menu = Some(Menu::new(&self.ui, &self.main)?);
        }
        self.fill_menu(Page::Main, None)?;
        self.state.open(Kind::Menu);
        self.end_alert()
    }

    fn key(&mut self, id: usize) -> Result<()> {
        let kind = match id {
            1 if matches!(self.state.view(), View::Expanded(_)) => {
                self.state.close();
                self.state.peek(false);
                return self.end_alert();
            }
            1 => {
                self.state.reveal();
                self.state.peek(true);
                self.state.expand(None);
                None
            }
            2 => {
                let _ = self.player.send(media::Command::ShowNext);
                self.views.music.as_ref().map(|_| Kind::Music)
            }
            _ => {
                let _ = self.player.send(media::Command::Toggle);
                return Ok(());
            }
        };
        if let Some(kind) = kind {
            self.state.open(kind);
        }
        // Closes by itself unless the pointer is on it by then.
        self.start(Timer::Close, KEYED);
        self.refresh()
    }

    fn notice(&mut self, notice: notices::Notice) -> Result<()> {
        match &mut self.views.notice {
            Some(view) => view.replace(&self.ui, notice)?,
            None => self.views.notice = Some(Notice::new(&self.ui, &self.main, notice)?),
        }
        self.alert(Kind::Notice)
    }

    fn sync_ai(&mut self) {
        let Some(view) = &self.views.ai else { return };
        let (live, ready) = (view.live(), view.ready());
        self.state.set_ready(Kind::Ai, ready);
        self.state.set_live(Kind::Ai, live);
        if live { self.start(Timer::Tidy, Duration::from_secs(5)) } else { self.stop(Timer::Tidy) }
    }

    /// Ends an alert and whatever it was showing.
    fn end_alert(&mut self) -> Result<()> {
        self.stop(Timer::Alert);
        self.state.alert_over();
        if let Some(view) = &mut self.views.ai {
            view.announce(&self.ui, None)?;
        }
        self.shown = None;
        self.refresh()?;
        self.next_alert()
    }

    /// Shows an alert that had to wait, unless it is out of date.
    fn next_alert(&mut self) -> Result<()> {
        while let Some(kind) = self.later.pop() {
            let current = match kind {
                Kind::Run => self.views.runs.as_ref().is_some_and(Runs::live),
                Kind::Ai => self.views.ai.as_ref().is_some_and(Ai::has_news),
                _ => true,
            };
            if current {
                return self.alert(kind);
            }
        }
        Ok(())
    }

    fn media(
        &mut self, track: Option<media::Track>, players: Vec<media::Player>, favourite: Option<String>,
    ) -> Result<()> {
        if self.config.favourite != favourite {
            self.config.favourite = favourite;
            let _ = self.config.save();
        }
        let track = track.filter(|t| !t.title.is_empty());
        // Paused players stay reachable by hovering.
        self.state.set_ready(Kind::Music, track.is_some());
        let Some(track) = track else {
            self.state.set_live(Kind::Music, false);
            return self.refresh();
        };
        let (playing, key, public) = (track.playing, lyrics_key(&track), track.public);
        let known = self.views.music.as_ref().is_some_and(|m| lyrics_key(m.track()) == key);
        if self.config.lyrics && track.public && !known && track.length > 0.0 && !track.artist.is_empty() {
            lyrics::find(key, track.title.clone(), track.artist.clone(), track.length);
        }
        match &mut self.views.music {
            Some(m) => m.update(&self.ui, track)?,
            None => {
                let m = Music::new(&self.ui, &self.main, &self.bubble, track, self.player.clone())?;
                self.views.music = Some(m);
                self.shown = None;
            }
        }
        if let Some(m) = &mut self.views.music {
            if !known && !(self.config.lyrics && public) {
                // Nothing was looked up, so nothing will arrive.
                m.set_lyrics(&self.ui, vec![])?;
            }
            m.set_players(&self.ui, players)?;
        }
        if playing {
            self.stop(Timer::Rest);
            self.rest(false);
            self.state.set_live(Kind::Music, true);
        } else {
            self.start(Timer::Rest, REST);
        }
        self.refresh()
    }

    fn rest(&mut self, resting: bool) {
        if let Some(m) = &mut self.views.music {
            m.rest(resting);
        }
        self.shown = None;
    }

    /// New resolution, scale or wake from sleep.
    fn display_changed(&mut self) -> Result<()> {
        self.windows.place()?;
        if (self.windows.real_scale() - self.ui.scale).abs() > 0.01 {
            // Everything is drawn for one scale, so begin afresh.
            if let Ok(exe) = std::env::current_exe() {
                if std::process::Command::new(exe).arg(AGAIN).spawn().is_ok() {
                    os::quit();
                }
            }
            return Ok(());
        }
        self.refresh()
    }

    /// Activity at input-window x (in DIPs) while closed.
    fn under(&mut self, x: f32) -> Option<Kind> {
        let view = self.state.view();
        let beyond = x > self.size(view).0 + GAP / 2.0;
        match view {
            View::Compact { bubble: Some(kind), .. } | View::Bar { bubble: Some(kind), .. } if beyond => Some(kind),
            View::Compact { main, .. } => Some(main),
            View::Bar { music, ai, .. } => {
                let edge = match self.camera.filter(|_| self.split()) {
                    // Split, the middle of the camera parts the two.
                    Some(c) => self.wings(view).0 + c.width / 2.0,
                    // Centred, should the body be wider than the two.
                    None => {
                        let (first, second) = self.parts(view);
                        first + (self.size(view).0 - first - second).max(0.0) / 2.0
                    }
                };
                if music && (x < edge || !ai) { Some(Kind::Music) } else { ai.then_some(Kind::Ai) }
            }
            _ => None,
        }
    }

    /// Offers a pointer event to the open view.
    fn offer(&mut self, what: Pointer, x: f32, y: f32) -> Result<bool> {
        let View::Expanded(kind) = self.state.view() else { return Ok(false) };
        let (x, y) = (x - self.inset(kind), y - self.below());
        self.views.get(kind).map_or(Ok(false), |a| a.pointer(&self.ui, what, x, y))
    }

    fn down(&mut self, x: f32, y: f32) -> Result<()> {
        self.pressed = true;
        self.pull = Pull::default();
        if !matches!(self.state.view(), View::Expanded(_)) {
            // Opens when let go, unless it is dragged first.
            self.stop(Timer::Open);
            self.spent = false;
            self.press = os::pointer();
            return Ok(());
        }
        if self.on_gear(x, y) {
            self.spent = true;
            self.light(false)?;
            return self.open_settings(Page::Look);
        }
        if !self.on_island(x, y) {
            self.spent = true;
            return Ok(());
        }
        // With two sides, the one pressed is in use from now on.
        if let Some(kind) = self.side(x) {
            self.state.open(kind);
        }
        let asked = self.views.ai.as_ref().is_some_and(Ai::has_asks);
        self.spent = self.offer(Pointer::Down, x, y)?;
        self.press = os::pointer().filter(|_| !self.spent);
        self.focus_changed();
        let link = self.views.call.as_mut().and_then(Call::take);
        if let Some(pick) = link.or_else(|| self.views.menu.as_mut().and_then(Menu::take)) {
            return self.picked(pick, false);
        }
        if asked && !self.views.ai.as_ref().is_some_and(Ai::has_asks) {
            // That was the last question.
            return self.asked();
        }
        self.refresh()
    }

    fn moved(&mut self, x: f32, y: f32) -> Result<()> {
        if let (Some(from), Some(at)) = (self.press, os::pointer()) {
            let by = |a: i32, b: i32| (a - b) as f32 / self.ui.scale;
            self.pull.drag((by(from.0, at.0), by(from.1, at.1)), Instant::now());
            return if self.pull.pulling() { self.give(24) } else { Ok(()) };
        }
        self.light(self.on_gear(x, y))?;
        // Settings light up the row under the pointer.
        if self.pressed || self.state.view() == View::Expanded(Kind::Menu) {
            self.offer(Pointer::Move, x, y)?;
        }
        // Closing brings the bar back under a pointer that did not move.
        let at = os::pointer();
        if self.parked.is_some_and(|p| Some(p) == at) {
            return Ok(());
        }
        self.parked = None;
        if self.area != self.drawn && self.on_island(x, y) {
            self.area = self.drawn;
            self.fit()?;
        }
        if !self.hover {
            self.hover = true;
            // A paused song may have been put away to save memory.
            #[cfg(target_os = "macos")]
            media::wake();
            os::watch_leave(&self.windows)?;
            self.stop(Timer::Close);
            // Over an app it may only be in passing.
            self.start(Timer::Open, if self.state.peeking() { LINGER } else { OPEN });
            self.refresh()?;
        }
        if !self.pull.busy() && self.stretchy() {
            let half = (self.end() - self.drawn.0).max(1.0) / 2.0;
            let to = pull::lean((x + self.start_x - self.drawn.0) / half - 1.0);
            // Whole pixels, so text stays sharp.
            let to = (to * self.ui.scale).round() / self.ui.scale;
            if to != self.lean {
                self.lean = to;
                self.main.lean(&self.ui, to)?;
                self.bubble.lean(&self.ui, to)?;
            }
        }
        Ok(())
    }

    fn stretchy(&self) -> bool {
        self.ui.motion && self.config.stretchy
    }

    /// Bends as far as it is pulled.
    fn give(&mut self, ms: u64) -> Result<()> {
        if !self.stretchy() {
            return Ok(());
        }
        self.stop(Timer::Still);
        let free = !self.pull.sideways() || self.state.can_swipe();
        let bend = self.pull.bend(self.drawn.2, free);
        self.main.bend(&self.ui, bend, ms)?;
        self.bubble.bend(&self.ui, Bend { shift: bend.shift, ..Bend::default() }, ms)
    }

    /// Springs back with the speed it had.
    fn relax(&mut self, speed: f32) -> Result<()> {
        self.lean = 0.0;
        if !self.stretchy() {
            return Ok(());
        }
        self.main.relax(&self.ui, speed)?;
        self.bubble.relax(&self.ui, speed)?;
        self.start(Timer::Still, Duration::from_millis(500));
        Ok(())
    }

    /// A gesture went far enough.
    fn step(&mut self, step: Step, speed: f32) -> Result<()> {
        if step == Step::Up {
            self.put_away()?;
        } else {
            self.state.swipe(step == Step::Next);
            self.refresh()?;
            self.main.enter(&self.ui, if step == Step::Next { 1.0 } else { -1.0 })?;
        }
        self.relax(speed)
    }

    /// Closes an open island, and hides a closed one.
    fn put_away(&mut self) -> Result<()> {
        self.stop(Timer::Open);
        if let Some(view) = &mut self.views.ai {
            view.drop_asks();
        }
        if matches!(self.state.view(), View::Expanded(_)) {
            self.state.close();
            self.parked = os::pointer();
            // Over an app the bar does not stay without the pointer.
            self.start(Timer::Close, CALLED);
        } else if self.state.peeking() {
            self.state.peek(false);
        } else {
            self.state.hide();
        }
        self.end_alert()
    }

    /// True over the island itself, not over what it left behind.
    fn on_island(&self, x: f32, y: f32) -> bool {
        let x = x + self.start_x;
        x >= self.drawn.0 && x <= self.end() && y <= self.drawn.2
    }

    /// Right end of the island, without the gear beside it.
    fn end(&self) -> f32 {
        self.drawn.1 - if self.geared { GAP + PILL } else { 0.0 }
    }

    fn on_gear(&self, x: f32, y: f32) -> bool {
        let x = x + self.start_x;
        let y = y - self.below();
        self.geared && x > self.end() + GAP / 2.0 && x <= self.drawn.1 + 2.0 && (0.0..=PILL + 4.0).contains(&y)
    }

    /// Turns the gear a little while the pointer is on it.
    fn light(&mut self, on: bool) -> Result<()> {
        if self.lit == on {
            return Ok(());
        }
        self.lit = on;
        self.ui.spring(&self.gear.visual, "RotationAngleInDegrees", if on { 45.0 } else { 0.0 })
    }

    fn left_island(&mut self) -> Result<()> {
        if let Some(menu) = &mut self.views.menu {
            menu.unhover(&self.ui)?;
        }
        self.hover = false;
        self.light(false)?;
        if self.press.is_none() {
            self.relax(0.0)?;
        }
        self.stop(Timer::Open);
        self.start(Timer::Close, CLOSE);
        self.refresh()
    }

    fn up(&mut self, x: f32, y: f32) -> Result<()> {
        self.offer(Pointer::Up, x, y)?;
        let tapped = self.pressed && !self.spent;
        self.pressed = false;
        if self.press.take().is_some() && self.pull.busy() {
            let (speed, free) = (self.pull.speed(), self.state.can_swipe());
            return match self.pull.drop(Instant::now()) {
                Some(step) if step == Step::Up || free => self.step(step, speed),
                _ => self.relax(speed),
            };
        }
        if tapped && !matches!(self.state.view(), View::Expanded(_)) {
            return self.open_now();
        }
        if tapped {
            let kind = match self.state.view() {
                View::Expanded(kind) => Some(kind),
                _ => self.under(x),
            };
            if let Some(a) = kind.and_then(|k| self.views.get(k)) {
                a.open();
                return self.end_alert();
            }
        }
        self.refresh()
    }

    /// Opens what is under the pointer.
    fn open_now(&mut self) -> Result<()> {
        self.stop(Timer::Open);
        if self.state.view() == View::Hidden {
            self.state.reveal();
        }
        // Hovering a preview opens the whole reply.
        if self.state.view() == View::Expanded(Kind::Ai) {
            if let Some(view) = &mut self.views.ai {
                if view.read_news(&self.ui)? {
                    self.stop(Timer::Alert);
                    self.state.adopt();
                    self.shown = None;
                    return self.refresh();
                }
            }
        }
        let under = self.cursor().and_then(|x| self.under(x));
        self.state.expand(under);
        self.refresh()
    }

    fn timer(&mut self, id: usize) -> Result<()> {
        if id == Timer::Trim as usize {
            self.stop(Timer::Trim);
            // Settings are rarely open, so they keep nothing in memory.
            if self.state.view() != View::Expanded(Kind::Menu) {
                if let Some(menu) = self.views.menu.take() {
                    menu.remove(&self.main)?;
                }
            }
            if let Some(m) = &mut self.views.music {
                m.trim()?;
            }
            if self.drawn.2 + SPARE <= CANVAS.1 && self.windows.room > CANVAS.1 {
                self.make_room(CANVAS.1)?;
            }
            self.ui.gpu.trim();
            self.save_memory();
        } else if id == Timer::Tick as usize {
            self.stop(Timer::Tick);
            if let Some(m) = &mut self.views.music {
                let before = m.size(Form::Expanded);
                m.tick(&self.ui)?;
                if m.size(Form::Expanded) != before {
                    return self.refresh();
                }
            }
            self.follow_music();
        } else if id == Timer::Rest as usize {
            self.stop(Timer::Rest);
            // Keep it while the user is looking at it.
            if self.state.view() == View::Expanded(Kind::Music) {
                self.start(Timer::Rest, REST);
            } else {
                self.state.set_live(Kind::Music, false);
                self.rest(true);
                self.refresh()?;
            }
        } else if id == Timer::Open as usize {
            self.open_now()?;
        } else if id == Timer::Close as usize {
            // A slider being dragged keeps the island open.
            if !self.pressed && !self.hover && !self.typing() {
                self.stop(Timer::Close);
                self.parked = os::pointer();
                self.state.close();
                self.state.peek(false);
                self.refresh()?;
                self.next_alert()?;
            }
        } else if id == Timer::Quiet as usize {
            self.stop(Timer::Quiet);
            if self.press.is_none() && self.pull.pulling() {
                let speed = self.pull.speed();
                self.pull = Pull::default();
                self.relax(speed)?;
            }
        } else if id == Timer::Still as usize {
            self.stop(Timer::Still);
            self.main.rest()?;
            self.bubble.rest()?;
        } else if id == Timer::Look as usize {
            // Drawing takes about 4 MB that stay until they are handed back.
            if !matches!(self.state.view(), View::Expanded(_)) && self.ui.gpu.drew() {
                self.start(Timer::Trim, Duration::from_secs(3));
            }
            self.look()?;
        } else if id == Timer::Memory as usize {
            self.measure()?;
        } else if id == Timer::Second as usize {
            self.second()?;
        } else if id == Timer::Talk as usize {
            self.stop(Timer::Talk);
            self.quieten()?;
        } else if id == Timer::Asks as usize {
            self.asked()?;
        } else if id == Timer::Desks as usize {
            self.desks()?;
        } else if id == Timer::Alert as usize {
            // While being read or waiting for an answer, look again shortly.
            if self.hover || self.typing() || self.views.ai.as_ref().is_some_and(Ai::has_asks) {
                self.start(Timer::Alert, Duration::from_secs(1));
            } else {
                self.end_alert()?;
            }
        } else if id == Timer::Tidy as usize || id == Timer::Minute as usize {
            if let Some(view) = &mut self.views.ai {
                view.expire(&self.ui)?;
            }
            self.sync_ai();
            self.refresh()?;
            if id == Timer::Minute as usize {
                self.save_memory();
            }
        }
        Ok(())
    }

    /// Not while something is open, which is about to be used.
    fn save_memory(&self) {
        if self.settings.is_none() && !matches!(self.state.view(), View::Expanded(_)) {
            crate::thrift::rest();
        }
    }

    fn alert(&mut self, kind: Kind) -> Result<()> {
        // A permission request matters more and must stay up. Nothing else
        // may replace what the user has the pointer on.
        let asks = self.views.ai.as_ref().is_some_and(|a| a.asking() || a.has_asks());
        let used = (self.hover || self.typing()) && matches!(self.state.view(), View::Expanded(k) if k != kind);
        if if kind == Kind::Ai { used && !asks } else { used || asks } {
            self.later.retain(|k| *k != kind);
            self.later.push(kind);
            return self.refresh();
        }
        if self.gone() && !self.config.alerts && !asks {
            return self.end_alert();
        }
        self.state.alert(kind);
        self.start(Timer::Alert, if kind == Kind::Status { BRIEF } else { ALERT });
        self.shown = None;
        self.refresh()
    }

    /// Two fingers or the wheel: up closes, sideways switches activity.
    fn wheel(&mut self, delta: f32, sideways: bool) -> Result<()> {
        let now = Instant::now();
        self.pull.wake(now);
        self.start(Timer::Quiet, pull::QUIET + Duration::from_millis(20));
        if !sideways && !self.pull.busy() {
            if let View::Expanded(kind) = self.state.view() {
                // With two sides, the one under the pointer scrolls.
                let at = self.cursor().map(|x| x + self.area.0 - self.start_x);
                let kind = at.and_then(|x| self.side(x)).unwrap_or(kind);
                if self.views.get(kind).map_or(Ok(false), |a| a.scroll(&self.ui, -delta * 0.4))? {
                    // The rest of this gesture must not close the island.
                    self.pull.take(now);
                    return Ok(());
                }
            }
        }
        // Touchpads send fine steps and may be set to move content with the
        // fingers, which flips the sign. Wheels send whole notches, which only
        // a Mac flips too.
        let notch = delta % 120.0 == 0.0;
        let flips = !notch || cfg!(target_os = "macos");
        let by = if !sideways && flips && os::touchpad_flipped() { -delta } else { delta };
        let free = !sideways || self.state.can_swipe();
        if let Some(step) = self.pull.scroll(by, sideways, notch, free, !self.config.single, now) {
            let speed = self.pull.speed();
            return self.step(step, speed);
        }
        // One notch comes all at once, so it needs a softer start.
        if self.pull.pulling() { self.give(if notch { 110 } else { 45 }) } else { Ok(()) }
    }
}

/// Identifies a song across updates. Length matters because it arrives late.
fn lyrics_key(t: &media::Track) -> String {
    format!("{}\n{}\n{}", t.title, t.artist, t.length.round())
}

fn moves(config: &Config) -> bool {
    match config.motion {
        Motion::Windows => os::animations_on(),
        Motion::On => true,
        Motion::Off => false,
    }
}

#[cfg(test)]
mod tests {
    /// The canvas of a Mac is the one made for a split bar.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_split_bar_only_ever_opens_outwards() {
        let middle = CANVAS.0 / 2.0;
        for camera in [150.0, 185.0, 230.0] {
            // Nothing, music alone, AI alone with every tool, and both.
            for (first, second) in [(0.0, 0.0), (240.0, 0.0), (0.0, 370.0), (240.0, 130.0), (PILL, 370.0)] {
                let (left, right) = (camera / 2.0 + first, camera / 2.0 + second);
                for both in [true, false] {
                    let card = opened((left, right), both);
                    let end = card.from + card.width;
                    assert!(card.from <= middle - left && end >= middle + right, "{camera} {first} {second} {card:?}");
                    assert!(card.width >= if both { SIDE * 2.0 } else { EXPANDED_WIDTH });
                    // With the gear beside it, it stays on the canvas.
                    assert!(card.from >= 0.0 && end + GAP + PILL <= CANVAS.0);
                }
            }
        }
    }

    #[test]
    fn a_split_bar_keeps_clear_of_the_camera() {
        for camera in [150.0, 185.0, 230.0f32] {
            for parts in [(0.0, 0.0), (240.0, 0.0), (0.0, 116.0), (240.0, 300.0)] {
                // Sides as long as their parts, and both as long as the longer.
                let long = f32::max(parts.0, parts.1);
                for sides in [parts, (long, long)] {
                    let (first, second, shift) = split_bar(parts, sides, camera);
                    let (left_edge, right_edge) = ((CANVAS.0 - camera) / 2.0, (CANVAS.0 + camera) / 2.0);
                    // Each part keeps to the outer end of its side.
                    assert_eq!((first, second + parts.1), (left_edge - sides.0, right_edge + sides.1));
                    let width = camera + sides.0 + sides.1;
                    assert!((CANVAS.0 / 2.0 + shift - width / 2.0 - first).abs() < 0.01);
                }
            }
        }
    }

    use super::*;

    #[test]
    fn shrinking_never_drops_the_pointer() {
        let (bar, card, short) = ((90.0, 550.0, 37.0), (114.0, 526.0, 248.0), (114.0, 526.0, 84.0));
        // The bubble beside the bar stays covered once the card is open.
        assert_eq!(cover(bar, card), (90.0, 550.0, 248.0));
        assert_eq!(cover(card, short), card);
    }
}
