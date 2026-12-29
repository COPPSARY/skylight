//! What the user chose: settings that Skylight shows for the plugin, and the
//! apps that are kept in the dock.

use crate::hide::Hide;
use crate::link;
use crate::moments::Moments;
use crate::panel::piece::{self, Tile};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// An app that stays in the dock.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pin {
    pub id: String,
    pub name: String,
    pub exe: String,
    /// What starts it, if its id does not.
    pub run: String,
    pub icon: String,
    /// The apps in it, if it is a group.
    pub holds: Vec<Pin>,
}

impl Pin {
    fn read(v: &Value) -> Option<Self> {
        let text = |what: &str| v[what].as_str().unwrap_or_default().to_string();
        let holds = v["holds"].as_array().into_iter().flatten().filter_map(Self::read).filter(|p| p.holds.is_empty()).collect();
        Some(Self { id: text("id"), name: text("name"), exe: text("exe"), run: text("run"), icon: text("icon"), holds }).filter(|p| !p.id.is_empty())
    }

    fn write(&self) -> Value {
        let mut v = json!({ "id": self.id, "name": self.name, "exe": self.exe, "run": self.run, "icon": self.icon });
        if !self.holds.is_empty() {
            v["holds"] = self.holds.iter().map(Self::write).collect();
        }
        v
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Side of an icon in DIPs.
    pub size: f32,
    /// Slim while a window fills the screen.
    pub slim: bool,
    pub hide: Hide,
    /// How large one gets under the pointer, in percent. 100 for not at all.
    pub grow: f32,
    /// Made of the same as the island. Otherwise of its own glass.
    pub island: bool,
    /// Percent, from clear to solid. For its own glass.
    pub frost: f32,
    /// Take the place of the taskbar.
    pub replace: bool,
    pub status: bool,
    /// The key that opens Start and the other panels of Windows opens those here.
    pub keys: bool,
    pub previews: bool,
    pub badges: bool,
    pub bin: bool,
    /// Cards in the control center for what matters now.
    pub now: bool,
    /// Signs on icons: which apps can be heard, and what AI tools do.
    pub voices: bool,
    pub jobs: bool,
    /// Folders can be dragged in, and one icon onto another.
    pub groups: bool,
    /// Every screen has a dock, for the windows that are there.
    pub screens: bool,
    /// How many places there are for apps, or 0 for as many as it takes.
    pub apps: usize,
    /// None before it was filled for the first time.
    pub pins: Option<Vec<Pin>>,
    /// The control center, if it was changed.
    pub grid: Option<Vec<Tile>>,
    /// Those that are on, with how everything was before.
    pub moments: Moments,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            size: 36.0, slim: true, hide: Hide::Never, grow: 130.0, island: true, frost: 50.0, replace: true, status: true, keys: true, previews: true,
            badges: true, bin: true, now: true, voices: true, jobs: true, groups: true, screens: false, apps: 0, pins: None, grid: None, moments: Moments::default(),
        }
    }
}

fn base(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// In the folder of Skylight, where it keeps what it remembers.
pub fn home() -> PathBuf {
    if crate::stage::trying() { base("LOCALAPPDATA").join("TrySkylightDock") } else { base("APPDATA").join("Skylight").join("dock") }
}

fn file() -> PathBuf {
    home().join("dock.json")
}

fn json_in(file: PathBuf) -> Option<Value> {
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

impl Config {
    /// As it was last time. Skylight has the last word on the settings, and tells
    /// them in a moment.
    pub fn load() -> Self {
        let mut me = if let Some(v) = json_in(file()) {
            let mut me = Self::read(&v);
            if crate::stage::beside() {
                me.moments = Moments::default();
            }
            me
        } else if let Some(v) = json_in(base("LOCALAPPDATA").join("SkylightDock").join("dock.json")).filter(|_| !crate::stage::trying()) {
            // From when the dock was a program of its own. Its file stays as it is.
            let me = Self::read(&v);
            link::ask(json!({ "ask": "set", "is": me.settings() }));
            me.save();
            me
        } else {
            Self::default()
        };
        if crate::stage::trying() {
            me.replace = false;
        }
        me
    }

    /// The settings as Skylight keeps them.
    fn settings(&self) -> Value {
        // There is no choice for what is between.
        let frost = [15.0, 50.0, 85.0].into_iter().min_by(|a: &f32, b| (a - self.frost).abs().total_cmp(&(b - self.frost).abs()));
        json!({
            "size": self.size.round() as u32, "grow": self.grow.round() as u32, "frost": frost.unwrap_or(50.0).to_string(),
            "slim": self.slim, "hide": self.hide.text(),
            "look": if self.island { "island" } else { "own" },
            "replace": self.replace, "status": self.status, "keys": self.keys, "previews": self.previews,
            "badges": self.badges, "bin": self.bin, "now": self.now, "voices": self.voices, "jobs": self.jobs, "groups": self.groups, "screens": self.screens,
        })
    }

    /// Turns one of the switches that the dock's own menu shows as well.
    pub fn turn(what: &str, on: bool) {
        link::ask(json!({ "ask": "set", "is": { what: on } }));
    }

    /// The size was changed by hand.
    pub fn sized(&self) {
        link::ask(json!({ "ask": "set", "is": { "size": self.size.round() as u32 } }));
    }

    /// Takes over what `v` names, and leaves the rest as it is by default.
    pub fn read(v: &Value) -> Self {
        let mut me = Self::read_all(v);
        me.apply(&json!({}));
        me
    }

    fn read_all(v: &Value) -> Self {
        let mut me = Self::default();
        me.choose(v);
        me.apps = v["apps"].as_u64().map_or(0, |n| n.min(99) as usize);
        me.grid = piece::read(&v["grid"]);
        me.moments = Moments::read(&v["moments"]);
        me.pins = v["pins"].as_array().map(|all| {
            let mut pins = all.iter().filter_map(Pin::read).collect();
            crate::group::tidy(&mut pins);
            pins
        });
        me
    }

    /// Changes only what `v` names, such as what the settings of Skylight hand over.
    pub fn apply(&mut self, v: &Value) {
        self.choose(v);
        if crate::stage::beside() {
            // These are only on the main screen.
            (self.status, self.keys) = (false, false);
        }
    }

    fn choose(&mut self, v: &Value) {
        let number = |what: &str, to: &mut f32, low, high| {
            // A choice is always text.
            if let Some(n) = v[what].as_f64().or_else(|| v[what].as_str()?.parse().ok()) {
                *to = (n as f32).clamp(low, high);
            }
        };
        number("size", &mut self.size, 24.0, 72.0);
        number("grow", &mut self.grow, 100.0, 220.0);
        number("frost", &mut self.frost, 0.0, 100.0);
        if let Some(look) = v["look"].as_str() {
            self.island = look != "own";
        }
        if let Some(hide) = v["hide"].as_str().and_then(Hide::read) {
            self.hide = hide;
        }
        for (what, to) in [
            ("slim", &mut self.slim), ("replace", &mut self.replace), ("status", &mut self.status), ("keys", &mut self.keys),
            ("previews", &mut self.previews), ("badges", &mut self.badges), ("bin", &mut self.bin), ("now", &mut self.now), ("voices", &mut self.voices), ("jobs", &mut self.jobs), ("groups", &mut self.groups), ("screens", &mut self.screens),
        ] {
            if let Some(on) = v[what].as_bool() {
                *to = on;
            }
        }
    }

    pub fn write(&self) -> Value {
        let mut v = self.settings();
        v["apps"] = self.apps.into();
        if let Some(grid) = &self.grid {
            v["grid"] = piece::write(grid);
        }
        if !self.moments.on().is_empty() {
            v["moments"] = self.moments.write();
        }
        if let Some(pins) = &self.pins {
            v["pins"] = pins.iter().map(Pin::write).collect();
        }
        v
    }

    /// Written beside the old one first, so that a crash never leaves half a file.
    pub fn save(&self) {
        if crate::stage::beside() {
            // All the rest belongs to the dock on the main screen.
            let Some(all) = json_in(file()) else { return };
            Self { pins: self.pins.clone(), ..Self::read_all(&all) }.keep();
            return link::ask(json!({ "ask": "pins" }));
        }
        self.keep();
        crate::others::tell_pins();
    }

    fn keep(&self) {
        let (to, new) = (file(), file().with_extension("new"));
        let _ = fs::create_dir_all(home());
        if serde_json::to_vec_pretty(&self.write()).is_ok_and(|t| fs::write(&new, t).is_ok()) {
            let _ = fs::rename(new, to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_comes_back_as_it_was_saved() {
        let mut c = Config { size: 50.0, keys: false, slim: false, hide: Hide::Apps, apps: 5, ..Default::default() };
        assert_eq!(Config::read(&c.write()), c);
        c.pins = Some(vec![Pin { id: "a".into(), name: "A \"b\"".into(), exe: "C:\\a.exe".into(), ..Default::default() }]);
        assert_eq!(Config::read(&c.write()), c);
        let one = |id: &str| Pin { id: id.into(), ..Default::default() };
        c.pins = Some(vec![Pin { holds: vec![one("a"), one("b")], ..one("group:1") }, crate::group::pin_folder("C:\\Work")]);
        assert_eq!(Config::read(&c.write()), c);
        c.grid = Some(piece::first().into_iter().rev().collect());
        c.moments.begin("movie", |_| Some(0.0));
        assert_eq!(Config::read(&c.write()), c);
        // Nothing pinned is a choice as well.
        c.pins = Some(vec![]);
        assert_eq!(Config::read(&c.write()), c);
    }

    #[test]
    fn skylight_shows_the_settings_that_the_dock_begins_with() {
        let v: Value = serde_json::from_str(include_str!("../plugin.json")).unwrap();
        let all = v["settings"].as_array().unwrap();
        assert!(all.len() <= 24, "more are left out");
        let first: serde_json::Map<_, _> = all.iter().map(|s| (s["id"].as_str().unwrap().to_string(), s["default"].clone())).collect();
        assert_eq!(Config::default().settings(), Value::Object(first.clone()));
        let mut c = Config { size: 60.0, frost: 15.0, bin: false, ..Default::default() };
        c.apply(&Value::Object(first));
        assert_eq!(c, Config::default());
    }

    #[test]
    fn what_the_old_dock_kept_is_taken_over() {
        let c = Config::read(&json!({ "size": 44.0, "frost": 85.0, "plugin": false, "seen": { "size": 36 }, "pins": [{ "id": "a" }] }));
        assert_eq!((c.size, c.settings()["frost"].as_str(), c.pins.as_ref().map(Vec::len)), (44.0, Some("85"), Some(1)));
    }

    #[test]
    fn odd_values_do_no_harm() {
        let c = Config::read(&json!({ "size": 9000, "grow": "big", "frost": -4, "replace": 1, "hide": "sometimes", "pins": [{ "name": "no id" }, 7] }));
        assert_eq!(c, Config { size: 72.0, frost: 0.0, pins: Some(vec![]), ..Default::default() });
    }
}
