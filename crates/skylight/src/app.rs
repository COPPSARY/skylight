//! Ties state, views and windows together on the UI thread.

use crate::config::{Config, Hide, Memory as Shown, Motion};
use crate::guide::{self, Stage};
use crate::island::pet::{Errand, Mind, Why};
use crate::island::pull::{self, Bend, Pull, Step};
use crate::island::state::{Edge, Kind, State, View};
use crate::settings::Settings;
use crate::shape::Shape;
use crate::sources::levels::Levels;
use crate::sources::voice::Trouble;
use crate::sources::{self, ai, behind, github, lyrics, media, memory, notices, plugins, power, store, switches, Event, Pane};
use crate::render::icons;
use crate::ui::{Layer, Ui};
use crate::views::parts::icon;
use crate::views::ai::Ai;
use crate::views::call::{self, Call};
use crate::views::connect::Connect;
use crate::views::focus::{Change, Focus};
use crate::views::launcher::{self, Launcher};
use crate::views::memory::{Memory, CALM, HIGH};
use crate::views::menu::{Menu, Page};
use crate::views::music::Music;
use crate::views::notice::{Notice, ICON};
use crate::views::pet::{self, Pet};
use crate::views::plugin::{self, Plugins};
use crate::views::run::Runs;
use crate::views::status::{Status, StatusView};
use crate::views::calendar::Calendar;
use crate::views::reminder::Reminder;
use crate::views::clips::{Clips, Want};
use crate::views::todo::Todo;
use crate::views::extras::{self, Extras, Part};
use crate::views::visit::{self, Visit};
use crate::views::voice::Voice;
use crate::views::{left, Activity, Camera, Column, Form, Pointer, Target, EXPANDED_WIDTH, PILL, SONG_WIDTH};
use crate::window::{self, Windows, CANVAS};
use crate::{connect, launch};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::UI::Composition::{CompositionStretch, CompositionSurfaceBrush};

#[path = "dock.rs"]
mod dock;
#[path = "options.rs"]
mod options;
#[path = "shelf.rs"]
mod shelf;
#[path = "updates.rs"]
mod updates;
// A Mac offers the calls of Windows, so it runs the same file.
#[cfg_attr(any(windows, target_os = "macos"), path = "windows/app.rs")]
#[cfg_attr(target_os = "linux", path = "linux/app.rs")]
mod os;

/// Argument that lets a new process wait for the old one.
pub const AGAIN: &str = "--again";
/// And the one that has it show the settings, where the user was.
const SHOW: &str = "--settings";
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
/// A new version is worth a longer look, as it has a question.
const OFFER: Duration = Duration::from_secs(10);
/// A task that is due, which may take a moment to notice.
const REMIND: Duration = Duration::from_secs(20);
const CONNECT: Duration = Duration::from_secs(30);
/// Chargers and headsets say less.
const BRIEF: Duration = Duration::from_millis(3600);
/// Seconds until the pet comes by again, for each minute the user chose. They
/// take turns, so that it stays a surprise. When it would be in the way it tries
/// again a little later.
const VISITS: [u64; 4] = [54, 72, 60, 48];
const LATER: Duration = Duration::from_secs(5 * 60);
/// How long a crossed out task stays to be seen.
const CROSSED: Duration = Duration::from_millis(700);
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
type Laid = (View, (f32, f32), Ends, Option<Camera>, bool, Option<Opened>);
/// Where the user's own things start on the canvas, left and right.
type Ends = (Option<f32>, Option<f32>);
/// Least width of one side of the card that opens from a split bar.
const SIDE: f32 = 310.0;
/// The month and the to-do, side by side: as wide as the card with music and
/// the AI tools.
const AGENDA_WIDTH: f32 = SIDE * 2.0;
/// Length of each side of the short split bar, with one thing on it, and with
/// two.
const WING_ALONE: f32 = 44.0;
const WING: f32 = 72.0;
/// Air above and below the line between its two sides.
const SEAM_GAP: f32 = 14.0;
/// Corners of a bar beside a camera, like the camera's own.
const NOTCH_ROUND: f32 = 12.0;
/// Enough when nothing waits on the answer.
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
    /// Looks for app windows in the way.
    Look,
    /// Reads memory use.
    Memory,
    /// The next minute, for the time and date on the bar.
    Clock,
    /// A task of the to-do is being crossed out.
    Cross,
    /// The power mode changed, and an app may tell of that too.
    Mode,
    /// The pet's mood changes, or its nap ends.
    Pet,
    /// The pet comes by in a card of its own.
    Visit,
    /// Music stayed paused past the transition grace window.
    Cover,
    /// The next task of the to-do is due.
    Remind,
    /// Whether something was copied, where the system does not say.
    Clips,
    /// What is told about an AI tool changes, or is over.
    Step,
    /// A plugin is at work on what was clicked.
    Busy,
}

pub struct App {
    config_watch: Option<crate::config::ConfigWatch>,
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
    looking: Duration,
    config: Config,
    pending: Vec<connect::Pending>,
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
    /// The one of the month and the to-do that was pressed.
    grip: Option<Kind>,
    /// Something is on its way into another app, so the pointer is not ours.
    dragging: bool,
    /// Something is dragged, and the island is open for it.
    hauling: bool,
    /// When something was put on the shelf, until it is taken out.
    stocked: Option<Instant>,
    /// The current press already did something, so its release must not.
    spent: bool,
    /// What is held down, and what the pointer is on.
    aim: Option<Aim>,
    lit_up: Option<(Kind, Target)>,
    fullscreen: bool,
    /// The user asked the computer to save its battery.
    thrifty: bool,
    /// The screen is off, and the computer is locked.
    dark: bool,
    locked: bool,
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
    switches: switches::Switches,
    /// A new power mode that was not told yet.
    held: Option<power::Change>,
    /// Memory is low, until it is well below that again.
    tight: bool,
    beat: u32,
    pet: Option<Pet>,
    mind: Mind,
    /// The pet's part of the closed bar, on the canvas, while it is there.
    perch: Option<(f32, f32)>,
    /// The pointer is on it.
    petted: bool,
    /// How often it came by in a card of its own.
    visits: usize,
    errand: Errand,
    settings: Option<Settings>,
    updates: updates::Updates,
    /// Colours of the theme as the sliders have them. Black alone would forget
    /// its hue.
    shades: [(f32, f32, f32); 2],
    /// The screen behind the island, for glass, and what was last seen of it.
    screen: CompositionSurfaceBrush,
    #[cfg(windows)]
    pane: Option<crate::lens::Pane>,
    seen: Option<Box<behind::Shot>>,
    behind: Option<behind::Behind>,
    /// The same for the settings window.
    behind_settings: Option<behind::Behind>,
    /// Memory is about to be handed back, and when that was done last.
    trimming: bool,
    trimmed: Instant,
    /// The background picture, what it is, and its height for a width of 1.
    picture: CompositionSurfaceBrush,
    loaded: Option<(crate::theme::Art, f32)>,
    /// Moves it, if it can.
    reel: Option<crate::sources::reel::Reel>,
    /// Where its pictures are drawn, one after another, and their size.
    film: Option<(windows::UI::Composition::CompositionDrawingSurface, (u32, u32))>,
    /// Leads to the settings. Sits in the bubble beside the open island.
    gear: Layer,
    /// The user's own things on the bar, and the battery as last read. The
    /// second holds those right of a camera.
    extras: Extras,
    extras_right: Extras,
    /// The plugin on the bar that was pointed at last.
    pointed: Option<String>,
    /// The plugin that was just switched on or installed, to show where it is.
    awaited: Option<String>,
    /// The island has had a look once.
    dressed: bool,
    /// Dynamic outline/light accent and pause-grace state from album artwork.
    cover: CoverState,
    battery: Option<(u8, bool)>,
    /// Line between the two sides of a card, and how long it was drawn.
    seam: Layer,
    ruled: (f32, f32),
    geared: bool,
    /// The pointer is on it.
    lit: bool,
    saved_config: Config,
    fav_sync: FavouriteSync,
    save_trouble: Option<String>,
    watch_trouble: Option<String>,
    disconnect_trouble: [Option<String>; ai::TOOLS.len()],
    custom_store: crate::custom::CustomStore,
    studio_draft: Option<crate::custom::CustomTheme>,
    /// The draft as the editor was opened.
    studio_base: Option<crate::custom::CustomTheme>,
    /// The plugin whose settings are on show.
    plugin_page: Option<String>,
    studio_shades: [(f32, f32, f32); 2],
    custom_trouble: Option<String>,
    github: Option<github::Worker>,
    github_gate: Arc<github::WorkerGate>,
    github_gen: u64,
    github_status: github::GhStatus,
    github_queue: VecDeque<github::PrAlert>,
    /// A message that came while the pointer was on a pull request.
    status_pending: Option<Status>,
    /// The message in the view still waits to be shown.
    status_held: bool,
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
    connect: Option<Connect>,
    focus: Option<Focus>,
    todo: Option<Todo>,
    calendar: Option<Calendar>,
    reminder: Option<Reminder>,
    clips: Option<Clips>,
    shelf: Option<crate::views::shelf::Shelf>,
    status: Option<StatusView>,
    memory: Option<Memory>,
    launcher: Option<Launcher>,
    plugins: Option<Plugins>,
    visit: Option<Visit>,
    menu: Option<Menu>,
    update: Option<crate::views::update::UpdateView>,
}

impl Views {
    /// Every view there is.
    fn all(&mut self) -> impl Iterator<Item = &mut dyn Activity> {
        let all: [Option<&mut dyn Activity>; 20] = [
            self.connect.as_mut().map(|v| v as _),
            self.music.as_mut().map(|v| v as _),
            self.ai.as_mut().map(|v| v as _),
            self.notice.as_mut().map(|v| v as _),
            self.call.as_mut().map(|v| v as _),
            self.voice.as_mut().map(|v| v as _),
            self.runs.as_mut().map(|v| v as _),
            self.focus.as_mut().map(|v| v as _),
            self.todo.as_mut().map(|v| v as _),
            self.calendar.as_mut().map(|v| v as _),
            self.reminder.as_mut().map(|v| v as _),
            self.clips.as_mut().map(|v| v as _),
            self.shelf.as_mut().map(|v| v as _),
            self.status.as_mut().map(|v| v as _),
            self.memory.as_mut().map(|v| v as _),
            self.launcher.as_mut().map(|v| v as _),
            self.plugins.as_mut().map(|v| v as _),
            self.visit.as_mut().map(|v| v as _),
            self.menu.as_mut().map(|v| v as _),
            self.update.as_mut().map(|v| v as _),
        ];
        all.into_iter().flatten()
    }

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
            Kind::Connect => self.connect.as_mut().map(|v| v as _),
            Kind::Focus => self.focus.as_mut().map(|v| v as _),
            Kind::Todo => self.todo.as_mut().map(|v| v as _),
            Kind::Calendar => self.calendar.as_mut().map(|v| v as _),
            Kind::Reminder => self.reminder.as_mut().map(|v| v as _),
            Kind::Clips => self.clips.as_mut().map(|v| v as _),
            Kind::Shelf => self.shelf.as_mut().map(|v| v as _),
            Kind::Status => self.status.as_mut().map(|v| v as _),
            Kind::Memory => self.memory.as_mut().map(|v| v as _),
            Kind::Launcher => self.launcher.as_mut().map(|v| v as _),
            Kind::Plugin => self.plugins.as_mut().map(|v| v as _),
            Kind::Pet => self.visit.as_mut().map(|v| v as _),
            Kind::Menu => self.menu.as_mut().map(|v| v as _),
            Kind::Update => self.update.as_mut().map(|v| v as _),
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
        match Config::watch() {
            Ok(watch) => {
                a.config_watch = Some(watch);
                a.watch_trouble = None;
            }
            Err(reason) => {
                eprintln!("skylight: live settings reload disabled: {reason}");
                a.watch_trouble = Some(reason);
            }
        }
        // Reconcile once after installing the watcher so edits made between
        // Config::load() and watcher registration are not missed.
        if let Ok(text) = std::fs::read_to_string(Config::path()) {
            if let Some(config) = Config::update(&text, &a.config) {
                if a.sync_config(config).unwrap_or(false) {
                    a.saved_config = a.config.clone();
                }
            }
        }
        a.windows.hang(a.config.notch)?;
        a.dress()?;
        a.dressed = true;
        if std::env::args().any(|arg| arg == SHOW) {
            a.open_settings(Page::Look)?;
        }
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
        a.views.todo = Todo::new(&a.ui, &a.main, &a.bubble).ok();
        a.views.calendar = Calendar::new(&a.ui, &a.main, &a.bubble).ok();
        a.sort_cards()?;
        a.state.set_ready(Kind::Launcher, a.config.launcher_card);
        // Also tells what was due while the computer was off.
        a.plan()?;
        if a.config.clip_card {
            a.watch_clips()?;
        }
        a.keep_shelf()?;
        a.battery = power::read().map(power::Reading::level);
        a.load_icon();
        a.clock();
        a.keep_pet()?;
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
        for (tool, on) in [a.config.hooked, a.config.logged, a.config.agent, a.config.plugged, a.config.cursor, a.config.grok].into_iter().enumerate() {
            // Switched off in the file while the island was closed.
            if !on && connect::present(tool) {
                a.let_go(tool);
                continue;
            }
            let found = connect::available(tool);
            if should_renew_tool(on, found, connect::present(tool)) {
                if matches!(tool, 2 | 4 | 5) {
                    let installed = connect::installed_commands(tool).unwrap_or(false);
                    match tool {
                        4 => {
                            a.config.cursor_commands = installed;
                            a.saved_config.cursor_commands = installed;
                        }
                        5 => {
                            a.config.grok_commands = installed;
                            a.saved_config.grok_commands = installed;
                        }
                        _ => {
                            a.config.commands = installed;
                            a.saved_config.commands = installed;
                        }
                    }
                }
                // If this fails, the switch in settings stays off and says why
                // when clicked.
                let _ = connect::renew(tool, a.extra());
            } else if on && found {
                a.pending.push(connect::Pending { tool, trouble: None });
            }
        }
        ai::follow(a.config.logged);
        // Starting up leaves a lot behind.
        a.start(Timer::Trim, Duration::from_secs(8));
        if !a.pending.is_empty() {
            a.views.connect = Some(Connect::new(&a.ui, &a.main)?);
            a.state.set_ready(Kind::Connect, true);
            a.sync_connect()?;
            if !std::env::args().any(|arg| arg == AGAIN) {
                return a.alert(Kind::Connect);
            }
        }
        Ok(())
    });
    ai::start();
    with(|a| a.sync_plugins());
    with(|a| a.sync_github());
    let done = os::listen();
    plugins::stop();
    // Stop the GitHub worker and config watcher before destroying windows or host state.
    with(|a| {
        a.github = None;
        a.config_watch = None;
    });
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

/// The card a split bar opens into, or one with the lyrics beside the player.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Opened {
    /// Left edge and width on the canvas.
    from: f32,
    width: f32,
    /// Music on the left of the camera and the AI tools on the right.
    pair: bool,
    /// The month on the left and the to-do on the right.
    month: bool,
    /// The full lyrics are open beside the player. On a card with both, they
    /// take the AI tools' side.
    sung: bool,
}

/// Places that card, from how far the bar reaches to each side of the camera's
/// middle, and whether it has `both` music and AI on it. It only opens
/// outwards: no edge of the bar ends up outside it.
fn opened((left, right): (f32, f32), both: bool) -> Opened {
    let middle = CANVAS.0 / 2.0;
    if both {
        let (left, right) = (left.max(SIDE), right.max(SIDE));
        return Opened { from: middle - left, width: left + right, pair: true, month: false, sung: false };
    }
    // One card alone opens under its own side of the bar.
    let width = (left + right).max(EXPANDED_WIDTH);
    Opened { from: middle + (right - left - width) / 2.0, width, pair: false, month: false, sung: false }
}

/// The card with the player on the left and the lyrics on the right.
/// It is never narrower than the closed bar, `rested`.
fn song(rested: f32) -> Opened {
    let width = SONG_WIDTH.max(rested);
    Opened { from: left(width), width, pair: false, month: false, sung: true }
}

/// The card of the calendar with the to-do beside it, at least `full` wide.
fn agenda(full: f32) -> Opened {
    let width = AGENDA_WIDTH.max(full);
    Opened { from: left(width), width, pair: false, month: true, sung: false }
}

fn cover(old: Area, new: Area) -> Area {
    (old.0.min(new.0), old.1.max(new.1), old.2.max(new.2))
}

/// The theme's rounded font where the system has it, or else the chosen one.
fn font(config: &Config) -> Option<&str> {
    let rounded = (cfg!(target_os = "linux") && config.theme.ribbon).then_some("Quicksand");
    rounded.or(config.font.as_deref())
}

impl App {
    fn new() -> Result<Self> {
        let mut config = Config::load();
        crate::i18n::set(config.lang);
        let mut custom_store = crate::custom::CustomStore::load();
        let custom_trouble = custom_store.trouble.clone();
        // The look itself is in the settings, with any change made since.
        if config.active_custom.as_deref().is_some_and(|id| custom_store.get(id).is_none()) {
            config.active_custom = None;
        }
        custom_store.live = crate::custom::lent_image(&config.theme);
        custom_store.sweep();
        let mut state = State::new(config.wide, config.hide_when_idle);
        state.no_ai = !config.usage;
        state.ai_off_bar = !config.bar_ai;
        let (windows, compositor, host) = os::open()?;
        // Before anything is drawn.
        crate::theme::set_paper(config.theme.paper() && windows.camera().is_none());
        crate::theme::set_cute(config.theme.ribbon);
        crate::theme::set_angel(config.theme.angel);
        crate::theme::set_accent(config.theme.line);
        let ui = Ui::new(compositor, windows.scale, moves(&config), font(&config))?;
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
        let gear = ui.still((PILL, PILL), |c| icon(c, &icons::GEAR, (PILL / 2.0, PILL / 2.0), 22.0, 0.85))?;
        bubble.pinned.Children()?.InsertAtTop(&gear.visual)?;
        let seam = ui.layer((1.0, 1.0), |_| Ok(()))?;
        main.content.Children()?.InsertAtTop(&seam.visual)?;
        let extras = Extras::new(&ui, &main)?;
        let extras_right = Extras::new(&ui, &main)?;
        Ok(Self {
            extras,
            extras_right,
            pointed: None,
            awaited: None,
            dressed: false,
            cover: CoverState::default(),
            battery: None,
            events: sources::connect(host.waker(&windows)),
            player: media::start((60.0 * windows.scale) as u32, (26.0 * windows.scale) as u32, config.favourite.clone()),
            chat: sources::voice::start((26.0 * windows.scale) as u32, &config.discord_app).ok(),
            waiting: false,
            trouble: guide::pretended(),
            step: None,
            gone: false,
            levels: Levels::start(),
            notices: notices::Notices::start(config.notify.clone(), (ICON * windows.scale) as u32),
            shades: config.theme.shades(),
            ui, windows, main, bubble, screen, picture,
            #[cfg(windows)]
            pane: None,
            views: Views::default(),
            state,
            saved_config: config.clone(),
            config,
            pending: vec![],
            shown: None,
            opened: None,
            camera: None,
            looking: LOOK,
            hover: false,
            keys: None,
            pressed: false,
            grip: None,
            dragging: false,
            hauling: false,
            stocked: None,
            spent: false,
            aim: None,
            lit_up: None,
            fullscreen: false,
            thrifty: false,
            dark: false,
            locked: false,
            pull: Pull::default(),
            press: None,
            lean: 0.0,
            edge: Edge::default(),
            usual: 0.0,
            power: power::Power::default(),
            switches: switches::Switches::default(),
            held: None,
            tight: false,
            beat: 0,
            pet: None,
            mind: Mind::default(),
            perch: None,
            petted: false,
            visits: 0,
            errand: Errand::default(),
            settings: None,
            updates: Default::default(),
            seen: None,
            behind: None,
            behind_settings: None,
            trimming: false,
            trimmed: Instant::now(),
            loaded: None,
            reel: None,
            film: None,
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
            ruled: (0.0, 0.0),
            geared: false,
            lit: false,
            config_watch: None,
            fav_sync: FavouriteSync::default(),
            save_trouble: None,
            watch_trouble: None,
            disconnect_trouble: Default::default(),
            custom_store,
            studio_draft: None,
            studio_base: None,
            plugin_page: None,
            studio_shades: [(0.0, 0.0, 0.0), (0.0, 0.0, 1.0)],
            custom_trouble,
            github: None,
            github_gate: github::WorkerGate::new(),
            github_gen: 0,
            github_status: github::GhStatus::Idle,
            github_queue: VecDeque::new(),
            status_pending: None,
            status_held: false,
            host,
        })
    }

    /// Reads the picture for the bar, if the icon is one.
    fn load_icon(&mut self) {
        self.extras.set_picture(None);
        if std::path::Path::new(&self.config.bar_icon).is_absolute() {
            sources::picture::open_icon(self.config.bar_icon.clone());
        }
    }

    /// Wakes at the next minute, only while the time or date is on the bar.
    fn clock(&self) {
        if self.config.bar_clock || self.config.bar_date {
            self.start(Timer::Clock, Duration::from_secs(60 - ai::now().rem_euclid(60) as u64));
        } else {
            self.stop(Timer::Clock);
        }
    }

    /// Brings the user's own things up to date.
    fn extras(&mut self) -> Result<()> {
        let c = &self.config;
        let mut parts = vec![];
        if std::path::Path::new(&c.bar_icon).is_absolute() {
            parts.extend(self.extras.picture());
        } else if !c.bar_icon.is_empty() {
            parts.push(Part::Text(c.bar_icon.clone()));
        }
        if c.bar_date {
            parts.push(Part::Date(crate::views::date()));
        }
        if c.bar_clock {
            parts.push(Part::Time(crate::views::time()));
        }
        if let Some((level, plugged)) = self.battery.filter(|_| c.bar_battery) {
            parts.push(Part::Battery { level, plugged });
        }
        let todo = self.views.todo.as_ref().filter(|_| c.bar_tasks && c.todo_card);
        if let Some(left) = todo.map(Todo::left).filter(|left| *left > 0) {
            parts.push(Part::Tasks(left));
        }
        // Only the wide bar has room for values. On the small pill an active one has its bubble.
        if let Some(view) = self.views.plugins.as_ref().filter(|_| self.state.wide) {
            parts.extend(view.pinned().into_iter().map(Part::Plugin));
        }
        let mut sizes = vec![];
        for part in &parts {
            sizes.push(extras::wide(&self.ui, part)?);
        }
        // Split round a camera, some go to its other side.
        let mut right = vec![];
        if self.split() {
            right = parts.split_off(extras::halve(&sizes));
        } else {
            parts.truncate(extras::fit(&sizes, self.room()));
        }
        let ids = parts.iter().chain(&right).filter_map(|p| if let Part::Plugin(p) = p { Some(p.id.clone()) } else { None }).collect();
        if let Some(view) = &mut self.views.plugins {
            if view.on_bar(&self.ui, ids)? {
                self.state.set_live(Kind::Plugin, view.state().1);
                self.shown = None;
            }
        }
        self.extras.set(&self.ui, parts)?;
        self.extras_right.set(&self.ui, right)
    }

    /// What music, AI, a bubble and the pet leave free on a bar that is not split.
    fn room(&mut self) -> f32 {
        let view = self.state.view();
        let (music, ai) = self.parts(view);
        let bubble = if let View::Bar { bubble, .. } = view { bubble } else { None };
        // What opens is as wide as the bar, with the gear where a bubble is. The
        // bar is in the middle, so what is at one end counts for both.
        let ball = bubble.and_then(|k| self.views.get(k)).map_or(PILL, |a| a.ball());
        CANVAS.0 - music - ai - self.pet_room() - (GAP + ball + GAP) * 2.0
    }

    /// The card of the date or the tasks count, when `x`, from the left end of
    /// the closed bar, is on one of them.
    fn on_extras(&mut self, view: View, x: f32) -> Option<Kind> {
        let kind = if !self.split() {
            self.pointed = self.extras.plugin(x).map(String::from);
            self.extras.under(x)
        } else if self.pad(view) == 0.0 {
            None
        } else {
            let right = self.size(view).0 - self.den(view) - self.extras_right.width();
            self.pointed = self.extras.plugin(x).or_else(|| self.extras_right.plugin(x - right)).map(String::from);
            self.extras.under(x).or_else(|| self.extras_right.under(x - right))
        };
        // The tasks are on the card of the calendar then.
        let kind = kind.map(|k| if k == Kind::Todo && self.joined() { Kind::Calendar } else { k });
        // The date can be there without its card.
        kind.filter(|k| *k != Kind::Calendar || self.config.calendar_card)
    }

    /// With both switched on, the to-do is on the card of the calendar.
    fn joined(&self) -> bool {
        self.config.todo_card && self.config.calendar_card && self.config.todo_beside && self.views.todo.is_some() && self.views.calendar.is_some()
    }

    /// Which of the two can be opened, and whether they are one.
    fn sort_cards(&mut self) -> Result<()> {
        let joined = self.joined();
        self.state.set_ready(Kind::Todo, self.config.todo_card && !joined);
        self.state.set_ready(Kind::Calendar, self.config.calendar_card);
        if let Some(view) = &mut self.views.todo {
            view.join(&self.ui, joined)?;
        }
        if let Some(view) = &mut self.views.calendar {
            view.pick_days(&self.ui, joined)?;
        }
        Ok(())
    }

    /// The to-do beside the month shows the day picked there.
    fn follow_day(&mut self) -> Result<()> {
        if !self.joined() {
            return Ok(());
        }
        let day = self.views.calendar.as_ref().and_then(Calendar::picked);
        if let Some(view) = &mut self.views.todo {
            view.look_at(&self.ui, day)?;
        }
        // A task may have been finished with on the way.
        self.plan()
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
    fn wings(&mut self, view: View) -> (f32, f32) {
        let pad = self.pad(view);
        let (one, other) = self.base_wings(view);
        (one + pad, other + pad)
    }

    /// What each side of a split bar grows by for the user's own things: both
    /// alike, so it stays balanced. Nothing when they would not fit.
    fn pad(&mut self, view: View) -> f32 {
        let Some(camera) = self.camera.filter(|_| self.split()) else { return 0.0 };
        let View::Bar { bubble, .. } = view else { return 0.0 };
        let pad = self.extras.width().max(self.extras_right.width());
        let (one, other) = self.base_wings(view);
        // The pet is at the right end, and a bubble hangs off it.
        let ball = bubble.and_then(|k| self.views.get(k)).map_or(0.0, |a| GAP + a.ball());
        let room = (CANVAS.0 - camera.width) / 2.0 - one.max(other + self.pet_room() + ball);
        if pad <= room { pad } else { 0.0 }
    }

    /// The two sides with only music and AI on them. With something on both,
    /// they are as long as each other.
    fn base_wings(&mut self, view: View) -> (f32, f32) {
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
        (camera / 2.0 + one, camera / 2.0 + other + self.pet_room())
    }

    /// What the pet needs, if there is one.
    fn pet_room(&self) -> f32 {
        if self.pet.is_some() { pet::ROOM } else { 0.0 }
    }

    /// What the closed bar gets wider by for the pet, at its right end. An
    /// empty one has room enough, except beside a camera.
    fn den(&mut self, view: View) -> f32 {
        let split = self.split();
        let wanted = match view {
            _ if self.pet.is_none() => false,
            View::Compact { .. } | View::Step { .. } => true,
            View::Bar { .. } => split || self.extras.width() > 0.0 || self.parts(view) != (0.0, 0.0),
            View::Idle => split && !self.state.quiet,
            _ => false,
        };
        if wanted { pet::ROOM } else { 0.0 }
    }

    /// Puts the views of an open card in their places, before they are
    /// measured, as their height hangs on their width.
    fn lay_out(&mut self, view: View) -> Result<Option<Opened>> {
        let View::Expanded(kind) = view else { return Ok(None) };
        let camera = self.camera.filter(|_| self.split() && matches!(kind, Kind::Music | Kind::Ai));
        let beside = self.config.lyrics_beside && !self.split();
        if let Some(music) = self.views.music.as_mut().filter(|_| beside && kind == Kind::Music) {
            music.lead(&self.ui)?;
        }
        let sings = kind == Kind::Music && self.views.music.as_ref().is_some_and(Music::sings);
        // Opening is never narrower than the closed bar, so what is in the card
        // spreads to that. A split bar is not placed this way.
        let full = if self.split() { EXPANDED_WIDTH } else { EXPANDED_WIDTH.max(self.rested) };
        let month = kind == Kind::Calendar && self.joined();
        let card = camera.map(|c| {
            let reach = self.reach(c.width);
            let both = self.state.sides() == (true, true);
            // A question or a piece of news has both sides to itself.
            let sung = self.state.paired && self.views.music.as_ref().is_some_and(Music::sings);
            Opened { pair: self.state.paired, sung, ..opened(reach, both) }
        }).or((beside && sings).then(|| song(self.rested))).or(month.then(|| agenda(full)));
        let column = |from, width| Column { from, width };
        let half = SONG_WIDTH.max(self.rested) / 2.0;
        let at = match card {
            Some(o) if o.pair => {
                let middle = CANVAS.0 / 2.0;
                let right = column(middle, o.from + o.width - middle);
                [(Kind::Music, Some(column(o.from, middle - o.from))), (Kind::Ai, Some(right))]
            }
            Some(o) if o.month => {
                let half = o.width / 2.0;
                [(Kind::Calendar, Some(column(o.from, half))), (Kind::Todo, Some(column(o.from + half, half)))]
            }
            Some(o) if o.sung => [(kind, Some(column(o.from, half))), (kind, None)],
            _ => {
                let one = card.map_or(column(left(full), full), |o| column(o.from, o.width));
                [(kind, Some(one)), (kind, None)]
            }
        };
        for (kind, at) in at {
            if let (Some(view), Some(at)) = (self.views.get(kind), at) {
                view.set_column(&self.ui, at)?;
            }
        }
        if let Some(music) = &mut self.views.music {
            // It knows its place before the lyrics open.
            let words = beside.then(|| column(CANVAS.0 / 2.0, half));
            music.set_beside(&self.ui, at[1].1.filter(|_| card.is_some_and(|o| o.pair)).or(words))?;
        }
        Ok(card)
    }

    /// Which side of the open card `x` is on, if it has two.
    fn side(&self, x: f32) -> Option<Kind> {
        let card = self.opened.filter(|o| o.pair)?;
        Some(if card.sung || card.from + x < CANVAS.0 / 2.0 { Kind::Music } else { Kind::Ai })
    }

    /// Of an open card that shows two views, the one at `x`.
    fn part(&self, x: f32) -> Option<Kind> {
        if let Some(o) = self.opened.filter(|o| o.month) {
            return Some(if x < o.width / 2.0 { Kind::Calendar } else { Kind::Todo });
        }
        self.side(x)
    }

    /// Where the view of `kind` starts within the open card.
    fn inset(&self, kind: Kind) -> f32 {
        match self.opened {
            Some(o) if o.pair && kind == Kind::Ai => CANVAS.0 / 2.0 - o.from,
            Some(o) if o.month && kind == Kind::Todo => o.width / 2.0,
            _ => 0.0,
        }
    }

    fn size(&mut self, view: View) -> (f32, f32) {
        let usual = self.usual_size(view);
        let den = self.den(view);
        let usual = (usual.0 + den, usual.1);
        match self.camera {
            None => usual,
            // With nothing to say it is just the camera.
            Some(c) if view == View::Hidden => (c.width, 0.0),
            Some(c) if view == View::Idle => match self.pet {
                Some(_) if den > 0.0 => (c.width + den, row(c.height)),
                Some(_) if !self.state.quiet => (usual.0.max(c.width), usual.1 + c.height),
                _ => (c.width, c.height),
            },
            // Split, the bar is in line with the camera.
            Some(c) if self.split() && matches!(view, View::Bar { .. }) => {
                let (one, other) = self.wings(view);
                (c.width + one + other + den, row(c.height))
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
            View::Step { .. } => self.views.ai.as_ref().map_or(IDLE, |a| a.size(Form::Step)),
            View::Bar { .. } => {
                let (music, ai) = self.parts(view);
                // Split round a camera, they are counted in its two sides.
                let own = if self.split() { 0.0 } else { self.extras.width() };
                if own + music + ai > 0.0 { (own + music + ai, PILL) } else { IDLE }
            }
            View::Expanded(kind) => {
                if let Some(card) = self.opened.filter(|o| o.month) {
                    // As tall as the taller of the two.
                    let mut tall = |kind| self.views.get(kind).map_or(0.0, |a| a.size(Form::Expanded).1);
                    return (card.width, tall(Kind::Calendar).max(tall(Kind::Todo)));
                }
                let (w, h) = self.views.get(kind).map_or(IDLE, |a| a.size(Form::Expanded));
                (self.opened.filter(|o| o.sung && !o.pair).map_or(w, |o| o.width), h)
            }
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
        self.tell_dock();
        self.camera = self.windows.camera();
        let below = self.below();
        let split = self.split();
        // Its two sides are those of the wide bar.
        self.state.wide = self.config.wide || split;
        // A question or a piece of news takes the whole card.
        let news = self.views.ai.as_ref().is_some_and(Ai::has_news);
        self.state.paired = split && self.state.sides() == (true, true) && !news;
        self.follow_steps();
        self.extras()?;
        // Split, they are part of the two sides, not a length of their own.
        let own = if split { 0.0 } else { self.extras.width() };
        self.state.extra = self.extras.width() + self.extras_right.width() > 0.0;
        self.keep_launcher()?;
        let view = self.state.view();
        self.opened = self.lay_out(view)?;
        let card = self.opened;
        let size = self.size(view);
        let old = self.area;
        let parts = self.parts(view);
        let den = self.den(view);
        // Where the two parts of the wide bar start, and how far the middle of
        // the island is from the middle of the screen.
        let own = if matches!(view, View::Bar { .. }) { own } else { 0.0 };
        let (first, second, shift) = match self.camera {
            Some(c) if split && matches!(view, View::Bar { .. } | View::Idle) => {
                let (first, second, shift) = split_bar(parts, self.base_wings(view), c.width);
                (first, second, shift + den / 2.0)
            }
            // Under a camera, the two may be narrower than what they hang from.
            _ => {
                let whole = own + parts.0 + parts.1;
                let start = left(if whole > 0.0 { whole } else { size.0 }) + own;
                (start, start + parts.0, 0.0)
            }
        };
        // The user's own things keep to the outer ends.
        let ends = match self.camera.filter(|_| self.pad(view) > 0.0) {
            Some(c) => {
                let (one, other) = self.wings(view);
                let edge = (CANVAS.0 - c.width) / 2.0;
                let (first, second) = (self.extras.width(), self.extras_right.width());
                let end = edge + c.width + other;
                ((first > 0.0).then_some(edge - one), (second > 0.0).then(|| end - second))
            }
            None => ((own > 0.0).then(|| first - own), None),
        };
        let changed = self.shown != Some((view, parts, ends, self.camera, split, card));
        if changed {
            self.shown = Some((view, parts, ends, self.camera, split, card));
            self.extras.arrange(&self.ui, ends.0)?;
            self.extras_right.arrange(&self.ui, ends.1)?;
            let (shown, bubble) = match view {
                View::Hidden | View::Idle => (None, None),
                View::Compact { main, bubble } => (Some((main, Form::Compact)), bubble),
                View::Expanded(kind) => (Some((kind, Form::Expanded)), None),
                View::Step { bubble } => (Some((Kind::Ai, Form::Step)), bubble),
                View::Bar { bubble, .. } => (None, bubble),
            };
            // Split and short, each side is half of the small pill, or with one
            // thing to show, the whole of it spread round the camera.
            let (music_part, ai_part) = match (view, self.camera) {
                (View::Bar { music, ai, .. }, Some(c)) if split && !self.config.split_long => {
                    let wing = self.base_wings(view).0;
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
            for kind in [Kind::Music, Kind::Ai, Kind::Notice, Kind::Call, Kind::Run, Kind::Connect, Kind::Focus, Kind::Todo, Kind::Calendar, Kind::Clips, Kind::Shelf, Kind::Status, Kind::Memory, Kind::Launcher, Kind::Plugin, Kind::Pet, Kind::Reminder, Kind::Update, Kind::Menu] {
                if let Some(a) = self.views.get(kind) {
                    let form = match (view, kind) {
                        (View::Bar { music: true, .. }, Kind::Music) => music_part,
                        (View::Bar { ai: true, .. }, Kind::Ai) => ai_part,
                        (_, Kind::Ai) if card.is_some_and(|o| o.sung) => Form::Hidden,
                        (_, Kind::Music | Kind::Ai) if card.is_some_and(|o| o.pair) => Form::Expanded,
                        (_, Kind::Todo) if card.is_some_and(|o| o.month) => Form::Expanded,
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

        let halves = card.is_some_and(|o| o.pair || o.sung || o.month);
        if halves {
            let tall = (size.1 - below - SEAM_GAP * 2.0).max(1.0);
            let seam = card.filter(|o| o.month).map_or(CANVAS.0 / 2.0, |o| o.from + o.width / 2.0);
            if (tall, seam) != self.ruled {
                self.ruled = (tall, seam);
                self.seam.resize(&self.ui, (1.0, tall))?;
                self.seam.visual.SetOffset(self.ui.v3((seam - 0.5, SEAM_GAP)))?;
                self.seam.redraw(&self.ui, |c| c.line((0.5, 0.0), (0.5, tall), 1.0, &c.white(0.12)?))?;
            }
        }
        self.seam.show(&self.ui, halves)?;

        let open = matches!(view, View::Expanded(_));
        let telling = matches!(view, View::Step { .. });
        // Split and closed, everything is in the row of the camera. Else it is
        // below it, as is a line of text, which cannot be split.
        let beside = split && !open && !telling;
        let lift = if beside { (row(below) - PILL) / 2.0 } else { below };
        self.main.lower(&self.ui, lift)?;
        // The views stay in the middle of what the pet leaves them.
        self.main.shift(&self.ui, if split && !telling { 0.0 } else { -den / 2.0 })?;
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
            // A line that is there for a moment does not count as its width.
            if size.1 > 0.0 && !telling {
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
        let out = geared || matches!(view, View::Compact { bubble: Some(_), .. } | View::Bar { bubble: Some(_), .. } | View::Step { bubble: Some(_) });
        let long = match view {
            View::Compact { bubble: Some(kind), .. } | View::Bar { bubble: Some(kind), .. } | View::Step { bubble: Some(kind) } => {
                self.views.get(kind).map_or(PILL, |a| a.ball())
            }
            _ => PILL,
        };
        let width = if open { wide } else { size.0 };
        // The Angel theme's wings stick out, and what is beside stays clear.
        let ears = if self.shown_theme().angel { crate::angel::reach(open) } else { 0.0 };
        let reach = if out { width / 2.0 + ears + GAP + long / 2.0 } else { 0.0 };
        self.bubble.slide(&self.ui, middle + shift + reach)?;
        // Smaller while hidden, so its outline never peeks out.
        // Beside the camera it is no taller than the camera's row.
        let full = if beside { PILL.min(row(below)) } else { PILL };
        let ball = if out { full } else { (size.1 - below - 10.0).clamp(0.0, PILL - 10.0) };
        self.bubble.morph(&self.ui, (if out { long } else { ball }, ball))?;

        // Glass would show what waits behind the main pill.
        self.bubble.appear(&self.ui, out)?;
        #[cfg(windows)]
        self.polish(false)?;

        self.follow_music();

        let from = left(wide) + shift;
        let bar = match view {
            View::Compact { .. } | View::Bar { .. } | View::Step { .. } => true,
            View::Idle => !self.state.quiet,
            _ => false,
        };
        self.perch = None;
        if let Some(pet) = self.pet.as_mut().filter(|_| bar) {
            let (x, own) = pet::perch((from, from + wide), den);
            // Only an empty bar has room to walk.
            pet.place(&self.ui, x, lift, if den > 0.0 { 0 } else { pet::reach(wide) })?;
            self.perch = Some(own);
        }
        let end = from + wide + if out { ears + GAP + long } else { 0.0 };
        self.drawn = (from, end, size.1);
        self.area = if open && self.hover { cover(old, self.drawn) } else { self.drawn };
        self.watch();
        self.follow_look();
        // Out of the way means that even clicks at the very top get through.
        let gone = self.gone();
        if gone {
            self.hover = false;
        }
        self.windows.listen(!gone && !self.unseen());
        self.follow_pet()?;
        self.follow_keys();
        self.fit()
    }

    /// Brings the pet, or sends it away, as the settings have it.
    fn keep_pet(&mut self) -> Result<()> {
        if let Some(pet) = self.pet.take() {
            pet.remove(&self.main)?;
        }
        if let Some(animal) = self.config.pet {
            self.pet = Some(Pet::new(&self.ui, &self.main, animal)?);
            self.mind.stir(Instant::now());
        }
        self.plan_visit();
        Ok(())
    }

    pub(super) fn plan_visit(&mut self) {
        if self.config.pet.is_some() && self.config.visits {
            self.start(Timer::Visit, Duration::from_secs(u64::from(self.config.visit_minutes) * VISITS[self.visits % VISITS.len()]));
        } else {
            self.stop(Timer::Visit);
        }
    }

    /// Whether the pet may come by. Not while the island is in use or away for
    /// good, nor in a call or a round of the focus timer.
    fn welcome(&self) -> bool {
        let used = self.hover || self.typing() || matches!(self.state.view(), View::Expanded(_));
        let away = self.unseen() || (self.gone() && !self.config.alerts);
        let busy = self.state.is_live(Kind::Call) || self.views.focus.as_ref().is_some_and(Focus::running);
        !used && !away && !busy
    }

    /// The pet comes by in a card of its own. New here, it says hello.
    pub(super) fn visit(&mut self, why: Why) -> Result<()> {
        let Some(animal) = self.config.pet else { return Ok(()) };
        if let Some(old) = self.views.visit.take() {
            old.remove(&self.main)?;
        }
        let times = if why == Why::New { 0 } else { self.visits + 1 };
        self.visits = times;
        self.views.visit = Some(Visit::new(&self.ui, &self.main, (animal, self.config.nickname(animal)), why, times)?);
        self.plan_visit();
        self.alert(Kind::Pet)
    }

    /// The time of a card is over. The pet comes after it, if it is about
    /// something the pet should come for.
    fn follow_up(&mut self) -> Result<()> {
        // Another card had to wait and comes first.
        if matches!(self.state.view(), View::Expanded(_)) {
            return Ok(());
        }
        match self.errand.go(Instant::now()) {
            Some(why) if self.welcome() => self.visit(why),
            _ => Ok(()),
        }
    }

    /// Shows the pet's mood, and looks again when that will change.
    fn follow_pet(&mut self) -> Result<()> {
        let seen = self.perch.is_some() && !self.still();
        let now = Instant::now();
        let acts = self.pet.as_ref().filter(|_| self.ui.motion).map_or(&[][..], Pet::acts);
        let mood = self.mind.look(now, seen, acts);
        if let Some(pet) = &mut self.pet {
            pet.play(&self.ui, seen.then_some(mood))?;
        }
        match self.mind.next(now).filter(|_| seen) {
            Some(after) => self.start(Timer::Pet, after),
            None => self.stop(Timer::Pet),
        }
        Ok(())
    }

    fn on_pet(&self, x: f32, y: f32) -> bool {
        let aside = self.pet.as_ref().map_or(0.0, |p| p.aside(&self.ui));
        let own = x + self.start_x - aside;
        self.perch.is_some_and(|p| own >= p.0 && own <= p.1) && self.on_island(x, y)
    }

    /// Made way, and nothing of it shows.
    fn gone(&self) -> bool {
        self.state.away() && self.state.view() == View::Hidden
    }

    /// Looking a few times a second keeps the processor from resting, so only
    /// while auto hide, the edge of the screen or a key like Caps Lock depends on it.
    fn follow_look(&mut self) {
        let waiting = !self.asleep() && (self.config.hide != Hide::Off || self.state.away() || (self.config.edge && self.gone()) || (switches::asks(self.hears()) && !self.unseen()));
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

    /// Nobody can see the screen.
    fn asleep(&self) -> bool {
        self.dark || self.locked
    }

    /// Nothing has to move, as nobody sees it. Alerts come all the same.
    fn still(&self) -> bool {
        self.unseen() || self.asleep()
    }

    /// The screen went dark or came back, or the computer was locked or unlocked.
    fn sleeps(&mut self, dark: bool, locked: bool) -> Result<()> {
        let was = self.asleep();
        (self.dark, self.locked) = (dark, locked);
        if self.asleep() == was {
            return Ok(());
        }
        self.switches.forget();
        self.watch();
        self.follow_music();
        self.follow_pet()?;
        self.follow_look();
        if was {
            self.look_at_switches()?;
            self.look()?;
            self.measure()
        } else {
            self.stop(Timer::Memory);
            Ok(())
        }
    }

    /// Runs the clock and the audio meter only while they are visible.
    fn follow_music(&self) {
        let music = self.views.music.as_ref();
        let heard = music.filter(|m| !self.still() && m.wants_levels());
        self.levels.set(heard.map(|m| m.track().app.as_str()));
        match music.and_then(Music::next_tick) {
            Some(after) if !self.still() => self.start(Timer::Tick, after),
            _ => self.stop(Timer::Tick),
        }
    }

    fn drain(&mut self) -> Result<()> {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Config(text, seen_gen) => {
                    let latest_gen = Config::save_generation();
                    let text = if seen_gen == latest_gen {
                        text
                    } else {
                        let Ok(fresh) = std::fs::read_to_string(Config::path()) else { continue };
                        if Config::is_own_save(latest_gen, &fresh) { continue; }
                        fresh
                    };
                    if let Some(config) = Config::update(&text, &self.config) {
                        let changed = if self.save_trouble.is_some() {
                            // Pending local edits failed to save earlier; retry merging
                            // them into the newly valid file instead of reverting them.
                            let prev_trouble = self.save_trouble.clone();
                            self.save_config();
                            self.save_trouble != prev_trouble
                        } else {
                            let applied = self.sync_config(config)?;
                            self.saved_config = self.config.clone();
                            applied
                        };
                        if changed {
                            self.fill_settings(None, None)?;
                            if self.state.view() == View::Expanded(Kind::Menu) {
                                if let Some(page) = self.views.menu.as_ref().map(|m| m.page) {
                                    self.fill_menu(page, None)?;
                                }
                            }
                            self.refresh()?;
                        }
                    }
                }
                Event::Media(track, players, favourite, fav_ack) => self.media(track.map(|t| *t), players, favourite, fav_ack)?,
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
                Event::Device(mut device) => {
                    if self.config.devices {
                        device.chosen = self.config.looks.iter().find(|l| l.0 == device.name).map(|l| l.1);
                        self.status(Status::Device(device))?;
                    }
                }
                Event::Worn => self.tell_dock(),
                Event::Frame(frame) => {
                    if let Some(view) = &mut self.views.status {
                        view.frame(&self.ui, frame)?;
                    }
                }
                Event::Dark(dark) => self.sleeps(dark, self.locked)?,
                Event::Locked(locked) => self.sleeps(self.dark, locked)?,
                Event::PowerMode(mode) => {
                    let change = self.power.mode(mode, Instant::now());
                    if let Some(change) = change.filter(|_| self.config.power) {
                        // The app of a plugin may have done it, and says so in a moment.
                        if self.views.plugins.is_some() {
                            self.held = Some(change);
                            self.start(Timer::Mode, Duration::from_millis(300));
                        } else {
                            self.status(Status::Power(change))?;
                        }
                    }
                }
                Event::Alert(alert) => {
                    if matches!(alert.about.as_str(), "mode" | "power") {
                        self.held = None;
                        self.power.told(Instant::now());
                    }
                    self.status(Status::App(alert))?;
                }
                Event::GitHub { generation, news } => self.github(generation, news)?,
                Event::Dock(ask) => self.dock(ask)?,
                Event::Plugin(news) => self.plugin(news)?,
                Event::PluginChose(id, new) => {
                    plugins::choose(&id, &new);
                    self.fill_settings(Some(Page::Plugin), None)?;
                }
                Event::PluginSettings(id) => {
                    self.plugin_page = Some(id);
                    self.open_settings(Page::Plugin)?;
                }
                Event::Store => self.stored()?,
                Event::Memory(apps) => {
                    if let Some(view) = &mut self.views.memory {
                        view.list(&self.ui, apps)?;
                    }
                }
                Event::Icon(picture) => {
                    self.extras.set_picture(picture);
                    self.refresh()?;
                }
                Event::IconChosen(chosen) => self.icon_chosen(chosen)?,
                Event::CustomImage(chosen) => self.custom_image_chosen(chosen)?,
                Event::CustomImported(got) => self.custom_imported(got)?,
                #[cfg(target_os = "linux")]
                Event::Desktop(news) => self.desktop(news)?,
                Event::Picture(got) => self.pictured(got.map(|p| *p))?,
                Event::Reel(frame) => self.reeled(*frame)?,
                Event::Behind(Pane::Settings, shot) => {
                    if let Some(settings) = &mut self.settings {
                        settings.show_behind(&self.ui, shot)?;
                    }
                    #[cfg(windows)]
                    if let Some(behind) = &self.behind_settings {
                        behind.done();
                    }
                }
                Event::Behind(Pane::Island, shot) => {
                    let real = shot.real;
                    let old = self.seen.replace(shot).map(|s| s.real);
                    self.glaze()?;
                    if old != Some(real) {
                        self.main.seen(real)?;
                        self.bubble.seen(real)?;
                    }
                    #[cfg(windows)]
                    if let Some(behind) = &self.behind {
                        behind.done();
                    }
                }
                Event::Clip(clip) => {
                    // It may have been on its way when this was switched off.
                    if let Some(view) = self.views.clips.as_mut().filter(|_| self.config.clip_card) {
                        view.add(&self.ui, *clip)?;
                        self.clips_changed()?;
                    }
                }
                Event::Shelf(news) => self.shelf(news)?,
                Event::Phone(news) => self.phoned(news)?,
                Event::PhoneFolder(folder) => self.folder_chosen(folder)?,
                Event::Launcher(news) => {
                    if let Some(view) = &mut self.views.launcher {
                        view.news(&self.ui, news)?;
                    }
                }
                Event::Dropped => self.dropped()?,
                Event::Pins(saved) => {
                    if let Some(view) = &mut self.views.clips {
                        view.saved(&self.ui, saved)?;
                        self.clips_changed()?;
                    }
                }
                Event::Update(news) => self.update_news(news)?,
                Event::Switched => self.look_at_switches()?,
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
        if let ai::Update::Step(_, step) = &mut update {
            if !self.config.step_files {
                step.hide_file();
            }
        }
        if self.views.ai.is_none() {
            let mut view = Ai::new(&self.ui, &self.main, &self.bubble)?;
            view.numbers = self.config.numbers;
            view.steps = self.config.steps;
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
            if self.config.visit_done && !news.waiting {
                self.errand.hear(Why::Done, Instant::now());
            }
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

    /// Whether the closed island tells of a step now, and when to look again.
    fn follow_steps(&mut self) {
        // Over a window in the way only if alerts may do that too.
        let hidden = self.unseen() || (self.state.away() && !self.config.alerts);
        let wait = self.views.ai.as_ref().and_then(Ai::telling_for);
        self.state.telling = !hidden && self.views.ai.as_ref().is_some_and(Ai::telling);
        match wait {
            Some(wait) => self.start(Timer::Step, wait + Duration::from_millis(10)),
            None => self.stop(Timer::Step),
        }
    }

    fn wanted(&self, tool: usize) -> bool {
        tool_wanted(&self.config, tool)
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
        self.views.ai.as_ref().is_some_and(Ai::typing) || self.views.todo.as_ref().is_some_and(Todo::typing)
            || self.views.clips.as_ref().is_some_and(Clips::typing) || self.views.launcher.as_ref().is_some_and(Launcher::typing)
    }

    fn typed(&mut self, unit: u16) -> Result<()> {
        if let Some(view) = self.views.todo.as_mut().filter(|v| v.typing()) {
            if view.key(&self.ui, unit)? {
                if let Some(text) = window::clipboard(self.windows.input) {
                    view.paste(&self.ui, &text)?;
                }
            }
            // One added to another day has a time.
            self.plan()?;
            // A task more makes the card taller.
            return self.refresh();
        }
        if let Some(view) = self.views.clips.as_mut().filter(|v| v.typing()) {
            if view.key(&self.ui, unit)? {
                if let Some(text) = window::clipboard(self.windows.input) {
                    view.paste(&self.ui, &text)?;
                }
            }
            self.clip_wanted();
            if !self.typing() && !self.hover {
                // Long enough to see that it was copied.
                self.start(Timer::Close, CLOSE);
            }
            return self.refresh();
        }
        if let Some(view) = self.views.launcher.as_mut().filter(|v| v.typing()) {
            if view.key(&self.ui, unit)? {
                if let Some(text) = window::clipboard(self.windows.input) {
                    view.paste(&self.ui, &text)?;
                }
            }
            return self.launcher_wanted();
        }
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
        if !self.typing() {
            return Ok(());
        }
        if let Some(view) = self.views.ai.as_mut().filter(|v| v.typing()) {
            view.stop_typing(&self.ui)?;
        }
        if let Some(view) = self.views.todo.as_mut().filter(|v| v.typing()) {
            view.stop_typing(&self.ui)?;
        }
        if let Some(view) = self.views.clips.as_mut().filter(|v| v.typing()) {
            view.stop_typing(&self.ui)?;
        }
        if let Some(view) = self.views.launcher.as_mut().filter(|v| v.typing()) {
            view.stop_typing(&self.ui)?;
        }
        if !self.hover {
            self.start(Timer::Close, CLOSE);
        }
        self.refresh()
    }

    /// Starts to list what is copied, as the user switched that on.
    fn watch_clips(&mut self) -> Result<()> {
        if self.views.clips.is_none() {
            self.views.clips = Some(Clips::new(&self.ui, &self.main, &self.bubble)?);
        }
        if let Some(view) = self.views.clips.as_mut().filter(|_| self.config.clip_save) {
            view.save_pins(true);
        }
        self.state.set_ready(Kind::Clips, true);
        sources::clips::watch();
        if let Some(every) = sources::clips::LOOKS {
            self.start(Timer::Clips, every);
        }
        Ok(())
    }

    /// Stops that and forgets them all. Saved ones stay saved.
    fn unwatch_clips(&mut self) -> Result<()> {
        sources::clips::unwatch();
        self.stop(Timer::Clips);
        self.state.set_ready(Kind::Clips, false);
        // Closes it, should it be open.
        self.state.set_live(Kind::Clips, false);
        self.views.clips.as_mut().map_or(Ok(()), |v| v.forget(&self.ui))
    }

    /// The card may be taller or shorter now.
    fn clips_changed(&mut self) -> Result<()> {
        if self.state.view() == View::Expanded(Kind::Clips) { self.refresh() } else { Ok(()) }
    }

    /// Does what was asked for on that card.
    fn clip_wanted(&mut self) {
        match self.views.clips.as_mut().and_then(Clips::take) {
            Some(Want::Copy(what)) => sources::clips::put(self.windows.input, &what),
            Some(Want::Drag(what)) => self.dragging = crate::drag::start(self.windows.input, &what),
            None => {}
        }
    }

    /// Makes the launcher once it is first needed, as many never open it.
    fn keep_launcher(&mut self) -> Result<()> {
        if self.views.launcher.is_none() && self.state.view() == View::Expanded(Kind::Launcher) {
            let mut view = Launcher::new(&self.ui, &self.main, &self.bubble)?;
            view.set_pins(&self.ui, &self.config.launcher_pins)?;
            self.views.launcher = Some(view);
        }
        Ok(())
    }

    /// Pins an app in the launcher, after those that are, or takes its pin off.
    fn pin_app(&mut self, id: String) -> Result<()> {
        let pins = &mut self.config.launcher_pins;
        match pins.iter().position(|p| *p == id) {
            Some(at) => _ = pins.remove(at),
            // They are saved on one line, with this between them.
            None if id.contains(['|', '\n', '\r']) => return Ok(()),
            None => pins.push(id),
        }
        if let Some(view) = &mut self.views.launcher {
            view.set_pins(&self.ui, &self.config.launcher_pins)?;
        }
        self.save_config();
        Ok(())
    }

    /// Starts the app that was chosen, and closes the launcher after.
    fn launcher_wanted(&mut self) -> Result<()> {
        match self.views.launcher.as_mut().and_then(Launcher::take) {
            Some(launcher::Want::Start(id)) => launch::start(&id),
            Some(launcher::Want::Close) => {}
            Some(launcher::Want::Pin(id)) => return self.pin_app(id),
            None => return Ok(()),
        }
        self.state.close();
        self.parked = os::pointer();
        // Over an app the bar does not stay without the pointer.
        self.start(Timer::Close, CALLED);
        self.end_alert()
    }

    /// What was dragged out is let go, wherever that was.
    fn dropped(&mut self) -> Result<()> {
        self.dragging = false;
        self.unpress()?;
        self.left_island()
    }

    /// Forgets that the button was held, which others are told of now.
    fn unpress(&mut self) -> Result<()> {
        (self.pressed, self.spent, self.press) = (false, false, None);
        self.let_aim_go()?;
        self.look_away()?;
        #[cfg(target_os = "linux")]
        os::let_go();
        for bead in [self.views.clips.as_ref().and_then(|v| v.bead()), self.views.shelf.as_ref().and_then(|v| v.bead())].into_iter().flatten() {
            bead.let_go(&self.ui)?;
        }
        Ok(())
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
                self.save_config();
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
        let now = Instant::now();
        match run.code {
            Some(code) => self.mind.built(code == 0, now),
            None => self.mind.stir(now),
        }
        let news = view.apply(&self.ui, run)?;
        self.state.set_live(Kind::Run, true);
        self.start(Timer::Second, Duration::from_secs(1));
        self.shown = None;
        if news { self.alert(Kind::Run) } else { self.refresh() }
    }

    fn plugin(&mut self, news: plugins::News) -> Result<()> {
        // Switched off while this was on its way.
        if !plugins::fresh(&news) {
            return Ok(());
        }
        store::due(self.config.plugin_news, self.config.plugin_auto);
        if let Some(view) = &mut self.views.plugins {
            if view.news(&self.ui, news)? {
                self.plugins_changed()?;
            }
        }
        // It says there what went wrong.
        self.fill_settings(Some(Page::Plugin), None)?;
        self.fill_settings(Some(Page::Plugins), None)
    }

    /// The list of plugins was read, or one was installed or could not be.
    fn stored(&mut self) -> Result<()> {
        self.sync_plugins()?;
        self.fill_settings(Some(Page::Store), None)?;
        self.fill_settings(Some(Page::Plugins), None)
    }

    /// Goes by which plugins are there and switched on now.
    fn sync_plugins(&mut self) -> Result<()> {
        plugins::sync();
        let on = plugins::on();
        if self.views.plugins.is_none() && !on.is_empty() {
            let mut view = Plugins::new(&self.ui, &self.main, &self.bubble)?;
            view.show(&self.ui, &self.config.plugin_last)?;
            view.pin(&self.ui, &self.config.plugin_pins)?;
            self.views.plugins = Some(view);
        }
        let Some(view) = &mut self.views.plugins else { return Ok(()) };
        if !view.list(&self.ui, on)? {
            return Ok(());
        }
        self.plugins_changed()?;
        // Its shortcut is only taken while it does something.
        self.set_keys();
        match self.awaited.take_if(|id| plugins::on().iter().any(|o| o.id == *id)) {
            Some(id) => self.show_plugin(&id),
            None => Ok(()),
        }
    }

    /// Opens the island on this one.
    fn show_plugin(&mut self, id: &str) -> Result<()> {
        if let Some(view) = &mut self.views.plugins {
            view.show(&self.ui, id)?;
        }
        self.state.reveal();
        self.state.peek(true);
        self.state.open(Kind::Plugin);
        // Closes by itself unless the pointer is on it by then.
        self.start(Timer::Close, KEYED);
        self.refresh()
    }

    fn plugins_changed(&mut self) -> Result<()> {
        let now = self.views.plugins.as_ref().map_or((false, false), Plugins::state);
        let kind = Kind::Plugin;
        if now != (self.state.has(kind), self.state.is_live(kind)) {
            self.state.set_ready(kind, now.0);
            self.state.set_live(kind, now.1);
            self.shown = None;
        } else if self.state.view() != View::Expanded(kind) && self.config.plugin_pins.is_empty() {
            // Nobody sees more of it than was just drawn.
            self.tell_dock();
            return Ok(());
        }
        self.refresh()?;
        self.look_again()
    }

    /// Opens what is under the pointer, or else the first there is.
    fn expand(&mut self, under: Option<Kind>) -> Result<()> {
        let closed = !matches!(self.state.view(), View::Expanded(_));
        self.state.expand(under);
        let pointed = self.pointed.take();
        match &mut self.views.plugins {
            // The one that is pointed at, not the last one that was used.
            Some(view) if closed && self.state.view() == View::Expanded(Kind::Plugin) => match pointed {
                Some(id) => view.show(&self.ui, &id),
                None => view.show_shut(&self.ui),
            },
            _ => Ok(()),
        }
    }

    /// Does what was clicked on the page of the plugins, and looks after what is at work.
    fn plugin_wanted(&mut self) -> Result<()> {
        let Some(view) = &mut self.views.plugins else { return Ok(()) };
        let want = view.take();
        match view.next() {
            Some(due) => self.start(Timer::Busy, due + Duration::from_millis(5)),
            None => self.stop(Timer::Busy),
        }
        match want {
            Some(plugin::Want::Settings(id)) => {
                self.plugin_page = Some(id);
                self.open_settings(Page::Plugin)
            }
            Some(plugin::Want::Pin(id)) => self.pin_plugin(&id),
            None => Ok(()),
        }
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

    fn status_showing_github(&self) -> bool {
        self.state.view() == View::Expanded(Kind::Status)
            && self.views.status.as_ref().is_some_and(StatusView::is_github)
    }

    fn can_show_alert(&self, kind: Kind) -> bool {
        let asks = self.views.ai.as_ref().is_some_and(|a| a.asking() || a.has_asks());
        let used = (self.hover || self.typing()) && matches!(self.state.view(), View::Expanded(k) if k != kind);
        // Nor what files are about to be dropped on.
        let used = used || (self.hauling && kind != Kind::Shelf);
        if kind == Kind::Ai { !used || asks } else { !(used || asks) }
    }

    fn defer_status(&mut self) {
        if !self.later.contains(&Kind::Status) {
            self.later.push(Kind::Status);
        }
    }

    /// Shows a message about power, a device, or from a plugin. It waits while
    /// the pointer is on a pull request, which is there to be clicked.
    fn status(&mut self, status: Status) -> Result<()> {
        if self.hover && self.status_showing_github() {
            // The levels of a device come after it, and are no message of their own.
            if !matches!(&status, Status::Device(d) if d.on && d.battery.any()) {
                self.status_pending = Some(status);
                self.defer_status();
            }
            return Ok(());
        }
        self.status_now(status)
    }

    fn status_now(&mut self, status: Status) -> Result<()> {
        let news = match &mut self.views.status {
            Some(view) => view.replace(&self.ui, status)?,
            None => {
                self.views.status = Some(StatusView::new(&self.ui, &self.main, status)?);
                true
            }
        };
        if news { self.alert(Kind::Status) } else { Ok(()) }
    }

    fn github(&mut self, generation: u64, news: github::News) -> Result<()> {
        if !github::accept_event(self.github_gen, self.config.github, generation) {
            return Ok(());
        }
        match news {
            github::News::Status(status) => {
                self.github_status = status;
                self.fill_settings(Some(Page::Notices), None)
            }
            github::News::Alerts(alerts) => {
                let cats = self.config.github_categories();
                for alert in alerts {
                    push_github_alert(&mut self.github_queue, alert, cats);
                }
                self.next_github_alert()
            }
        }
    }

    fn next_github_alert(&mut self) -> Result<()> {
        let cats = self.config.github_categories();
        prune_github_queue(&mut self.github_queue, cats);
        if self.github_queue.is_empty() {
            return Ok(());
        }
        let asks = self.views.ai.as_ref().is_some_and(|a| a.asking() || a.has_asks());
        if self.gone() && !self.config.alerts && !asks {
            self.github_queue.clear();
            return Ok(());
        }
        let status_busy = self.state.view() == View::Expanded(Kind::Status)
            || self.status_pending.is_some()
            || self.status_held;
        let can_show = self.can_show_alert(Kind::Status) && !status_busy;
        if !can_show {
            self.defer_status();
            return Ok(());
        }
        if let Some(alert) = take_next_github_alert(&mut self.github_queue, cats, true) {
            self.status_now(Status::GitHub(alert))
        } else {
            Ok(())
        }
    }

    /// The charger or the battery may have changed.
    fn powered(&mut self) -> Result<()> {
        let Some(now) = power::read() else { return Ok(()) };
        if self.battery.replace(now.level()) != Some(now.level()) && self.config.bar_battery {
            self.refresh()?;
        }
        self.thrifty = now.thrifty();
        self.watch();
        match self.power.look(now, self.config.low, Instant::now()) {
            Some(change) if self.config.power => self.status(Status::Power(change)),
            _ => Ok(()),
        }
    }

    /// Which of the special keys the user wants to hear of.
    fn hears(&self) -> switches::Want {
        let c = &self.config;
        switches::Want { locks: c.locks, mic: c.mics, language: c.layouts, levels: c.levels }
    }

    /// Says what a special key of the keyboard changed. It takes the place of
    /// nothing that is open, and is not worth telling later.
    fn look_at_switches(&mut self) -> Result<()> {
        if self.still() {
            self.switches.forget();
            return Ok(());
        }
        let Some(change) = self.switches.look(self.hears()) else { return Ok(()) };
        let own = self.views.status.as_ref().is_some_and(StatusView::is_switch);
        let free = match self.state.view() {
            View::Expanded(Kind::Status) => own,
            View::Expanded(_) => false,
            _ => true,
        };
        if free && !self.status_held && self.can_show_alert(Kind::Status) { self.status(Status::Switch(change)) } else { Ok(()) }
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
        // Again once someone can see it.
        if !self.asleep() {
            self.start(Timer::Memory, Duration::from_secs(if open { 2 } else if live { 5 } else { 20 }));
        }
        self.refresh()
    }

    /// Makes way for app windows, and comes back when they are gone.
    fn look(&mut self) -> Result<()> {
        let wide = self.usual.max(IDLE.0);
        // The settings window is about the island, so it stays while the user
        // is in there, and only then. A fullscreen app is one like any other: the
        // island can be over it, but has to be called there too.
        let shown = self.settings.is_some() && self.windows.in_front();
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
        if !self.edge.look(on && self.config.edge && self.gone() && !self.unseen(), pressed) {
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
        // On a file of the shelf it is about that one.
        if self.state.view() == View::Expanded(Kind::Shelf) && !self.pressed {
            let top = self.below() + if self.state.peeking() { self.windows.top() } else { 0.0 };
            let at = self.cursor().map(|(x, y)| (x + self.area.0 - self.start_x - self.inset(Kind::Shelf), y - top));
            if let (Some((x, y)), Some(view)) = (at, &mut self.views.shelf) {
                if view.look_there(&self.ui, x, y)? {
                    self.look_away()?;
                    return self.shelf_changed();
                }
            }
        }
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
            4 if !self.config.clip_card => return Ok(()),
            // The same key closes it again.
            6 if !self.state.has(Kind::Plugin) => return Ok(()),
            1 | 4 | 5 | 6 if match self.state.view() {
                View::Expanded(kind) => id == 1 || kind == match id { 4 => Kind::Clips, 5 => Kind::Launcher, _ => Kind::Plugin },
                _ => false,
            } => {
                self.state.close();
                self.state.peek(false);
                return self.end_alert();
            }
            1 => {
                self.state.reveal();
                self.state.peek(true);
                self.expand(self.shelf_first())?;
                None
            }
            2 => {
                let _ = self.player.send(media::Command::ShowNext);
                self.views.music.as_ref().map(|_| Kind::Music)
            }
            4 => {
                self.state.reveal();
                self.state.peek(true);
                Some(Kind::Clips)
            }
            5 => {
                self.state.reveal();
                self.state.peek(true);
                Some(Kind::Launcher)
            }
            6 => {
                self.state.reveal();
                self.state.peek(true);
                Some(Kind::Plugin)
            }
            _ => {
                let _ = self.player.send(media::Command::Toggle);
                return Ok(());
            }
        };
        if let Some(kind) = kind {
            self.state.open(kind);
        }
        // A question that waits for an answer stays in front.
        if id == 4 && self.state.view() == View::Expanded(Kind::Clips) {
            if let Some(view) = &mut self.views.clips {
                view.search(&self.ui)?;
            }
        }
        if id == 5 && self.state.view() == View::Expanded(Kind::Launcher) {
            self.keep_launcher()?;
            if let Some(view) = &mut self.views.launcher {
                view.search(&self.ui)?;
            }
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
        // It may be the first of the chat app, which then is connected.
        self.fill_settings(Some(Page::Talk), None)?;
        if self.config.visit_notice {
            self.errand.hear(Why::Notice, Instant::now());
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

    /// Keep the card within reach until every tool has an answer.
    fn sync_connect(&mut self) -> Result<()> {
        if !self.pending.is_empty() {
            if let Some(card) = &mut self.views.connect {
                card.fill(&self.ui, &self.pending)?;
            }
        } else if let Some(card) = self.views.connect.take() {
            let alert = self.state.view() == View::Expanded(Kind::Connect) && !self.state.wanted();
            self.state.set_ready(Kind::Connect, false);
            self.state.set_live(Kind::Connect, false);
            card.remove(&self.main)?;
            if alert {
                self.stop(Timer::Alert);
                self.next_alert()?;
            }
        }
        Ok(())
    }

    fn answer_connect(&mut self, on: bool) -> Result<()> {
        for i in 0..ai::TOOLS.len() {
            if self.pending.iter().any(|p| p.tool == i) {
                self.set_tool(i, on)?;
            }
        }
        if !on {
            self.save_config();
        }
        self.sync_connect()?;
        self.fill_settings(Some(Page::Ai), None)?;
        self.refresh()
    }

    /// Sets the one timer for the task that is due next, and tells the calendar
    /// which days have one.
    fn plan(&mut self) -> Result<()> {
        let todo = self.views.todo.as_ref().filter(|_| self.config.todo_card);
        let (next, marks) = todo.map_or((None, vec![]), |t| (t.next(), t.marks()));
        if let Some(view) = &mut self.views.calendar {
            view.mark(&self.ui, marks)?;
        }
        match next {
            // For one that is far away it wakes in between and waits again.
            Some(at) => self.start(Timer::Remind, Duration::from_secs((at - ai::now()).clamp(1, 12 * 3600) as u64)),
            None => self.stop(Timer::Remind),
        }
        Ok(())
    }

    /// Tells of the tasks that are due.
    fn remind(&mut self) -> Result<()> {
        self.stop(Timer::Remind);
        let next = self.views.todo.as_ref().filter(|_| self.config.todo_card).and_then(Todo::next);
        if next.is_none_or(|at| at > ai::now()) {
            self.plan()?;
            // One may still wait from when it could not be seen.
            let waits = self.views.reminder.as_ref().is_some_and(Reminder::any);
            let free = waits && self.can_remind() && !matches!(self.state.view(), View::Expanded(_));
            return if free { self.alert(Kind::Reminder) } else { Ok(()) };
        }
        // The minute timer comes back here.
        if !self.can_remind() {
            return Ok(());
        }
        let Some(todo) = &mut self.views.todo else { return Ok(()) };
        let told = todo.ring(&self.ui)?;
        self.plan()?;
        if told.is_empty() {
            return Ok(());
        }
        if self.views.reminder.is_none() {
            self.views.reminder = Some(Reminder::new(&self.ui, &self.main)?);
        }
        if let Some(view) = &mut self.views.reminder {
            view.add(&self.ui, told)?;
        }
        self.alert(Kind::Reminder)
    }

    /// "Done" or "Later" was pressed. The next one follows, if there is one.
    fn reminded(&mut self, id: u32, done: bool) -> Result<()> {
        if let Some(todo) = &mut self.views.todo {
            todo.answer(&self.ui, id, done)?;
        }
        self.plan()?;
        self.end_alert()
    }

    /// Not where nobody would see it. Then it waits.
    fn can_remind(&self) -> bool {
        !self.unseen() && (self.config.alerts || !self.gone())
    }

    fn reminding(&self) -> bool {
        self.state.view() == View::Expanded(Kind::Reminder)
    }

    /// Ends an alert and whatever it was showing.
    fn end_alert(&mut self) -> Result<()> {
        self.stop(Timer::Alert);
        if self.reminding() {
            if let Some(view) = &mut self.views.reminder {
                view.next(&self.ui)?;
            }
        }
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
        if !self.reminding() && self.can_remind() && self.views.reminder.as_ref().is_some_and(Reminder::any) {
            self.later.retain(|k| *k != Kind::Reminder);
            return self.alert(Kind::Reminder);
        }
        if let Some(next) = self.views.status.as_mut().and_then(StatusView::next) {
            return self.status(next);
        }
        while let Some(kind) = self.later.pop() {
            if kind == Kind::Status {
                if let Some(pending) = self.status_pending.take() {
                    return self.status(pending);
                }
                if self.status_held {
                    return self.alert(kind);
                }
                if !self.github_queue.is_empty() {
                    return self.next_github_alert();
                }
                continue;
            }
            let current = match kind {
                // It comes another time.
                Kind::Pet => false,
                // Came first already.
                Kind::Reminder => false,
                Kind::Run => self.views.runs.as_ref().is_some_and(Runs::live),
                Kind::Connect => !self.pending.is_empty(),
                Kind::Ai => self.views.ai.as_ref().is_some_and(Ai::has_news),
                Kind::Update => self.updates.state.offers().is_some() && !self.asleep(),
                _ => true,
            };
            if current {
                return self.alert(kind);
            }
        }
        self.next_github_alert()
    }

    fn media(
        &mut self,
        track: Option<media::Track>,
        players: Vec<media::Player>,
        favourite: Option<String>,
        fav_ack: media::FavouriteAck,
    ) -> Result<()> {
        match self.fav_sync.apply_worker(&mut self.config.favourite, favourite, fav_ack) {
            FavOutcome::Ignore => {}
            FavOutcome::UserChanged { save, reassert_seq } => {
                if let Some(seq) = reassert_seq {
                    let _ = self.player.send(media::Command::SetFavourite(self.config.favourite.clone(), seq));
                }
                if save {
                    self.save_config();
                }
            }
        }
        let track = track.filter(|t| !t.title.is_empty());
        // Paused players stay reachable by hovering.
        self.state.set_ready(Kind::Music, track.is_some());
        self.mind.play(track.as_ref().is_some_and(|t| t.playing), Instant::now());
        let Some(track) = track else {
            self.state.set_live(Kind::Music, false);
            let step = self.cover.on_track(None);
            self.apply_cover_step(step, true)?;
            return self.refresh();
        };
        let cover_step = self.cover.on_track(Some(&track));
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
        self.apply_cover_step(cover_step, true)?;
        self.refresh()
    }

    fn apply_cover_step(&mut self, (changed, timer): (bool, CoverTimer), animate: bool) -> Result<()> {
        match timer {
            CoverTimer::Keep => {}
            CoverTimer::Start => self.start(Timer::Cover, COVER_GRACE),
            CoverTimer::Stop => self.stop(Timer::Cover),
        }
        if changed && self.config.cover_colours && self.studio_draft.is_none() {
            self.apply_line(animate)?;
        }
        Ok(())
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
        self.pointed = None;
        let view = self.state.view();
        let beyond = x > self.size(view).0 + GAP / 2.0;
        if matches!(view, View::Bar { .. }) {
            if let Some(kind) = self.on_extras(view, x) {
                return Some(kind);
            }
        }
        let den = self.den(view);
        match view {
            View::Compact { bubble: Some(kind), .. } | View::Bar { bubble: Some(kind), .. } | View::Step { bubble: Some(kind) } if beyond => Some(kind),
            View::Compact { main, .. } => Some(main),
            View::Step { .. } => Some(Kind::Ai),
            View::Bar { music, ai, .. } => {
                let edge = match self.camera.filter(|_| self.split()) {
                    // Split, the middle of the camera parts the two.
                    Some(c) => self.wings(view).0 + c.width / 2.0,
                    // Centred, should the body be wider than the two.
                    None => {
                        let (first, second) = self.parts(view);
                        let own = self.extras.width();
                        own + first + (self.size(view).0 - den - own - first - second).max(0.0) / 2.0
                    }
                };
                if music && (x < edge || !ai) { Some(Kind::Music) } else { ai.then_some(Kind::Ai) }
            }
            _ => None,
        }
    }

    /// Offers a pointer event to the open view.
    fn offer(&mut self, what: Pointer, x: f32, y: f32) -> Result<bool> {
        let View::Expanded(mut kind) = self.state.view() else { return Ok(false) };
        // Of the month and the to-do, what was pressed keeps the pointer.
        if self.opened.is_some_and(|o| o.month) {
            if what == Pointer::Down {
                self.grip = None;
            }
            kind = self.grip.or(self.part(x)).unwrap_or(kind);
            self.grip = (what != Pointer::Up).then_some(kind);
        }
        let from = self.inset(kind);
        let (x, y) = (x - from, y - self.below());
        // Where the view starts on the canvas.
        let start = from + self.start_x;
        let target = self.views.get(kind).and_then(|a| a.target(x, y)).filter(|_| what == Pointer::Down);
        if let Some(target) = target {
            self.look_away()?;
            let Some(view) = self.views.get(kind) else { return Ok(false) };
            if let Some(bead) = view.bead_for(&target) {
                bead.press_at(&self.ui, moved_by(target.area, start), target.round)?;
            }
            self.aim = Some(Aim { kind, target, at: (x, y) });
        }
        let mut what = what;
        let aim = self.aim;
        if let Some(aim) = aim.filter(|a| what == Pointer::Up || !a.target.own) {
            match what {
                // It counts once it is let go.
                Pointer::Down => return Ok(true),
                Pointer::Move => {
                    if let Some(bead) = self.views.get(aim.kind).and_then(|a| a.bead_for(&aim.target)) {
                        bead.follow(&self.ui, (start + x, y))?;
                    }
                    return Ok(true);
                }
                Pointer::Up => {
                    self.let_aim_go()?;
                    if !aim.target.own {
                        // Moved away it is taken back, and what took its place was not meant.
                        let there = self.views.get(kind).and_then(|a| a.target(aim.at.0, aim.at.1));
                        if kind != aim.kind || !aim.target.near(x, y) || there.map(|t| t.key) != Some(aim.target.key) {
                            return Ok(true);
                        }
                        what = Pointer::Down;
                    }
                }
            }
        }
        // Where it was pressed, though it may be let go a little beside it.
        let (x, y) = aim.filter(|a| what == Pointer::Down && !a.target.own).map_or((x, y), |a| a.at);
        let used = self.views.get(kind).map_or(Ok(false), |a| a.pointer(&self.ui, what, x, y))?;
        if what != Pointer::Up {
            let on = aim.filter(|a| a.kind == kind).map(|a| a.target);
            let bead = self.views.get(kind).and_then(|a| match on { Some(t) => a.bead_for(&t), None => a.bead() });
            if let Some(bead) = bead {
                bead.follow(&self.ui, (start + x, y))?;
            }
        }
        if what == Pointer::Down && kind == Kind::Todo && self.views.todo.as_ref().is_some_and(Todo::striking) {
            self.start(Timer::Cross, CROSSED);
        }
        if what == Pointer::Down && kind == Kind::Todo {
            self.plan()?;
        }
        if kind == Kind::Calendar && what != Pointer::Move {
            self.follow_day()?;
        }
        if kind == Kind::Clips {
            self.clip_wanted();
        }
        if kind == Kind::Shelf {
            self.shelf_wanted()?;
        }
        if kind == Kind::Launcher {
            self.launcher_wanted()?;
        }
        if kind == Kind::Plugin && what != Pointer::Move {
            self.plugin_wanted()?;
        }
        Ok(used)
    }

    /// The light goes from what the pointer was on.
    fn look_away(&mut self) -> Result<()> {
        let Some((kind, target)) = self.lit_up.take() else { return Ok(()) };
        match self.views.get(kind).and_then(|a| a.bead_for(&target)) {
            Some(bead) => bead.hover(&self.ui, None),
            None => Ok(()),
        }
    }

    /// Lights up what can be pressed at this place of the open card.
    fn look_at(&mut self, x: f32, y: f32) -> Result<()> {
        let View::Expanded(kind) = self.state.view() else { return self.look_away() };
        if self.pressed || self.dragging || !self.on_island(x, y) {
            return self.look_away();
        }
        let kind = self.part(x).unwrap_or(kind);
        let (from, below) = (self.inset(kind), self.below());
        let now = self.views.get(kind).and_then(|a| a.target(x - from, y - below)).map(|t| (kind, t));
        if now == self.lit_up {
            return Ok(());
        }
        // From one to the next on the same glass the light only moves.
        let glass = |views: &mut Views, on: &(Kind, Target)| views.get(on.0).and_then(|a| a.bead_for(&on.1)).map(std::ptr::from_ref);
        let same = match (&self.lit_up, &now) {
            (Some(was), Some(is)) => glass(&mut self.views, was) == glass(&mut self.views, is),
            _ => false,
        };
        if !same {
            self.look_away()?;
        }
        self.lit_up = now;
        if let Some((kind, target)) = now {
            let start = from + self.start_x;
            if let Some(bead) = self.views.get(kind).and_then(|a| a.bead_for(&target)) {
                bead.hover(&self.ui, Some((moved_by(target.area, start), target.round)))?;
            }
        }
        Ok(())
    }

    /// The same where the pointer is now, after what is below it changed.
    fn look_again(&mut self) -> Result<()> {
        let top = self.below() + if self.state.peeking() { self.windows.top() } else { 0.0 };
        let below = self.below();
        let at = self.cursor().map(|(x, y)| (x + self.area.0 - self.start_x, y - top + below)).filter(|_| self.hover);
        let Some((x, y)) = at else { return self.look_away() };
        if !self.pressed && self.state.view() == View::Expanded(Kind::Shelf) && self.on_island(x, y) {
            self.offer(Pointer::Move, x, y)?;
        }
        self.look_at(x, y)
    }

    /// What was held down springs back.
    fn let_aim_go(&mut self) -> Result<()> {
        let Some(aim) = self.aim.take() else { return Ok(()) };
        match self.views.get(aim.kind).and_then(|a| a.bead_for(&aim.target)) {
            Some(bead) => bead.let_go(&self.ui),
            None => Ok(()),
        }
    }

    fn down(&mut self, x: f32, y: f32) -> Result<()> {
        // In case the last press never ended.
        self.let_aim_go()?;
        // Nothing can be dragged still when the button goes down.
        self.dragging = false;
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
        if self.aim.is_some_and(|a| !a.target.own) {
            return Ok(());
        }
        self.pressed_on(asked)
    }

    /// Does what a press on the open view asked for.
    fn pressed_on(&mut self, asked: bool) -> Result<()> {
        self.focus_changed();
        if let Some((id, done)) = self.views.reminder.as_mut().and_then(Reminder::take) {
            return self.reminded(id, done);
        }
        let link = self.views.call.as_mut().and_then(Call::take);
        let link = link.or_else(|| self.views.update.as_mut().and_then(|v| v.take()));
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
        if self.dragging {
            return Ok(());
        }
        if let (Some(from), Some(at)) = (self.press, os::pointer()) {
            let by = |a: i32, b: i32| (a - b) as f32 / self.ui.scale;
            self.pull.drag((by(from.0, at.0), by(from.1, at.1)), Instant::now());
            return if self.pull.pulling() { self.give(24) } else { Ok(()) };
        }
        self.light(self.on_gear(x, y))?;
        self.look_at(x, y)?;
        // Settings light up the row under the pointer.
        if self.pressed || matches!(self.state.view(), View::Expanded(Kind::Menu | Kind::Shelf | Kind::Launcher)) {
            self.offer(Pointer::Move, x, y)?;
            if self.dragging {
                // The island makes way for where it is dropped.
                self.unpress()?;
                return self.left_island();
            }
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
        let on = self.on_pet(x, y);
        let was = std::mem::replace(&mut self.petted, on);
        if self.petted && !was {
            self.mind.pet(Instant::now());
            // It would be gone from sight if the island opened now.
            self.stop(Timer::Open);
            self.follow_pet()?;
        } else if was && !self.petted && self.hover && !matches!(self.state.view(), View::Expanded(_)) {
            self.start(Timer::Open, OPEN);
        }
        if !self.hover {
            self.hover = true;
            self.mind.stir(Instant::now());
            // A paused song may have been put away to save memory.
            #[cfg(target_os = "macos")]
            media::wake();
            os::watch_leave(&self.windows)?;
            self.stop(Timer::Close);
            // Over an app it may only be in passing.
            if !self.petted {
                self.start(Timer::Open, if self.state.peeking() { LINGER } else { OPEN });
            }
            self.refresh()?;
        }
        if !self.pull.busy() && self.stretchy() && !self.fixed() {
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

    /// The quick settings are a menu and not one of the cards, so they stay
    /// where they are and lead nowhere to the side.
    fn fixed(&self) -> bool {
        self.state.view() == View::Expanded(Kind::Menu)
    }

    /// Bends as far as it is pulled.
    fn give(&mut self, ms: u64) -> Result<()> {
        if !self.stretchy() {
            return Ok(());
        }
        if self.pull.sideways() && self.fixed() {
            return Ok(());
        }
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
        let speed = if self.fixed() { 0.0 } else { speed };
        self.main.relax(&self.ui, speed)?;
        self.bubble.relax(&self.ui, speed)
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
            view.hush();
        }
        let told = matches!(self.state.view(), View::Step { .. });
        if matches!(self.state.view(), View::Expanded(_)) {
            self.state.close();
            self.parked = os::pointer();
            // Over an app the bar does not stay without the pointer.
            self.start(Timer::Close, CALLED);
        } else if self.state.peeking() {
            self.state.peek(false);
        } else if told && self.state.away() {
            // Only the line was there, so it is all that goes.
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
        if let Some(shelf) = &mut self.views.shelf {
            shelf.unhover(&self.ui)?;
        }
        if let Some(launcher) = &mut self.views.launcher {
            launcher.unhover(&self.ui)?;
        }
        self.hover = false;
        self.petted = false;
        self.light(false)?;
        self.look_away()?;
        if self.press.is_none() {
            self.relax(0.0)?;
        }
        self.stop(Timer::Open);
        self.start(Timer::Close, CLOSE);
        self.refresh()
    }

    fn up(&mut self, x: f32, y: f32) -> Result<()> {
        if self.dragging {
            return Ok(());
        }
        let asked = self.views.ai.as_ref().is_some_and(Ai::has_asks);
        let waited = self.aim.is_some_and(|a| !a.target.own);
        self.offer(Pointer::Up, x, y)?;
        // Of whichever view, as another one may be on show by now.
        for kind in [Kind::Music, Kind::Ai, Kind::Focus, Kind::Todo, Kind::Calendar, Kind::Clips, Kind::Shelf, Kind::Launcher, Kind::Call, Kind::Plugin] {
            if let Some(bead) = self.views.get(kind).and_then(|a| a.bead()) {
                bead.let_go(&self.ui)?;
            }
        }
        let tapped = self.pressed && !self.spent;
        self.pressed = false;
        if waited {
            self.press = None;
            self.pressed_on(asked)?;
            return self.look_again();
        }
        if asked && !self.views.ai.as_ref().is_some_and(Ai::has_asks) {
            // That was the last question.
            self.press = None;
            return self.asked();
        }
        if let Some(on) = self.views.connect.as_mut().and_then(Connect::take) {
            return self.answer_connect(on);
        }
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
                View::Expanded(Kind::Connect) => return Ok(()),
                View::Expanded(kind) => Some(kind),
                _ => self.under(x),
            };
            if kind == Some(Kind::Notice) && self.views.notice.as_ref().is_some_and(Notice::sent) {
                return self.show_sent();
            }
            if let Some(a) = kind.and_then(|k| self.views.get(k)) {
                a.open();
                return self.end_alert();
            }
        }
        self.refresh()?;
        self.look_again()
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
        let under = self.cursor().and_then(|(x, _)| self.under(x));
        self.expand(self.shelf_first().or(under))?;
        self.refresh()
    }

    fn timer(&mut self, id: usize) -> Result<()> {
        if id == Timer::Trim as usize {
            self.stop(Timer::Trim);
            (self.trimming, self.trimmed) = (false, Instant::now());
            // All of it is dealt with now.
            self.ui.gpu.drew();
            // Settings are rarely open, so they keep nothing in memory.
            if self.state.view() != View::Expanded(Kind::Menu) {
                if let Some(menu) = self.views.menu.take() {
                    menu.remove(&self.main)?;
                }
            }
            if self.state.view() != View::Expanded(Kind::Pet) {
                if let Some(visit) = self.views.visit.take() {
                    visit.remove(&self.main)?;
                }
            }
            if let Some(m) = &mut self.views.music {
                m.trim()?;
            }
            // To open on it again, also after a restart.
            let last = self.views.plugins.as_ref().map(Plugins::last).filter(|last| *last != self.config.plugin_last).map(String::from);
            if let Some(last) = last.filter(|_| self.state.view() != View::Expanded(Kind::Plugin)) {
                self.config.plugin_last = last;
                self.save_config();
            }
            if self.drawn.2 + SPARE <= CANVAS.1 && self.windows.room > CANVAS.1 {
                self.make_room(CANVAS.1)?;
            }
            if let Some(view) = &mut self.views.status {
                view.rest()?;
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
        } else if id == Timer::Cover as usize {
            self.stop(Timer::Cover);
            let changed = self.cover.on_grace_expired();
            self.apply_cover_step((changed, CoverTimer::Keep), true)?;
        } else if id == Timer::Cross as usize {
            self.stop(Timer::Cross);
            if let Some(view) = &mut self.views.todo {
                if view.finish(&self.ui)? {
                    self.plan()?;
                    self.refresh()?;
                }
            }
        } else if id == Timer::Busy as usize {
            self.stop(Timer::Busy);
            if let Some(view) = &mut self.views.plugins {
                view.beat(&self.ui)?;
                self.plugins_changed()?;
                self.plugin_wanted()?;
            }
        } else if id == Timer::Clips as usize {
            sources::clips::look();
        } else if id == Timer::Open as usize {
            self.open_now()?;
        } else if id == Timer::Close as usize {
            // A slider being dragged keeps the island open.
            if !self.pressed && !self.hover && !self.typing() && !self.dialing() {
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
            // Something else comes to rest below the pointer.
            let rolls = match self.state.view() {
                View::Expanded(kind) => self.views.get(kind).is_some_and(|a| a.rolls()),
                _ => false,
            };
            if rolls {
                self.start(Timer::Quiet, Duration::from_millis(80));
            } else {
                self.look_again()?;
            }
        } else if id == Timer::Look as usize {
            // Drawing takes about 4 MB that stay until they are handed back.
            // Something that changes every second must not put it off forever, nor
            // have it done all the time.
            if !matches!(self.state.view(), View::Expanded(_)) && !self.trimming && self.ui.gpu.drew() {
                let often = self.trimmed.elapsed() < Duration::from_secs(12);
                self.start(Timer::Trim, Duration::from_secs(if often { 10 } else { 3 }));
                self.trimming = true;
            }
            self.look_at_switches()?;
            self.look()?;
        } else if id == Timer::Remind as usize {
            self.remind()?;
        } else if id == Timer::Clock as usize {
            self.clock();
            self.refresh()?;
        } else if id == Timer::Memory as usize {
            self.measure()?;
        } else if id == Timer::Pet as usize {
            self.follow_pet()?;
        } else if id == Timer::Visit as usize {
            if self.welcome() { self.visit(Why::Passing)? } else { self.start(Timer::Visit, LATER) }
        } else if id == Timer::Second as usize {
            self.second()?;
        } else if id == Timer::Talk as usize {
            self.stop(Timer::Talk);
            self.quieten()?;
        } else if id == Timer::Mode as usize {
            self.stop(Timer::Mode);
            if let Some(change) = self.held.take() {
                self.status(Status::Power(change))?;
            }
        } else if id == Timer::Asks as usize {
            self.asked()?;
        } else if id == Timer::Desks as usize {
            self.desks()?;
        } else if id == Timer::Step as usize {
            self.stop(Timer::Step);
            if let Some(view) = &mut self.views.ai {
                view.tell_on(&self.ui)?;
            }
            self.refresh()?;
        } else if id == Timer::Alert as usize {
            // While being read or waiting for an answer, look again shortly.
            if self.hover || self.typing() || self.dialing() || self.views.ai.as_ref().is_some_and(Ai::has_asks) {
                if self.hover {
                    self.errand.forget();
                }
                self.start(Timer::Alert, Duration::from_secs(1));
            } else {
                self.end_alert()?;
                self.follow_up()?;
            }
        } else if id == Timer::Tidy as usize || id == Timer::Minute as usize {
            if let Some(view) = &mut self.views.ai {
                view.expire(&self.ui)?;
            }
            self.sync_ai();
            if let Some(view) = &mut self.views.todo {
                view.roll(&self.ui)?;
            }
            if let Some(view) = &mut self.views.calendar {
                view.roll(&self.ui)?;
            }
            self.battery = power::read().map(power::Reading::level);
            self.refresh()?;
            if id == Timer::Minute as usize {
                // After sleep, or when the clock was set, the timer is wrong.
                if let Some(view) = &mut self.views.todo {
                    view.renew();
                }
                self.remind()?;
                self.look_for_updates()?;
                self.save_memory();
            }
        }
        Ok(())
    }

    /// Not while something is open, which is about to be used.
    fn save_memory(&self) {
        if !matches!(self.state.view(), View::Expanded(_)) {
            crate::thrift::rest();
        }
    }

    fn alert(&mut self, kind: Kind) -> Result<()> {
        // A permission request matters more and must stay up. Nothing else
        // may replace what the user has the pointer on.
        let asks = self.views.ai.as_ref().is_some_and(|a| a.asking() || a.has_asks());
        let used = (self.hover || self.typing()) && matches!(self.state.view(), View::Expanded(k) if k != kind);
        // Nor what files are about to be dropped on.
        let used = used || (self.hauling && kind != Kind::Shelf);
        if if kind == Kind::Ai { used && !asks } else { used || asks } {
            self.later.retain(|k| *k != kind);
            self.later.push(kind);
            self.status_held |= kind == Kind::Status;
            return self.refresh();
        }
        if kind == Kind::Status {
            self.status_held = false;
        }
        if self.gone() && !self.config.alerts && !asks {
            return self.end_alert();
        }
        // The question about AI tools comes back after what takes its place.
        if kind != Kind::Connect && self.state.view() == View::Expanded(Kind::Connect) && !self.state.wanted() {
            self.later.push(Kind::Connect);
        }
        self.mind.stir(Instant::now());
        // It comes before what a tool is doing, which is old news afterwards.
        if let Some(view) = &mut self.views.ai {
            view.hush();
        }
        self.state.alert(kind);
        self.start(Timer::Alert, match kind {
            Kind::Status if self.views.status.as_ref().is_some_and(StatusView::is_github) => ALERT,
            Kind::Status => self.views.status.as_ref().and_then(StatusView::stays).unwrap_or(BRIEF),
            Kind::Update => {
                self.mentioned();
                OFFER
            }
            Kind::Connect => CONNECT,
            Kind::Reminder => REMIND,
            Kind::Pet => visit::STAYS,
            _ => ALERT,
        });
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
                let top = self.below() + if self.state.peeking() { self.windows.top() } else { 0.0 };
                let at = self.cursor().map(|(x, y)| (x + self.area.0 - self.start_x, y - top));
                let kind = at.and_then(|(x, _)| self.part(x)).unwrap_or(kind);
                let from = self.inset(kind);
                let view = self.views.get(kind).filter(|a| at.is_none_or(|(x, y)| a.scrolls_at(x - from, y)));
                if view.map_or(Ok(false), |a| a.scroll(&self.ui, -delta * 0.4))? {
                    // The rest of this gesture must not close the island.
                    self.pull.take(delta, now);
                    // Over the logos it leads to another card, of another height.
                    if kind == Kind::Plugin && self.views.plugins.as_ref().is_some_and(|v| v.size(Form::Expanded).1 != self.drawn.2) {
                        self.refresh()?;
                    }
                    return self.look_away();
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

/// Something that is held down: in which view, and where that was pressed.
#[derive(Clone, Copy)]
struct Aim {
    kind: Kind,
    target: Target,
    at: (f32, f32),
}

/// An area of a view on the canvas, where that view starts at `by`.
fn moved_by((x, y, w, h): (f32, f32, f32, f32), by: f32) -> (f32, f32, f32, f32) {
    (x + by, y, w, h)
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

/// Matches `media::GRACE` so brief pauses or buffering during track transitions
/// do not flicker back to the theme's own outline/light colour.
const COVER_GRACE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CoverTimer {
    Keep,
    Start,
    Stop,
}

/// Tracks the dynamic cover accent across track changes and brief pauses.
#[derive(Default)]
struct CoverState {
    accent: Option<(f32, f32, f32)>,
    grace: bool,
}

impl CoverState {
    /// Updates state for a new media snapshot. Returns `(accent_changed, timer_action)`.
    fn on_track(&mut self, track: Option<&media::Track>) -> (bool, CoverTimer) {
        let Some(track) = track else {
            return (self.clear(), CoverTimer::Stop);
        };
        let Some(art) = track.art.as_ref() else {
            return (self.clear(), CoverTimer::Stop);
        };
        if track.playing {
            self.grace = false;
            let changed = self.accent != Some(art.accent);
            self.accent = Some(art.accent);
            return (changed, CoverTimer::Stop);
        }
        // Temporarily paused/stopped with artwork present: hold the current
        // colour briefly so track transitions do not flicker through theme.line.
        if self.accent.is_some() {
            if self.grace {
                (false, CoverTimer::Keep)
            } else {
                self.grace = true;
                (false, CoverTimer::Start)
            }
        } else {
            (false, CoverTimer::Stop)
        }
    }

    fn on_grace_expired(&mut self) -> bool {
        self.clear()
    }

    fn clear(&mut self) -> bool {
        self.grace = false;
        self.accent.take().is_some()
    }
}

/// Resolves the runtime outline/light colour without mutating the saved theme.
fn effective_line(enabled: bool, accent: Option<(f32, f32, f32)>, paper: bool, fallback: [u8; 3]) -> [u8; 3] {
    if !enabled {
        return fallback;
    }
    accent.and_then(|a| crate::theme::cover_line(a, paper)).unwrap_or(fallback)
}

/// Resolves the runtime background tint colour without mutating the saved theme.
/// Background tint only applies when both `cover_colours` and `cover_tint` are enabled.
fn effective_tint(
    cover_colours: bool,
    cover_tint: bool,
    strength: u32,
    accent: Option<(f32, f32, f32)>,
    paper: bool,
    fallback: [u8; 3],
) -> [u8; 3] {
    if !cover_colours || !cover_tint {
        return fallback;
    }
    accent.and_then(|a| crate::theme::cover_tint(a, fallback, strength, paper)).unwrap_or(fallback)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FavOutcome {
    Ignore,
    UserChanged { save: bool, reassert_seq: Option<u64> },
}

/// Tracks ordering between external `favourite` edits and user star clicks in
/// the media worker so neither stale acks nor newer user actions can get stuck
/// or be discarded.
#[derive(Default)]
struct FavouriteSync {
    next_set_seq: u64,
    pending_set_seq: Option<u64>,
    seen_user_rev: u64,
}

impl FavouriteSync {
    fn begin_external(&mut self) -> u64 {
        self.next_set_seq = self.next_set_seq.wrapping_add(1);
        self.pending_set_seq = Some(self.next_set_seq);
        self.next_set_seq
    }

    /// Reconciles a worker report `(reported, ack)` with `config_fav`.
    /// User revisions are tracked independently from external `set_seq` acks so
    /// a newer explicit user click is never discarded while an external
    /// `SetFavourite` is in flight.
    fn apply_worker(
        &mut self,
        config_fav: &mut Option<String>,
        reported: Option<String>,
        ack: media::FavouriteAck,
    ) -> FavOutcome {
        if ack.user_rev > self.seen_user_rev {
            self.seen_user_rev = ack.user_rev;
            let reassert_seq = if let Some(pending) = self.pending_set_seq {
                if ack.set_seq < pending {
                    Some(self.begin_external())
                } else {
                    self.pending_set_seq = None;
                    None
                }
            } else {
                None
            };
            let save = *config_fav != reported;
            if save || reassert_seq.is_some() {
                *config_fav = reported;
                return FavOutcome::UserChanged { save, reassert_seq };
            }
            return FavOutcome::Ignore;
        }
        if let Some(pending) = self.pending_set_seq {
            if ack.set_seq >= pending {
                self.pending_set_seq = None;
            }
        }
        FavOutcome::Ignore
    }
}

/// Whether incoming events for `tool` should be accepted and allowed to create
/// or update the AI view. Goes by the switches alone: the tool's settings file
/// may be half written just now, and a hook can also be in a project's own file.
fn tool_wanted(config: &Config, tool: usize) -> bool {
    match tool {
        0 => config.hooked,
        1 => config.logged,
        2 => config.agent,
        3 => config.plugged,
        4 => config.cursor,
        5 => config.grok,
        _ => false,
    }
}

/// Only renew AI-tool hooks on startup when the user previously authorized the
/// integration (its hook entry is already present in the tool's settings file).
/// Any other tool is asked about first. Externally flipping a flag in
/// `settings.txt` must never grant consent across restarts.
fn should_renew_tool(configured: bool, available: bool, already_authorized: bool) -> bool {
    configured && available && already_authorized
}

const GITHUB_QUEUE_CAP: usize = 20;

fn push_github_alert(
    queue: &mut VecDeque<github::PrAlert>,
    alert: github::PrAlert,
    categories: github::Categories,
) {
    if !alert.kind.category_enabled(categories) {
        return;
    }
    while queue.len() >= GITHUB_QUEUE_CAP {
        queue.pop_front();
    }
    queue.push_back(alert);
}

fn prune_github_queue(queue: &mut VecDeque<github::PrAlert>, categories: github::Categories) {
    queue.retain(|alert| alert.kind.category_enabled(categories));
}

fn take_next_github_alert(
    queue: &mut VecDeque<github::PrAlert>,
    categories: github::Categories,
    can_show: bool,
) -> Option<github::PrAlert> {
    prune_github_queue(queue, categories);
    if !can_show {
        return None;
    }
    queue.pop_front()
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
                let (left, right) = (camera / 2.0 + first, camera / 2.0 + second + pet::ROOM);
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
    fn the_lyrics_beside_the_player_fit_the_canvas() {
        let card = song(0.0);
        assert_eq!(card.from + card.width / 2.0, CANVAS.0 / 2.0);
        // With the gear beside it, and room for a spring that overshoots.
        assert!(card.from >= 0.0 && card.from + card.width + GAP + PILL + 8.0 <= CANVAS.0);
    }

    #[test]
    fn shrinking_never_drops_the_pointer() {
        let (bar, card, short) = ((90.0, 550.0, 37.0), (114.0, 526.0, 248.0), (114.0, 526.0, 84.0));
        // The bubble beside the bar stays covered once the card is open.
        assert_eq!(cover(bar, card), (90.0, 550.0, 248.0));
        assert_eq!(cover(card, short), card);
    }

    #[test]
    fn favourite_sync_reconciles_external_updates_and_user_clicks() {
        use media::FavouriteAck;
        let ack = |set_seq, user_rev| FavouriteAck { set_seq, user_rev };

        // External B -> stale A ignored -> ack B clears pending without rewriting.
        let mut sync = FavouriteSync::default();
        let mut config_fav = Some("B".to_owned());
        let seq1 = sync.begin_external();
        assert_eq!(seq1, 1);
        assert_eq!(sync.apply_worker(&mut config_fav, Some("A".into()), ack(0, 0)), FavOutcome::Ignore);
        assert_eq!(config_fav.as_deref(), Some("B"));
        assert_eq!(sync.apply_worker(&mut config_fav, Some("B".into()), ack(1, 0)), FavOutcome::Ignore);
        assert_eq!(sync.pending_set_seq, None);
        assert_eq!(config_fav.as_deref(), Some("B"));

        // External B -> user selects C -> worker reports C -> delayed ack for B arrives.
        let mut sync = FavouriteSync::default();
        let mut config_fav = Some("B".to_owned());
        let _ = sync.begin_external();
        assert_eq!(
            sync.apply_worker(&mut config_fav, Some("C".into()), ack(1, 1)),
            FavOutcome::UserChanged { save: true, reassert_seq: None },
        );
        assert_eq!(config_fav.as_deref(), Some("C"));
        assert_eq!(sync.pending_set_seq, None);
        assert_eq!(sync.apply_worker(&mut config_fav, Some("B".into()), ack(1, 0)), FavOutcome::Ignore);
        assert_eq!(config_fav.as_deref(), Some("C"));

        // Multiple rapid external edits: B (1) then D (2).
        let mut sync = FavouriteSync::default();
        let mut config_fav = Some("B".to_owned());
        assert_eq!(sync.begin_external(), 1);
        assert_eq!(config_fav.as_deref(), Some("B"));
        config_fav = Some("D".to_owned());
        assert_eq!(sync.begin_external(), 2);
        assert_eq!(sync.apply_worker(&mut config_fav, Some("B".into()), ack(1, 0)), FavOutcome::Ignore);
        assert_eq!(config_fav.as_deref(), Some("D"));
        assert_eq!(sync.apply_worker(&mut config_fav, Some("D".into()), ack(2, 0)), FavOutcome::Ignore);
        assert_eq!(sync.pending_set_seq, None);

        // Multiple rapid user selections: C (1) then E (2), plus delayed C (1).
        let mut sync = FavouriteSync::default();
        let mut config_fav = Some("A".to_owned());
        assert_eq!(
            sync.apply_worker(&mut config_fav, Some("C".into()), ack(0, 1)),
            FavOutcome::UserChanged { save: true, reassert_seq: None },
        );
        assert_eq!(
            sync.apply_worker(&mut config_fav, Some("E".into()), ack(0, 2)),
            FavOutcome::UserChanged { save: true, reassert_seq: None },
        );
        assert_eq!(sync.apply_worker(&mut config_fav, Some("C".into()), ack(0, 1)), FavOutcome::Ignore);
        assert_eq!(config_fav.as_deref(), Some("E"));

        // Reverse queue ordering: user click C (user_rev=1) ran before SetFavourite(B, 1).
        // C must win immediately and be re-asserted with seq=2 so the stale B report is ignored.
        let mut sync = FavouriteSync::default();
        let mut config_fav = Some("B".to_owned());
        assert_eq!(sync.begin_external(), 1);
        assert_eq!(
            sync.apply_worker(&mut config_fav, Some("C".into()), ack(0, 1)),
            FavOutcome::UserChanged { save: true, reassert_seq: Some(2) },
        );
        assert_eq!(config_fav.as_deref(), Some("C"));
        assert_eq!(sync.seen_user_rev, 1);
        assert_eq!(sync.pending_set_seq, Some(2));
        // Stale SetFavourite(B, 1) arrives carrying user_rev=1 -> ignored!
        assert_eq!(sync.apply_worker(&mut config_fav, Some("B".into()), ack(1, 1)), FavOutcome::Ignore);
        assert_eq!(config_fav.as_deref(), Some("C"));
        assert_eq!(sync.pending_set_seq, Some(2));
        // Re-asserted SetFavourite(C, 2) ack arrives -> clears pending cleanly.
        assert_eq!(sync.apply_worker(&mut config_fav, Some("C".into()), ack(2, 1)), FavOutcome::Ignore);
        assert_eq!(sync.pending_set_seq, None);
        assert_eq!(config_fav.as_deref(), Some("C"));

        // Rapid user clicks C then E while SetFavourite(B, 1) is still in flight.
        let mut sync = FavouriteSync::default();
        let mut config_fav = Some("B".to_owned());
        assert_eq!(sync.begin_external(), 1);
        assert_eq!(
            sync.apply_worker(&mut config_fav, Some("C".into()), ack(0, 1)),
            FavOutcome::UserChanged { save: true, reassert_seq: Some(2) },
        );
        assert_eq!(
            sync.apply_worker(&mut config_fav, Some("E".into()), ack(0, 2)),
            FavOutcome::UserChanged { save: true, reassert_seq: Some(3) },
        );
        assert_eq!(sync.apply_worker(&mut config_fav, Some("B".into()), ack(1, 1)), FavOutcome::Ignore);
        assert_eq!(sync.apply_worker(&mut config_fav, Some("C".into()), ack(2, 2)), FavOutcome::Ignore);
        assert_eq!(sync.apply_worker(&mut config_fav, Some("E".into()), ack(3, 2)), FavOutcome::Ignore);
        assert_eq!(sync.pending_set_seq, None);
        assert_eq!(config_fav.as_deref(), Some("E"));
    }

    #[test]
    fn external_disable_stops_tool_zero_events_and_reconnect() {
        let enabled = Config { hooked: true, logged: true, agent: true, plugged: true, cursor: true, grok: true, ..Config::default() };
        assert!((0..ai::TOOLS.len()).all(|tool| tool_wanted(&enabled, tool)));
        assert!(!tool_wanted(&Config { plugged: false, ..enabled.clone() }, 3) && !tool_wanted(&enabled, ai::TOOLS.len()));
        assert!(!tool_wanted(&Config { cursor: false, ..enabled.clone() }, 4));
        assert!(!tool_wanted(&Config { grok: false, ..enabled.clone() }, 5));

        // Disabling tool 0 in settings.txt blocks incoming events immediately,
        // even if hook removal failed.
        let disabled = Config { hooked: false, logged: true, agent: true, ..Config::default() };
        assert!(!tool_wanted(&disabled, 0));
        assert!(!should_renew_tool(disabled.hooked, true, true));

        // Once the hook is removed, even flipping hooked back to true in
        // settings.txt cannot reconnect tool 0 on startup.
        assert!(!should_renew_tool(enabled.hooked, true, false));
    }

    #[test]
    fn startup_consent_gate_requires_prior_authorization() {
        // Externally enabled setting without an existing hook must NOT renew on restart.
        assert!(!should_renew_tool(true, true, false));
        // Previously authorized integration survives restart when available and enabled.
        assert!(should_renew_tool(true, true, true));
        // Disabled or unavailable tools are never renewed.
        assert!(!should_renew_tool(false, true, true));
        assert!(!should_renew_tool(true, false, true));
    }

    #[test]
    fn github_queue_preserves_deferred_prunes_categories_and_caps() {
        let make = |id: &str, kind: github::AlertKind| github::PrAlert {
            dedupe_key: id.into(),
            pr_id: id.into(),
            repo: "org/repo".into(),
            number: 1,
            title: id.into(),
            url: "https://github.com/org/repo/pull/1".into(),
            kind,
        };
        let check_kind = github::AlertKind::CheckPassed {
            name: "ci".into(),
            outcome: github::CheckOutcome::Success,
        };
        let all = github::Categories::default();

        // Deferred while another card is active -> neither alert is popped or overwritten.
        let mut q = VecDeque::new();
        push_github_alert(&mut q, make("a1", check_kind.clone()), all);
        push_github_alert(&mut q, make("a2", github::AlertKind::Merged), all);
        assert!(take_next_github_alert(&mut q, all, false).is_none());
        assert_eq!(q.len(), 2);
        assert_eq!(q[0].pr_id, "a1");
        assert_eq!(q[1].pr_id, "a2");

        // Disabling checks prunes queued check alerts immediately.
        let no_checks = github::Categories { checks: false, ..all };
        prune_github_queue(&mut q, no_checks);
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].pr_id, "a2");

        // Revalidating on take drops newly disabled categories even if prune wasn't called yet.
        let no_merges = github::Categories { merged: false, ..no_checks };
        assert!(take_next_github_alert(&mut q, no_merges, true).is_none());
        assert!(q.is_empty());

        // Queue cap of 20 drops the oldest alerts.
        for i in 0..25 {
            push_github_alert(&mut q, make(&format!("m{i}"), github::AlertKind::Merged), all);
        }
        assert_eq!(q.len(), GITHUB_QUEUE_CAP);
        assert_eq!(q.front().unwrap().pr_id, "m5");
        assert_eq!(q.back().unwrap().pr_id, "m24");
    }

    #[test]
    fn cover_colours_follow_playing_artwork_and_restore_theme_line() {
        let theme_line = [25, 120, 220];
        let art = |accent| Some(Arc::new(media::Art { pixels: vec![0; 4], side: 1, accent }));
        let red_accent = (0.95, 0.20, 0.25);
        let blue_accent = (0.20, 0.60, 0.95);
        let mut cover = CoverState::default();

        // Initially no track -> falls back to theme line.
        assert_eq!(cover.on_track(None), (false, CoverTimer::Stop));
        assert_eq!(effective_line(true, cover.accent, false, theme_line), theme_line);

        // Track playing with artwork -> uses cover colour when enabled, theme line when disabled.
        let song_red = media::Track::sample(true, art(red_accent));
        assert_eq!(cover.on_track(Some(&song_red)), (true, CoverTimer::Stop));
        assert_eq!(effective_line(true, cover.accent, false, theme_line), [242, 51, 64]);
        assert_eq!(effective_line(false, cover.accent, false, theme_line), theme_line);

        // Ordinary refresh with identical artwork does not trigger an update.
        assert_eq!(cover.on_track(Some(&song_red)), (false, CoverTimer::Stop));

        // Brief pause during track transition holds the previous colour and starts grace timer.
        let paused_red = media::Track::sample(false, art(red_accent));
        assert_eq!(cover.on_track(Some(&paused_red)), (false, CoverTimer::Start));
        assert_eq!(effective_line(true, cover.accent, false, theme_line), [242, 51, 64]);

        // Repeated paused updates keep the existing grace timer without resetting it.
        assert_eq!(cover.on_track(Some(&paused_red)), (false, CoverTimer::Keep));

        // Next track arrives before grace expires -> stops timer and transitions directly to new colour.
        let song_blue = media::Track::sample(true, art(blue_accent));
        assert_eq!(cover.on_track(Some(&song_blue)), (true, CoverTimer::Stop));
        assert_eq!(effective_line(true, cover.accent, false, theme_line), [51, 153, 242]);

        // Persistent pause expires grace timer -> restores theme line.
        let paused_blue = media::Track::sample(false, art(blue_accent));
        assert_eq!(cover.on_track(Some(&paused_blue)), (false, CoverTimer::Start));
        assert!(cover.on_grace_expired());
        assert_eq!(effective_line(true, cover.accent, false, theme_line), theme_line);

        // Already paused on startup with artwork stays on theme line.
        assert_eq!(cover.on_track(Some(&paused_red)), (false, CoverTimer::Stop));
        assert_eq!(effective_line(true, cover.accent, false, theme_line), theme_line);

        // Resume restores cover colour.
        assert_eq!(cover.on_track(Some(&song_red)), (true, CoverTimer::Stop));
        assert_eq!(effective_line(true, cover.accent, false, theme_line), [242, 51, 64]);

        // Track with missing artwork clears immediately (no grace hold).
        let no_art = media::Track::sample(true, None);
        assert_eq!(cover.on_track(Some(&no_art)), (true, CoverTimer::Stop));
        assert_eq!(effective_line(true, cover.accent, false, theme_line), theme_line);

        // Even while paused in grace, switching to a track without artwork clears immediately.
        assert_eq!(cover.on_track(Some(&song_red)), (true, CoverTimer::Stop));
        assert_eq!(cover.on_track(Some(&paused_red)), (false, CoverTimer::Start));
        let paused_no_art = media::Track::sample(false, None);
        assert_eq!(cover.on_track(Some(&paused_no_art)), (true, CoverTimer::Stop));
        assert_eq!(effective_line(true, cover.accent, false, theme_line), theme_line);

        // Player disappearing / stopped (None) clears immediately.
        assert_eq!(cover.on_track(Some(&song_red)), (true, CoverTimer::Stop));
        assert_eq!(cover.on_track(None), (true, CoverTimer::Stop));
        assert_eq!(effective_line(true, cover.accent, false, theme_line), theme_line);

        // Greyscale cover fallback restores theme line.
        let grey = media::Track::sample(true, art((1.0, 1.0, 1.0)));
        assert_eq!(cover.on_track(Some(&grey)), (true, CoverTimer::Stop));
        assert_eq!(effective_line(true, cover.accent, false, theme_line), theme_line);
    }

    #[test]
    fn cover_tint_respects_flags_pause_grace_and_fallbacks() {
        let theme_line = [25, 120, 220];
        let theme_tint = [0, 0, 0];
        let art = |accent| Some(Arc::new(media::Art { pixels: vec![0; 4], side: 1, accent }));
        let red_accent = (0.95, 0.20, 0.25);
        let blue_accent = (0.20, 0.60, 0.95);
        let mut cover = CoverState::default();

        // Playing red song: background tint follows cover only when both flags are enabled.
        let song_red = media::Track::sample(true, art(red_accent));
        assert_eq!(cover.on_track(Some(&song_red)), (true, CoverTimer::Stop));
        let red_tint_20 = crate::theme::cover_tint(red_accent, theme_tint, 20, false).unwrap();
        let red_tint_50 = crate::theme::cover_tint(red_accent, theme_tint, 50, false).unwrap();
        let red_tint_100 = crate::theme::cover_tint(red_accent, theme_tint, 100, false).unwrap();
        assert_ne!(red_tint_20, theme_tint);
        // Background tint off: border still updates, background stays at theme base.
        assert_eq!(effective_line(true, cover.accent, false, theme_line), [242, 51, 64]);
        assert_eq!(effective_tint(true, false, 100, cover.accent, false, theme_tint), theme_tint);
        // Master dynamic colours off: neither border nor background tint applies.
        assert_eq!(effective_line(false, cover.accent, false, theme_line), theme_line);
        assert_eq!(effective_tint(false, true, 100, cover.accent, false, theme_tint), theme_tint);
        // Intensity 0%, 20%, 50%, 100% update background without changing dynamic outline colour.
        assert_eq!(effective_tint(true, true, 0, cover.accent, false, theme_tint), theme_tint);
        assert_eq!(effective_tint(true, true, 20, cover.accent, false, theme_tint), red_tint_20);
        assert_eq!(effective_tint(true, true, 50, cover.accent, false, theme_tint), red_tint_50);
        assert_eq!(effective_tint(true, true, 100, cover.accent, false, theme_tint), red_tint_100);
        assert_eq!(red_tint_100, [242, 51, 64]);
        assert_eq!(effective_line(true, cover.accent, false, theme_line), [242, 51, 64]);

        // Brief pause holds previous tint; next track transitions directly to new tint.
        let paused_red = media::Track::sample(false, art(red_accent));
        assert_eq!(cover.on_track(Some(&paused_red)), (false, CoverTimer::Start));
        assert_eq!(effective_tint(true, true, 20, cover.accent, false, theme_tint), red_tint_20);
        let song_blue = media::Track::sample(true, art(blue_accent));
        assert_eq!(cover.on_track(Some(&song_blue)), (true, CoverTimer::Stop));
        let blue_tint = crate::theme::cover_tint(blue_accent, theme_tint, 20, false).unwrap();
        assert_eq!(effective_tint(true, true, 20, cover.accent, false, theme_tint), blue_tint);

        // Grace expiry restores theme background.
        let paused_blue = media::Track::sample(false, art(blue_accent));
        assert_eq!(cover.on_track(Some(&paused_blue)), (false, CoverTimer::Start));
        assert!(cover.on_grace_expired());
        assert_eq!(effective_tint(true, true, 20, cover.accent, false, theme_tint), theme_tint);

        // Missing artwork, stopped player (None), and greyscale/invalid covers restore theme background.
        assert_eq!(cover.on_track(Some(&song_red)), (true, CoverTimer::Stop));
        assert_eq!(cover.on_track(Some(&media::Track::sample(true, None))), (true, CoverTimer::Stop));
        assert_eq!(effective_tint(true, true, 20, cover.accent, false, theme_tint), theme_tint);

        assert_eq!(cover.on_track(Some(&song_red)), (true, CoverTimer::Stop));
        assert_eq!(cover.on_track(None), (true, CoverTimer::Stop));
        assert_eq!(effective_tint(true, true, 20, cover.accent, false, theme_tint), theme_tint);

        assert_eq!(cover.on_track(Some(&media::Track::sample(true, art((0.5, 0.5, 0.5))))), (true, CoverTimer::Stop));
        assert_eq!(effective_tint(true, true, 20, cover.accent, false, theme_tint), theme_tint);
    }
}
