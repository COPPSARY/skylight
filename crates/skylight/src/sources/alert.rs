//! Short alerts from an app that has a plugin here. It cannot wait until its
//! card is asked for again, so it writes them to where the hooks write.

use super::plugins::{plain, whole};
use serde_json::Value;

/// What a plugin tells at once.
#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    /// The folder of its plugin.
    pub from: String,
    /// What changed. The next alert about the same takes its place.
    pub about: String,
    pub title: String,
    pub text: String,
    /// Shown whole below them, over as many lines as it needs.
    pub long: String,
    pub icon: String,
    /// 0 to 100, drawn as a bar.
    pub level: Option<u8>,
    pub tint: Option<[u8; 3]>,
    /// What a click on it does, like a button on the card.
    pub action: Option<String>,
}

pub fn parse(v: &Value) -> Option<Alert> {
    let get = |what: &str, most| v[what].as_str().map(|t| plain(t, most)).unwrap_or_default();
    Some(Alert {
        from: v["from"].as_str()?.into(),
        about: get("about", 20),
        title: Some(get("title", 60)).filter(|t| !t.is_empty())?,
        text: get("text", 120),
        long: v["long"].as_str().map(whole).unwrap_or_default(),
        icon: get("icon", 20),
        level: v["level"].as_f64().map(|l| l.clamp(0.0, 100.0) as u8),
        tint: v["color"].as_str().and_then(crate::theme::unhex),
        action: v["action"].as_str().filter(|a| !a.is_empty() && !a.contains('\0')).map(Into::into),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_alert_has_a_sender_and_a_title() {
        let a = parse(&json!({"kind": "alert", "from": "fans", "about": "mode", "title": "Silent", "text": "Mode", "icon": "moon"})).unwrap();
        assert_eq!((a.from.as_str(), a.about.as_str(), a.title.as_str(), a.text.as_str(), a.level), ("fans", "mode", "Silent", "Mode", None));
        for v in [json!({"title": "x"}), json!({"from": "x"}), json!({"from": "x", "title": " "}), json!({"from": 1, "title": "x"})] {
            assert_eq!(parse(&v), None, "{v}");
        }
    }

    #[test]
    fn a_long_text_is_not_cut_like_the_rest() {
        let long = "word ".repeat(200);
        let a = parse(&json!({"from": "x", "title": "t", "long": long})).unwrap();
        assert_eq!((a.text.as_str(), a.long.as_str()), ("", long.trim()));
    }

    #[test]
    fn odd_values_are_made_harmless() {
        let a = parse(&json!({"from": "x", "title": "a\nb\u{202e}c", "text": "y".repeat(500), "level": 900, "color": "red"})).unwrap();
        assert_eq!((a.title.as_str(), a.text.chars().count(), a.level, a.tint), ("a b\u{25a1}c", 121, Some(100), None));
        assert_eq!(parse(&json!({"from": "x", "title": "t", "level": -4})).unwrap().level, Some(0));
    }
}
