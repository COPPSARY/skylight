//! Now playing, from the system's media sessions.

use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg_attr(windows, path = "../windows/sources/media.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/media.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/media.rs")]
mod sys;
pub use sys::{decode, start};
#[cfg(target_os = "macos")]
pub use sys::wake;
#[cfg(target_os = "linux")]
pub use sys::{art, pid, raise};

#[derive(Clone)]
pub struct Art {
    /// Square, premultiplied BGRA.
    pub pixels: Vec<u8>,
    pub side: u32,
    pub accent: (f32, f32, f32),
}

#[derive(Clone)]
pub struct Track {
    pub title: String,
    pub artist: String,
    /// Player that owns the session.
    pub app: String,
    pub playing: bool,
    pub seekable: bool,
    /// Seconds; zero when the player does not say.
    pub length: f64,
    position: f64,
    at: Instant,
    /// May be sent to the lyrics service.
    pub public: bool,
    pub art: Option<Arc<Art>>,
}

impl Track {
    pub fn position(&self) -> f64 {
        let run = if self.playing { self.at.elapsed().as_secs_f64() } else { 0.0 };
        let now = self.position + run;
        if self.length > 0.0 { now.min(self.length) } else { now }
    }

    /// Assume a seek worked until the player reports back.
    pub fn moved_to(&mut self, seconds: f64) {
        self.position = seconds;
        self.at = Instant::now();
    }

    pub fn same_song(&self, other: &Track) -> bool {
        self.title == other.title && self.artist == other.artist
    }

    #[cfg(test)]
    pub fn sample(playing: bool, art: Option<Arc<Art>>) -> Self {
        Self {
            title: "Song".into(),
            artist: "Artist".into(),
            app: "Player".into(),
            playing,
            seekable: true,
            length: 180.0,
            position: 0.0,
            at: Instant::now(),
            public: true,
            art,
        }
    }
}

/// One running player, for the switcher and the sound list.
#[derive(Clone)]
pub struct Player {
    pub id: String,
    pub name: String,
    pub icon: Option<Arc<Art>>,
    pub title: String,
    pub playing: bool,
    pub shown: bool,
    pub favourite: bool,
}

/// Ordering tokens echoed by media workers so external settings reloads and
/// user star clicks can be reconciled deterministically.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FavouriteAck {
    pub set_seq: u64,
    pub user_rev: u64,
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub enum Command {
    Toggle,
    Next,
    Previous,
    Seek(f64),
    /// Play or pause a player that may not be on show.
    ToggleIn(String),
    /// Show the player after the current one.
    ShowNext,
    /// The user chose this player.
    Show(String),
    /// Make this the favourite, or clear it when it already is.
    Favour(String),
    /// Replace the favourite player without toggling (used after external settings edits).
    SetFavourite(Option<String>, u64),
    /// Something changed in the session with this number.
    Refresh(usize, What),
    /// A player appeared or went away.
    Sessions,
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
#[derive(Clone, Copy, PartialEq)]
pub enum What {
    Song,
    State,
    Time,
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
/// A gap between two songs must not hand the island to another player.
const GRACE: Duration = Duration::from_secs(2);

#[cfg_attr(target_os = "macos", allow(dead_code))]
/// What choosing a player depends on.
struct Choice<'a> {
    id: &'a str,
    playing: bool,
    browser: bool,
    since: Option<Instant>,
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
/// The user's wishes, strongest first.
#[derive(Default)]
struct Wishes {
    clicked: Option<String>,
    /// Controlled from the island; holds until another player starts.
    touched: Option<(String, Instant)>,
    favourite: Option<String>,
    fav_ack: FavouriteAck,
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
/// Which player the island shows.
fn pick(all: &[Choice], wishes: &Wishes, shown: Option<&str>) -> Option<usize> {
    let find = |id: Option<&str>| all.iter().position(|c| Some(c.id) == id);
    let latest = |browser: bool| {
        let some = all.iter().enumerate().filter(|(_, c)| c.playing && c.browser == browser);
        some.max_by_key(|(_, c)| c.since).map(|(i, _)| i)
    };
    let touched = wishes.touched.as_ref().filter(|(id, at)| {
        !all.iter().any(|c| c.id != id && c.playing && c.since.is_some_and(|s| s > *at))
    });
    find(wishes.clicked.as_deref())
        .or_else(|| find(touched.map(|t| t.0.as_str())))
        .or_else(|| find(wishes.favourite.as_deref()).filter(|i| all[*i].playing))
        .or_else(|| latest(false))
        .or_else(|| latest(true))
        .or_else(|| find(shown))
        .or_else(|| find(wishes.favourite.as_deref()))
        .or_else(|| (0..all.len()).max_by_key(|i| (all[*i].since, !all[*i].browser)))
}

/// Dominant vivid colour, lifted so it reads on black.
pub fn accent(bgra: &[u8]) -> (f32, f32, f32) {
    // Vote by hue so two strong colours do not average into mud.
    let mut bins = [[0f32; 4]; 12];
    for p in bgra.as_chunks::<4>().0 {
        let (b, g, r) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let spread = max - min;
        if spread < 0.08 {
            continue;
        }
        let hue = if max == r {
            ((g - b) / spread).rem_euclid(6.0)
        } else if max == g {
            (b - r) / spread + 2.0
        } else {
            (r - g) / spread + 4.0
        };
        let weight = spread * spread;
        let bin = &mut bins[(hue * 2.0) as usize % 12];
        for (sum, v) in bin.iter_mut().zip([r, g, b, 1.0]) {
            *sum += v * weight;
        }
    }
    let best = bins.iter().max_by(|a, b| a[3].total_cmp(&b[3])).unwrap();
    // Too little colour to call it one.
    if best[3] < bgra.len() as f32 / 4.0 * 0.004 {
        return (1.0, 1.0, 1.0);
    }
    let (r, g, b) = (best[0] / best[3], best[1] / best[3], best[2] / best[3]);
    let lift = 0.95 / r.max(g).max(b);
    let soft = |v: f32| (v * lift) * 0.85 + 0.15 * 0.95;
    (soft(r), soft(g), soft(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(colors: &[([u8; 3], usize)]) -> Vec<u8> {
        colors.iter().flat_map(|(c, n)| [c[2], c[1], c[0], 255].repeat(*n)).collect()
    }

    #[test]
    fn accent_of_grey_is_white() {
        assert_eq!(accent(&fill(&[([90, 90, 90], 100)])), (1.0, 1.0, 1.0));
    }

    #[test]
    fn accent_picks_the_larger_colour_and_brightens_it() {
        let (r, g, b) = accent(&fill(&[([90, 10, 10], 70), ([10, 10, 90], 30), ([0, 0, 0], 100)]));
        assert!(r > 0.9 && g < 0.4 && b < 0.4, "{r} {g} {b}");
    }

    #[test]
    fn position_runs_only_while_playing_and_stops_at_the_end() {
        let mut t = Track {
            title: "a".into(), artist: "b".into(), app: "c".into(), playing: false,
            seekable: true, length: 100.0, position: 40.0,
            at: Instant::now() - Duration::from_secs(10), public: true, art: None,
        };
        assert_eq!(t.position(), 40.0);
        t.playing = true;
        assert!((t.position() - 50.0).abs() < 0.5);
        t.position = 99.0;
        assert_eq!(t.position(), 100.0);
    }

    /// (id, playing, browser, started at second n; 0 for never)
    fn chosen(all: &[(&str, bool, bool, u64)], wishes: &Wishes, shown: Option<&str>, zero: Instant) -> String {
        let all: Vec<_> = all
            .iter()
            .map(|(id, playing, browser, since)| Choice {
                id, playing: *playing, browser: *browser,
                since: (*since > 0).then(|| zero + Duration::from_secs(*since)),
            })
            .collect();
        pick(&all, wishes, shown).map(|i| all[i].id.into()).unwrap_or_default()
    }

    #[test]
    fn music_wins_over_a_later_web_video_only_while_it_plays() {
        let (none, zero) = (Wishes::default(), Instant::now());
        let get = |all: &[_], shown| chosen(all, &none, shown, zero);
        assert_eq!(get(&[("web", true, true, 9), ("music", true, false, 1)], Some("web")), "music");
        assert_eq!(get(&[("web", true, true, 9), ("music", false, false, 1)], Some("music")), "web");
        // Nothing plays: stay where we are.
        assert_eq!(get(&[("web", false, true, 9), ("music", false, false, 1)], Some("web")), "web");
        assert_eq!(get(&[], Some("web")), "");
    }

    #[test]
    fn favourite_wins_while_playing_and_a_click_wins_always() {
        let zero = Instant::now();
        let mut w = Wishes { favourite: Some("radio".into()), ..Default::default() };
        let all = [("music", true, false, 9), ("radio", true, false, 1), ("web", true, true, 5)];
        assert_eq!(chosen(&all, &w, None, zero), "radio");
        w.clicked = Some("web".into());
        assert_eq!(chosen(&all, &w, None, zero), "web");
        // The clicked player closed.
        assert_eq!(chosen(&all[..2], &w, None, zero), "radio");
    }

    #[test]
    fn pausing_from_the_island_keeps_the_player_until_another_starts() {
        let zero = Instant::now();
        let at = |s| zero + Duration::from_secs(s);
        let w = Wishes { touched: Some(("music".into(), at(10))), ..Default::default() };
        assert_eq!(chosen(&[("music", false, false, 1), ("web", true, true, 5)], &w, Some("music"), zero), "music");
        assert_eq!(chosen(&[("music", false, false, 1), ("web", true, true, 12)], &w, Some("music"), zero), "web");
    }
}
