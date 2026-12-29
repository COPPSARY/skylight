//! Folders and groups: how they come to be, and what opens above them.

use super::*;
use windows::UI::Composition::{CompositionStretch, CompositionSurfaceBrush};

/// How long an icon is held over another before they become a group.
const REST: u32 = 260;
/// How near its middle, as a part of the way from one icon to the next.
const NEAR: f32 = 0.3;

impl Dock {
    /// The apps in a group.
    pub(super) fn inner(&self, key: &Key) -> impl Iterator<Item = &App> {
        let key = key.clone();
        self.apps.iter().filter(move |a| a.group.as_ref() == Some(&key))
    }

    /// A group shows what its apps would.
    pub(super) fn gather(&mut self) {
        let all: Vec<Key> = self.apps.iter().filter(|a| group::is_group(&a.id)).map(App::key).collect();
        for key in all {
            let news: u32 = self.inner(&key).map(|a| a.badge.parse().unwrap_or(!a.badge.is_empty() as u32)).sum();
            let windows: Vec<HWND> = self.inner(&key).flat_map(|a| a.windows.clone()).collect();
            let needs = self.inner(&key).any(|a| a.needs);
            let name = group::names(&self.inner(&key).map(|a| a.name.as_str()).collect::<Vec<_>>());
            if let Some(a) = self.app_mut(&key) {
                (a.windows, a.needs, a.name) = (windows, needs, name);
                a.badge = if news > 0 { news.min(99).to_string() } else { String::new() };
            }
        }
    }

    /// How the pins are now, after something was put together or taken apart.
    pub(super) fn repin(&mut self, pins: Vec<Pin>) -> Result<()> {
        self.config.pins = Some(pins);
        self.config.save();
        self.merge();
        self.renew_groups();
        self.relayout(true)?;
        self.dress()
    }

    /// Other apps are in them now.
    pub(super) fn renew_groups(&mut self) {
        self.slots.iter_mut().filter(|s| matches!(&s.key, Key::App(id) if group::is_group(id))).for_each(|s| s.pictured = false);
    }

    /// The app or group that an icon is held over, if they could become one.
    pub(super) fn onto(&self, key: &Key, x: f32) -> Option<Key> {
        let plain = |k: &Key| self.app(k).is_some_and(|a| group::folder(&a.id).is_none());
        let own = self.app(key)?;
        if !self.config.groups || group::is_group(&own.id) || !plain(key) {
            return None;
        }
        let near = |s: &&Slot| s.key != *key && (s.at - x).abs() < NEAR * self.layout.pitch;
        self.slots.iter().filter(near).find(|s| plain(&s.key) && self.app(&s.key).is_some_and(|a| a.pinned)).map(|s| s.key.clone())
    }

    /// The same, noted. True while it is over one, which then stays where it is.
    pub(super) fn hold_onto(&mut self, to: Option<Key>) -> Result<bool> {
        let Some(press) = &mut self.press else { return Ok(false) };
        if press.onto != to {
            let old = std::mem::replace(&mut press.onto, to.clone());
            let was = std::mem::take(&mut press.joins);
            if to.is_some() { self.start(Timer::Hold, REST) } else { self.stop(Timer::Hold) }
            if was {
                if let Some(s) = old.and_then(|k| self.slot(&k)) {
                    s.press(&self.ui, false)?;
                }
                self.say(None, "")?;
            }
        }
        Ok(to.is_some())
    }

    /// It was held there for long enough.
    pub(super) fn may_join(&mut self) -> Result<()> {
        let Some(press) = &mut self.press else { return Ok(()) };
        let Some(to) = press.onto.clone() else { return Ok(()) };
        press.joins = true;
        let says = match self.app(&to) {
            Some(a) if group::is_group(&a.id) => "Add to group".into(),
            Some(a) => format!("Group with {}", a.name),
            None => return Ok(()),
        };
        if let Some(s) = self.slot(&to) {
            s.press(&self.ui, true)?;
        }
        self.say(Some(&to), &says)
    }

    pub(super) fn join(&mut self, key: &Key, onto: &Key) -> Result<()> {
        let (Some(a), Some(to)) = (self.app(key), self.app(onto)) else { return Ok(()) };
        let mut pins = self.pins().to_vec();
        let kept = pins.iter().find(|p| alike(&p.id, &a.id)).cloned();
        let one = kept.unwrap_or_else(|| pin(a));
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        group::join(&mut pins, one, &to.id, now);
        self.repin(pins)
    }

    pub(super) fn rows_of_group(&self, key: &Key) -> Vec<panel::Row> {
        let mut rows: Vec<_> = self.inner(key).map(|a| row(&format!("Take out {}", a.name), '\u{e8a7}', Act::TakeOut(a.id.clone()))).collect();
        rows.push(row("Take the group apart", '\u{f0e2}', Act::Split));
        rows.push(row("Remove from dock", '\u{e77a}', Act::Keep));
        let n = rows.len();
        rows[n - 2].apart = true;
        rows
    }

    fn brush(&self, pixels: &[u8], own: u32) -> Result<CompositionSurfaceBrush> {
        let brush = self.ui.c.CreateSurfaceBrushWithSurface(&self.ui.gpu.image(pixels, own)?)?;
        brush.SetStretch(CompositionStretch::Uniform)?;
        Ok(brush)
    }

    pub(super) fn show_group(&mut self, key: &Key) -> Result<()> {
        let side = self.side_of_icons();
        let all: Vec<Key> = self.inner(key).map(App::key).collect();
        let mut rows = vec![];
        for k in all {
            let pic = self.icon(&k, side).map(|(pixels, own)| self.brush(&pixels, own)).transpose()?;
            let Some(a) = self.app(&k) else { continue };
            rows.push(panel::Row { pic, on: !a.windows.is_empty(), ..row(&a.name, '\u{e737}', Act::App(a.id.clone())) });
        }
        self.raise(Kind::Grid(rows), key.clone())
    }

    /// What is in a folder comes from the helper.
    pub(super) fn show_folder(&mut self, key: &Key) {
        let Some(a) = self.app(key) else { return };
        let ask = json!({ "do": "look", "folder": group::path(&a.id), "name": a.name });
        self.quick.folder = Some(key.clone());
        self.ask(ask);
    }

    pub(super) fn told_folder(&mut self, v: &Value) -> Result<()> {
        // Whoever clicked somewhere else since does not want it any more.
        let Some(key) = self.quick.folder.take().filter(|_| self.panel.is_none()) else { return Ok(()) };
        let text = |f: &Value, w: &str| f[w].as_str().unwrap_or_default().to_string();
        let mut rows: Vec<_> = v["inside"].as_array().into_iter().flatten().map(|f| row(&text(f, "name"), '\u{e8a5}', Act::Open(text(f, "path")))).collect();
        let more = v["more"].as_u64().unwrap_or(0);
        let says = match (rows.len(), more) {
            (0, _) => "Empty. Open folder".into(),
            (_, 0) => "Open folder".into(),
            _ => format!("Open folder, {more} more"),
        };
        rows.push(panel::Row { apart: true, ..row(&says, '\u{e838}', Act::Open(text(v, "folder"))) });
        self.raise(Kind::Grid(rows), key)?;
        self.faces()
    }

    /// The icons that Windows hides.
    pub(super) fn told_tray(&mut self, v: &Value) -> Result<()> {
        let Some(key) = self.quick.folder.take().filter(|_| self.panel.is_none()) else { return Ok(()) };
        let mut rows = vec![];
        for i in v["tray"].as_array().into_iter().flatten() {
            let pic = slot::told(i).map(|(pixels, own)| self.brush(&pixels, own)).transpose()?;
            let name = i["name"].as_str().unwrap_or_default();
            let short = name.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("No name");
            rows.push(panel::Row { pic, ..row(short, '\u{e737}', Act::Tray(name.into(), i["nth"].as_u64().unwrap_or(0) as usize)) });
        }
        let settings = Act::Open("ms-settings:taskbar".into());
        rows.push(panel::Row { apart: true, ..row("Choose what is hidden", '\u{e713}', settings) });
        self.raise(Kind::Grid(rows), key)
    }

    pub(super) fn press_tray(&mut self, name: &str, nth: usize, right: bool) {
        self.send_open(json!({ "do": "press", "name": name, "nth": nth, "right": right, "stay": self.config.replace }));
    }

    /// Over a folder that is held above the dock: true if it is for keeping, and not
    /// for the app that is there. That one is only meant near its middle.
    pub(super) fn beside(&self, x: f32) -> bool {
        let slot = self.over.and_then(|i| self.slots.get(i));
        !slot.is_some_and(|s| s.key == Key::Bin || matches!(s.key, Key::App(_)) && (s.at - x).abs() < NEAR * self.layout.pitch)
    }
}

pub(super) fn pin(a: &App) -> Pin {
    Pin { id: a.id.clone(), name: a.name.clone(), exe: lasting(&a.exe), run: a.run.clone(), icon: a.icon.clone(), holds: vec![] }
}
