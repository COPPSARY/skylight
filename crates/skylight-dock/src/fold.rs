//! Which apps are put away when the dock is made narrower.

/// What counts for an app.
#[derive(Clone, Copy, Debug, Default)]
pub struct Want {
    /// How long ago it was used, from 0 for the one in use. None if it is not open.
    pub used: Option<usize>,
    /// Never away, such as one that asks for the user.
    pub stays: bool,
}

/// The fewest places: for one app, and for all others together.
pub const LEAST: usize = 2;

/// Says of each app whether it is away, if there are `room` places. One of them is for
/// what is away. With 0 there is room for all.
///
/// Those that are not open go first, from the right, as the order is the user's own.
/// Then those that were not used for the longest time.
pub fn away(all: &[Want], room: usize) -> Vec<bool> {
    let mut gone = vec![false; all.len()];
    if room == 0 || all.len() <= room {
        return gone;
    }
    let mut order: Vec<usize> = (0..all.len()).filter(|i| !all[*i].stays).collect();
    order.sort_by_key(|i| (all[*i].used.is_some(), std::cmp::Reverse(all[*i].used.unwrap_or(*i))));
    for i in order.into_iter().take(all.len() + 1 - room.max(LEAST)) {
        gone[i] = true;
    }
    // A place for one alone is as good as its own.
    if gone.iter().filter(|g| **g).count() == 1 { vec![false; all.len()] } else { gone }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(all: &[Want], room: usize) -> String {
        away(all, room).iter().enumerate().filter(|g| *g.1).map(|g| (b'a' + g.0 as u8) as char).collect()
    }

    #[test]
    fn those_that_nobody_needs_go_first() {
        let open = |n| Want { used: Some(n), stays: false };
        let shut = Want::default();
        // a, c and d are only kept there, and e was used before b and f.
        let all = [shut, open(1), shut, shut, open(2), open(0)];
        assert_eq!((names(&all, 0), names(&all, 6), names(&all, 9)), Default::default());
        assert_eq!([5, 4, 3, 2].map(|n| names(&all, n)), ["cd", "acd", "acde", "abcde"]);
        assert_eq!(names(&all, 1), "abcde", "one always stays");
    }

    #[test]
    fn one_that_asks_for_the_user_stays() {
        let calls = Want { used: Some(5), stays: true };
        let all = [Want::default(), calls, Want { used: Some(0), stays: true }, Want::default()];
        assert_eq!(names(&all, 2), "ad");
        assert_eq!(names(&[calls; 4], 2), "", "however many they are");
    }

    #[test]
    fn it_never_takes_more_places_than_there_are() {
        for n in 0..20 {
            let all: Vec<Want> = (0..n).map(|i| Want { used: (i % 3 == 0).then_some(i), stays: false }).collect();
            for room in LEAST..20 {
                let gone = away(&all, room).iter().filter(|g| **g).count();
                assert!(gone != 1 && n - gone + (gone > 0) as usize <= room, "{n} in {room}");
            }
        }
    }
}
