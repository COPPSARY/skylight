//! What the pet feels like. Pure logic: it is told what happens and when, and
//! says what mood that makes, and when to look again.

use crate::pets::Animal;
use std::time::{Duration, Instant};

/// Someone pointed at it.
pub const GLAD: Duration = Duration::from_millis(2400);
/// How long it cheers or sulks.
pub const NEWS: Duration = Duration::from_secs(4);
/// News it could not show for this long is old.
const FRESH: Duration = Duration::from_secs(20);
/// How long after the last thing that happened it falls asleep.
const AWAKE: Duration = Duration::from_secs(20);
/// With nothing to do it naps for so long, then plays by itself, and naps again.
/// After every so many games its naps get longer, up to so many times.
const NAP: Duration = Duration::from_secs(3 * 60);
const GAMES: usize = 7;
const LONGER: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Asleep,
    Awake,
    Dance,
    /// A build passed.
    Cheer,
    /// It failed.
    Sulk,
    Glad,
    /// Nothing happened for long, so it finds something to do.
    Play(Act),
}

/// What a pet does when nothing happens. Each has games that no other one plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Bath,
    Duckling,
    Butterfly,
    Leaves,
    Fly,
    Star,
    /// Hunts a dot of light.
    Light,
    Wool,
    /// Runs after its own.
    Tail,
    Ball,
    Bamboo,
    Roll,
    Puddle,
    Mushroom,
    Frog,
    Berry,
    Snow,
    Slide,
    Honey,
    /// Licks up what drips from one.
    Hive,
    Juggle,
    Bubbles,
}

impl Act {
    /// The games of this animal, in turn. The first needs no room to run.
    pub fn of(animal: Animal) -> &'static [Self] {
        match animal {
            Animal::Capybara => &[Self::Bath, Self::Duckling],
            Animal::Fox => &[Self::Butterfly, Self::Leaves],
            Animal::Owl => &[Self::Fly, Self::Star],
            Animal::Cat => &[Self::Light, Self::Wool],
            Animal::Dog => &[Self::Tail, Self::Ball],
            Animal::Panda => &[Self::Bamboo, Self::Roll],
            Animal::Pig => &[Self::Puddle, Self::Mushroom],
            Animal::RedPanda => &[Self::Frog, Self::Berry],
            Animal::Penguin => &[Self::Snow, Self::Slide],
            Animal::Bear => &[Self::Honey, Self::Hive],
            Animal::Otter => &[Self::Juggle, Self::Bubbles],
        }
    }

    pub fn lasts(self) -> Duration {
        Duration::from_millis(match self {
            Self::Bath => 11_000,
            Self::Duckling => 10_800,
            Self::Butterfly => 11_100,
            Self::Leaves => 11_900,
            Self::Fly => 12_200,
            Self::Star => 9_300,
            Self::Light => 12_500,
            Self::Wool => 12_600,
            Self::Tail => 9_800,
            Self::Ball => 9_400,
            Self::Bamboo => 9_100,
            Self::Roll => 9_700,
            Self::Puddle => 10_400,
            Self::Mushroom => 14_900,
            Self::Frog => 10_200,
            Self::Berry => 7_800,
            Self::Snow => 10_300,
            Self::Slide => 10_400,
            Self::Honey => 10_000,
            Self::Hive => 13_800,
            Self::Juggle => 10_100,
            Self::Bubbles => 9_000,
        })
    }
}

/// Why the pet comes by in a card of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It has just moved in.
    New,
    /// It has just got a name.
    Named,
    /// Only to say hi.
    Passing,
    /// An AI tool is done.
    Done,
    /// A notification came.
    Notice,
}

/// How long it waits for the card about that to close.
const PATIENT: Duration = Duration::from_secs(30);
/// Notifications may come one after another, and the pet not each time.
const APART: Duration = Duration::from_secs(60);

/// What the pet wants to come by for, once the card about it has closed.
#[derive(Default)]
pub struct Errand {
    next: Option<(Why, Instant)>,
    /// When it last came for a notification.
    noticed: Option<Instant>,
}

impl Errand {
    pub fn hear(&mut self, why: Why, now: Instant) {
        if why == Why::Notice {
            let soon = self.noticed.is_some_and(|t| now.duration_since(t) < APART);
            // An AI tool that is done matters more.
            let better = self.next.is_some_and(|n| n.0 == Why::Done && now.duration_since(n.1) < PATIENT);
            if soon || better {
                return;
            }
        }
        self.next = Some((why, now));
    }

    /// The user has read the card, so there is nothing left to tell.
    pub fn forget(&mut self) {
        self.next = None;
    }

    /// The card has closed. What it comes for, unless that is old by now.
    pub fn go(&mut self, now: Instant) -> Option<Why> {
        let (why, heard) = self.next.take()?;
        if now.duration_since(heard) >= PATIENT {
            return None;
        }
        if why == Why::Notice {
            self.noticed = Some(now);
        }
        Some(why)
    }
}

/// How a build ended.
struct News {
    good: bool,
    heard: Instant,
    /// When it is over it, once it could be seen.
    until: Option<Instant>,
}

#[derive(Default)]
pub struct Mind {
    playing: bool,
    glad: Option<Instant>,
    news: Option<News>,
    awake: Option<Instant>,
    /// With nothing to do: what it plays, or none for a nap, and until when.
    idle: Option<(Option<Act>, Instant)>,
    /// How often it played, and how often since something happened.
    plays: usize,
    alone: usize,
}

impl Mind {
    /// Music plays, or no longer. Players say so again and again.
    pub fn play(&mut self, on: bool, now: Instant) {
        if self.playing != on {
            self.playing = on;
            self.stir(now);
        }
    }

    /// A build or test ended.
    pub fn built(&mut self, good: bool, now: Instant) {
        self.news = Some(News { good, heard: now, until: None });
    }

    /// The pointer came to it.
    pub fn pet(&mut self, now: Instant) {
        self.glad = Some(now + GLAD);
        self.stir(now + GLAD);
    }

    /// Something else happened.
    pub fn stir(&mut self, now: Instant) {
        self.awake = self.awake.max(Some(now + AWAKE));
    }

    /// Its mood now. News waits until it is `seen`, unless that takes too long.
    /// It plays only where it is seen, and one of these, if any.
    pub fn look(&mut self, now: Instant, seen: bool, acts: &[Act]) -> Mood {
        self.glad = self.glad.filter(|t| now < *t);
        self.news = self.news.take().filter(|n| match n.until {
            Some(until) => now < until,
            None => now.duration_since(n.heard) < FRESH,
        });
        if self.glad.is_some() {
            return Mood::Glad;
        }
        if let Some(news) = &mut self.news {
            if seen && news.until.is_none() {
                news.until = Some(now + NEWS);
                self.awake = self.awake.max(Some(now + NEWS + AWAKE));
            }
            return if news.good { Mood::Cheer } else { Mood::Sulk };
        }
        self.awake = self.awake.filter(|t| now < *t);
        if self.playing || self.awake.is_some() || !seen || acts.is_empty() {
            (self.idle, self.alone) = (None, 0);
            return match (self.playing, self.awake) {
                (true, _) => Mood::Dance,
                (_, Some(_)) => Mood::Awake,
                _ => Mood::Asleep,
            };
        }
        let idle = self.idle.get_or_insert((None, now + NAP));
        if now >= idle.1 {
            *idle = match idle.0 {
                Some(_) => (None, now + NAP * (1 + self.alone / GAMES).min(LONGER) as u32),
                None => {
                    let act = acts[self.plays % acts.len()];
                    (self.plays, self.alone) = (self.plays + 1, self.alone + 1);
                    (Some(act), now + act.lasts())
                }
            };
        }
        idle.0.map_or(Mood::Asleep, Mood::Play)
    }

    /// When to look again, after a look. Dancing goes on until something
    /// happens, so it needs no timer. A nap has one, at its end.
    pub fn next(&self, now: Instant) -> Option<Duration> {
        let news = self.news.as_ref().and_then(|n| n.until);
        let until = self.glad.or(news).or(self.awake.or(self.idle.map(|i| i.1)).filter(|_| !self.playing))?;
        Some(until.saturating_duration_since(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Mood::*;

    const S: Duration = Duration::from_secs(1);
    const MS: Duration = Duration::from_millis(1);

    /// Follows its own timer from `now` until it wants none, as the app does.
    fn live(m: &mut Mind, mut now: Instant) -> (Vec<Mood>, Instant) {
        let mut moods = vec![m.look(now, true, &[])];
        while let Some(after) = m.next(now) {
            assert!(after > Duration::ZERO && moods.len() < 20, "{moods:?}");
            now += after;
            moods.push(m.look(now, true, &[]));
        }
        (moods, now)
    }

    #[test]
    fn it_sleeps_without_a_timer_until_something_happens() {
        let (mut m, now) = (Mind::default(), Instant::now());
        assert_eq!((m.look(now, true, &[]), m.next(now)), (Asleep, None));
        m.stir(now);
        let (moods, end) = live(&mut m, now);
        assert_eq!((moods, end), (vec![Awake, Asleep], now + AWAKE));
        assert_eq!(m.look(end + S * 9999, true, &[]), Asleep);
    }

    #[test]
    fn no_two_animals_play_the_same() {
        let all: Vec<Act> = Animal::ALL.into_iter().flat_map(Act::of).copied().collect();
        assert!(Animal::ALL.into_iter().all(|a| Act::of(a).len() == 2));
        assert!((0..all.len()).all(|i| !all[..i].contains(&all[i])));
    }

    #[test]
    fn with_nothing_to_do_it_plays_between_its_naps() {
        let (mut m, mut now) = (Mind::default(), Instant::now());
        let both = Act::of(Animal::Fox);
        m.stir(now);
        let mut all = vec![];
        for _ in 0..34 {
            let mood = m.look(now, true, both);
            let wait = m.next(now).unwrap();
            all.push((mood, wait));
            now += wait;
        }
        assert_eq!((all[0], all[1]), ((Awake, AWAKE), (Asleep, NAP)));
        for (i, two) in all[1..].chunks(2).enumerate() {
            // Its games in turn, and longer naps from time to time.
            assert_eq!(two[0], (Asleep, NAP * (1 + (i / GAMES) as u32)), "{i}");
            if let Some(play) = two.get(1) {
                let act = both[i % 2];
                assert_eq!(*play, (Play(act), act.lasts()), "{i}");
            }
        }
        // They do not get longer for ever, and where there is no room to run it
        // only plays what needs none.
        m.alone = 9999;
        let small = &both[..1];
        while !matches!(m.look(now, true, small), Play(_)) {
            now += m.next(now).unwrap();
        }
        assert_eq!(m.look(now, true, small), Play(both[0]));
        now += m.next(now).unwrap();
        assert_eq!((m.look(now, true, small), m.next(now)), (Asleep, Some(NAP * LONGER as u32)));
        // Out of sight it needs no timer, and begins with a nap after that.
        assert_eq!((m.look(now, false, both), m.next(now)), (Asleep, None));
        assert_eq!((m.look(now, true, both), m.next(now)), (Asleep, Some(NAP)));
        // Whatever happens comes first, also in the middle of a game.
        m.look(now + NAP, true, both);
        for (what, mood) in [(Mind::pet as fn(&mut Mind, Instant), Glad), (|m, now| m.built(true, now), Cheer), (|m, now| m.play(true, now), Dance)] {
            let mut m = Mind { idle: Some((Some(both[1]), now + NAP)), ..Mind::default() };
            what(&mut m, now);
            assert_eq!(m.look(now, true, both), mood);
        }
    }

    #[test]
    fn it_dances_as_long_as_music_plays_and_then_falls_asleep() {
        let (mut m, now) = (Mind::default(), Instant::now());
        m.play(true, now);
        let later = now + S * 3600;
        assert_eq!((m.look(later, true, &[]), m.next(later)), (Dance, None));
        m.play(false, later);
        assert_eq!(live(&mut m, later), (vec![Awake, Asleep], later + AWAKE));
    }

    #[test]
    fn the_same_news_of_a_player_again_does_not_wake_it() {
        let (mut m, now) = (Mind::default(), Instant::now());
        m.play(false, now);
        assert_eq!(m.look(now, true, &[]), Asleep);
        m.play(true, now);
        m.play(false, now);
        m.play(false, now + AWAKE);
        assert_eq!(m.look(now + AWAKE, true, &[]), Asleep);
    }

    #[test]
    fn a_build_makes_it_cheer_or_sulk_even_during_music() {
        for (good, mood) in [(true, Cheer), (false, Sulk)] {
            let (mut m, now) = (Mind::default(), Instant::now());
            m.built(good, now);
            assert_eq!(live(&mut m, now), (vec![mood, Awake, Asleep], now + NEWS + AWAKE));
            m.play(true, now);
            m.built(good, now);
            assert_eq!(live(&mut m, now).0, [mood, Dance]);
        }
    }

    #[test]
    fn news_waits_until_it_can_be_seen_but_not_for_long() {
        let (mut m, now) = (Mind::default(), Instant::now());
        m.built(true, now);
        // The card about the build covers the bar at first.
        m.look(now, false, &[]);
        let shut = now + S * 6;
        m.look(shut - MS, false, &[]);
        assert_eq!((m.look(shut, true, &[]), m.next(shut)), (Cheer, Some(NEWS)));

        let (mut m, late) = (Mind::default(), now + FRESH);
        m.built(false, now);
        m.look(now, false, &[]);
        assert_eq!(m.look(late, true, &[]), Asleep);
    }

    #[test]
    fn it_comes_once_for_what_happened_and_not_for_old_news() {
        let (mut e, now) = (Errand::default(), Instant::now());
        assert_eq!(e.go(now), None);
        e.hear(Why::Done, now);
        assert_eq!((e.go(now + S * 5), e.go(now + S * 5)), (Some(Why::Done), None));
        e.hear(Why::Done, now);
        assert_eq!(e.go(now + PATIENT), None);
        e.hear(Why::Done, now);
        e.forget();
        assert_eq!(e.go(now), None);
        // The tool matters more than a notification, whichever was first.
        for two in [[Why::Done, Why::Notice], [Why::Notice, Why::Done]] {
            two.into_iter().for_each(|why| e.hear(why, now));
            assert_eq!(e.go(now), Some(Why::Done));
        }
    }

    #[test]
    fn many_notifications_bring_it_once_a_minute() {
        let (mut e, now) = (Errand::default(), Instant::now());
        e.hear(Why::Notice, now);
        assert_eq!(e.go(now), Some(Why::Notice));
        e.hear(Why::Notice, now + APART - MS);
        assert_eq!(e.go(now + APART - MS), None);
        // That does not hold back an AI tool.
        e.hear(Why::Done, now + S);
        assert_eq!(e.go(now + S), Some(Why::Done));
        e.hear(Why::Notice, now + APART);
        assert_eq!(e.go(now + APART), Some(Why::Notice));
    }

    #[test]
    fn the_last_build_counts() {
        let (mut m, now) = (Mind::default(), Instant::now());
        m.built(false, now);
        assert_eq!(m.look(now, true, &[]), Sulk);
        m.built(true, now + S);
        assert_eq!((m.look(now + S, true, &[]), m.next(now + S)), (Cheer, Some(NEWS)));
    }

    #[test]
    fn it_is_glad_for_a_moment_however_long_someone_points_at_it() {
        let (mut m, now) = (Mind::default(), Instant::now());
        m.pet(now);
        assert_eq!(live(&mut m, now), (vec![Glad, Awake, Asleep], now + GLAD + AWAKE));
        // News it hears meanwhile comes after, and in full.
        m.pet(now);
        m.built(true, now);
        assert_eq!(live(&mut m, now), (vec![Glad, Cheer, Awake, Asleep], now + GLAD + NEWS + AWAKE));
    }
}
