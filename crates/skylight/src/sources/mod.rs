//! Where activities get their data. Workers post events to the UI thread.

pub mod ai;
pub mod alert;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod apple;
pub mod apps;
#[cfg_attr(windows, path = "../windows/sources/behind.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/behind.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/behind.rs")]
pub mod behind;
pub mod bluetooth;
pub mod calls;
pub mod clips;
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub mod fastpair;
pub mod favicon;
pub mod github;
pub mod levels;
pub mod link;
pub mod lyrics;
pub mod media;
pub mod memory;
#[cfg_attr(windows, path = "../windows/sources/mixer.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/mixer.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/mixer.rs")]
pub mod mixer;
pub mod notices;
pub mod phone;
pub mod picture;
pub mod peek;
pub mod launcher;
pub mod pins;
pub mod plugins;
pub mod power;
/// Python for plugins, where the system may come without it.
#[cfg(windows)]
#[path = "../windows/sources/python.rs"]
pub mod python;
#[cfg(not(windows))]
pub mod python {
    pub fn is(_: &str) -> bool { false }
    pub fn own(_: &str) -> Option<std::path::PathBuf> { None }
    pub fn bring() -> std::io::Result<()> { Err(std::io::ErrorKind::Unsupported.into()) }
}
pub mod reel;
pub mod run;
pub mod parcel;
pub mod shelf;
pub mod update;
pub mod voice;
#[cfg_attr(windows, path = "../windows/sources/volume.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/sources/volume.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/sources/volume.rs")]
pub mod volume;
pub mod web;

/// The Linux sound server and message bus, for the sources there.
#[cfg(target_os = "linux")]
#[path = "../linux/sources/pipewire.rs"]
mod pipewire;
#[cfg(target_os = "linux")]
#[path = "../linux/sources/bus.rs"]
pub mod bus;
pub mod store;
pub mod switches;

/// The Core Audio calls that several Mac sources share.
#[cfg(target_os = "macos")]
#[path = "../mac/sources/audio.rs"]
mod audio;

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::OnceLock;

/// Which glass a picture of the screen is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Island,
    Settings,
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub enum Event {
    /// A complete settings file changed outside the app, with the save generation seen before reading it.
    Config(String, u64),
    /// Song on show, every player, the favourite's id, and its ordering ack.
    Media(Option<Box<media::Track>>, Vec<media::Player>, Option<String>, media::FavouriteAck),
    Levels([f32; levels::BANDS]),
    Lyrics(String, Vec<lyrics::Line>),
    /// Tool index and what changed.
    Ai(usize, ai::Update),
    /// A tool call waiting for the user's answer.
    Ask(Box<ai::Ask>),
    /// A finished session waits for a reply.
    Desk(ai::Desk),
    /// A reply that did not arrive: its session and the text.
    Unsent(String, String),
    Run(run::Run),
    /// An app opened or closed the microphone.
    Call(Option<Box<calls::Call>>),
    /// The voice channel the user is in, whenever anything in it changes.
    Voice(Option<Box<voice::Room>>),
    /// Connecting to the voice chat app ended, with what went wrong.
    Linked(Option<voice::Trouble>),
    Notice(Box<notices::Notice>),
    /// Something was copied.
    Clip(Box<clips::Clip>),
    /// What was saved because it is pinned, or None if it could not be read.
    Pins(Option<Vec<clips::Clip>>),
    /// About files that are dragged, copied or on the shelf.
    Shelf(shelf::News),
    /// About a phone that sends files.
    Phone(phone::News),
    /// Where its files go from now on.
    PhoneFolder(std::path::PathBuf),
    /// The apps that are installed, or an icon of one.
    Launcher(launcher::News),
    /// What was dragged out of the island is let go.
    Dropped,
    /// About a newer version of this app.
    Update(update::News),
    /// Master volume or output device changed.
    Volume,
    /// Something that a special key of the keyboard changes is different now.
    Switched,
    /// A Bluetooth device came or went, or told its battery level.
    Device(bluetooth::Device),
    /// Headphones came or went, or told how full they are.
    Worn,
    /// The next picture of a device that moves on its card.
    Frame(crate::views::device::Frame),
    /// The system's number for the power mode now in effect.
    PowerMode(i32),
    /// The screen went dark, or shows something again.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Dark(bool),
    /// The computer was locked, or unlocked.
    #[cfg_attr(windows, allow(dead_code))]
    Locked(bool),
    /// Apps that use most memory.
    Memory(Vec<memory::App>),
    /// A picture for the background was chosen, or why that failed.
    Picture(std::result::Result<Box<picture::Picture>, String>),
    /// The next picture of a background that moves.
    Reel(Box<reel::Frame>),
    /// The user's icon for the bar was read, as a square and its side.
    Icon(Option<(Vec<u8>, u32)>),
    /// One was chosen, and where its copy is, or why that failed.
    IconChosen(std::result::Result<String, String>),
    /// A custom theme background image was validated and copied, or why that failed.
    CustomImage(std::result::Result<String, String>),
    /// A shared theme file was read, or why that failed.
    CustomImported(std::result::Result<crate::custom::CustomTheme, String>),
    /// The screen behind the island changed.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Behind(Pane, Box<behind::Shot>),
    /// The user wants to see the settings of this plugin.
    PluginSettings(String),
    /// A plugin changed settings of its own.
    PluginChose(String, serde_json::Map<String, serde_json::Value>),
    /// What the dock wants.
    Dock(link::Ask),
    /// A plugin ran.
    Plugin(plugins::News),
    /// The list of plugins was read, or one of them installed.
    Store,
    /// The app of a plugin tells something at once.
    Alert(alert::Alert),
    /// GitHub pull request alerts or status updates from the background worker.
    GitHub { generation: u64, news: github::News },
    /// What Windows sends to a window arrives this way.
    #[cfg(target_os = "linux")]
    Desktop(Desktop),
}

#[cfg(target_os = "linux")]
pub enum Desktop {
    /// A keyboard shortcut, passed on by another start of the program.
    Key(usize),
    /// Started again, which means the user looks for it.
    Again,
    /// The charger or the battery changed.
    Power,
    /// Windows moved, opened or closed.
    Windows,
}

/// Tells the UI thread that events are waiting.
type Wake = Box<dyn Fn() + Send + Sync>;

static OUT: OnceLock<(Sender<Event>, Wake)> = OnceLock::new();

/// Call once.
pub fn connect(wake: Wake) -> Receiver<Event> {
    let (send, receive) = channel();
    let _ = OUT.set((send, wake));
    receive
}

/// Starts a thread that stays. Its name is what `scripts/measure` lists its processor
/// use under. Linux cuts names after 15 letters.
pub fn work(name: &str, job: impl FnOnce() + Send + 'static) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new().name(name.into()).spawn(job).expect("no thread left")
}

pub fn post(event: Event) {
    if let Some((send, wake)) = OUT.get() {
        if send.send(event).is_ok() {
            wake();
        }
    }
}
