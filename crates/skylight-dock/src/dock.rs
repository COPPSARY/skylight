//! The dock: what is in it, where it is, and what the pointer does to it.

mod home;
mod together;
mod quick;
mod size;
pub use size::ESCAPE;

use crate::behind::{Behind, Shot};
use crate::capsule::{self, Capsule, Part};
use crate::config::{Config, Pin};
use crate::desk::{self, alike, same_program, Desk, Owner};
use crate::event::{Event, Pane};
use crate::glass::{Glass, Look};
use crate::look::Skin;
use crate::helper::Helper;
use crate::keys::{self, Shortcut};
use crate::fold::{self, Want};
use crate::hide::{Edge, Hide, Place};
use crate::layout::{self, text, Layout, Room, EDGE};
use crate::motion::{Layer, Rgb, Ui, CALM};
use crate::panel::{self, power, row, Act, Hit, Kind, Only, Panel, Search};
use crate::render::text::{style, Align, Style};
use crate::slot::{self, badge, App, Job, Key, Slot};
use crate::voices::{self, Voice};
use crate::stage::{self, Windows};
use crate::status::{self, Net, Status};
use crate::stretch::{self, Form};
use crate::wave::Wave;
use crate::{bar, fly, group, link, others, thrift, tongue};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use windows::core::{w, Result, BOOL};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionPropertySet, Compositor, ContainerVisual};

/// Air between the glass and what opens above it, in DIPs.
const ABOVE: f32 = 12.0;
/// How far up something is pulled before it comes out, in DIPs.
const OUT: f32 = 96.0;
const NAME: Style = style(12.5, 560.0, Align::Center);
/// Where Windows keeps what was deleted.
const BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
/// Badges are read at most this often.
const PAUSE: Duration = Duration::from_secs(8);
/// How long a dock that hides stays when a shortcut or an app calls it, in
/// milliseconds.
const CALLS: u32 = 2500;

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(usize)]
pub enum Timer {
    /// Something changed about the windows.
    Look = 1,
    Clock,
    /// Lets the helper go.
    Rest,
    /// The pointer stayed on something.
    Hover,
    Bounce,
    /// Takes off what has left.
    Leaving,
    Badges,
    /// The glass of the panel took too long.
    Panel,
    /// Whether the pointer is still near the pictures of windows.
    Away,
    /// Starts without what the taskbar says.
    Begin,
    /// Holds something over an icon.
    Hold,
    /// Whether the language is what it was switched to.
    Tongue,
    /// Asks again what quick settings show.
    Quick,
    /// The control center is the capsule again.
    Folded,
    /// What is left of the focus timer.
    Ring,
    /// The pointer stayed at the slim dock.
    Swell,
    /// Nobody needs it any more, so it gets slim or hides again.
    Rested,
    /// It has its new size.
    Still,
    /// Whether it is in the way, or called.
    Watch,
    /// It is off the screen.
    Slid,
    /// The finger stayed on a piece of the control center.
    Long,
    /// The computer may sleep again.
    Awake,
    /// Another monitor hears how bright it is to be.
    Shine,
    /// Memory that drawing took goes back, once a panel is open or gone.
    Light,
    /// Something scrolls, or just stopped.
    Scrolled,
    /// Whether the keyboard is another one after a shortcut.
    Listen,
}

/// When the keyboard is looked at after a shortcut, each after the one before.
const LISTENS: [u32; 5] = [50, 60, 90, 200, 400];

impl Timer {
    pub fn from(id: usize) -> Option<Self> {
        use Timer::*;
        [Look, Clock, Rest, Hover, Bounce, Leaving, Badges, Panel, Away, Begin, Hold, Tongue, Quick, Folded, Ring, Swell, Rested, Still, Watch, Slid, Long, Awake, Shine, Light, Scrolled, Listen].into_iter().find(|t| *t as usize == id)
    }
}

/// A button on the taskbar of Windows.
#[derive(Clone, Debug, Default)]
struct Button {
    id: String,
    name: String,
    exe: String,
    link: String,
    help: String,
    /// Windows says that it is pinned.
    sure: bool,
}

struct Press {
    key: Key,
    /// On the screen, as the strip grows with the icons.
    from: (f32, f32),
    moved: bool,
    /// It was kept in the dock then.
    pinned: bool,
    out: bool,
    /// What it is held over, and whether that was for long enough to join them.
    onto: Option<Key>,
    joins: bool,
}

/// The focus timer of Skylight.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Focus {
    /// The Unix second when it ends, if it runs, and otherwise the seconds left.
    until: Option<i64>,
    left: i64,
    length: i64,
    resting: bool,
}

impl Focus {
    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            until: v["until"].as_i64(), left: v["left"].as_i64().unwrap_or(0), length: v["length"].as_i64()?.max(1),
            resting: v["resting"].as_bool().unwrap_or(false),
        })
    }

    /// One that nobody started is not worth a word.
    fn started(&self) -> bool {
        self.until.is_some() || self.left < self.length
    }

    fn seconds(&self, now: i64) -> i64 {
        self.until.map_or(self.left, |u| u - now).clamp(0, self.length)
    }
}

/// Since 1970.
fn seconds() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64)
}

pub struct Dock {
    ui: Ui,
    windows: Windows,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    /// The pointer: `X`, `On`, `Most` and `Reach`.
    p: CompositionPropertySet,
    /// How large everything is, for `layout::text`, and `I`, how large icons are drawn.
    z: CompositionPropertySet,
    /// The ends at rest: `L` and `R`.
    rest: CompositionPropertySet,
    glass: Glass,
    capsule: Capsule,
    feet: ContainerVisual,
    icons: ContainerVisual,
    holder: ContainerVisual,
    /// Shows at an end of the glass that it can be pulled.
    handle: Layer,
    label: Option<Layer>,
    said: String,

    config: Config,
    layout: Layout,
    slots: Vec<Slot>,
    leaving: Vec<Slot>,
    apps: Vec<App>,
    desk: Desk,
    buttons: Vec<Button>,
    names: HashMap<String, String>,
    asked: HashSet<String>,
    numbers: HashMap<isize, String>,
    helper: Helper,
    status: Status,
    full: bool,
    front: Option<HWND>,
    /// Each app that starts, and how often it jumped so far.
    starting: HashMap<Key, u32>,
    /// The apps that can be heard, and what AI tools do in which programs.
    voices: Vec<Voice>,
    jobs: Vec<(Job, Vec<u32>)>,
    badges_read: Option<Instant>,
    waiting: HashSet<usize>,

    behind: (Behind, Behind),
    shot: Option<Shot>,
    look: Look,
    /// What the island is made of, once Skylight told.
    skin: Option<Skin>,
    focus: Option<Focus>,

    inside: Option<Instant>,
    over: Option<usize>,
    part: Option<Part>,
    /// What is typed in now.
    tongue: tongue::Keyboard,
    /// What the window in front was typed in when it was last looked at.
    typed_in: tongue::Keyboard,
    /// How often it is still looked at after a shortcut.
    listens: usize,
    press: Option<Press>,
    panel: Option<Panel>,
    quick: quick::Quick,
    /// Searches are counted, as answers may come late. Then what was asked last.
    asking: (u64, bool, String),
    away: u32,
    /// Files are held over it.
    haul: bool,
    /// They are folders, and held between the icons.
    keeps: bool,
    folders: bool,
    undo: Option<(usize, Pin)>,

    size: size::Size,
    /// The apps that there is no place for.
    gone: Vec<Key>,
    ready: bool,
    covered: bool,
    aside: bool,
    screen: (i32, i32),
    /// Lower end of everything, in pixels.
    base: i32,
    /// What Start showed last.
    shelf: panel::Shelf,
}

impl Dock {
    pub fn new(windows: Windows, c: Compositor, target: DesktopWindowTarget) -> Result<Self> {
        let scale = stage::scale();
        let ui = Ui::new(c, scale, animations())?;
        let config = Config::load();
        let root = ui.c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        target.SetRoot(&root)?;
        let p = ui.set(&[("X", 0.0), ("On", 0.0), ("Most", 1.0), ("Reach", 100.0)])?;
        let rest = ui.set(&[("L", 0.0), ("R", 0.0)])?;
        let z = ui.set(&[
            ("S", 0.0), ("G", 0.0), ("N", 0.0), ("F", 0.0), ("T", 1000.0), ("Shift", 0.0), ("Most", 1.0), ("Wide", 1000.0), ("I", 1.0),
        ])?;
        ui.follow(&rest, "L", &text::left(scale), &[("z", &z)])?;
        ui.follow(&p, "Reach", &text::reach(), &[("z", &z)])?;
        let glass = Glass::new(&ui, 16.0, 100.0)?;
        ui.follow(&rest, "R", &text::right(), &[("z", &z), ("r", &rest)])?;
        glass.keep()?;
        ui.follow(&glass.at, "Y", &text::top(scale), &[("z", &z)])?;
        ui.follow(&glass.at, "H", &text::high(scale), &[("z", &z)])?;
        let sets = [("p", &p), ("r", &rest)];
        ui.follow(&glass.at, "X", &Wave::place_text("r.L"), &sets)?;
        ui.follow(&glass.at, "W", &format!("{} - {}", Wave::place_text("r.R"), Wave::place_text("r.L")), &sets)?;
        let capsule = Capsule::new(&ui, &z)?;
        let layer = || -> Result<ContainerVisual> {
            let v = ui.c.CreateContainerVisual()?;
            v.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            Ok(v)
        };
        let (feet, icons, holder) = (layer()?, layer()?, ui.c.CreateContainerVisual()?);
        let handle = ui.layer((1.0, 1.0), |_| Ok(()))?;
        glass.front.Children()?.InsertAtTop(&handle.visual)?;
        for v in [&glass.root, &capsule.glass.root, &feet, &icons, &holder] {
            root.Children()?.InsertAtTop(v)?;
        }
        let behind = (Behind::start(Pane::Dock), Behind::start(Pane::Panel));
        let look = Look { frost: config.frost / 100.0, words: false, solid: !see_through(), dark: None, skin: None };
        let mut me = Self {
            ui, windows, _target: target, root, p, z, rest, glass, capsule, feet, icons, holder, handle, label: None, said: String::new(),
            layout: Layout::new(&[], config.size, Room { scale, most: 1.0, wide: 1000.0, taken: 0.0, air: 0.0, shift: 0.0 }), config, slots: vec![], leaving: vec![], apps: vec![],
            desk: Desk::default(), buttons: vec![], names: HashMap::new(), asked: HashSet::new(), numbers: HashMap::new(),
            helper: Helper::default(), status: status::read(), full: false, front: None, starting: HashMap::new(),
            badges_read: None, voices: vec![], jobs: vec![], waiting: HashSet::new(), behind, shot: None, look, skin: None, focus: None, inside: None, over: None, part: None, tongue: tongue::now(), typed_in: tongue::now(), listens: 0, press: None,
            panel: None, quick: Default::default(), shelf: Default::default(), asking: Default::default(), away: 0, haul: false, keeps: false, folders: false, undo: None, size: Default::default(), gone: vec![], ready: false, covered: false, aside: false,
            screen: stage::screen(), base: 0,
        };
        me.ask(json!({ "do": "bar" }));
        me.start(Timer::Begin, 2500);
        Ok(me)
    }

    /// Comes up, once it is known what was on the taskbar.
    fn begin(&mut self) -> Result<()> {
        if std::mem::replace(&mut self.ready, true) {
            return Ok(());
        }
        self.stop(Timer::Begin);
        self.windows.join();
        self.desk.look();
        self.merge();
        if self.config.pins.is_none() {
            self.seed();
        }
        self.note_front();
        self.settle()?;
        self.present();
        self.follow_hiding();
        if self.config.moments.needs("awake") {
            // From before the dock was started again.
            self.stay_on(Some(None));
        }
        self.tick()?;
        self.start(Timer::Badges, 60_000);
        voices::watch(self.config.voices);
        others::set(self.config.screens);
        // Reading all apps for the first time takes a while.
        self.ask(json!({ "do": "start" }));
        self.let_go();
        Ok(())
    }

    fn start(&self, timer: Timer, after: u32) {
        unsafe { SetTimer(Some(self.windows.input), timer as usize, after, None) };
    }

    fn stop(&self, timer: Timer) {
        let _ = unsafe { KillTimer(Some(self.windows.input), timer as usize) };
    }

    /// Starts it unless it already runs, so that a stream of news cannot hold it off.
    fn soon(&mut self, timer: Timer, after: u32) {
        if self.waiting.insert(timer as usize) {
            self.start(timer, after);
        }
    }

    /// Finds its place on the screen and keeps that free.
    fn settle(&mut self) -> Result<()> {
        self.screen = stage::screen();
        let bar = bar::standing().map(|b| {
            let mut r = RECT::default();
            let _ = unsafe { GetWindowRect(b, &mut r) };
            stage::local(r)
        });
        // Beside the taskbar it stands on it, otherwise on the edge of the screen.
        let on_bar = bar.filter(|r| !self.config.replace && r.top > self.screen.1 / 2);
        self.base = on_bar.map_or(self.screen.1, |r| r.top);
        #[cfg(debug_assertions)]
        if let Some(up) = std::env::var("DOCK_UP").ok().and_then(|v| v.parse::<i32>().ok()).filter(|_| stage::trying()) {
            // Clear of the dock in use, which would show through.
            self.base -= up;
        }
        if self.config.replace && !self.aside {
            bar::hide(self.config.screens);
        }
        self.work();
        self.wear(Form::of(self.wanted()))?;
        self.relayout(false)?;
        self.hold_room(true);
        self.see()
    }

    fn px(&self, v: f32) -> f32 {
        v * self.ui.scale
    }

    fn strip_top(&self) -> i32 {
        self.base - self.layout.strip as i32
    }

    fn ink(&self) -> Rgb {
        if self.glass.dark { (1.0, 1.0, 1.0) } else { (0.0, 0.0, 0.0) }
    }

    // ---- What is in it ----

    fn keys(&self) -> Vec<Key> {
        self.keys_in(self.config.apps)
    }

    /// The same if there were that many places for apps.
    fn keys_in(&self, room: usize) -> Vec<Key> {
        let gone = self.gone_in(room);
        let mut all = vec![Key::Start];
        let app = |on| self.apps.iter().filter(move |a| a.pinned == on && a.group.is_none()).map(App::key).filter(|k| !gone.contains(k));
        all.extend(app(true));
        if app(false).next().is_some() {
            all.push(Key::Line(0));
            all.extend(app(false));
        }
        if !gone.is_empty() {
            all.push(Key::More);
        }
        if self.config.bin {
            all.extend([Key::Line(1), Key::Bin]);
        }
        all
    }

    fn gone_in(&self, room: usize) -> Vec<Key> {
        let held = self.press.as_ref().map(|p| &p.key);
        // What is in a group has no place of its own.
        let own: Vec<&App> = self.apps.iter().filter(|a| a.group.is_none()).collect();
        let starts = |a: &App| self.starting.keys().any(|k| *k == a.key() || self.inner(&a.key()).any(|i| i.key() == *k));
        let all: Vec<Want> = own.iter().map(|a| Want {
            used: a.windows.iter().filter_map(|w| self.desk.all.iter().position(|o| o.at == *w)).min(),
            stays: a.needs || held == Some(&a.key()) || starts(a) || self.front.is_some_and(|f| a.windows.contains(&f)),
        }).collect();
        own.iter().zip(fold::away(&all, room)).filter(|a| a.1).map(|a| a.0.key()).collect()
    }

    /// What Windows calls the app of a window, and its program.
    fn who(&self, owner: &Owner) -> (String, String) {
        // One without an id of its own is known by its program.
        if owner.id == owner.exe {
            if let Some(b) = self.buttons.iter().find(|b| !b.exe.is_empty() && same_program(&b.exe, &owner.exe)) {
                return (b.id.clone(), b.exe.clone());
            }
        }
        (owner.id.clone(), owner.exe.clone())
    }

    fn pins(&self) -> &[Pin] {
        self.config.pins.as_deref().unwrap_or_default()
    }

    /// Brings together what is kept in the dock and what is open.
    fn merge(&mut self) {
        let old = std::mem::take(&mut self.apps);
        let app = |p: &Pin, group| App {
            id: p.id.clone(), name: plain(&p.name).into(), exe: p.exe.clone(), run: p.run.clone(), icon: p.icon.clone(), pinned: true, group, ..Default::default()
        };
        let mut apps: Vec<App> = vec![];
        for p in self.pins() {
            apps.push(app(p, None));
            let key = apps.last().map(App::key);
            apps.extend(p.holds.iter().map(|h| app(h, key.clone())));
        }
        // The others stay in their order.
        for o in &old {
            if !apps.iter().any(|a| alike(&a.id, &o.id)) {
                apps.push(App { windows: vec![], pinned: false, group: None, ..o.clone() });
            }
        }
        for w in &self.desk.all {
            let (id, exe) = self.who(&w.owner);
            let own = w.owner.id != w.owner.exe;
            let found = apps.iter().position(|a| alike(&a.id, &id))
                .or_else(|| apps.iter().position(|a| !own && !a.exe.is_empty() && same_program(&a.exe, &exe)));
            let i = found.unwrap_or_else(|| {
                apps.push(App { id, ..Default::default() });
                apps.len() - 1
            });
            let app = &mut apps[i];
            app.windows.push(w.at);
            for (to, from) in [(&mut app.exe, &exe), (&mut app.run, &w.owner.run), (&mut app.icon, &w.owner.icon), (&mut app.name, &w.owner.name)] {
                if to.is_empty() {
                    to.clone_from(from);
                }
            }
            if app.name.is_empty() {
                app.name = self.names.get(&app.id.to_lowercase()).cloned().unwrap_or_else(|| {
                    let file = app.exe.rsplit('\\').next().unwrap_or_default();
                    file.rsplit_once('.').map_or(file, |f| f.0).to_string()
                });
            }
        }
        apps.retain(|a| a.pinned || !a.windows.is_empty());
        for a in &mut apps {
            if let Some(o) = old.iter().find(|o| alike(&o.id, &a.id)) {
                a.needs = o.needs;
            }
            let button = self.buttons.iter().find(|b| alike(&b.id, &a.id));
            a.badge = button.map(|b| badge(&b.help)).unwrap_or_default();
        }
        self.apps = apps;
        self.gather();
    }

    /// The first time, it holds what the taskbar held.
    fn seed(&mut self) {
        let kept = kept(&self.buttons, |b| self.apps.iter().any(|a| alike(&a.id, &b.id)));
        let pins = kept.iter().map(|b| {
            let open = self.apps.iter().find(|a| alike(&a.id, &b.id));
            Pin {
                id: b.id.clone(), name: b.name.clone(), exe: lasting(&b.exe),
                run: open.map(|a| a.run.clone()).filter(|r| !r.is_empty()).unwrap_or_else(|| b.link.clone()),
                icon: open.map(|a| a.icon.clone()).unwrap_or_default(),
                holds: vec![],
            }
        }).collect();
        if !self.buttons.is_empty() {
            self.config.pins = Some(pins);
            self.config.save();
            self.merge();
        }
    }

    fn app(&self, key: &Key) -> Option<&App> {
        self.apps.iter().find(|a| a.key() == *key)
    }

    fn app_mut(&mut self, key: &Key) -> Option<&mut App> {
        self.apps.iter_mut().find(|a| a.key() == *key)
    }

    fn slot(&self, key: &Key) -> Option<&Slot> {
        self.slots.iter().find(|s| s.key == *key)
    }

    /// Puts everything in its place. New things grow, and old ones shrink.
    fn relayout(&mut self, moving: bool) -> Result<()> {
        let gone = self.gone_in(self.config.apps);
        if gone != self.gone {
            self.gone = gone;
            if let Some(s) = self.slots.iter_mut().find(|s| s.key == Key::More) {
                s.pictured = false;
            }
        }
        let keys = self.keys();
        let l = self.plan(&lines(&keys), self.wanted(), self.size.shift);
        if self.slots.is_empty() {
            self.size.drawn = self.drawn();
            self.z.InsertScalar(&"I".into(), self.size.drawn)?;
        }
        self.p.InsertScalar(&"Most".into(), l.wave.most)?;
        for (name, v) in [("Most", l.wave.most), ("Wide", self.screen.0 as f32)] {
            self.z.InsertScalar(&name.into(), v)?;
        }
        // All of them swing alike, so that what they add up to does as well.
        for (name, v) in [("S", l.icon), ("G", l.pitch - l.icon), ("N", l.whole.0), ("F", l.whole.1), ("T", l.to), ("Shift", self.size.shift)] {
            if moving {
                self.ui.spring(&self.z, name, v, CALM)?;
            } else {
                self.z.InsertScalar(&name.into(), v)?;
            }
        }
        let mut old = std::mem::take(&mut self.slots);
        let scale = self.ui.scale;
        let places = l.at.iter().copied().zip(l.of.iter().copied());
        for (key, ((at, wide), of)) in keys.into_iter().zip(places) {
            let mut slot = match old.iter().position(|s| s.key == key) {
                Some(i) => old.remove(i),
                None => {
                    let sets = [("p", &self.p), ("z", &self.z), ("r", &self.rest)];
                    let mut slot = Slot::new(&self.ui, key, &sets, of, (text::ground(scale), l.foot(), self.size.drawn))?;
                    self.icons.Children()?.InsertAtTop(&slot.root)?;
                    self.feet.Children()?.InsertAtTop(&slot.foot)?;
                    if !moving {
                        slot.whole()?;
                    }
                    slot
                }
            };
            (slot.at, slot.wide) = (at, wide);
            // One that is dragged is with the pointer, and only its place there changes.
            slot.go(&self.ui, of)?;
            self.slots.push(slot);
        }
        for slot in old {
            slot.vanish(&self.ui)?;
            self.leaving.push(slot);
            self.start(Timer::Leaving, 420);
        }
        let moved = l != self.layout;
        self.layout = l;
        self.capsule.place(&self.ui, self.side().right as f32, moving)?;
        self.dress()?;
        if moved {
            let (w, top) = (self.screen.0, self.strip_top());
            stage::put(self.windows.visual, RECT { left: 0, top, right: w, bottom: self.base });
            self.fit_input();
            self.glimpse();
        }
        Ok(())
    }

    /// What is clicked reaches down to the edge of the screen, as nothing is
    /// easier to hit than an edge that stops the pointer.
    fn fit_input(&self) {
        let l = &self.layout;
        let up = if self.inside.is_some() || self.press.is_some() { l.icon * (l.wave.most - 1.0) } else { 0.0 };
        let top = self.strip_top() + (l.top - up) as i32;
        // Its ends can also be taken from beside them.
        let out = self.px(size::BESIDE) as i32;
        stage::put(self.windows.input, RECT { left: l.left as i32 - out, top, right: l.right as i32 + out, bottom: self.base });
        let side = self.side();
        stage::put(self.windows.side, RECT { right: self.screen.0, bottom: self.base, ..side });
    }

    /// The status items on the screen.
    fn side(&self) -> RECT {
        // In whole pixels, or its words look soft.
        let (top, high) = self.layout.side();
        let (wide, top, high) = (self.px(self.capsule.wide).round() as i32, self.strip_top() + top as i32, high as i32);
        let right = self.screen.0 - self.px(EDGE).round() as i32;
        RECT { left: right - wide, top, right, bottom: top + high }
    }

    /// Icons, dots, badges and lines as things are now.
    fn dress(&mut self) -> Result<()> {
        let (dark, icon, ink) = (self.glass.dark, self.size.drawn, self.ink());
        let large = Form::of(self.wanted()) == Form::Large;
        let (front, hue) = (self.front, self.look.skin.and_then(|s| s.accent()));
        // Says for all that are away what each would say.
        let away = || self.apps.iter().filter(|a| self.gone.contains(&a.key()));
        let news = away().map(|a| a.badge.parse().unwrap_or(!a.badge.is_empty() as u32)).sum::<u32>();
        let more = App {
            badge: if news > 0 { news.min(99).to_string() } else { String::new() }, windows: away().flat_map(|a| a.windows.clone()).collect(), ..Default::default()
        };
        let gone = |a: &&App| self.gone.contains(&a.key()) || a.group.as_ref().is_some_and(|g| self.gone.contains(g));
        let loud = self.apps.iter().filter(gone).filter_map(|a| heard(&self.voices, a)).max();
        for slot in &mut self.slots {
            slot.line(&self.ui, ink, icon)?;
            if let Some(a) = self.apps.iter().find(|a| a.key() == slot.key).or(Some(&more).filter(|_| slot.key == Key::More)) {
                let mut a = a.clone();
                if !self.config.badges {
                    a.badge.clear();
                }
                let active = front.is_some_and(|f| a.windows.contains(&f));
                a.heard = if slot.key == Key::More { loud } else {
                    heard(&self.voices, &a).or(self.apps.iter().filter(|i| i.group.as_ref() == Some(&slot.key)).filter_map(|i| heard(&self.voices, i)).max())
                };
                // What is done was seen by whoever looks at it.
                a.job = job(&self.jobs, &a.windows).filter(|_| self.config.jobs).filter(|j| !(active && *j == Job::Done));
                slot.show(&self.ui, &a, active, (dark, hue), icon, large)?;
            }
        }
        self.pictures()
    }

    /// Side of the pictures of icons, which are as sharp when they are large.
    fn side_of_icons(&self) -> u32 {
        (self.size.drawn * self.config.grow / 100.0).ceil().min(256.0) as u32
    }

    /// Puts icons where none is yet.
    fn pictures(&mut self) -> Result<()> {
        let side = self.side_of_icons();
        for i in 0..self.slots.len() {
            if self.slots[i].pictured {
                continue;
            }
            let key = self.slots[i].key.clone();
            let inner: Vec<Key> = self.inner(&key).map(App::key).collect();
            if key == Key::More || !inner.is_empty() {
                let all = if key == Key::More { self.gone.clone() } else { inner };
                // The last place says how many more there are.
                let shown = if all.len() > 4 { 3 } else { all.len() };
                let pics: Vec<_> = all.iter().filter_map(|k| self.icon(k, side)).take(shown).collect();
                self.slots[i].minis(&self.ui, &pics, all.len() - shown, self.size.drawn)?;
                continue;
            }
            let stored = self.icon(&key, side);
            let name = self.app(&key).map(|a| a.name.clone());
            match (stored, name) {
                (Some((pixels, own)), _) => self.slots[i].picture(&self.ui, &pixels, own)?,
                (None, Some(name)) => self.slots[i].letter(&self.ui, &name, self.size.drawn)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// The icon as it was stored. If there is none or it is old, it is asked for.
    fn icon(&mut self, key: &Key, side: u32) -> Option<(Vec<u8>, u32)> {
        let (id, exe, icon, window) = if *key == Key::Bin {
            (BIN.to_string(), String::new(), String::new(), 0)
        } else {
            let a = self.app(key)?;
            let exe = if a.exe.is_empty() { a.run.clone() } else { a.exe.clone() };
            // A link has the icon as well, if nothing else does.
            let exe = if a.run.ends_with(".lnk") { a.run.clone() } else { exe };
            (group::path(&a.id).to_string(), exe, a.icon.clone(), a.windows.first().map_or(0, |w| w.0 as i64))
        };
        let key = self.icon_key(key);
        let stored = slot::load(&key, side);
        // An icon can change with a new version of its app.
        let old = slot::stored(&key, side).metadata().and_then(|m| m.modified()).ok()
            .is_none_or(|m| m.elapsed().is_ok_and(|e| e > Duration::from_secs(3 * 24 * 3600)));
        if old && self.asked.insert(format!("{key}{side}")) {
            self.ask(json!({ "do": "icon", "key": key, "id": id, "exe": exe, "icon": icon, "side": side, "window": window }));
        }
        stored
    }

    fn icon_key(&self, key: &Key) -> String {
        match key {
            Key::App(id) => id.clone(),
            _ if self.full => "bin-full".into(),
            _ => "bin-empty".into(),
        }
    }

    fn ask(&mut self, what: Value) {
        self.helper.ask(&what);
        self.start(Timer::Rest, 2000);
    }

    /// Nothing more is drawn for now, so what that needed can go.
    fn let_go(&self) {
        self.ui.gpu.trim();
        thrift::rest();
    }

    // ---- News ----

    pub fn news(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Behind(Pane::Dock, shot) => {
                self.shot = Some(*shot);
                self.see()
            }
            Event::Behind(Pane::Panel, shot) => {
                if self.quick.board.is_some() {
                    self.see_board(Some(*shot))
                } else if self.panel.is_some() {
                    self.see_panel(Some(*shot))
                } else {
                    self.quick.early = Some(*shot);
                    Ok(())
                }
            }
            Event::Help(v) => self.helped(v),
            Event::Speaker => {
                status::hear();
                voices::moved();
                self.tell_status()
            }
            Event::Voices(all) => {
                self.voices = all;
                self.dress()
            }
            Event::Status => self.tell_status(),
            Event::Shortcut(s) => self.shortcut(s),
            Event::Typing => self.hearken(),
            Event::Told(about, is) => match about.as_str() {
                "settings" => self.reload(&is),
                "theme" => {
                    self.skin = Skin::read(&is);
                    self.relook()
                }
                "timer" => {
                    self.quick.isle.timer = Focus::read(&is);
                    self.focus = self.quick.isle.timer.filter(Focus::started);
                    self.ring()?;
                    self.renew_board()
                }
                "ai" => {
                    let pids = |v: &Value| v["pids"].as_array().into_iter().flatten().filter_map(|p| p.as_u64().map(|p| p as u32)).collect();
                    self.jobs = is.as_array().into_iter().flatten().map(|v| (Job::read(v["phase"].as_str().unwrap_or_default()), pids(v))).collect();
                    self.dress()
                }
                "pins" => self.told_pins(),
                about => self.told_isle(about, &is),
            },
            Event::Pins => self.told_pins(),
            Event::Other => {
                others::set(self.config.screens);
                Ok(())
            }
            Event::Do(what) => match what.as_str() {
                "undo" => self.undo(),
                "show" => self.put_aside(false),
                "hide" => self.put_aside(true),
                _ => Ok(()),
            },
            Event::Over => {
                unsafe { PostQuitMessage(0) };
                Ok(())
            }
            Event::Landed(window, into) => {
                if into {
                    self.squeeze(HWND(window as _))?;
                }
                self.soon(Timer::Look, 60);
                Ok(())
            }
        }
    }

    /// The icon of a window takes it in.
    fn squeeze(&self, window: HWND) -> Result<()> {
        let app = self.apps.iter().find(|a| a.windows.contains(&window));
        app.and_then(|a| self.slot(&a.key())).map_or(Ok(()), |s| s.catch(&self.ui))
    }

    /// Lets a window fly into its icon, or out of it. False if it has to go without.
    fn fly(&self, window: HWND, into: bool) -> bool {
        let app = self.apps.iter().find(|a| a.windows.contains(&window));
        let Some(slot) = app.and_then(|a| self.slot(&a.key())).filter(|_| self.ui.motion && !self.covered && !self.aside) else { return false };
        let l = &self.layout;
        let (x, y, half) = (slot.at, self.strip_top() as f32 + l.icon_top() + l.icon / 2.0, l.icon * 0.46);
        let icon = RECT { left: (x - half) as i32, top: (y - half) as i32, right: (x + half) as i32, bottom: (y + half) as i32 };
        let id = window.0 as isize;
        fly::start(window, icon, into, self.windows.visual, move || crate::event::post(Event::Landed(id, into)))
    }

    fn lower(&self, window: HWND) {
        if !self.fly(window, true) {
            desk::lower(window);
        }
    }

    /// Brings a window to the front.
    fn bring(&self, window: HWND) {
        if !unsafe { IsIconic(window) }.as_bool() || !self.fly(window, false) {
            desk::show(window);
        }
    }

    /// Shows what is behind both panes.
    fn see(&mut self) -> Result<()> {
        let shot = self.shot.as_ref();
        if shot.is_none() && !self.look.flat() {
            return Ok(());
        }
        let l = &self.layout;
        let (top, reach) = (self.strip_top(), self.reach());
        let rest = RECT { left: l.left as i32, top: top + l.top as i32, right: l.right as i32, bottom: top + (l.top + l.high) as i32 };
        let mine = shot.map(|s| s.part(reach));
        let flipped = self.glass.see(&self.ui, mine.as_ref(), (0, top), rest, self.look)?;
        if self.config.status {
            let side = self.side();
            let mine = shot.map(|s| s.part(side));
            if self.capsule.glass.see(&self.ui, mine.as_ref(), (0, top), side, self.look)? {
                let status = self.status.clone();
                self.capsule.show(&self.ui, &status)?;
            }
        }
        if flipped { self.dress() } else { Ok(()) }
    }

    /// The same for a panel. The first time it comes up.
    fn see_panel(&mut self, shot: Option<Shot>) -> Result<()> {
        let Some(p) = &mut self.panel else { return Ok(()) };
        let first = !p.shown;
        p.see(&self.ui, shot, self.look)?;
        self.stop(Timer::Panel);
        if first { self.opened() } else { Ok(()) }
    }

    /// Looks like the island, or as its own settings say.
    fn relook(&mut self) -> Result<()> {
        let was = self.look;
        self.look.skin = self.skin.filter(|_| self.config.island);
        self.look.frost = self.config.frost / 100.0;
        if self.look == was {
            return Ok(());
        }
        self.capsule.pad = self.look.pad(capsule::TALL);
        let status = self.status.clone();
        self.capsule.show(&self.ui, &status)?;
        if !self.ready {
            return Ok(());
        }
        self.relayout(false)?;
        self.see()?;
        self.glimpse();
        self.dress_board()?;
        self.ring()
    }

    /// What is left of the focus timer, around the status items. It moves on by about a
    /// pixel each time, which nobody can tell from never standing still.
    fn ring(&mut self) -> Result<()> {
        let now = seconds();
        let part = self.focus.map(|f| f.seconds(now) as f32 / f.length as f32);
        self.capsule.ring(&self.ui, part, self.focus.is_some_and(|f| f.resting))?;
        let counted = self.quick.board.is_some();
        match self.focus.filter(|f| f.until.is_some_and(|u| u > now)) {
            // Its seconds are read there, and none is left out.
            Some(_) if counted => self.start(Timer::Ring, 250),
            Some(f) => self.start(Timer::Ring, (f.length as u32 * 1000 / 600).clamp(1000, 10_000)),
            // So are those of a call.
            None if counted && self.quick.isle.call.is_some() => self.start(Timer::Ring, 250),
            None => self.stop(Timer::Ring),
        }
        Ok(())
    }

    /// Looks at what is behind for a moment, or for as long as something other than
    /// the wallpaper is there.
    fn glimpse(&mut self) {
        if !self.size.shown {
            return;
        }
        if self.look.flat() {
            // Nothing can be seen through it, so nobody looks.
            self.shot = None;
            return self.behind.0.watch(None, false);
        }
        let mut area = self.reach();
        if self.config.status {
            area.right = self.screen.0;
        }
        let live = self.desk.all.iter().any(|w| unsafe {
            let mut r = RECT::default();
            !IsIconic(w.at).as_bool() && GetWindowRect(w.at, &mut r).is_ok() && {
                let r = stage::local(r);
                // Windows has edges that nobody sees, for resizing.
                let edge = (9.0 * self.ui.scale) as i32;
                stage::meets(&RECT { left: r.left + edge, right: r.right - edge, bottom: r.bottom - edge, ..r }, &area)
            }
        });
        self.behind.0.watch(Some(area), live && !self.look.solid);
    }

    fn helped(&mut self, v: Value) -> Result<()> {
        if let Some(full) = v["full"].as_bool().filter(|f| *f != self.full) {
            self.full = full;
            if let Some(s) = self.slots.iter_mut().find(|s| s.key == Key::Bin) {
                s.pictured = false;
            }
            self.pictures()?;
        }
        if let Some(all) = v["bar"].as_array() {
            self.told_bar(all);
            if !self.ready {
                return self.begin();
            }
            self.merge();
            return self.relayout(true);
        }
        if let Some(key) = v["for"].as_str() {
            return self.told_icon(key, &v);
        }
        if v["start"].is_array() {
            return self.told_start(&v);
        }
        if v["notes"].is_array() {
            return self.told_notes(&v);
        }
        if v["pin"].is_object() {
            return self.told_pin(&v["pin"]);
        }
        if v["found"].is_array() {
            return self.told_found(&v);
        }
        if v["inside"].is_array() {
            return self.told_folder(&v);
        }
        if v["tray"].is_array() {
            return self.told_tray(&v);
        }
        if v["quick"].is_object() {
            return self.told_quick(&v);
        }
        if v["modes"].is_object() {
            return self.told_mode(&v["modes"]);
        }
        if let Some(name) = v["joined"].as_str() {
            return self.told_joined(name, v["ok"].as_bool() == Some(true), v["key"].as_bool() == Some(true));
        }
        if v["nets"].is_array() {
            return self.told_nets(&v);
        }
        if v["monitors"].is_array() {
            return self.told_monitors(&v);
        }
        if v["near"].is_array() {
            return self.told_near(&v);
        }
        if v["song"].is_object() {
            return self.told_song(&v);
        }
        if v["speakers"].is_array() {
            return self.told_sounds(&v);
        }
        if let Some(name) = v["failed"].as_str() {
            self.starting.clear();
            link::alert("Could not open", if name.is_empty() { "That did not work" } else { name }, "alert", None);
        }
        Ok(())
    }

    fn told_bar(&mut self, all: &[Value]) {
        self.badges_read = Some(Instant::now());
        // Explorer may just be starting, and then has none.
        if all.is_empty() {
            return;
        }
        self.buttons = all.iter().map(|b| {
            let text = |what: &str| b[what].as_str().unwrap_or_default().to_string();
            let (says, app, link) = (text("name"), text("app"), text("link"));
            let sure = says.ends_with(" pinned") || !link.is_empty();
            Button { id: text("id"), name: if app.is_empty() { plain(&says).into() } else { app }, exe: text("exe"), link, help: text("help"), sure }
        }).collect();
    }

    fn told_icon(&mut self, key: &str, v: &Value) -> Result<()> {
        let side = self.side_of_icons();
        let picture = slot::told(v);
        if key == "song" {
            return self.told_player(v, picture);
        }
        if let Some(id) = key.strip_prefix("find:") {
            if let (Some((pixels, own)), Some(p)) = (&picture, &mut self.panel) {
                return p.picture(&self.ui, id, pixels, *own);
            }
            return Ok(());
        }
        if let Some((pixels, own)) = &picture {
            slot::store(key, side, pixels, *own);
        }
        let name = v["name"].as_str().unwrap_or_default();
        if !name.is_empty() {
            self.names.insert(key.to_string(), name.to_string());
            let app = Key::App(key.to_string());
            if let Some(a) = self.app_mut(&app).filter(|a| !a.pinned) {
                a.name = name.to_string();
            }
        }
        for i in 0..self.slots.len() {
            if self.icon_key(&self.slots[i].key) == key && matches!(self.slots[i].key, Key::App(_) | Key::Bin) {
                if let Some((pixels, own)) = &picture {
                    self.slots[i].picture(&self.ui, pixels, *own)?;
                }
            }
        }
        // It may be small, in a group or among those that are away.
        let own = Key::App(key.to_string());
        let holder = self.app(&own).and_then(|a| a.group.clone()).or(Some(Key::More).filter(|_| self.gone.contains(&own)));
        if let Some(holder) = holder {
            if let Some(s) = self.slots.iter_mut().find(|s| s.key == holder) {
                s.pictured = false;
            }
            self.pictures()?;
        }
        Ok(())
    }

    /// What is away, by name.
    fn gone_names(&self) -> String {
        let all: Vec<&str> = self.gone.iter().filter_map(|k| self.app(k)).map(|a| a.name.as_str()).collect();
        group::names(&all)
    }

    /// All that is away, each with its icon.
    fn show_gone(&mut self) -> Result<()> {
        let side = self.side_of_icons();
        let mut rows = vec![];
        for key in self.gone.clone() {
            let pic = self.icon(&key, side).map(|(pixels, own)| {
                let brush = self.ui.c.CreateSurfaceBrushWithSurface(&self.ui.gpu.image(&pixels, own)?)?;
                brush.SetStretch(windows::UI::Composition::CompositionStretch::Uniform)?;
                Ok::<_, windows::core::Error>(brush)
            }).transpose()?;
            let Some(a) = self.app(&key) else { continue };
            rows.push(panel::Row { pic, ..row(&a.name, '\u{e737}', Act::App(a.id.clone())) });
        }
        rows.push(panel::Row { apart: true, ..row("Show all apps", '\u{e740}', Act::Unfold) });
        self.raise(Kind::Menu(rows), Key::More)
    }

    /// Another keyboard is in use.
    fn spoken(&mut self, to: tongue::Keyboard) -> Result<()> {
        // Some windows do not tell.
        if to == self.tongue || to == 0 {
            return Ok(());
        }
        self.tongue = to;
        self.tell_status()
    }

    /// Looks whether the window in front is typed in something else than before. One that
    /// still says the same says nothing, as it can be late.
    fn listen(&mut self) -> Result<()> {
        let now = tongue::now();
        if now == 0 || std::mem::replace(&mut self.typed_in, now) == now {
            return Ok(());
        }
        self.spoken(now)
    }

    /// After a shortcut that may switch the keyboard, for which Windows takes a moment.
    fn hearken(&mut self) -> Result<()> {
        self.listens = LISTENS.len();
        self.start(Timer::Listen, LISTENS[0]);
        Ok(())
    }

    fn listen_again(&mut self) -> Result<()> {
        self.listens = self.listens.saturating_sub(1);
        if self.listens > 0 {
            self.start(Timer::Listen, LISTENS[LISTENS.len() - self.listens]);
        }
        self.listen()
    }

    fn speak_in(&mut self, to: tongue::Keyboard) -> Result<()> {
        let front = self.front.unwrap_or_else(desk::front);
        if tongue::switch(front, to).is_err() {
            desk::press(&[VK_LWIN, VK_SPACE]);
            return Ok(());
        }
        // Not only once Windows says so, which can take a moment. Some windows refuse.
        self.spoken(to)?;
        self.start(Timer::Tongue, 400);
        if self.part == Some(Part::Language) {
            self.part = None;
            return self.over_side(stage::pointer());
        }
        Ok(())
    }

    fn tongues(&mut self) -> Result<()> {
        let mut rows: Vec<_> = tongue::all().into_iter().map(|k| panel::Row {
            on: k == self.tongue, ..row(&tongue::name(k), '\u{f2b7}', Act::Tongue(k))
        }).collect();
        let mut more = row("Language settings", '\u{e713}', Act::Open("ms-settings:regionlanguage".into()));
        more.apart = true;
        rows.push(more);
        self.raise(Kind::Menu(rows), Key::Line(8))
    }

    fn tell_status(&mut self) -> Result<()> {
        self.status = Status { language: tongue::short(self.tongue), ..status::read() };
        let status = self.status.clone();
        if self.config.status && self.capsule.show(&self.ui, &status)? && self.ready {
            self.relayout(true)?;
            self.fit_input();
            self.glimpse();
        }
        self.renew_board()
    }

    /// Once a minute, right when it changes.
    fn tick(&mut self) -> Result<()> {
        let now = unsafe { GetLocalTime() };
        self.start(Timer::Clock, (60 - now.wSecond.min(59) as u32) * 1000 + 40 - now.wMilliseconds as u32);
        // Explorer can bring it back, such as when the look of Windows changes.
        if self.config.replace && !self.aside && self.ready && !bar::hidden() {
            bar::hide(self.config.screens);
        }
        // Someone may have clicked it in Windows.
        self.listen()?;
        self.tell_status()
    }

    pub fn timer(&mut self, timer: Timer) -> Result<()> {
        if !matches!(timer, Timer::Badges | Timer::Away | Timer::Bounce | Timer::Rest) {
            self.stop(timer);
        }
        self.waiting.remove(&(timer as usize));
        match timer {
            Timer::Begin => self.begin(),
            Timer::Clock => self.tick(),
            Timer::Look => self.look(),
            Timer::Rest => {
                // It would take the joining of a network with it.
                if !self.joining() && !self.helper.rest() {
                    self.stop(Timer::Rest);
                    self.let_go();
                }
                Ok(())
            }
            Timer::Leaving => {
                self.quick.board.as_mut().map_or(Ok(()), |b| b.tidy(false))?;
                self.leaving.drain(..).try_for_each(|s| s.leave())
            }
            Timer::Quick => self.again(),
            Timer::Folded => {
                let done = self.drop_leaving();
                self.let_go();
                done
            }
            Timer::Ring => {
                self.ring()?;
                self.renew_board()
            }
            Timer::Long => self.held_long(),
            Timer::Awake => {
                self.stay_on(None);
                self.renew_board()
            }
            Timer::Shine => self.shine(),
            Timer::Light => {
                if self.panel.is_none() && self.quick.board.is_none() {
                    self.let_go();
                } else {
                    // Not all of it, as something of it may move right now.
                    self.ui.gpu.trim();
                    thrift::ease();
                }
                Ok(())
            }
            Timer::Scrolled => self.scrolled(),
            Timer::Swell => self.swell(),
            Timer::Rested => self.rested(),
            Timer::Still => self.still(),
            Timer::Watch => self.watch(),
            Timer::Slid => {
                if !self.size.shown {
                    self.windows.show(false, false);
                    self.let_go();
                }
                Ok(())
            }
            Timer::Badges => {
                self.start(Timer::Badges, 60_000);
                self.read_badges(someone());
                Ok(())
            }
            Timer::Hover => self.linger(),
            Timer::Bounce => self.jump(),
            Timer::Panel => {
                if let Some(b) = self.quick.board.as_mut().filter(|b| !b.shown_yet) {
                    b.show(&self.ui)?;
                    return self.opened();
                }
                let Some(p) = self.panel.as_mut().filter(|p| !p.shown) else { return Ok(()) };
                p.show(&self.ui)?;
                self.opened()
            }
            Timer::Away => self.stray(),
            Timer::Tongue => {
                self.typed_in = tongue::now();
                self.spoken(self.typed_in)
            }
            Timer::Listen => self.listen_again(),
            Timer::Hold => {
                if self.press.is_some() {
                    return self.may_join();
                }
                // Whoever holds a file there wants to drop it into a window.
                let window = self.over.and_then(|i| self.app(&self.slots[i].key)).and_then(|a| a.windows.first().copied());
                if let (true, Some(w)) = (self.haul && !self.keeps, window) {
                    desk::show(w);
                }
                Ok(())
            }
        }
    }

    fn read_badges(&mut self, wanted: bool) {
        let rested = self.badges_read.is_none_or(|b| b.elapsed() > PAUSE);
        if wanted && rested && (self.config.badges || self.config.bin) {
            self.badges_read = Some(Instant::now());
            self.ask(json!({ "do": "bar" }));
        } else if wanted {
            self.soon(Timer::Badges, PAUSE.as_millis() as u32);
        }
    }

    /// The windows may have changed.
    fn look(&mut self) -> Result<()> {
        if !self.ready {
            return Ok(());
        }
        self.desk.look();
        self.numbers.retain(|w, _| self.desk.all.iter().any(|o| o.at.0 as isize == *w));
        self.merge();
        self.note_front();
        let apps = &self.apps;
        self.starting.retain(|k, _| apps.iter().any(|a| a.key() == *k && a.windows.is_empty()));
        if self.work() {
            return self.stretch();
        }
        self.relayout(true)?;
        self.glimpse();
        Ok(())
    }

    fn note_front(&mut self) {
        let front = desk::front();
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(front, Some(&mut pid)) };
        // The dock's own search or menu does not count.
        if pid == std::process::id() {
            return;
        }
        if self.front.replace(front) != Some(front) {
            // Only of this one it matters whether it fills the screen now.
            crate::follow(front);
        }
        self.apps.iter_mut().filter(|a| a.windows.contains(&front)).for_each(|a| a.needs = false);
        self.gather();
    }

    /// What the shell tells about windows.
    pub fn shell(&mut self, what: u32, window: HWND) -> Result<()> {
        const FLASH: u32 = HSHELL_REDRAW | HSHELL_HIGHBIT;
        match what {
            HSHELL_REDRAW => {
                if !self.desk.all.iter().any(|w| w.at == window) {
                    self.soon(Timer::Look, 120);
                    return Ok(());
                }
                // A new number in a title mostly means a new badge. Other titles
                // change all the time.
                let digits: String = desk::title(window).chars().filter(char::is_ascii_digit).collect();
                if self.numbers.insert(window.0 as isize, digits.clone()).is_some_and(|old| old != digits) {
                    self.read_badges(true);
                }
            }
            FLASH => {
                let front = self.front;
                // Its own app, and the group that this is in.
                let mut all: Vec<_> = self.apps.iter_mut().filter(|a| a.windows.contains(&window)).collect();
                let Some(key) = all.first().map(|a| a.key()) else { return Ok(()) };
                if front != Some(window) && all.iter().any(|a| !a.needs) {
                    all.iter_mut().for_each(|a| a.needs = true);
                    self.dress()?;
                    self.call(CALLS)?;
                    if let Some(s) = self.slot(&key) {
                        s.bounce(&self.ui, self.px(20.0), 620)?;
                    }
                    self.read_badges(true);
                }
            }
            HSHELL_LANGUAGE => {
                // Windows says which one. A window may still answer with the one before.
                let to = tongue::of(HKL(window.0));
                return self.spoken(if to == 0 { tongue::now() } else { to });
            }
            _ => {
                self.desk.forget(window);
                self.soon(Timer::Look, 60);
            }
        }
        Ok(())
    }

    /// News that the shell does not give: another window in front, one that is
    /// minimised, moved, or shown again.
    pub fn happened(&mut self, what: u32, window: HWND) -> Result<()> {
        if !self.ready {
            return Ok(());
        }
        match what {
            EVENT_SYSTEM_MINIMIZESTART => {
                // Its own button was used. Of many at once only the one in front flies.
                if !fly::busy() && !(self.front == Some(window) && self.fly(window, true)) {
                    self.squeeze(window)?;
                }
                self.soon(Timer::Look, 60);
            }
            EVENT_SYSTEM_FOREGROUND => {
                self.note_front();
                self.typed_in = tongue::now();
                self.tongue = Some(self.typed_in).filter(|k| *k != 0).unwrap_or(self.tongue);
                self.dress()?;
                self.tell_status()?;
                self.soon(Timer::Look, 60);
            }
            EVENT_SYSTEM_MOVESIZESTART | EVENT_SYSTEM_MOVESIZEEND => self.glimpse(),
            // This comes with every step of a move.
            EVENT_OBJECT_LOCATIONCHANGE => {
                if self.front == Some(window) && std::mem::replace(&mut self.size.filling, desk::filling(window)) != desk::filling(window) {
                    self.soon(Timer::Look, 30);
                }
            }
            _ => self.soon(Timer::Look, 60),
        }
        Ok(())
    }

    /// Something fills the whole screen, or no longer does.
    pub fn cover(&mut self, on: bool) {
        if std::mem::replace(&mut self.covered, on) != on {
            self.present();
        }
    }

    /// The space at the edge of the screen changed.
    pub fn moved_bar(&mut self) -> Result<()> {
        if self.ready && !self.aside {
            self.hold_room(true);
        }
        Ok(())
    }

    /// Explorer started again, with a new taskbar.
    pub fn explorer(&mut self) -> Result<()> {
        if self.ready {
            self.windows.join();
            self.settle()?;
            self.present();
        }
        Ok(())
    }

    /// Something about how Windows looks changed.
    pub fn restyle(&mut self) -> Result<()> {
        let (motion, solid) = (animations(), !see_through());
        if (motion, solid) != (self.ui.motion, self.look.solid) {
            (self.ui.motion, self.look.solid) = (motion, solid);
            self.relayout(false)?;
            self.see()?;
        }
        self.glimpse();
        Ok(())
    }

    /// Whether the screen is another one now. Everything is drawn for one scale.
    pub fn outgrown(&self) -> bool {
        !stage::find() || self.screen != stage::screen() || self.ui.scale != stage::scale()
    }

    /// The settings, as Skylight has them now.
    fn reload(&mut self, new: &Value) -> Result<()> {
        let old = self.config.clone();
        self.config.apply(new);
        if self.config == old {
            return Ok(());
        }
        if self.ready && self.config == (Config { size: self.config.size, ..old.clone() }) {
            // A slider that still moves. It is saved once that rests.
            self.size.unsaved = true;
            return self.stretch();
        }
        self.config.save();
        self.drop_leaving()?;
        self.relook()?;
        if !self.ready {
            return Ok(());
        }
        if self.config.replace != old.replace && !self.config.replace {
            bar::restore();
        } else if self.config.replace && !old.replace {
            let _ = bar::guard();
        }
        self.follow_hiding();
        voices::watch(self.config.voices);
        others::set(self.config.screens);
        if self.config.screens != old.screens {
            self.look()?;
        }
        for s in &mut self.slots {
            s.pictured &= self.config.grow == old.grow;
        }
        self.settle()?;
        self.see()?;
        self.present();
        self.start(Timer::Still, 300);
        self.renew_board()
    }

    // ---- The pointer ----

    fn here(&self, (x, y): (i32, i32)) -> (f32, f32) {
        (x as f32, (y - self.strip_top()) as f32)
    }

    pub fn over_dock(&mut self, at: (i32, i32)) -> Result<()> {
        let (x, y) = self.here(at);
        if self.size.grip.is_some() {
            return self.pull_size(at);
        }
        if self.press.is_some() {
            return self.pull(x, y);
        }
        self.near();
        if self.over_end(x, y)? || self.over_edge(x, y) {
            return Ok(());
        }
        let hit = self.layout.hit(x);
        let crest = hit.map(|i| self.layout.crest(self.layout.at[i].0, x));
        // Above a small icon at the side there is nothing to click.
        if crest.is_none_or(|c| y < c - self.px(3.0)) {
            return self.left();
        }
        self.enter(x)?;
        if self.over != hit {
            self.over = hit;
            self.name_it()?;
            self.follow_pictures()?;
        }
        Ok(())
    }

    fn enter(&mut self, x: f32) -> Result<()> {
        let since = self.inside.map(|i| i.elapsed());
        match since {
            None => {
                self.inside = Some(Instant::now());
                // Nothing may jump if it is still going down from before.
                self.ui.ease(&self.p, "X", x, 50)?;
                self.ui.spring(&self.p, "On", 1.0, CALM)?;
                self.fit_input();
                stage::watch_leave(self.windows.input);
            }
            Some(t) if t < Duration::from_millis(160) => self.ui.ease(&self.p, "X", x, 40)?,
            _ => self.p.InsertScalar(&"X".into(), x)?,
        }
        Ok(())
    }

    /// The pointer left the dock.
    pub fn left(&mut self) -> Result<()> {
        if self.press.is_some() || self.size.grip.is_some() {
            return Ok(());
        }
        self.leave_edge()?;
        self.away_soon();
        if self.inside.take().is_none() {
            return Ok(());
        }
        self.over = None;
        self.look_ahead();
        self.stop(Timer::Hover);
        self.ui.spring(&self.p, "On", 0.0, CALM)?;
        self.fit_input();
        self.say(None, "")
    }

    /// What the pointer would do there, for tests.
    #[cfg(debug_assertions)]
    pub fn pose(&mut self, at: (i32, i32)) -> Result<()> {
        let board = self.quick.board.as_ref().is_some_and(|b| b.holding() || stage::inside(&b.area, at));
        if board || self.panel.as_ref().is_some_and(|p| stage::inside(&p.area, at)) {
            self.left()?;
            return self.over_panel();
        }
        let side = self.side();
        if at.1 >= side.top && at.0 >= side.left {
            self.left()?;
            return self.over_side(at);
        }
        if self.part.is_some() {
            self.left_side()?;
        }
        self.over_dock(at)
    }

    /// The name of what is under the pointer, and soon after its windows.
    fn name_it(&mut self) -> Result<()> {
        self.stop(Timer::Hover);
        self.stop(Timer::Hold);
        self.look_ahead();
        let Some(key) = self.over.map(|i| self.slots[i].key.clone()) else { return self.say(None, "") };
        let (name, open) = match &key {
            Key::Start => ("Start".to_string(), false),
            Key::Bin => (if self.haul { "Move to Recycle Bin" } else { "Recycle Bin" }.to_string(), false),
            Key::Line(_) | Key::Search => (String::new(), false),
            Key::More => (self.gone_names(), false),
            Key::App(_) => self.app(&key).map(|a| {
                let into = self.haul && group::folder(&a.id).is_some();
                (if into { format!("Put into {}", a.name) } else { a.name.clone() }, !a.windows.is_empty())
            }).unwrap_or_default(),
        };
        let name = if self.keeps { "Keep in dock".into() } else { name };
        let menu = self.panel.is_some() || self.quick.board.is_some();
        self.say(Some(&key), if menu { "" } else { &name })?;
        if self.haul {
            self.start(Timer::Hold, 600);
        } else if open && self.config.previews && !menu {
            self.start(Timer::Hover, 420);
        }
        Ok(())
    }

    /// Shows a name above something, or above the status items without a key.
    fn say(&mut self, key: Option<&Key>, says: &str) -> Result<()> {
        if says.is_empty() {
            self.said.clear();
            return self.label.as_ref().map_or(Ok(()), |l| l.show(&self.ui, false));
        }
        let ui = &self.ui;
        let gap = self.px(10.0);
        if let Some(slot) = key.and_then(|k| self.slot(k)) {
            let u = "s.U";
            let up = format!("{} - z.S * {}", text::ground(ui.scale) - gap, Wave::size_text(u));
            // Never lower than the glass, for something that does not grow.
            let y = format!("Min({up}, {} - {gap})", text::top(ui.scale));
            ui.follow(&self.holder, "Offset", &format!("Vector3({}, {y}, 0)", Wave::place_text(u)), &[("p", &self.p), ("s", &slot.set), ("z", &self.z)])?;
        } else {
            self.holder.StopAnimation(&"Offset".into())?;
        }
        if self.said != says {
            self.said = says.into();
            let dark = self.glass.dark;
            let size = (ui.text.width(says, NAME)?.min(360.0).ceil() + 24.0, 27.0);
            let draw = |c: &crate::render::Canvas| {
                let (back, ink) = if dark { ((0.12, 0.12, 0.14), (1.0, 1.0, 1.0)) } else { ((0.98, 0.98, 0.99), (0.05, 0.05, 0.07)) };
                c.pill((0.0, 0.0, size.0, size.1), &c.color(ink, 0.16)?);
                c.pill((0.7, 0.7, size.0 - 1.4, size.1 - 1.4), &c.color(back, 0.97)?);
                ui.text.draw(c.dc, says, NAME, (8.0, 0.0, size.0 - 16.0, size.1), &c.color(ink, 0.95)?)
            };
            if let Some(l) = &mut self.label {
                l.redraw(ui, size, draw)?;
            } else {
                let l = ui.layer(size, draw)?;
                self.holder.Children()?.InsertAtTop(&l.visual)?;
                self.label = Some(l);
            }
            if let Some(l) = &self.label {
                l.visual.SetOffset(ui.v3((-size.0 / 2.0, -size.1)))?;
            }
        }
        self.label.as_ref().map_or(Ok(()), |l| l.show(&self.ui, true))
    }

    /// The same above the status items.
    fn say_side(&mut self, text: &str, middle: f32) -> Result<()> {
        self.say(None, text)?;
        if !text.is_empty() {
            let half = self.label.as_ref().map_or(0.0, |l| self.px(l.size.0) / 2.0);
            let x = middle.min(self.screen.0 as f32 - half - self.px(EDGE));
            self.holder.SetOffset(Vector3 { x: x.round(), y: self.layout.top - self.px(6.0), z: 0.0 })?;
        }
        Ok(())
    }

    pub fn over_side(&mut self, (x, _): (i32, i32)) -> Result<()> {
        self.near();
        let side = self.side();
        let at = (x - side.left) as f32 / self.ui.scale;
        let part = self.capsule.hit(at);
        if self.part == part {
            return Ok(());
        }
        if self.part.is_none() {
            stage::watch_leave(self.windows.side);
        }
        self.part = part;
        self.look_ahead();
        let place = self.here((side.left, side.top));
        self.capsule.hover(&self.ui, part, place, (side.bottom - side.top) as f32)?;
        let s = &self.status;
        let text = match part {
            Some(Part::Hidden) => "Hidden icons".to_string(),
            Some(Part::Mic) => "An app uses the microphone".into(),
            Some(Part::Language) => tongue::name(self.tongue),
            Some(Part::Quick) => {
                let net = match s.net { Net::None => "Not connected", Net::Wire => "Connected by wire", Net::Wireless => "Wi-Fi" };
                let sound = s.sound.map_or("Muted".to_string(), |v| format!("Sound {v}%"));
                let battery = s.battery.map(|(v, on)| format!("  ·  Battery {v}%{}", if on { ", plugged in" } else { "" })).unwrap_or_default();
                format!("{net}  ·  {sound}{battery}")
            }
            Some(Part::Clock) => match self.focus {
                Some(f) => {
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
                    let left = (f.seconds(now) + 59) / 60;
                    format!("{} min of {} left", left, if f.resting { "your break" } else { "focus" })
                }
                None => "Notifications and calendar".into(),
            },
            None => String::new(),
        };
        self.say_side(&text, x as f32)
    }

    pub fn left_side(&mut self) -> Result<()> {
        self.part = None;
        self.look_ahead();
        self.away_soon();
        self.capsule.hover(&self.ui, None, (0.0, 0.0), 0.0)?;
        self.say(None, "")
    }

    pub fn click_side(&mut self, at: (i32, i32)) -> Result<()> {
        // A finger is there without having moved over it.
        self.over_side(at)?;
        self.choose(self.part)
    }

    fn choose(&mut self, part: Option<Part>) -> Result<()> {
        if part == Some(Part::Quick) {
            return self.quick();
        }
        let own = |n| self.panel.as_ref().is_some_and(|p| p.key == Key::Line(n));
        let (speaking, hidden, day) = (own(8), own(7), own(10));
        self.quick.folder = None;
        self.close_panel();
        self.say(None, "")?;
        match part {
            Some(Part::Hidden) if !hidden => {
                let (side, stay) = (self.px(panel::TRAY) as u32, self.config.replace);
                self.quick.folder = Some(Key::Line(7));
                self.ask(json!({ "do": "tray", "side": side, "stay": stay }));
            }
            Some(Part::Mic) => self.open("ms-settings:privacy-microphone", ""),
            // A second click closes the list again.
            Some(Part::Language) if !speaking => return self.tongues(),
            Some(Part::Clock) if !day => return self.day(),
            Some(Part::Quick | Part::Language | Part::Hidden | Part::Clock) | None => {}
        }
        Ok(())
    }

    /// The wheel over the status items changes the sound.
    pub fn wheel(&mut self, by: f32) {
        if self.part == Some(Part::Quick) {
            status::louder(by * 2.0);
        }
    }

    /// Over an app it changes only how loud that is.
    pub fn wheel_app(&mut self, by: f32) -> Result<()> {
        let Some(key) = self.over.and_then(|i| self.slots.get(i)).map(|s| s.key.clone()) else { return Ok(()) };
        let Some((name, exe)) = self.app(&key).and_then(|a| Some((a.name.clone(), voice(&self.voices, a)?.exe.clone()))) else { return Ok(()) };
        let Some(v) = self.voices.iter_mut().find(|v| v.exe == exe) else { return Ok(()) };
        let from = if v.muted { 0.0 } else { v.level };
        v.level = (from + by * 0.04).clamp(0.0, 1.0);
        v.muted = false;
        let (level, says) = (v.level, format!("{name}  {:.0}%", v.level * 100.0));
        voices::level(&exe, level);
        // Its windows would cover the number.
        self.stop(Timer::Hover);
        self.say(Some(&key), &says)
    }

    pub fn down(&mut self, at: (i32, i32)) -> Result<()> {
        let (x, y) = self.here(at);
        if self.size.edge || self.size.end != 0.0 || self.on_line() {
            return self.grip(at);
        }
        let Some(i) = self.over.or(self.layout.hit(x)) else { return Ok(()) };
        let Some(slot) = self.slots.get(i) else { return Ok(()) };
        let key = slot.key.clone();
        if !matches!(key, Key::Line(_)) {
            slot.press(&self.ui, true)?;
            self.glass.glow(&self.ui, Some((x, self.layout.top + self.layout.high * 0.6)), 0.34)?;
        }
        let pinned = self.app(&key).is_some_and(|a| a.pinned);
        let y = y + self.strip_top() as f32;
        self.press = Some(Press { key, from: (x, y), moved: false, pinned, out: false, onto: None, joins: false });
        Ok(())
    }

    pub fn up(&mut self) -> Result<()> {
        if self.size.grip.is_some() {
            return self.let_go_size();
        }
        let Some(press) = self.press.take() else { return Ok(()) };
        if let Some(s) = self.slot(&press.key) {
            s.press(&self.ui, false)?;
        }
        self.glass.glow(&self.ui, None, 0.0)?;
        if press.moved {
            return self.put_down(press);
        }
        self.click(&press.key)
    }

    /// Whether the pointer is on a line.
    fn on_line(&self) -> bool {
        self.press.is_none() && matches!(self.over.and_then(|i| self.slots.get(i)).map(|s| &s.key), Some(Key::Line(_)))
    }

    /// Whether the pointer takes hold of something that resizes the dock.
    pub fn on_grip(&self) -> bool {
        self.size.grip.is_some() || self.size.edge || self.on_line()
    }

    /// Whether that is one of its ends.
    pub fn on_end(&self) -> bool {
        self.size.end != 0.0
    }

    fn pull(&mut self, x: f32, y: f32) -> Result<()> {
        let (far, down) = (self.px(6.0), y + self.strip_top() as f32);
        let Some(press) = &mut self.press else { return Ok(()) };
        if !press.moved {
            if (x - press.from.0).hypot(down - press.from.1) < far || matches!(press.key, Key::Start | Key::Bin | Key::More) {
                return Ok(());
            }
            press.moved = true;
            self.drop_panel();
            self.stop(Timer::Hover);
            self.ui.spring(&self.p, "On", 0.0, CALM)?;
            self.glass.glow(&self.ui, None, 0.0)?;
            self.say(None, "")?;
        }
        let Some(press) = &mut self.press else { return Ok(()) };
        let up = (self.layout.top + self.layout.high / 2.0 - y).max(0.0);
        let out = up > OUT * self.ui.scale && press.pinned;
        let (key, pinned) = (press.key.clone(), press.pinned);
        let changed = std::mem::replace(&mut press.out, out) != out;
        let Some(slot) = self.slot(&key) else { return Ok(()) };
        slot.drag(&self.ui, x, up, if out { 0.45 } else { 1.0 })?;
        if changed {
            self.say(Some(&key).filter(|_| out), if out { "Remove" } else { "" })?;
        }
        if out {
            self.hold_onto(None)?;
            return Ok(());
        }
        let to = self.onto(&key, x);
        if self.hold_onto(to)? {
            return Ok(());
        }
        // How many of those that stay are before it, and where they end.
        let others: Vec<_> = self.slots.iter().filter(|s| s.key != key && self.app(&s.key).is_some_and(|a| a.pinned)).map(|s| (s.at, &s.key)).collect();
        let end = others.last().map_or(self.layout.left + self.layout.pitch * 2.5, |l| l.0 + self.layout.pitch * 0.5);
        let place = others.iter().filter(|a| a.0 < x).count();
        // Some of those that are kept may be away, and count as well.
        let pins: Vec<Key> = self.pins().iter().map(|p| Key::App(p.id.to_lowercase())).filter(|k| *k != key).collect();
        let whole = |i: usize| others.get(i).and_then(|o| pins.iter().position(|k| k == o.1));
        let place = whole(place).or(place.checked_sub(1).and_then(whole).map(|i| i + 1)).unwrap_or(0);
        self.keep(&key, (pinned || x < end).then_some(place))
    }

    /// Keeps an app in the dock at a place among those kept, or no longer.
    fn keep(&mut self, key: &Key, place: Option<usize>) -> Result<()> {
        let mut pins = self.pins().to_vec();
        let now = pins.iter().position(|p| Key::App(p.id.to_lowercase()) == *key);
        if now == place {
            return Ok(());
        }
        let Some(a) = self.app(key) else { return Ok(()) };
        let new = together::pin(a);
        let pin = now.map(|i| pins.remove(i)).unwrap_or(new);
        if let Some(to) = place {
            pins.insert(to.min(pins.len()), pin);
        }
        self.config.pins = Some(pins);
        self.merge();
        self.relayout(true)
    }

    fn put_down(&mut self, press: Press) -> Result<()> {
        if press.out {
            self.remove(&press.key)?;
        }
        self.stop(Timer::Hold);
        if let (true, Some(to)) = (press.joins, &press.onto) {
            if let Some(s) = self.slot(to) {
                s.press(&self.ui, false)?;
            }
            self.say(None, "")?;
            self.join(&press.key, to)?;
        }
        if let Some(i) = self.slots.iter().position(|s| s.key == press.key) {
            self.slots[i].drop(&self.ui)?;
        }
        self.config.save();
        if self.inside.is_some() {
            self.ui.spring(&self.p, "On", 1.0, CALM)?;
        }
        self.fit_input();
        // The pointer may have ended up anywhere.
        let at = stage::pointer();
        self.over = None;
        self.over_dock(at)
    }

    fn remove(&mut self, key: &Key) -> Result<()> {
        let Some(i) = self.pins().iter().position(|p| Key::App(p.id.to_lowercase()) == *key) else { return Ok(()) };
        let pin = self.pins()[i].clone();
        let name = self.app(key).map_or(pin.name.clone(), |a| a.name.clone());
        link::alert(&format!("{name} removed"), "Click to undo", "trash", Some("undo"));
        self.undo = Some((i, pin));
        self.keep(key, None)?;
        self.config.save();
        Ok(())
    }

    /// A dock on another screen changed what is kept.
    fn told_pins(&mut self) -> Result<()> {
        let pins = Config::load().pins;
        if pins == self.config.pins {
            return Ok(());
        }
        self.config.pins = pins;
        self.undo = None;
        if !stage::beside() {
            others::tell_pins();
        }
        if !self.ready {
            return Ok(());
        }
        self.merge();
        self.renew_groups();
        self.relayout(true)?;
        self.dress()
    }

    fn undo(&mut self) -> Result<()> {
        let Some((i, pin)) = self.undo.take() else { return Ok(()) };
        let mut pins = self.pins().to_vec();
        if !pins.iter().any(|p| alike(&p.id, &pin.id)) {
            pins.insert(i.min(pins.len()), pin);
            self.config.pins = Some(pins);
            self.config.save();
            self.merge();
            self.relayout(true)?;
        }
        Ok(())
    }

    // ---- What clicks do ----

    fn click(&mut self, key: &Key) -> Result<()> {
        // Whoever clicks no longer waits for pictures.
        self.stop(Timer::Hover);
        let grid = |p: &&Panel| p.key == Key::More || p.key == *key && matches!(p.kind, Kind::Grid(_));
        let open = self.panel.as_ref().filter(grid).is_some();
        let began = self.panel.as_ref().is_some_and(|p| matches!(&p.kind, Kind::Search(s) if s.start.is_some()));
        self.quick.folder = None;
        self.drop_panel();
        self.closed();
        match key {
            Key::Start if !began => return self.begin_with(),
            Key::Bin => self.open("shell:RecycleBinFolder", ""),
            Key::More if !open => return self.show_gone(),
            Key::Line(_) | Key::Search | Key::More | Key::Start => {}
            Key::App(_) => {
                let Some(a) = self.app(key) else { return Ok(()) };
                if group::folder(&a.id).is_some() || group::is_group(&a.id) {
                    if open {
                        return Ok(());
                    }
                    if group::is_group(&a.id) {
                        return self.show_group(key);
                    }
                    self.show_folder(key);
                    return Ok(());
                }
                let windows = a.windows.clone();
                match windows[..] {
                    [] => return self.launch(key),
                    [one] if self.front == Some(one) && !unsafe { IsIconic(one) }.as_bool() => self.lower(one),
                    [one] => self.bring(one),
                    // One of several: whoever has pictures picks there.
                    _ if self.config.previews && self.pictures_of(key)? => {}
                    ref all => {
                        let next = if self.front == Some(all[0]) { all[all.len() - 1] } else { all[0] };
                        self.bring(next);
                    }
                }
            }
        }
        Ok(())
    }

    /// A new window of the app.
    pub fn middle(&mut self, at: (i32, i32)) -> Result<()> {
        let (x, _) = self.here(at);
        let Some(key) = self.layout.hit(x).and_then(|i| self.slots.get(i)).map(|s| s.key.clone()) else { return Ok(()) };
        self.close_panel();
        self.launch(&key)
    }

    fn launch(&mut self, key: &Key) -> Result<()> {
        let Some(a) = self.app(key) else { return Ok(()) };
        if group::is_group(&a.id) {
            return Ok(());
        }
        let ask = json!({ "do": "open", "id": group::path(&a.id), "run": a.run, "exe": a.exe, "name": a.name });
        let waits = a.windows.is_empty() && group::folder(&a.id).is_none();
        self.send_open(ask);
        if waits {
            self.starting.insert(key.clone(), 0);
            self.jump()?;
        }
        Ok(())
    }

    fn open(&mut self, id: &str, name: &str) {
        self.send_open(json!({ "do": "open", "id": id, "name": name }));
    }

    fn send_open(&mut self, ask: Value) {
        self.ask(ask);
        // Only who was just clicked may bring something to the front.
        if let Some(pid) = self.helper.id() {
            let _ = unsafe { AllowSetForegroundWindow(pid) };
        }
    }

    /// Those that start jump until their window is there, but not forever.
    fn jump(&mut self) -> Result<()> {
        for n in self.starting.values_mut() {
            *n += 1;
        }
        self.starting.retain(|_, n| *n <= 12);
        for key in self.starting.keys() {
            let holder = self.app(key).and_then(|a| a.group.as_ref()).unwrap_or(key);
            if let Some(s) = self.slot(holder) {
                s.bounce(&self.ui, self.px(22.0), 660)?;
            }
        }
        if self.starting.is_empty() { self.stop(Timer::Bounce) } else { self.start(Timer::Bounce, 700) }
        Ok(())
    }

    /// A second press closes what the first one opened.
    fn shortcut(&mut self, which: Shortcut) -> Result<()> {
        match which {
            Shortcut::Quick => self.quick(),
            Shortcut::Start => self.begin_with(),
            Shortcut::Day => self.day(),
            Shortcut::Show => self.call(CALLS),
            Shortcut::Menu => {
                self.call(CALLS)?;
                let open = self.panel.as_ref().is_some_and(|p| p.key == Key::Start);
                self.close_panel();
                if open { Ok(()) } else { self.raise(Kind::Menu(begin_rows()), Key::Start) }
            }
        }
    }

    // ---- What opens above it ----

    fn anchor(&self, key: &Key) -> (f32, f32) {
        let side = self.side();
        let x = match key {
            // The status items, and the language among them.
            Key::Line(9) => (side.left + side.right) as f32 / 2.0,
            Key::Line(7) => side.left as f32 + self.px(self.capsule.middle(Part::Hidden)),
            Key::Line(8) => side.left as f32 + self.px(self.capsule.middle(Part::Language)),
            Key::Line(10) => side.left as f32 + self.px(self.capsule.middle(Part::Clock)),
            _ => self.slot(key).map_or(self.screen.0 as f32 / 2.0, |s| s.at),
        };
        (x, self.strip_top() as f32 + self.layout.top - self.px(ABOVE))
    }

    fn raise(&mut self, kind: Kind, key: Key) -> Result<()> {
        let at = self.anchor(&key);
        self.raise_at(kind, key, at)
    }

    /// The same, with its lower end at a place on the screen.
    fn raise_at(&mut self, kind: Kind, key: Key, mut at: (f32, f32)) -> Result<()> {
        if let (Kind::Shots(_), Some(_)) = (&kind, self.over) {
            // Above the icon, which is large at the moment.
            at.1 -= self.layout.icon * (self.layout.wave.most - 1.0) - self.px(6.0);
        }
        let early = self.quick.early.take();
        self.drop_panel();
        self.say(None, "")?;
        let panel = Panel::open(&self.ui, kind, key, at)?;
        let space = panel.space();
        let early = early.filter(|s| stage::around(&s.area, &space));
        // For as long as it is open, as something may move behind it.
        self.behind.1.watch(Some(panel.space()), !self.look.solid);
        let typing = matches!(panel.kind, Kind::Search(_));
        self.panel = Some(panel);
        if typing {
            // Whoever types at once does not lose the first letters.
            self.hear();
        }
        if self.look.flat() {
            self.behind.1.watch(None, false);
            return self.see_panel(None);
        }
        if early.is_some() {
            return self.see_panel(early);
        }
        // Rather plain glass for a moment than a wait that can be felt.
        self.start(Timer::Panel, 110);
        Ok(())
    }

    /// The panel is on the screen now.
    fn opened(&mut self) -> Result<()> {
        self.start(Timer::Light, 900);
        if let Some(b) = &mut self.quick.board {
            b.before = Some(take_keys(b.window));
            let grown = b.grown();
            return self.capsule.glass.root.SetIsVisible(self.config.status && !grown);
        }
        let Some(p) = &mut self.panel else { return Ok(()) };
        if let Kind::Shots(_) = p.kind {
            self.away = 0;
            self.start(Timer::Away, 100);
        } else {
            self.hear();
        }
        Ok(())
    }

    /// The panel gets the keyboard.
    fn hear(&mut self) {
        if let Some(p) = self.panel.as_mut().filter(|p| p.before.is_none()) {
            p.before = Some(take_keys(p.window));
        }
    }

    fn close_panel(&mut self) {
        let own = self.panel.as_ref().map(|p| (p.window, p.before));
        let Some((window, before)) = own.or(self.quick.board.as_ref().map(|b| (b.window, b.before))) else { return };
        let mine = unsafe { GetForegroundWindow() } == window;
        self.drop_panel();
        self.closed();
        // Whoever had the keyboard gets it back, unless the user went elsewhere.
        if let (true, Some(b)) = (mine, before) {
            let _ = unsafe { SetForegroundWindow(b) };
        }
    }

    fn closed(&mut self) {
        self.away_soon();
        self.helper.hold = false;
        self.start(Timer::Rest, 2000);
        self.start(Timer::Light, 700);
        self.stop(Timer::Away);
        self.stop(Timer::Panel);
        self.behind.1.watch(None, false);
    }

    /// The user went to another window.
    pub fn turned_away(&mut self) {
        let panel = self.panel.as_ref().is_some_and(|p| p.shown && p.before.is_some());
        if panel || self.quick.board.as_ref().is_some_and(|b| b.shown_yet && b.before.is_some()) {
            self.drop_panel();
            self.closed();
            self.let_go();
        }
    }

    fn pictures_of(&mut self, key: &Key) -> Result<bool> {
        let Some(a) = self.app(key) else { return Ok(false) };
        let all: Vec<(HWND, String, f32)> = a.windows.iter().map(|w| (*w, desk::title(*w), panel::wide(*w))).collect();
        let whole = all.iter().map(|a| a.2 + 12.0).sum::<f32>();
        if all.is_empty() {
            return Ok(false);
        }
        if whole > self.screen.0 as f32 / self.ui.scale - 40.0 {
            // Too many for pictures, but their names still fit.
            let rows = all.iter().take(24).map(|(w, title, _)| row(title, '\u{e737}', Act::Front(*w))).collect();
            self.raise(Kind::Menu(rows), key.clone())?;
        } else {
            self.raise(Kind::Shots(all), key.clone())?;
        }
        Ok(true)
    }

    /// The pointer stayed on an icon.
    fn linger(&mut self) -> Result<()> {
        let Some(key) = self.over.and_then(|i| self.slots.get(i)).map(|s| s.key.clone()) else { return Ok(()) };
        if self.press.is_none() && self.panel.is_none() && self.quick.board.is_none() {
            self.pictures_of(&key)?;
        }
        Ok(())
    }

    /// Pictures that are open change with the icon under the pointer.
    fn follow_pictures(&mut self) -> Result<()> {
        let Some(Kind::Shots(_)) = self.panel.as_ref().map(|p| &p.kind) else { return Ok(()) };
        let Some(key) = self.over.and_then(|i| self.slots.get(i)).map(|s| s.key.clone()) else { return Ok(()) };
        if self.panel.as_ref().is_some_and(|p| p.key == key) {
            return Ok(());
        }
        if !self.pictures_of(&key)? {
            self.close_panel();
            self.name_it()?;
        }
        Ok(())
    }

    /// Closes the pictures once the pointer is neither there nor on their icon.
    fn stray(&mut self) -> Result<()> {
        let Some(p) = &self.panel else {
            self.stop(Timer::Away);
            return Ok(());
        };
        let at = stage::pointer();
        let icon = self.over.and_then(|i| self.slots.get(i)).is_some_and(|s| s.key == p.key);
        // The way from one to the other counts as well.
        let near = RECT { bottom: self.strip_top() + self.layout.top as i32, ..p.area };
        self.away = if icon || stage::inside(&near, at) { 0 } else { self.away + 1 };
        if self.away >= 3 {
            self.close_panel();
            self.let_go();
        }
        Ok(())
    }

    pub fn menu(&mut self, at: (i32, i32), side: bool) -> Result<()> {
        self.close_panel();
        self.stop(Timer::Hover);
        let config = self.config.clone();
        let mine = || {
            let turn = |text, sign, what, on| panel::Row { on, ..row(text, sign, Act::Turn(what, !on)) };
            let mut hide = row("Hide the dock", '\u{ed1a}', Act::Hide);
            hide.apart = true;
            // Only where there is another one.
            let several = stage::beside() || !stage::others().is_empty();
            let every = several.then(|| turn("Dock on every screen", '\u{e7f4}', "screens", config.screens));
            let mut first = turn("Sound of each app", '\u{e767}', "voices", config.voices);
            first.apart = side;
            let mut last = row("Dock settings", '\u{e713}', Act::Settings);
            last.apart = true;
            vec![first, turn("AI status", '\u{e99a}', "jobs", config.jobs), turn("Folders and groups", '\u{e8b7}', "groups", config.groups)].into_iter().chain(every).chain([last, hide, row("Turn off", '\u{e7e8}', Act::Quit)]).collect::<Vec<_>>()
        };
        if side && self.part == Some(Part::Language) {
            return self.tongues();
        }
        if side {
            let rows = [vec![
                row("Task Manager", '\u{e9d9}', Act::Open("taskmgr.exe".into())),
                row("Windows quick settings", '\u{f8a5}', Act::Quick),
                row("Windows notifications", '\u{ea8f}', Act::News),
                row("Date and time", '\u{e787}', Act::Open("ms-settings:dateandtime".into())),
            ], mine()].concat();
            self.raise(Kind::Menu(rows), Key::Line(9))?;
            return Ok(());
        }
        let (x, _) = self.here(at);
        let Some(key) = self.layout.hit(x).and_then(|i| self.slots.get(i)).map(|s| s.key.clone()) else { return Ok(()) };
        let rows = match &key {
            Key::Start => begin_rows(),
            Key::Bin => vec![
                row("Open", '\u{e8a7}', Act::Open("shell:RecycleBinFolder".into())),
                row("Empty Recycle Bin", '\u{e74d}', Act::Empty),
            ],
            Key::Search | Key::Line(_) => mine(),
            Key::More => [vec![row("Show all apps", '\u{e740}', Act::Unfold)], mine()].concat(),
            Key::App(_) => {
                let Some(a) = self.app(&key) else { return Ok(()) };
                if group::is_group(&a.id) {
                    let rows = self.rows_of_group(&key);
                    return self.raise(Kind::Menu(rows), key);
                }
                if group::folder(&a.id).is_some() {
                    let rows = vec![row("Open folder", '\u{e838}', Act::New), row("Remove from dock", '\u{e77a}', Act::Keep)];
                    return self.raise(Kind::Menu(rows), key);
                }
                let mut rows: Vec<_> = a.windows.iter().take(12).map(|w| row(&desk::title(*w), '\u{e737}', Act::Front(*w))).collect();
                let from = rows.len();
                rows.push(row(if a.windows.is_empty() { "Open" } else { "New window" }, '\u{e8a7}', Act::New));
                rows.push(if a.pinned { row("Remove from dock", '\u{e77a}', Act::Keep) } else { row("Keep in dock", '\u{e718}', Act::Keep) });
                if let Some(v) = voice(&self.voices, a) {
                    rows.push(if v.muted { row("Unmute", '\u{e767}', Act::Mute(false)) } else { row("Mute", '\u{e74f}', Act::Mute(true)) });
                }
                if from > 0 {
                    rows[from].apart = true;
                    let mut close = row(if from == 1 { "Close window" } else { "Close all windows" }, '\u{e8bb}', Act::CloseAll);
                    close.apart = true;
                    rows.push(close);
                    // Without Explorer there is no desktop.
                    if !alike(&a.id, desk::EXPLORER) {
                        rows.push(row("End app", '\u{e74d}', Act::End));
                    }
                }
                rows
            }
        };
        self.raise(Kind::Menu(rows), key)
    }

    fn act(&mut self, act: Act, key: &Key) -> Result<()> {
        if act == Act::Settings {
            // The window of Skylight may only come to the front if whoever is there
            // lets it.
            let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        }
        self.close_panel();
        let windows = self.app(key).map(|a| a.windows.clone()).unwrap_or_default();
        match act {
            Act::Front(w) => self.bring(w),
            Act::New => return self.launch(key),
            Act::App(id) => {
                let key = Key::App(id.to_lowercase());
                match self.app(&key).and_then(|a| a.windows.first().copied()) {
                    Some(w) => self.bring(w),
                    None => {
                        self.launch(&key)?;
                        // It comes out to show that it starts.
                        self.relayout(true)?;
                        return self.dress();
                    }
                }
            }
            Act::Unfold => {
                self.config.apps = 0;
                self.size.unsaved = true;
                return self.stretch();
            }
            Act::Keep => {
                if self.app(key).is_some_and(|a| a.pinned) {
                    return self.remove(key);
                }
                let end = self.pins().len();
                self.keep(key, Some(end))?;
                self.config.save();
            }
            Act::CloseAll => windows.iter().for_each(|w| desk::close(*w)),
            Act::TakeOut(id) => {
                let mut pins = self.pins().to_vec();
                group::take(&mut pins, &id);
                return self.repin(pins);
            }
            Act::Split => {
                let Some(id) = self.app(key).map(|a| a.id.clone()) else { return Ok(()) };
                let mut pins = self.pins().to_vec();
                group::split(&mut pins, &id);
                return self.repin(pins);
            }
            Act::Tray(name, nth) => self.press_tray(&name, nth, false),
            Act::Turn(what, on) => Config::turn(what, on),
            Act::Mute(on) => {
                if let Some(exe) = self.app(key).and_then(|a| voice(&self.voices, a)).map(|v| v.exe.clone()) {
                    voices::mute(&exe, on);
                }
            }
            Act::End => windows.iter().for_each(|w| desk::end(*w)),
            Act::Empty => self.ask(json!({ "do": "empty" })),
            Act::Admin(id) => self.send_open(json!({ "do": "admin", "id": id })),
            Act::Find => return self.search(),
            Act::Run => desk::press(&[VK_LWIN, VK_R]),
            Act::Desktop => desk::press(&[VK_LWIN, VK_D]),
            Act::Quick => desk::press(&[VK_LWIN, VK_A]),
            Act::Start => desk::press(&[VK_LWIN]),
            Act::News => desk::press(&[VK_LWIN, VK_N]),
            Act::Pin(id, name) => self.ask(json!({ "do": "pin", "id": id, "name": name })),
            Act::More => return self.raise(Kind::Menu(power::leave()), key.clone()),
            Act::Power(how) => how.go(),
            Act::Tongue(to) => return self.speak_in(to),
            Act::Settings => link::ask(json!({ "ask": "settings" })),
            Act::Open(id) => self.open(&id, ""),
            Act::Hide => self.put_aside(true)?,
            // Skylight switches the plugin off, and hangs up.
            Act::Quit => link::ask(json!({ "ask": "off" })),
        }
        Ok(())
    }

    /// Hides the dock, and brings the taskbar back for as long.
    pub fn put_aside(&mut self, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.aside, on) == on {
            return Ok(());
        }
        if on {
            self.windows.part();
            bar::restore();
            self.present();
            link::alert("Dock hidden", "Click to bring it back", "alert", Some("show"));
            return Ok(());
        }
        self.windows.join();
        self.size.held = None;
        self.settle()?;
        self.present();
        Ok(())
    }

    pub fn over_panel(&mut self) -> Result<()> {
        if let Some(b) = &mut self.quick.board {
            stage::watch_leave(b.window);
            let does = b.over(&self.ui, Some(stage::pointer()))?;
            return self.does(does);
        }
        let Some(p) = &mut self.panel else { return Ok(()) };
        let at = stage::pointer();
        stage::watch_leave(p.window);
        p.over(&self.ui, Some(at))?;
        let to = match p.hit(at) { Some(Hit::Row(i) | Hit::Close(i)) => Some(i), _ => None };
        if p.moves() > 0 {
            return Ok(());
        }
        // What the keys picked stays while the pointer is on nothing.
        if to.is_some() || matches!(p.kind, Kind::Shots(_)) {
            p.select(&self.ui, to)?;
        }
        Ok(())
    }

    pub fn left_panel(&mut self) -> Result<()> {
        if let Some(b) = &mut self.quick.board {
            return b.over(&self.ui, None).map(|_| ());
        }
        self.panel.as_mut().map_or(Ok(()), |p| p.over(&self.ui, None))
    }

    /// True if it has to hear of the pointer until it is let go.
    pub fn down_panel(&mut self) -> Result<bool> {
        if let Some(b) = &mut self.quick.board {
            let (held, does) = b.down(&self.ui, stage::pointer())?;
            if b.long() {
                self.start(Timer::Long, 480);
            }
            self.does(does)?;
            return Ok(held);
        }
        self.panel.as_mut().map_or(Ok(false), |p| p.down(&self.ui, stage::pointer()))
    }

    /// The other button is for icons that have a menu of their own.
    pub fn menu_panel(&mut self) -> Result<()> {
        let Some(p) = &self.panel else { return Ok(()) };
        if let (Some(Hit::Row(i)), Kind::Search(s)) = (p.hit(stage::pointer()), &p.kind) {
            return if s.resting() { self.menu_start(i) } else { Ok(()) };
        }
        if let (Some(Hit::Row(i)), Kind::Grid(rows)) = (p.hit(stage::pointer()), &p.kind) {
            if let Act::Tray(name, nth) = rows[i].act.clone() {
                self.close_panel();
                self.press_tray(&name, nth, true);
            }
        }
        Ok(())
    }

    pub fn click_panel(&mut self, middle: bool) -> Result<()> {
        if let Some(b) = &mut self.quick.board {
            let at = stage::pointer();
            if b.holding() {
                let does = b.up(&self.ui, at)?;
                self.does(does)?;
                return self.over_panel();
            }
            // Between the tiles is the desktop.
            if !b.holds(at) {
                self.close_panel();
            }
            return Ok(());
        }
        let Some(p) = &mut self.panel else { return Ok(()) };
        if let Some((to, counts)) = p.up(&self.ui, stage::pointer())? {
            return if counts { self.only(to) } else { Ok(()) };
        }
        let hit = p.hit(stage::pointer());
        let key = p.key.clone();
        match (hit, &p.kind) {
            (None, _) => self.close_panel(),
            (Some(Hit::Close(i)), Kind::Shots(all)) | (Some(Hit::Row(i)), Kind::Shots(all)) if middle || matches!(hit, Some(Hit::Close(_))) => {
                let window = all[i].0;
                let others = p.drop_window(window);
                desk::close(window);
                if !others {
                    self.close_panel();
                    return Ok(());
                }
                if let Some(a) = self.app_mut(&key) {
                    a.windows.retain(|w| *w != window);
                }
                self.pictures_of(&key)?;
            }
            (Some(Hit::Row(i)), Kind::Shots(all)) => {
                let window = all[i].0;
                self.act(Act::Front(window), &key)?;
            }
            (Some(Hit::Row(i)), Kind::Menu(rows) | Kind::Grid(rows)) => {
                let act = rows[i].act.clone();
                self.act(act, &key)?;
            }
            (Some(Hit::Row(i)), Kind::Search(s)) => if s.resting() { self.pick_start(i)? } else { self.pick(i, false)? },
            (Some(Hit::Row(i)), Kind::Day(_)) => self.pick_day(i, middle)?,
            (Some(Hit::Inside), Kind::Day(_)) => self.pick_nothing(),
            (Some(Hit::Close(i)), Kind::Day(_)) => self.pick_day(i, true)?,
            _ => {}
        }
        Ok(())
    }

    // ---- The search ----

    pub fn search(&mut self) -> Result<()> {
        if self.panel.as_ref().is_some_and(|p| matches!(p.kind, Kind::Search(_))) {
            self.close_panel();
            return Ok(());
        }
        self.close_panel();
        // The pictures went with the last search, so they are needed again.
        self.asked.retain(|a| !a.starts_with("find:"));
        // Ready by the time that something is typed.
        self.helper.hold = true;
        self.asking = Default::default();
        self.ask(json!({ "do": "apps", "text": "", "n": 0 }));
        self.raise(Kind::Search(Search::default()), Key::Search)
    }

    pub fn typed(&mut self, c: char) -> Result<()> {
        if self.typed_key(c)? {
            return Ok(());
        }
        if let Some(b) = self.quick.board.as_mut().filter(|_| !c.is_control()) {
            return b.typed(&self.ui, Some(c)).map(|_| ());
        }
        let Some(p) = self.panel.as_mut().filter(|_| !c.is_control()) else { return Ok(()) };
        p.edit(&self.ui, |text, at| {
            text.insert((*at).min(text.len()), c);
            *at += 1;
        })?;
        self.find()
    }

    /// True if the key was used.
    pub fn key(&mut self, key: VIRTUAL_KEY, ctrl: bool) -> Result<bool> {
        if self.quick.board.is_some() {
            return self.key_board(key, ctrl);
        }
        let Some(p) = &mut self.panel else { return Ok(false) };
        let searching = matches!(p.kind, Kind::Search(_));
        match key {
            VK_ESCAPE => self.close_panel(),
            VK_DOWN if p.walk(&self.ui, (0, 1))? => {}
            VK_UP if p.walk(&self.ui, (0, -1))? => {}
            VK_LEFT if p.walk(&self.ui, (-1, 0))? => {}
            VK_RIGHT if p.walk(&self.ui, (1, 0))? => {}
            VK_DOWN => p.step(&self.ui, 1)?,
            VK_UP => p.step(&self.ui, -1)?,
            VK_TAB if searching => {
                let Kind::Search(s) = &p.kind else { return Ok(false) };
                let to = s.only.next();
                // The last one leads back to all of them.
                let to = if to == Only::All { s.only } else { to };
                p.tap(&self.ui, to)?;
                self.only(to)?;
            }
            VK_RETURN => {
                let (sel, own) = (p.sel, p.key.clone());
                if let (Some(i), Kind::Menu(rows) | Kind::Grid(rows)) = (sel, &p.kind) {
                    let act = rows[i].act.clone();
                    self.act(act, &own)?;
                } else if let (Some(i), Kind::Day(_)) = (sel, &p.kind) {
                    self.pick_day(i, false)?;
                } else if let (Some(i), true) = (sel, matches!(&p.kind, Kind::Search(s) if s.resting())) {
                    self.pick_start(i)?;
                } else if let (Some(i), true) = (sel, searching) {
                    self.pick(i, ctrl)?;
                }
            }
            VK_BACK if searching => {
                p.edit(&self.ui, |text, at| {
                    let from = if ctrl { word_before(text, *at) } else { at.saturating_sub(1) };
                    text.drain(from..*at);
                    *at = from;
                })?;
                self.find()?;
            }
            VK_DELETE if matches!(p.kind, Kind::Day(_)) => {
                if let Some(i) = p.sel {
                    self.pick_day(i, true)?;
                }
            }
            VK_DELETE if searching => {
                p.edit(&self.ui, |text, at| if *at < text.len() { text.remove(*at); })?;
                self.find()?;
            }
            VK_LEFT if searching => p.edit(&self.ui, |text, at| *at = if ctrl { word_before(text, *at) } else { at.saturating_sub(1) })?,
            VK_RIGHT if searching => p.edit(&self.ui, |_, at| *at += 1)?,
            VK_HOME if searching => p.edit(&self.ui, |_, at| *at = 0)?,
            VK_END if searching => p.edit(&self.ui, |text, at| *at = text.len())?,
            VK_V if searching && ctrl => {
                let pasted = crate::clip::read(p.window).unwrap_or_default();
                p.edit(&self.ui, |text, at| {
                    let new: Vec<char> = pasted.chars().filter(|c| !c.is_control()).take(200).collect();
                    let n = new.len();
                    text.splice(*at..*at, new);
                    *at += n;
                })?;
                self.find()?;
            }
            _ => {
                // A letter picks its row in a menu.
                let Kind::Menu(rows) = &p.kind else { return Ok(false) };
                let row = rows.iter().find(|r| r.letter.is_some_and(|l| l as u16 == key.0) && !ctrl);
                let Some(act) = row.map(|r| r.act.clone()) else { return Ok(false) };
                let own = p.key.clone();
                self.act(act, &own)?;
            }
        }
        Ok(true)
    }

    /// Shows only one kind of what is found.
    fn only(&mut self, to: Only) -> Result<()> {
        let Some(p) = &mut self.panel else { return Ok(()) };
        p.only(&self.ui, to)?;
        self.faces()
    }

    /// Asks for what is typed now, unless an answer is still on its way.
    fn find(&mut self) -> Result<()> {
        let Some(typed) = self.panel.as_ref().and_then(Panel::typed) else { return Ok(()) };
        if typed.trim().is_empty() {
            self.asking.2.clear();
            return self.panel.as_mut().map_or(Ok(()), |p| p.clear(&self.ui));
        }
        if !self.asking.1 && self.asking.2 != typed {
            self.asking = (self.asking.0 + 1, true, typed.clone());
            self.ask(json!({ "do": "apps", "text": typed, "n": self.asking.0 }));
        }
        Ok(())
    }

    fn told_found(&mut self, v: &Value) -> Result<()> {
        if v["n"].as_u64() != Some(self.asking.0) || self.asking.0 == 0 {
            return Ok(());
        }
        let Some(p) = &mut self.panel else { return Ok(()) };
        let typed = p.typed().unwrap_or_default();
        let apps = v["more"].as_bool() == Some(true);
        if !typed.trim().is_empty() {
            p.found(&self.ui, &v["found"], !apps)?;
            self.faces()?;
        }
        // Files take longer, so they only follow once the typing rests.
        self.asking.1 = false;
        if typed != self.asking.2 {
            return self.find();
        }
        if apps {
            // Whoever does sums does not look for files.
            if crate::search::sum(&typed).is_some() {
                return Ok(());
            }
            self.asking.1 = true;
            self.ask(json!({ "do": "find", "text": typed, "n": self.asking.0 }));
        }
        Ok(())
    }

    /// Asks for the pictures that what was found still needs.
    fn faces(&mut self) -> Result<()> {
        self.start(Timer::Light, 900);
        let bare = self.panel.as_ref().map(Panel::bare).unwrap_or_default();
        let new: Vec<String> = bare.into_iter().map(|f| f.id).filter(|id| self.asked.insert(format!("find:{id}"))).collect();
        if !new.is_empty() {
            let side = self.px(panel::search::LARGE) as u32;
            self.ask(json!({ "do": "faces", "ids": new, "side": side }));
        }
        Ok(())
    }

    /// Opens what was found. With `place`, the folder that it is in.
    fn pick(&mut self, i: usize, place: bool) -> Result<()> {
        let Some(p) = &self.panel else { return Ok(()) };
        let Kind::Search(s) = &p.kind else { return Ok(()) };
        let Some(f) = s.found.get(i).cloned() else { return Ok(()) };
        let (typed, window) = (p.typed().unwrap_or_default(), p.window);
        if f.kind == "sum" {
            crate::clip::copy(window, &f.id);
        }
        self.close_panel();
        match f.kind.as_str() {
            "sum" => {}
            "more" => self.open(&format!("search-ms:query={}", escape(&typed)), "File Explorer"),
            // Only now does anything typed leave the computer.
            "web" => self.open(&format!("https://www.google.com/search?q={}", escape(&typed)), "Browser"),
            "file" if place => self.open(f.id.rsplit_once('\\').map_or("", |p| p.0), &f.name),
            _ => self.open(&f.id, &f.name),
        }
        Ok(())
    }

    // ---- Files that are dropped ----

    /// Files are over the dock. True if they can be dropped there.
    pub fn haul(&mut self, at: (i32, i32), folders: bool) -> Result<bool> {
        if !std::mem::replace(&mut self.haul, true) {
            self.close_panel();
        }
        self.folders = folders && self.config.groups;
        self.over_dock(at)?;
        let keeps = self.folders && self.beside(self.here(at).0);
        if std::mem::replace(&mut self.keeps, keeps) != keeps {
            self.name_it()?;
        }
        let key = self.over.and_then(|i| self.slots.get(i)).map(|s| &s.key);
        Ok(key.is_some())
    }

    pub fn haul_left(&mut self) -> Result<()> {
        (self.haul, self.keeps) = (false, false);
        self.stop(Timer::Hold);
        self.left()
    }

    pub fn dropped(&mut self, files: Vec<String>) -> Result<()> {
        let key = self.over.and_then(|i| self.slots.get(i)).map(|s| s.key.clone());
        let keeps = self.keeps;
        self.haul_left()?;
        let Some(key) = key.filter(|_| !files.is_empty()) else { return Ok(()) };
        if keeps {
            let mut pins = self.pins().to_vec();
            for new in files.iter().map(|f| group::pin_folder(f)) {
                if !pins.iter().any(|p| alike(&p.id, &new.id)) {
                    pins.push(new);
                }
            }
            return self.repin(pins);
        }
        // A program is for keeping, wherever it lands.
        let program = |f: &String| [".exe", ".lnk"].iter().any(|e| f.to_lowercase().ends_with(e));
        if key != Key::Bin && files.iter().all(program) {
            let mut pins = self.pins().to_vec();
            for f in &files {
                let file = f.rsplit('\\').next().unwrap_or(f);
                if !pins.iter().flat_map(|p| p.holds.iter().chain([p])).any(|p| alike(&p.exe, f) || alike(&p.id, f)) {
                    pins.push(Pin { id: f.clone(), name: file.rsplit_once('.').map_or(file, |n| n.0).into(), exe: f.clone(), ..Default::default() });
                }
            }
            self.config.pins = Some(pins);
            self.config.save();
            self.merge();
            return self.relayout(true);
        }
        match &key {
            Key::Bin => self.ask(json!({ "do": "drop", "files": files })),
            Key::App(_) => {
                let Some(a) = self.app(&key) else { return Ok(()) };
                if group::is_group(&a.id) {
                    return Ok(());
                }
                let ask = match group::folder(&a.id) {
                    Some(to) => json!({ "do": "into", "files": files, "folder": to, "name": a.name }),
                    None => json!({ "do": "drop", "files": files, "id": a.id, "exe": a.exe, "name": a.name }),
                };
                self.send_open(ask);
                if let Some(s) = self.slot(&key) {
                    s.catch(&self.ui)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Everything goes back to how it was before.
    pub fn end(&mut self) {
        self.windows.show(false, false);
        self.windows.part();
        bar::restore();
        self.config.save();
    }
}

fn lines(keys: &[Key]) -> Vec<bool> {
    keys.iter().map(|k| matches!(k, Key::Line(_))).collect()
}

/// Gives a window the keyboard. Who had it before.
/// How an app is heard, if it can be.
fn voice<'a>(all: &'a [Voice], app: &App) -> Option<&'a Voice> {
    all.iter().find(|v| !app.exe.is_empty() && same_program(&app.exe, &v.exe))
}

/// Whether it makes sound now, and that is not muted.
fn heard(all: &[Voice], app: &App) -> Option<bool> {
    voice(all, app).filter(|v| v.on).map(|v| !v.muted && v.level > 0.0)
}

/// What matters most of what AI tools do in any of these windows.
fn job(all: &[(Job, Vec<u32>)], windows: &[HWND]) -> Option<Job> {
    if all.is_empty() {
        return None;
    }
    let of = |w: &HWND| {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(*w, Some(&mut pid)) };
        pid
    };
    let own: Vec<u32> = windows.iter().map(of).collect();
    all.iter().filter(|j| j.1.iter().any(|p| own.contains(p))).map(|j| j.0).max()
}

/// What a right click on Start offers.
fn begin_rows() -> Vec<panel::Row> {
    let mut all = power::start();
    all.push(panel::Row { apart: true, ..row("Start of Windows", '\u{e782}', Act::Start) });
    all
}

fn take_keys(window: HWND) -> HWND {
    unsafe {
        let before = GetForegroundWindow();
        desk::show(window);
        let _ = SetFocus(Some(window));
        before
    }
}

/// The buttons that Windows keeps on its taskbar. Those come first, so all up to
/// the last that is surely one of them.
fn kept(all: &[Button], open: impl Fn(&Button) -> bool) -> Vec<Button> {
    let last = all.iter().rposition(|b| b.sure || !open(b));
    all[..last.map_or(0, |l| l + 1)].to_vec()
}

/// A name without what the taskbar says after it.
fn plain(name: &str) -> &str {
    name.strip_suffix(" pinned").unwrap_or(name)
}

/// The program of an app, if it will still be there after its next update.
fn lasting(exe: &str) -> String {
    if exe.to_lowercase().contains("\\windowsapps\\") { String::new() } else { exe.into() }
}

fn word_before(text: &[char], at: usize) -> usize {
    let end = text[..at].iter().rposition(|c| !c.is_whitespace()).map_or(0, |i| i + 1);
    text[..end].iter().rposition(|c| c.is_whitespace()).map_or(0, |i| i + 1)
}

fn escape(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Whether someone is at the computer.
fn someone() -> bool {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { GetLastInputInfo(&mut last).as_bool() && GetTickCount().wrapping_sub(last.dwTime) < 60_000 }
}

fn animations() -> bool {
    let mut on = BOOL(1);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    on.as_bool()
}

/// The colour that the user picked in Windows, over dark and over bright glass.
fn accent() -> Option<[Rgb; 2]> {
    use windows::Win32::System::Registry::*;
    // From the lightest of eight to the darkest. The fourth is the one that was picked.
    let (mut all, mut size) = ([[0u8; 4]; 8], 32);
    let place = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent");
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, place, w!("AccentPalette"), RRF_RT_REG_BINARY, None, Some(all.as_mut_ptr().cast()), Some(&mut size))
    };
    let one = |c: [u8; 4]| (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    (read.is_ok() && size == 32).then(|| [one(all[1]), one(all[4])])
}

/// Whether Windows may show things that are see-through.
fn see_through() -> bool {
    use windows::Win32::System::Registry::*;
    let (mut v, mut size) = (1u32, 4);
    let place = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, place, w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut size))
    };
    read.is_err() || v != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_timer_is_known() {
        // The last one says how many there are.
        assert!((1..=Timer::Light as usize).all(|n| Timer::from(n).is_some_and(|t| t as usize == n)));
    }

    #[test]
    fn only_what_windows_keeps_is_kept() {
        let b = |id: &str, sure| Button { id: id.into(), sure, ..Default::default() };
        let all = [b("a", false), b("b", false), b("c", true), b("d", false)];
        let names = |open: &[&str]| kept(&all, |b| open.contains(&b.id.as_str())).iter().map(|b| b.id.clone()).collect::<String>();
        assert_eq!(names(&["a", "b", "c", "d"]), "abc");
        assert_eq!(names(&["a", "c"]), "abcd", "one that is closed can only be there because it is kept");
        assert!(kept(&[b("x", false)], |_| true).is_empty());
    }

    #[test]
    fn words_and_addresses() {
        assert_eq!((plain("Google Chrome pinned"), plain("Pinned")), ("Google Chrome", "Pinned"));
        let text: Vec<char> = "one two  ".chars().collect();
        assert_eq!((word_before(&text, 9), word_before(&text, 4), word_before(&text, 0)), (4, 0, 0));
        assert_eq!(escape("a b&ខ"), "a%20b%26%E1%9E%81");
        assert_eq!(lasting("C:\\Program Files\\WindowsApps\\x_1.0\\x.exe"), "");
    }
}
