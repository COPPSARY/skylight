//! What the dock hears about the island, and what it may ask of it.

use super::*;
use crate::sources::bluetooth;
use crate::sources::link::{self, Ask};
use crate::theme::{hex, Back, Corner, Theme};
use crate::sources::plugins::controls::{Control, Kind as Setting};
use serde_json::{json, Value};

/// What the dock can open on the island.
const OPENS: [&str; 4] = ["tasks", "ai", "clips", "shelf"];

/// The material, for a dock that is made of the same. `fill` is its colour, which
/// may come from what plays.
fn theme(t: &Theme, fill: [u8; 3]) -> Value {
    json!({
        "back": match t.back { Back::Solid => "solid", Back::Glass => "glass", Back::Picture => "picture" },
        "tint": hex(fill), "cover": t.cover, "blur": t.blur, "vivid": t.vivid,
        "edge": t.edge, "shine": t.shine, "line": hex(t.line), "pen": t.pen,
        "corner": match t.corner {
            Corner::Round => "round", Corner::Cut => "cut", Corner::Slash => "slash", Corner::Backslash => "backslash",
            Corner::Sharp => "sharp", Corner::Hex => "hex", Corner::Bracket => "bracket",
        },
        "round": t.round,
        // Dark words on a white island.
        "paper": t.paper(),
    })
}

/// The cards of plugins, with their buttons. Not the long text, which nobody
/// reads in a dock.
fn card((id, c): (&str, &plugins::Card)) -> Value {
    // It has buttons only, so the first switcher becomes some that lead to the other options.
    let mut actions: Vec<Value> = c.controls.iter().find_map(|control| match control {
        Control::Set { id, kind: Setting::Choice(all), now, .. } => {
            let others = all.iter().filter(|o| *now != o.0);
            Some(others.map(|o| json!({ "id": format!("{id}\t{}", o.0), "label": o.1 })).collect())
        }
        _ => None,
    }).unwrap_or_default();
    actions.extend(c.actions.iter().filter(|a| a.url.is_empty()).map(|a| json!({ "id": a.id, "label": a.label })));
    let values = c.controls.iter().find_map(|control| match control {
        Control::Values(all) => Some(all.iter().map(|t| format!("{} {}", t.label, t.value).trim().to_owned()).collect::<Vec<_>>().join("  ")),
        _ => None,
    });
    let text = Some(&c.text).filter(|t| !t.is_empty()).cloned().or(values).unwrap_or_default();
    json!({
        "id": id, "name": c.name, "title": c.title, "text": text, "bar": c.bar, "badge": c.badge,
        "part": (c.progress >= 0.0).then_some(c.progress), "colour": c.tint.map(hex), "icon": c.icon,
        "actions": actions,
    })
}

impl App {
    /// Tells the dock how things are, of which only what changed is sent. What was
    /// copied and what AI tools say is never told.
    pub(super) fn tell_dock(&self) {
        if !link::on() {
            return;
        }
        let v = &self.views;
        self.tell_theme();
        link::tell("timer", v.focus.as_ref().map_or(Value::Null, |f| {
            let (until, left, resting) = f.told();
            json!({ "until": until, "left": left, "resting": resting, "length": f.length() })
        }));
        link::tell("tasks", v.todo.as_ref().map_or(Value::Null, |t| json!(t.left())));
        link::tell("call", v.call.as_ref().map_or(Value::Null, |c| {
            let (name, pids, since) = c.told();
            json!({ "name": name, "pids": pids, "since": since })
        }));
        link::tell("ears", bluetooth::worn().first().map_or(Value::Null, |d| {
            let level = |l: Option<bluetooth::Level>| l.map(|l| l.percent);
            let b = d.battery;
            json!({ "name": d.name, "left": level(b.left), "right": level(b.right), "case": level(b.case), "whole": level(b.whole) })
        }));
        link::tell("ai", v.ai.iter().flat_map(Ai::told).map(|(phase, pids)| json!({
            "phase": match phase { ai::Phase::Waiting => "waiting", ai::Phase::Done => "done", _ => "working" }, "pids": pids,
        })).collect());
        link::tell("limit", v.ai.as_ref().and_then(Ai::used).map_or(Value::Null, |u| json!(u)));
        link::tell("opens", OPENS.iter().filter(|w| self.offers(w)).map(|w| (w.to_string(), json!(self.state.has(self.card(w))))).collect::<serde_json::Map<_, _>>().into());
        link::tell("cards", v.plugins.iter().flat_map(Plugins::cards).map(card).collect());
    }

    /// The card that something is on now.
    fn card(&self, what: &str) -> Kind {
        match what {
            "tasks" if self.joined() => Kind::Calendar,
            "tasks" => Kind::Todo,
            "clips" => Kind::Clips,
            "shelf" => Kind::Shelf,
            _ => Kind::Ai,
        }
    }

    /// Whether the user has it switched on.
    fn offers(&self, what: &str) -> bool {
        let c = &self.config;
        match what { "tasks" => c.todo_card, "clips" => c.clip_card, "shelf" => c.shelf, _ => c.usage }
    }

    /// As the island looks right now, also while a theme is being made.
    pub(super) fn tell_theme(&self) {
        if link::on() {
            let (t, fill) = self.island_colours(self.shown_theme());
            link::tell("theme", theme(&t, fill));
        }
    }

    pub(super) fn dock(&mut self, ask: Ask) -> Result<()> {
        match ask {
            Ask::Hello => self.tell_dock(),
            Ask::Timer | Ask::TimerStop => {
                if let Some(view) = &mut self.views.focus {
                    if ask == Ask::Timer { view.toggle(&self.ui)? } else { view.stop(&self.ui)? }
                    self.focus_changed();
                    return self.refresh();
                }
            }
            Ask::Click(id, action) => match action.split_once('\t') {
                // An option of a switcher.
                Some((what, to)) => plugins::click(&id, what, Some(json!(to))),
                None => plugins::click(&id, &action, None),
            },
            // Only what a plugin says of a click of ours.
            Ask::Done(_) => {}
            Ask::Open(what) => {
                let kind = self.card(&what);
                if OPENS.contains(&&what[..]) && self.offers(&what) && self.state.has(kind) {
                    self.state.reveal();
                    self.state.peek(true);
                    self.state.open(kind);
                    // Closes by itself unless the pointer is on it by then.
                    self.start(Timer::Close, KEYED);
                    return self.refresh();
                }
            }
            Ask::Ears => {
                #[cfg(windows)]
                bluetooth::again();
            }
            Ask::Alert(alert) => return self.status(Status::App(alert)),
            Ask::Set(new) => {
                plugins::choose(plugins::DOCK, &new);
                return self.fill_settings(Some(Page::Plugin), None);
            }
            Ask::Card(_) => {}
            Ask::Settings => {
                self.plugin_page = Some(plugins::DOCK.into());
                return self.open_settings(Page::Plugin);
            }
            Ask::Off => {
                // It stays when that cannot be kept, as it would be back next time.
                let _ = plugins::off(plugins::DOCK);
                self.fill_settings(Some(Page::Plugin), None)?;
                return self.fill_settings(Some(Page::Plugins), None);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switcher_is_buttons_in_the_dock() {
        let choice = |id: &str| json!({ "type": "choice", "id": id, "options": ["silent", { "id": "turbo", "label": "Turbo" }, "eco"], "value": "silent" });
        let controls = plugins::controls::read(&json!({ "controls": [
            { "type": "values", "values": [{ "label": "CPU", "value": "62" }, { "label": "Fan", "value": "2400" }] }, choice("mode"), choice("light"),
        ] }));
        let of = |id: &str, url: &str| plugins::Action { id: id.into(), label: id.into(), url: url.into() };
        let c = plugins::Card { controls, actions: vec![of("show", ""), of("site", "https://example.com")], ..Default::default() };
        let told = card(("control", &c));
        assert_eq!(told["text"], "CPU 62  Fan 2400");
        // Only the first one, without the option that is on. Then its own buttons.
        assert_eq!(told["actions"], json!([
            { "id": "mode\tturbo", "label": "Turbo" }, { "id": "mode\teco", "label": "eco" }, { "id": "show", "label": "show" },
        ]));
        let plain = plugins::Card { text: "As before".into(), ..Default::default() };
        assert_eq!((&card(("a", &plain))["text"], &card(("a", &plain))["actions"]), (&json!("As before"), &json!([])));
    }
}
