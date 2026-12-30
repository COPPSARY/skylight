//! The apps that are installed, for the launcher. They are only looked for while
//! it is open.

use super::shelf::Thumb;
use super::{post, Event};
use std::thread;

#[cfg_attr(windows, path = "../windows/sources/launcher.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/launcher.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/launcher.rs")]
mod sys;

/// An app that can be started.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub name: String,
    /// What starts it: an id of the Start menu, an app of a Mac, or the name of
    /// a desktop entry.
    pub id: String,
    /// What its icon is found by.
    pub icon: String,
}

pub enum News {
    /// All there are, by name.
    All(Vec<App>),
    /// The icon of the app with this id, if it has one.
    Icon(String, Option<Thumb>),
}

/// Looks for all of them.
pub fn look() {
    thread::spawn(|| post(Event::Launcher(News::All(sorted(sys::all())))));
}

/// Loads the icons of these, one after another, `side` pixels wide.
pub fn icons(all: Vec<App>, side: u32) {
    if all.is_empty() {
        return;
    }
    thread::spawn(move || {
        sys::ready();
        for app in all {
            let icon = sys::icon(&app.icon, side);
            post(Event::Launcher(News::Icon(app.id, icon)));
        }
    });
}

fn sorted(mut all: Vec<App>) -> Vec<App> {
    all.retain(|a| !a.name.trim().is_empty() && !a.id.is_empty());
    all.sort_by_cached_key(|a| (a.name.to_lowercase(), a.id.clone()));
    all.dedup_by(|a, b| a.id == b.id);
    all
}

/// Places of those that fit to what was typed, the best first. Those that fit
/// as well as each other keep their order.
pub fn find(all: &[App], typed: &str) -> Vec<usize> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return (0..all.len()).collect();
    }
    let mut found: Vec<(u8, usize)> = all.iter().enumerate().filter_map(|(i, app)| Some((fits(&app.name.to_lowercase(), &typed)?, i))).collect();
    found.sort();
    found.into_iter().map(|f| f.1).collect()
}

/// How well a name fits, where less is better: from its start, from the start of
/// a word, by the first letters of its words, or anywhere.
fn fits(name: &str, typed: &str) -> Option<u8> {
    let words = || name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    if name.starts_with(typed) {
        return Some(0);
    }
    if name.match_indices(typed).any(|(at, _)| name[..at].chars().next_back().is_some_and(|c| !c.is_alphanumeric())) {
        return Some(1);
    }
    let firsts: String = words().filter_map(|w| w.chars().next()).collect();
    if typed.chars().count() > 1 && firsts.starts_with(typed) {
        return Some(2);
    }
    name.contains(typed).then_some(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> App {
        App { name: name.into(), id: format!("id of {name}"), icon: String::new() }
    }

    #[test]
    fn what_fits_best_comes_first() {
        let all: Vec<App> = ["Barcode", "Code", "Visual Studio Code", "Xcode"].map(app).into();
        let names = |typed: &str| find(&all, typed).into_iter().map(|i| all[i].name.as_str()).collect::<Vec<_>>();
        assert_eq!(names("code"), ["Code", "Visual Studio Code", "Barcode", "Xcode"]);
        assert_eq!(names(" VSC "), ["Visual Studio Code"]);
        assert_eq!(names("").len(), 4);
        assert!(names("mail").is_empty());
        // One letter is not taken for the first of several words.
        assert_eq!(names("s"), ["Visual Studio Code"]);
    }

    #[test]
    fn they_are_in_order_and_there_once() {
        let mut nameless = app("");
        nameless.id = "x".into();
        let all = sorted(vec![app("b"), app("C"), app("a"), app("b"), nameless]);
        assert_eq!(all.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["a", "b", "C"]);
    }

    /// Whatever is installed here, it can be listed.
    #[test]
    fn this_computer_is_read() {
        sys::ready();
        let all = sorted(sys::all());
        assert!(all.iter().all(|a| !a.name.is_empty() && !a.id.is_empty()));
        #[cfg(any(windows, target_os = "macos"))]
        {
            assert!(!all.is_empty());
            // It is in none of the folders where apps are installed.
            #[cfg(target_os = "macos")]
            assert!(all.iter().any(|a| a.id.ends_with("/Finder.app")));
            let (tell, told) = std::sync::mpsc::channel();
            thread::spawn(move || {
                sys::ready();
                let seen = all.iter().take(12).filter_map(|a| sys::icon(&a.icon, 48)).collect::<Vec<_>>();
                let _ = tell.send(seen);
            });
            match told.recv_timeout(std::time::Duration::from_secs(30)) {
                Ok(seen) => {
                    assert!(!seen.is_empty() && seen.iter().all(|(pixels, side)| pixels.len() == (side * side * 4) as usize));
                }
                // macOS asks a service of its own for icons. On the Intel Macs of
                // GitHub that one never answers. The apps are listed without it.
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if cfg!(target_os = "macos") => {
                    eprintln!("macOS did not answer when asked for an icon");
                }
                Err(e) => panic!("no icons: {e}"),
            }
        }
    }
}
