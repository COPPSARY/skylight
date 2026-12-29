//! What Wi-Fi and Bluetooth are doing right now, for the user to see. It goes on only
//! when Windows says so, or gives up when that takes too long.

use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Doing {
    TurnOn,
    TurnOff,
    /// It is on, and has not found anything to connect to yet.
    Look,
    /// Joins a network, by the name that Windows keeps it under.
    Join(String),
    Failed(String),
}

use Doing::*;

impl Doing {
    /// Whether it still goes on.
    pub fn busy(&self) -> bool {
        !matches!(self, Failed(_))
    }

    pub fn says(&self) -> &'static str {
        match self {
            TurnOn => "Turning on\u{2026}",
            TurnOff => "Turning off\u{2026}",
            Look => "Looking\u{2026}",
            Join(_) => "Connecting\u{2026}",
            Failed(_) => "Could not connect",
        }
    }

    /// For a tile, which has less room.
    pub fn brief(&self) -> &'static str {
        if self.busy() { self.says() } else { "Failed" }
    }

    /// How long it may take.
    fn most(&self) -> Duration {
        Duration::from_secs(match self { TurnOn | TurnOff => 15, Look => 12, Join(_) => 35, Failed(_) => 4 })
    }

    /// What comes next, once Windows was asked whether it is on, and to what it is
    /// connected. `since` is for how long this goes on.
    pub fn next(self, on: bool, connected: bool, since: Duration) -> Option<Self> {
        let late = since >= self.most();
        match self {
            TurnOn if on => (!connected).then_some(Look),
            TurnOff if !on => None,
            Look if !on || connected => None,
            Join(name) if late => Some(Failed(name)),
            _ if late => None,
            same => Some(same),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_millis(400);
    const LATE: Duration = Duration::from_secs(60);

    #[test]
    fn it_goes_on_when_windows_says_so() {
        assert_eq!(TurnOn.next(false, false, SOON), Some(TurnOn), "not on yet");
        assert_eq!(TurnOn.next(true, false, SOON), Some(Look));
        assert_eq!(TurnOn.next(true, true, SOON), None);
        assert_eq!(Look.next(true, false, SOON), Some(Look));
        assert_eq!((Look.next(true, true, SOON), Look.next(false, false, SOON)), (None, None));
        assert_eq!((TurnOff.next(true, true, SOON), TurnOff.next(false, false, SOON)), (Some(TurnOff), None));
    }

    /// Still connected to the one before says nothing about the new one.
    #[test]
    fn only_the_answer_ends_joining() {
        let join = Join("Home".into());
        assert_eq!(join.clone().next(true, true, SOON), Some(join.clone()));
        assert_eq!(join.next(true, false, LATE), Some(Failed("Home".into())));
    }

    #[test]
    fn nothing_goes_on_for_ever() {
        for d in [TurnOn, TurnOff, Look, Failed("Home".into())] {
            let on = d == TurnOff || d == Look || !d.busy();
            assert_eq!(d.next(on, false, LATE), None);
        }
    }
}
