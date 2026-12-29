//! Start, and what came in with the month, as the dock opens and answers them.

use super::*;
use crate::panel::day::{Does, Note};
use crate::panel::start::Foot;
use crate::panel::{Day, Found, Shelf, Start};

/// How often it asks what came in while that is open.
const AGAIN: u32 = 3000;

impl Dock {
    /// How much room there is above the dock, in DIPs.
    fn above(&self) -> f32 {
        self.anchor(&Key::Start).1 / self.ui.scale - 10.0
    }

    /// Where Start opens, or the month.
    pub(super) fn place_of(&self, key: &Key) -> RECT {
        let room = self.above();
        let size = if *key == Key::Start { (panel::search::WIDE, Start::new(Shelf::default(), room).high) } else { (panel::day::WIDE, Day::new(room, (2000, 1, 1), None).high) };
        panel::spot(self.ui.scale, size, self.anchor(key))
    }

    pub(super) fn begin_with(&mut self) -> Result<()> {
        let open = self.panel.as_ref().is_some_and(|p| matches!(&p.kind, Kind::Search(s) if s.start.is_some()));
        self.close_panel();
        if open {
            return Ok(());
        }
        self.call(CALLS)?;
        self.swell_now()?;
        self.asked.retain(|a| !a.starts_with("find:"));
        self.helper.hold = true;
        self.asking = Default::default();
        // What was there last time is there at once, and what is new a moment later.
        self.ask(json!({ "do": "start" }));
        let start = Start::new(self.shelf.clone(), self.above());
        self.raise(Kind::Search(Search { start: Some(start), ..Default::default() }), Key::Start)?;
        self.faces()
    }

    pub(super) fn told_start(&mut self, v: &Value) -> Result<()> {
        let read = |what: &str, kind: &str| -> Vec<Found> {
            let text = |f: &Value, i: usize| f[i].as_str().unwrap_or_default().to_string();
            v[what].as_array().into_iter().flatten().map(|f| Found { kind: kind.into(), name: text(f, 0), id: text(f, 1) }).collect()
        };
        let (often, files, all) = (read("often", "app"), read("files", "file"), read("start", "app"));
        let shelf = Shelf { often: often.len(), files: files.len(), all: [often, files, all].concat() };
        if self.shelf == shelf {
            return Ok(());
        }
        self.shelf = shelf;
        let Some(p) = &mut self.panel else { return Ok(()) };
        let Kind::Search(Search { start: Some(s), .. }) = &mut p.kind else { return Ok(()) };
        s.fill(self.shelf.clone());
        let resting = matches!(&p.kind, Kind::Search(s) if s.resting());
        if resting {
            p.renew(&self.ui)?;
        }
        self.faces()
    }

    /// Something in Start was picked, or a button below it.
    pub(super) fn pick_start(&mut self, i: usize) -> Result<()> {
        let Some(Kind::Search(Search { start: Some(s), .. })) = self.panel.as_ref().map(|p| &p.kind) else { return Ok(()) };
        let (foot, found) = (s.foot(i), s.shelf.all.get(i).cloned());
        self.close_panel();
        match (foot, found) {
            (_, Some(f)) => self.open(&f.id, &f.name),
            (Some(Foot::User), _) => self.open("ms-settings:yourinfo", "Settings"),
            (Some(Foot::Settings), _) => self.open("ms-settings:", "Settings"),
            (Some(Foot::Power), _) => return self.raise(Kind::Menu(power::leave()), Key::Start),
            _ => {}
        }
        Ok(())
    }

    /// The right button on something in Start.
    pub(super) fn menu_start(&mut self, i: usize) -> Result<()> {
        let Some(Kind::Search(Search { start: Some(s), .. })) = self.panel.as_ref().map(|p| &p.kind) else { return Ok(()) };
        let Some(f) = s.shelf.all.get(i).cloned() else { return Ok(()) };
        let mut rows = vec![row("Open", '\u{e8a7}', Act::Open(f.id.clone()))];
        if f.kind == "file" {
            rows.push(row("Open its folder", '\u{e838}', Act::Open(f.id.rsplit_once('\\').map_or("", |p| p.0).into())));
        } else {
            if !self.pins().iter().any(|p| alike(&p.id, &f.id)) {
                rows.push(row("Keep in dock", '\u{e718}', Act::Pin(f.id.clone(), f.name.clone())));
            }
            rows.push(row("Run with all rights", '\u{ea18}', Act::Admin(format!("shell:AppsFolder\\{}", f.id))));
        }
        let (x, y) = stage::pointer();
        self.close_panel();
        self.raise_at(Kind::Menu(rows), Key::Start, (x as f32, y as f32))
    }

    pub(super) fn told_pin(&mut self, v: &Value) -> Result<()> {
        let text = |what: &str| v[what].as_str().unwrap_or_default().to_string();
        let mut pins = self.pins().to_vec();
        if pins.iter().any(|p| alike(&p.id, &text("id"))) {
            return Ok(());
        }
        pins.push(Pin { id: text("id"), name: text("name"), exe: lasting(&text("exe")), ..Default::default() });
        self.repin(pins)
    }

    // ---- What came in, and the month ----

    pub(super) fn day(&mut self) -> Result<()> {
        let open = self.panel.as_ref().is_some_and(|p| p.key == Key::Line(10));
        self.close_panel();
        if open {
            return Ok(());
        }
        self.call(CALLS)?;
        self.swell_now()?;
        self.asked.retain(|a| !a.starts_with("find:"));
        self.helper.hold = true;
        self.ask(json!({ "do": "notes" }));
        self.ask_quick();
        let t = unsafe { GetLocalTime() };
        let day = Day::new(self.above(), (t.wYear as i32, t.wMonth as u32, t.wDay as u32), self.quick.known.quiet);
        self.raise(Kind::Day(day), Key::Line(10))?;
        self.start(Timer::Quick, AGAIN);
        Ok(())
    }

    /// Asks again what came in, for as long as someone looks at it.
    pub(super) fn day_again(&mut self) {
        if matches!(self.panel.as_ref().map(|p| &p.kind), Some(Kind::Day(_))) {
            self.ask(json!({ "do": "notes" }));
            self.start(Timer::Quick, AGAIN);
        }
    }

    pub(super) fn told_notes(&mut self, v: &Value) -> Result<()> {
        let Some(p) = &mut self.panel else { return Ok(()) };
        let Kind::Day(d) = &mut p.kind else { return Ok(()) };
        let text = |n: &Value, what: &str| n[what].as_str().unwrap_or_default().to_string();
        let all: Vec<Note> = v["notes"].as_array().into_iter().flatten().map(|n| Note {
            id: n["id"].as_u64().unwrap_or(0) as u32, app: text(n, "app"), from: text(n, "from"), title: text(n, "title"), text: text(n, "text"),
            age: n["age"].as_i64().unwrap_or(0),
        }).collect();
        let closed = v["closed"].as_bool() == Some(true);
        // Those taken away here may still be told for a moment.
        let all: Vec<Note> = all.into_iter().filter(|n| !d.gone.contains(&n.id)).collect();
        if d.known && d.closed == closed && d.same(&all) {
            return Ok(());
        }
        (d.notes, d.known, d.closed) = (all, true, closed);
        p.renew(&self.ui)?;
        self.faces()
    }

    /// Whether apps keep quiet now.
    pub(super) fn told_quiet(&mut self) -> Result<()> {
        let quiet = self.quick.known.quiet;
        let Some(p) = &mut self.panel else { return Ok(()) };
        let Kind::Day(d) = &mut p.kind else { return Ok(()) };
        if std::mem::replace(&mut d.quiet, quiet) == quiet {
            return Ok(());
        }
        p.redraw(&self.ui)
    }

    /// Something there was picked. With `off`, it is only taken away.
    pub(super) fn pick_day(&mut self, i: usize, off: bool) -> Result<()> {
        let Some(p) = &mut self.panel else { return Ok(()) };
        let Kind::Day(d) = &mut p.kind else { return Ok(()) };
        match d.does(i) {
            Some(Does::Open(i)) => {
                let note = d.notes.remove(i);
                d.gone.push(note.id);
                self.ask(json!({ "do": "note-off", "id": note.id }));
                if off {
                    return self.panel.as_mut().map_or(Ok(()), |p| p.renew(&self.ui)).and_then(|_| self.faces());
                }
                self.close_panel();
                // One that is open comes to the front, and starts otherwise.
                let there = self.apps.iter().find(|a| alike(&a.id, &note.app)).and_then(|a| a.windows.first().copied());
                match there {
                    Some(w) => self.bring(w),
                    None => self.open(&note.app, &note.from),
                }
                Ok(())
            }
            Some(Does::Clear) if !off && !d.notes.is_empty() => {
                let gone: Vec<u32> = d.notes.drain(..).map(|n| n.id).collect();
                d.gone.extend(gone);
                self.ask(json!({ "do": "note-off" }));
                self.panel.as_mut().map_or(Ok(()), |p| p.renew(&self.ui))
            }
            Some(Does::Quiet) if !off && d.quiet.is_some() => {
                self.turn("quiet");
                self.told_quiet()
            }
            Some(Does::Today) if !off => {
                d.month = (d.today.0, d.today.1);
                p.redraw(&self.ui)
            }
            Some(Does::Month(by)) if !off => {
                d.turn(by);
                p.redraw(&self.ui)
            }
            _ => Ok(()),
        }
    }

    /// Nothing is there to read. If Windows keeps it private, this leads to where that
    /// can be changed.
    pub(super) fn pick_nothing(&mut self) {
        let Some(Kind::Day(d)) = self.panel.as_ref().map(|p| &p.kind) else { return };
        if d.closed && stage::pointer().1 < self.panel.as_ref().map_or(0, |p| p.area.bottom) - self.px(300.0) as i32 {
            self.close_panel();
            self.open("ms-settings:privacy-notifications", "Settings");
        }
    }
}
