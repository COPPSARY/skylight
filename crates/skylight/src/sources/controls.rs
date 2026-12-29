//! What a card lets the user set, and small values and lists on it. They use the
//! same words as the settings of a plugin, see `knobs`. The program is told what
//! was used by its `id`, and what it was set to.

use super::knobs::{self, Choice};
use super::{plain, web};
use serde_json::{json, Value};

/// More of them are left out, as a card is no page.
pub const MOST: usize = 6;
/// As many fit side by side.
pub const OPTIONS: usize = 4;
pub const TILES: usize = 4;
pub const ROWS: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Choice(Vec<Choice>),
    /// From, to, and what stands behind it.
    Number(u32, u32, String),
    Switch,
}

/// Something small to read: what it is, how it is, and how full from 0 to 1, or
/// less for none.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub label: String,
    pub value: String,
    pub part: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Empty for one that cannot be clicked.
    pub id: String,
    pub icon: String,
    pub text: String,
    pub note: String,
    /// If set, a click opens this address of the web.
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Set { id: String, label: String, kind: Kind, now: Value },
    Values(Vec<Tile>),
    List(Vec<Row>),
}

/// An id that a program can be told, as with buttons.
fn id(v: &Value) -> Option<String> {
    v["id"].as_str().filter(|id| !id.is_empty() && id.len() <= 200 && !id.contains('\0')).map(Into::into)
}

/// Those on a card. What is wrong is left out, and the rest stays.
pub fn read(card: &Value) -> Vec<Control> {
    let mut all: Vec<Control> = vec![];
    for v in card["controls"].as_array().into_iter().flatten() {
        let text = |v: &Value, what: &str, most| v[what].as_str().map(|t| plain(t, most)).unwrap_or_default();
        let set = |kind, now| Some(Control::Set { id: id(v)?, label: text(v, "label", 40), kind, now });
        let one = match v["type"].as_str() {
            Some("choice") => {
                let mut options = knobs::options(&v["options"]);
                options.truncate(OPTIONS);
                // None of them may be the one, as with something the user set elsewhere.
                let now = v["value"].as_str().unwrap_or_default();
                if options.len() < 2 { None } else { set(Kind::Choice(options), json!(now)) }
            }
            Some("number") => {
                let number = |v: &Value| v.as_f64().map(|n| n.round().clamp(0.0, 100_000.0) as u32);
                let from = number(&v["min"]).unwrap_or(0);
                let to = number(&v["max"]).unwrap_or(100).max(from + 1);
                let unit = v["unit"].as_str().map(knobs::visible_unit).unwrap_or_default();
                set(Kind::Number(from, to, unit), json!(number(&v["value"]).unwrap_or(from).clamp(from, to)))
            }
            Some("switch") => set(Kind::Switch, json!(v["value"] == true)).filter(|c| !matches!(c, Control::Set { label, .. } if label.is_empty())),
            Some("values") => {
                let tiles: Vec<_> = v["values"].as_array().into_iter().flatten().filter_map(|t| {
                    let part = t["progress"].as_f64().map_or(-1.0, |p| (p as f32).clamp(0.0, 1.0));
                    Some(Tile { label: text(t, "label", 20), value: text(t, "value", 16), part }).filter(|t| !t.value.is_empty())
                }).take(TILES).collect();
                (!tiles.is_empty()).then_some(Control::Values(tiles))
            }
            Some("list") => {
                let rows: Vec<_> = v["rows"].as_array().into_iter().flatten().filter_map(|r| {
                    let row = Row { id: id(r).unwrap_or_default(), icon: text(r, "icon", 20), text: text(r, "text", 120), note: text(r, "note", 60), url: web(&r["url"]) };
                    Some(row).filter(|r| !r.text.is_empty())
                }).take(ROWS).collect();
                (!rows.is_empty()).then_some(Control::List(rows))
            }
            _ => None,
        };
        let Some(one) = one else { continue };
        // Two with one id could not be told apart.
        let known = |c: &Control| matches!((c, &one), (Control::Set { id: a, .. }, Control::Set { id: b, .. }) if a == b);
        if all.len() < MOST && !all.iter().any(known) {
            all.push(one);
        }
    }
    all
}

impl Control {
    /// Whether it can be set to this.
    pub fn takes(&self, to: &Value) -> bool {
        match self {
            Self::Set { kind: Kind::Choice(options), .. } => options.iter().any(|o| to == &o.0),
            Self::Set { kind: Kind::Number(from, most, _), .. } => to.as_u64().is_some_and(|n| (u64::from(*from)..=u64::from(*most)).contains(&n)),
            Self::Set { kind: Kind::Switch, .. } => to.is_boolean(),
            _ => false,
        }
    }
}

/// What a program is told in its environment.
pub fn said(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_names_its_controls() {
        let all = read(&json!({ "controls": [
            { "id": "mode", "type": "choice", "options": ["silent", { "id": "turbo", "label": "Turbo" }], "value": "turbo" },
            { "id": "limit", "type": "number", "label": "Limit", "min": 40, "max": 100, "unit": " %", "value": 300 },
            { "id": "read", "type": "switch", "label": "Read aloud", "value": true },
            { "type": "values", "values": [{ "label": "CPU", "value": "62°", "progress": 2 }, { "label": "GPU" }, { "value": "80 %" }] },
            { "type": "list", "rows": [{ "id": "a", "text": "One", "url": "calc.exe" }, { "text": "" }, { "text": "Two\nlines", "note": "n" }] },
        ] }));
        assert_eq!(all.len(), 5);
        assert!(matches!(&all[0], Control::Set { kind: Kind::Choice(o), now, .. } if o.len() == 2 && now == "turbo"));
        assert!(matches!(&all[1], Control::Set { kind: Kind::Number(40, 100, u), now, .. } if u == " %" && now == 100));
        assert!(matches!(&all[2], Control::Set { kind: Kind::Switch, now, .. } if now == true));
        assert!(matches!(&all[3], Control::Values(t) if t.len() == 2 && t[0].part == 1.0 && t[1].part < 0.0));
        // Nothing but an address of the web is ever opened.
        assert!(matches!(&all[4], Control::List(r) if r.len() == 2 && r[0].url.is_empty() && r[1].text == "Two lines" && r[1].id.is_empty()));
    }

    #[test]
    fn what_is_wrong_is_left_out_and_the_rest_stays() {
        let good = json!({ "id": "s", "type": "switch", "label": "S" });
        for bad in [json!(1), json!({}), json!({ "id": "x", "type": "other", "label": "X" }), json!({ "type": "switch", "label": "No id" }),
            json!({ "id": "x", "type": "switch" }), json!({ "id": "x", "type": "choice", "options": ["one"] }), json!({ "id": "x\0", "type": "number" }),
            json!({ "type": "values", "values": [] }), json!({ "type": "values", "values": 4 }), json!({ "type": "list" })] {
            assert_eq!(read(&json!({ "controls": [bad, good] })).len(), 1, "{bad}");
        }
        for odd in [json!({}), json!({ "controls": "all" }), json!({ "controls": { "id": "a" } })] {
            assert!(read(&odd).is_empty(), "{odd}");
        }
        assert_eq!(read(&json!({ "controls": [good, good] })).len(), 1);
        let many: Vec<_> = (0..50).map(|n| json!({ "id": n.to_string(), "type": "switch", "label": "S" })).collect();
        assert_eq!(read(&json!({ "controls": many })).len(), MOST);
        let rows: Vec<_> = (0..90).map(|n| json!({ "text": n.to_string() })).collect();
        assert!(matches!(&read(&json!({ "controls": [{ "type": "list", "rows": rows }] }))[0], Control::List(r) if r.len() == ROWS));
    }

    #[test]
    fn it_is_only_set_to_what_it_can_be() {
        let all = read(&json!({ "controls": [
            { "id": "a", "type": "choice", "options": ["x", "y"] }, { "id": "b", "type": "number", "min": 2, "max": 4 }, { "id": "c", "type": "switch", "label": "C" },
        ] }));
        let takes = |at: usize, good: &[Value], bad: &[Value]| {
            good.iter().for_each(|v| assert!(all[at].takes(v), "{v}"));
            bad.iter().for_each(|v| assert!(!all[at].takes(v), "{v}"));
        };
        takes(0, &[json!("x")], &[json!("z"), json!(1), Value::Null]);
        takes(1, &[json!(2), json!(4)], &[json!(5), json!(1), json!("3")]);
        takes(2, &[json!(false)], &[json!("true"), json!(0)]);
        assert_eq!([said(&json!("x")), said(&json!(3)), said(&json!(true))], ["x", "3", "true"]);
    }
}
