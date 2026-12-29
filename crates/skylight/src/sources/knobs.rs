//! Settings of plugins. A plugin names them in its `plugin.json`. The settings
//! window shows them like its own and keeps them here, and the program gets them
//! as JSON with each run. So a plugin needs no window for them.

use super::{folder, plain, sys};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::{fs, io};

/// More of them are left out.
const MOST: usize = 24;
/// As many options as an open list has room for.
pub(super) const OPTIONS: usize = 15;
/// Longest text the user can type.
pub const LONG: usize = 400;

/// What is kept for an option, and what it is called.
pub type Choice = (String, String);

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Switch,
    Choice(Vec<Choice>),
    /// From, to, and what stands behind it.
    Number(u32, u32, String),
    Text,
    /// Kept locked, and never shown again.
    Secret,
    /// Runs the plugin with its id as the action.
    Button,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub id: String,
    pub label: String,
    pub note: String,
    /// Stands in an empty text.
    pub hint: String,
    pub kind: Kind,
    /// The title of the group that starts with it, if one does.
    pub group: String,
    /// Another setting, and what it has to be for this one to matter.
    when: Option<(String, Value)>,
    first: Value,
}

/// Options in a manifest or on a card: a word, or an id with a label.
pub fn options(v: &Value) -> Vec<Choice> {
    let mut all: Vec<Choice> = vec![];
    for o in v.as_array().into_iter().flatten() {
        let Some(id) = o.as_str().or(o["id"].as_str()).filter(|id| id.chars().count() <= LONG) else { continue };
        let label = plain(o["label"].as_str().unwrap_or(id), 36);
        if !label.is_empty() && all.iter().all(|a| a.0 != id) && all.len() < OPTIONS {
            all.push((id.into(), label));
        }
    }
    all
}

/// The settings a manifest names. What is wrong is left out.
pub fn fields(manifest: &Value) -> Vec<Field> {
    let mut all: Vec<Field> = vec![];
    for v in manifest["settings"].as_array().into_iter().flatten() {
        let get = |what: &str, most| v[what].as_str().map(|t| plain(t, most)).unwrap_or_default();
        let id = v["id"].as_str().filter(|id| (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)));
        let (Some(id), label) = (id, get("label", 40)) else { continue };
        let first = &v["default"];
        let (kind, first) = match v["type"].as_str() {
            Some("switch") => (Kind::Switch, json!(first == true)),
            Some("choice") => {
                let options = options(&v["options"]);
                let first = first.as_str().or(options.first().map(|o| o.0.as_str())).unwrap_or_default().to_owned();
                (Kind::Choice(options), json!(first))
            }
            Some("number") => {
                let number = |v: &Value, other: u32| v.as_u64().map_or(other, |n| n.min(100_000) as u32);
                let from = number(&v["min"], 0);
                let to = number(&v["max"], 100).max(from + 1);
                (Kind::Number(from, to, v["unit"].as_str().map(visible_unit).unwrap_or_default()), json!(number(first, from).clamp(from, to)))
            }
            Some("text") => (Kind::Text, json!(first.as_str().unwrap_or_default())),
            Some("secret") => (Kind::Secret, json!("")),
            Some("button") => (Kind::Button, Value::Null),
            _ => continue,
        };
        // Two that look the same could not be told apart.
        if !label.is_empty() && all.len() < MOST && all.iter().all(|f| f.id != id && f.label != label) {
            all.push(Field { id: id.into(), label, note: get("note", 90), hint: get("hint", 40), group: get("group", 40), when: when(&v["when"]), kind, first });
        }
    }
    all
}

/// `{ "id": "look", "is": "own" }`, or a list of what it can be.
fn when(v: &Value) -> Option<(String, Value)> {
    Some((v["id"].as_str()?.into(), v.get("is")?.clone()))
}

/// With the space in front of it, if it has one.
pub(super) fn visible_unit(unit: &str) -> String {
    let space = if unit.starts_with(' ') { " " } else { "" };
    format!("{space}{}", plain(unit, 8))
}

impl Field {
    /// Whether it matters, as the others are now.
    pub fn counts(&self, values: &Map<String, Value>) -> bool {
        self.when.as_ref().is_none_or(|(id, is)| values.get(id).is_none_or(|v| v == is || is.as_array().is_some_and(|all| all.contains(v))))
    }

    /// Whether it can have this value.
    pub fn fits(&self, v: &Value) -> bool {
        match self.kind {
            Kind::Switch => v.is_boolean(),
            Kind::Number(from, to, _) => v.as_u64().is_some_and(|n| (from as u64..=to as u64).contains(&n)),
            Kind::Choice(_) | Kind::Text | Kind::Secret => v.is_string(),
            Kind::Button => false,
        }
    }

    /// What is kept, if it still fits, or else what the plugin begins with.
    fn fit(&self, kept: Option<&Value>) -> Value {
        kept.filter(|v| self.fits(v)).unwrap_or(&self.first).clone()
    }
}

/// What the user set, by plugin: in the open, and locked.
type Kept = BTreeMap<String, [Map<String, Value>; 2]>;
static KEPT: Mutex<Kept> = Mutex::new(BTreeMap::new());

fn files(id: &str) -> [PathBuf; 2] {
    let folder = folder().with_file_name("plugin-settings");
    [folder.join(format!("{id}.json")), folder.join(format!("{id}.key"))]
}

fn read(id: &str) -> [Map<String, Value>; 2] {
    let [open, locked] = files(id);
    [fs::read(open).ok(), sys::kept(&locked)].map(|t| t.and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default())
}

fn kept() -> MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

/// The value of each setting now.
pub fn values(id: &str, fields: &[Field]) -> Map<String, Value> {
    let mut all = kept();
    let [open, locked] = all.entry(id.into()).or_insert_with(|| read(id));
    let of = |f: &Field| f.fit(if f.kind == Kind::Secret { locked.get(&f.id) } else { open.get(&f.id) });
    fields.iter().filter(|f| f.kind != Kind::Button).map(|f| (f.id.clone(), of(f))).collect()
}

/// Changes one. While a slider moves it is not `done`, and nothing is written.
pub fn set(id: &str, field: &Field, value: Value, done: bool) -> io::Result<()> {
    let mut all = kept();
    let mine = all.entry(id.into()).or_insert_with(|| read(id));
    let secret = field.kind == Kind::Secret;
    let part = &mut mine[secret as usize];
    if value == "" && secret { part.remove(&field.id) } else { part.insert(field.id.clone(), value) };
    if !done {
        return Ok(());
    }
    let file = &files(id)[secret as usize];
    if secret && part.is_empty() {
        return gone(fs::remove_file(file));
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let text = serde_json::to_vec_pretty(&part)?;
    if secret {
        return sys::keep(file, &text);
    }
    let new = file.with_extension("json.new");
    fs::write(&new, text)?;
    fs::rename(new, file)
}

fn gone(done: io::Result<()>) -> io::Result<()> {
    done.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

/// The user removed the plugin, so what it was told goes too.
pub fn forget(id: &str) -> io::Result<()> {
    kept().remove(id);
    files(id).into_iter().try_for_each(|file| gone(fs::remove_file(file)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_names_its_settings() {
        let all = fields(&json!({ "settings": [
            { "id": "a", "type": "switch", "label": "A", "default": true },
            { "id": "b", "type": "choice", "label": "B", "options": ["x", { "id": "y", "label": "Why" }, "x", 5], "default": "y" },
            { "id": "c", "type": "number", "label": "C", "min": 2, "max": 9, "unit": " s", "default": 50 },
            { "id": "d", "type": "text", "label": "D", "hint": "Name" },
            { "id": "e", "type": "secret", "label": "E", "default": "known" },
            { "id": "f", "type": "button", "label": "F", "note": "Does it" },
        ] }));
        assert_eq!(all.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "d", "e", "f"]);
        assert_eq!(all[1].kind, Kind::Choice(vec![("x".into(), "x".into()), ("y".into(), "Why".into())]));
        assert_eq!(all[2].kind, Kind::Number(2, 9, " s".into()));
        // A secret in a manifest would be none.
        assert_eq!(all.iter().map(|f| f.first.clone()).collect::<Vec<_>>(), [json!(true), json!("y"), json!(9), json!(""), json!(""), Value::Null]);
    }

    #[test]
    fn what_is_wrong_is_left_out() {
        let one = |v: Value| fields(&json!({ "settings": [v] })).len();
        for bad in [json!(1), json!({}), json!({ "id": "a", "label": "A" }), json!({ "id": "a b", "type": "text", "label": "A" }),
            json!({ "id": "", "type": "text", "label": "A" }), json!({ "id": "a", "type": "text" }), json!({ "id": "a", "type": "other", "label": "A" })] {
            assert_eq!(one(bad.clone()), 0, "{bad}");
        }
        assert!(fields(&json!({ "settings": "settings" })).is_empty() && fields(&json!({})).is_empty());
        let text = |id: &str, label: &str| json!({ "id": id, "type": "text", "label": label });
        assert_eq!(fields(&json!({ "settings": [text("a", "A"), text("a", "B"), text("b", "A"), text("b", "B")] })).len(), 2);
        let many: Vec<_> = (0..99).map(|n| text(&n.to_string(), &n.to_string())).collect();
        assert_eq!(fields(&json!({ "settings": many })).len(), MOST);
        // A range that ends before it starts still has two ends.
        let odd = fields(&json!({ "settings": [{ "id": "n", "type": "number", "label": "N", "min": 9, "max": 2 }] }));
        assert_eq!(odd[0].kind, Kind::Number(9, 10, String::new()));
    }

    #[test]
    fn only_what_fits_is_taken() {
        let all = fields(&json!({ "settings": [
            { "id": "s", "type": "switch", "label": "S" }, { "id": "n", "type": "number", "label": "N", "min": 1, "max": 5, "default": 2 },
        ] }));
        assert_eq!((all[0].fit(Some(&json!(true))), all[0].fit(Some(&json!("yes"))), all[0].fit(None)), (json!(true), json!(false), json!(false)));
        assert_eq!((all[1].fit(Some(&json!(5))), all[1].fit(Some(&json!(6))), all[1].fit(Some(&json!(-1)))), (json!(5), json!(2), json!(2)));
    }

    #[test]
    fn a_secret_is_kept_and_read_again() {
        let file = std::env::temp_dir().join(format!("skylight-knobs-{}.key", std::process::id()));
        sys::keep(&file, b"{\"key\":\"abc\"}").unwrap();
        assert_eq!(sys::kept(&file).as_deref(), Some(&b"{\"key\":\"abc\"}"[..]));
        if cfg!(windows) {
            assert!(!fs::read(&file).unwrap().windows(3).any(|w| w == b"abc"));
        }
        fs::remove_file(file).unwrap();
    }
}
