//! Newer versions of this app, from its releases on GitHub. Only looks; what is
//! found is downloaded and installed after a click.

use super::web::{fetch, moved};
use super::{post, Event};
use crate::config::Config;
use crate::views::due::Stamp;
use std::io::{Error, Result, Write};
use std::path::{Path, PathBuf};
use std::{fmt, fs};

#[cfg_attr(windows, path = "../windows/sources/update.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/update.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/update.rs")]
mod sys;
pub use sys::installed;
use sys::{folder, run, sum, SETUP};

const HOST: &str = "github.com";
/// Where people get it themselves.
pub const PAGE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");
const SUMS: &str = "SHA256SUMS.txt";
/// Far more than the real files need.
const MOST: usize = 64 << 20;
const MOST_SUMS: usize = 16 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    /// Reads `1.2.3` or `v1.2.3`. Anything else, such as a test version, is
    /// not for everyone.
    fn read(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.').map(|p| {
            p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok()).flatten()
        });
        let all = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(Self(all))
    }

    pub fn own() -> Self {
        Self::read(env!("CARGO_PKG_VERSION")).unwrap_or(Self([0; 3]))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

pub enum News {
    /// The newest version there is, or nothing when that could not be told.
    Newest(Option<Version>),
    /// The new version was not installed. This one still runs.
    Failed,
    /// The new version is in place and opening, so this one has to end. Only a
    /// Mac says so, as elsewhere the installer ends it.
    Installed,
}

/// What is known about a newer version.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Unknown,
    /// The user asked, and GitHub has not answered.
    Asking,
    Unreachable,
    Current,
    Found(Version),
    Loading(Version),
    Failed(Version),
}

impl State {
    /// The version the user can still get.
    pub fn offers(self) -> Option<Version> {
        match self {
            Self::Found(v) | Self::Failed(v) => Some(v),
            _ => None,
        }
    }

    /// What follows from an answer.
    pub fn hear(self, newest: Option<Version>, own: Version) -> Self {
        match (self, newest) {
            (Self::Loading(_), _) => self,
            (Self::Asking, None) => Self::Unreachable,
            (_, None) => self,
            // Trying the same one again would go wrong again.
            (Self::Failed(old), Some(new)) if old == new => self,
            (_, Some(new)) if new > own => Self::Found(new),
            _ => Self::Current,
        }
    }
}

/// Asks for the newest version.
pub fn look() {
    std::thread::spawn(|| post(Event::Update(News::Newest(newest()))));
}

fn newest() -> Option<Version> {
    // The page of the newest release is a redirect that names its version.
    // GitHub's API would tell too, but answers only so often per network.
    tagged(&moved(HOST, &path("/latest")).ok()?)
}

fn path(rest: &str) -> String {
    let own = env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com");
    format!("{own}/releases{rest}")
}

/// The version in the address of a release.
fn tagged(address: &str) -> Option<Version> {
    Version::read(address.split_once("/releases/tag/")?.1)
}

/// Downloads and installs `version`. On Windows the setup, and on Linux the
/// installer in the package, closes this program and opens the new one, so only
/// a failure is ever told. On a Mac this program does both.
pub fn install(version: Version) {
    std::thread::spawn(move || match download(version, &folder()).and_then(|setup| run(&setup, version)) {
        Ok(()) => post(Event::Update(News::Installed)),
        Err(_) => {
            clean();
            post(Event::Update(News::Failed));
        }
    });
}

/// Removes what an earlier update left behind.
pub fn clean() {
    let _ = fs::remove_dir_all(folder());
}

/// Puts the setup of `version` into the new folder `to`, if it is the file that
/// the release lists.
fn download(version: Version, to: &Path) -> Result<PathBuf> {
    let from = |name: &str| path(&format!("/download/v{version}/{name}"));
    let mut sums = vec![];
    fetch(HOST, &from(SUMS), MOST_SUMS, &mut |part| Ok(sums.extend_from_slice(part)))?;
    let wanted = listed(&String::from_utf8_lossy(&sums), SETUP).ok_or_else(|| Error::other("not listed"))?;
    let _ = fs::remove_dir_all(to);
    // Fails if something is in the way, so nothing else can be in there.
    if let Some(above) = to.parent() {
        fs::create_dir_all(above)?;
    }
    fs::create_dir(to)?;
    let setup = to.join(SETUP);
    let mut file = fs::File::create_new(&setup)?;
    fetch(HOST, &from(SETUP), MOST, &mut |part| file.write_all(part))?;
    file.sync_all()?;
    drop(file);
    if sum(&setup)? != wanted {
        return Err(Error::other("not the file that was released"));
    }
    Ok(setup)
}

/// The checksum of `name` in a list as `sha256sum` writes it.
fn listed(sums: &str, name: &str) -> Option<String> {
    let mut lines = sums.lines().filter_map(|l| l.split_once(char::is_whitespace));
    let (sum, _) = lines.find(|(_, file)| file.trim_start().trim_start_matches('*').trim_end() == name)?;
    (sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then(|| sum.to_lowercase())
}

/// Which version was last mentioned, and when. Beside the settings, so
/// starting again does not mention it again.
fn note() -> PathBuf {
    Config::path().with_file_name("update.txt")
}

pub fn told(version: Version, now: i64) {
    let _ = fs::write(note(), format!("{version} {now}\n"));
}

/// The date a clock here shows at `now`, as a number of days.
pub fn day(now: i64) -> i64 {
    Stamp::at(now).day()
}

/// True when it is time to mention `version`.
pub fn due(version: Version, now: i64) -> bool {
    fs::read_to_string(note()).map_or(true, |text| again(&text, version, now))
}

fn again(note: &str, version: Version, now: i64) -> bool {
    let last = note.trim().split_once(' ').and_then(|(v, at)| Some((Version::read(v)?, at.parse::<i64>().ok()?)));
    // Any other day will do, so a clock that was set back cannot silence it.
    last.is_none_or(|(v, at)| v != version || day(at) != day(now))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::read(text).unwrap()
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(v("0.10.0") > v("0.9.9") && v("1.0.0") > v("0.99.0") && v("v0.8.2") == v("0.8.2"));
        assert_eq!(v("v1.20.3").to_string(), "1.20.3");
        for odd in ["", "1.2", "1.2.3.4", "1.2.3-beta", "v1.2.x", "+1.2.3", "1..3", "99999999999.0.0"] {
            assert_eq!(Version::read(odd), None, "{odd}");
        }
        assert_ne!(Version::own(), Version([0; 3]));
    }

    #[test]
    fn a_release_is_known_by_its_address() {
        assert_eq!(tagged("https://github.com/COPPSARY/skylight/releases/tag/v0.8.2"), Some(v("0.8.2")));
        for odd in ["https://github.com/login", "https://github.com/COPPSARY/skylight/releases", ""] {
            assert_eq!(tagged(odd), None);
        }
        assert_eq!(path("/latest"), "/COPPSARY/skylight/releases/latest");
    }

    #[test]
    fn only_something_newer_is_offered() {
        let own = v("0.9.0");
        assert_eq!(State::Unknown.hear(Some(v("0.9.1")), own), State::Found(v("0.9.1")));
        assert_eq!(State::Unknown.hear(Some(own), own), State::Current);
        assert_eq!(State::Unknown.hear(Some(v("0.8.2")), own), State::Current);
        // Without an answer only someone who asked hears about it.
        assert_eq!(State::Unknown.hear(None, own), State::Unknown);
        assert_eq!(State::Asking.hear(None, own), State::Unreachable);
        assert_eq!(State::Found(v("0.9.1")).hear(None, own), State::Found(v("0.9.1")));
        // Nothing gets in the way of an update, or repeats a failed one.
        assert_eq!(State::Loading(v("0.9.1")).hear(Some(v("0.9.2")), own), State::Loading(v("0.9.1")));
        assert_eq!(State::Failed(v("0.9.1")).hear(Some(v("0.9.1")), own), State::Failed(v("0.9.1")));
        assert_eq!(State::Failed(v("0.9.1")).hear(Some(v("0.9.2")), own), State::Found(v("0.9.2")));
    }

    #[test]
    fn a_version_is_mentioned_once_a_day() {
        let at = |text| Stamp::read(text).unwrap().unix();
        let told = |text| format!("0.9.1 {}\n", at(text));
        let new = v("0.9.1");
        assert!(again("", new, 5) && again("junk", new, 5));
        // Not again that day, but on the next, however close it is.
        let late = told("2026-12-26 23:50");
        assert!(!again(&late, new, at("2026-12-26 23:59")) && again(&late, new, at("2026-12-27 00:00")));
        assert!(!again(&told("2026-12-27 00:10"), new, at("2026-12-27 23:50")));
        // Another version, or a clock that was set back.
        assert!(again(&late, v("0.9.2"), at("2026-12-26 23:55")) && again(&late, new, at("2026-12-25 12:00")));
    }

    #[test]
    fn finds_the_checksum_of_the_setup_only() {
        let (a, b) = ("AB".repeat(32), "cd".repeat(32));
        let sums = format!("{b}  skylight.zip\n{a}  {SETUP}\n{b} *other.exe\n");
        assert_eq!(listed(&sums, SETUP), Some(a.to_lowercase()));
        assert_eq!(listed(&sums, "other.exe"), Some(b.clone()));
        for odd in [String::new(), format!("abc  {SETUP}"), format!("{b}  my-{SETUP}"), "<html>".into()] {
            assert_eq!(listed(&odd, SETUP), None, "{odd}");
        }
    }

    #[test]
    fn checksums_are_those_of_sha256sum() {
        let file = std::env::temp_dir().join(format!("skylight-test-sum-{}", std::process::id()));
        fs::write(&file, "abc").unwrap();
        assert_eq!(sum(&file).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        fs::write(&file, "abd").unwrap();
        assert_ne!(sum(&file).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        fs::remove_file(&file).unwrap();
    }

    /// Needs the network: `cargo test -p skylight -- --ignored released`.
    #[test]
    #[ignore]
    fn the_released_setup_can_be_downloaded() {
        let to = std::env::temp_dir().join(format!("skylight-test-update-{}", std::process::id()));
        let version = newest().unwrap();
        let setup = download(version, &to).unwrap();
        let got = fs::read(&setup).unwrap();
        if cfg!(target_os = "macos") {
            // A disk image says what it is at its end.
            assert!(got[got.len() - 512..].starts_with(b"koly"));
        } else {
            assert!(got.starts_with(if cfg!(windows) { b"MZ" } else { &[0x1f, 0x8b] }));
        }
        // One that was never released leaves nothing to run.
        fs::remove_dir_all(&to).unwrap();
        assert!(download(v("0.0.1"), &to).is_err() && !to.exists());
    }
}
