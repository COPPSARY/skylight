//! Keyboard shortcuts that work in every app. Wayland lets no program listen
//! for keys, so these are added to the desktop's own custom shortcuts, each
//! starting this program with `--key`. KDE Plasma instead tells the running
//! island itself, see `kde`.

use crate::hyprland;
use crate::kde;
use std::process::{Command, Stdio};

const LIST: &str = "org.gnome.settings-daemon.plugins.media-keys";
const ENTRY: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const BASE: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";

/// Reads "Ctrl+Alt+I" into the desktop's way of writing it. Needs at least
/// one of Ctrl, Alt or Win.
fn parse(text: &str) -> Option<String> {
    let (mut held, mut key, mut strong) = (String::new(), None, false);
    for part in text.split('+').map(|p| p.trim().to_uppercase()) {
        match part.as_str() {
            "CTRL" => (held.push_str("<Control>"), strong = true).0,
            "ALT" => (held.push_str("<Alt>"), strong = true).0,
            "WIN" => (held.push_str("<Super>"), strong = true).0,
            "SHIFT" => held.push_str("<Shift>"),
            "SPACE" => key = Some("space".to_string()),
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => key = Some(p.to_lowercase()),
            p => {
                let n: u32 = p.strip_prefix('F')?.parse().ok().filter(|n| (1..=24).contains(n))?;
                key = Some(format!("F{n}"));
            }
        }
    }
    key.filter(|_| strong).map(|k| held + &k)
}

fn gsettings(args: &[&str]) -> Option<String> {
    let out = Command::new("gsettings").args(args).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The paths in a list such as `['/a/', '/b/']` or `@as []`.
fn paths(list: &str) -> Vec<String> {
    list.split('\'').skip(1).step_by(2).map(Into::into).collect()
}

fn write_list(all: &[String]) -> bool {
    let quoted: Vec<String> = all.iter().map(|p| format!("'{p}'")).collect();
    let text = format!("[{}]", quoted.join(", "));
    gsettings(&["set", LIST, "custom-keybindings", &text]).is_some()
}

fn ours(i: usize) -> String {
    format!("{BASE}skylight-{i}/")
}

/// A word quoted the way the desktop splits commands.
pub(crate) fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// A text value as `gsettings set` reads it.
fn variant(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Adds `keys` as shortcuts 1, 2, 3… and returns those that could not be,
/// which usually means something else has them.
pub fn set(_: u32, keys: &[String]) -> Vec<String> {
    if hyprland::session() {
        return hyprland::set_keys(keys);
    }
    if kde::session() {
        return kde::set_keys(keys);
    }
    let wanted = keys.iter().enumerate().filter(|(_, t)| !t.is_empty());
    let Some(list) = gsettings(&["get", LIST, "custom-keybindings"]) else {
        return wanted.map(|(_, t)| t.clone()).collect();
    };
    let mut all = paths(&list);
    let others: Vec<String> = all
        .iter()
        .filter(|p| !p.contains("skylight-"))
        .filter_map(|p| gsettings(&["get", &format!("{ENTRY}:{p}"), "binding"]))
        .map(|b| b.trim_matches('\'').to_lowercase())
        .collect();
    let Ok(exe) = std::env::current_exe() else { return vec![] };
    let mut taken = vec![];
    for (i, text) in wanted {
        let Some(binding) = parse(text).filter(|b| !others.contains(&b.to_lowercase())) else {
            taken.push(text.clone());
            continue;
        };
        let path = ours(i + 1);
        let schema = format!("{ENTRY}:{path}");
        let command = format!("{} --key {}", quoted(&exe.to_string_lossy()), i + 1);
        let done = [("name", format!("Skylight {}", i + 1)), ("command", command), ("binding", binding)]
            .iter()
            .all(|(key, value)| gsettings(&["set", &schema, key, &variant(value)]).is_some());
        if !done {
            taken.push(text.clone());
        } else if !all.contains(&path) {
            all.push(path);
        }
    }
    if !write_list(&all) {
        return keys.iter().filter(|t| !t.is_empty()).cloned().collect();
    }
    taken
}

pub fn clear(_: u32, count: usize) {
    if hyprland::session() {
        return hyprland::clear_keys(count);
    }
    if kde::session() {
        return kde::clear_keys(count);
    }
    clear_gnome(count);
}

/// Takes them out of every desktop, as Skylight is removed. The user may have
/// had it on GNOME before. KDE and Hyprland have none left once the island is gone.
pub fn forget(count: usize) {
    if hyprland::session() {
        hyprland::clear_keys(count);
    }
    if kde::session() {
        kde::clear_keys(count);
    }
    clear_gnome(count);
}

fn clear_gnome(count: usize) {
    let Some(list) = gsettings(&["get", LIST, "custom-keybindings"]) else { return };
    let mine: Vec<String> = (1..=count).map(ours).collect();
    let mut all = paths(&list);
    let before = all.len();
    all.retain(|p| !mine.contains(p));
    if all.len() != before && write_list(&all) {
        for path in mine {
            let _ = gsettings(&["reset-recursively", &format!("{ENTRY}:{path}")]);
        }
    }
}

/// Gives the shortcuts back as the island leaves. KDE would keep them from
/// every other app. They are set again at the next start.
pub fn stop(count: usize) {
    if hyprland::session() {
        hyprland::clear_keys(count);
    }
    if kde::session() {
        kde::clear_keys(count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_parse() {
        assert_eq!(parse("Ctrl+Alt+I").as_deref(), Some("<Control><Alt>i"));
        assert_eq!(parse("win + shift + f5").as_deref(), Some("<Super><Shift>F5"));
        for bad in ["I", "Shift+I", "Ctrl+", "Ctrl+Alt+Nope", ""] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(paths("@as []"), Vec::<String>::new());
        assert_eq!(paths("['/a/', '/b/']"), ["/a/", "/b/"]);
    }
}
