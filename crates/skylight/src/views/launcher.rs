//! The apps that are installed, the pinned ones first. Type to find one, and click
//! it or press Enter to start it.

use super::draft::{self, Draft, Key, FIELD};
use super::parts::{tinted, title};
use super::touch::Bead;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::i18n::tr;
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::launcher::{self, App, News};
use crate::sources::shelf::Thumb;
use crate::ui::{Canvas, Layer, Ui};
use std::collections::{HashMap, HashSet};
use windows::core::Result;

const PAD: f32 = 20.0;
const HEAD: f32 = 44.0;
const COLS: usize = 5;
/// Height of a tile, and rows shown at once, as on the shelf. The rest scroll.
const TILE: f32 = 92.0;
const ROWS: usize = 2;
const ICON: f32 = 48.0;
const GAP: f32 = 10.0;
const FOOT: f32 = 16.0;
/// Always as tall, so the field stays where it is while the user types.
const TALL: f32 = HEAD + ROWS as f32 * TILE + GAP + FIELD + FOOT;
const FIELD_Y: f32 = TALL - FOOT - FIELD;
/// Turns what is scrolled into how far the rows move: a row for one notch of a
/// wheel, and on a Mac as far as the fingers moved.
const SPEED: f32 = TILE / 48.0;
/// Half the side of the pin on a tile.
const NEAR: f32 = 11.0;
/// Of a pin, as on the other cards.
const BLUE: (f32, f32, f32) = (0.39, 0.7, 1.0);
const WHITE: (f32, f32, f32) = (1.0, 1.0, 1.0);

type Area = (f32, f32, f32, f32);

/// What the user wants done.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Start(String),
    /// Pin it, or take its pin off.
    Pin(String),
    Close,
}

pub struct Launcher {
    wide: f32,
    /// None until they were looked for. The pinned ones are the first.
    apps: Option<Vec<App>>,
    pins: Vec<String>,
    /// Places of those that fit to what was typed, as they are shown.
    found: Vec<usize>,
    /// Icons by the id of their app, or that it has none.
    icons: HashMap<String, Option<Thumb>>,
    /// Those that are being loaded.
    asked: HashSet<String>,
    draft: Draft,
    typing: bool,
    /// How far down it is scrolled.
    from: f32,
    form: Form,
    card: Layer,
    /// The card is only ever opened, so this stays empty.
    bubble: Layer,
    bead: Bead,
    /// The place in `found` below the pointer, and the one held down.
    under: Option<usize>,
    held: Option<usize>,
    want: Option<Want>,
}

/// Where the tile at this place of those shown is.
fn tile(at: usize, width: f32) -> Area {
    let w = (width - PAD * 2.0) / COLS as f32;
    (PAD + (at % COLS) as f32 * w, HEAD + (at / COLS) as f32 * TILE, w, TILE)
}

/// Middle of the pin on a tile.
fn pin_at((x, y, _, _): Area) -> (f32, f32) {
    (x + 13.0, y + 13.0)
}

/// The pinned ones first, as they were pinned, and the others by name.
fn in_order(mut all: Vec<App>, pins: &[String]) -> Vec<App> {
    all.sort_by_cached_key(|a| (pins.iter().position(|p| *p == a.id).unwrap_or(pins.len()), a.name.to_lowercase(), a.id.clone()));
    all
}

fn holds((left, top, w, h): Area, x: f32, y: f32) -> bool {
    (left..left + w).contains(&x) && (top..top + h).contains(&y)
}

impl Launcher {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape) -> Result<Self> {
        let me = Self {
            wide: W,
            apps: None,
            pins: vec![],
            found: vec![],
            icons: HashMap::new(),
            asked: HashSet::new(),
            draft: Draft::default(),
            typing: false,
            from: 0.0,
            form: Form::Hidden,
            card: ui.layer((W, TALL), |_| Ok(()))?,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
            bead: Bead::new(ui, &main.content)?,
            under: None,
            held: None,
            want: None,
        };
        me.card.visual.SetOffset(ui.v3((left(W), 0.0)))?;
        main.content.Children()?.InsertAtTop(&me.card.visual)?;
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        Ok(me)
    }

    /// These are pinned now, in this order.
    pub fn set_pins(&mut self, ui: &Ui, pins: &[String]) -> Result<()> {
        self.pins = pins.to_vec();
        if let Some(apps) = self.apps.take() {
            self.apps = Some(in_order(apps, &self.pins));
        }
        // Another one may be below the pointer now.
        (self.under, self.held) = (None, None);
        self.found_again(ui)
    }

    /// It is about to open, ready to type.
    pub fn search(&mut self, ui: &Ui) -> Result<()> {
        self.draft.take();
        (self.typing, self.want) = (true, None);
        self.changed(ui)
    }

    pub fn news(&mut self, ui: &Ui, news: News) -> Result<()> {
        match news {
            News::All(apps) => {
                let apps = in_order(apps, &self.pins);
                if self.apps.as_ref() == Some(&apps) {
                    return Ok(());
                }
                self.apps = Some(apps);
                self.held = None;
                self.found_again(ui)
            }
            News::Icon(id, icon) => {
                // It may have closed while they were on their way.
                if self.asked.remove(&id) {
                    self.icons.insert(id, icon);
                }
                self.draw(ui)
            }
        }
    }

    pub fn typing(&self) -> bool {
        self.typing
    }

    pub fn stop_typing(&mut self, ui: &Ui) -> Result<()> {
        self.typing = false;
        self.draw(ui)
    }

    /// Takes a typed key. True when the clipboard is wanted.
    pub fn key(&mut self, ui: &Ui, unit: u16) -> Result<bool> {
        if !self.typing {
            return Ok(false);
        }
        match self.draft.key(unit) {
            Key::Paste => return Ok(true),
            Key::Changed => self.changed(ui)?,
            // The first one, as it is what was looked for.
            Key::Send if !self.draft.empty() => self.start(ui, 0)?,
            Key::Leave => {
                self.want = Some(Want::Close);
                self.stop_typing(ui)?;
            }
            Key::Send | Key::Nothing => {}
        }
        Ok(false)
    }

    pub fn paste(&mut self, ui: &Ui, text: &str) -> Result<()> {
        if self.typing && self.draft.put(text) == Key::Changed {
            self.changed(ui)?;
        }
        Ok(())
    }

    /// What was asked for since the last call.
    pub fn take(&mut self) -> Option<Want> {
        self.want.take()
    }

    pub fn unhover(&mut self, ui: &Ui) -> Result<()> {
        if self.under.take().is_some() { self.draw(ui) } else { Ok(()) }
    }

    fn app(&self, place: usize) -> Option<&App> {
        self.apps.as_ref()?.get(*self.found.get(place)?)
    }

    fn start(&mut self, ui: &Ui, place: usize) -> Result<()> {
        let Some(id) = self.app(place).map(|a| a.id.clone()) else { return Ok(()) };
        self.want = Some(Want::Start(id));
        self.stop_typing(ui)
    }

    /// Something else was typed, so it starts from the top.
    fn changed(&mut self, ui: &Ui) -> Result<()> {
        (self.from, self.under, self.held) = (0.0, None, None);
        self.found_again(ui)
    }

    fn found_again(&mut self, ui: &Ui) -> Result<()> {
        self.found = self.apps.as_ref().map(|all| launcher::find(all, &self.draft.text)).unwrap_or_default();
        self.from = self.from.min(self.deep());
        self.draw(ui)
    }

    /// How many rows it can be scrolled down.
    fn end(&self) -> usize {
        self.found.len().div_ceil(COLS).saturating_sub(ROWS)
    }

    fn deep(&self) -> f32 {
        self.end() as f32 * TILE
    }

    /// Places in `found` that are on show, also those only partly.
    fn shown(&self) -> std::ops::Range<usize> {
        let first = (self.from / TILE) as usize * COLS;
        let after = ((self.from / TILE).ceil() as usize + ROWS) * COLS;
        first..after.min(self.found.len())
    }

    /// Where the tile of this place in `found` is now.
    fn area(&self, place: usize) -> Area {
        let (x, y, w, h) = tile(place, self.wide);
        (x, y - self.from, w, h)
    }

    /// The place in `found` of the tile here.
    fn at(&self, x: f32, y: f32) -> Option<usize> {
        // What slid under the title or the field is not there.
        if !(HEAD..HEAD + ROWS as f32 * TILE).contains(&y) {
            return None;
        }
        self.shown().find(|i| holds(self.area(*i), x, y))
    }

    /// Loads the icons that are not there yet: those on show, and those of the
    /// rows next to them, so that they are there as they slide in.
    fn load(&mut self, ui: &Ui) {
        let shown = self.shown();
        let near = shown.start.saturating_sub(COLS)..(shown.end + COLS).min(self.found.len());
        let new: Vec<App> = near.filter_map(|i| self.app(i)).filter(|a| !self.icons.contains_key(&a.id) && !self.asked.contains(&a.id)).cloned().collect();
        self.asked.extend(new.iter().map(|a| a.id.clone()));
        launcher::icons(new, (ICON * ui.scale).round() as u32);
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        if self.form != Form::Expanded {
            return Ok(());
        }
        self.load(ui);
        let width = self.wide;
        self.card.redraw(ui, |c| {
            title(c, tr("Apps"), (PAD + 2.0, 14.0, 200.0, 20.0))?;
            c.within((0.0, HEAD, width, ROWS as f32 * TILE), |c| {
                for i in self.shown() {
                    if let Some(app) = self.app(i) {
                        // What Enter starts looks chosen.
                        let first = i == 0 && self.typing && !self.draft.empty();
                        self.draw_tile(ui, c, app, first, self.under == Some(i), self.area(i))?;
                    }
                }
                Ok(())
            })?;
            if self.found.is_empty() && self.apps.is_some() {
                let area = (PAD, HEAD, width - PAD * 2.0, ROWS as f32 * TILE);
                c.text.draw(c.dc, tr("Nothing found"), style(14.0, 500.0, Align::Center), area, &c.white(0.45)?)?;
            }
            let end = self.end();
            if end > 0 {
                // Where in the list it is.
                let (top, room) = (HEAD + 6.0, ROWS as f32 * TILE - 12.0);
                let long = (room * ROWS as f32 / (end + ROWS) as f32).max(22.0);
                let y = top + (room - long) * self.from / self.deep();
                c.pill((width - 11.0, y, 3.0, long), &c.white(0.3)?);
            }
            draft::search(c, &self.draft, self.typing, tr("Search"), (PAD, FIELD_Y, width - PAD * 2.0))
        })
    }

    fn draw_tile(&self, ui: &Ui, c: &Canvas, app: &App, first: bool, under: bool, (x, y, w, h): Area) -> Result<()> {
        if first || under {
            c.card((x + 2.0, y + 2.0, w - 4.0, h - 4.0), 14.0, &c.white(if first { 0.18 } else { 0.09 })?);
        }
        let middle = (x + w / 2.0, y + 37.0);
        match self.icons.get(&app.id) {
            Some(Some((pixels, side))) => ui.gpu.rounded(c.dc, pixels, *side, middle, ICON, 0.0)?,
            // It has none, so its first letter has to do.
            Some(None) => {
                let area = (middle.0 - ICON / 2.0, middle.1 - ICON / 2.0, ICON, ICON);
                c.card(area, 11.0, &c.white(0.12)?);
                let letter: String = app.name.chars().take(1).flat_map(char::to_uppercase).collect();
                c.text.draw(c.dc, &letter, style(21.0, 650.0, Align::Center), area, &c.white(0.8)?)?;
            }
            // Still on its way.
            None => {}
        }
        c.text.draw(c.dc, &app.name, style(11.0, 520.0, Align::Center), (x + 7.0, y + 67.0, w - 14.0, 16.0), &c.white(0.85)?)?;
        let (pin, pinned) = (pin_at((x, y, w, h)), self.pins.contains(&app.id));
        if under {
            c.disc(pin, 9.0, &c.color((0.16, 0.16, 0.18), 0.92)?);
        }
        if pinned {
            tinted(c, &icons::PIN, pin, 13.0, BLUE, 1.0)?;
        } else if under {
            tinted(c, &icons::PIN_LINE, pin, 12.0, WHITE, 0.95)?;
        }
        Ok(())
    }

    fn pressed(&mut self, ui: &Ui, x: f32, y: f32) -> Result<bool> {
        let width = self.wide;
        if holds((PAD, FIELD_Y, width - PAD * 2.0, FIELD), x, y) {
            if draft::on_button(x, (PAD, width - PAD * 2.0)) && !self.draft.text.is_empty() {
                self.draft.take();
            }
            self.typing = true;
            self.changed(ui)?;
            return Ok(true);
        }
        self.held = self.at(x, y);
        let Some(place) = self.held else { return Ok(false) };
        let area = self.area(place);
        let pin = pin_at(area);
        if (x - pin.0).abs() <= NEAR && (y - pin.1).abs() <= NEAR {
            self.held = None;
            self.want = self.app(place).map(|a| Want::Pin(a.id.clone()));
            self.bead.press(ui, (left(width) + pin.0, pin.1), NEAR)?;
            return Ok(true);
        }
        let (x, y, w, h) = area;
        // Only what is in sight sinks under the finger.
        let (top, bottom) = ((y + 2.0).max(HEAD), (y + h - 2.0).min(HEAD + ROWS as f32 * TILE));
        self.bead.press_on(ui, (left(width) + x + 2.0, top, w - 4.0, bottom - top))?;
        Ok(true)
    }
}

impl Activity for Launcher {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide, TALL) } else { (PILL, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        if self.form == Form::Expanded && form != Form::Expanded {
            // Opened again, it starts from the top. Of the icons, only those that
            // are seen first then are worth their memory.
            self.draft.take();
            (self.typing, self.from, self.under, self.held) = (false, 0.0, None, None);
            let all = self.apps.as_deref().unwrap_or_default();
            self.found = (0..all.len()).collect();
            let first: HashSet<&str> = all.iter().take((ROWS + 1) * COLS).map(|a| a.id.as_str()).collect();
            self.icons.retain(|id, _| first.contains(id.as_str()));
            self.asked.clear();
        }
        if self.form != Form::Expanded && form == Form::Expanded {
            // Some may have been installed since.
            launcher::look();
        }
        self.form = form;
        self.draw(ui)?;
        self.card.show(ui, form == Form::Expanded)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if self.wide == col.width {
            return Ok(());
        }
        self.wide = col.width;
        self.card.resize(ui, (col.width, TALL))?;
        self.card.visual.SetOffset(ui.v3((col.from, 0.0)))?;
        self.draw(ui)
    }

    fn bead(&self) -> Option<&Bead> {
        Some(&self.bead)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        match what {
            Pointer::Down => return self.pressed(ui, x, y),
            Pointer::Move => {
                let under = self.at(x, y);
                if under != self.under {
                    self.under = under;
                    self.draw(ui)?;
                }
                return Ok(under.is_some());
            }
            Pointer::Up => {
                // Only where it was pressed, so moving away takes it back.
                let Some(place) = self.held.take() else { return Ok(false) };
                if self.at(x, y) == Some(place) {
                    self.start(ui, place)?;
                }
            }
        }
        Ok(true)
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        let deep = self.deep();
        if (by > 0.0 && self.from >= deep) || (by < 0.0 && self.from <= 0.0) || by == 0.0 {
            return Ok(false);
        }
        self.from = (self.from + by * SPEED).clamp(0.0, deep);
        // Another one is below the pointer now.
        (self.under, self.held) = (None, None);
        self.draw(ui)?;
        Ok(true)
    }

    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_fits_and_no_two_tiles_overlap() {
        assert!(TALL < crate::window::CANVAS.1);
        for width in [W, W + 60.0] {
            for i in 0..ROWS * COLS {
                let (x, y, w, h) = tile(i, width);
                assert!(x >= PAD - 0.01 && x + w <= width - PAD + 0.01 && y >= HEAD && y + h <= FIELD_Y);
                let on = (x + w / 2.0, y + h / 2.0);
                assert_eq!((0..ROWS * COLS).filter(|j| holds(tile(*j, width), on.0, on.1)).count(), 1);
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn open(names: &[&str]) -> (Ui, Shape, Launcher) {
        let ui = Ui::new(windows::UI::Composition::Compositor::new().unwrap(), 1.0, false, None).unwrap();
        let canvas = crate::window::CANVAS;
        let main = Shape::new(&ui, canvas, canvas.0 / 2.0, (W, 260.0)).unwrap();
        let mut card = Launcher::new(&ui, &main, &main).unwrap();
        card.typing = true;
        card.arrange(&ui, Form::Expanded).unwrap();
        let apps = names.iter().map(|n| App { name: (*n).into(), id: format!("no-such-app-{n}"), icon: String::new() });
        card.news(&ui, News::All(apps.collect())).unwrap();
        (ui, main, card)
    }

    #[cfg(target_os = "linux")]
    fn write(ui: &Ui, card: &mut Launcher, text: &str) {
        text.encode_utf16().for_each(|u| assert!(!card.key(ui, u).unwrap()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn enter_starts_what_was_looked_for() {
        let (ui, _main, mut card) = open(&["Mail", "Maps", "Music"]);
        // Nothing was looked for yet.
        write(&ui, &mut card, "\r");
        assert_eq!(card.take(), None);
        write(&ui, &mut card, "mus\r");
        assert_eq!(card.take(), Some(Want::Start("no-such-app-Music".into())));
        assert!(!card.typing() && card.take().is_none());
        // Nothing fits, so nothing starts.
        card.typing = true;
        write(&ui, &mut card, "xyz\r");
        assert_eq!(card.take(), None);
        write(&ui, &mut card, "\u{1b}");
        assert_eq!(card.take(), Some(Want::Close));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_click_starts_one_unless_the_pointer_moves_off_it() {
        let (ui, _main, mut card) = open(&["Mail", "Maps", "Music"]);
        let on = |i| { let (x, y, w, h) = tile(i, W); (x + w / 2.0, y + h / 2.0) };
        assert!(card.pointer(&ui, Pointer::Down, on(1).0, on(1).1).unwrap());
        card.pointer(&ui, Pointer::Up, on(1).0, on(1).1).unwrap();
        assert_eq!(card.take(), Some(Want::Start("no-such-app-Maps".into())));
        card.pointer(&ui, Pointer::Down, on(1).0, on(1).1).unwrap();
        card.pointer(&ui, Pointer::Up, on(2).0, on(2).1).unwrap();
        assert_eq!(card.take(), None);
        // There is none.
        assert!(!card.pointer(&ui, Pointer::Down, on(4).0, on(4).1).unwrap());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn pinned_ones_come_first() {
        let (ui, _main, mut card) = open(&["Mail", "Maps", "Music", "News"]);
        let names = |card: &Launcher| card.shown().map(|i| card.app(i).unwrap().name.clone()).collect::<Vec<_>>();
        // A click on its pin does not start it.
        let pin = pin_at(tile(2, W));
        card.pointer(&ui, Pointer::Down, pin.0, pin.1).unwrap();
        assert_eq!(card.take(), Some(Want::Pin("no-such-app-Music".into())));
        card.pointer(&ui, Pointer::Up, pin.0, pin.1).unwrap();
        assert_eq!(card.take(), None);
        // In the order they were pinned, and one that is gone leaves no gap.
        let pins = ["no-such-app-News", "gone", "no-such-app-Mail"].map(String::from);
        card.set_pins(&ui, &pins).unwrap();
        assert_eq!(names(&card), ["News", "Mail", "Maps", "Music"]);
        // Also when they are looked for again, and among those that fit as well.
        let apps = ["Mail", "Maps", "Music", "News"].map(|n| App { name: n.into(), id: format!("no-such-app-{n}"), icon: String::new() });
        card.news(&ui, News::All(apps.into())).unwrap();
        assert_eq!(names(&card), ["News", "Mail", "Maps", "Music"]);
        card.set_pins(&ui, &["no-such-app-Music".to_string()]).unwrap();
        write(&ui, &mut card, "m");
        assert_eq!(names(&card), ["Music", "Mail", "Maps"]);
        card.set_pins(&ui, &[]).unwrap();
        assert_eq!(names(&card), ["Mail", "Maps", "Music"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn it_scrolls_to_the_last_row() {
        let names: Vec<String> = (10..33).map(|i| format!("App {i}")).collect();
        let (ui, _main, mut card) = open(&names.iter().map(String::as_str).collect::<Vec<_>>());
        // 23 of them are five rows.
        assert_eq!((card.end(), card.shown()), (3, 0..10));
        assert!(!card.scroll(&ui, -48.0).unwrap());
        // A notch of a wheel is one row.
        for _ in 0..3 {
            assert!(card.scroll(&ui, 48.0).unwrap());
        }
        assert_eq!(card.shown(), 15..23);
        assert!(!card.scroll(&ui, 48.0).unwrap());
        // Also a small step moves them, so a row can be partly in sight.
        assert!(card.scroll(&ui, -5.0).unwrap());
        assert!(card.from < card.deep() && card.from > card.deep() - TILE);
        assert_eq!(card.shown(), 10..23);
        // What slid under the title is not there to press.
        let x = card.area(10).0 + 20.0;
        assert_eq!((card.at(x, HEAD + 1.0), card.at(x, HEAD - 1.0)), (Some(10), None));
        // What is typed is looked for from the top.
        write(&ui, &mut card, "app 3");
        assert_eq!((card.from, card.found.len()), (0.0, 3));
        // Closed, it forgets that.
        card.arrange(&ui, Form::Hidden).unwrap();
        assert_eq!((card.found.len(), card.typing(), card.draft.empty()), (23, false, true));
    }
}
