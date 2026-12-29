//! Tells when a Bluetooth device connects or leaves. The system keeps the
//! list, so this only waits for its messages.

use super::apple;
use crate::i18n::tr;
use skylight_model::{Buds, Thing, Tone};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg_attr(windows, path = "../windows/sources/bluetooth.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/bluetooth.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/bluetooth.rs")]
mod os;
#[cfg(windows)]
pub use os::again;
pub use os::start;

/// Headsets tell their battery level a moment after connecting.
const SETTLE: Duration = Duration::from_millis(1500);
/// A device with two kinds of Bluetooth connects twice at about this distance.
const TWICE: Duration = Duration::from_secs(10);
/// Mice and keyboards sleep and wake all day.
const SLEEPY: Duration = Duration::from_secs(1800);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Headphones,
    /// With a microphone on an arm.
    Headset,
    Earbuds,
    Speaker,
    Keyboard,
    Mouse,
    Gamepad,
    Phone,
    Watch,
    Other,
}

impl Kind {
    /// `major` and `minor` as in the class of a device.
    fn classic(major: i32, minor: i32) -> Self {
        match (major, minor) {
            (2, _) => Self::Phone,
            (4, 1 | 2 | 6) => Self::Headphones,
            (4, 5 | 7 | 8 | 10) => Self::Speaker,
            (5, m) if m & 0x10 != 0 => Self::Keyboard,
            (5, m) if m & 0x20 != 0 => Self::Mouse,
            (5, 1 | 2) => Self::Gamepad,
            (7, 1) => Self::Watch,
            _ => Self::Other,
        }
    }

    #[cfg_attr(target_os = "macos", allow(dead_code))]
    /// Category and sub-category of a low energy device.
    fn modern(category: u16, sub: u16) -> Self {
        match (category, sub) {
            (1, _) => Self::Phone,
            (3, _) => Self::Watch,
            (15, 1) => Self::Keyboard,
            (15, 2) => Self::Mouse,
            (15, 3 | 4) => Self::Gamepad,
            (33, _) => Self::Speaker,
            (37, 1 | 5 | 6) => Self::Earbuds,
            (37, 2) => Self::Headset,
            (37, _) => Self::Headphones,
            _ => Self::Other,
        }
    }

    /// Few devices say that they are earbuds, but their names do.
    fn named(self, name: &str) -> Self {
        let name = name.to_lowercase();
        let is = |words: &[&str]| words.iter().any(|w| name.contains(w));
        match self {
            Self::Headphones | Self::Other if is(SMALL) && !name.contains("max") => Self::Earbuds,
            Self::Headphones if is(&["headset", "gaming", "blackshark", "arctis", "cloud ii", "evolve"]) => Self::Headset,
            _ => self,
        }
    }

    fn worn(self) -> bool {
        matches!(self, Self::Earbuds | Self::Headphones | Self::Headset)
    }

    fn sleepy(self) -> bool {
        matches!(self, Self::Mouse | Self::Keyboard)
    }
}

/// Words in the names of earbuds.
const SMALL: &[&str] = &[
    "buds", "airpods", "earpods", "earbud", "tws", "true wireless", "pods", "liberty", "hammerhead", "wf-", "ear (", "nothing ear",
    "powerbeats", "beats fit", "soundpeats", "enco", "tozo", "space a40", "life p2", "life p3", "ie 100",
];
/// Those with a stem, and those with a hook over the ear. All others are round.
const STEMS: &[&str] = &[
    "airpods", "earpods", "liberty 4", "hammerhead", "ear (", "nothing ear", "freebuds", "buds3", "buds 3 pro", "buds4", "redmi buds",
    "oneplus buds", "enco", "realme buds air", "earfun air", "life p3",
];
const HOOKS: &[&str] = &["powerbeats", "openfit", "ear hook", "earhook", "endurance", "sport x", "openrun"];

/// How full a battery is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub percent: u8,
    pub charging: bool,
}

/// Every battery a device tells about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Battery {
    pub left: Option<Level>,
    pub right: Option<Level>,
    pub case: Option<Level>,
    /// Of the device as a whole.
    pub whole: Option<Level>,
}

impl Battery {
    pub fn of(percent: u8) -> Self {
        Self { whole: Some(Level { percent: percent.min(100), charging: false }), ..Self::default() }
    }

    pub fn any(&self) -> bool {
        [self.left, self.right, self.case, self.whole].iter().any(Option::is_some)
    }
}

/// The maker's number and that of the model, as the system keeps them.
pub type Maker = Option<(u16, u16)>;

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    pub kind: Kind,
    pub maker: Maker,
    pub on: bool,
    pub battery: Battery,
    /// The look the user chose for it.
    pub chosen: Option<(Thing, Tone)>,
}

impl Device {
    /// One that is not there, to show how its kind comes in.
    pub fn example(thing: Thing) -> Self {
        let level = |percent, charging| Some(Level { percent, charging });
        let (kind, battery) = match thing {
            Thing::Buds(_) => (Kind::Earbuds, Battery { left: level(85, false), right: level(80, false), case: level(60, true), whole: None }),
            Thing::Headphones | Thing::Headset => (Kind::Headphones, Battery::of(75)),
            Thing::Coin => (Kind::Other, Battery::default()),
            _ => (Kind::Speaker, Battery::of(65)),
        };
        let tone = match thing {
            Thing::Buds(Buds::Stem) | Thing::Gamepad => Tone::White,
            Thing::Buds(Buds::Hook) => Tone::Blue,
            _ => Tone::Black,
        };
        Self { name: called(thing).into(), kind, maker: None, on: true, battery, chosen: Some((thing, tone)) }
    }

    /// Settles what the class of the device leaves open.
    fn new(name: String, kind: Kind, maker: Maker, on: bool) -> Self {
        let kind = match maker {
            // A pair can be called anything.
            Some((apple::MAKER, model)) if matches!(kind, Kind::Headphones | Kind::Earbuds | Kind::Other) => match model {
                0x2002 | 0x200F | 0x2013 | 0x2019 | 0x201B | 0x2030 | 0x2036 | 0x200E | 0x2014 | 0x2024 | 0x2027 => Kind::Earbuds,
                m if apple::over_ear(m) => Kind::Headphones,
                _ => kind,
            },
            _ => kind,
        };
        Self { name, kind, maker, on, battery: Battery::default(), chosen: None }
    }

    fn apple(&self) -> Option<u16> {
        self.maker.filter(|m| m.0 == apple::MAKER && matches!(self.kind, Kind::Earbuds | Kind::Headphones)).map(|m| m.1)
    }

    /// How it is drawn.
    pub fn look(&self) -> (Thing, Tone) {
        self.chosen.unwrap_or_else(|| self.usual())
    }

    fn usual(&self) -> (Thing, Tone) {
        let name = self.name.to_lowercase();
        let is = |words: &[&str]| words.iter().any(|w| name.contains(w));
        let apple = self.apple().is_some() || name.contains("airpods");
        let thing = match self.kind {
            Kind::Earbuds if is(HOOKS) => Thing::Buds(Buds::Hook),
            Kind::Earbuds if apple || is(STEMS) => Thing::Buds(Buds::Stem),
            Kind::Earbuds => Thing::Buds(Buds::Round),
            Kind::Headphones => Thing::Headphones,
            Kind::Headset => Thing::Headset,
            Kind::Speaker => Thing::Speaker,
            Kind::Keyboard => Thing::Keyboard,
            Kind::Mouse => Thing::Mouse,
            Kind::Gamepad => Thing::Gamepad,
            Kind::Phone => Thing::Phone,
            Kind::Watch => Thing::Watch,
            Kind::Other => Thing::Coin,
        };
        let tone = match self.kind {
            Kind::Earbuds if apple => Tone::White,
            Kind::Headphones if apple => Tone::Silver,
            Kind::Gamepad if name.contains("dualsense") => Tone::White,
            _ => Tone::Black,
        };
        (thing, tone)
    }
}

/// The name of a kind of device.
pub fn called(thing: Thing) -> &'static str {
    match thing {
        Thing::Buds(Buds::Stem) => tr("Earbuds"),
        Thing::Buds(Buds::Round) => tr("Round buds"),
        Thing::Buds(Buds::Hook) => tr("Sport buds"),
        Thing::Headphones => tr("Headphones"),
        Thing::Headset => tr("Headset"),
        Thing::Speaker => tr("Speaker"),
        Thing::Gamepad => tr("Controller"),
        Thing::Keyboard => tr("Keyboard"),
        Thing::Mouse => tr("Mouse"),
        Thing::Phone => tr("Phone"),
        Thing::Watch => tr("Watch"),
        Thing::Coin => tr("Others"),
    }
}

/// What is connected now.
static HERE: Mutex<Vec<Device>> = Mutex::new(vec![]);

fn here(device: &Device) {
    let mut all = HERE.lock().unwrap();
    match all.iter().position(|d| d.name == device.name) {
        Some(at) if device.on => all[at] = device.clone(),
        Some(at) => drop(all.remove(at)),
        None if device.on => all.push(device.clone()),
        None => {}
    }
    drop(all);
    if device.kind.worn() {
        super::post(super::Event::Worn);
    }
}

/// How full the batteries of something that is connected are.
#[cfg_attr(not(windows), allow(dead_code))]
fn charged(name: &str, battery: Battery) {
    if let Some(d) = HERE.lock().unwrap().iter_mut().find(|d| d.name == name) {
        d.battery = battery;
    }
    super::post(super::Event::Worn);
}

/// What is connected and worn, so that its look can be chosen.
pub fn worn() -> Vec<Device> {
    let all = HERE.lock().unwrap();
    all.iter().filter(|d| d.kind.worn()).cloned().collect()
}

/// Decides which of the system's messages are worth a word.
#[derive(Default)]
struct Told(HashMap<String, (bool, Instant)>);

impl Told {
    fn news(&mut self, name: &str, kind: Kind, on: bool, now: Instant) -> bool {
        let last = self.0.get(name).copied();
        let quiet = if kind.sleepy() { SLEEPY } else { TWICE };
        if last.is_some_and(|(was, at)| (was == on || kind.sleepy()) && now.duration_since(at) < quiet) {
            return false;
        }
        self.0.insert(name.into(), (on, now));
        on || !kind.sleepy()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_come_from_the_class_or_the_name() {
        assert_eq!(Kind::classic(4, 6), Kind::Headphones);
        assert_eq!((Kind::classic(5, 0x10), Kind::classic(5, 0x20), Kind::classic(5, 2)), (Kind::Keyboard, Kind::Mouse, Kind::Gamepad));
        assert_eq!(Kind::classic(4, 1).named("Galaxy Buds2 Pro"), Kind::Earbuds);
        assert_eq!(Kind::classic(4, 1).named("Someone's AirPods Max"), Kind::Headphones);
        assert_eq!(Kind::classic(4, 5).named("Speaker Buds"), Kind::Speaker);
        assert_eq!(Kind::modern(15, 2), Kind::Mouse);
    }

    #[test]
    fn a_pair_is_known_by_its_maker_whatever_its_name() {
        let look = |name: &str, kind, maker| Device::new(name.into(), Kind::named(kind, name), maker, true).look();
        assert_eq!(look("catt", Kind::Headphones, Some((0x004C, 0x200E))), (Thing::Buds(Buds::Stem), Tone::White));
        assert_eq!(look("mine", Kind::Headphones, Some((0x004C, 0x200A))), (Thing::Headphones, Tone::Silver));
        assert_eq!(look("iPhone", Kind::Phone, Some((0x004C, 0x7613))).0, Thing::Phone);
        assert_eq!(look("soundcore Liberty 4 NC", Kind::Headphones, None), (Thing::Buds(Buds::Stem), Tone::Black));
        assert_eq!(look("Razer Hammerhead HyperSpeed (BT)", Kind::Headphones, Some((0x07E3, 0x2002))).0, Thing::Buds(Buds::Stem));
        assert_eq!(look("Galaxy Buds2 Pro", Kind::Headphones, None).0, Thing::Buds(Buds::Round));
        assert_eq!(look("Powerbeats Pro", Kind::Headphones, Some((0x004C, 0x200B))).0, Thing::Buds(Buds::Hook));
        assert_eq!(look("soundcore Space Q45", Kind::Headphones, None).0, Thing::Headphones);
        assert_eq!(look("Printer", Kind::Other, None).0, Thing::Coin);
    }

    #[test]
    fn one_device_is_told_once() {
        let (mut t, now) = (Told::default(), Instant::now());
        let at = |s| now + Duration::from_secs(s);
        assert!(t.news("Buds", Kind::Earbuds, true, at(0)));
        assert!(!t.news("Buds", Kind::Earbuds, true, at(2)));
        assert!(t.news("Buds", Kind::Earbuds, false, at(4)));
        assert!(t.news("Buds", Kind::Earbuds, true, at(6)));
    }

    #[test]
    fn a_mouse_that_naps_stays_quiet() {
        let (mut t, now) = (Told::default(), Instant::now());
        let at = |s| now + Duration::from_secs(s);
        assert!(t.news("Mouse", Kind::Mouse, true, at(0)));
        assert!(!t.news("Mouse", Kind::Mouse, false, at(600)));
        assert!(!t.news("Mouse", Kind::Mouse, true, at(700)));
        assert!(t.news("Mouse", Kind::Mouse, true, at(1900)));
    }
}
