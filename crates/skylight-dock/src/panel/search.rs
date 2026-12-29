//! The search: a pill of glass in the middle of the screen. What is found grows
//! down out of it, so the field never moves.

use super::start::{Start, FOOT};
use super::{Found, NOTE, PAD, TEXT};
use crate::motion::{Rgb, Ui};
use crate::render::text::{style, Align, Style};
use crate::render::Canvas;
use std::collections::HashMap;
use windows::core::Result;
use windows::UI::Composition::CompositionSurfaceBrush;

pub type Area = (f32, f32, f32, f32);

pub const WIDE: f32 = 680.0;
pub const FIELD: f32 = 60.0;
/// The best answer, a heading and any other answer.
const BEST: f32 = 72.0;
const HEAD: f32 = 28.0;
const ROW: f32 = 42.0;
/// As many answers as fit, with the two that always come last.
pub const MOST: usize = 9;
/// Side of the button that shows only one kind, and of the pictures.
const CHIP: f32 = 34.0;
pub const LARGE: f32 = 44.0;
const SMALL: f32 = 26.0;
const BIG: Style = style(21.0, 460.0, Align::Left);
const TITLE: Style = style(16.5, 600.0, Align::Left);
const KIND: Style = style(11.5, 640.0, Align::Left);
const HINT: Style = style(11.5, 520.0, Align::Right);
const BLUE: Rgb = (0.04, 0.52, 1.0);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Only {
    #[default]
    All,
    Apps,
    Files,
    Settings,
}

impl Only {
    pub const CHIPS: [(Only, char); 3] = [(Only::Apps, '\u{e71d}'), (Only::Files, '\u{e8b7}'), (Only::Settings, '\u{e713}')];

    pub fn next(self) -> Self {
        match self { Only::All => Only::Apps, Only::Apps => Only::Files, Only::Files => Only::Settings, Only::Settings => Only::All }
    }

    fn takes(self, kind: &str) -> bool {
        match self {
            Only::All => true,
            Only::Apps => kind == "app",
            Only::Files => kind == "file" || kind == "more",
            Only::Settings => kind == "page",
        }
    }

    fn asks(self) -> &'static str {
        match self {
            Only::All => "Search apps, files and settings",
            Only::Apps => "Search apps",
            Only::Files => "Search files",
            Only::Settings => "Search settings",
        }
    }
}

#[derive(Default)]
pub struct Search {
    pub text: Vec<char>,
    /// Where typing goes, in characters.
    pub caret: usize,
    pub found: Vec<Found>,
    /// Apps and pages of the settings, which are there at once, and files.
    pub quick: Vec<Found>,
    pub files: Vec<Found>,
    pub only: Only,
    pub pics: HashMap<String, CompositionSurfaceBrush>,
    /// What there is before anything is typed, if this is Start.
    pub start: Option<Start>,
}

/// Where that goes in Start.
pub fn shelf(high: f32) -> Area {
    (PAD, FIELD, WIDE - PAD * 2.0, high - FIELD - FOOT)
}

/// Where everything goes, in DIPs from the top left corner.
#[derive(Debug, Default, PartialEq)]
pub struct Places {
    pub boxes: Vec<(f32, f32, f32, f32)>,
    pub heads: Vec<(&'static str, f32)>,
    pub high: f32,
}

/// The heading that something found comes under.
fn head(kind: &str) -> &'static str {
    match kind { "app" => "Apps", "page" => "Settings", "file" => "Files", "sum" => "Sum", _ => "Look further" }
}

/// Whether it may be the one large answer. What leaves the dock never is, so that
/// Enter does not send anything by surprise.
fn own(f: &Found) -> bool {
    !matches!(f.kind.as_str(), "web" | "more")
}

pub fn places(found: &[Found]) -> Places {
    let mut p = Places { high: FIELD, ..Default::default() };
    let wide = WIDE - PAD * 2.0;
    let mut last = "";
    let mut y = FIELD + 2.0;
    for (i, f) in found.iter().enumerate() {
        if i == 0 && own(f) {
            p.boxes.push((PAD, y, wide, BEST));
            y += BEST;
            continue;
        }
        let under = head(&f.kind);
        if under != last {
            p.heads.push((under, y));
            y += HEAD;
            last = under;
        }
        p.boxes.push((PAD, y, wide, ROW));
        y += ROW;
    }
    if !found.is_empty() {
        p.high = y + PAD + 2.0;
    }
    p
}

/// As high as it can ever get: one answer under each heading, and more of the last.
pub fn most() -> f32 {
    FIELD + 2.0 + BEST + (MOST - 1) as f32 * ROW + 4.0 * HEAD + PAD + 2.0
}

/// How many surely fit into this height.
fn fitting(high: f32) -> usize {
    (((high - (most() - (MOST - 1) as f32 * ROW)) / ROW) as usize + 1).clamp(3, MOST)
}

/// Its top left corner in pixels, so that the pane with all it can show is in the
/// middle of the screen. It never depends on what is in the dock.
pub fn middle((w, h): (i32, i32), scale: f32) -> (i32, i32) {
    let wide = (WIDE * scale) as i32;
    ((w - wide) / 2, (((h as f32 - most() * scale) / 2.0).max(10.0 * scale)).round() as i32)
}

/// Where the buttons in the field are.
pub fn chips() -> [(f32, f32, f32, f32); 3] {
    let y = (FIELD - CHIP) / 2.0;
    [2.0, 1.0, 0.0].map(|n| (WIDE - y - CHIP - n * (CHIP + 6.0), y, CHIP, CHIP))
}

impl Search {
    /// Brings together what was found. `sum` is the answer of one.
    pub fn sort(&mut self, sum: Option<String>, any: bool) {
        let mut all: Vec<Found> = sum.map(|s| Found { kind: "sum".into(), name: s.clone(), id: s }).into_iter().collect();
        let only = self.only;
        all.extend(self.quick.iter().filter(|f| only.takes(&f.kind)).cloned());
        let last = [("web", "Search the web"), ("more", "Search in File Explorer")].into_iter()
            .filter(|(kind, _)| any && (only == Only::All || only.takes(kind)));
        let last: Vec<Found> = last.map(|(kind, name)| Found { kind: kind.into(), name: name.into(), id: String::new() }).collect();
        // Start is only as high as it is.
        let most = self.start.as_ref().map_or(MOST, |s| fitting(s.high - FOOT));
        let room = most - last.len();
        all.extend(self.files.iter().filter(|f| only.takes(&f.kind)).take(room.saturating_sub(all.len())).cloned());
        all.truncate(room);
        all.extend(last);
        self.found = all;
    }

    /// Start, with nothing typed yet.
    pub fn resting(&self) -> bool {
        self.start.is_some() && self.found.is_empty() && self.text.iter().all(|c| c.is_whitespace())
    }

    /// What Enter takes when nothing was picked.
    pub fn first(&self) -> Option<usize> {
        self.found.first().filter(|f| own(f)).map(|_| 0)
    }

    pub fn paint(&self, ui: &Ui, c: &Canvas, ink: Rgb, sel: Option<usize>, p: &Places) -> Result<()> {
        let (full, soft, faint) = (c.color(ink, 0.95)?, c.color(ink, 0.56)?, c.color(ink, 0.13)?);
        ui.text.sign(c.dc, '\u{e721}', 19.0, (18.0, 0.0, 24.0, FIELD), &soft)?;
        let text: String = self.text.iter().collect();
        let room = (54.0, 0.0, chips()[0].0 - 62.0, FIELD);
        if text.is_empty() {
            ui.text.draw(c.dc, self.only.asks(), BIG, room, &c.color(ink, 0.42)?)?;
        } else {
            ui.text.draw(c.dc, &text, BIG, room, &full)?;
        }
        // A space at the end has no width of its own.
        let until: String = self.text[..self.caret].iter().collect();
        let at = ui.text.width(&format!("{until}|"), BIG)? - ui.text.width("|", BIG)?;
        c.card(((52.5 + at).min(room.0 + room.2), 18.0, 2.0, FIELD - 36.0), 1.0, &c.color(BLUE, 1.0)?);
        if let Some(start) = &self.start {
            start.paint_feet(ui, c, ink, WIDE)?;
        }
        for (name, y) in &p.heads {
            ui.text.draw(c.dc, name, KIND, (PAD + 12.0, y + 4.0, 200.0, HEAD - 4.0), &soft)?;
        }
        for (i, (f, (x, y, w, h))) in self.found.iter().zip(&p.boxes).enumerate() {
            let large = *h == BEST;
            let side = if large { LARGE } else { SMALL };
            if !self.pics.contains_key(&f.id) {
                let sign = match f.kind.as_str() {
                    "page" => '\u{e713}', "sum" => '\u{e8ef}', "web" => '\u{e774}', "more" => '\u{ec50}', "app" => '\u{ecaa}', _ => '\u{e8a5}',
                };
                let (px, py, ..) = picture((*x, *y, *w, *h));
                c.card((px, py, side, side), side * 0.26, &faint);
                ui.text.sign(c.dc, sign, side * 0.5, (px, py, side, side), &full)?;
            }
            if large {
                let does = match f.kind.as_str() { "sum" => "Enter to copy", _ => "Enter to open" };
                let left = x + 68.0;
                ui.text.draw(c.dc, &f.name, TITLE, (left, y + 15.0, w - 190.0, 23.0), &full)?;
                ui.text.draw(c.dc, &about(f), NOTE, (left, y + 38.0, w - 190.0, 18.0), &soft)?;
                ui.text.draw(c.dc, does, HINT, (x + w - 116.0, *y, 102.0, *h), &soft)?;
            } else {
                let name = ui.text.width(&f.name, TEXT)?.min(w - 200.0);
                ui.text.draw(c.dc, &f.name, TEXT, (x + 50.0, *y, name + 2.0, *h), &full)?;
                // The folder of a file, beside its name.
                if f.kind == "file" {
                    ui.text.draw(c.dc, &about(f), NOTE, (x + 62.0 + name, y + 0.5, w - name - 76.0, *h), &soft)?;
                } else if sel == Some(i) {
                    ui.text.draw(c.dc, "Enter", HINT, (x + w - 90.0, *y, 76.0, *h), &soft)?;
                }
            }
        }
        Ok(())
    }
}

/// Where the picture of an answer goes.
pub fn picture((x, y, _, h): (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    let side = if h == BEST { LARGE } else { SMALL };
    (x + if h == BEST { 12.0 } else { 12.0 }, y + (h - side) / 2.0, side, side)
}

/// The small text of something found.
fn about(f: &Found) -> String {
    match f.kind.as_str() {
        "app" => "App".into(),
        "page" => "Settings".into(),
        "sum" => "Result".into(),
        _ => f.id.rsplit_once('\\').map_or("", |p| p.0).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(kind: &str, n: usize) -> Vec<Found> {
        (0..n).map(|i| Found { kind: kind.into(), name: format!("{kind}{i}"), id: format!("C:\\{kind}{i}") }).collect()
    }

    #[test]
    fn it_is_in_the_middle_of_any_screen() {
        for (screen, scale) in [((1920, 1080), 1.0), ((2560, 1600), 1.5), ((3840, 2160), 2.0), ((1366, 768), 1.0)] {
            let (left, top) = middle(screen, scale);
            let right = screen.0 - left - (WIDE * scale) as i32;
            assert!((left - right).abs() <= 1, "{left} {right}");
            let below = screen.1 as f32 - top as f32 - most() * scale;
            assert!((top as f32 - below).abs() <= 1.0, "{top} {below}");
        }
    }

    #[test]
    fn answers_come_under_headings_and_never_outgrow_their_space() {
        let mut s = Search { quick: [f("app", 3), f("page", 2)].concat(), files: f("file", 8), ..Default::default() };
        s.sort(None, true);
        let p = places(&s.found);
        assert_eq!(s.found.len(), MOST);
        assert_eq!(p.heads.iter().map(|h| h.0).collect::<Vec<_>>(), ["Apps", "Settings", "Files", "Look further"]);
        assert!(p.high <= most(), "{} {}", p.high, most());
        assert!(p.boxes.windows(2).all(|b| b[1].1 >= b[0].1 + b[0].3), "nothing overlaps");
        assert_eq!(places(&[]).high, FIELD);
    }

    #[test]
    fn enter_never_searches_the_web_by_surprise() {
        let mut s = Search::default();
        s.sort(None, true);
        assert_eq!((s.found.len(), s.first()), (2, None));
        s.quick = f("app", 1);
        s.sort(Some("7".into()), true);
        assert_eq!((s.found[0].kind.as_str(), s.first()), ("sum", Some(0)));
    }

    #[test]
    fn only_one_kind_when_asked_for() {
        let mut s = Search { quick: [f("app", 2), f("page", 2)].concat(), files: f("file", 2), only: Only::Settings, ..Default::default() };
        s.sort(None, true);
        assert!(s.found.iter().all(|f| f.kind == "page") && s.found.len() == 2);
        s.only = Only::Files;
        s.sort(None, true);
        assert_eq!(s.found.iter().map(|f| f.kind.as_str()).collect::<Vec<_>>(), ["file", "file", "more"]);
        assert_eq!((0..4).fold(Only::All, |o, _| o.next()), Only::All);
    }

    #[test]
    fn buttons_are_inside_the_field() {
        let all = chips();
        assert!(all.iter().all(|c| c.0 > WIDE / 2.0 && c.0 + c.2 < WIDE && c.1 > 0.0 && c.1 + c.3 < FIELD));
        assert!(all[0].0 < all[1].0 && all[1].0 < all[2].0);
    }
}
