//! Files put down for a moment. Dropped here, they can be dragged out again one
//! by one or together, copied, pinned or taken off.

use super::parts::{icon, tinted};
use super::touch::Bead;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::i18n::{fill, tr};
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::shelf::{Item, List, Thumb};
use crate::ui::{Canvas, Layer, Ui};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::Result;

const PAD: f32 = 20.0;
const HEAD: f32 = 44.0;
const COLS: usize = 5;
/// Height of a tile, and rows shown at once. The rest scroll.
const TILE: f32 = 92.0;
const ROWS: usize = 2;
const THUMB: f32 = 48.0;
/// The place to drop them on while it is empty.
const ZONE: f32 = 116.0;
const GAP: f32 = 10.0;
const BUTTON: f32 = 36.0;
const FOOT: f32 = 16.0;
/// Width of the button that copies.
const COPY: f32 = 96.0;
const COMPACT: f32 = 118.0;
/// The button that clears it all: its top, height, and the room beside its text.
const CLEAR: (f32, f32, f32) = (11.0, 26.0, 13.0);
/// Half the side of the small buttons on a tile.
const NEAR: f32 = 11.0;
/// A press that moves further than this is a drag.
const FAR: f32 = 6.0;
const TWICE: Duration = Duration::from_millis(450);
/// Most and fewest letters of a name below its picture. It is cut until it fits.
const LETTERS: std::ops::RangeInclusive<usize> = 8..=20;
const BLUE: (f32, f32, f32) = (0.25, 0.6, 1.0);
const RED: (f32, f32, f32) = (1.0, 0.27, 0.23);
const WHITE: (f32, f32, f32) = (1.0, 1.0, 1.0);
type Area = (f32, f32, f32, f32);

/// What the user wants done with some of them.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Copy(Vec<PathBuf>),
    Drag(Vec<PathBuf>),
    Open(PathBuf),
}

/// Whether files are on their way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Haul {
    #[default]
    None,
    /// Dragged somewhere on the screen.
    Near,
    /// Right above the island.
    Above,
}

/// What was pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum On {
    Tile(u64),
    All,
}

pub struct Shelf {
    wide: f32,
    list: List,
    chosen: Vec<u64>,
    haul: Haul,
    /// How many rows it is scrolled down.
    from: usize,
    form: Form,
    card: Layer,
    pill: Layer,
    bubble: Layer,
    bead: Bead,
    held: Option<(On, (f32, f32))>,
    /// The tile below the pointer.
    under: Option<u64>,
    /// The last one that was clicked, for a second click.
    tapped: Option<(u64, Instant)>,
    want: Option<Want>,
    copied: bool,
    /// The button to clear it all was pressed once, and how wide it is.
    sure: bool,
    clear: f32,
}

fn lines(count: usize) -> usize {
    count.div_ceil(COLS)
}

fn tall(count: usize) -> f32 {
    if count == 0 {
        return HEAD + ZONE + FOOT;
    }
    HEAD + lines(count).min(ROWS) as f32 * TILE + GAP + BUTTON + FOOT
}

/// Where the tile at this place of those shown is.
fn tile(at: usize, width: f32) -> Area {
    let w = (width - PAD * 2.0) / COLS as f32;
    (PAD + (at % COLS) as f32 * w, HEAD + (at / COLS) as f32 * TILE, w, TILE)
}

/// Centres of its two small buttons: pin and take off.
fn corners((x, y, w, _): Area) -> [(f32, f32); 2] {
    [(x + 13.0, y + 13.0), (x + w - 13.0, y + 13.0)]
}

/// The two large buttons below the tiles.
fn buttons(count: usize, width: f32) -> [Area; 2] {
    let y = tall(count) - FOOT - BUTTON;
    let w = width - PAD * 2.0 - COPY - 8.0;
    [(PAD, y, w, BUTTON), (PAD + w + 8.0, y, COPY, BUTTON)]
}

fn holds((left, top, w, h): Area, x: f32, y: f32) -> bool {
    (left..left + w).contains(&x) && (top..top + h).contains(&y)
}

/// A long name without its middle, so it still shows what kind of file it is.
fn short(name: &str, letters: usize) -> String {
    let all: Vec<char> = name.chars().collect();
    if all.len() <= letters {
        return name.into();
    }
    let end = letters / 2 - 1;
    let start: String = all[..letters - end - 1].iter().collect();
    let rest: String = all[all.len() - end..].iter().collect();
    format!("{}\u{2026}{}", start.trim_end(), rest.trim_start())
}

pub fn count(n: usize) -> String {
    if n == 1 { tr("1 file").into() } else { fill(tr("{} files"), &[("", &n)]) }
}

impl Shelf {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape) -> Result<Self> {
        let me = Self {
            wide: W,
            list: List::default(),
            chosen: vec![],
            haul: Haul::None,
            from: 0,
            form: Form::Hidden,
            card: ui.layer((W, tall(0)), |_| Ok(()))?,
            pill: ui.layer((COMPACT, PILL), |_| Ok(()))?,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
            bead: Bead::new(ui, &main.content)?,
            held: None,
            under: None,
            tapped: None,
            want: None,
            copied: false,
            sure: false,
            clear: 0.0,
        };
        me.card.visual.SetOffset(ui.v3((left(W), 0.0)))?;
        me.pill.visual.SetOffset(ui.v3((left(COMPACT), 0.0)))?;
        for layer in [&me.card, &me.pill] {
            main.content.Children()?.InsertAtTop(&layer.visual)?;
        }
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        Ok(me)
    }

    pub fn items(&self) -> &[Item] {
        self.list.items()
    }

    /// Changes the list, and shows how it is now.
    pub fn change(&mut self, ui: &Ui, change: impl FnOnce(&mut List)) -> Result<()> {
        change(&mut self.list);
        self.chosen.retain(|id| self.list.get(*id).is_some());
        self.from = self.from.min(lines(self.items().len()).saturating_sub(ROWS));
        (self.sure, self.copied) = (false, false);
        self.draw(ui)
    }

    /// New ones arrived, which are the first now.
    pub fn arrived(&mut self, ui: &Ui) -> Result<()> {
        self.from = 0;
        self.draw(ui)?;
        if ui.motion && self.form == Form::Expanded { self.card.pulse(ui) } else { Ok(()) }
    }

    pub fn picture(&mut self, ui: &Ui, id: u64, thumb: Option<Thumb>) -> Result<()> {
        self.list.change(id, |i| i.thumb = thumb);
        self.draw(ui)
    }

    /// Files are dragged somewhere, or no longer.
    pub fn near(&mut self, ui: &Ui, on: bool) -> Result<()> {
        self.set_haul(ui, if on { Haul::Near } else { Haul::None })
    }

    /// They are above the island, or left it.
    pub fn above(&mut self, ui: &Ui, on: bool) -> Result<()> {
        if self.haul == Haul::None && !on {
            return Ok(());
        }
        self.set_haul(ui, if on { Haul::Above } else { Haul::Near })
    }

    fn set_haul(&mut self, ui: &Ui, to: Haul) -> Result<()> {
        if self.haul == to {
            return Ok(());
        }
        self.haul = to;
        self.draw(ui)
    }

    /// What was asked for since the last call.
    pub fn take(&mut self) -> Option<Want> {
        self.want.take()
    }

    pub fn unhover(&mut self, ui: &Ui) -> Result<()> {
        if self.under.take().is_some() { self.draw(ui) } else { Ok(()) }
    }

    /// The chosen ones in their order, or all, without those that are gone.
    fn picked(&self) -> Vec<PathBuf> {
        let these = |i: &&Item| !i.missing && (self.chosen.is_empty() || self.chosen.contains(&i.id));
        self.items().iter().filter(these).map(|i| i.path.clone()).collect()
    }

    /// The tile at this place, and where it is.
    fn at(&self, x: f32, y: f32) -> Option<(u64, Area)> {
        let shown = self.items().iter().skip(self.from * COLS).take(ROWS * COLS);
        shown.enumerate().map(|(i, item)| (item.id, tile(i, self.wide))).find(|(_, area)| holds(*area, x, y))
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        let n = self.items().len();
        match self.form {
            Form::Expanded => self.draw_card(ui),
            Form::Compact => self.pill.redraw(ui, |c| {
                tinted(c, &icons::SHELF, (PILL / 2.0 + 2.0, PILL / 2.0), 19.0, BLUE, 1.0)?;
                let area = (PILL + 4.0, 0.0, COMPACT - PILL - 18.0, PILL);
                c.text.draw(c.dc, &count(n), style(14.0, 600.0, Align::Right), area, &c.white(0.95)?)
            }),
            _ => self.bubble.redraw(ui, |c| {
                icon(c, &icons::SHELF, (PILL / 2.0 - 1.0, PILL / 2.0 + 1.0), 18.0, 0.85)?;
                let at = (PILL - 11.0, 11.5);
                c.disc(at, 6.6, &c.color(BLUE, 1.0)?);
                let area = (at.0 - 8.0, at.1 - 6.6, 16.0, 13.2);
                let said = if n > 9 { "9+".into() } else { n.to_string() };
                c.text.draw(c.dc, &said, style(if n > 9 { 7.5 } else { 9.5 }, 700.0, Align::Center), area, &c.color(WHITE, 1.0)?)
            }),
        }
    }

    fn draw_card(&mut self, ui: &Ui) -> Result<()> {
        let (n, width) = (self.items().len(), self.wide);
        let label = if self.sure { tr("Clear everything?") } else { tr("Clear all") };
        let look = style(12.5, 600.0, Align::Center);
        let clears = self.haul == Haul::None && self.items().iter().any(|i| !i.pinned);
        self.clear = if clears { ui.text.width(label, look)? + CLEAR.2 * 2.0 } else { 0.0 };
        let title = style(14.0, 650.0, Align::Left);
        let named = ui.text.width(tr("File shelf"), title)?;
        self.card.resize(ui, (width, tall(n)))?;
        self.card.redraw(ui, |c| {
            c.text.draw(c.dc, tr("File shelf"), title, (PAD + 2.0, 14.0, 160.0, 20.0), &c.white(0.95)?)?;
            if n > 0 {
                let chosen = self.chosen.len();
                let said = if chosen > 0 { fill(tr("{} chosen"), &[("", &chosen)]) } else { count(n) };
                c.text.draw(c.dc, &said, style(12.5, 520.0, Align::Left), (PAD + 12.0 + named, 14.5, 130.0, 20.0), &c.white(0.5)?)?;
            }
            if self.clear > 0.0 {
                let area = (width - PAD - self.clear, CLEAR.0, self.clear, CLEAR.1);
                c.pill(area, &c.white(0.1)?);
                c.text.draw(c.dc, label, look, area, &if self.sure { c.color(RED, 1.0)? } else { c.white(0.75)? })?;
            }
            if n == 0 {
                return self.draw_zone(c, (PAD, HEAD, width - PAD * 2.0, ZONE));
            }
            for (i, item) in self.items().iter().skip(self.from * COLS).take(ROWS * COLS).enumerate() {
                self.draw_tile(ui, c, item, tile(i, width))?;
            }
            self.draw_more(c, n, width)?;
            if self.haul != Haul::None {
                let [first, last] = buttons(n, width);
                return self.draw_zone(c, (first.0, first.1, last.0 + last.2 - first.0, BUTTON));
            }
            self.draw_buttons(c, n, width)
        })
    }

    /// The place that asks for files, and lights up below them.
    fn draw_zone(&self, c: &Canvas, area: Area) -> Result<()> {
        let (x, y, w, h) = area;
        let lit = self.haul == Haul::Above;
        let round = if h > BUTTON { 16.0 } else { h / 2.0 };
        c.card(area, round, &if lit { c.color(BLUE, 0.24)? } else { c.white(0.06)? });
        let line = (x + 0.75, y + 0.75, w - 1.5, h - 1.5);
        c.frame(line, round, 1.5, &if self.haul == Haul::None { c.white(0.12)? } else { c.color(BLUE, if lit { 1.0 } else { 0.55 })? });
        let said = match self.haul {
            Haul::None => tr("Drag files onto the island, or copy them"),
            Haul::Near => tr("Drop them here"),
            Haul::Above => tr("Let go to put them here"),
        };
        let ink = if self.haul == Haul::None { c.white(0.55)? } else { c.white(0.95)? };
        if h <= BUTTON {
            return c.text.draw(c.dc, said, style(13.5, 600.0, Align::Center), area, &ink);
        }
        let middle = (x + w / 2.0, y + h / 2.0 - 13.0);
        c.disc(middle, 21.0, &c.color(BLUE, if lit { 1.0 } else { 0.2 })?);
        tinted(c, &icons::DOWNLOAD, middle, 22.0, if lit { WHITE } else { BLUE }, 1.0)?;
        c.text.draw(c.dc, said, style(13.5, 560.0, Align::Center), (x, y + h / 2.0 + 17.0, w, 22.0), &ink)
    }

    fn draw_tile(&self, ui: &Ui, c: &Canvas, item: &Item, area: Area) -> Result<()> {
        let (x, y, w, h) = area;
        let chosen = self.chosen.contains(&item.id);
        let under = self.under == Some(item.id) && self.haul == Haul::None;
        let back = (x + 2.0, y + 2.0, w - 4.0, h - 4.0);
        if chosen {
            c.card(back, 14.0, &c.color(BLUE, 0.22)?);
            c.frame((x + 2.75, y + 2.75, w - 5.5, h - 5.5), 13.0, 1.5, &c.color(BLUE, 0.9)?);
        } else if under {
            c.card(back, 14.0, &c.white(0.09)?);
        }
        let middle = (x + w / 2.0, y + 38.0);
        match &item.thumb {
            Some((pixels, side)) => ui.gpu.rounded(c.dc, pixels, *side, middle, THUMB, 9.0)?,
            None => icon(c, &icons::TEXT, middle, 30.0, 0.4)?,
        }
        if item.missing {
            let mark = (middle.0 - 28.0, middle.1 - 9.0, 56.0, 18.0);
            c.pill(mark, &c.color(RED, 0.95)?);
            c.text.draw(c.dc, tr("Missing"), style(10.5, 650.0, Align::Center), mark, &c.color(WHITE, 1.0)?)?;
        }
        let ink = c.white(if item.missing { 0.4 } else { 0.85 })?;
        let (look, name) = (style(11.0, 520.0, Align::Center), item.name());
        let mut said = name.clone();
        for letters in LETTERS.rev() {
            said = short(&name, letters);
            if ui.text.width(&said, look)? <= w - 6.0 {
                break;
            }
        }
        c.text.draw(c.dc, &said, look, (x + 1.0, y + 67.0, w - 2.0, 16.0), &ink)?;
        let [pin, off] = corners(area);
        if under {
            for at in [pin, off] {
                c.disc(at, 9.0, &c.color((0.16, 0.16, 0.18), 0.92)?);
            }
            tinted(c, &icons::CROSS, off, 11.0, WHITE, 0.95)?;
        }
        if item.pinned {
            tinted(c, &icons::PIN, pin, 13.0, BLUE, 1.0)?;
        } else if under {
            tinted(c, &icons::PIN_LINE, pin, 12.0, WHITE, 0.95)?;
        }
        Ok(())
    }

    /// Dots that say how far it is scrolled.
    fn draw_more(&self, c: &Canvas, n: usize, width: f32) -> Result<()> {
        let pages = lines(n).saturating_sub(ROWS) + 1;
        if pages < 2 {
            return Ok(());
        }
        let y = tall(n) - FOOT - BUTTON - GAP / 2.0;
        let first = width / 2.0 - (pages - 1) as f32 * 4.0;
        for i in 0..pages {
            c.disc((first + i as f32 * 8.0, y), 2.0, &c.white(if i == self.from { 0.9 } else { 0.25 })?);
        }
        Ok(())
    }

    fn draw_buttons(&self, c: &Canvas, n: usize, width: f32) -> Result<()> {
        let [all, copy] = buttons(n, width);
        let bold = style(14.0, 640.0, Align::Center);
        let said = match self.chosen.len() {
            0 if n == 1 => tr("Drag it out").into(),
            0 => fill(tr("Drag all {}"), &[("", &n)]),
            some => fill(tr("Drag {} chosen"), &[("", &some)]),
        };
        c.pill(all, &c.color(BLUE, 1.0)?);
        c.text.draw(c.dc, &said, bold, all, &c.color(WHITE, 1.0)?)?;
        c.pill(copy, &c.white(0.13)?);
        c.text.draw(c.dc, if self.copied { tr("Copied") } else { tr("Copy") }, bold, copy, &c.white(0.95)?)
    }

    fn pressed(&mut self, ui: &Ui, x: f32, y: f32) -> Result<bool> {
        let (n, width) = (self.items().len(), self.wide);
        let sure = std::mem::take(&mut self.sure);
        let clear = (width - PAD - self.clear, CLEAR.0 - 4.0, self.clear, CLEAR.1 + 8.0);
        if self.clear > 0.0 && holds(clear, x, y) {
            // The first press only asks.
            if sure {
                self.change(ui, |list| list.remove(|i| !i.pinned))?;
            } else {
                self.sure = true;
                self.draw(ui)?;
            }
            return Ok(true);
        }
        if n == 0 {
            return Ok(false);
        }
        let [all, copy] = buttons(n, width);
        for (area, on) in [(all, true), (copy, false)] {
            if holds(area, x, y) {
                self.bead.press_on(ui, (left(width) + area.0, area.1, area.2, area.3))?;
                if on {
                    self.held = Some((On::All, (x, y)));
                } else {
                    let some = self.picked();
                    self.copied = !some.is_empty();
                    self.want = self.copied.then_some(Want::Copy(some));
                }
                self.draw(ui)?;
                return Ok(true);
            }
        }
        let Some((id, area)) = self.at(x, y) else {
            // Beside the tiles nothing stays chosen.
            let some = !self.chosen.is_empty();
            self.chosen.clear();
            if some || sure {
                self.draw(ui)?;
            }
            return Ok(some);
        };
        let on = |at: (f32, f32)| (x - at.0).abs() <= NEAR && (y - at.1).abs() <= NEAR;
        let [pin, off] = corners(area);
        if on(pin) {
            self.change(ui, |list| list.pin(id))?;
        } else if on(off) {
            self.change(ui, |list| list.remove(|i| i.id == id))?;
        } else {
            self.held = Some((On::Tile(id), (x, y)));
        }
        Ok(true)
    }

    /// Takes what is held out of the island.
    fn drag(&mut self, on: On) {
        let some = match on {
            // One that is not chosen goes alone.
            On::Tile(id) if !self.chosen.contains(&id) => {
                self.list.get(id).filter(|i| !i.missing).map(|i| i.path.clone()).into_iter().collect()
            }
            _ => self.picked(),
        };
        self.tapped = None;
        self.want = (!some.is_empty()).then_some(Want::Drag(some));
    }

    fn tap(&mut self, ui: &Ui, id: u64) -> Result<()> {
        let again = self.tapped.take().is_some_and(|(last, at)| last == id && at.elapsed() < TWICE);
        if again {
            self.chosen.retain(|c| *c != id);
            self.want = self.list.get(id).filter(|i| !i.missing).map(|i| Want::Open(i.path.clone()));
        } else {
            self.tapped = Some((id, Instant::now()));
            match self.chosen.iter().position(|c| *c == id) {
                Some(at) => _ = self.chosen.remove(at),
                None => self.chosen.push(id),
            }
        }
        self.copied = false;
        self.draw(ui)
    }
}

impl Activity for Shelf {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide, tall(self.items().len())) } else { (COMPACT, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        if form == Form::Expanded && self.form != Form::Expanded {
            crate::sources::shelf::look(self.items());
        } else if form != Form::Expanded && self.form == Form::Expanded {
            // Opened again, it starts anew.
            self.chosen.clear();
            (self.held, self.under, self.tapped, self.copied, self.sure, self.from) = (None, None, None, false, false, 0);
        }
        self.form = form;
        self.draw(ui)?;
        self.pill.show(ui, form == Form::Compact)?;
        self.card.show(ui, form == Form::Expanded)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if self.wide == col.width {
            return Ok(());
        }
        self.wide = col.width;
        self.card.resize(ui, (col.width, tall(self.items().len())))?;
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
                if let Some((on, from)) = self.held {
                    if (x - from.0).hypot(y - from.1) > FAR {
                        self.held = None;
                        self.drag(on);
                    }
                    return Ok(true);
                }
                let under = self.at(x, y).map(|t| t.0);
                if under != self.under {
                    self.under = under;
                    self.draw(ui)?;
                }
                Ok(false)
            }
            Pointer::Up => {
                let Some((on, _)) = self.held.take() else { return Ok(false) };
                if let On::Tile(id) = on {
                    self.tap(ui, id)?;
                }
                Ok(true)
            }
        }
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        let end = lines(self.items().len()).saturating_sub(ROWS);
        let to = if by > 0.0 { (self.from + 1).min(end) } else { self.from.saturating_sub(usize::from(by < 0.0)) };
        if to == self.from {
            return Ok(false);
        }
        self.from = to;
        self.under = None;
        self.draw(ui)?;
        Ok(true)
    }

    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_grows_with_the_files_up_to_a_limit() {
        assert_eq!(tall(1), tall(COLS));
        assert!(tall(COLS + 1) > tall(COLS));
        assert_eq!(tall(COLS * ROWS), tall(COLS * ROWS * 3));
        // It never needs more room than there always is.
        assert!(tall(60) < crate::window::CANVAS.1 - 40.0);
    }

    #[test]
    fn nothing_on_it_overlaps() {
        for width in [W, W * 1.4] {
            let last = tile(COLS * ROWS - 1, width);
            assert!(last.0 + last.2 <= width - PAD + 0.1);
            let [all, copy] = buttons(COLS * ROWS, width);
            assert!(last.1 + last.3 <= all.1 && all.0 + all.2 < copy.0 && copy.0 + copy.2 <= width - PAD + 0.1);
            let [pin, off] = corners(tile(0, width));
            assert!(off.0 - pin.0 > NEAR * 2.0);
        }
    }

    #[test]
    fn a_long_name_keeps_its_end() {
        assert_eq!(short("notes.txt", 13), "notes.txt");
        let cut = short("holiday photos from the beach.jpeg", 13);
        assert!(cut.starts_with("holiday") && cut.ends_with(".jpeg") && cut.contains('\u{2026}'), "{cut}");
        assert!(cut.chars().count() <= 13);
        for letters in LETTERS {
            assert!(short("\u{1f338}a very long name indeed.tar.gz", letters).chars().count() <= letters);
        }
    }
    /// The open card with these files, and what it is drawn on.
    #[cfg(target_os = "linux")]
    fn open(names: &[&str]) -> (Ui, Shape, Shelf) {
        let ui = Ui::new(windows::UI::Composition::Compositor::new().unwrap(), 1.0, false, None).unwrap();
        let canvas = crate::window::CANVAS;
        let main = Shape::new(&ui, canvas, canvas.0 / 2.0, (W, 260.0)).unwrap();
        let mut card = Shelf::new(&ui, &main, &main).unwrap();
        card.change(&ui, |list| list.add(names.iter().map(|n| path(n)).collect(), false)).unwrap();
        card.arrange(&ui, Form::Expanded).unwrap();
        (ui, main, card)
    }

    #[cfg(target_os = "linux")]
    fn path(name: &str) -> PathBuf {
        PathBuf::from("/shelf").join(name)
    }

    #[cfg(target_os = "linux")]
    fn press(card: &mut Shelf, ui: &Ui, at: (f32, f32), to: (f32, f32)) {
        card.pointer(ui, Pointer::Down, at.0, at.1).unwrap();
        card.pointer(ui, Pointer::Move, to.0, to.1).unwrap();
        card.pointer(ui, Pointer::Up, to.0, to.1).unwrap();
    }

    /// The picture on the tile at this place.
    #[cfg(target_os = "linux")]
    fn middle(at: usize) -> (f32, f32) {
        let (x, y, w, _) = tile(at, W);
        (x + w / 2.0, y + 40.0)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn one_goes_alone_and_chosen_ones_go_together() {
        let (ui, _main, mut card) = open(&["a", "b", "c"]);
        let away = (300.0, 390.0);
        press(&mut card, &ui, middle(1), away);
        assert_eq!((card.take(), card.take()), (Some(Want::Drag(vec![path("b")])), None));
        for at in [0, 2] {
            press(&mut card, &ui, middle(at), middle(at));
        }
        assert_eq!(card.take(), None);
        press(&mut card, &ui, middle(2), away);
        assert_eq!(card.take(), Some(Want::Drag(vec![path("a"), path("c")])));
        // One that is not chosen still goes alone.
        press(&mut card, &ui, middle(1), away);
        assert_eq!(card.take(), Some(Want::Drag(vec![path("b")])));
        let [_, copy] = buttons(3, W);
        press(&mut card, &ui, (copy.0 + 9.0, copy.1 + 9.0), (copy.0 + 9.0, copy.1 + 9.0));
        assert_eq!(card.take(), Some(Want::Copy(vec![path("a"), path("c")])));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_second_click_opens_and_what_is_missing_stays() {
        let (ui, _main, mut card) = open(&["a", "b"]);
        press(&mut card, &ui, middle(0), middle(0));
        press(&mut card, &ui, middle(0), middle(0));
        assert_eq!(card.take(), Some(Want::Open(path("a"))));
        let gone = card.items()[0].id;
        card.change(&ui, |list| list.missing(&[gone])).unwrap();
        press(&mut card, &ui, middle(0), (300.0, 390.0));
        assert_eq!(card.take(), None);
        let [all, _] = buttons(2, W);
        press(&mut card, &ui, (all.0 + 9.0, all.1 + 9.0), (300.0, 390.0));
        assert_eq!(card.take(), Some(Want::Drag(vec![path("b")])));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn clearing_takes_two_presses_and_leaves_what_is_pinned() {
        let (ui, _main, mut card) = open(&["a", "b", "c"]);
        let [pin, _] = corners(tile(1, W));
        press(&mut card, &ui, pin, pin);
        let [_, off] = corners(tile(2, W));
        press(&mut card, &ui, off, off);
        assert_eq!(card.items().len(), 2);
        let clear = (W - PAD - 10.0, CLEAR.0 + 8.0);
        press(&mut card, &ui, clear, clear);
        assert_eq!(card.items().len(), 2);
        press(&mut card, &ui, clear, clear);
        assert_eq!(card.items().iter().map(|i| i.path.clone()).collect::<Vec<_>>(), [path("b")]);
        assert_eq!(card.take(), None);
    }
}
