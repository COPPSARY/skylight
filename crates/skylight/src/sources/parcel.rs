//! Files that the shelf writes itself: of something that only another app had,
//! and of links and texts that go out together with files.

use super::shelf::Thing;
use std::io::Write;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Where they are saved. The system clears it.
pub fn received() -> PathBuf {
    // Everyone has the same one on Linux.
    #[cfg(target_os = "linux")]
    let name = format!("skylight-shelf-{}", unsafe { libc::geteuid() });
    #[cfg(not(target_os = "linux"))]
    let name = "skylight-shelf";
    std::env::temp_dir().join(name)
}

/// Makes the folder for this user only. False if it belongs to somebody else.
#[cfg(target_os = "linux")]
fn own(folder: &Path) -> bool {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let _ = std::fs::DirBuilder::new().mode(0o700).create(folder);
    std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o077 == 0)
}

/// The name another app gave a file, without anything that leads elsewhere.
pub fn safe(name: &str) -> String {
    let last = name.rsplit(['\\', '/']).next().unwrap_or_default();
    let odd = |c: char| c.is_control() || "<>:\"|?*".contains(c);
    let clean: String = last.chars().map(|c| if odd(c) { '_' } else { c }).collect();
    let clean = clean.trim_matches([' ', '.']);
    let clean: String = if clean.is_empty() { "File".into() } else { clean.chars().take(150).collect() };
    // Windows keeps these for devices, whatever comes after the dot.
    let stem = clean.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let port = |s: &str| s.len() == 4 && (s.starts_with("COM") || s.starts_with("LPT")) && s.ends_with(|c: char| c.is_ascii_digit());
    if ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || port(&stem) { format!("_{clean}") } else { clean }
}

/// A new folder for each time, so that names can stay as they are.
pub fn room() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    if !own(&received()) {
        return None;
    }
    let folder = received().join(SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_nanos().to_string());
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

/// Makes a new file, and never over another one.
pub fn free(folder: &Path, name: &str) -> Option<(PathBuf, File)> {
    let mut path = folder.join(name);
    let mut turn = 2;
    while path.exists() {
        path = folder.join(format!("{turn} {name}"));
        turn += 1;
    }
    let file = File::create_new(&path).ok()?;
    Some((path, file))
}

/// Writes these into a new file.
pub fn put(folder: &Path, name: &str, bytes: &[u8]) -> Option<PathBuf> {
    let (path, mut file) = free(folder, name)?;
    file.write_all(bytes).ok()?;
    Some(path)
}

/// A link or a text as a file: what it is called, and what is in it.
pub fn as_file(what: &Thing) -> Option<(String, Vec<u8>)> {
    let name = |end: &str| {
        let short: String = safe(&what.name().replace(['/', '\\'], "-")).chars().take(80).collect();
        format!("{}{end}", short.trim_end())
    };
    match what {
        Thing::File(_) => None,
        Thing::Link { url, .. } => {
            let (end, text) = shortcut(url, &what.name());
            Some((name(end), text.into_bytes()))
        }
        Thing::Text(text) => Some((name(".txt"), text.clone().into_bytes())),
    }
}

/// A file that leads to a website, the way each system has them.
#[cfg(windows)]
fn shortcut(url: &str, _: &str) -> (&'static str, String) {
    (".url", format!("[InternetShortcut]\r\nURL={url}\r\n"))
}
#[cfg(target_os = "macos")]
fn shortcut(url: &str, _: &str) -> (&'static str, String) {
    let url = url.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let head = r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>URL</key><string>"#;
    (".webloc", format!("{head}{url}</string></dict></plist>\n"))
}
#[cfg(target_os = "linux")]
fn shortcut(url: &str, name: &str) -> (&'static str, String) {
    // A title is on one line and has no control characters, see `Thing::link`.
    let (url, name) = (url.replace('\\', "\\\\"), name.replace('\\', "\\\\"));
    (".desktop", format!("[Desktop Entry]\nType=Link\nName={name}\nURL={url}\nIcon=text-html\n"))
}

/// All of these as files, for when there is a file among them.
#[cfg(not(windows))]
pub fn files(things: &[Thing]) -> Option<Vec<PathBuf>> {
    if things.iter().all(|t| t.path().is_some()) {
        return Some(things.iter().filter_map(|t| t.path().map(Into::into)).collect());
    }
    let folder = room()?;
    let all = things.iter().filter_map(|t| match t.path() {
        Some(path) => Some(path.into()),
        None => as_file(t).and_then(|(name, bytes)| put(&folder, &name, &bytes)),
    });
    Some(all.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_lead_elsewhere() {
        for (name, good) in [
            ("a.png", "a.png"), ("..\\..\\evil.exe", "evil.exe"), ("../../evil", "evil"), ("C:\\x\\y.txt", "y.txt"),
            ("a:b?.txt", "a_b_.txt"), ("..", "File"), ("", "File"), (" .x. ", "x"),
            ("nul", "_nul"), ("Con.tar.gz", "_Con.tar.gz"), ("COM1 .txt", "_COM1 .txt"), ("console.log", "console.log"), ("com10", "com10"),
        ] {
            assert_eq!(safe(name), good, "{name}");
        }
    }

    #[test]
    fn a_link_is_a_file_that_leads_there() {
        let (name, text) = as_file(&Thing::link("https://a.com/?b=c", "One/two").unwrap()).unwrap();
        assert!(name.starts_with("One-two.") && String::from_utf8(text).unwrap().contains("https://a.com/?b=c"));
    }

    #[cfg(not(windows))]
    #[test]
    fn with_a_file_among_them_all_are_files() {
        let link = Thing::link("https://a.com/", "Same").unwrap();
        let all = files(&[Thing::File("/etc/hosts".into()), link, Thing::Text("words".into())]).unwrap();
        assert!(all.len() == 3 && all[0] == Path::new("/etc/hosts") && all[1].exists());
        assert_eq!(std::fs::read_to_string(&all[2]).unwrap(), "words");
        std::fs::remove_dir_all(all[1].parent().unwrap()).unwrap();
    }
}
