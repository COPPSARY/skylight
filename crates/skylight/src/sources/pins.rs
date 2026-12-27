//! What is pinned, saved only if the user asks for that. All of it is in one
//! folder beside the settings: a list with the texts, and the pictures.

use super::clips::{Clip, What};
use super::{picture, post, Event};
use crate::config::Config;
use serde_json::{json, Value};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

const LIST: &str = "pinned.json";

/// Where they are saved.
pub fn folder() -> PathBuf {
    Config::path().with_file_name("clipboard")
}

/// Reads them in the background and posts them, or None if they are there but
/// cannot be read, so that they are not written over.
pub fn open(folder: PathBuf) {
    std::thread::spawn(move || {
        picture::prepare();
        let clips = load(&folder).map(|all| all.into_iter().filter_map(Clip::new).collect());
        post(Event::Pins(clips.ok()));
    });
}

fn load(folder: &Path) -> io::Result<Vec<What>> {
    let text = match fs::read_to_string(folder.join(LIST)) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let all: Vec<Value> = serde_json::from_str(&text)?;
    let mut found = vec![];
    for item in &all {
        if let Some(text) = item["text"].as_str() {
            found.push(What::Text(text.into()));
            continue;
        }
        // Only ever a file of ours, whatever the list says.
        let Some(name) = item["picture"].as_str().filter(|n| ours(n)) else { continue };
        match fs::read(folder.join(name)) {
            Ok(png) => found.push(What::Picture(png.into())),
            // Deleted by the user. One that is only held by another program
            // for now would be lost if it was left out.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(found)
}

/// Whether we could have named a picture this.
fn ours(name: &str) -> bool {
    name.strip_suffix(".png").is_some_and(|n| n.len() == 16 && n.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Writes the list, and only those pictures that are not there yet.
pub fn save(folder: &Path, all: &[What]) -> io::Result<()> {
    if all.is_empty() {
        return forget(folder);
    }
    make(folder)?;
    let mut kept = vec![];
    let mut list = vec![];
    for what in all {
        list.push(match what {
            What::Text(text) => json!({ "text": &**text }),
            What::Picture(png) => {
                let mut hash = DefaultHasher::new();
                png.hash(&mut hash);
                let name = format!("{:016x}.png", hash.finish());
                let path = folder.join(&name);
                if !fs::metadata(&path).is_ok_and(|m| m.len() == png.len() as u64) {
                    write(&path, png)?;
                }
                let item = json!({ "picture": &name });
                kept.push(name);
                item
            }
        });
    }
    write(&folder.join(LIST), &serde_json::to_vec_pretty(&list)?)?;
    // After the list no longer names them.
    sweep(folder, &kept)
}

/// Deletes all that was saved.
pub fn forget(folder: &Path) -> io::Result<()> {
    match fs::remove_file(folder.join(LIST)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    sweep(folder, &[])?;
    // Stays if something else is in it.
    let _ = fs::remove_dir(folder);
    Ok(())
}

/// Deletes our pictures but for those in `kept`.
fn sweep(folder: &Path, kept: &[String]) -> io::Result<()> {
    let Ok(files) = fs::read_dir(folder) else { return Ok(()) };
    for file in files.flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let half = name.strip_suffix(".new").is_some_and(|n| n == LIST || ours(n));
        if half || ours(&name) && !kept.contains(&name) {
            fs::remove_file(file.path())?;
        }
    }
    Ok(())
}

/// Whole or not at all.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    fs::write(&new, bytes)?;
    fs::rename(new, path)
}

/// Other users of the computer have no business in it.
fn make(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    #[cfg(unix)]
    fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("skylight-pins-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut all: Vec<String> = fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }

    #[test]
    fn they_come_back_as_they_were_and_go_without_a_trace() {
        let folder = temp("all");
        assert_eq!(load(&folder).unwrap(), []);
        let all = [
            What::Text(" a \"quoted\"\r\n\u{1794} \u{1f642}".into()), What::Picture(vec![1, 2, 3].into()),
            What::Picture(vec![4; 9].into()),
        ];
        save(&folder, &all).unwrap();
        assert_eq!(load(&folder).unwrap(), all);
        assert_eq!(names(&folder).len(), 3);
        // One picture less, also in the folder.
        save(&folder, &all[..2]).unwrap();
        assert_eq!(load(&folder).unwrap(), all[..2]);
        assert_eq!(names(&folder).len(), 2);
        save(&folder, &[]).unwrap();
        assert!(!folder.exists());
        forget(&folder).unwrap();
    }

    #[test]
    fn what_is_not_ours_is_neither_read_nor_deleted() {
        let folder = temp("others");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("holiday.png"), "mine").unwrap();
        fs::write(folder.join(LIST), r#"[{"picture": "holiday.png"}, {"picture": "../settings.txt"}, {"text": "a"}, 5, {}]"#).unwrap();
        assert_eq!(load(&folder).unwrap(), [What::Text("a".into())]);
        forget(&folder).unwrap();
        assert_eq!(names(&folder), ["holiday.png"]);
        // A picture that is gone is left out, and one that cannot be read is not.
        let name = "0123456789abcdef.png";
        fs::write(folder.join(LIST), format!(r#"[{{"picture": "{name}"}}, {{"text": "a"}}]"#)).unwrap();
        assert_eq!(load(&folder).unwrap(), [What::Text("a".into())]);
        fs::create_dir(folder.join(name)).unwrap();
        assert!(load(&folder).is_err());
        fs::remove_dir(folder.join(name)).unwrap();
        // A list that makes no sense is an error, and not an empty one.
        fs::write(folder.join(LIST), "[{").unwrap();
        assert!(load(&folder).is_err());
        fs::remove_dir_all(&folder).unwrap();
    }
}
