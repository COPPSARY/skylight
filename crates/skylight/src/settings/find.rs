//! Finds settings by what the user types: their names, the small text below
//! them, and other words people have for the same thing.

use super::*;

/// Other words for a setting, by its name. All in lower case.
const WORDS: &[(&str, &str)] = &[
    ("Glass to black", "dark light transparent transparency opacity see-through window background"),
    ("Hide from screenshots and sharing", "privacy private record recording stream obs zoom teams"),
    ("Language", "khmer cambodian chinese turkish english translate translation"),
    ("Font", "text letters typeface"),
    ("Check for updates", "upgrade version new"),
    ("Look for new versions", "update upgrade"),
    ("Auto hide", "disappear vanish away"),
    ("Show over fullscreen apps", "game video movie"),
    ("Hide when nothing is active", "disappear empty idle"),
    ("Animations", "motion speed effects smooth"),
    ("Stretch when pulled", "rubber bounce elastic"),
    ("Memory use", "ram"),
    ("Bluetooth devices", "airpods earphones headset mouse controller gamepad speaker connect"),
    ("Lock keys", "capslock numlock scrolllock keyboard capitals"),
    ("Microphone mute", "mic muted unmute"),
    ("Keyboard language", "layout input switch"),
    ("Volume and brightness", "sound loud screen light level"),
    ("Low battery at", "power charge percent"),
    ("Charging and power mode", "battery plug energy"),
    ("GitHub pull requests", "pr merge review checks ci"),
    ("Show calls", "meeting microphone mute phone voice"),
    ("Synced lyrics", "song words karaoke"),
    ("Work", "pomodoro timer minutes focus"),
    ("Break", "pomodoro timer minutes rest"),
    ("Save pinned ones", "clipboard copy paste history keep store disk privacy"),
    ("Clear everything", "clipboard copy paste history delete remove forget privacy"),
    ("Style", "notch island shape position"),
    ("Wide bar", "size width large"),
    ("Blur", "glass frosted"),
    ("Tint", "transparent opacity dark"),
    ("Snow globe", "winter weather"),
    ("Choose a picture", "wallpaper photo image background"),
    ("Outline", "border edge line"),
    ("Corners", "round square shape radius"),
    ("Time", "clock hour"),
    ("Date", "calendar day"),
    ("To-do", "task tasks reminder reminders remind due alarm"),
    ("Calendar", "month date week day"),
    ("Emoji", "icon logo symbol"),
    ("Keyboard shortcuts", "hotkey hotkeys keys"),
    ("Show AI usage", "tokens limit claude codex"),
    ("Show what they are doing", "steps progress activity status claude codex opencode working"),
    ("With the name of the file", "privacy private hide steps path"),
    ("Support Skylight", "donate sponsor money"),
    ("Quit Skylight", "exit close stop"),
    ("Themes", "colour color look style skin"),
    ("Pet", "animal cat dog"),
    ("Browse", "store extension extensions addon install"),
    ("Installed", "extension extensions addon"),
];

/// Words shorter than this have to be typed right.
const FORGIVES: usize = 4;

/// The other words for something of this name.
fn also(name: &str) -> impl Iterator<Item = &'static str> + use<> {
    let name = name.to_lowercase();
    WORDS.iter().filter(move |w| tr(w.0).to_lowercase() == name).flat_map(|w| w.1.split(' '))
}

/// How well a text fits to what was typed, from 0 for best. None if it does not.
/// Every word has to be found somewhere: in the name, in the other words for it,
/// in the small text, or in `around`, such as the title of its group.
pub fn score(typed: &str, name: &str, note: &str, around: &str) -> Option<u32> {
    let [typed, name, note, around] = [typed, name, note, around].map(str::to_lowercase);
    let also: Vec<&str> = also(&name).collect();
    let mut all = if name.starts_with(typed.trim()) { 0 } else { 1 };
    let mut any = false;
    for word in split(&typed) {
        any = true;
        all += if split(&name).any(|w| w.starts_with(word)) {
            0
        } else if word.chars().count() == 1 && word.is_ascii() {
            // One letter is in nearly everything.
            return None;
        } else if name.contains(word) {
            2
        } else if also.iter().any(|w| w.starts_with(word)) {
            3
        } else if split(&around).any(|w| w.starts_with(word)) || !word.is_ascii() && around.contains(word) {
            5
        } else if split(&note).any(|w| w.starts_with(word)) || !word.is_ascii() && note.contains(word) {
            6
        } else if split(&name).chain(also.iter().copied()).any(|w| nearly(word, w)) {
            9
        } else {
            return None;
        };
    }
    any.then_some(all)
}

fn split(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// Whether `typed` is the start of a word but for one letter: another one, one too
/// many, a missing one, or two that changed places.
fn nearly(typed: &str, word: &str) -> bool {
    let (t, w): (Vec<char>, Vec<char>) = (typed.chars().collect(), word.chars().collect());
    if t.len() < FORGIVES || w.len() + 1 < t.len() {
        return false;
    }
    let same = t.iter().zip(&w).take_while(|(a, b)| a == b).count();
    // What is left behind the first difference.
    let rest = |a: usize, b: usize| t.get(a..).zip(w.get(b..)).is_some_and(|(t, w)| w.starts_with(t));
    let swapped = same + 1 < t.len() && t.get(same) == w.get(same + 1) && t.get(same + 1) == w.get(same) && rest(same + 2, same + 2);
    // A word that begins in another way is another word.
    same > 0 && (rest(same + 1, same + 1) || rest(same + 1, same) || rest(same, same + 1) || swapped)
}

/// What an item is called, and the small text with it.
fn says(item: &Item) -> Option<(&str, String)> {
    Some(match item {
        Item::Row(row) if row.pick.is_some() => (&row.label, row.note.clone()),
        Item::Slide { label, note, .. } => (label, note.clone()),
        Item::Key { label, .. } => (label, String::new()),
        Item::Choice { label, note, options, .. } => (label, format!("{note} {}", options.join(" "))),
        Item::List { label, note, options, .. } => (label, format!("{note} {}", options.join(" "))),
        Item::Link { label, note, .. } => (label, note.clone()),
        Item::Plugin(p) => (&p.name, p.about.text.clone()),
        // They have no name but that of their group.
        Item::Shapes { .. } => ("", String::new()),
        _ => return None,
    })
}

/// The items of a page that fit, each group with its title, and how well the best
/// one does. Themes and pets become rows of their own.
fn found(typed: &str, tab: &str, items: Vec<Item>) -> (u32, Vec<Item>) {
    let (mut best, mut all) = (u32::MAX, vec![]);
    let (mut title, mut told, mut around) = ("", true, tab.to_owned());
    for item in items {
        let fits = match &item {
            Item::Head(text) => {
                (title, told) = (text, text.is_empty());
                around = format!("{title} {tab} {}", also(title).collect::<Vec<_>>().join(" "));
                continue;
            }
            Item::Themes { custom, .. } => {
                let own = custom.iter().map(|t| (t.name.as_str(), Pick::CustomTheme(t.id.clone())));
                for (name, pick) in PRESETS.iter().enumerate().map(|(i, p)| (tr(p.name), Pick::Theme(i))).chain(own) {
                    // With the page itself found, that is enough.
                    if let Some(s) = score(typed, name, "", "") {
                        best = best.min(s);
                        all.push(Item::Row(Row::new(name, End::Word(tr("Use")), pick)));
                    }
                }
                continue;
            }
            Item::Things => {
                for thing in Thing::ALL {
                    let also = match thing {
                        Thing::Buds(_) => "airpods earphones earbuds bluetooth",
                        Thing::Headphones | Thing::Headset => "airpods max headphones bluetooth",
                        Thing::Gamepad => "gamepad joystick bluetooth",
                        _ => "bluetooth",
                    };
                    if let Some(s) = score(typed, called(thing), also, "") {
                        best = best.min(s);
                        all.push(Item::Row(Row::new(called(thing), End::Word(tr("See it")), Pick::Example(thing))));
                    }
                }
                continue;
            }
            Item::Pets { names, .. } => {
                for pet in Animal::ALL {
                    // By its nickname or by what it is.
                    let name = nickname(names, pet).unwrap_or(tr(pet.name()));
                    if let Some(s) = score(typed, name, tr(pet.name()), "") {
                        best = best.min(s);
                        all.push(Item::Row(Row::new(name, End::Word(tr("Use")), Pick::Pet(Some(pet)))));
                    }
                }
                continue;
            }
            item => says(item).and_then(|(name, note)| {
                let name = if name.is_empty() { title } else { name };
                score(typed, name, &note, &around)
            }),
        };
        let Some(s) = fits else { continue };
        best = best.min(s);
        if !std::mem::replace(&mut told, true) {
            all.push(Item::Head(title));
        }
        all.push(item);
    }
    (best, all)
}

/// The page that answers what was typed, from the items of each page. The best
/// come first.
pub fn results(typed: &str, items: impl Fn(Page) -> Vec<Item>) -> Vec<Item> {
    let mut pages = vec![];
    for s in &SECTIONS {
        for (page, tab) in s.tabs {
            // What the store lists is not there before that page opens.
            let items = if *page == Page::Store { vec![] } else { items(*page) };
            let (best, found) = found(typed, tr(tab), items);
            let named = score(typed, tr(tab), "", tr(s.name));
            if named.is_some() || !found.is_empty() {
                pages.push((best.min(named.unwrap_or(u32::MAX)), Item::Path(*page), found));
            }
        }
    }
    pages.sort_by_key(|p| p.0);
    let mut all: Vec<Item> = pages.into_iter().flat_map(|(_, path, found)| std::iter::once(path).chain(found)).collect();
    if all.is_empty() {
        all.push(Item::Hint(fill(tr("Nothing found for \u{201c}{}\u{201d}"), &[("", &typed.trim())])));
        all.push(Item::Hint(tr("Try one word, such as battery, glass or lyrics").into()));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_are_found_by_what_people_call_them() {
        let names = |typed: &str| {
            let (_, all) = found(typed, "System", vec![Item::Things]);
            all.iter().map(|i| if let Item::Row(r) = i { r.label.clone() } else { panic!() }).collect::<Vec<_>>()
        };
        assert_eq!(names("airpods").len(), 5);
        assert_eq!(names("gamepad"), ["Controller"]);
        assert_eq!(names("bluetooth").len(), Thing::ALL.len());
    }

    fn row(name: &str) -> Item {
        Item::Row(Row::new(name, End::More, Pick::Usage))
    }

    #[test]
    fn it_forgives_one_mistake_but_not_two() {
        for typed in ["battery", "batt", "batery", "battrey", "batttery", "bettery", "Low bat"] {
            assert!(score(typed, "Low battery at", "", "").is_some(), "{typed}");
        }
        for typed in ["btry", "bettary", "music", "x", "", "  ", "low music"] {
            assert!(score(typed, "Low battery at", "", "").is_none(), "{typed}");
        }
    }

    #[test]
    fn the_name_counts_more_than_the_rest() {
        let s = |name, note| score("glass", name, note, "").unwrap();
        assert!(s("Glass to black", "") < s("Blur the glass", ""));
        assert!(s("Blur the glass", "") < s("Something", "Only with glass"));
        // Other words for the same thing, in part and with a mistake.
        assert!(score("transp", "Glass to black", "", "").is_some());
        assert!(score("pomodro", "Work", "", "").is_some());
        assert!(score("dark", "Language", "", "").is_none());
    }

    #[test]
    fn other_words_belong_to_something() {
        for (name, words) in WORDS {
            assert!(crate::i18n::known(name), "nothing is called {name}");
            assert_eq!(*words, words.to_lowercase());
        }
    }

    #[test]
    fn results_say_where_they_are() {
        let page = |page| match page {
            Page::System => vec![Item::Head("Memory"), row("Memory use"), row("Low battery at")],
            Page::Bar => vec![Item::Head(""), row("Battery")],
            _ => vec![],
        };
        let all = results("batt", page);
        let [Item::Path(Page::Bar), Item::Row(a), Item::Path(Page::System), Item::Head("Memory"), Item::Row(b)] = &all[..] else {
            panic!("{} items", all.len())
        };
        assert_eq!((a.label.as_str(), b.label.as_str()), ("Battery", "Low battery at"));
        assert!(matches!(results("shortcuts", page)[0], Item::Path(Page::Keys)));
        assert!(matches!(results("qqqq", page)[..], [Item::Hint(_), Item::Hint(_)]));
    }
}
