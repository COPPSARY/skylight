//! Which screen the island is on.

use std::sync::Mutex;

/// Settings values that are not the name of a screen.
pub const MAIN: &str = "main";
pub const POINTER: &str = "pointer";

#[derive(Clone, Debug)]
pub struct Screen {
    /// What the system calls it, which is what the settings keep.
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub main: bool,
}

/// The screen the windows are to be put on. Empty stands for the main one.
static ON: Mutex<String> = Mutex::new(String::new());

pub fn on() -> String {
    ON.lock().unwrap().clone()
}

/// The screen to be on, of those connected now.
// A Mac finds it by its own number.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn current(all: &[Screen]) -> Option<&Screen> {
    let on = on();
    all.iter().find(|s| s.id == on).or_else(|| all.iter().find(|s| s.main)).or_else(|| all.first())
}

/// Picks by the setting. `pointer` is in the same coordinates as the screens,
/// and `free` says whether the island may move along with it now.
fn pick<'a>(all: &'a [Screen], choice: &str, was: &str, pointer: Option<(i32, i32)>, free: bool) -> Option<&'a Screen> {
    let main = all.iter().find(|s| s.main).or_else(|| all.first())?;
    let named = |id: &str| all.iter().find(|s| s.id == id);
    if choice != POINTER {
        return Some(named(choice).unwrap_or(main));
    }
    let now = named(was).unwrap_or(main);
    let under = pointer.and_then(|(x, y)| {
        all.iter().find(|s| (s.x..s.x + s.width).contains(&x) && (s.y..s.y + s.height).contains(&y))
    });
    // Another scale means drawing everything afresh, too much for a pointer
    // that only passes by.
    Some(under.filter(|s| free && (s.scale - now.scale).abs() < 0.01).unwrap_or(now))
}

/// Follows the setting. True if the island has to move.
pub fn choose(all: &[Screen], choice: &str, pointer: Option<(i32, i32)>, free: bool) -> bool {
    let mut on = ON.lock().unwrap();
    let Some(to) = pick(all, choice, &on, pointer, free) else { return false };
    let moved = *on != to.id;
    // The first time, being on the main screen already is no move.
    let stayed = on.is_empty() && to.main;
    on.clone_from(&to.id);
    moved && !stayed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two() -> Vec<Screen> {
        let s = |id: &str, x, scale, main| Screen { id: id.into(), x, y: 0, width: 1920, height: 1080, scale, main };
        vec![s("a", 0, 1.0, true), s("b", -1920, 1.0, false), s("c", 1920, 2.0, false)]
    }

    #[test]
    fn an_unplugged_screen_falls_back_to_the_main_one() {
        let all = two();
        assert_eq!(pick(&all, "b", "a", None, true).unwrap().id, "b");
        assert_eq!(pick(&all[..1], "b", "b", None, true).unwrap().id, "a");
        assert_eq!(pick(&all, MAIN, "b", None, true).unwrap().id, "a");
    }

    #[test]
    fn following_the_pointer_waits_and_keeps_to_one_scale() {
        let all = two();
        let to = |at, free| pick(&all, POINTER, "a", Some(at), free).unwrap().id.clone();
        assert_eq!(to((-5, 10), true), "b");
        assert_eq!(to((-5, 10), false), "a");
        assert_eq!(to((2000, 10), true), "a");
    }
}
