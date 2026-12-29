//! Folders and groups in the dock. Both are kept like an app, with an id of their own.

use crate::config::Pin;
use crate::desk::alike;

const GROUP: &str = "group:";
const FOLDER: &str = "folder:";

pub fn is_group(id: &str) -> bool {
    id.starts_with(GROUP)
}

/// Where the folder is, if it is one.
pub fn folder(id: &str) -> Option<&str> {
    id.strip_prefix(FOLDER)
}

/// What the shell knows it by.
pub fn path(id: &str) -> &str {
    folder(id).unwrap_or(id)
}

pub fn pin_folder(path: &str) -> Pin {
    let name = path.trim_end_matches('\\').rsplit('\\').next().unwrap_or(path);
    Pin { id: format!("{FOLDER}{path}"), name: name.into(), ..Default::default() }
}

/// Puts `one` to what has the id `onto`, which is a group already or becomes one with
/// the id `new`. It can come from another place in the dock, or be new there.
pub fn join(pins: &mut Vec<Pin>, one: Pin, onto: &str, new: u64) {
    if alike(&one.id, onto) || is_group(&one.id) || folder(&one.id).is_some() || folder(onto).is_some() {
        return;
    }
    if !pins.iter().any(|p| alike(&p.id, onto)) {
        return;
    }
    pins.retain(|p| !alike(&p.id, &one.id));
    let Some(to) = pins.iter_mut().find(|p| alike(&p.id, onto)) else { return };
    if !is_group(&to.id) {
        let first = std::mem::replace(to, Pin { id: format!("{GROUP}{new}"), ..Default::default() });
        to.holds.push(first);
    }
    if !to.holds.iter().any(|p| alike(&p.id, &one.id)) {
        to.holds.push(one);
    }
}

/// Takes an app out of its group, and puts it beside that.
pub fn take(pins: &mut Vec<Pin>, id: &str) {
    let Some((i, at)) = pins.iter().enumerate().find_map(|(i, p)| Some((i, p.holds.iter().position(|h| alike(&h.id, id))?))) else { return };
    let one = pins[i].holds.remove(at);
    pins.insert(i + 1, one);
    tidy(pins);
}

/// Puts all that is in a group in its place.
pub fn split(pins: &mut Vec<Pin>, id: &str) {
    let Some(i) = pins.iter().position(|p| is_group(&p.id) && alike(&p.id, id)) else { return };
    let all = std::mem::take(&mut pins[i].holds);
    pins.splice(i..=i, all);
}

/// One alone is no group.
pub fn tidy(pins: &mut Vec<Pin>) {
    let all = std::mem::take(pins);
    pins.extend(all.into_iter().filter_map(|mut p| match p.holds.len() {
        _ if !is_group(&p.id) => Some(p),
        0 | 1 => p.holds.pop(),
        _ => Some(p),
    }));
}

/// "Mail, Notes and 3 more".
pub fn names(all: &[&str]) -> String {
    match all {
        [some @ .., _, _] if some.len() > 2 => format!("{} and {} more", some[..2].join(", "), all.len() - 2),
        [some @ .., last] if !some.is_empty() => format!("{} and {last}", some.join(", ")),
        _ => all.concat(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(id: &str) -> Pin {
        Pin { id: id.into(), ..Default::default() }
    }

    fn ids(pins: &[Pin]) -> String {
        let one = |p: &Pin| if is_group(&p.id) { format!("({})", ids(&p.holds)) } else { path(&p.id).into() };
        pins.iter().map(one).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn apps_come_together_and_apart() {
        let mut p: Vec<Pin> = ["a", "b", "c", "d"].map(pin).into();
        join(&mut p, pin("d"), "B", 1);
        assert_eq!(ids(&p), "a (b d) c");
        join(&mut p, pin("new"), "group:1", 2);
        join(&mut p, pin("d"), "group:1", 3);
        assert_eq!(ids(&p), "a (b d new) c", "each is there once");
        take(&mut p, "D");
        assert_eq!(ids(&p), "a (b new) d c");
        let mut q = p.clone();
        split(&mut q, "group:1");
        assert_eq!(ids(&q), "a b new d c");
        take(&mut p, "b");
        assert_eq!(ids(&p), "a new b d c", "one alone is no group");
    }

    #[test]
    fn nothing_gets_lost_by_mistake() {
        let mut p: Vec<Pin> = vec![pin("a"), pin("b"), pin_folder("C:\\x\\Work\\")];
        for (one, onto) in [(pin("a"), "a"), (pin("a"), "gone"), (pin("a"), "folder:C:\\x\\Work\\"), (p[2].clone(), "a")] {
            join(&mut p, one, onto, 1);
            assert_eq!(ids(&p), "a b C:\\x\\Work\\");
        }
        take(&mut p, "a");
        split(&mut p, "a");
        assert_eq!(ids(&p), "a b C:\\x\\Work\\");
        assert_eq!(p[2].name, "Work");
        assert_eq!(pin_folder("D:\\").name, "D:");
    }

    #[test]
    fn names_stay_short() {
        assert_eq!([&["a"][..], &["a", "b"], &["a", "b", "c", "d", "e"], &[]].map(names), ["a", "a and b", "a, b and 3 more", ""]);
    }
}
