//! What was copied lately. A click copies it again, and a drag takes it into
//! another app.

use super::draft::{self, Draft, Key, FIELD};
use super::history::{line, Entry, History};
use super::parts::{icon, tinted};
use super::touch::Bead;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::i18n::{fill, tr};
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::sources::clips::{Clip, What};
use crate::sources::pins;
use crate::ui::{Canvas, Layer, Ui};
use std::path::PathBuf;
use windows::core::Result;

const PAD: f32 = 22.0;
const HEAD: f32 = 42.0;
const ROW: f32 = 36.0;
/// Rows shown at once. The rest scroll.
const ROWS: usize = 5;
const GAP: f32 = 8.0;
const FOOT: f32 = 16.0;
const COMPACT: f32 = 204.0;
const SIGN_X: f32 = PAD + 13.0;
/// Side of a small picture.
const THUMB: f32 = 27.0;
const TEXT_X: f32 = PAD + 36.0;
/// Half the room around a button that still counts.
const NEAR: f32 = 16.0;
/// The button that clears it all: its top, height, and the room beside its text.
const CLEAR: (f32, f32, f32) = (11.0, 26.0, 13.0);
/// A press that moves further than this is a drag.
const FAR: f32 = 6.0;
const GREEN: (f32, f32, f32) = (0.19, 0.82, 0.35);
const BLUE: (f32, f32, f32) = (0.39, 0.7, 1.0);
const RED: (f32, f32, f32) = (1.0, 0.27, 0.23);

/// What the user wants done with one of them.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Copy(What),
    Drag(What),
}

/// Whether what is pinned is saved.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Saving {
    #[default]
    Off,
    /// What was saved before is still being read, and must not be written over.
    Reading,
    On,
    /// It could not be read or written.
    Broken,
}

fn rows(count: usize) -> usize {
    // An empty list still says that it is.
    count.clamp(1, ROWS)
}

/// Top of the text field.
fn field(count: usize) -> f32 {
    HEAD + rows(count) as f32 * ROW + GAP
}

fn tall(count: usize) -> f32 {
    field(count) + FIELD + FOOT
}

/// How far down the list can be scrolled.
fn end(count: usize) -> f32 {
    count.saturating_sub(ROWS) as f32 * ROW
}

fn cross_x(width: f32) -> f32 {
    width - PAD - 10.0
}

fn pin_x(width: f32) -> f32 {
    cross_x(width) - 32.0
}

pub struct Clips {
    /// Width of the open card.
    wide_card: f32,
    history: History,
    saving: Saving,
    /// Where what is pinned is saved.
    folder: PathBuf,
    /// Those that fit to what was typed, in the order they are shown.
    found: Vec<u64>,
    draft: Draft,
    typing: bool,
    /// How far the list is scrolled.
    from: f32,
    form: Form,
    card: Layer,
    /// The card is only ever opened, so this stays empty.
    bubble: Layer,
    bead: Bead,
    /// The one held down, and where it was pressed.
    held: Option<(u64, (f32, f32))>,
    want: Option<Want>,
    /// The one that was put back on the clipboard.
    copied: Option<u64>,
    /// The button to clear it all was pressed once, and how wide it is.
    sure: bool,
    clear: f32,
    /// There was no room to pin another.
    full: bool,
}

impl Clips {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape) -> Result<Self> {
        let me = Self {
            wide_card: W,
            history: History::default(),
            saving: Saving::Off,
            folder: pins::folder(),
            found: vec![],
            draft: Draft::default(),
            typing: false,
            from: 0.0,
            form: Form::Hidden,
            card: ui.layer((W, tall(0)), |_| Ok(()))?,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
            bead: Bead::new(ui, &main.content)?,
            held: None,
            want: None,
            copied: None,
            sure: false,
            clear: 0.0,
            full: false,
        };
        me.card.visual.SetOffset(ui.v3((left(W), 0.0)))?;
        main.content.Children()?.InsertAtTop(&me.card.visual)?;
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        Ok(me)
    }

    /// Something was copied.
    pub fn add(&mut self, ui: &Ui, clip: Clip) -> Result<()> {
        let id = self.history.add(clip);
        self.copied = self.copied.filter(|c| *c == id);
        self.changed(ui)
    }

    /// Lets go of everything, as this was switched off. What was saved stays.
    pub fn forget(&mut self, ui: &Ui) -> Result<()> {
        self.history.clear();
        (self.saving, self.typing, self.copied, self.held, self.want) = (Saving::Off, false, None, None, None);
        self.draft.take();
        self.changed(ui)
    }

    /// Starts to save what is pinned, or stops and deletes what was saved.
    pub fn save_pins(&mut self, on: bool) {
        if on {
            self.saving = Saving::Reading;
            pins::open(self.folder.clone());
        } else {
            self.saving = if pins::forget(&self.folder).is_ok() { Saving::Off } else { Saving::Broken };
        }
    }

    /// Whether what is pinned could not be read or saved.
    pub fn broken(&self) -> bool {
        self.saving == Saving::Broken
    }

    /// What was saved has been read.
    pub fn saved(&mut self, ui: &Ui, saved: Option<Vec<Clip>>) -> Result<()> {
        if self.saving != Saving::Reading {
            return Ok(());
        }
        let Some(saved) = saved else {
            self.saving = Saving::Broken;
            return Ok(());
        };
        self.saving = Saving::On;
        self.history.restore(saved);
        self.keep();
        self.changed(ui)
    }

    /// Saves what is pinned now.
    fn keep(&mut self) {
        if self.saving == Saving::On && pins::save(&self.folder, &self.history.pinned()).is_err() {
            self.saving = Saving::Broken;
        }
    }

    /// Clears everything, also what was saved.
    pub fn clear_all(&mut self, ui: &Ui) -> Result<()> {
        self.history.clear();
        (self.copied, self.held, self.full) = (None, None, false);
        // Also when that is still being read, could not be, or is switched off
        // while some are left from before.
        let gone = pins::forget(&self.folder).is_ok();
        self.saving = match (gone, self.saving) {
            (false, _) => Saving::Broken,
            (true, Saving::Off) => Saving::Off,
            (true, _) => Saving::On,
        };
        self.changed(ui)
    }

    pub fn empty(&self) -> bool {
        self.history.entries().is_empty()
    }

    /// What was asked for since the last call.
    pub fn take(&mut self) -> Option<Want> {
        self.want.take()
    }

    pub fn typing(&self) -> bool {
        self.typing
    }

    pub fn stop_typing(&mut self, ui: &Ui) -> Result<()> {
        self.typing = false;
        self.draw(ui)
    }

    /// Opened to search at once.
    pub fn search(&mut self, ui: &Ui) -> Result<()> {
        self.draft.take();
        self.typing = true;
        self.from = 0.0;
        self.changed(ui)
    }

    /// Takes a typed key. True when the clipboard is wanted.
    pub fn key(&mut self, ui: &Ui, unit: u16) -> Result<bool> {
        if !self.typing {
            return Ok(false);
        }
        match self.draft.key(unit) {
            Key::Paste => return Ok(true),
            Key::Changed => self.typed(ui)?,
            // The first one, as it is what was looked for.
            Key::Send => match self.found.first() {
                Some(id) => self.copy(ui, *id)?,
                None => self.stop_typing(ui)?,
            },
            Key::Leave => self.stop_typing(ui)?,
            Key::Nothing => {}
        }
        Ok(false)
    }

    pub fn paste(&mut self, ui: &Ui, text: &str) -> Result<()> {
        if self.typing && self.draft.put(text) == Key::Changed {
            self.typed(ui)?;
        }
        Ok(())
    }

    fn typed(&mut self, ui: &Ui) -> Result<()> {
        self.from = 0.0;
        self.changed(ui)
    }

    fn copy(&mut self, ui: &Ui, id: u64) -> Result<()> {
        if let Some(entry) = self.history.get(id) {
            self.want = Some(Want::Copy(entry.clip.what.clone()));
            self.copied = Some(id);
        }
        // The keyboard goes back to the app it will be pasted in.
        self.stop_typing(ui)
    }

    /// Looks again which ones to show, and shows them.
    fn changed(&mut self, ui: &Ui) -> Result<()> {
        self.found = self.history.find(&self.draft.text, tr("Picture"));
        self.from = self.from.min(end(self.found.len()));
        self.draw(ui)
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        if self.form != Form::Expanded {
            return Ok(());
        }
        let (count, width) = (self.found.len(), self.wide_card);
        let label = if self.sure { tr("Clear everything?") } else { tr("Clear all") };
        let look = style(12.5, 600.0, Align::Center);
        self.clear = if self.empty() { 0.0 } else { ui.text.width(label, look)? + CLEAR.2 * 2.0 };
        self.card.resize(ui, (width, tall(count)))?;
        let first = (self.from / ROW).round() as usize;
        self.card.redraw(ui, |c| {
            c.text.draw(c.dc, tr("Clipboard"), style(14.0, 650.0, Align::Left), (PAD, 14.0, 130.0, 20.0), &c.white(0.95)?)?;
            if self.clear > 0.0 {
                let (top, high, _) = CLEAR;
                let area = (width - PAD - self.clear, top, self.clear, high);
                c.pill(area, &c.white(0.1)?);
                c.text.draw(c.dc, label, look, area, &if self.sure { c.color(RED, 1.0)? } else { c.white(0.75)? })?;
            }
            if self.full {
                let area = (PAD + 130.0, 14.0, width - PAD * 2.0 - 140.0 - self.clear, 20.0);
                c.text.draw(c.dc, tr("Too much is pinned"), style(12.5, 560.0, Align::Right), area, &c.white(0.6)?)?;
            }
            for (i, id) in self.found.iter().skip(first).take(ROWS).enumerate() {
                if let Some(entry) = self.history.get(*id) {
                    let y = HEAD + (i as f32 + 0.5) * ROW;
                    draw_entry(ui, c, entry, self.copied == Some(*id), width, y)?;
                }
            }
            if count == 0 {
                let said = if self.empty() { tr("Copy something, and it appears here") } else { tr("Nothing found") };
                let area = (PAD, HEAD, width - PAD * 2.0, ROW);
                c.text.draw(c.dc, said, style(13.5, 500.0, Align::Left), area, &c.white(0.45)?)?;
            }
            draft::search(c, &self.draft, self.typing, tr("Search"), (PAD, field(count), width - PAD * 2.0))
        })
    }

    fn pressed(&mut self, ui: &Ui, x: f32, y: f32) -> Result<bool> {
        let (count, width) = (self.found.len(), self.wide_card);
        let sure = std::mem::take(&mut self.sure);
        self.full = false;
        let (top, high, _) = CLEAR;
        if self.clear > 0.0 && (top - 4.0..top + high + 4.0).contains(&y) && (width - PAD - self.clear..width - PAD).contains(&x) {
            // The first press only asks.
            if sure {
                self.clear_all(ui)?;
            } else {
                self.sure = true;
                self.draw(ui)?;
            }
            return Ok(true);
        }
        let used = self.pressed_below(ui, x, y, count)?;
        if sure && !used {
            self.draw(ui)?;
        }
        Ok(used)
    }

    /// A press on the field or a row.
    fn pressed_below(&mut self, ui: &Ui, x: f32, y: f32, count: usize) -> Result<bool> {
        let width = self.wide_card;
        let top = field(count);
        if (top..top + FIELD).contains(&y) && (PAD..width - PAD).contains(&x) {
            if draft::on_button(x, (PAD, width - PAD * 2.0)) && !self.draft.text.is_empty() {
                self.draft.take();
                self.typed(ui)?;
            } else {
                self.typing = true;
                self.draw(ui)?;
            }
            return Ok(true);
        }
        let row = ((y - HEAD) / ROW).floor();
        if row < 0.0 || row >= rows(count) as f32 {
            return Ok(false);
        }
        let Some(id) = self.found.get((self.from / ROW).round() as usize + row as usize).copied() else { return Ok(false) };
        let middle = HEAD + (row + 0.5) * ROW;
        let button = [pin_x(width), cross_x(width)].into_iter().find(|b| (x - b).abs() <= NEAR);
        let Some(button) = button else {
            self.held = Some((id, (x, y)));
            self.bead.press_on(ui, (left(width) + PAD - 8.0, middle - ROW / 2.0 + 1.0, pin_x(width) - NEAR - PAD + 6.0, ROW - 2.0))?;
            self.draw(ui)?;
            return Ok(true);
        };
        self.bead.press(ui, (left(width) + button, middle), NEAR)?;
        let pinned = self.history.get(id).is_some_and(|e| e.pinned);
        if button == cross_x(width) {
            self.history.remove(id);
        } else {
            self.full = !self.history.pin(id);
        }
        if pinned || button == pin_x(width) {
            self.keep();
        }
        self.changed(ui)?;
        Ok(true)
    }
}

/// The start of a text, or what a picture is.
fn says(clip: &Clip) -> String {
    match &clip.what {
        What::Text(text) => line(text),
        What::Picture(_) => {
            let (w, h) = clip.size;
            format!("{} \u{b7} {}", tr("Picture"), fill("{w} \u{d7} {h}", &[("w", &w), ("h", &h)]))
        }
    }
}

fn draw_entry(ui: &Ui, c: &Canvas, entry: &Entry, copied: bool, width: f32, y: f32) -> Result<()> {
    let clip = &entry.clip;
    if copied {
        c.disc((SIGN_X, y), 10.0, &c.color(GREEN, 1.0)?);
        tinted(c, &icons::CHECK, (SIGN_X, y), 15.0, (1.0, 1.0, 1.0), 1.0)?;
    } else if let Some((pixels, side)) = &clip.thumb {
        ui.gpu.rounded(c.dc, pixels, *side, (SIGN_X, y), THUMB, 6.0)?;
    } else {
        icon(c, if clip.what.link().is_some() { &icons::LINK } else { &icons::TEXT }, (SIGN_X, y), 18.0, 0.55)?;
    }
    let area = (TEXT_X, y - 10.0, pin_x(width) - NEAR - TEXT_X, 20.0);
    c.text.draw(c.dc, &says(clip), style(13.5, 520.0, Align::Left), area, &c.white(0.95)?)?;
    if entry.pinned {
        tinted(c, &icons::PIN, (pin_x(width), y), 17.0, BLUE, 1.0)?;
    } else {
        icon(c, &icons::PIN_LINE, (pin_x(width), y), 17.0, 0.35)?;
    }
    icon(c, &icons::CROSS, (cross_x(width), y), 15.0, 0.4)
}

impl Activity for Clips {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        // Pictures are found by what they are called, which may have changed.
        self.changed(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (self.wide_card, tall(self.found.len())) } else { (COMPACT, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        if self.form == Form::Expanded && form != Form::Expanded {
            // Opened again, it starts from the top.
            (self.typing, self.sure, self.full, self.copied, self.held) = (false, false, false, None, None);
            self.from = 0.0;
            if !self.draft.text.is_empty() {
                self.draft.take();
                self.found = self.history.find("", "");
            }
        }
        self.form = form;
        self.draw(ui)?;
        self.card.show(ui, form == Form::Expanded)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if self.wide_card == col.width {
            return Ok(());
        }
        self.wide_card = col.width;
        self.card.resize(ui, (col.width, tall(self.found.len())))?;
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
                let Some((id, from)) = self.held else { return Ok(false) };
                if (x - from.0).hypot(y - from.1) > FAR {
                    self.held = None;
                    self.want = self.history.get(id).map(|e| Want::Drag(e.clip.what.clone()));
                }
            }
            Pointer::Up => {
                let Some((id, _)) = self.held.take() else { return Ok(false) };
                self.copy(ui, id)?;
            }
        }
        Ok(true)
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        let to = (self.from + by).clamp(0.0, end(self.found.len()));
        if to == self.from {
            return Ok(false);
        }
        self.from = to;
        self.draw(ui)?;
        Ok(true)
    }

    fn open(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_grows_with_the_list_up_to_a_limit() {
        assert_eq!(tall(0), tall(1));
        assert!(tall(2) > tall(1));
        assert_eq!(tall(ROWS), tall(ROWS + 7));
        assert_eq!((end(ROWS), end(ROWS + 2)), (0.0, ROW * 2.0));
        // It never needs more room than there always is.
        assert!(tall(ROWS) < crate::window::CANVAS.1);
    }

    /// The open card with these, the last one on top, and what it is drawn on.
    #[cfg(target_os = "linux")]
    fn open(name: &str, texts: &[&str]) -> (Ui, Shape, Clips) {
        let ui = Ui::new(windows::UI::Composition::Compositor::new().unwrap(), 1.0, false, None).unwrap();
        let canvas = crate::window::CANVAS;
        let main = Shape::new(&ui, canvas, canvas.0 / 2.0, (W, 260.0)).unwrap();
        let mut card = Clips::new(&ui, &main, &main).unwrap();
        // Never the one of whoever runs this.
        card.folder = std::env::temp_dir().join(format!("skylight-card-{name}-{}", std::process::id()));
        for text in texts {
            card.add(&ui, Clip::new(What::Text((*text).into())).unwrap()).unwrap();
        }
        card.arrange(&ui, Form::Expanded).unwrap();
        (ui, main, card)
    }

    #[cfg(target_os = "linux")]
    fn row(n: usize) -> f32 {
        HEAD + (n as f32 + 0.5) * ROW
    }

    #[cfg(target_os = "linux")]
    fn shown(card: &Clips) -> Vec<String> {
        card.found.iter().map(|id| says(&card.history.get(*id).unwrap().clip)).collect()
    }

    #[cfg(target_os = "linux")]
    fn text(text: &str) -> What {
        What::Text(text.into())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_click_copies_and_a_drag_takes_it_out() {
        let (ui, _main, mut card) = open("click", &["one", "two", "three"]);
        assert_eq!(shown(&card), ["three", "two", "one"]);
        assert!(card.pointer(&ui, Pointer::Down, 100.0, row(1)).unwrap());
        // A hand is never quite still.
        card.pointer(&ui, Pointer::Move, 103.0, row(1) + 2.0).unwrap();
        assert_eq!(card.take(), None);
        card.pointer(&ui, Pointer::Up, 103.0, row(1)).unwrap();
        assert_eq!((card.take(), card.take()), (Some(Want::Copy(text("two"))), None));

        card.pointer(&ui, Pointer::Down, 100.0, row(2)).unwrap();
        card.pointer(&ui, Pointer::Move, 100.0, row(2) + 20.0).unwrap();
        assert_eq!(card.take(), Some(Want::Drag(text("one"))));
        card.pointer(&ui, Pointer::Move, 100.0, row(2) + 90.0).unwrap();
        card.pointer(&ui, Pointer::Up, 100.0, row(2) + 90.0).unwrap();
        assert_eq!(card.take(), None);
        // Below the last one is nothing.
        assert!(!card.pointer(&ui, Pointer::Down, 100.0, 1000.0).unwrap());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_buttons_pin_and_remove() {
        let (ui, _main, mut card) = open("buttons", &["one", "two", "three"]);
        assert!(card.pointer(&ui, Pointer::Down, pin_x(W), row(2)).unwrap());
        card.pointer(&ui, Pointer::Up, pin_x(W), row(2)).unwrap();
        assert_eq!(shown(&card), ["one", "three", "two"]);
        card.pointer(&ui, Pointer::Down, cross_x(W), row(1)).unwrap();
        assert_eq!((shown(&card), card.take()), (vec!["one".to_string(), "two".into()], None));
        // Nothing was saved, as nobody asked for it.
        assert!(!card.folder.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn typing_finds_and_enter_copies() {
        let (ui, _main, mut card) = open("typing", &["Apple pie", "banana", "apple"]);
        // Not before the field has the keyboard.
        card.key(&ui, b'p'.into()).unwrap();
        assert_eq!(shown(&card).len(), 3);
        card.search(&ui).unwrap();
        for unit in "PIE".encode_utf16() {
            card.key(&ui, unit).unwrap();
        }
        assert_eq!(shown(&card), ["Apple pie"]);
        card.key(&ui, 13).unwrap();
        assert_eq!(card.take(), Some(Want::Copy(text("Apple pie"))));
        assert!(!card.typing());
        // The cross in the field shows them all again.
        card.pointer(&ui, Pointer::Down, W - PAD - 10.0, field(1) + 10.0).unwrap();
        assert_eq!(shown(&card).len(), 3);
        card.search(&ui).unwrap();
        card.key(&ui, b'z'.into()).unwrap();
        card.key(&ui, b'z'.into()).unwrap();
        card.key(&ui, 13).unwrap();
        assert_eq!((card.take(), card.typing()), (None, false));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn clearing_it_all_takes_two_presses() {
        let (ui, _main, mut card) = open("clearing", &["one", "two"]);
        card.saving = Saving::On;
        card.pointer(&ui, Pointer::Down, pin_x(W), row(0)).unwrap();
        assert!(card.folder.join("pinned.json").exists());
        let press = |card: &mut Clips| card.pointer(&ui, Pointer::Down, W - PAD - 10.0, 20.0).unwrap();
        assert!(press(&mut card));
        assert_eq!(shown(&card).len(), 2);
        // Anything else in between, and it asks anew.
        card.pointer(&ui, Pointer::Down, 100.0, row(1)).unwrap();
        assert!(press(&mut card));
        assert_eq!(shown(&card).len(), 2);
        assert!(press(&mut card));
        assert!(card.empty() && !card.folder.exists());
        // Without anything to clear there is no button.
        assert!(!press(&mut card));
    }

    #[test]
    fn a_picture_says_how_large_it_is() {
        let clip = Clip { what: What::Picture(vec![].into()), size: (1920, 1080), thumb: None };
        assert_eq!(says(&clip), "Picture \u{b7} 1920 \u{d7} 1080");
    }
}
