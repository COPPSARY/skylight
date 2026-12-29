//! Decides which activity is shown and in which form. Pure logic, no Windows.

/// Things that can occupy the island, in default order of importance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Music,
    Ai,
    Notice,
    /// Charger, battery, power mode or a Bluetooth device.
    Status,
    /// An app using the microphone.
    Call,
    /// A build or test.
    Run,
    /// First connection to AI tools.
    Connect,
    /// The focus timer.
    Focus,
    /// Tasks for today.
    Todo,
    /// The month.
    Calendar,
    /// What was copied lately.
    Clips,
    /// Memory in use.
    Memory,
    /// Installed apps, to start one.
    Launcher,
    /// Files, links and texts put down for a moment.
    Shelf,
    /// Cards of plugins.
    Plugin,
    /// A newer version of this app.
    Update,
    /// The pet comes by. Only as an alert.
    Pet,
    /// A task that is due. Only as an alert.
    Reminder,
    /// Settings.
    Menu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// Put away by the user.
    Hidden,
    /// Nothing to show.
    Idle,
    /// Main pill, plus a detached bubble when a second activity is live.
    Compact { main: Kind, bubble: Option<Kind> },
    /// Wide bar with a part for music and one for AI usage. The bubble holds
    /// anything else that is live.
    Bar { music: bool, ai: bool, bubble: Option<Kind> },
    /// Closed, with a line about what an AI tool does in place of the bar.
    Step { bubble: Option<Kind> },
    Expanded(Kind),
}

#[derive(Default)]
pub struct State {
    /// Live activities, kept sorted by importance.
    live: Vec<Kind>,
    /// Not running, but has something to show when asked.
    ready: Vec<Kind>,
    /// Activity the user swiped to.
    picked: Option<Kind>,
    expanded: Option<Kind>,
    /// Briefly expanded without the user asking.
    alert: Option<Kind>,
    hidden: bool,
    /// An app window is in the way, and whether the user looks anyway.
    tucked: bool,
    peek: bool,
    /// Show the wide bar instead of the small pill.
    pub wide: bool,
    /// Leave parts out of the bar unless they are live.
    pub quiet: bool,
    /// AI only appears in alerts, not in the bar.
    pub no_ai: bool,
    /// AI is kept off the closed island, and the open one still has it.
    pub ai_off_bar: bool,
    /// Music and AI open together as one card.
    pub paired: bool,
    /// The user's own things are on the wide bar.
    pub extra: bool,
    /// There is something to tell about an AI tool at work. It is for whoever
    /// just sent a prompt, so it also shows over the window in the way.
    pub telling: bool,
}

impl State {
    pub fn new(wide: bool, quiet: bool) -> Self {
        Self { wide, quiet, ..Default::default() }
    }

    /// What may be on the bar, of the live or ready activities.
    fn seen<'a>(&self, from: &'a [Kind]) -> impl Iterator<Item = Kind> + Clone + use<'a> {
        let no_ai = self.no_ai;
        from.iter().copied().filter(move |k| !(no_ai && *k == Kind::Ai))
    }

    /// Of those, what the closed island shows.
    fn shown<'a>(&self, from: &'a [Kind]) -> impl Iterator<Item = Kind> + Clone + use<'a, '_> {
        let off = self.ai_off_bar;
        self.seen(from).filter(move |k| !(off && *k == Kind::Ai))
    }

    pub fn view(&self) -> View {
        if let Some(kind) = self.alert.or(self.expanded) {
            return View::Expanded(kind);
        }
        if self.telling && !self.hidden && !self.no_ai && !self.ai_off_bar {
            return View::Step { bubble: self.live.iter().copied().find(|k| *k != Kind::Ai) };
        }
        if self.hidden || self.away() {
            return View::Hidden;
        }
        if self.wide {
            let (music, ai) = self.sides();
            let bubble = self.live.iter().copied().find(|k| !matches!(k, Kind::Music | Kind::Ai));
            if music || ai || bubble.is_some() || self.extra {
                return View::Bar { music, ai, bubble };
            }
            return View::Idle;
        }
        match self.main() {
            None => View::Idle,
            Some(main) => View::Compact {
                main,
                bubble: self.shown(&self.live).find(|k| *k != main),
            },
        }
    }

    /// Whether the wide bar has music on it, and whether it has the AI tools.
    pub fn sides(&self) -> (bool, bool) {
        let on = |k| self.shown(&self.live).any(|l| l == k) || (!self.quiet && self.shown(&self.ready).any(|r| r == k));
        (on(Kind::Music), on(Kind::Ai))
    }

    fn main(&self) -> Option<Kind> {
        let off = self.no_ai || self.ai_off_bar;
        self.picked.filter(|k| !(off && *k == Kind::Ai)).or(self.shown(&self.live).next())
    }

    pub fn is_live(&self, kind: Kind) -> bool {
        self.live.contains(&kind)
    }

    pub fn set_live(&mut self, kind: Kind, live: bool) {
        self.live.retain(|k| *k != kind);
        if live {
            self.live.push(kind);
            self.live.sort();
            return;
        }
        if self.ready.contains(&kind) {
            // Still worth looking at, so leave it open.
            self.picked = self.picked.filter(|k| *k != kind);
            return;
        }
        for slot in [&mut self.picked, &mut self.expanded, &mut self.alert] {
            if *slot == Some(kind) {
                *slot = None;
            }
        }
    }

    pub fn set_ready(&mut self, kind: Kind, ready: bool) {
        self.ready.retain(|k| *k != kind);
        if ready {
            self.ready.push(kind);
            self.ready.sort();
        }
    }

    /// Opens the activity under the pointer.
    pub fn expand(&mut self, under: Option<Kind>) {
        match self.view() {
            View::Compact { main, .. } => self.expanded = under.or(Some(main)),
            View::Step { .. } => self.expanded = under.or(Some(Kind::Ai)),
            View::Bar { music, ai, bubble } => {
                let first = if music { Some(Kind::Music) } else if ai { Some(Kind::Ai) } else { bubble };
                // With only the user's own things on it, what is ready.
                self.expanded = under.or(first).or_else(|| self.seen(&self.ready).next());
            }
            View::Idle => self.expanded = self.seen(&self.ready).next(),
            _ => {}
        }
    }

    pub fn collapse(&mut self) {
        self.expanded = None;
        self.alert = None;
    }

    /// Back to normal after the pointer leaves. Alerts end on their own.
    pub fn close(&mut self) {
        self.expanded = None;
    }

    /// Puts the island away until `reveal`. Alerts still show, briefly.
    pub fn hide(&mut self) {
        self.collapse();
        self.hidden = true;
    }

    pub fn reveal(&mut self) {
        self.hidden = false;
    }

    /// Makes way for an app window, or comes back. True when that changed.
    pub fn tuck(&mut self, on: bool) -> bool {
        let changed = self.tucked != on;
        self.tucked = on;
        self.peek &= on;
        changed
    }

    /// Out of the way of an app window right now.
    pub fn away(&self) -> bool {
        self.tucked && !self.peek
    }

    /// Shows it over the app window, until told otherwise.
    pub fn peek(&mut self, on: bool) {
        self.peek = on && self.tucked;
    }

    pub fn peeking(&self) -> bool {
        self.peek
    }

    /// Open because the user wanted it, not for an alert.
    pub fn wanted(&self) -> bool {
        self.expanded.is_some() && self.alert.is_none()
    }

    /// True when swiping sideways leads anywhere.
    pub fn can_swipe(&self) -> bool {
        if self.view() == View::Expanded(Kind::Menu) {
            return false;
        }
        let mut copy = Self { live: self.live.clone(), ready: self.ready.clone(), ..*self };
        copy.swipe(true);
        copy.view() != self.view()
    }

    /// Moves to the next live activity, keeping the current form.
    pub fn swipe(&mut self, forward: bool) {
        if self.wide && self.expanded.is_none() {
            // The bar already shows everything.
            return;
        }
        let Some(now) = self.expanded.or(self.main()) else { return };
        // An open island can also reach activities that are only ready.
        let mut all: Vec<Kind> = self.shown(&self.live).collect();
        if self.expanded.is_some() {
            all = self.seen(&self.live).collect();
            all.extend(self.seen(&self.ready).filter(|k| !self.live.contains(k)));
            all.sort();
        }
        // Music and AI on one card are one stop.
        if self.paired && self.expanded.is_some() {
            let twin = match now {
                Kind::Music => Some(Kind::Ai),
                Kind::Ai => Some(Kind::Music),
                _ => all.contains(&Kind::Music).then_some(Kind::Ai),
            };
            all.retain(|k| Some(*k) != twin);
        }
        let Some(at) = all.iter().position(|k| *k == now) else { return };
        let n = all.len();
        let next = all[(at + if forward { 1 } else { n - 1 }) % n];
        if self.live.contains(&next) {
            self.picked = Some(next);
        }
        if self.expanded.is_some() {
            self.expanded = Some(next);
        }
    }

    /// Expands on its own. Ends with `alert_over` or `collapse`.
    pub fn alert(&mut self, kind: Kind) {
        self.alert = Some(kind);
    }

    /// Opens `kind`, wherever it is now.
    pub fn open(&mut self, kind: Kind) {
        self.hidden = false;
        self.expanded = Some(kind);
    }

    /// Whether there is something of it to open.
    pub fn has(&self, kind: Kind) -> bool {
        self.live.contains(&kind) || self.ready.contains(&kind)
    }

    /// Keeps what an alert shows open, as if the user had opened it.
    pub fn adopt(&mut self) {
        self.expanded = self.alert.take().or(self.expanded);
    }

    pub fn alert_over(&mut self) {
        self.alert = None;
    }
}

/// Tells a pointer that waits on the edge of the screen from one that is on
/// its way to a tab there.
#[derive(Default)]
pub struct Edge {
    looks: u32,
    clicked: bool,
}

impl Edge {
    /// Looked at a few times a second. True once, when the island is wanted.
    pub fn look(&mut self, on: bool, pressed: bool) -> bool {
        if !on {
            *self = Self::default();
            return false;
        }
        self.clicked |= pressed;
        self.looks += 1;
        self.looks == 3 && !self.clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;

    #[test]
    fn a_step_takes_the_place_of_the_bar_and_gives_way_to_all_else() {
        for wide in [false, true] {
            let mut s = with(&[Music, Ai]);
            s.wide = wide;
            let before = s.view();
            s.telling = true;
            assert_eq!(s.view(), View::Step { bubble: Some(Music) });
            // Over a window in the way, but not where the user put it away.
            s.tuck(true);
            assert_eq!(s.view(), View::Step { bubble: Some(Music) });
            s.tuck(false);
            s.alert(Notice);
            assert_eq!(s.view(), View::Expanded(Notice));
            s.alert_over();
            s.expand(None);
            assert_eq!(s.view(), View::Expanded(Ai));
            s.close();
            s.hide();
            assert_eq!(s.view(), View::Hidden);
            s.reveal();
            for off in [|s: &mut State| s.no_ai = true, |s: &mut State| s.ai_off_bar = true] {
                off(&mut s);
                assert!(!matches!(s.view(), View::Step { .. }));
                (s.no_ai, s.ai_off_bar) = (false, false);
            }
            s.telling = false;
            assert_eq!(s.view(), before);
        }
    }

    fn with(kinds: &[Kind]) -> State {
        let mut s = State::default();
        kinds.iter().for_each(|k| s.set_live(*k, true));
        s
    }

    #[test]
    fn idle_until_something_is_live() {
        let mut s = State::default();
        assert_eq!(s.view(), View::Idle);
        s.expand(None);
        s.swipe(true);
        assert_eq!(s.view(), View::Idle);
    }

    #[test]
    fn connecting_stays_in_reach_after_the_alert() {
        let mut s = State::default();
        s.set_ready(Focus, true);
        s.set_ready(Connect, true);
        s.alert(Connect);
        s.alert(Ai);
        assert_eq!(s.view(), View::Expanded(Ai));
        s.alert_over();
        assert_eq!(s.view(), View::Idle);
        s.expand(None);
        assert_eq!(s.view(), View::Expanded(Connect));
        s.swipe(true);
        assert_eq!(s.view(), View::Expanded(Focus));
        s.swipe(false);
        assert_eq!(s.view(), View::Expanded(Connect));
        s.set_ready(Connect, false);
        s.set_live(Connect, false);
        assert_eq!(s.view(), View::Idle);
        s.expand(None);
        assert_eq!(s.view(), View::Expanded(Focus));
    }

    #[test]
    fn the_to_do_card_is_only_reached_when_open() {
        let mut s = with(&[Music]);
        s.set_ready(Todo, true);
        assert_eq!(s.view(), View::Compact { main: Music, bubble: None });
        s.expand(None);
        s.swipe(true);
        assert_eq!(s.view(), View::Expanded(Todo));
        s.close();
        assert_eq!(s.view(), View::Compact { main: Music, bubble: None });
        // Switched off, it closes.
        s.open(Todo);
        s.set_ready(Todo, false);
        s.set_live(Todo, false);
        assert_eq!(s.view(), View::Compact { main: Music, bubble: None });
    }

    #[test]
    fn a_plugin_is_on_the_closed_island_only_if_it_asks() {
        let mut s = with(&[Music]);
        s.set_ready(Plugin, true);
        assert_eq!(s.view(), View::Compact { main: Music, bubble: None });
        s.expand(None);
        s.swipe(true);
        assert_eq!(s.view(), View::Expanded(Plugin));
        s.close();
        s.set_live(Plugin, true);
        assert_eq!(s.view(), View::Compact { main: Music, bubble: Some(Plugin) });
        // Switched off while it is open, it closes.
        s.open(Plugin);
        s.set_ready(Plugin, false);
        s.set_live(Plugin, false);
        assert_eq!(s.view(), View::Compact { main: Music, bubble: None });
    }

    #[test]
    fn the_pet_comes_by_and_leaves_everything_as_it_was() {
        for hidden in [false, true] {
            let mut s = with(&[Music]);
            if hidden {
                s.hide();
            }
            let before = s.view();
            s.alert(Pet);
            assert!(s.view() == View::Expanded(Pet) && !s.wanted() && !s.is_live(Pet));
            s.alert_over();
            assert_eq!(s.view(), before);
        }
    }

    #[test]
    fn the_users_own_things_keep_the_bar_up() {
        let mut s = State::new(true, false);
        s.extra = true;
        s.set_ready(Todo, true);
        assert_eq!(s.view(), View::Bar { music: false, ai: false, bubble: None });
        s.expand(None);
        assert_eq!(s.view(), View::Expanded(Todo));
    }

    #[test]
    fn music_is_main_whatever_started_first() {
        let s = with(&[Ai, Music]);
        assert_eq!(s.view(), View::Compact { main: Music, bubble: Some(Ai) });
    }

    #[test]
    fn repeated_updates_do_not_duplicate() {
        let s = with(&[Music, Music]);
        assert_eq!(s.view(), View::Compact { main: Music, bubble: None });
    }

    #[test]
    fn bubble_and_main_expand_separately() {
        let mut s = with(&[Music, Ai]);
        s.expand(Some(Ai));
        assert_eq!(s.view(), View::Expanded(Ai));
        s.collapse();
        s.expand(None);
        assert_eq!(s.view(), View::Expanded(Music));
    }

    #[test]
    fn swipe_wraps_and_survives_collapse() {
        let mut s = with(&[Music, Ai]);
        s.expand(None);
        s.swipe(true);
        assert_eq!(s.view(), View::Expanded(Ai));
        s.collapse();
        assert_eq!(s.view(), View::Compact { main: Ai, bubble: Some(Music) });
        s.swipe(false);
        assert_eq!(s.view(), View::Compact { main: Music, bubble: Some(Ai) });
    }

    #[test]
    fn taking_the_focus_timer_off_takes_its_card_away() {
        let mut s = with(&[Music]);
        s.set_ready(Focus, true);
        s.expand(Some(Music));
        assert!(s.can_swipe());
        s.swipe(true);
        assert_eq!(s.view(), View::Expanded(Focus));
        // As the switch does it: no longer ready, then no longer live.
        s.set_ready(Focus, false);
        s.set_live(Focus, false);
        assert_ne!(s.view(), View::Expanded(Focus));
        s.expand(Some(Music));
        assert!(!s.can_swipe());
    }

    #[test]
    fn the_quick_settings_lead_nowhere_to_the_side() {
        let mut s = with(&[Music, Ai]);
        s.open(Menu);
        assert_eq!(s.view(), View::Expanded(Menu));
        assert!(!s.can_swipe());
        s.open(Music);
        assert!(s.can_swipe());
    }

    #[test]
    fn a_card_of_music_and_ai_is_one_stop() {
        let mut s = with(&[Music, Ai]);
        (s.wide, s.paired) = (true, true);
        s.expand(Some(Music));
        // There is nowhere else to go.
        assert!(!s.can_swipe());
        s.set_live(Call, true);
        for side in [Music, Ai] {
            s.open(side);
            s.swipe(true);
            assert_eq!(s.view(), View::Expanded(Call));
            s.swipe(true);
            assert!(matches!(s.view(), View::Expanded(Music | Ai)));
        }
    }

    #[test]
    fn alert_returns_to_what_was_open() {
        let mut s = with(&[Music]);
        s.expand(None);
        s.alert(Notice);
        assert_eq!(s.view(), View::Expanded(Notice));
        s.alert_over();
        assert_eq!(s.view(), View::Expanded(Music));
    }

    #[test]
    fn adopted_alert_stays_until_closed() {
        let mut s = with(&[Music]);
        s.alert(Ai);
        s.adopt();
        s.alert_over();
        assert_eq!(s.view(), View::Expanded(Ai));
        s.close();
        assert_eq!(s.view(), View::Compact { main: Music, bubble: None });
    }

    #[test]
    fn ready_activity_opens_on_request_only() {
        let mut s = State::default();
        s.set_ready(Ai, true);
        assert_eq!(s.view(), View::Idle);
        s.expand(None);
        assert_eq!(s.view(), View::Expanded(Ai));
        s.close();
        s.set_live(Music, true);
        assert_eq!(s.view(), View::Compact { main: Music, bubble: None });
        s.expand(None);
        s.swipe(true);
        assert_eq!(s.view(), View::Expanded(Ai));
        s.close();
        assert_eq!(s.view(), View::Compact { main: Music, bubble: None });
    }

    #[test]
    fn bar_shows_what_is_ready_and_opens_the_part_under_the_pointer() {
        let mut s = State { wide: true, ..Default::default() };
        assert_eq!(s.view(), View::Idle);
        s.set_ready(Ai, true);
        assert_eq!(s.view(), View::Bar { music: false, ai: true, bubble: None });
        s.set_live(Music, true);
        assert_eq!(s.view(), View::Bar { music: true, ai: true, bubble: None });
        s.expand(Some(Ai));
        assert_eq!(s.view(), View::Expanded(Ai));
        s.swipe(true);
        assert_eq!(s.view(), View::Expanded(Music));
        s.close();
        s.swipe(true);
        assert_eq!(s.view(), View::Bar { music: true, ai: true, bubble: None });
        s.expand(None);
        assert_eq!(s.view(), View::Expanded(Music));
    }

    #[test]
    fn builds_and_timers_live_in_the_bubble() {
        let mut s = State { wide: true, ..Default::default() };
        s.set_ready(Focus, true);
        s.set_live(Music, true);
        s.set_live(Focus, true);
        assert_eq!(s.view(), View::Bar { music: true, ai: false, bubble: Some(Focus) });
        s.set_live(Run, true);
        assert_eq!(s.view(), View::Bar { music: true, ai: false, bubble: Some(Run) });
        s.expand(Some(Run));
        s.swipe(true);
        assert_eq!(s.view(), View::Expanded(Focus));
    }

    #[test]
    fn quiet_bar_keeps_only_live_parts() {
        let mut s = State { wide: true, quiet: true, ..Default::default() };
        s.set_ready(Music, true);
        s.set_ready(Ai, true);
        assert_eq!(s.view(), View::Idle);
        s.set_live(Ai, true);
        assert_eq!(s.view(), View::Bar { music: false, ai: true, bubble: None });
    }

    #[test]
    fn ai_off_the_bar_is_still_on_the_open_island() {
        for wide in [true, false] {
            let mut s = State { wide, ai_off_bar: true, ..Default::default() };
            s.set_ready(Ai, true);
            s.set_live(Ai, true);
            assert_eq!(s.view(), View::Idle);
            s.expand(None);
            assert_eq!(s.view(), View::Expanded(Ai));
        }
        let mut s = State { wide: true, ai_off_bar: true, ..Default::default() };
        s.set_live(Music, true);
        s.set_live(Ai, true);
        assert_eq!(s.view(), View::Bar { music: true, ai: false, bubble: None });
        s.expand(None);
        s.swipe(true);
        assert_eq!(s.view(), View::Expanded(Ai));
    }

    #[test]
    fn ai_can_stay_out_of_the_bar_but_still_alert() {
        for wide in [true, false] {
            let mut s = State { wide, no_ai: true, ..Default::default() };
            s.set_ready(Ai, true);
            s.set_live(Ai, true);
            assert_eq!(s.view(), View::Idle);
            s.expand(None);
            assert_eq!(s.view(), View::Idle);
            s.alert(Ai);
            assert_eq!(s.view(), View::Expanded(Ai));
            s.alert_over();
            s.set_live(Music, true);
            s.expand(Some(Music));
            s.swipe(true);
            assert_eq!(s.view(), View::Expanded(Music));
        }
    }

    #[test]
    fn hidden_survives_new_activity_but_not_reveal() {
        let mut s = with(&[Music]);
        s.expand(None);
        s.hide();
        s.set_live(Ai, true);
        s.expand(None);
        assert_eq!(s.view(), View::Hidden);
        s.alert(Notice);
        assert_eq!(s.view(), View::Expanded(Notice));
        s.alert_over();
        assert_eq!(s.view(), View::Hidden);
        s.reveal();
        assert_eq!(s.view(), View::Compact { main: Music, bubble: Some(Ai) });
    }

    #[test]
    fn makes_way_for_apps_but_can_be_called_back() {
        let mut s = with(&[Music]);
        let bar = s.view();
        assert!(s.tuck(true) && !s.tuck(true));
        assert_eq!(s.view(), View::Hidden);
        // Alerts still show, and it leaves again after them.
        s.alert(Status);
        assert!(s.view() == View::Expanded(Status) && !s.wanted());
        s.alert_over();
        assert_eq!(s.view(), View::Hidden);
        s.peek(true);
        assert_eq!(s.view(), bar);
        s.expand(None);
        assert!(s.view() == View::Expanded(Music) && s.wanted());
        s.close();
        s.peek(false);
        assert_eq!(s.view(), View::Hidden);
        // A shortcut works without touching the edge.
        s.open(Music);
        assert_eq!(s.view(), View::Expanded(Music));
        s.close();
        s.peek(true);
        s.tuck(false);
        assert!(s.view() == bar && !s.peeking());
        s.peek(true);
        assert!(!s.peeking());
    }

    #[test]
    fn only_waiting_on_the_edge_calls_it() {
        let mut e = Edge::default();
        let mut go = |all: &[(bool, bool)]| all.iter().filter(|(on, pressed)| e.look(*on, *pressed)).count();
        assert_eq!(go(&[(true, false); 2]), 0);
        assert_eq!(go(&[(false, false), (true, false), (true, false)]), 0);
        // Once, however long it stays.
        assert_eq!(go(&[(true, false); 9]), 1);
        // Clicked a tab, and stays there.
        assert_eq!(go(&[(false, false), (true, false), (true, true), (true, false), (true, false)]), 0);
    }

    #[test]
    fn swiping_needs_somewhere_to_go() {
        let mut s = with(&[Music]);
        assert!(!s.can_swipe());
        s.set_live(Memory, true);
        assert!(s.can_swipe());
        s.expand(None);
        assert!(s.can_swipe());
        s.wide = true;
        s.close();
        // The bar already shows everything.
        assert!(!s.can_swipe());
    }

    #[test]
    fn ending_an_activity_clears_every_trace() {
        let mut s = with(&[Music, Ai]);
        s.swipe(true);
        s.expand(None);
        s.set_live(Ai, false);
        assert_eq!(s.view(), View::Compact { main: Music, bubble: None });
        s.set_live(Music, false);
        assert_eq!(s.view(), View::Idle);
    }
}
