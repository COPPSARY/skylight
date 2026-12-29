//! Quick settings, as the dock opens and answers them.

use super::*;
use crate::ask::{awake, load::Load, screen::Screen};
use crate::panel::piece::{self, Piece, Tile};
use crate::panel::quick::{line, title, Board, Card, Clock, Ears, Talk, Do, Known, Line, LineKind, List, Slide, Song, COVER, MOST_HIGH as MOST};
use std::time::Duration;

/// What Skylight told about itself.
#[derive(Default)]
pub struct Isle {
    pub timer: Option<Focus>,
    tasks: Option<usize>,
    limit: Option<u32>,
    opens: Vec<(String, bool)>,
    cards: Vec<Card>,
    /// `since` is when it began, since 1970.
    pub call: Option<Talk>,
    ears: Option<Ears>,
}

/// What the dock keeps about quick settings while they are closed: only what was
/// true last, so that they open with it.
#[derive(Default)]
pub struct Quick {
    /// The folder that was clicked, until it is known what is in it.
    pub folder: Option<Key>,
    pub board: Option<Board>,
    /// One that goes back into the capsule.
    pub leaving: Option<Board>,
    /// What is behind its place, seen before it is there.
    pub early: Option<Shot>,
    /// What the pointer is on that opens, and is looked at already.
    ahead: Option<Key>,
    pub known: Known,
    screen: Option<Screen>,
    /// Questions are counted, as an old answer must not undo a new switch.
    asked: u64,
    /// How often the list was asked for since it opened.
    looks: u32,
    /// The song that its picture is there of.
    cover: String,
    pub isle: Isle,
    /// What drawing it needed was let go.
    settled: bool,
    load: Load,
    /// Until when the computer stays on, or for as long as nobody turns that off.
    awake: Option<Option<Instant>>,
    /// What another monitor has to hear, as it is slow to answer.
    shining: Option<(String, f32)>,
}

/// How often it asks again while it is open.
const AGAIN: u32 = 2500;

impl Dock {
    pub fn quick(&mut self) -> Result<()> {
        if self.quick.board.is_some() {
            self.close_panel();
            return Ok(());
        }
        self.close_panel();
        self.call(CALLS)?;
        self.swell_now()?;
        self.say(None, "")?;
        self.quick.screen = Screen::open();
        self.quick.known.hue = self.look.skin.and_then(|s| s.accent()).map(|c| [c; 2]).or_else(accent);
        // Its pictures went with the last one.
        self.quick.cover.clear();
        self.quick.load = Load::default();
        self.quick.settled = false;
        self.quick.known.load = self.quick.load.read();
        self.read_known();
        self.drop_leaving()?;
        let side = self.side();
        let from = side.left as f32 + self.px(self.capsule.middle(Part::Quick));
        // As high as its lowest row, whatever size the dock has.
        let low = self.corner().1;
        let home = RECT { top: low - self.px(capsule::TALL).round() as i32, bottom: low, ..side };
        let form = if self.capsule.form == Form::Large { Form::Large } else { Form::Normal };
        let home = self.config.status.then_some((home, self.capsule.pad, form));
        let board = Board::open(&self.ui, self.quick.known.clone(), self.grid(), self.corner(), from as i32, home)?;
        let early = self.quick.early.take().filter(|s| stage::around(&s.area, &board.area));
        self.behind.1.watch(Some(board.area), !self.look.solid);
        self.quick.board = Some(board);
        self.helper.hold = true;
        self.face_player()?;
        self.ask_quick();
        self.ask_song();
        self.ask(json!({ "do": "near" }));
        if self.quick.isle.ears.is_some() {
            link::ask(json!({ "ask": "ears" }));
        }
        if self.quick.screen.is_none() || unsafe { GetSystemMetrics(SM_CMONITORS) } > 1 {
            self.ask(json!({ "do": "monitors" }));
        }
        // How busy it is takes two looks.
        self.start(Timer::Quick, if self.grid().iter().any(|t| t.piece == Piece::Load) { 600 } else { AGAIN });
        self.ring()?;
        if self.look.flat() {
            // There is nothing to wait for.
            self.behind.1.watch(None, false);
            return self.see_board(None);
        }
        if early.is_some() {
            return self.see_board(early);
        }
        self.start(Timer::Panel, 80);
        Ok(())
    }

    /// Where its lower right corner is: out of the capsule, or above the dock if there
    /// is none.
    fn corner(&self) -> (i32, i32) {
        let side = self.side();
        let above = self.strip_top() + (self.layout.top - self.px(ABOVE)) as i32;
        let low = side.bottom + (self.px(capsule::TALL).round() as i32 - (side.bottom - side.top)) / 2;
        (side.right, if self.config.status { low } else { above })
    }

    /// The pointer is where it opens, or left again. Looking takes longer than a click,
    /// so it starts now, and the glass is there at once.
    pub(super) fn look_ahead(&mut self) {
        let start = self.over.and_then(|i| self.slots.get(i)).is_some_and(|s| s.key == Key::Start);
        let ahead = match self.part { _ if start => Some(Key::Start), Some(Part::Quick) => Some(Key::Line(9)), Some(Part::Clock) => Some(Key::Line(10)), _ => None };
        if self.panel.is_some() || self.quick.board.is_some() || self.haul {
            // It looks at what is open.
            self.quick.ahead = None;
            return;
        }
        if self.quick.ahead == ahead || self.look.flat() {
            return;
        }
        self.quick.early = None;
        let place = ahead.as_ref().map(|key| {
            if *key != Key::Line(9) {
                return self.place_of(key);
            }
            // As high as it can get, as what is known may change until then.
            let place = Board::place(&self.ui, &self.quick.known, &self.grid(), self.corner());
            RECT { top: (place.bottom - self.px(MOST) as i32).max(0), ..place }
        });
        self.quick.ahead = ahead;
        self.behind.1.watch(place, false);
    }

    /// Shows what is behind it, or that nothing is. The first time it comes up.
    pub(super) fn see_board(&mut self, shot: Option<Shot>) -> Result<()> {
        let look = self.look;
        let Some(b) = &mut self.quick.board else { return Ok(()) };
        let first = !b.shown_yet;
        b.see(&self.ui, shot, look)?;
        self.stop(Timer::Panel);
        if first { self.opened() } else { Ok(()) }
    }

    /// The look changed while it is open, as with the colours of what plays.
    pub(super) fn dress_board(&mut self) -> Result<()> {
        let Some(b) = self.quick.board.as_ref().filter(|b| b.shown_yet) else { return Ok(()) };
        let (area, shot) = (b.area, b.behind());
        if self.look.flat() {
            self.behind.1.watch(None, false);
            return self.see_board(None);
        }
        self.behind.1.watch(Some(area), !self.look.solid);
        if shot.is_some() { self.see_board(shot) } else { Ok(()) }
    }

    /// It is the capsule again.
    pub(super) fn drop_leaving(&mut self) -> Result<()> {
        self.stop(Timer::Folded);
        self.quick.leaving = None;
        let taken = self.quick.board.as_ref().is_some_and(Board::grown);
        self.capsule.glass.root.SetIsVisible(self.config.status && !taken)
    }

    /// What the dock knows without asking anyone.
    fn read_known(&mut self) {
        let k = &mut self.quick.known;
        k.screen = self.quick.screen.as_ref().and_then(Screen::read);
        k.sound = status::volume();
        k.left = status::left();
        k.saver = awake::saving();
        k.awake = self.quick.awake.map(|u| u.map(|u| u.saturating_duration_since(Instant::now()).as_secs() as i64));
        k.status = self.status.clone();
        let now = seconds();
        let isle = &self.quick.isle;
        k.timer = isle.timer.map(|f| Clock {
            left: f.seconds(now), length: f.length, running: f.until.is_some_and(|u| u > now), started: f.started(), resting: f.resting,
        });
        (k.tasks, k.limit, k.moments) = (isle.tasks, isle.limit, self.config.moments.on());
        k.cards_there.clone_from(&isle.opens);
        k.cards.clone_from(&isle.cards);
        k.call = isle.call.clone().map(|c| Talk { since: (now - c.since).max(0), ..c });
        k.ears.clone_from(&isle.ears);
        (k.holds, k.no_cards) = (awake::held(), !self.config.now);
        #[cfg(debug_assertions)]
        if let Some(like) = std::env::var("DOCK_LIKE").ok().filter(|_| crate::stage::trying()) {
            // What this computer is not like right now.
            if like.contains("low") {
                (k.status.battery, k.left) = (Some((14, false)), Some(35));
            }
            if like.contains("still") {
                k.song = None;
            }
            k.holds |= like.contains("holds");
        }
    }

    /// The pieces of the control center, as the user has them.
    fn grid(&self) -> Vec<Tile> {
        self.config.grid.clone().unwrap_or_else(piece::first)
    }

    /// Something that Skylight told about itself.
    pub(super) fn told_isle(&mut self, about: &str, is: &Value) -> Result<()> {
        let isle = &mut self.quick.isle;
        match about {
            "tasks" => isle.tasks = is.as_u64().map(|n| n as usize),
            "limit" => isle.limit = is.as_u64().map(|n| n.min(100) as u32),
            "opens" => isle.opens = is.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.as_bool().unwrap_or(false))).collect(),
            "call" => {
                isle.call = is["name"].as_str().map(|name| Talk {
                    name: name.into(), since: is["since"].as_i64().unwrap_or_default(),
                    pids: is["pids"].as_array().into_iter().flatten().filter_map(|p| p.as_u64().map(|p| p as u32)).collect(),
                });
                self.ring()?;
            }
            "ears" => {
                let level = |what: &str| is[what].as_u64().map(|l| l.min(100) as u8);
                isle.ears = is["name"].as_str().map(|name| Ears { name: name.into(), left: level("left"), right: level("right"), case: level("case"), whole: level("whole") });
            }
            "cards" => {
                let text = |v: &Value, what: &str| v[what].as_str().unwrap_or_default().to_string();
                isle.cards = is.as_array().into_iter().flatten().map(|c| Card {
                    id: text(c, "id"), name: text(c, "name"), title: text(c, "title"), text: text(c, "text"),
                    part: c["part"].as_f64().map(|p| p.clamp(0.0, 1.0) as f32),
                    actions: c["actions"].as_array().into_iter().flatten().map(|a| (text(a, "id"), text(a, "label"))).filter(|a| !a.0.is_empty()).collect(),
                }).filter(|c| !c.id.is_empty()).collect();
            }
            _ => return Ok(()),
        }
        self.renew_board()
    }

    pub(super) fn renew_board(&mut self) -> Result<()> {
        if self.quick.board.is_none() {
            return Ok(());
        }
        self.read_known();
        let known = self.quick.known.clone();
        self.quick.board.as_mut().map_or(Ok(()), |b| b.know(&self.ui, known))?;
        self.own_list()
    }

    /// Fills a list for which nobody has to be asked.
    fn own_list(&mut self) -> Result<()> {
        let Some(list) = self.quick.board.as_ref().and_then(Board::open_list) else { return Ok(()) };
        let k = &self.quick.known;
        let lines = match &list {
            List::Awake => {
                let short = k.awake.is_some_and(|a| a.is_some());
                let end = Line { on: k.awake == Some(None), ..line("Until I turn it off", '\u{ec32}', Do::Awake(Some(None))) };
                let mut all = vec![line("30 minutes", '\u{e916}', Do::Awake(Some(Some(30)))), line("2 hours", '\u{e916}', Do::Awake(Some(Some(120)))), end];
                if short {
                    all.insert(0, title(&format!("Stays on: {}", piece::face(k, &Piece::Awake).state)));
                }
                if k.awake.is_some() {
                    all.push(line("Turn off", '\u{e711}', Do::Awake(None)));
                }
                all
            }
            List::Timer => {
                let f = piece::face(k, &Piece::Timer);
                let running = k.timer.is_some_and(|t| t.running);
                let go = line(if running { "Pause" } else { "Go on" }, if running { '\u{e769}' } else { '\u{e768}' }, Do::Timer);
                vec![title(&format!("{}, {} left", f.state, f.title)), go, line("End it", '\u{e71a}', Do::TimerStop)]
            }
            List::Card(id) => {
                let Some(c) = k.cards.iter().find(|c| c.id == *id) else { return self.fold().map(|_| ()) };
                let mut all: Vec<Line> = [&c.title, &c.text].into_iter().filter(|t| !t.is_empty()).map(|t| title(t)).collect();
                all.extend(c.actions.iter().map(|(a, name)| line(name, '\u{e8b0}', Do::Button(id.clone(), a.clone()))));
                all
            }
            List::Screens => {
                let one = |name: &str, level: f32, id: &str| Line { kind: LineKind::Shine(level, id.into()), ..line(name, ' ', Do::Nothing) };
                let own = k.screen.map(|s| one("This screen", s, ""));
                own.into_iter().chain(k.monitors.iter().map(|(id, name, level)| one(name, *level, id))).collect()
            }
            _ => return Ok(()),
        };
        self.fill(list, lines)
    }

    pub(super) fn told_monitors(&mut self, v: &Value) -> Result<()> {
        let text = |m: &Value, what: &str| m[what].as_str().unwrap_or_default().to_string();
        self.quick.known.monitors = v["monitors"].as_array().into_iter().flatten()
            .map(|m| (text(m, "id"), text(m, "name"), m["level"].as_f64().unwrap_or(0.0) as f32)).collect();
        self.renew_board()
    }

    /// A monitor takes a moment for each word, so it only hears the newest.
    fn dim(&mut self, id: String, to: f32) {
        if let Some(m) = self.quick.known.monitors.iter_mut().find(|m| m.0 == id) {
            m.2 = to;
        }
        self.quick.shining = Some((id, to));
        self.soon(Timer::Shine, 90);
    }

    pub(super) fn shine(&mut self) -> Result<()> {
        if let Some((id, to)) = self.quick.shining.take() {
            self.ask(json!({ "do": "shine", "id": id, "to": to }));
        }
        Ok(())
    }

    // ---- What stays after it is closed ----

    /// Keeps the computer on for so many minutes, or until that is turned off.
    pub(super) fn stay_on(&mut self, how: Option<Option<u32>>) {
        awake::keep(how.is_some());
        self.quick.awake = how.map(|m| m.map(|m| Instant::now() + Duration::from_secs(m as u64 * 60)));
        match how {
            Some(Some(m)) => self.start(Timer::Awake, m * 60_000),
            _ => self.stop(Timer::Awake),
        }
    }

    /// How something is that a moment switches. None if there is no such thing here.
    fn state(&self, part: &str) -> Option<f64> {
        let is = |v: bool| if v { 1.0 } else { 0.0 };
        let k = &self.quick.known;
        match part {
            "quiet" => k.quiet.map(is),
            "night" => k.night.map(is),
            "dark" => Some(is(k.dark)),
            "awake" => Some(is(self.quick.awake.is_some())),
            // One that rests comes back as one that rests.
            "timer" => k.timer.map(|t| if t.running { 1.0 } else if t.started { 0.5 } else { 0.0 }),
            "dim" => k.screen.map(|s| s as f64),
            _ => None,
        }
    }

    /// Does several things at once, and the second time puts them back.
    fn moment(&mut self, id: &str) -> Result<()> {
        self.read_known();
        let mut all = std::mem::take(&mut self.config.moments);
        let on = all.on().iter().any(|m| m == id);
        let sets = if on { all.end(id, |p| self.state(p)) } else { all.begin(id, |p| self.state(p)) };
        self.config.moments = all;
        self.config.save();
        for (part, to) in sets {
            match (&part[..], to) {
                ("awake", _) => self.stay_on((to > 0.5).then_some(None)),
                ("timer", 0.0) => link::ask(json!({ "ask": "timer-stop" })),
                ("timer", _) => link::ask(json!({ "ask": "timer" })),
                ("dim", _) => {
                    if let Some(s) = &self.quick.screen {
                        s.set(to as f32);
                    }
                }
                ("quiet", _) => self.turn("quiet"),
                ("night", _) => self.turn("night"),
                ("dark", _) => self.turn("dark"),
                _ => {}
            }
        }
        self.renew_board()
    }

    /// Ends those that nobody can turn off any more, as they were taken off the grid.
    fn end_lost(&mut self) -> Result<()> {
        let grid = self.grid();
        let lost: Vec<String> = self.config.moments.on().into_iter().filter(|m| grid.iter().all(|t| t.piece != Piece::Moment(m.clone()))).collect();
        lost.iter().try_for_each(|m| self.moment(m))
    }

    pub(super) fn turn(&mut self, what: &str) {
        self.quick.known.turn(what);
        let to = self.quick.known.on(what);
        self.quick.asked += 1;
        self.ask(json!({ "do": "set", "what": what, "to": to, "n": self.quick.asked }));
    }

    /// The finger stayed where it is, which starts to change the grid.
    pub(super) fn held_long(&mut self) -> Result<()> {
        if self.quick.board.as_ref().is_some_and(Board::long) { self.does(Some(Do::Edit(true))) } else { Ok(()) }
    }

    pub(super) fn ask_quick(&mut self) {
        self.quick.asked += 1;
        self.ask(json!({ "do": "quick", "n": self.quick.asked }));
    }

    fn ask_song(&mut self) {
        let side = self.px(COVER).round() as u32;
        self.ask(json!({ "do": "song", "have": self.quick.cover, "side": side }));
    }

    pub(super) fn told_song(&mut self, v: &Value) -> Result<()> {
        let s = &v["song"];
        let text = |what: &str| s[what].as_str().unwrap_or_default().to_string();
        let old = self.quick.known.song.take();
        if s["none"].as_bool() != Some(true) {
            let app = text("app");
            let name = self.player(&app).map(|a| a.name.clone())
                .or_else(|| old.as_ref().filter(|o| o.app == app).map(|o| o.name.clone())).unwrap_or_default();
            let playing = s["playing"].as_bool().unwrap_or(false);
            self.quick.known.song = Some(Song { title: text("title"), artist: text("artist"), app, name, playing });
        }
        let new = old.map(|o| o.app) != self.quick.known.song.as_ref().map(|s| s.app.clone());
        if let (Some(b), Some(side)) = (&mut self.quick.board, s["side"].as_u64()) {
            let pixels = s["cover"].as_str().and_then(crate::helper::unhex).filter(|p| p.len() as u64 == side * side * 4);
            // One that has none yet is asked again.
            self.quick.cover = if pixels.is_some() { text("id") } else { String::new() };
            b.picture(&self.ui, true, pixels.as_deref().map(|p| (p, side as u32)))?;
        }
        self.renew_board()?;
        if new { self.face_player() } else { Ok(()) }
    }

    /// The app in the dock that plays.
    fn player(&self, id: &str) -> Option<&App> {
        let file = |exe: &str| exe.rsplit('\\').next().is_some_and(|f| alike(f, id));
        self.apps.iter().find(|a| alike(&a.id, id) || file(&a.exe))
    }

    /// Shows the icon of what plays.
    fn face_player(&mut self) -> Result<()> {
        let Some(id) = self.quick.known.song.as_ref().map(|s| s.app.clone()) else { return Ok(()) };
        let side = self.side_of_icons();
        let own = self.player(&id).map(|a| a.id.clone());
        let picture = own.and_then(|o| slot::load(&o, side));
        if picture.is_none() {
            let side = self.px(16.0).round() as u32;
            self.ask(json!({ "do": "icon", "key": "song", "id": id, "side": side }));
            return Ok(());
        }
        self.quick.board.as_mut().map_or(Ok(()), |b| b.picture(&self.ui, false, picture.as_ref().map(|p| (&p.0[..], p.1))))
    }

    /// The same from the helper, for one that is not in the dock.
    pub(super) fn told_player(&mut self, v: &Value, picture: Option<(Vec<u8>, u32)>) -> Result<()> {
        if let Some(s) = self.quick.known.song.as_mut().filter(|s| s.name.is_empty()) {
            let name = v["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(&s.app);
            s.name = name.strip_suffix(".exe").unwrap_or(name).to_string();
        }
        if let Some(b) = &mut self.quick.board {
            b.picture(&self.ui, false, picture.as_ref().map(|p| (&p.0[..], p.1)))?;
        }
        self.renew_board()
    }

    /// Asks for what is in the list that is open.
    fn ask_list(&mut self) {
        let Some(list) = self.quick.board.as_ref().and_then(Board::open_list) else { return };
        self.quick.looks += 1;
        // Looking around for networks takes some seconds, so not each time.
        let scan = self.quick.looks % 4 == 1;
        self.ask(match list {
            List::Awake | List::Timer | List::Card(_) | List::Screens => return,
            List::Wifi => json!({ "do": "nets", "to": scan }),
            List::Blue => json!({ "do": "near" }),
            List::Sound => json!({ "do": "sounds" }),
        });
    }

    pub(super) fn again(&mut self) -> Result<()> {
        self.day_again();
        if self.quick.board.is_none() {
            return Ok(());
        }
        self.start(Timer::Quick, AGAIN);
        self.ask_quick();
        self.ask_song();
        self.ask_list();
        self.quick.known.load = self.quick.load.read();
        self.renew_board()?;
        if !std::mem::replace(&mut self.quick.settled, true) {
            self.let_go();
        }
        Ok(())
    }

    pub(super) fn told_quick(&mut self, v: &Value) -> Result<()> {
        if v["n"].as_u64() != Some(self.quick.asked) {
            return Ok(());
        }
        let (q, k) = (&v["quick"], &mut self.quick.known);
        let is = |what: &str| q[what].as_bool();
        k.asked = true;
        (k.wifi, k.blue, k.air, k.night, k.quiet) = (is("wifi"), is("blue"), is("air"), is("night"), is("quiet"));
        k.mic = is("mic");
        k.dark = is("dark").unwrap_or(false);
        k.name = q["name"].as_str().map(str::to_string);
        if v["failed_to"].is_string() {
            link::alert("Could not switch", "Windows did not allow it", "alert", None);
        }
        self.told_quiet()?;
        self.renew_board()
    }

    pub(super) fn told_nets(&mut self, v: &Value) -> Result<()> {
        let mut lines = vec![];
        if v["closed"].as_bool() == Some(true) {
            lines.push(line("Turn on location to see networks", '\u{e81d}', Do::Open("ms-settings:privacy-location")));
        }
        for n in v["nets"].as_array().into_iter().flatten() {
            let text = |what: &str| n[what].as_str().unwrap_or_default();
            let sign = match n["strong"].as_u64().unwrap_or(0) { 0..=25 => '\u{e872}', 26..=50 => '\u{e873}', 51..=75 => '\u{e874}', _ => '\u{e701}' };
            let on = n["on"].as_bool().unwrap_or(false);
            let act = match text("profile") {
                _ if on => Do::Open("ms-settings:network-wifi"),
                // Windows asks for the password itself.
                "" => Do::Open("ms-availablenetworks:"),
                known => Do::Join(known.into()),
            };
            let note = if on { "Connected" } else if !text("profile").is_empty() { "Saved" } else if n["lock"].as_bool() == Some(true) { "Locked" } else { "Open" };
            lines.push(Line { on, note: note.into(), ..line(text("name"), sign, act) });
        }
        if lines.is_empty() {
            lines.push(title(if self.quick.known.on("wifi") { "Looking for networks" } else { "Wi-Fi is off" }));
        }
        lines.push(line("Wi-Fi settings", '\u{e713}', Do::Open("ms-settings:network-wifi")));
        self.fill(List::Wifi, lines)
    }

    pub(super) fn told_near(&mut self, v: &Value) -> Result<()> {
        let all: Vec<(&str, bool)> = v["near"].as_array().into_iter().flatten()
            .map(|d| (d["name"].as_str().unwrap_or_default(), d["on"].as_bool().unwrap_or(false))).collect();
        // Windows keeps saying that a device is in use for a while.
        let there = self.quick.known.on("blue");
        let all: Vec<_> = all.into_iter().map(|(name, on)| (name, on && there)).collect();
        self.quick.known.near = all.iter().find(|d| d.1).map(|d| d.0.to_string());
        let mut lines: Vec<Line> = all.iter().map(|(name, on)| Line {
            on: *on, note: if *on { "Connected" } else { "" }.into(), ..line(name, '\u{e702}', Do::Open("ms-settings:bluetooth"))
        }).collect();
        if !there {
            lines = vec![title("Bluetooth is off")];
        } else if lines.is_empty() {
            lines.push(title("No devices yet"));
        }
        lines.push(line("Bluetooth settings", '\u{e713}', Do::Open("ms-settings:bluetooth")));
        self.fill(List::Blue, lines)?;
        self.renew_board()
    }

    pub(super) fn told_sounds(&mut self, v: &Value) -> Result<()> {
        let list = |what: &str| v[what].as_array().cloned().unwrap_or_default();
        let mut lines = vec![title("Comes out of")];
        for s in list("speakers") {
            let text = |what: &str| s[what].as_str().unwrap_or_default().to_string();
            let sign = if text("name").to_lowercase().contains("head") { '\u{e7f6}' } else { '\u{e7f5}' };
            lines.push(Line { on: s["on"].as_bool().unwrap_or(false), ..line(&text("name"), sign, Do::Speaker(text("id"))) });
        }
        let voices = list("voices");
        if !voices.is_empty() {
            lines.push(title("Apps"));
        }
        for a in &voices {
            let exe = a["exe"].as_str().unwrap_or_default();
            let kind = LineKind::Voice(a["level"].as_f64().unwrap_or(1.0) as f32, exe.into());
            lines.push(Line { kind, ..line(&self.called(exe), ' ', Do::Nothing) });
        }
        lines.push(line("Sound settings", '\u{e713}', Do::Open("ms-settings:sound")));
        self.fill(List::Sound, lines)
    }

    /// The name of a program, as people know it.
    fn called(&self, exe: &str) -> String {
        if let Some(a) = self.apps.iter().find(|a| !a.exe.is_empty() && same_program(&a.exe, exe)) {
            return a.name.clone();
        }
        let file = exe.rsplit('\\').next().unwrap_or(exe);
        let stem = file.rsplit_once('.').map_or(file, |f| f.0);
        let mut all = stem.chars();
        all.next().map(|c| c.to_uppercase().chain(all).collect()).unwrap_or_default()
    }

    fn fill(&mut self, list: List, lines: Vec<Line>) -> Result<()> {
        match &mut self.quick.board {
            Some(b) if b.open_list() == Some(list) => b.fill(&self.ui, lines),
            _ => Ok(()),
        }
    }

    pub(super) fn does(&mut self, what: Option<Do>) -> Result<()> {
        let Some(what) = what else { return Ok(()) };
        match what {
            Do::Turn(what) => {
                self.turn(what);
                // It takes a moment until there is a network, or a device.
                self.start(Timer::Quick, 1200);
                self.quick.looks = 0;
                return self.renew_board();
            }
            Do::Level(Slide::Screen, to) => {
                if let Some(s) = &self.quick.screen {
                    s.set(to);
                    self.quick.known.screen = Some(to);
                } else if let Some(id) = self.quick.known.monitors.first().map(|m| m.0.clone()) {
                    self.dim(id, to);
                }
            }
            Do::Monitor(id, to) if id.is_empty() => return self.does(Some(Do::Level(Slide::Screen, to))),
            Do::Monitor(id, to) => self.dim(id, to),
            Do::Level(_, to) => {
                status::set_volume(to);
                self.quick.known.sound = Some((to, false));
            }
            Do::Mute => {
                let muted = self.quick.known.sound.is_some_and(|s| s.1);
                status::mute(!muted);
                return self.renew_board();
            }
            Do::Voice(exe, to) => self.ask(json!({ "do": "voice", "exe": exe, "to": to })),
            Do::List(list) => {
                if let Some(b) = &mut self.quick.board {
                    b.unfold(&self.ui, list)?;
                }
                self.quick.looks = 0;
                self.ask_list();
                return self.own_list();
            }
            Do::Awake(how) => {
                self.stay_on(how);
                self.renew_board()?;
                return self.fold().map(|_| ());
            }
            Do::Timer => link::ask(json!({ "ask": "timer" })),
            Do::TimerStop => {
                link::ask(json!({ "ask": "timer-stop" }));
                return self.fold().map(|_| ());
            }
            Do::Island(what) => {
                self.close_panel();
                link::ask(json!({ "ask": "open", "what": what }));
            }
            Do::Button(plugin, action) => link::ask(json!({ "ask": "click", "plugin": plugin, "action": action })),
            Do::Moment(id) => return self.moment(&id),
            Do::Edit(on) => {
                if !on {
                    self.end_lost()?;
                }
                if let Some(b) = &mut self.quick.board {
                    b.change(&self.ui, on)?;
                    let area = b.area;
                    self.start(Timer::Leaving, 420);
                    if !self.look.flat() {
                        // It sees more of what is behind it now.
                        self.behind.1.watch(Some(area), !self.look.solid);
                    }
                }
            }
            Do::Layout(all) => {
                self.config.grid = (all != piece::first()).then_some(all);
                self.config.save();
                self.start(Timer::Leaving, 420);
                if let Some(area) = self.quick.board.as_ref().map(|b| b.area).filter(|_| !self.look.flat()) {
                    self.behind.1.watch(Some(area), !self.look.solid);
                }
            }
            Do::Lock => {
                self.close_panel();
                let _ = unsafe { windows::Win32::System::Shutdown::LockWorkStation() };
            }
            Do::Capture => {
                self.close_panel();
                // Without the panel on it, which takes a moment to go.
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(320));
                    desk::press(&[VK_LWIN, VK_SHIFT, VK_S]);
                });
            }
            Do::Back => return self.fold().map(|_| ()),
            Do::Join(name) => self.ask(json!({ "do": "join", "name": name })),
            Do::Speaker(id) => self.ask(json!({ "do": "speaker", "id": id })),
            Do::Open(what) => {
                self.close_panel();
                self.open(what, "");
            }
            Do::Captions => {
                self.close_panel();
                desk::press(&[VK_LWIN, VK_CONTROL, VK_L]);
            }
            Do::Project => {
                self.close_panel();
                desk::press(&[VK_LWIN, VK_P]);
            }
            Do::Play(what) => {
                if let Some(s) = self.quick.known.song.as_mut().filter(|_| what == "toggle") {
                    s.playing = !s.playing;
                }
                self.ask(json!({ "do": "play", "what": what }));
                // A player takes a moment to say what is next.
                self.start(Timer::Quick, 350);
                return self.renew_board();
            }
            Do::Player => {
                let Some(id) = self.quick.known.song.as_ref().map(|s| s.app.clone()) else { return Ok(()) };
                self.close_panel();
                match self.player(&id).map(|a| (a.key(), a.windows.first().copied())) {
                    Some((_, Some(window))) => self.bring(window),
                    Some((key, None)) => return self.launch(&key),
                    None => self.open(&id, ""),
                }
            }
            Do::Talk => {
                let Some(pids) = self.quick.isle.call.as_ref().map(|c| c.pids.clone()) else { return Ok(()) };
                self.close_panel();
                let of = |w: HWND| {
                    let mut pid = 0;
                    unsafe { GetWindowThreadProcessId(w, Some(&mut pid)) };
                    pids.contains(&pid)
                };
                if let Some(window) = self.apps.iter().flat_map(|a| &a.windows).copied().find(|w| of(*w)) {
                    self.bring(window);
                }
            }
            Do::Part(part) => return self.choose(Some(part)),
            Do::Louder(by) => status::louder(by * 2.0),
            Do::Nothing => {}
        }
        Ok(())
    }

    /// From a list back to the tiles. False if it is there already.
    fn fold(&mut self) -> Result<bool> {
        let Some(b) = &mut self.quick.board else { return Ok(false) };
        let folded = b.fold(&self.ui)?;
        if folded {
            self.start(Timer::Leaving, 420);
        }
        Ok(folded)
    }

    pub(super) fn key_board(&mut self, key: VIRTUAL_KEY, ctrl: bool) -> Result<bool> {
        let Some(b) = &mut self.quick.board else { return Ok(false) };
        let editing = b.editing();
        let does = match key {
            VK_ESCAPE if editing => if b.back(&self.ui)? { None } else { Some(Do::Edit(false)) },
            VK_ESCAPE => {
                if !self.fold()? {
                    self.close_panel();
                }
                None
            }
            VK_BACK if editing => {
                b.typed(&self.ui, None)?;
                None
            }
            // Letters and spaces go to the search.
            VK_SPACE if editing => return Ok(false),
            VK_DELETE if editing => b.shift(&self.ui, None)?,
            VK_LEFT if editing && ctrl => b.shift(&self.ui, Some(-1))?,
            VK_RIGHT if editing && ctrl => b.shift(&self.ui, Some(1))?,
            VK_Z if editing && ctrl => b.undo(&self.ui)?,
            VK_LEFT => b.step(&self.ui, (-1.0, 0.0))?,
            VK_RIGHT => b.step(&self.ui, (1.0, 0.0))?,
            VK_UP => b.step(&self.ui, (0.0, -1.0))?,
            VK_DOWN => b.step(&self.ui, (0.0, 1.0))?,
            VK_TAB => {
                let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                b.next(&self.ui, if back { -1 } else { 1 })?;
                None
            }
            VK_RETURN | VK_SPACE => b.enter(&self.ui)?,
            _ => return Ok(false),
        };
        self.does(does)?;
        Ok(true)
    }

    pub fn wheel_panel(&mut self, by: f32) -> Result<()> {
        if let Some(p) = &mut self.panel {
            return if p.wheel(&self.ui, stage::pointer(), by)? { self.faces() } else { Ok(()) };
        }
        let Some(b) = &mut self.quick.board else { return Ok(()) };
        let does = b.wheel(&self.ui, stage::pointer(), by)?;
        self.does(does)
    }

    pub(super) fn drop_panel(&mut self) {
        self.panel = None;
        self.quick.early = None;
        self.quick.ahead = None;
        if self.quick.board.as_ref().is_some_and(Board::editing) {
            let _ = self.end_lost();
        }
        if let Some(mut b) = self.quick.board.take() {
            self.quick.screen = None;
            self.stop(Timer::Quick);
            if b.leave(&self.ui).unwrap_or(false) {
                self.quick.leaving = Some(b);
                self.start(Timer::Folded, 240);
            } else {
                drop(b);
                let _ = self.drop_leaving();
            }
        }
    }
}
