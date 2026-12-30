//! Optional live color-scheme sync for Caelestia shells. When
//! `$XDG_STATE_HOME/caelestia/scheme.json` exists, watches it with `notify`.
//! With `follow_caelestia = yes` in the settings, keeps Skylight's solid theme
//! colour and outline in step with it. Without that line, the chosen theme
//! stays. Does nothing (and spawns no thread) on systems without Caelestia.

use notify::{Event, EventKind, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// Path to Caelestia's live generated scheme JSON.
fn scheme_path() -> Option<PathBuf> {
    let base = crate::boot::folder("XDG_STATE_HOME", ".local/state");
    let path = base.join("caelestia").join("scheme.json");
    path.exists().then_some(path)
}

/// Path to Skylight's `settings.txt`.
fn settings_path() -> PathBuf {
    let base = crate::boot::folder("XDG_CONFIG_HOME", ".config");
    base.join("Skylight").join("settings.txt")
}

fn hex_color(colours: &serde_json::Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| {
        let raw = colours.get(*k)?.as_str()?.trim().trim_start_matches('#');
        (raw.len() == 6 && raw.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| format!("#{}", raw.to_ascii_lowercase()))
    })
}

/// Extracts `(surface_hex, outline_hex)` from Caelestia's `scheme.json`.
pub fn parse_scheme(text: &str) -> Option<(String, String)> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let colours = json.get("colours")?;
    let surface = hex_color(colours, &["surface", "background"])?;
    let outline = hex_color(colours, &["outlineVariant", "outline", "primary"])?;
    Some((surface, outline))
}

/// Whether the settings ask for Caelestia's colours.
fn asked(settings: &str) -> bool {
    let lines = settings.lines().filter(|l| !l.trim_start().starts_with('#'));
    let mut set = lines.filter_map(|l| l.split_once('=')).filter(|(k, _)| k.trim() == "follow_caelestia");
    set.next_back().is_some_and(|(_, v)| matches!(v.trim(), "yes" | "true" | "on" | "1"))
}

/// Updates Skylight's `settings.txt` with `(surface, outline)` if it asks for
/// that and any value changed. Returns `true` when the file was written.
pub fn apply_to(settings: &Path, surface: &str, outline: &str) -> bool {
    let Ok(existing) = std::fs::read_to_string(settings) else { return false };
    if !asked(&existing) {
        return false;
    }
    let updates = [
        ("theme", "solid"),
        ("theme_colour", surface),
        ("theme_line_colour", outline),
        ("theme_edge", "36"),
        ("theme_line_width", "1"),
        ("theme_cover", "100"),
    ];
    let mut out = Vec::new();
    let mut seen = [false; 6];
    for line in existing.lines() {
        let trimmed = line.trim_start();
        if !trimmed.starts_with('#') {
            if let Some((key, _)) = line.split_once('=') {
                let key = key.trim();
                if let Some((i, (_, val))) = updates.iter().enumerate().find(|(_, (k, _))| *k == key) {
                    out.push(format!("{key} = {val}"));
                    seen[i] = true;
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }
    for (i, (key, val)) in updates.iter().enumerate() {
        if !seen[i] {
            out.push(format!("{key} = {val}"));
        }
    }
    let next = format!("{}\n", out.join("\n"));
    if next == existing {
        return false;
    }
    std::fs::write(settings, next).is_ok()
}

fn sync_once(scheme: &Path) {
    let Ok(text) = std::fs::read_to_string(scheme) else { return };
    if let Some((surface, outline)) = parse_scheme(&text) {
        let _ = apply_to(&settings_path(), &surface, &outline);
    }
}

/// Watches Caelestia's `scheme.json` if present and syncs changes into
/// Skylight's `settings.txt`. Spawns no thread when Caelestia is absent.
pub fn watch() {
    let Some(scheme) = scheme_path() else { return };
    let Some(dir) = scheme.parent().map(Path::to_path_buf) else { return };
    let file = scheme.clone();
    std::thread::spawn(move || {
        sync_once(&file);
        let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
        let Ok(mut watcher) = notify::recommended_watcher(tx) else { return };
        if watcher.watch(&dir, RecursiveMode::NonRecursive).is_err() {
            return;
        }
        for event in rx.into_iter().flatten() {
            let relevant = matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_));
            if relevant && event.paths.iter().any(|p| p.file_name() == file.file_name()) {
                sync_once(&file);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_caelestia_scheme() {
        let json = r#"{"name":"dynamic","colours":{"surface":"0E0E0E","outlineVariant":"484848"}}"#;
        assert_eq!(parse_scheme(json), Some(("#0e0e0e".into(), "#484848".into())));
        assert_eq!(parse_scheme("{}"), None);
    }

    #[test]
    fn applies_without_looping_when_unchanged() {
        let dir = std::env::temp_dir().join(format!("skylight-caelestia-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("settings.txt");
        let mine = "# keep\ntheme = solid\ntheme_colour = #000000\npet = panda\n";
        // Not asked for: nothing is touched.
        std::fs::write(&path, mine).unwrap();
        assert!(!apply_to(&path, "#0e0e0e", "#484848"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), mine);
        std::fs::write(&path, format!("{mine}follow_caelestia = yes\n")).unwrap();
        assert!(apply_to(&path, "#0e0e0e", "#484848"));
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.contains("# keep"));
        assert!(after.contains("pet = panda"));
        assert!(after.contains("theme_colour = #0e0e0e"));
        assert!(after.contains("theme_line_colour = #484848"));
        assert!(!apply_to(&path, "#0e0e0e", "#484848"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
