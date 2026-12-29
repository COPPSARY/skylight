//! Changing the control center where it is: moving a piece, pulling its corner, taking
//! one off, and a drawer above with all the others.

use super::cell::{Cell, AIR, MARK, ROUNDING};
use super::*;
use crate::moments;
use crate::panel::piece::{self, face, Piece, Tile};
use crate::parts::Words;

/// What the drawer takes above the grid.
pub const DRAWER: f32 = 230.0;
const FIELD: Area = (PAD, 14.0, WIDE - PAD * 2.0, 34.0);
const ITEMS: f32 = 58.0;
/// Two rows of it can be seen, and the upper end of a third.
const SEEN: f32 = piece::HIGH * 2.0 + piece::GAP * 2.0 + 12.0;
const FIND: Style = style(13.5, 500.0, Align::Left);
/// Only so many steps can be taken back.
const PAST: usize = 40;

/// Something in the drawer.
#[derive(Clone, Debug, PartialEq)]
pub enum Extra {
    Piece(Piece),
    /// Starts a moment of one's own.
    New,
    /// Whether that switches this on.
    Part(&'static str),
    Add,
    Back,
}

pub struct Edit {
    root: ContainerVisual,
    /// The buttons, which stay at the lower end.
    foot: ContainerVisual,
    field: Layer,
    text: String,
    inner: ContainerVisual,
    items: Vec<(Extra, Round)>,
    scrolled: f32,
    /// How it was before each change.
    past: Vec<Vec<Tile>>,
    making: Option<Vec<&'static str>>,
    /// Undo, start again, and done.
    pub buttons: [Round; 3],
}

/// What the drawer has for the letters that were typed.
fn drawer(k: &Known, all: &[Tile], text: &str, making: bool) -> Vec<Extra> {
    if making {
        return moments::PARTS.iter().map(|p| Extra::Part(p.0)).chain([Extra::Back, Extra::Add]).collect();
    }
    let text = text.trim().to_lowercase();
    let fits = |p: &Piece| {
        let f = face(k, p);
        text.is_empty() || [f.short, f.title, f.state].iter().any(|t| t.to_lowercase().contains(&text)) || p.id().contains(&text)
    };
    let mut out: Vec<Extra> = piece::others(k, all).into_iter().filter(fits).map(Extra::Piece).collect();
    if text.is_empty() || "my moment".contains(&text) {
        out.push(Extra::New);
    }
    out
}

/// Where the one at `i` is, from the upper left corner of them all.
fn spot(i: usize) -> Area {
    let one = (WIDE - PAD * 2.0 - piece::GAP * 3.0) / 4.0;
    ((i % 4) as f32 * (one + piece::GAP), (i / 4) as f32 * (piece::HIGH + piece::GAP), one, piece::HIGH)
}

impl Edit {
    pub(super) fn fade(&self, ui: &Ui, on: bool, time: u64) -> Result<()> {
        [&self.root, &self.foot].into_iter().try_for_each(|v| ui.ease(v, "Opacity", on as u8 as f32, time))
    }
}

impl Board {
    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }

    /// Whether the finger that is down could mean to change the grid, if it stays.
    pub fn long(&self) -> bool {
        self.edit.is_none() && self.list.is_none() && self.held.as_ref().is_some_and(|h| !h.moved && matches!(h.what, What::Cell(_)))
    }

    /// Starts to change it, or ends that.
    pub fn change(&mut self, ui: &Ui, on: bool) -> Result<()> {
        if on == self.edit.is_some() || on && self.list.is_some() {
            return Ok(());
        }
        self.lift(ui, None)?;
        let ink = self.ink();
        if on {
            let edit = self.make(ui)?;
            for v in [&edit.root, &edit.foot] {
                self.main.front.Children()?.InsertAtTop(v)?;
            }
            edit.fade(ui, true, 200)?;
            self.edit = Some(edit);
            self.fill_drawer(ui)?;
            // Who held one means to move it from here.
            if let Some((i, from)) = self.held.as_ref().and_then(|h| match h.what { What::Cell(i) => Some((i, h.from)), _ => None }) {
                if let Some((r, _)) = self.cells[i].button(false) {
                    r.release(ui)?;
                }
                self.take(ui, i, from)?;
            }
        } else if let Some(e) = self.edit.take() {
            self.held = None;
            e.fade(ui, false, 130)?;
            for v in [e.root, e.foot] {
                self.gone.push((self.main.front.Children()?, v));
            }
        }
        for c in &mut self.cells {
            c.marked(ui, on.then_some(ink))?;
        }
        for r in [&self.settings.root, &self.pencil.root] {
            ui.ease(r, "Opacity", !on as u8 as f32, 130)?;
        }
        if let Some(i) = &self.items {
            i.layer.fade(ui, !on, 130)?;
        }
        if self.song.on {
            ui.ease(&self.song.sheet.group, "Opacity", !on as u8 as f32, 130)?;
        }
        self.reshape(ui, true)?;
        self.draw(ui, 160)
    }

    fn make(&self, ui: &Ui) -> Result<Edit> {
        let root = everywhere(ui)?;
        root.SetOpacity(0.0)?;
        root.SetOffset(ui.v3((0.0, self.plan.top)))?;
        let field = ui.blank((FIELD.2, FIELD.3))?;
        field.fade(ui, true, 1)?;
        field.visual.SetOffset(ui.v3((AROUND + FIELD.0, AROUND + FIELD.1)))?;
        root.Children()?.InsertAtTop(&field.visual)?;
        let view = ui.c.CreateContainerVisual()?;
        view.SetSize(ui.v2((WIDE + AROUND, SEEN + AIR)))?;
        view.SetOffset(ui.v3((0.0, AROUND + ITEMS - AIR / 2.0)))?;
        view.SetClip(&ui.c.CreateInsetClip()?)?;
        root.Children()?.InsertAtTop(&view)?;
        let ink = self.ink();
        let line = ui.layer((WIDE - PAD * 2.0, 2.0), |c| {
            c.card((0.0, 0.0, WIDE - PAD * 2.0, 1.0 / ui.scale * ui.scale.floor().max(1.0)), 0.0, &c.color(ink, 0.12)?);
            Ok(())
        })?;
        line.fade(ui, true, 1)?;
        line.visual.SetOffset(ui.v3((AROUND + PAD, AROUND + ITEMS + SEEN + 4.0)))?;
        root.Children()?.InsertAtTop(&line.visual)?;
        let inner = ui.c.CreateContainerVisual()?;
        inner.SetSize(ui.v2((WIDE + AROUND, 4000.0)))?;
        view.Children()?.InsertAtTop(&inner)?;
        let foot = everywhere(ui)?;
        foot.SetOpacity(0.0)?;
        let button = |x: f32, w: f32, name: &str| -> Result<Round> {
            let mut r = Round::new(ui, (' ', 13.0), far((x, self.tall - LOW + 8.0, w, 32.0)))?;
            r.say(Words::Name(name.into()));
            foot.Children()?.InsertAtTop(&r.root)?;
            Ok(r)
        };
        let buttons = [button(PAD, 70.0, "Undo")?, button(PAD + 78.0, 100.0, "Start again")?, button(WIDE - PAD - 80.0, 80.0, "Done")?.hued(self.known.hues())];
        Ok(Edit { root, foot, field, text: String::new(), inner, items: vec![], scrolled: 0.0, past: vec![], making: None, buttons })
    }

    /// Goes along when the pane gets higher or lower.
    pub(super) fn move_drawer(&self, ui: &Ui) -> Result<()> {
        self.edit.as_ref().map_or(Ok(()), |e| ui.glide(&e.root, "Offset.Y", ui.px(self.plan.top).round()))
    }

    /// Puts into the drawer what is not in the grid.
    fn fill_drawer(&mut self, ui: &Ui) -> Result<()> {
        let hues = self.known.hues();
        let Some(e) = &mut self.edit else { return Ok(()) };
        let all = drawer(&self.known, &self.all, &e.text, e.making.is_some());
        let put = e.inner.Children()?;
        if all.iter().ne(e.items.iter().map(|i| &i.0)) {
            put.RemoveAll()?;
            e.items.clear();
            for (i, what) in all.into_iter().enumerate() {
                let (x, y, w, h) = spot(i);
                let r = Round::shaped(ui, (' ', 17.0), (AROUND + PAD + x, AIR / 2.0 + y, w, h), ROUNDING, More::Nothing)?.hued(hues);
                put.InsertAtTop(&r.root)?;
                e.items.push((what, r));
            }
            self.lit = None;
        }
        self.scroll_drawer(ui, 0.0)?;
        self.draw_edit(ui)
    }

    pub(super) fn draw_edit(&mut self, ui: &Ui) -> Result<()> {
        let ink = self.ink();
        let first = self.all == piece::first();
        let Some(e) = &mut self.edit else { return Ok(()) };
        let making = e.making.clone();
        for (what, r) in &mut e.items {
            let (sign, name, on) = match what {
                Extra::Piece(p) => {
                    let f = face(&self.known, p);
                    // Its name, and not how it is right now.
                    let name = match p {
                        Piece::Wifi => "Wi-Fi", Piece::Blue => "Bluetooth", Piece::Battery => "Battery", Piece::Load => "Processor", Piece::Mic => "Microphone",
                        Piece::Limits => "AI limit", Piece::Timer => "Timer", Piece::Tasks => "Tasks", _ => &f.short,
                    };
                    (f.sign, name.to_string(), false)
                }
                Extra::New => ('\u{e710}', "My moment".into(), false),
                Extra::Part(p) => {
                    let on = making.as_ref().is_some_and(|m| m.contains(p));
                    let name = moments::PARTS.iter().find(|n| n.0 == *p).map_or("", |n| n.1);
                    (if on { '\u{e73e}' } else { '\u{e739}' }, name.into(), on)
                }
                Extra::Back => ('\u{e72b}', "Back".into(), false),
                Extra::Add => ('\u{e710}', "Add it".into(), false),
            };
            r.sign(sign);
            r.say(Words::Under(name));
            r.dress(ui, ink, on)?;
        }
        for (i, r) in e.buttons.iter_mut().enumerate() {
            r.dress(ui, ink, i == 2)?;
        }
        let (undo, again) = (!e.past.is_empty(), !first);
        for (r, on) in e.buttons.iter().zip([undo, again]) {
            ui.ease(&r.root, "Opacity", if on { 1.0 } else { 0.4 }, 140)?;
        }
        let (text, making) = (&e.text, making.is_some());
        e.field.redraw(ui, (FIELD.2, FIELD.3), |c| {
            let (w, h) = (FIELD.2, FIELD.3);
            let (full, soft) = (c.color(ink, 0.95)?, c.color(ink, SECOND)?);
            c.pill((0.0, 0.0, w, h), &c.color(ink, 0.09)?);
            if making {
                return ui.text.draw(c.dc, "What does your moment switch on?", FIND, (14.0, 0.0, w - 28.0, h), &full);
            }
            ui.text.sign(c.dc, '\u{e721}', 13.0, (10.0, 0.0, 20.0, h), &soft)?;
            if text.is_empty() {
                return ui.text.draw(c.dc, "Click one to add it, or type to find it", FIND, (38.0, 0.0, w - 50.0, h), &soft);
            }
            ui.text.draw(c.dc, text, FIND, (38.0, 0.0, w - 50.0, h), &full)?;
            let end = 39.0 + ui.text.width(text, FIND)?;
            c.pill((end.min(w - 14.0), 9.0, 1.6, h - 18.0), &full);
            Ok(())
        })
    }

    pub(super) fn scroll_drawer(&mut self, ui: &Ui, by: f32) -> Result<()> {
        let Some(e) = &mut self.edit else { return Ok(()) };
        let whole = e.items.len().checked_sub(1).map_or(0.0, |i| spot(i).1 + piece::HIGH);
        let to = (e.scrolled + by).clamp(0.0, (whole - SEEN).max(0.0));
        if std::mem::replace(&mut e.scrolled, to) != to {
            ui.spring(&e.inner, "Offset.Y", -ui.px(to).round(), CALM)?;
        }
        Ok(())
    }

    /// Whether a place is above the grid, where the drawer scrolls.
    pub(super) fn on_drawer(&self, y: f32) -> bool {
        self.edit.is_some() && y < self.plan.grid - AIR
    }

    /// What can be pointed at while it is changed.
    pub(super) fn edit_spots(&self) -> Vec<Spot> {
        let Some(e) = &self.edit else { return vec![] };
        let spot = |at, round, what| Spot { at, round, what };
        let mut all = vec![];
        for (i, c) in self.cells.iter().enumerate() {
            let (x, y, w, h) = self.on_grid(c.at);
            all.push(spot((x - 7.0, y - 7.0, MARK + 3.0, MARK + 3.0), 11.0, What::Remove(i)));
            all.push(spot((x + w - MARK, y + h - MARK, MARK + 3.0, MARK + 3.0), 11.0, What::Size(i)));
            all.push(spot((x, y, w, h), ROUNDING, What::Cell(i)));
        }
        for (i, _) in e.items.iter().enumerate() {
            let (x, y, w, h) = self::spot(i);
            all.push(spot((PAD + x, self.plan.top + ITEMS + y - e.scrolled, w, h), ROUNDING, What::Extra(i)));
        }
        for (i, b) in e.buttons.iter().enumerate() {
            all.push(spot((b.at.0 - AROUND, b.at.1 - AROUND, b.at.2, b.at.3), 16.0, What::Edit(i)));
        }
        all
    }

    /// Whether something in the drawer is out of sight at this height.
    pub(super) fn unseen(&self, y: f32) -> bool {
        !(self.plan.top + ITEMS..self.plan.top + ITEMS + SEEN).contains(&y)
    }

    pub(super) fn extra(&mut self, i: usize) -> Option<&mut Round> {
        self.edit.as_mut()?.items.get_mut(i).map(|e| &mut e.1)
    }

    pub(super) fn edit_button(&mut self, i: usize) -> Option<&mut Round> {
        self.edit.as_mut()?.buttons.get_mut(i)
    }

    // ---- With the pointer ----

    /// Takes hold of a piece, which rises above the others.
    pub(super) fn take(&mut self, ui: &Ui, i: usize, at: (f32, f32)) -> Result<()> {
        let place = self.on_grid(self.cells[i].at);
        if let Some(h) = &mut self.held {
            h.grab = (at.0 - place.0, at.1 - place.1);
        }
        let all = self.inner.Children()?;
        let root = &self.cells[i].root;
        all.Remove(root)?;
        all.InsertAtTop(root)?;
        ui.zoom(root, 1.05, CALM)
    }

    /// A piece goes where the pointer is, and the others make room.
    pub(super) fn drag(&mut self, ui: &Ui, i: usize, to: (f32, f32)) -> Result<()> {
        let Some(grab) = self.held.as_ref().map(|h| h.grab) else { return Ok(()) };
        // At the ends of what can be seen of it there may be more.
        let (low, high) = (self.plan.grid, self.plan.grid + self.plan.seen);
        if self.plan.whole > self.plan.seen + 1.0 {
            self.scroll_grid(ui, if to.1 < low + 20.0 { -14.0 } else if to.1 > high - 20.0 { 14.0 } else { 0.0 })?;
        }
        let corner = (to.0 - grab.0, to.1 - grab.1);
        let (_, _, w, h) = self.cells[i].at;
        let grid = (corner.0 - PAD, corner.1 - self.plan.grid + self.scrolled);
        let tiles = self.tiles();
        let new = piece::nearest(&tiles, i, (grid.0 + w / 2.0, grid.1 + h / 2.0), self.plan.whole <= self.plan.seen + 1.0);
        if new != i {
            self.put(&piece::moved(&tiles, i, new));
            for what in [self.held.as_mut().map(|h| &mut h.what), self.lit.as_mut()].into_iter().flatten() {
                if *what == What::Cell(i) {
                    *what = What::Cell(new);
                }
            }
            self.reshape(ui, true)?;
            self.draw(ui, 160)?;
        }
        // The grid itself may have moved.
        self.cells[new].follow(ui, (AROUND + corner.0, AIR + corner.1 - self.plan.grid + self.scrolled))
    }

    /// The width that comes closest to where its corner was pulled.
    pub(super) fn pull(&mut self, ui: &Ui, i: usize, by: f32) -> Result<()> {
        let mut tiles = self.tiles();
        let Some(began) = self.held.as_ref().and_then(|h| h.before.iter().find(|t| t.piece == tiles[i].piece)) else { return Ok(()) };
        let wide = piece::wider(&tiles[i].piece, piece::side(began.wide) + by);
        if std::mem::replace(&mut tiles[i].wide, wide) == wide {
            return Ok(());
        }
        self.put(&tiles);
        self.reshape(ui, true)?;
        self.draw(ui, 160)
    }

    /// Something from the drawer was pulled out of it, and is held in the grid now.
    pub(super) fn draw_out(&mut self, ui: &Ui, i: usize, at: (f32, f32)) -> Result<()> {
        let Some(Extra::Piece(p)) = self.edit.as_ref().and_then(|e| e.items.get(i)).map(|e| e.0.clone()) else { return Ok(()) };
        if let Some(r) = self.extra(i) {
            r.release(ui)?;
        }
        self.all.push(Tile { wide: p.widths()[0], piece: p.clone() });
        self.sort();
        let Some(new) = self.tiles().iter().position(|t| t.piece == p) else { return Ok(()) };
        if let Some(h) = &mut self.held {
            h.what = What::Cell(new);
        }
        self.reshape(ui, true)?;
        self.fill_drawer(ui)?;
        self.draw(ui, 1)?;
        self.take(ui, new, at)?;
        let (_, _, w, h) = self.cells[new].at;
        if let Some(held) = &mut self.held {
            held.grab = (w / 2.0, h / 2.0);
        }
        self.drag(ui, new, at)
    }

    /// Lets go of it. What changed on the way can be undone as one step.
    pub(super) fn drop_piece(&mut self, ui: &Ui, h: Held) -> Result<Option<Do>> {
        if let What::Cell(i) = h.what {
            ui.zoom(&self.cells[i].root, 1.0, CALM)?;
            self.cells[i].go(ui)?;
        }
        if let (What::Size(i), false) = (h.what, h.moved) {
            // Only a click: the next width there is.
            let mut tiles = self.tiles();
            let all = tiles[i].piece.widths();
            let now = all.iter().position(|w| *w == tiles[i].wide).unwrap_or(0);
            tiles[i].wide = all[(now + 1) % all.len()];
            self.put(&tiles);
            self.reshape(ui, true)?;
        }
        if self.all == h.before {
            return Ok(None);
        }
        if let Some(e) = &mut self.edit {
            e.past.push(h.before);
            let more = e.past.len().saturating_sub(PAST);
            e.past.drain(..more);
        }
        self.fill_drawer(ui)?;
        self.draw(ui, 160)?;
        Ok(Some(Do::Layout(self.all.clone())))
    }

    /// All of it is different now.
    fn swap(&mut self, ui: &Ui, new: Vec<Tile>, keep: bool) -> Result<Option<Do>> {
        if new == self.all {
            return Ok(None);
        }
        let old = std::mem::replace(&mut self.all, new);
        if let Some(e) = self.edit.as_mut().filter(|_| keep) {
            e.past.push(old);
        }
        self.sort();
        self.reshape(ui, true)?;
        self.fill_drawer(ui)?;
        self.draw(ui, 160)?;
        Ok(Some(Do::Layout(self.all.clone())))
    }

    /// What a click does while the grid is changed.
    pub(super) fn edits(&mut self, ui: &Ui, what: What) -> Result<Option<Do>> {
        match what {
            What::Remove(i) => {
                let Some(at) = self.shown.get(i).copied() else { return Ok(None) };
                let mut all = self.all.clone();
                all.remove(at);
                // Something has to be there.
                if self.shown.len() < 2 { Ok(None) } else { self.swap(ui, all, true) }
            }
            What::Extra(i) => {
                let Some(e) = &mut self.edit else { return Ok(None) };
                let Some(what) = e.items.get(i).map(|i| i.0.clone()) else { return Ok(None) };
                let add = |all: &[Tile], p: Piece| all.iter().cloned().chain([Tile { wide: p.widths()[0], piece: p }]).collect();
                match what {
                    Extra::Piece(p) => {
                        let all = add(&self.all, p);
                        let done = self.swap(ui, all, true)?;
                        // What is new is at the end, so it is shown there.
                        self.scroll_grid(ui, 4000.0)?;
                        return Ok(done);
                    }
                    Extra::New => {
                        e.text.clear();
                        e.making = Some(vec![]);
                    }
                    Extra::Back => e.making = None,
                    Extra::Part(p) => {
                        if let Some(m) = &mut e.making {
                            match m.iter().position(|o| *o == p) {
                                Some(at) => drop(m.remove(at)),
                                None => m.push(p),
                            }
                        }
                    }
                    Extra::Add => {
                        let Some(on) = e.making.take_if(|m| !m.is_empty()) else { return Ok(None) };
                        let on: Vec<&str> = moments::PARTS.iter().map(|p| p.0).filter(|p| on.contains(p)).collect();
                        let new = Piece::Moment(moments::own(&on));
                        // One that switches the same on is there already.
                        if self.all.iter().all(|t| t.piece != new) {
                            let mut all: Vec<Tile> = add(&self.all, new);
                            if let Some(t) = all.last_mut() {
                                t.wide = 2;
                            }
                            return self.swap(ui, all, true);
                        }
                    }
                }
                self.fill_drawer(ui)?;
                Ok(None)
            }
            What::Edit(0) => match self.edit.as_mut().and_then(|e| e.past.pop()) {
                Some(old) => self.swap(ui, old, false),
                None => Ok(None),
            },
            What::Edit(1) => self.swap(ui, piece::first(), true),
            What::Edit(_) => Ok(Some(Do::Edit(false))),
            _ => Ok(None),
        }
    }

    // ---- With the keyboard ----

    pub fn undo(&mut self, ui: &Ui) -> Result<Option<Do>> {
        self.edits(ui, What::Edit(0))
    }

    /// A letter for the search of the drawer, or None to take the last one off. True if
    /// that is open.
    pub fn typed(&mut self, ui: &Ui, c: Option<char>) -> Result<bool> {
        let Some(e) = self.edit.as_mut().filter(|e| e.making.is_none()) else { return Ok(false) };
        match c {
            Some(c) if c == ' ' && e.text.is_empty() || e.text.chars().count() >= 30 => return Ok(true),
            Some(c) => e.text.push(c),
            None => drop(e.text.pop()),
        }
        self.fill_drawer(ui)?;
        Ok(true)
    }

    /// One step back from what is done here. False if there is none, and it can end.
    pub fn back(&mut self, ui: &Ui) -> Result<bool> {
        let Some(e) = &mut self.edit else { return Ok(false) };
        if e.making.take().is_none() && std::mem::take(&mut e.text).is_empty() {
            return Ok(false);
        }
        self.fill_drawer(ui)?;
        Ok(true)
    }

    /// Moves the piece that the keys are on, or takes it off.
    pub fn shift(&mut self, ui: &Ui, by: Option<i32>) -> Result<Option<Do>> {
        let Some(What::Cell(i) | What::Size(i) | What::Remove(i)) = self.lit.filter(|_| self.edit.is_some()) else { return Ok(None) };
        let Some(by) = by else {
            self.lift(ui, None)?;
            return self.edits(ui, What::Remove(i));
        };
        let tiles = self.tiles();
        let to = (i as i32 + by).clamp(0, tiles.len() as i32 - 1) as usize;
        if to == i {
            return Ok(None);
        }
        let old = self.all.clone();
        self.put(&piece::moved(&tiles, i, to));
        let new = std::mem::replace(&mut self.all, old);
        let done = self.swap(ui, new, true)?;
        self.lift(ui, Some(What::Cell(to)))?;
        Ok(done)
    }
}

/// What a cell is dressed in when it comes new into a grid that is changed.
pub(super) fn mark(ui: &Ui, cell: &mut Cell, editing: bool, ink: Rgb) -> Result<()> {
    if editing { cell.marked(ui, Some(ink)) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drawer_has_what_is_looked_for() {
        let (k, all) = (Known::default(), piece::first());
        let has = |text: &str| drawer(&k, &all, text, false);
        assert!(has("").len() > 10 && has("").last() == Some(&Extra::New));
        assert_eq!(has("LOCK"), [Extra::Piece(Piece::Lock)]);
        assert_eq!(has("airpl"), [Extra::Piece(Piece::Air)]);
        assert!(has("wi-fi").is_empty(), "it is in the grid");
        assert_eq!(drawer(&k, &all, "", true).len(), 8, "two full rows");
    }

    #[test]
    fn its_entries_fit() {
        let last = spot(7);
        assert!((last.0 + last.2 - (WIDE - PAD * 2.0)).abs() < 0.01 && last.1 + last.3 + piece::GAP < SEEN);
        assert!(ITEMS + SEEN + 6.0 <= DRAWER);
    }
}
