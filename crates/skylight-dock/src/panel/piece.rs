//! The pieces of the control center: what there is, what each says, and where they go.
//! Nothing here draws, so all of it can be tested.

use super::quick::{Known, List, PAD, WIDE};
use crate::ask::power::NAMED as MODES;
use crate::parts::Area;
use crate::status::Net;
use serde_json::{json, Value};

/// So many of them fit beside each other when they are small.
pub const COLUMNS: u8 = 4;
pub const GAP: f32 = 8.0;
/// How high a piece is, and a row that has only sliders.
pub const HIGH: f32 = 62.0;
pub const SLIM: f32 = 46.0;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Piece {
    Wifi,
    Blue,
    Air,
    Screen,
    Sound,
    Mic,
    Dark,
    Night,
    Quiet,
    Captions,
    Access,
    Project,
    Battery,
    Saver,
    Awake,
    Load,
    Lock,
    Shot,
    Timer,
    Tasks,
    Limits,
    Clips,
    Shelf,
    /// Several switches at once, by its name.
    Moment(String),
    /// What a plugin of Skylight shows, by the plugin.
    Card(String),
}

use Piece::*;

/// All that do not depend on the user, by what they are called in the settings.
const NAMED: [(&str, Piece); 23] = [
    ("wifi", Wifi), ("blue", Blue), ("dark", Dark), ("quiet", Quiet), ("night", Night), ("awake", Awake), ("screen", Screen), ("sound", Sound),
    ("timer", Timer), ("battery", Battery), ("mic", Mic), ("load", Load), ("tasks", Tasks), ("ai", Limits), ("clips", Clips), ("shelf", Shelf), ("shot", Shot), ("lock", Lock), ("saver", Saver),
    ("air", Air), ("captions", Captions), ("access", Access), ("project", Project),
];

impl Piece {
    pub fn read(id: &str) -> Option<Self> {
        if let Some((kind, name)) = id.split_once(':').filter(|p| !p.1.is_empty()) {
            return match kind {
                "moment" => Some(Moment(name.into())),
                "card" => Some(Card(name.into())),
                _ => None,
            };
        }
        NAMED.iter().find(|n| n.0 == id).map(|n| n.1.clone())
    }

    pub fn id(&self) -> String {
        match self {
            Moment(m) => format!("moment:{m}"),
            Card(c) => format!("card:{c}"),
            own => NAMED.iter().find(|n| n.1 == *own).map_or("", |n| n.0).into(),
        }
    }

    /// In how many columns it can be.
    pub fn widths(&self) -> &'static [u8] {
        match self {
            Screen | Sound | Card(_) => &[2, 4],
            _ => &[1, 2],
        }
    }

    pub fn slides(&self) -> bool {
        matches!(self, Screen | Sound)
    }
}

/// One in the grid, and in how many columns.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub piece: Piece,
    pub wide: u8,
}

/// Good for everyone, so that nobody has to change it: what is used most comes first.
pub fn first() -> Vec<Tile> {
    [(Wifi, 2), (Blue, 2), (Dark, 1), (Quiet, 1), (Night, 1), (Awake, 1), (Screen, 4), (Sound, 4), (Timer, 2), (Battery, 2)]
        .map(|(piece, wide)| Tile { piece, wide }).into()
}

/// None if nothing of it can be used, for which there is the first one.
pub fn read(v: &Value) -> Option<Vec<Tile>> {
    let mut all: Vec<Tile> = vec![];
    for t in v.as_array()? {
        let Some(piece) = t["id"].as_str().and_then(Piece::read) else { continue };
        if all.iter().any(|a| a.piece == piece) {
            continue;
        }
        let wide = t["wide"].as_u64().unwrap_or(0) as u8;
        let wide = if piece.widths().contains(&wide) { wide } else { piece.widths()[0] };
        all.push(Tile { piece, wide });
    }
    (!all.is_empty()).then_some(all)
}

pub fn write(all: &[Tile]) -> Value {
    all.iter().map(|t| json!({ "id": t.piece.id(), "wide": t.wide })).collect()
}

/// Everything there is that is not in the grid.
pub fn others(k: &Known, all: &[Tile]) -> Vec<Piece> {
    let moments = crate::moments::NAMED.iter().map(|m| Moment(m.0.into()));
    let cards = k.cards.iter().map(|c| Card(c.id.clone()));
    NAMED.iter().map(|n| n.1.clone()).chain(moments).chain(cards).filter(|p| k.has(p) && !all.iter().any(|t| t.piece == *p)).collect()
}

/// Where each goes, from the upper left corner of the grid, and how high that gets.
/// They stay in their order. A row that is not full is filled by those in it.
pub fn arrange(all: &[Tile]) -> (Vec<Area>, f32) {
    let one = (WIDE - PAD * 2.0 - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32;
    let (mut places, mut y, mut from) = (Vec::with_capacity(all.len()), 0.0, 0);
    while from < all.len() {
        let (mut to, mut taken) = (from, 0);
        while to < all.len() && taken + all[to].wide <= COLUMNS {
            taken += all[to].wide;
            to += 1;
        }
        // Nothing is wider than a row, but a row without anything would never end.
        let to = to.max(from + 1);
        let row = &all[from..to];
        let more = (COLUMNS.saturating_sub(taken)) as f32 * (one + GAP) / row.len() as f32;
        let high = if row.iter().all(|t| t.piece.slides()) { SLIM } else { HIGH };
        let mut x = 0.0;
        for t in row {
            let wide = t.wide as f32 * (one + GAP) - GAP + more;
            places.push((x, y, wide, high));
            x += wide + GAP;
        }
        y += high + GAP;
        from = to;
    }
    (places, (y - GAP).max(0.0))
}

/// Where in the order one belongs that is held with its middle at `x`, `y`. The lower end
/// of a grid that is all seen stays where it is, so its rows go up when it gets higher.
pub fn nearest(all: &[Tile], which: usize, (x, y): (f32, f32), seen: bool) -> usize {
    let now = arrange(all).1;
    let far = |to: usize| {
        let (places, high) = arrange(&moved(all, which, to));
        let (a, b, w, h) = places[to];
        let up = if seen { high - now } else { 0.0 };
        (a + w / 2.0 - x).powi(2) + (b - up + h / 2.0 - y).powi(2)
    };
    // It stays where it is unless another place is better.
    (0..all.len()).min_by(|a, b| far(*a).total_cmp(&far(*b))).filter(|to| far(*to) + 1.0 < far(which)).unwrap_or(which)
}

pub fn moved(all: &[Tile], from: usize, to: usize) -> Vec<Tile> {
    let mut all = all.to_vec();
    let one = all.remove(from);
    all.insert(to, one);
    all
}

/// How wide one of so many columns is, before it fills its row.
pub fn side(wide: u8) -> f32 {
    wide as f32 * (WIDE - PAD * 2.0 + GAP) / COLUMNS as f32 - GAP
}

/// Which width comes closest when its right side is pulled to so many DIPs.
pub fn wider(piece: &Piece, to: f32) -> u8 {
    let far = |w: &u8| (side(*w) - to).abs();
    piece.widths().iter().copied().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(1)
}

/// What a piece says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Face {
    pub sign: char,
    /// Below its sign, when it is small.
    pub short: String,
    /// When it is wide: its name or what is important, and how it is.
    pub title: String,
    pub state: String,
    pub on: bool,
    /// What its arrow opens.
    pub list: Option<List>,
    /// How far something is, from 0 to 1.
    pub part: Option<f32>,
    /// It is on its way, which its state says.
    pub busy: bool,
}

fn time(seconds: i64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn long(minutes: u32) -> String {
    if minutes >= 60 { format!("{} h {} min", minutes / 60, minutes % 60) } else { format!("{minutes} min") }
}

/// What the battery does, such as how long it lasts.
pub fn lasts(k: &Known) -> String {
    match (k.status.battery, k.left) {
        (Some((_, true)), _) => "Plugged in".into(),
        (_, Some(m)) if m > 0 => format!("{} left", long(m)),
        _ => "On battery".into(),
    }
}

/// Whether there is only a wire, and no Wi-Fi to switch.
pub fn wired(k: &Known) -> bool {
    k.asked && k.wifi.is_none()
}

pub fn face(k: &Known, piece: &Piece) -> Face {
    let on_off = |on: bool| if on { "On" } else { "Off" }.to_string();
    let switch = |sign, short: &str, title: &str, on: bool| Face { sign, short: short.into(), title: title.into(), state: on_off(on), on, ..Default::default() };
    // One that only does something, for which the second line says what.
    let button = |sign, short: &str, title: &str, state: &str| Face { state: state.into(), ..switch(sign, short, title, false) };
    match piece {
        Wifi if wired(k) => {
            let on = k.status.net != Net::None;
            Face { state: if on { "Connected" } else { "Not connected" }.into(), ..switch(if on { '\u{e839}' } else { '\u{f384}' }, "Network", "Network", on) }
        }
        Wifi => {
            let on = k.on("wifi");
            if let Some(d) = &k.wifi_does {
                return Face { busy: d.busy(), state: d.brief().into(), short: d.brief().into(), list: Some(List::Wifi), ..switch('\u{e701}', "", "Wi-Fi", on) };
            }
            let name = k.name.clone().filter(|_| on);
            Face {
                state: name.clone().unwrap_or_else(|| if on { "Not connected".into() } else { on_off(false) }),
                short: name.unwrap_or_else(|| "Wi-Fi".into()), list: Some(List::Wifi), ..switch('\u{e701}', "", "Wi-Fi", on)
            }
        }
        Blue => {
            let on = k.on("blue");
            if let Some(d) = &k.blue_does {
                return Face { busy: d.busy(), state: d.brief().into(), short: d.brief().into(), list: Some(List::Blue), ..switch('\u{e702}', "", "Bluetooth", on) };
            }
            let near = k.near.clone().filter(|_| on);
            Face {
                state: near.clone().unwrap_or_else(|| on_off(on)), short: near.unwrap_or_else(|| "Bluetooth".into()),
                list: Some(List::Blue), ..switch('\u{e702}', "", "Bluetooth", on)
            }
        }
        Air => switch('\u{e709}', "Airplane", "Airplane mode", k.on("air")),
        Screen => Face { sign: '\u{e706}', short: "Brightness".into(), title: "Brightness".into(), list: (k.monitors.len() + k.screen.is_some() as usize > 1).then_some(List::Screens), ..Default::default() },
        Sound => Face { sign: '\u{e767}', short: "Sound".into(), title: "Sound".into(), list: Some(List::Sound), ..Default::default() },
        // It is on while nobody can hear the user, as that is what it was pressed for.
        Mic => {
            let muted = k.mic.unwrap_or(false);
            Face { state: if muted { "Muted" } else { "Can be heard" }.into(), ..switch(if muted { '\u{f781}' } else { '\u{e720}' }, if muted { "Muted" } else { "Mic" }, "Microphone", muted) }
        }
        Dark => switch('\u{e7a1}', "Dark", "Dark mode", k.dark),
        Night => switch('\u{f08c}', "Night light", "Night light", k.on("night")),
        Quiet => switch('\u{e708}', "Quiet", "Do not disturb", k.on("quiet")),
        Captions => button('\u{ed1e}', "Captions", "Live captions", "Sound as words"),
        Access => button('\u{e776}', "Access", "Accessibility", "Settings"),
        Project => button('\u{ebc6}', "Project", "Project", "To another screen"),
        Battery => {
            let left = k.status.battery.unwrap_or_default().0;
            let state = if k.mode_to.is_some() { "Switching\u{2026}".into() } else {
                // Where there are no modes it says how long it lasts.
                k.mode.map_or_else(|| lasts(k), |m| MODES[m.min(2)].0.into())
            };
            Face { busy: k.mode_to.is_some(), list: Some(List::Power), sign: k.status.battery_sign().unwrap_or('\u{ebaa}'), short: format!("{left}%"), title: format!("{left}%"), state, ..Default::default() }
        }
        Saver => switch('\u{ec0a}', "Saver", "Energy saver", k.saver),
        Awake => {
            let state = match k.awake {
                None => on_off(false),
                Some(None) => "Until turned off".into(),
                Some(Some(left)) => format!("{} left", long((left as u32).div_ceil(60))),
            };
            Face { state, list: Some(List::Awake), ..switch('\u{ec32}', "Awake", "Keep awake", k.awake.is_some()) }
        }
        Load => {
            let (busy, full) = k.load;
            let busy = busy.map_or("–".into(), |b| format!("{b}%"));
            Face { sign: '\u{e9d9}', short: busy.clone(), title: format!("{busy} busy"), state: format!("Memory {full}%"), ..Default::default() }
        }
        Lock => button('\u{e72e}', "Lock", "Lock", "Asks who you are"),
        Shot => button('\u{e722}', "Capture", "Screenshot", "Pick what to keep"),
        Timer => {
            let Some(t) = &k.timer else { return button('\u{e916}', "Timer", "Focus timer", "") };
            let left = time(t.left);
            let state = match (t.running, t.started, t.resting) {
                (true, _, true) => "Break",
                (true, ..) => "Focus",
                (_, true, _) => "Paused",
                _ => "Start focus",
            };
            Face {
                part: t.started.then_some(t.left as f32 / t.length.max(1) as f32), list: t.started.then_some(List::Timer),
                ..Face { state: state.into(), short: left.clone(), ..switch(if t.running { '\u{e769}' } else { '\u{e916}' }, "", &left, t.running) }
            }
        }
        Tasks => {
            let n = k.tasks.unwrap_or(0);
            Face { short: if n == 0 { "All done".into() } else { format!("{n} to do") }, ..button('\u{e9d5}', "", if n == 0 { "All done" } else { "Tasks" }, &format!("{n} to do")) }
        }
        Limits => {
            let used = k.limit.map_or("–".into(), |u| format!("AI {u}%"));
            let state = if k.limit.is_some() { "Of the limit used" } else { "Not known yet" };
            Face { part: k.limit.map(|u| u as f32 / 100.0), ..button('\u{e945}', &used, if k.limit.is_some() { &used } else { "AI limit" }, state) }
        }
        Clips => button('\u{e77f}', "Clipboard", "Clipboard", "What was copied"),
        Shelf => button('\u{e838}', "Shelf", "Shelf", if k.opens("shelf") == Some(true) { "Files on the island" } else { "Nothing on it" }),
        Moment(id) => {
            let on = k.moments.contains(id);
            Face { state: crate::moments::says(id), ..switch(crate::moments::sign(id), &crate::moments::name(id), &crate::moments::name(id), on) }
        }
        Card(id) => k.cards.iter().find(|c| c.id == *id).map(|c| Face {
            sign: '\u{ea86}', short: c.name.clone(), title: if c.title.is_empty() { c.name.clone() } else { c.title.clone() },
            state: if c.text.is_empty() { c.name.clone() } else { c.text.clone() }, part: c.part,
            list: (!c.actions.is_empty()).then(|| List::Card(id.clone())), ..Default::default()
        }).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn many() -> Vec<Tile> {
        let mut all: Vec<Tile> = NAMED.iter().map(|n| Tile { wide: n.1.widths()[0], piece: n.1.clone() }).collect();
        all.extend(["moment:focus", "card:weather"].map(|i| Tile { piece: Piece::read(i).unwrap(), wide: 2 }));
        all
    }

    /// Any order and any width: nothing overlaps, is lost, or leaves a hole.
    #[test]
    fn every_grid_is_full_and_has_all_of_them() {
        let mut seed = 7u32;
        let mut dice = |n: usize| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as usize % n
        };
        for round in 0..600 {
            let mut all = many();
            for i in (1..all.len()).rev() {
                let j = dice(i + 1);
                all.swap(i, j);
            }
            all.truncate(round % 23);
            for t in &mut all {
                let w = t.piece.widths();
                t.wide = w[dice(w.len())];
            }
            let (places, high) = arrange(&all);
            assert_eq!(places.len(), all.len());
            let inner = WIDE - PAD * 2.0;
            let mut rows: Vec<Vec<Area>> = vec![];
            for p in places {
                match rows.last_mut() {
                    Some(r) if r[0].1 == p.1 => r.push(p),
                    _ => rows.push(vec![p]),
                }
            }
            let mut y = 0.0;
            for r in &rows {
                assert_eq!(r[0].0, 0.0);
                assert!((r[0].1 - y).abs() < 0.01 && r.iter().all(|p| p.3 == r[0].3));
                assert!(r.windows(2).all(|w| (w[0].0 + w[0].2 + GAP - w[1].0).abs() < 0.01), "no hole and nothing on another");
                let last = r.last().unwrap();
                assert!((last.0 + last.2 - inner).abs() < 0.01, "up to the right side");
                y += r[0].3 + GAP;
            }
            assert!((high - (y - GAP).max(0.0)).abs() < 0.01);
        }
    }

    #[test]
    fn a_grid_comes_back_as_it_was_saved() {
        for all in [first(), many()] {
            assert_eq!(read(&write(&all)), Some(all));
        }
        for broken in [json!(null), json!([]), json!("wifi"), json!([{ "id": "nothing" }, 5, { "wide": 2 }, { "id": "card:" }])] {
            assert_eq!(read(&broken), None, "{broken}");
        }
        let odd = json!([{ "id": "wifi", "wide": 9 }, { "id": "wifi", "wide": 2 }, { "id": "sound", "wide": 1 }]);
        assert_eq!(read(&odd), Some(vec![Tile { piece: Wifi, wide: 1 }, Tile { piece: Sound, wide: 2 }]), "each only once, in a width that it has");
    }

    #[test]
    fn one_goes_where_it_is_held() {
        let all = first();
        let places = arrange(&all).0;
        let middle = |i: usize| (places[i].0 + places[i].2 / 2.0, places[i].1 + places[i].3 / 2.0);
        for i in 0..all.len() {
            assert_eq!(nearest(&all, i, middle(i), true), i, "it stays without a pull");
        }
        assert_eq!((nearest(&all, 0, middle(1), true), nearest(&all, 5, middle(2), true), nearest(&all, 2, (300.0, 900.0), true)), (1, 2, 9));
        let names: Vec<Piece> = moved(&all, 0, 1).into_iter().map(|t| t.piece).collect();
        assert_eq!(names[..3], [Blue, Wifi, Dark]);
        assert_eq!((wider(&Dark, 70.0), wider(&Dark, 150.0), wider(&Dark, 900.0), wider(&Sound, 20.0)), (1, 2, 2, 2));
    }

    /// It says what it is doing, and turns a ring only for as long as that goes on.
    #[test]
    fn pieces_say_what_they_are_doing() {
        use crate::doing::Doing;
        let mut k = Known { asked: true, wifi: Some(true), name: Some("Work".into()), wifi_does: Some(Doing::Join("Home".into())), ..Default::default() };
        let is = |k: &Known, p: Piece| {
            let f = face(k, &p);
            (f.state, f.busy)
        };
        assert_eq!(is(&k, Wifi), ("Connecting\u{2026}".into(), true));
        k.wifi_does = Some(Doing::Failed("Home".into()));
        assert_eq!(is(&k, Wifi), ("Failed".into(), false));
        k.wifi_does = None;
        assert_eq!(is(&k, Wifi), ("Work".into(), false));
        (k.status.battery, k.mode, k.mode_to) = (Some((51, false)), Some(1), Some(2));
        assert_eq!(is(&k, Battery), ("Switching\u{2026}".into(), true));
        k.mode_to = None;
        assert_eq!(is(&k, Battery), ("Balanced".into(), false));
        k.mode = None;
        assert_eq!(is(&k, Battery), ("On battery".into(), false));
    }

    #[test]
    fn what_is_not_there_can_be_added() {
        let k = Known::default();
        let rest = others(&k, &first());
        assert!(rest.contains(&Lock) && rest.contains(&Moment("focus".into())) && !rest.contains(&Wifi));
        assert!(others(&k, &many()).iter().all(|p| matches!(p, Moment(_))));
    }
}
