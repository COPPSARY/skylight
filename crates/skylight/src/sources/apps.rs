//! Who an app is: its program file, readable name and icon.

use super::media::Art;
use std::collections::HashMap;
use std::sync::Arc;

#[cfg_attr(windows, path = "../windows/sources/apps.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/apps.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/apps.rs")]
mod sys;
pub use sys::exe;
#[cfg(windows)]
pub use sys::{icon, notified, opener, packages};
#[cfg(target_os = "linux")]
pub use sys::{entries, entry, installed, picture, themed_picture};
#[cfg(target_os = "macos")]
pub use sys::{called, face};

/// The program of a running process, as `calls::running` lists it.
pub fn app(pid: u32) -> Option<String> {
    // A Mac app is a folder, and its helpers are the same app.
    #[cfg(target_os = "macos")]
    return exe(pid).map(|p| crate::sources::calls::app_of(&p));
    #[cfg(not(target_os = "macos"))]
    exe(pid)
}

/// Lower-case program name without folder or ending.
pub fn stem(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).into()
}

/// True when the app id `id` names the program `stem`. Ids look like
/// `Player.exe`, `Browser.UserData.Profile1` or `Maker.App_1ab2!Player`.
pub fn belongs(id: &str, stem: &str) -> bool {
    !stem.is_empty() && id.to_lowercase().split(['.', '!', '_', '\\', '/']).any(|part| part == stem)
}

/// Installed web browsers: registered name and program name, lower case.
pub struct Browsers(Vec<(String, String)>);

impl Browsers {
    pub fn has(&self, id: &str) -> bool {
        let lower = id.to_lowercase();
        // Some browsers use an opaque id that is part of their registered name.
        self.0.iter().any(|(name, stem)| belongs(id, stem) || (lower.len() > 7 && name.contains(&lower)))
    }
}

#[derive(Clone)]
pub struct Face {
    pub name: String,
    pub icon: Option<Arc<Art>>,
}

/// Names and icons, looked up once per app.
pub struct Faces {
    side: u32,
    known: HashMap<String, Face>,
}

impl Faces {
    /// `side` is the icon size in pixels.
    pub fn new(side: u32) -> Self {
        Self { side, known: HashMap::new() }
    }

    /// `path` is the program file, when it is known.
    pub fn get(&mut self, id: &str, path: Option<&str>) -> Face {
        if let Some(face) = self.known.get(id) {
            return face.clone();
        }
        let found = sys::find(id, path, self.side);
        if let Some(face) = found.as_ref().filter(|_| path.is_some()) {
            self.known.insert(id.into(), face.clone());
        }
        // Not kept without a path: the program may just not be running yet.
        found.unwrap_or_else(|| Face { name: plain(id), icon: None })
    }
}

/// Best guess from the id alone.
fn plain(id: &str) -> String {
    let name = stem(id.rsplit('!').next().unwrap_or(id));
    let name = name.split('.').next().unwrap_or("");
    name.chars().take(1).flat_map(char::to_uppercase).chain(name.chars().skip(1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_app_is_named_as_the_list_names_it() {
        let (me, all) = (std::process::id(), crate::sources::calls::running());
        assert!(all.iter().any(|r| r.0 == me && app(me).as_ref() == Some(&r.1)));
        // Those inside a Mac app are listed, and named, as the app itself.
        let mut apps = all.iter().filter(|r| r.1.ends_with(".app"));
        assert!(apps.all(|r| app(r.0).is_none_or(|path| path == r.1)));
    }

    #[test]
    fn ids_match_their_program() {
        for (id, stem) in [
            ("Player.exe", "player"),
            ("Browser.UserData.Profile1", "browser"),
            ("Maker.PlayerApp_1ab2!Player", "player"),
            ("C:\\Apps\\Player.exe", "player"),
        ] {
            assert!(belongs(id, stem), "{id}");
        }
        assert!(!belongs("Player.exe", "play"));
        assert!(!belongs("Player.exe", ""));
    }

    #[test]
    fn names_fall_back_to_the_id() {
        assert_eq!(plain("player.exe"), "Player");
        assert_eq!(plain("Maker.App_1ab2!Radio"), "Radio");
        assert_eq!(stem("C:\\Apps\\My Player.EXE"), "my player");
    }

    #[test]
    fn browsers_match_by_program_or_registered_id() {
        let b = Browsers(vec![("web-308046b0af4a39cb".into(), "web".into())]);
        assert!(b.has("Web.UserData.Default") && b.has("308046B0AF4A39CB"));
        assert!(!b.has("Player.exe") && !b.has("web2.exe"));
    }
}
