//! What matters right now, above the grid: at most two cards, the most important first.

use crate::panel::quick::Known;

/// How many there is room for.
pub const MOST: usize = 2;
/// From here on a battery that is used is worth a card, in percent.
const LOW: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Now {
    /// Someone is talked to.
    Call,
    /// Headphones are what is heard.
    Ears,
    /// The battery will not last.
    Low,
    /// Something plays, or is paused.
    Song,
    /// An app does not let the computer sleep.
    Holds,
}

/// All that there is a card for. What only waits gives way to what happens.
fn all(k: &Known) -> Vec<Now> {
    if k.no_cards {
        return vec![];
    }
    let low = k.status.battery.is_some_and(|(left, plugged)| !plugged && left <= LOW);
    let plays = k.song.as_ref().map(|s| s.playing);
    let all = [
        (Now::Call, k.call.is_some()),
        (Now::Low, low),
        (Now::Song, plays == Some(true)),
        (Now::Ears, k.ears.is_some()),
        (Now::Song, plays == Some(false)),
        // Its own switch says so already.
        (Now::Holds, k.holds && k.awake.is_none()),
    ];
    all.into_iter().filter(|c| c.1).map(|c| c.0).collect()
}

/// The cards for how things are. Those in `old` are seen already and stay where they
/// are, so that nothing changes places below a finger. Only a call goes before them.
pub fn cards(k: &Known, old: &[Now]) -> Vec<Now> {
    let all = all(k);
    let mut to: Vec<Now> = old.iter().copied().filter(|c| all.contains(c)).collect();
    if all.contains(&Now::Call) && !to.contains(&Now::Call) {
        to.insert(0, Now::Call);
    }
    for c in all {
        if !to.contains(&c) {
            to.push(c);
        }
    }
    to.truncate(MOST);
    to
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::quick::{Ears, Song, Talk};

    #[test]
    fn what_matters_most_comes_first_and_never_more_than_two() {
        let song = |playing| Some(Song { playing, ..Default::default() });
        let mut k = Known::default();
        assert_eq!(cards(&k, &[]), []);
        k.holds = true;
        assert_eq!(cards(&k, &[]), [Now::Holds]);
        k.awake = Some(None);
        assert_eq!(cards(&k, &[]), []);
        k.awake = None;
        k.song = song(false);
        k.ears = Some(Ears::default());
        assert_eq!(cards(&k, &[]), [Now::Ears, Now::Song]);
        k.song = song(true);
        assert_eq!(cards(&k, &[]), [Now::Song, Now::Ears]);
        k.status.battery = Some((LOW, true));
        assert_eq!(cards(&k, &[]), [Now::Song, Now::Ears]);
        k.status.battery = Some((LOW, false));
        assert_eq!(cards(&k, &[]), [Now::Low, Now::Song]);
        k.call = Some(Talk::default());
        assert_eq!(cards(&k, &[]), [Now::Call, Now::Low]);
        k.no_cards = true;
        assert_eq!(cards(&k, &[]), []);
    }

    /// Pausing must not take the button away that goes on again.
    #[test]
    fn what_is_seen_stays_where_it_is() {
        let song = |playing| Some(Song { playing, ..Default::default() });
        let mut k = Known { song: song(true), ears: Some(Ears::default()), ..Default::default() };
        let seen = cards(&k, &[]);
        k.song = song(false);
        assert_eq!(cards(&k, &seen), seen);
        k.status.battery = Some((5, false));
        assert_eq!(cards(&k, &seen), seen);
        k.call = Some(Talk::default());
        assert_eq!(cards(&k, &seen), [Now::Call, Now::Song]);
        (k.call, k.song) = (None, None);
        assert_eq!(cards(&k, &seen), [Now::Ears, Now::Low]);
    }
}
