//! What the closed island says about an AI tool at work, and for how long: a
//! while after a prompt, then only now and then. Words and time, no drawing.

use crate::i18n::{fill, tr};
use crate::sources::ai::Step;
use std::time::{Duration, Instant};

/// After a prompt.
const BEGIN: Duration = Duration::from_secs(6);
/// The least a step stays, so that it can be read.
const READ: Duration = Duration::from_secs(4);
/// The most at one go, however many steps come.
const MOST: Duration = Duration::from_secs(12);
/// A long turn is quiet for this long before it says again what it is at.
const QUIET: Duration = Duration::from_secs(90);
/// Steps can follow each other faster than anyone reads. The last one counts.
const HOLD: Duration = Duration::from_millis(1200);

/// A session: the tool, and its own id.
type Who = (usize, String);

#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub who: Who,
    /// None while all that is known is that it began.
    pub step: Option<Step>,
}

struct Now {
    told: Told,
    next: Option<Step>,
    since: Instant,
    changed: Instant,
    until: Instant,
}

#[derive(Default)]
pub struct Teller {
    now: Option<Now>,
    ended: Option<Instant>,
    /// Sessions whose turn has not told a step yet.
    fresh: Vec<Who>,
}

impl Teller {
    /// The user sent a prompt.
    pub fn begin(&mut self, who: Who, now: Instant) {
        self.fresh.retain(|f| *f != who);
        self.fresh.push(who.clone());
        self.now = Some(Now { told: Told { who, step: None }, next: None, since: now, changed: now, until: now + BEGIN });
    }

    /// A session goes on to its next step, which may be worth telling.
    pub fn step(&mut self, who: Who, step: Step, now: Instant) {
        self.tick(now);
        match &mut self.now {
            Some(n) if n.told.who == who => {
                n.next = (n.told.step.as_ref() != Some(&step)).then_some(step);
            }
            // One at a time. Its own turn to be told may still come.
            Some(_) => return,
            None => {
                let quiet = self.ended.is_some_and(|e| now.saturating_duration_since(e) < QUIET);
                if quiet && !self.fresh.contains(&who) {
                    return;
                }
                let told = Told { who: who.clone(), step: Some(step) };
                self.now = Some(Now { told, next: None, since: now, changed: now, until: now + READ });
            }
        }
        self.fresh.retain(|f| *f != who);
        self.tick(now);
    }

    /// That session does not work any more.
    pub fn over(&mut self, who: &Who, now: Instant) {
        self.fresh.retain(|f| f != who);
        if self.now.as_ref().is_some_and(|n| n.told.who == *who) {
            self.hush(now);
        }
    }

    /// Something else takes its place, or nobody wants to know.
    pub fn hush(&mut self, now: Instant) {
        if self.now.take().is_some() {
            self.ended = Some(now);
        }
    }

    /// Brings it up to date. True when something else is told now, or nothing.
    pub fn tick(&mut self, now: Instant) -> bool {
        let Some(n) = &mut self.now else { return false };
        if now >= n.until {
            self.ended = Some(n.until);
            self.now = None;
            return true;
        }
        if now < n.changed + HOLD {
            return false;
        }
        // Too near the end to be read, so what is there stays.
        let Some(step) = n.next.take().filter(|_| now + READ <= n.since + MOST) else { return false };
        n.told.step = Some(step);
        n.changed = now;
        n.until = n.until.max(now + READ);
        true
    }

    pub fn told(&self) -> Option<&Told> {
        self.now.as_ref().map(|n| &n.told)
    }

    /// How long until `tick` has something to do.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        let n = self.now.as_ref()?;
        let at = if n.next.is_some() { n.until.min(n.changed + HOLD) } else { n.until };
        Some(at.saturating_duration_since(now))
    }
}

/// Longest names of files and folders, in characters.
const FILE: usize = 28;
const FOLDER: usize = 22;
/// The same where both are on one line.
const BOTH: (usize, usize) = (15, 12);

/// A part of the line. The name of the tool stands out.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub text: String,
    pub bold: bool,
    /// There is a space in front of it.
    pub apart: bool,
}

/// The line about a step of the tool called `tool`. `among` is for when it has
/// other sessions too, and says which one it is with the folder.
pub fn line(tool: &str, step: Option<&Step>, folder: &str, among: bool) -> Vec<Part> {
    let both = among && step.is_some();
    let (most, least) = if both { BOTH } else { (FILE, FOLDER) };
    let folder = short(folder, least);
    let (words, file) = match step {
        None if folder.is_empty() => (tr("{tool} is working"), None),
        None => (tr("{tool} is working on {folder}"), None),
        Some(Step::Edit(Some(file))) => (tr("{tool} updating {file}"), Some(file)),
        Some(Step::Edit(None)) => (tr("{tool} updating a file"), None),
        Some(Step::Read(Some(file))) => (tr("{tool} reading {file}"), Some(file)),
        Some(Step::Read(None)) => (tr("{tool} reading a file"), None),
        Some(Step::Test) => (tr("{tool} running tests"), None),
        Some(Step::Command) => (tr("{tool} running a command"), None),
        Some(Step::Search) => (tr("{tool} searching the files"), None),
        Some(Step::Web) => (tr("{tool} searching the web"), None),
        Some(Step::Page) => (tr("{tool} reading a web page"), None),
        Some(Step::Helper) => (tr("{tool} working with a helper"), None),
    };
    let file = short(file.map_or("", String::as_str), most);
    // Split first, or a folder with that name would be taken for the tool.
    let (before, after) = words.split_once("{tool}").unwrap_or(("", words));
    let mut parts: Vec<Part> = vec![];
    let mut add = |text: &str, bold: bool, apart: bool| {
        if !text.trim().is_empty() {
            parts.push(Part { text: text.trim().into(), bold, apart });
        }
    };
    let filled = |text: &str| fill(text, &[("file", &file), ("folder", &folder)]);
    add(&filled(before), false, false);
    add(tool, true, before.ends_with(' '));
    add(&filled(after), false, after.starts_with(' '));
    if both && !folder.is_empty() {
        add(&format!("\u{b7} {folder}"), false, true);
    }
    parts
}

/// Takes what is too much from the longest part, so that no part is lost.
pub fn fit(widths: &mut [f32], over: f32) {
    let longest = widths.iter_mut().max_by(|a, b| a.total_cmp(b));
    if let Some(longest) = longest.filter(|_| over > 0.0) {
        *longest = (*longest - over).max(0.0);
    }
}

/// Cuts a long name in its middle, so that its beginning and its kind stay.
fn short(name: &str, most: usize) -> String {
    let name = crate::sources::ai::one_line(name);
    let all: Vec<char> = name.chars().collect();
    if all.len() <= most {
        return name;
    }
    let kind = all.iter().rev().position(|c| *c == '.').map_or(0, |i| i + 1);
    let end = if kind <= 8 { kind + 3 } else { 6 };
    let begin = most - 1 - end;
    all[..begin].iter().chain(&['\u{2026}']).chain(&all[all.len() - end..]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(id: &str) -> Who {
        (0, id.into())
    }

    fn secs(s: f32) -> Duration {
        Duration::from_secs_f32(s)
    }

    /// The step on the island at that time.
    fn at(t: &mut Teller, now: Instant) -> Option<Option<Step>> {
        t.tick(now);
        t.told().map(|t| t.step.clone())
    }

    #[test]
    fn it_begins_with_the_prompt_and_ends_by_itself() {
        let (mut t, now) = (Teller::default(), Instant::now());
        t.begin(who("a"), now);
        assert_eq!(at(&mut t, now), Some(None));
        assert_eq!(t.wait(now), Some(BEGIN));
        assert_eq!(at(&mut t, now + BEGIN), None);
        assert_eq!(t.wait(now + BEGIN), None);
    }

    #[test]
    fn a_step_takes_the_place_of_the_beginning() {
        let (mut t, now) = (Teller::default(), Instant::now());
        t.begin(who("a"), now);
        t.step(who("a"), Step::Web, now + secs(5.0));
        assert_eq!(at(&mut t, now + secs(5.0)), Some(Some(Step::Web)));
        // It stays long enough to be read.
        assert_eq!(at(&mut t, now + secs(8.9)), Some(Some(Step::Web)));
        assert_eq!(at(&mut t, now + secs(9.0)), None);
    }

    #[test]
    fn fast_steps_are_told_one_after_the_other() {
        let (mut t, now) = (Teller::default(), Instant::now());
        t.begin(who("a"), now);
        t.step(who("a"), Step::Read(None), now + secs(2.0));
        t.step(who("a"), Step::Search, now + secs(2.1));
        t.step(who("a"), Step::Test, now + secs(2.2));
        assert_eq!(at(&mut t, now + secs(2.3)), Some(Some(Step::Read(None))));
        // It wakes for the last of them, and the one between is left out.
        let wait = t.wait(now + secs(2.3)).unwrap();
        assert!(wait <= HOLD);
        assert_eq!(at(&mut t, now + secs(2.3) + wait), Some(Some(Step::Test)));
        // Going back to what is on show leaves nothing to come.
        t.step(who("a"), Step::Web, now + secs(3.6));
        t.step(who("a"), Step::Test, now + secs(3.7));
        assert_eq!(at(&mut t, now + secs(5.0)), Some(Some(Step::Test)));
    }

    #[test]
    fn many_steps_do_not_keep_it_there() {
        let (mut t, now) = (Teller::default(), Instant::now());
        t.begin(who("a"), now);
        let mut shown = 0;
        // A step every half second, for five minutes.
        for i in 0..600 {
            let now = now + secs(i as f32 / 2.0);
            t.step(who("a"), Step::Edit(Some(format!("{i}.rs"))), now);
            shown += t.told().is_some() as u32;
        }
        // At the prompt, and then for a moment every minute and a half.
        assert!((20..=100).contains(&shown), "{shown} of 600");
        assert!(MOST < QUIET);
    }

    #[test]
    fn the_first_step_is_told_even_if_it_comes_late() {
        let (mut t, now) = (Teller::default(), Instant::now());
        t.begin(who("a"), now);
        assert_eq!(at(&mut t, now + secs(10.0)), None);
        t.step(who("a"), Step::Test, now + secs(20.0));
        assert_eq!(at(&mut t, now + secs(20.0)), Some(Some(Step::Test)));
        assert_eq!(at(&mut t, now + secs(24.0)), None);
        t.step(who("a"), Step::Web, now + secs(30.0));
        assert_eq!(at(&mut t, now + secs(30.0)), None);
    }

    #[test]
    fn sessions_do_not_talk_over_each_other() {
        let (mut t, now) = (Teller::default(), Instant::now());
        t.begin(who("a"), now);
        t.step(who("b"), Step::Web, now + secs(1.0));
        assert_eq!(t.told().unwrap().who, who("a"));
        // The last prompt is what the user is waiting for.
        t.begin(who("b"), now + secs(2.0));
        assert_eq!(t.told().unwrap().who, who("b"));
        t.over(&who("a"), now + secs(3.0));
        assert!(t.told().is_some());
        t.over(&who("b"), now + secs(3.0));
        assert!(t.told().is_none() && t.fresh.is_empty());
    }

    fn text(parts: &[Part]) -> String {
        parts.iter().map(|p| format!("{}{}", if p.apart { " " } else { "" }, p.text)).collect()
    }

    #[test]
    fn the_line_says_who_does_what() {
        let edit = Step::Edit(Some("Hero.tsx".into()));
        let parts = line("Claude", Some(&edit), "my-site", false);
        assert_eq!(text(&parts), "Claude updating Hero.tsx");
        assert_eq!(parts.iter().map(|p| p.bold).collect::<Vec<_>>(), [true, false]);
        assert_eq!(text(&line("Claude", None, "my-site", true)), "Claude is working on my-site");
        assert_eq!(text(&line("Claude", None, "", false)), "Claude is working");
        assert_eq!(text(&line("Claude", Some(&Step::Test), "my-site", true)), "Claude running tests \u{b7} my-site");
        // Names that look like something else are only names.
        assert_eq!(text(&line("Claude", None, "{tool} {file}", false)), "Claude is working on {tool} {file}");
    }

    #[test]
    fn a_long_name_leaves_room_for_the_folder() {
        let edit = Step::Edit(Some("AVeryLongComponentNameThatGoesOn.test.tsx".into()));
        let parts = line("Claude", Some(&edit), "a-rather-long-folder-name", true);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[2].text, format!("\u{b7} {}", short("a-rather-long-folder-name", BOTH.1)));
        let mut widths = [46.0, 260.0, 90.0];
        fit(&mut widths, 56.0);
        assert_eq!(widths, [46.0, 204.0, 90.0]);
        fit(&mut widths, -10.0);
        assert_eq!(widths, [46.0, 204.0, 90.0]);
    }

    #[test]
    fn long_names_are_cut_in_the_middle() {
        assert_eq!(short("Hero.tsx", FILE), "Hero.tsx");
        let cut = short("AVeryLongComponentNameThatGoesOnAndOn.test.tsx", FILE);
        assert_eq!((cut.chars().count(), cut.ends_with("est.tsx"), cut.starts_with("AVeryLong")), (FILE, true, true));
        for name in ["x".repeat(300), format!("a.{}", "\u{1780}".repeat(300)), "\u{5c0f}".repeat(29)] {
            assert_eq!(short(&name, FILE).chars().count(), FILE);
            assert_eq!(short(&name, FOLDER).chars().count(), FOLDER);
        }
    }
}
