//! Settings: a plain `key = value` file the user can also edit by hand.

use crate::i18n::Lang;
use crate::pets::{Animal, NICKNAME};
use crate::sources::bluetooth::Device;
use skylight_model::{Buds, Thing, Tone};
use crate::theme::{hex, unhex, Back, Corner, Kit, Spot, Theme, LENT};
use notify::{event::{ModifyKind, RenameMode}, EventKind, RecursiveMode, Watcher};
use std::{
    ffi::OsStr,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, AtomicU64, Ordering}, mpsc::{self, RecvTimeoutError}, Arc, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

const SETTLE: Duration = Duration::from_millis(100);
const MAX_SETTLE: Duration = Duration::from_millis(500);

#[derive(Default)]
struct SaveState {
    generation: u64,
    last_saved: Option<String>,
}

/// Coordinates in-process config writes and lets the watcher ignore Skylight's
/// own saves without swallowing subsequent external edits.
struct SaveTracker {
    write_lock: Mutex<()>,
    state: Mutex<SaveState>,
    next_temp: AtomicU64,
}

impl SaveTracker {
    fn new() -> Self {
        Self {
            write_lock: Mutex::new(()),
            state: Mutex::new(SaveState::default()),
            next_temp: AtomicU64::new(0),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, SaveState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn generation(&self) -> u64 {
        self.state().generation
    }

    /// Marks `text` as the in-flight save and returns its generation and
    /// previous marker so a failed rename can roll back only if no newer save
    /// or external observation superseded it.
    fn begin_commit(&self, text: &str) -> (u64, Option<String>) {
        let mut state = self.state();
        state.generation = state.generation.wrapping_add(1);
        (state.generation, state.last_saved.replace(text.to_owned()))
    }

    fn rollback(&self, commit_gen: u64, committed: &str, previous: Option<String>) {
        let mut state = self.state();
        if state.generation == commit_gen && state.last_saved.as_deref() == Some(committed) {
            state.last_saved = previous;
        }
    }

    /// Returns true if `text` matches Skylight's last completed save. When it
    /// does not, clears `last_saved` only if no newer save started since
    /// `seen_gen` was captured, so a later manual revert to the old text is
    /// still observed without erasing a concurrent save's marker.
    fn should_ignore(&self, seen_gen: u64, text: &str) -> bool {
        let mut state = self.state();
        if state.last_saved.as_deref() == Some(text) {
            return true;
        }
        if state.generation == seen_gen {
            state.last_saved = None;
        }
        false
    }
}

fn save_tracker() -> &'static Arc<SaveTracker> {
    static TRACKER: OnceLock<Arc<SaveTracker>> = OnceLock::new();
    TRACKER.get_or_init(|| Arc::new(SaveTracker::new()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// Like the rest of the system, which may have animations switched off.
    Windows,
    On,
    Off,
}

/// When the island gets out of the way by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hide {
    Off,
    /// While an app window is where the island is.
    Apps,
    /// Until it is called.
    Always,
}

/// Where memory use appears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Memory {
    Off,
    /// Only in the open island, until memory runs low.
    Open,
    /// Always beside the bar as well.
    Bar,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub theme: Theme,
    /// Stable ID of the active custom theme, or None when using a built-in preset.
    pub active_custom: Option<String>,
    /// Take the island outline and light colour from the playing song's album cover.
    pub cover_colours: bool,
    /// Subtly tint the island background using the playing song's album cover.
    pub cover_tint: bool,
    /// Strength of the dynamic album-cover background tint in percent (0–100).
    pub cover_tint_strength: u32,
    /// Hangs from the edge of the screen instead of floating below it.
    pub notch: bool,
    /// In the notch style on a Mac with a camera housing, the closed bar has a
    /// part on each side of it instead of hanging below.
    pub notch_split: bool,
    /// Split, names and titles on the bar in place of the small pill's signs.
    pub split_long: bool,
    /// How black the glass of the settings window is, in percent.
    pub settings_black: u32,
    /// Stay visible over fullscreen apps.
    pub fullscreen: bool,
    pub hide: Hide,
    /// Resting on the top edge of the screen calls it back.
    pub edge: bool,
    /// Alerts show even while it is out of the way.
    pub alerts: bool,
    pub motion: Motion,
    /// Bend and stretch when pulled, and lean towards the pointer.
    pub stretchy: bool,
    /// One swipe moves one card, however strong it is.
    pub single: bool,
    /// Say when the charger, the power mode or the battery changes.
    pub power: bool,
    /// Say when a Bluetooth device comes or goes.
    pub devices: bool,
    /// Say when Caps Lock or a key like it is switched.
    pub locks: bool,
    /// The same for the microphone being muted, the language of the keyboard, and
    /// the volume and brightness.
    pub mics: bool,
    pub layouts: bool,
    pub levels: bool,
    /// Battery level to warn at.
    pub low: u32,
    pub memory: Memory,
    /// The animal that lives on the closed bar, if one does.
    pub pet: Option<Animal>,
    /// The nicknames, in the order of the animals.
    pub pet_names: Vec<(Animal, String)>,
    /// It comes by in a card of its own now and then.
    pub visits: bool,
    /// About how many minutes until it does so again.
    pub visit_minutes: u32,
    /// It also comes when an AI tool is done, and after a notification.
    pub visit_done: bool,
    pub visit_notice: bool,
    /// Slide away when nothing is active instead of leaving an empty pill.
    pub hide_when_idle: bool,
    /// Wide bar instead of the small pill.
    pub wide: bool,
    /// Look up synced lyrics online (sends title and artist).
    pub lyrics: bool,
    /// The full lyrics open beside the player instead of over it.
    pub lyrics_beside: bool,
    /// Show the text of AI replies, not only that they are finished.
    pub replies: bool,
    /// Say on the bar what an AI tool is doing, and in which file.
    pub steps: bool,
    pub step_files: bool,
    /// Keep the island out of screenshots and screen sharing.
    pub private: bool,
    /// Look for newer versions of this app.
    pub updates: bool,
    /// Keep the first AI tool connected, or ask before connecting it.
    pub hooked: bool,
    /// Follow local logs even while waiting to connect the second tool.
    pub logged: bool,
    /// Keep the third AI tool connected, or ask before connecting it.
    pub agent: bool,
    /// Ask on the island before each command of that tool.
    pub commands: bool,
    /// Keep the fourth AI tool connected, or ask before connecting it.
    pub plugged: bool,
    /// Keep Cursor connected, or ask before connecting it.
    pub cursor: bool,
    /// Ask on the island before each command of Cursor.
    pub cursor_commands: bool,
    /// Keep Grok Build CLI connected, or ask before connecting it.
    pub grok: bool,
    /// Ask on the island before each command of Grok.
    pub grok_commands: bool,
    /// AI usage in the bar at all.
    pub usage: bool,
    /// Open when the user signs in. The installer goes by this.
    pub startup: bool,
    /// AI usage in the bar as numbers instead of circles.
    pub numbers: bool,
    /// Show apps that are using the microphone.
    pub calls: bool,
    /// The first call already pointed out that the chat app can be connected.
    pub offered: bool,
    /// Lengths of the focus timer in minutes.
    pub focus: u32,
    pub rest: u32,
    /// Pause music when a break starts and continue after it.
    pub quiet_break: bool,
    /// The focus timer's card is on the island.
    pub focus_card: bool,
    /// The to-do card is on the island.
    pub todo_card: bool,
    /// The card with the month is on the island.
    pub calendar_card: bool,
    /// With both on, the to-do is beside the month on one card.
    pub todo_beside: bool,
    /// The card with what was copied is on the island. Without it, nobody looks
    /// at the clipboard.
    pub clip_card: bool,
    /// What is pinned there is saved.
    pub clip_save: bool,
    /// The island opens for files and links that are dragged, and keeps what is
    /// dropped on it.
    pub shelf: bool,
    /// Files that are copied go there too. Without it, the shelf does not look
    /// at the clipboard.
    pub shelf_copies: bool,
    /// Websites of links on it are asked for their icon.
    pub shelf_icons: bool,
    /// A phone on the same network can be connected, to send files.
    pub shelf_phone: bool,
    /// Where those go. Empty for a folder in the downloads.
    pub phone_folder: String,
    /// The launcher is one of the cards to swipe to. It can be opened without that.
    pub launcher_card: bool,
    /// Ids of the apps that are pinned there, in their order.
    pub launcher_pins: Vec<String>,
    /// An emoji, or the path of a picture, shown on the bar. Empty for none.
    pub bar_icon: String,
    /// AI usage and work in progress on the closed island.
    /// Look for new versions of plugins, and install them without a click.
    pub plugin_news: bool,
    pub plugin_auto: bool,
    /// Those on the wide bar, by their ids, and the one that was used last.
    pub plugin_pins: Vec<String>,
    pub plugin_last: String,
    pub bar_ai: bool,
    pub bar_date: bool,
    pub bar_clock: bool,
    pub bar_battery: bool,
    /// Tasks left, while the to-do card is on.
    pub bar_tasks: bool,
    /// Keyboard shortcuts on or off, and what they are: open, next player,
    /// play or pause, what was copied, the launcher, the plugins.
    pub shortcuts: bool,
    pub keys: [String; 6],
    /// Interface language: English until another is picked; `system` follows the desktop.
    pub lang: Lang,
    /// Installed font family to use instead of the bundled one.
    pub font: Option<String>,
    /// App id of the player that wins over others.
    pub favourite: Option<String>,
    /// Apps whose notifications may appear.
    pub notify: Vec<String>,
    /// How the user wants devices to look, by their names.
    pub looks: Vec<(String, (Thing, Tone))>,
    /// The ID of the user's own app at the voice chat service, or empty for
    /// the one built in.
    pub discord_app: String,
    /// Poll GitHub pull request activity via the existing `gh` CLI login.
    /// Off by default.
    pub github: bool,
    pub github_checks: bool,
    pub github_review_requests: bool,
    pub github_reviews: bool,
    pub github_merges: bool,
}

/// `text` as the ID of an app at the voice chat service, which is a long number.
pub fn discord_id(text: &str) -> Option<String> {
    let id = text.trim();
    ((17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.into())
}

/// Moves the settings over from when the app was called Dynamic Islet.
pub fn adopt() {
    let path = Config::path();
    let new = path.parent().unwrap();
    let _ = take_over(&new.with_file_name("Dynamic Islet"), new);
}

fn take_over(old: &Path, new: &Path) -> std::io::Result<()> {
    if new.exists() || !old.is_dir() {
        return Ok(());
    }
    fs::rename(old, new)?;
    // The background picture is kept in the same folder.
    let file = new.join("settings.txt");
    let text = fs::read_to_string(&file)?;
    fs::write(file, text.replace(&*old.to_string_lossy(), &new.to_string_lossy()))
}

impl Default for Config {
    fn default() -> Self {
        Self { theme: Theme::default(), active_custom: None, cover_colours: false, cover_tint: false, cover_tint_strength: crate::theme::COVER_TINT_DEFAULT, notch: false, notch_split: false, split_long: false, settings_black: 100, fullscreen: false,
            // A Mac keeps the island below the camera or the menu bar, where an
            // app window is nearly always under it.
            hide: if cfg!(target_os = "macos") { Hide::Off } else { Hide::Apps }, edge: true, alerts: true, motion: Motion::Windows, stretchy: true, single: true, power: true, devices: true,
            // A Mac shows Caps Lock where the user types, and the rest well enough.
            locks: !cfg!(target_os = "macos"), mics: true, layouts: !cfg!(target_os = "macos"), levels: !cfg!(target_os = "macos"), low: 20, memory: Memory::Open, pet: None, pet_names: vec![], visits: true, visit_minutes: 45, visit_done: false, visit_notice: false,
            hide_when_idle: false, wide: true, lyrics: true, lyrics_beside: false, replies: true, steps: true, step_files: true, private: false, updates: true, calls: true, numbers: true, offered: false, hooked: true, logged: true, agent: true, commands: false, plugged: true, cursor: true, cursor_commands: false, grok: true, grok_commands: false, usage: true, startup: true, focus: 25, rest: 5, quiet_break: false, focus_card: true, todo_card: false, calendar_card: true, todo_beside: true, clip_card: false, clip_save: false, shelf: true, shelf_copies: false, shelf_icons: true, shelf_phone: false, phone_folder: String::new(), launcher_card: true, launcher_pins: vec![], plugin_news: true, plugin_auto: false, plugin_pins: vec![], plugin_last: String::new(), bar_icon: String::new(), bar_ai: true, bar_date: false, bar_clock: false, bar_battery: false, bar_tasks: false, shortcuts: true,
            keys: ["Ctrl+Alt+I", "Ctrl+Alt+M", "Ctrl+Alt+P", "Ctrl+Alt+H", "Ctrl+Alt+K", "Ctrl+Alt+U"].map(Into::into), lang: Lang::default(), font: None, favourite: None, notify: vec![], looks: vec![], discord_app: String::new(),
            github: false, github_checks: true, github_review_requests: true, github_reviews: true, github_merges: true }
    }
}

/// Names of the kits in the file, which also start the names of what belongs to
/// them there.
fn kit_name(kit: Kit) -> &'static str {
    match kit {
        Kit::Edgerunners => "edgerunners",
        Kit::Spider => "spider",
        Kit::Hunter => "hunter",
    }
}

const CORNERS: [(&str, Corner); 7] = [
    ("round", Corner::Round),
    ("cut", Corner::Cut),
    ("slash", Corner::Slash),
    ("backslash", Corner::Backslash),
    ("sharp", Corner::Sharp),
    ("hex", Corner::Hex),
    ("bracket", Corner::Bracket),
];

fn corner_name(corner: Corner) -> &'static str {
    CORNERS.iter().find(|c| c.1 == corner).map_or("", |c| c.0)
}

fn corner(name: &str) -> Option<Corner> {
    CORNERS.iter().find(|c| c.0 == name).map(|c| c.1)
}

/// The slot a line about a picture is for, and what else its name says.
fn slot(key: &str) -> Option<(usize, &str)> {
    if let Some(rest) = key.strip_prefix("custom_picture") {
        return Some((LENT, rest));
    }
    if let Some(rest) = key.strip_prefix("theme_picture") {
        return Some((0, rest));
    }
    Kit::ALL.into_iter().enumerate().find_map(|(i, kit)| {
        Some((i + 1, key.strip_prefix(kit_name(kit))?.strip_prefix("_picture")?))
    })
}

impl Config {
    /// How a device looks: as the user chose, or as its kind does.
    pub fn look_of(&self, device: &Device) -> (Thing, Tone) {
        self.looks.iter().find(|l| l.0 == device.name).map_or_else(|| device.look(), |l| l.1)
    }

    pub fn path() -> PathBuf {
        #[cfg(windows)]
        let base = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default());
        #[cfg(target_os = "macos")]
        let base = crate::boot::folder();
        #[cfg(target_os = "linux")]
        let base = crate::boot::folder("XDG_CONFIG_HOME", ".config");
        base.join("Skylight").join("settings.txt")
    }

    pub fn load() -> Self {
        fs::read_to_string(Self::path()).map(|s| Self::parse(&s)).unwrap_or_default()
    }

    /// Watches the containing directory so atomic editor saves (rename over
    /// the old file) are observed too. The returned [`ConfigWatch`] must be
    /// kept alive for watching to continue; dropping it stops the OS watch and
    /// joins the worker thread.
    #[must_use = "dropping ConfigWatch immediately stops watching settings.txt"]
    pub fn watch() -> Result<ConfigWatch, String> {
        let tracker = Arc::clone(save_tracker());
        watch_at(Self::path(), tracker, |text, seen_gen| {
            crate::sources::post(crate::sources::Event::Config(text, seen_gen));
        })
    }

    pub fn save_generation() -> u64 {
        save_tracker().generation()
    }

    pub fn is_own_save(seen_gen: u64, text: &str) -> bool {
        save_tracker().should_ignore(seen_gen, text)
    }

    pub fn github_categories(&self) -> crate::sources::github::Categories {
        crate::sources::github::Categories {
            checks: self.github_checks,
            review_requests: self.github_review_requests,
            reviews: self.github_reviews,
            merged: self.github_merges,
        }
    }

    /// Saves all settings changed since `saved` and advances `saved` only when
    /// the write succeeds, so previously failed changes remain pending until
    /// persisted.
    pub fn save_pending(&self, saved: &mut Self) -> std::io::Result<Option<Self>> {
        self.save_pending_at(saved, &Self::path(), save_tracker())
    }

    fn save_pending_at(
        &self, saved: &mut Self, path: &Path, tracker: &SaveTracker,
    ) -> std::io::Result<Option<Self>> {
        let merged = self.save_changes_at(saved, path, tracker)?;
        *saved = merged.clone().unwrap_or_else(|| self.clone());
        Ok(merged)
    }

    fn save_changes_at(
        &self, before: &Self, path: &Path, tracker: &SaveTracker,
    ) -> std::io::Result<Option<Self>> {
        self.save_changes_with_hook(before, path, tracker, || {})
    }

    /// Merges changes onto disk and re-checks the file before renaming so
    /// concurrent external edits trigger a retry rather than being silently
    /// overwritten. Because external editors do not share an advisory lock with
    /// Skylight, a narrow check-to-rename race remains unavoidable.
    fn save_changes_with_hook(
        &self, before: &Self, path: &Path, tracker: &SaveTracker, mut before_commit: impl FnMut(),
    ) -> std::io::Result<Option<Self>> {
        const MAX_ATTEMPTS: usize = 3;
        // A link stays a link, and the file it leads to gets the settings.
        let real = linked(path);
        let path = real.as_deref().unwrap_or(path);
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let _guard = tracker.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let before_text = before.text();
        let own_text = self.text();
        for _ in 0..MAX_ATTEMPTS {
            let snapshot = match fs::read_to_string(path) {
                Ok(latest) => Some(latest),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(error),
            };
            let (text, merged_external) = match &snapshot {
                Some(latest) => {
                    let merged = merge_changes(&before_text, &own_text, latest);
                    let had_external = Config::update(latest, before).is_some_and(|disk| disk != *before);
                    (merged, had_external)
                }
                None => (own_text.clone(), false),
            };
            let seq = tracker.next_temp.fetch_add(1, Ordering::Relaxed);
            let temporary = temp_path(path, seq);
            let wrote = (|| -> std::io::Result<()> {
                let mut file = fs::File::create(&temporary)?;
                file.write_all(text.as_bytes())?;
                file.sync_all()
            })();
            if let Err(error) = wrote {
                let _ = fs::remove_file(&temporary);
                return Err(error);
            }
            before_commit();
            let current = match fs::read_to_string(path) {
                Ok(latest) => Some(latest),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => {
                    let _ = fs::remove_file(&temporary);
                    return Err(error);
                }
            };
            if current != snapshot {
                let _ = fs::remove_file(&temporary);
                continue;
            }
            let (commit_gen, previous) = tracker.begin_commit(&text);
            if let Err(error) = fs::rename(&temporary, path) {
                tracker.rollback(commit_gen, &text, previous);
                let _ = fs::remove_file(&temporary);
                return Err(error);
            }
            return Ok(if merged_external { Self::update(&text, self) } else { None });
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            "settings.txt changed while saving",
        ))
    }

    #[cfg(test)]
    fn write_with_tracker(path: &Path, text: &str, tracker: &SaveTracker) -> std::io::Result<()> {
        let seq = tracker.next_temp.fetch_add(1, Ordering::Relaxed);
        let temporary = temp_path(path, seq);
        let wrote = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&temporary)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })();
        if let Err(error) = wrote {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        let (commit_gen, previous) = tracker.begin_commit(text);
        if let Err(error) = fs::rename(&temporary, path) {
            tracker.rollback(commit_gen, text, previous);
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        Ok(())
    }

    /// Parses a file as an update to the live settings. A line that is missing
    /// keeps its current value, as the file may be half written, or from an
    /// older version. A malformed line rejects the whole update instead of
    /// applying a partial prefix.
    pub fn update(text: &str, current: &Self) -> Option<Self> {
        let text = strip_bom(text);
        let mut has_setting = false;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') { continue; }
            let (key, value) = trimmed.split_once('=')?;
            let key = key.trim();
            if key.is_empty() || !valid_value(key, value.trim()) { return None; }
            has_setting = true;
        }
        if !has_setting { return None; }
        Some(Self::parse_over(text, current.clone()))
    }

    fn parse(text: &str) -> Self {
        Self::parse_over(text, Self::default())
    }

    /// Leaves out lines that make no sense.
    fn parse_over(text: &str, mut c: Self) -> Self {
        for line in strip_bom(text).lines().filter(|l| !l.trim_start().starts_with('#')) {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            if !valid_value(key.trim(), value) { continue; }
            let on = matches!(value, "yes" | "true" | "on" | "1");
            let number = |or: u32| value.parse().unwrap_or(or);
            match key.trim() {
                "theme" => {
                    c.theme.back = match value {
                        "glass" => Back::Glass,
                        "picture" => Back::Picture,
                        _ => Back::Solid,
                    }
                }
                "theme_colour" => c.theme.tint = unhex(value).unwrap_or(c.theme.tint),
                "theme_cover" => c.theme.cover = number(c.theme.cover),
                "theme_blur" => c.theme.blur = number(c.theme.blur),
                "theme_vivid" => c.theme.vivid = number(c.theme.vivid),
                "theme_edge" => c.theme.edge = number(c.theme.edge),
                "theme_shine" => c.theme.shine = number(c.theme.shine),
                "theme_corners" => c.theme.round = number(c.theme.round),
                "theme_corner_style" => c.theme.corner = corner(value).unwrap_or(c.theme.corner),
                "theme_corners_before" => {
                    c.theme.kept = value.split_once(' ').and_then(|(style, size)| Some((corner(style)?, size.parse().ok()?)))
                }
                "theme_line_colour" => c.theme.line = unhex(value).unwrap_or(c.theme.line),
                "theme_line_width" => c.theme.pen = number(c.theme.pen),
                "theme_snow" => c.theme.snow = on,
                "theme_tree" => c.theme.tree = on,
                "theme_ribbon" => c.theme.ribbon = on,
                "theme_angel" => c.theme.angel = on,
                "cover_colours" => c.cover_colours = on,
                "cover_tint" => c.cover_tint = on,
                "cover_tint_strength" => {
                    c.cover_tint_strength = value
                        .trim()
                        .parse::<i64>()
                        .map(|v| v.clamp(0, 100) as u32)
                        .unwrap_or(crate::theme::COVER_TINT_DEFAULT);
                }
                "theme_kit" => c.theme.kit = Kit::ALL.into_iter().find(|k| kit_name(*k) == value),
                "notch" => c.notch = on,
                "notch_split" => c.notch_split = on,
                "split_long" => c.split_long = on,
                "settings_black" => c.settings_black = number(100).min(100),
                "show_in_fullscreen" => c.fullscreen = on,
                "stretchy" => c.stretchy = on,
                "swipe_moves_one" => c.single = on,
                "auto_hide" => {
                    c.hide = match value {
                        "off" => Hide::Off,
                        "always" => Hide::Always,
                        _ => Hide::Apps,
                    }
                }
                "top_edge" => c.edge = on,
                "alerts_while_hidden" => c.alerts = on,
                "animations" => {
                    c.motion = match value {
                        "on" => Motion::On,
                        "off" => Motion::Off,
                        _ => Motion::Windows,
                    }
                }
                "power_alerts" => c.power = on,
                "bluetooth_alerts" => c.devices = on,
                "lock_key_alerts" => c.locks = on,
                "microphone_alerts" => c.mics = on,
                "keyboard_language_alerts" => c.layouts = on,
                "volume_and_brightness_alerts" => c.levels = on,
                "low_battery" => c.low = number(20).clamp(5, 50),
                "memory" => {
                    c.memory = match value {
                        "off" => Memory::Off,
                        "bar" => Memory::Bar,
                        _ => Memory::Open,
                    }
                }
                "pet" => c.pet = Animal::named(value),
                "pet_names" => {
                    c.pet_names.clear();
                    for (pet, name) in value.split(';').filter_map(|one| one.split_once(':')) {
                        if let Some(pet) = Animal::named(pet.trim()) {
                            c.name_pet(pet, name);
                        }
                    }
                }
                "pet_visits" => c.visits = on,
                "pet_minutes" => c.visit_minutes = number(45).clamp(5, 600),
                "pet_after_ai" => c.visit_done = on,
                "pet_after_notifications" => c.visit_notice = on,
                "hide_when_idle" => c.hide_when_idle = on,
                "wide" => c.wide = on,
                "lyrics" => c.lyrics = on,
                "lyrics_beside" => c.lyrics_beside = on,
                "replies" => c.replies = on,
                "ai_steps" => c.steps = on,
                "ai_step_files" => c.step_files = on,
                "private" => c.private = on,
                "look_for_updates" => c.updates = on,
                "connect_ai_tool" => c.hooked = on,
                "logged_ai_tool" => c.logged = on,
                "third_ai_tool" => c.agent = on,
                "third_ai_tool_commands" => c.commands = on,
                "fourth_ai_tool" => c.plugged = on,
                "fifth_ai_tool" => c.cursor = on,
                "fifth_ai_tool_commands" => c.cursor_commands = on,
                "sixth_ai_tool" => c.grok = on,
                "sixth_ai_tool_commands" => c.grok_commands = on,
                "usage" => c.usage = on,
                "start_with_windows" => c.startup = on,
                "usage_percent" => c.numbers = on,
                "calls" => c.calls = on,
                "voice_chat_offered" => c.offered = on,
                "focus_minutes" => c.focus = value.parse().unwrap_or(25).clamp(1, 600),
                "break_minutes" => c.rest = value.parse().unwrap_or(5).clamp(1, 600),
                "pause_music_on_break" => c.quiet_break = on,
                "focus_on_island" => c.focus_card = on,
                "todo_on_island" => c.todo_card = on,
                "calendar_on_island" => c.calendar_card = on,
                "todo_beside_calendar" => c.todo_beside = on,
                "clipboard_on_island" => c.clip_card = on,
                "clipboard_save_pinned" => c.clip_save = on,
                SHELF => c.shelf = on,
                "shelf_copied_files" => c.shelf_copies = on,
                "shelf_website_icons" => c.shelf_icons = on,
                "shelf_from_phone" => c.shelf_phone = on,
                "shelf_phone_folder" => c.phone_folder = value.into(),
                "launcher_on_island" => c.launcher_card = on,
                "launcher_pinned" => c.launcher_pins = value.split('|').map(|id| id.trim().to_string()).filter(|id| !id.is_empty()).collect(),
                "plugin_updates" => c.plugin_news = on,
                "plugins_update_themselves" => c.plugin_auto = on,
                "plugins_pinned" => c.plugin_pins = value.split('|').map(|id| id.trim().to_string()).filter(|id| !id.is_empty()).collect(),
                "plugin_last" => c.plugin_last = value.into(),
                "bar_icon" => c.bar_icon = value.into(),
                "bar_ai" => c.bar_ai = on,
                "bar_date" => c.bar_date = on,
                "bar_clock" => c.bar_clock = on,
                "bar_battery" => c.bar_battery = on,
                "bar_tasks" => c.bar_tasks = on,
                "shortcuts" => c.shortcuts = on,
                "key_open" => c.keys[0] = value.into(),
                "key_next_player" => c.keys[1] = value.into(),
                "key_play" => c.keys[2] = value.into(),
                "key_clipboard" => c.keys[3] = value.into(),
                "key_launcher" => c.keys[4] = value.into(),
                "key_plugins" => c.keys[5] = value.into(),
                "language" => c.lang = Lang::from_code(value),
                "font" => c.font = (!value.is_empty()).then(|| value.into()),
                "favourite" => c.favourite = (!value.is_empty()).then(|| value.into()),
                "device_looks" => c.looks = value.split('|').filter_map(look).collect(),
                "notify" => {
                    c.notify = value.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
                }
                "discord_app" => c.discord_app = discord_id(value).unwrap_or_default(),
                "custom_theme" => c.active_custom = (!value.is_empty()).then(|| value.into()),
                "github_alerts" => c.github = on,
                "github_checks" => c.github_checks = on,
                "github_review_requests" => c.github_review_requests = on,
                "github_reviews" => c.github_reviews = on,
                "github_merges" => c.github_merges = on,
                other => match slot(other) {
                    Some((i, "")) => c.theme.pictures[i] = (!value.is_empty()).then(|| value.into()),
                    Some((i, "_place")) => {
                        let all: Vec<u32> = value.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                        if let [zoom, across, down] = all[..] {
                            c.theme.spots[i] = Spot { zoom, across, down };
                        }
                    }
                    Some((LENT, "_shown")) => c.theme.lent = value == "yes",
                    _ => {}
                },
            }
        }
        c.theme = c.theme.tidy().renewed();
        c
    }

    /// What the user calls this pet.
    pub fn nickname(&self, pet: Animal) -> Option<&str> {
        self.pet_names.iter().find(|n| n.0 == pet).map(|n| n.1.as_str())
    }

    /// Gives a pet a name, or takes it away with an empty one.
    pub fn name_pet(&mut self, pet: Animal, name: &str) {
        // One line of the file has them all, with these between them.
        let clean: String = name.chars().filter(|c| !c.is_control() && *c != ';').collect();
        let clean: String = clean.trim().chars().take(NICKNAME).collect();
        self.pet_names.retain(|n| n.0 != pet);
        if !clean.is_empty() {
            self.pet_names.push((pet, clean.trim_end().to_owned()));
            self.pet_names.sort_by_key(|n| Animal::ALL.iter().position(|a| *a == n.0));
        }
    }

    fn text(&self) -> String {
        let yes = |b| if b { "yes" } else { "no" };
        let t = &self.theme;
        let names = std::iter::once("theme").chain(Kit::ALL.into_iter().map(kit_name)).chain(["custom"]);
        let pictures: String = names.zip(&t.pictures).zip(&t.spots).map(|((name, file), s)| {
            let file = file.as_deref().unwrap_or("");
            format!("{name}_picture = {file}\n{name}_picture_place = {} {} {}\n", s.zoom, s.across, s.down)
        }).collect();
        let looks = format!(
            "# Skylight settings. The settings window changes all of these.\n\
             # solid, glass or picture, and its colour.\n\
             theme = {}\n\
             theme_colour = {}\n\
             # Percent of the colour over glass or a picture, blur in pixels, and\n\
             # percent of colour strength, outline and light.\n\
             theme_cover = {}\n\
             theme_blur = {}\n\
             theme_vivid = {}\n\
             theme_edge = {}\n\
             theme_shine = {}\n\
             theme_line_colour = {}\n\
             theme_line_width = {}\n\
             # Snow, and Christmas trees with lights, inside the island with any theme.\n\
             theme_snow = {}\n\
             theme_tree = {}\n\
             # A bow on the corner, with a pattern inside.\n\
             theme_ribbon = {}\n\
             # Wings at the sides, with a pearly inside.\n\
             theme_angel = {}\n\
             # Take the outline and light colour from the playing song's album cover.\n\
             cover_colours = {}\n\
             # Subtly tint the island background using the playing song's album cover.\n\
             cover_tint = {}\n\
             # Strength of the dynamic album-cover background tint, from 0 to 100.\n\
             cover_tint_strength = {}\n\
             # Size of the corners, and their style: round, cut, slash, backslash, sharp, hex or bracket.\n\
             theme_corners = {}\n\
             theme_corner_style = {}\n\
             # A theme with a picture and corners of its own: edgerunners, spider or hunter,\n\
             # and the corners to go back to after it.\n\
             theme_kit = {}\n\
             theme_corners_before = {}\n\
             # Your picture for each theme that has one, and how it sits: zoom, from the\n\
             # left and from the top, in percent.\n\
             {}\
             # Whether the custom picture is the one shown.\n\
             custom_picture_shown = {}\n\
             # Hang from the edge of the screen like a notch.\n\
             notch = {}\n\
             # On a Mac with a camera notch: a part of the bar on each side of it.\n\
             notch_split = {}\n\
             split_long = {}\n\
             # The glass of the settings window, from 0 for clear to 100 for black.\n\
             settings_black = {}\n\
             show_in_fullscreen = {}\n\
             # Hide by itself: off, apps (while an app window is in the way) or always.\n\
             auto_hide = {}\n\
             # Resting on the top edge of the screen calls it back.\n\
             top_edge = {}\n\
             alerts_while_hidden = {}\n\
             # windows (like the system), on or off.\n\
             animations = {}\n\
             # Bend when pulled and lean towards the pointer.\n\
             stretchy = {}\n\
             # One swipe moves one card, or several if it is long or strong.\n\
             swipe_moves_one = {}\n\
             # Say when charging, power mode or battery change, and at which percent it is low.\n\
             power_alerts = {}\n\
             low_battery = {}\n\
             bluetooth_alerts = {}\n\
             # Say when Caps Lock, Num Lock or Scroll Lock is switched, the microphone muted,\n\
             # the language of the keyboard switched, or the volume or brightness changed.\n\
             lock_key_alerts = {}\n\
             microphone_alerts = {}\n\
             keyboard_language_alerts = {}\n\
             volume_and_brightness_alerts = {}\n\
             # Memory use: off, open (in the open island), or bar (always).\n\
             memory = {}\n\
             # A small animal on the closed bar that reacts to music and builds.\n\
             pet = {}\n\
             # What you call them, such as owl: Hoot; red panda: Rosie\n\
             pet_names = {}\n\
             # The pet comes by in a card of its own now and then.\n\
             pet_visits = {}\n\
             # About how many minutes until it does so again.\n\
             pet_minutes = {}\n\
             # It also comes when an AI tool is done, and after notifications.\n\
             pet_after_ai = {}\n\
             pet_after_notifications = {}\n",
            match t.back {
                Back::Solid => "solid",
                Back::Glass => "glass",
                Back::Picture => "picture",
            },
            hex(t.tint), t.cover, t.blur, t.vivid, t.edge, t.shine, hex(t.line), t.pen, yes(t.snow), yes(t.tree), yes(t.ribbon), yes(t.angel), yes(self.cover_colours), yes(self.cover_tint), self.cover_tint_strength, t.round, corner_name(t.corner),
            t.kit.map_or("", kit_name),
            t.kept.map_or(String::new(), |(corner, size)| format!("{} {size}", corner_name(corner))),
            pictures,
            yes(t.lent),
            yes(self.notch), yes(self.notch_split), yes(self.split_long), self.settings_black, yes(self.fullscreen),
            match self.hide {
                Hide::Off => "off",
                Hide::Apps => "apps",
                Hide::Always => "always",
            },
            yes(self.edge), yes(self.alerts),
            match self.motion {
                Motion::Windows => "windows",
                Motion::On => "on",
                Motion::Off => "off",
            },
            yes(self.stretchy), yes(self.single), yes(self.power), self.low, yes(self.devices), yes(self.locks), yes(self.mics), yes(self.layouts), yes(self.levels),
            match self.memory {
                Memory::Off => "off",
                Memory::Open => "open",
                Memory::Bar => "bar",
            },
            self.pet.map_or("no".into(), |p| p.name().to_lowercase()),
            self.pet_names.iter().map(|(p, name)| format!("{}: {name}", p.name().to_lowercase())).collect::<Vec<_>>().join("; "),
            yes(self.visits), self.visit_minutes, yes(self.visit_done), yes(self.visit_notice),
        );
        looks + &format!(
            "\
             hide_when_idle = {}\n\
             # Wide bar with music and AI usage, or the small pill.\n\
             wide = {}\n\
             # Sends song title and artist to an online lyrics service.\n\
             lyrics = {}\n\
             # The full lyrics beside the player, or over it.\n\
             lyrics_beside = {}\n\
             # Show the text of AI replies. It is never saved.\n\
             replies = {}\n\
             # Say on the bar what an AI tool is doing, for a few seconds after a prompt.\n\
             ai_steps = {}\n\
             # With the name of the file it is in. Neither is ever saved.\n\
             ai_step_files = {}\n\
             # Leave the island out of screenshots and screen sharing.\n\
             private = {}\n\
             # Open the island when you sign in to Windows.\n\
             start_with_windows = {}\n\
             # Connect the other AI tool through its settings file (turn on in the settings window).\n\
             connect_ai_tool = {}\n\
             # Follow the AI tool that needs no connection.\n\
             logged_ai_tool = {}\n\
             # Show the third AI tool, and connect to it (turn on in the settings window).\n\
             third_ai_tool = {}\n\
             # Ask on the island before each of its commands (change in the settings window).\n\
             third_ai_tool_commands = {}\n\
             # Show the fourth AI tool, and connect to it (turn on in the settings window).\n\
             fourth_ai_tool = {}\n\
             # Show Cursor, and connect to it (turn on in the settings window).\n\
             fifth_ai_tool = {}\n\
             # Ask on the island before each of its commands (change in the settings window).\n\
             fifth_ai_tool_commands = {}\n\
             # Show Grok, and connect to it (turn on in the settings window).\n\
             sixth_ai_tool = {}\n\
             # Ask on the island before each of its commands (change in the settings window).\n\
             sixth_ai_tool_commands = {}\n\
             # Show AI usage in the bar. Finished work and requests still appear.\n\
             usage = {}\n\
             # AI usage in the bar as numbers instead of circles.\n\
             usage_percent = {}\n\
             # Show apps that are using the microphone, such as in a call.\n\
             calls = {}\n\
             # Already shown once that the voice chat app can be connected.\n\
             voice_chat_offered = {}\n\
             focus_minutes = {}\n\
             break_minutes = {}\n\
             pause_music_on_break = {}\n\
             # The focus timer's card on the island, to start it from.\n\
             focus_on_island = {}\n\
             # The to-do card on the island. Its tasks are in todo.txt, beside this file.\n\
             todo_on_island = {}\n\
             # The card with the month on the island.\n\
             calendar_on_island = {}\n\
             # With both, one card with the month and the tasks side by side.\n\
             todo_beside_calendar = {}\n\
             # What was copied lately, in memory only. Pinned ones can be saved in the folder\n\
             # clipboard, beside this file.\n\
             clipboard_on_island = {}\n\
             clipboard_save_pinned = {}\n\
             # Open for files and links that are dragged, and keep what is dropped on the island,\n\
             # until it closes. Files that are copied can go there too. For links, their website is\n\
             # asked for its icon. A phone on the same network can send files, once it is let in.\n\
             # They go to this folder, or to one in your downloads.\n\
             {SHELF} = {}\n\
             shelf_copied_files = {}\n\
             shelf_website_icons = {}\n\
             shelf_from_phone = {}\n\
             shelf_phone_folder = {}\n\
             # The installed apps as a card to swipe to, and the ids of those pinned there.\n\
             launcher_on_island = {}\n\
             launcher_pinned = {}\n\
             # Once a day, look for new versions of plugins that were installed from the list.\n\
             plugin_updates = {}\n\
             plugins_update_themselves = {}\n\
             # The plugins whose values are on the wide bar, and the one that was open last.\n\
             plugins_pinned = {}\n\
             plugin_last = {}\n\
             # On the wide bar, left of the music. The icon is an emoji or the path of a picture.\n\
             bar_icon = {}\n\
             bar_ai = {}\n\
             bar_date = {}\n\
             bar_clock = {}\n\
             bar_battery = {}\n\
             bar_tasks = {}\n\
             # Such as Ctrl+Alt+I or Win+Shift+F5. Leave empty for none.\n\
             shortcuts = {}\n\
             key_open = {}\n\
             key_next_player = {}\n\
             key_play = {}\n\
             key_clipboard = {}\n\
             key_launcher = {}\n\
             key_plugins = {}\n\
             # Interface language: system or a language code/alias (such as en, km, tr, zh-CN, or legacy names).\n\
             language = {}\n\
             # Name of an installed font, or empty for the built-in one.\n\
             font = {}\n\
             # App id of your favourite player. Set it with the star in the sound list.\n\
             favourite = {}\n\
             # App names whose notifications may appear, separated by commas.\n\
             notify = {}\n\
             device_looks = {}\n\
             # ID of your own Discord app, or empty for the built-in one.\n\
             discord_app = {}\n\
             # Look for a newer version every 4 hours. It is only installed after a click.\n\
             look_for_updates = {}\n\
             # ID of the active custom theme, or empty for a built-in one.\n\
             custom_theme = {}\n\
             # GitHub pull request alerts via the existing gh CLI login (off by default).\n\
             github_alerts = {}\n\
             github_checks = {}\n\
             github_review_requests = {}\n\
             github_reviews = {}\n\
             github_merges = {}\n",
            yes(self.hide_when_idle),
            yes(self.wide),
            yes(self.lyrics),
            yes(self.lyrics_beside),
            yes(self.replies),
            yes(self.steps),
            yes(self.step_files),
            yes(self.private),
            yes(self.startup),
            yes(self.hooked),
            yes(self.logged),
            yes(self.agent),
            yes(self.commands),
            yes(self.plugged),
            yes(self.cursor),
            yes(self.cursor_commands),
            yes(self.grok),
            yes(self.grok_commands),
            yes(self.usage),
            yes(self.numbers), yes(self.calls), yes(self.offered), self.focus, self.rest, yes(self.quiet_break), yes(self.focus_card), yes(self.todo_card), yes(self.calendar_card), yes(self.todo_beside), yes(self.clip_card), yes(self.clip_save), yes(self.shelf), yes(self.shelf_copies), yes(self.shelf_icons), yes(self.shelf_phone), self.phone_folder, yes(self.launcher_card), self.launcher_pins.join(" | "), yes(self.plugin_news), yes(self.plugin_auto), self.plugin_pins.join(" | "), self.plugin_last, self.bar_icon, yes(self.bar_ai), yes(self.bar_date), yes(self.bar_clock), yes(self.bar_battery), yes(self.bar_tasks), yes(self.shortcuts),
            self.keys[0], self.keys[1], self.keys[2], self.keys[3], self.keys[4], self.keys[5],
            self.lang.code(),
            self.font.as_deref().unwrap_or(""),
            self.favourite.as_deref().unwrap_or(""),
            self.notify.join(", "),
            self.looks.iter().map(look_text).collect::<Vec<_>>().join(" | "),
            self.discord_app,
            yes(self.updates),
            self.active_custom.as_deref().unwrap_or(""),
            yes(self.github),
            yes(self.github_checks),
            yes(self.github_review_requests),
            yes(self.github_reviews),
            yes(self.github_merges),
        )
    }
}

fn strip_bom(text: &str) -> &str {
    text.trim_start_matches('\u{feff}')
}

/// The file that `path` leads to when it is a link, as in a folder of dotfiles.
fn linked(path: &Path) -> Option<PathBuf> {
    fs::read_link(path).ok()?;
    fs::canonicalize(path).ok()
}

/// Watches the folder of the file behind a link too, as edits there do not show
/// in the folder of the link.
fn watch_linked(watcher: &impl DirWatch, target: &Path, real: &mut Option<PathBuf>, kept: &[&Path]) {
    let now = linked(target);
    if now == *real { return; }
    let folder = |file: &Option<PathBuf>| {
        file.as_deref().and_then(Path::parent).filter(|f| !kept.iter().any(|k| path_eq(k, f))).map(Path::to_path_buf)
    };
    let (old, new) = (folder(real), folder(&now));
    if old != new {
        if let Some(old) = old {
            watcher.unwatch_dir(&old);
        }
        if let Some(Err(err)) = new.map(|new| watcher.watch_dir(&new)) {
            eprintln!("skylight: could not watch the file behind settings.txt: {err}");
        }
    }
    *real = now;
}

fn temp_path(path: &Path, seq: u64) -> PathBuf {
    let name = path.file_name().and_then(OsStr::to_str).unwrap_or("settings.txt");
    path.with_file_name(format!("{name}.{}.{seq}.tmp", std::process::id()))
}

fn path_eq(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

fn is_relevant_event(
    event: &notify::Event, raw_parent: &Path, canon_parent: &Path, target_name: &OsStr,
) -> bool {
    if event.need_rescan() {
        return true;
    }
    let matches_target = |p: &Path| {
        let name_ok = p.file_name().is_some_and(|n| {
            #[cfg(windows)]
            {
                n.to_string_lossy().eq_ignore_ascii_case(&target_name.to_string_lossy())
            }
            #[cfg(not(windows))]
            {
                n == target_name
            }
        });
        let parent_ok = p.parent().is_some_and(|par| path_eq(par, raw_parent) || path_eq(par, canon_parent));
        name_ok && parent_ok
    };
    match event.kind {
        EventKind::Create(_) => event.paths.iter().any(|p| matches_target(p)),
        // Ignore the old side of a rename away (e.g. rotating to a backup).
        EventKind::Modify(ModifyKind::Name(RenameMode::From)) => false,
        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
            event.paths.last().is_some_and(|p| matches_target(p))
        }
        EventKind::Modify(_) => event.paths.iter().any(|p| matches_target(p)),
        EventKind::Any => event.paths.is_empty() || event.paths.iter().any(|p| matches_target(p)),
        EventKind::Access(_) | EventKind::Remove(_) | EventKind::Other => false,
    }
}

fn is_parent_event(
    event: &notify::Event,
    grandparent: &Path,
    raw_parent: &Path,
    canon_parent: &Path,
    parent_name: &OsStr,
) -> bool {
    if event.need_rescan() {
        return true;
    }
    if !matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)) | EventKind::Any
    ) {
        return false;
    }
    event.paths.iter().any(|p| {
        if path_eq(p, raw_parent) || path_eq(p, canon_parent) {
            return true;
        }
        let name_ok = p.file_name().is_some_and(|n| {
            #[cfg(windows)]
            {
                n.to_string_lossy().eq_ignore_ascii_case(&parent_name.to_string_lossy())
            }
            #[cfg(not(windows))]
            {
                n == parent_name
            }
        });
        let gp_ok = p.parent().is_some_and(|gp| path_eq(gp, grandparent));
        name_ok && gp_ok
    })
}

/// Owns the OS settings-file watcher and its worker thread. Dropping it stops
/// the OS watch and joins the thread cleanly.
pub struct ConfigWatch {
    watcher: Arc<Mutex<Option<notify::RecommendedWatcher>>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for ConfigWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Dropping the OS watcher closes its event sender, waking watch_loop
        // promptly without polling.
        self.watcher.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn watch_at(
    path: PathBuf,
    tracker: Arc<SaveTracker>,
    on_change: impl FnMut(String, u64) + Send + 'static,
) -> Result<ConfigWatch, String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| "settings path has no parent directory".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("could not create settings directory: {e}"))?;
    spawn_watcher(path, tracker, on_change)
}

/// Starts watching `path`'s parent directory on a dedicated thread and invokes
/// `on_change(text, seen_gen)` after a settled external update. Also watches
/// the grandparent directory non-recursively (best effort) so removing and
/// recreating the parent directory re-attaches automatically without polling.
fn spawn_watcher(
    path: PathBuf,
    tracker: Arc<SaveTracker>,
    mut on_change: impl FnMut(String, u64) + Send + 'static,
) -> Result<ConfigWatch, String> {
    let raw_parent = path
        .parent()
        .ok_or_else(|| "settings path has no parent directory".to_owned())?
        .to_path_buf();
    let canon_parent = fs::canonicalize(&raw_parent).unwrap_or_else(|_| raw_parent.clone());
    let target_name = path
        .file_name()
        .ok_or_else(|| "settings path has no file name".to_owned())?
        .to_os_string();
    let (send, receive) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(send)
        .map_err(|e| format!("could not start filesystem watcher: {e}"))?;
    watcher
        .watch(&canon_parent, RecursiveMode::NonRecursive)
        .map_err(|e| format!("could not watch settings directory: {e}"))?;
    // Best-effort watch on the grandparent directory so removing and recreating
    // `Skylight/` is detected via OS notifications instead of polling.
    let parent_watch = canon_parent.parent().and_then(|gp| {
        let parent_name = canon_parent.file_name()?.to_os_string();
        watcher.watch(gp, RecursiveMode::NonRecursive).ok()?;
        Some((gp.to_path_buf(), parent_name))
    });
    let watcher = Arc::new(Mutex::new(Some(watcher)));
    let thread_watcher = Arc::clone(&watcher);
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let thread = thread::Builder::new()
        .name("skylight-config-watch".into())
        .spawn(move || {
            watch_loop(
                receive,
                &path,
                &raw_parent,
                canon_parent,
                &target_name,
                parent_watch.as_ref().map(|(gp, name)| (gp.as_path(), name.as_os_str())),
                thread_watcher.as_ref(),
                &tracker,
                &thread_stop,
                SETTLE,
                MAX_SETTLE,
                &mut on_change,
            );
        })
        .map_err(|e| {
            watcher.lock().unwrap_or_else(|e| e.into_inner()).take();
            format!("could not spawn watcher thread: {e}")
        })?;
    Ok(ConfigWatch { watcher, stop, thread: Some(thread) })
}

trait DirWatch {
    fn watch_dir(&self, path: &Path) -> notify::Result<()>;
    fn unwatch_dir(&self, path: &Path);
}

impl DirWatch for Mutex<Option<notify::RecommendedWatcher>> {
    fn watch_dir(&self, path: &Path) -> notify::Result<()> {
        let mut guard = self.lock().unwrap_or_else(|e| e.into_inner());
        let Some(w) = guard.as_mut() else {
            return Err(notify::Error::generic("watcher stopped"));
        };
        w.watch(path, RecursiveMode::NonRecursive)
    }

    fn unwatch_dir(&self, path: &Path) {
        if let Some(w) = self.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = w.unwatch(path);
        }
    }
}

fn try_reattach(
    watcher: &impl DirWatch,
    raw_parent: &Path,
    attached_parent: &mut PathBuf,
    parent_attached: &mut bool,
    force: bool,
) -> bool {
    if !raw_parent.is_dir() || (*parent_attached && !force) {
        return false;
    }
    let new_canon = fs::canonicalize(raw_parent).unwrap_or_else(|_| raw_parent.to_path_buf());
    match watcher.watch_dir(&new_canon) {
        Ok(()) => {
            *attached_parent = new_canon;
            *parent_attached = true;
            true
        }
        Err(err) => {
            *parent_attached = false;
            eprintln!("skylight: could not re-watch settings directory: {err}");
            false
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn watch_loop(
    receive: mpsc::Receiver<notify::Result<notify::Event>>,
    target: &Path,
    raw_parent: &Path,
    initial_canon_parent: PathBuf,
    target_name: &OsStr,
    parent_watch: Option<(&Path, &OsStr)>,
    watcher: &impl DirWatch,
    tracker: &SaveTracker,
    stop: &AtomicBool,
    settle: Duration,
    max_settle: Duration,
    on_change: &mut impl FnMut(String, u64),
) {
    let mut attached_parent = initial_canon_parent;
    let mut parent_attached = true;
    let mut real = None;
    let grandparent = parent_watch.map_or(raw_parent, |(gp, _)| gp);
    watch_linked(watcher, target, &mut real, &[&attached_parent, grandparent]);
    let relevant = |event: &notify::Event, attached: &Path, real: &Option<PathBuf>| {
        is_relevant_event(event, raw_parent, attached, target_name)
            || real.as_deref().and_then(|r| Some((r.parent()?, r.file_name()?)))
                .is_some_and(|(folder, name)| is_relevant_event(event, folder, folder, name))
    };
    while let Ok(result) = receive.recv() {
        if stop.load(Ordering::Acquire) { return; }
        let target_changed = match result {
            Ok(event) => {
                let parent_changed = parent_watch.is_some_and(|(gp, name)| {
                    is_parent_event(&event, gp, raw_parent, &attached_parent, name)
                });
                let mut target_changed = relevant(&event, &attached_parent, &real);
                if parent_changed {
                    let needs_reattach = matches!(
                        event.kind,
                        EventKind::Remove(_)
                            | EventKind::Create(_)
                            | EventKind::Modify(ModifyKind::Name(_))
                            | EventKind::Any
                    );
                    if needs_reattach || event.need_rescan() {
                        watcher.unwatch_dir(&attached_parent);
                        parent_attached = false;
                    }
                    if try_reattach(watcher, raw_parent, &mut attached_parent, &mut parent_attached, event.need_rescan()) {
                        target_changed = true;
                    }
                } else if !parent_attached
                    && try_reattach(watcher, raw_parent, &mut attached_parent, &mut parent_attached, false)
                {
                    target_changed = true;
                }
                target_changed
            }
            Err(_) => {
                // Retry reattachment on watcher error events while detached,
                // then fall through to the normal settle window before reading.
                if !parent_attached
                    && try_reattach(watcher, raw_parent, &mut attached_parent, &mut parent_attached, false)
                {
                    true
                } else {
                    continue;
                }
            }
        };
        if !target_changed {
            continue;
        }
        // Editors often write in several chunks. Wait for relevant events to
        // settle, without letting unrelated directory noise break early or
        // starve the reload, and without polling while idle.
        let max_deadline = Instant::now() + max_settle;
        let mut deadline = (Instant::now() + settle).min(max_deadline);
        loop {
            if stop.load(Ordering::Acquire) { return; }
            let wait = deadline.saturating_duration_since(Instant::now());
            if wait.is_zero() { break; }
            match receive.recv_timeout(wait) {
                Ok(Ok(next)) if relevant(&next, &attached_parent, &real) => {
                    deadline = (Instant::now() + settle).min(max_deadline);
                }
                Ok(Ok(next))
                    if parent_watch.is_some_and(|(gp, name)| {
                        is_parent_event(&next, gp, raw_parent, &attached_parent, name)
                    }) =>
                {
                    let needs_reattach = matches!(
                        next.kind,
                        EventKind::Remove(_)
                            | EventKind::Create(_)
                            | EventKind::Modify(ModifyKind::Name(_))
                            | EventKind::Any
                    );
                    if needs_reattach || next.need_rescan() {
                        watcher.unwatch_dir(&attached_parent);
                        parent_attached = false;
                    }
                    if try_reattach(watcher, raw_parent, &mut attached_parent, &mut parent_attached, next.need_rescan()) {
                        deadline = (Instant::now() + settle).min(max_deadline);
                    }
                }
                Ok(Ok(_)) | Ok(Err(_)) => {
                    if !parent_attached
                        && try_reattach(watcher, raw_parent, &mut attached_parent, &mut parent_attached, false)
                    {
                        deadline = (Instant::now() + settle).min(max_deadline);
                    }
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        if stop.load(Ordering::Acquire) { return; }
        // It may be a link now, or lead somewhere else.
        watch_linked(watcher, target, &mut real, &[&attached_parent, grandparent]);
        let seen_gen = tracker.generation();
        let Ok(text) = fs::read_to_string(target) else { continue };
        if tracker.should_ignore(seen_gen, &text) { continue; }
        if stop.load(Ordering::Acquire) { return; }
        on_change(text, seen_gen);
    }
}

fn values(text: &str) -> std::collections::HashMap<&str, &str> {
    strip_bom(text).lines().filter_map(|line| {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') { return None; }
        let (key, value) = line.split_once('=')?;
        Some((key.trim(), value.trim()))
    }).collect()
}

/// Shape, colour and name of a device, such as `stem white My earbuds`.
fn look(text: &str) -> Option<(String, (Thing, Tone))> {
    let mut words = text.trim().splitn(3, ' ');
    let shape = words.next()?;
    let thing = SHAPES.iter().find(|s| s.0 == shape)?.1;
    let tone = words.next()?;
    let tone = Tone::ALL.into_iter().find(|t| format!("{t:?}").eq_ignore_ascii_case(tone))?;
    Some((words.next().filter(|n| !n.is_empty())?.into(), (thing, tone)))
}

const SHAPES: [(&str, Thing); 5] = [
    ("stem", Thing::Buds(Buds::Stem)), ("round", Thing::Buds(Buds::Round)), ("sport", Thing::Buds(Buds::Hook)),
    ("headphones", Thing::Headphones), ("headset", Thing::Headset),
];

fn look_text((name, (thing, tone)): &(String, (Thing, Tone))) -> String {
    let shape = SHAPES.iter().find(|s| s.1 == *thing).map_or("round", |s| s.0);
    format!("{shape} {} {}", format!("{tone:?}").to_lowercase(), name.replace(['|', '\n', '\r'], " ").trim())
}

/// What the shelf is called in the file. Before it was there on Linux and macOS,
/// "no" was written for it there without anyone choosing that.
const SHELF: &str = if cfg!(windows) { "shelf" } else { "shelf_opens" };

fn valid_value(key: &str, value: &str) -> bool {
    const BOOLS: &[&str] = &[
        "theme_snow", "theme_tree", "cover_colours", "cover_tint", "notch", "notch_split", "split_long", "show_in_fullscreen", "stretchy", "swipe_moves_one",
        "top_edge", "alerts_while_hidden", "power_alerts", "bluetooth_alerts", "lock_key_alerts", "microphone_alerts", "keyboard_language_alerts", "volume_and_brightness_alerts", "hide_when_idle", "wide", "lyrics", "lyrics_beside",
        "replies", "ai_steps", "ai_step_files", "private", "connect_ai_tool", "logged_ai_tool", "third_ai_tool", "third_ai_tool_commands", "fourth_ai_tool", "fifth_ai_tool", "fifth_ai_tool_commands", "sixth_ai_tool", "sixth_ai_tool_commands", "usage",
        "start_with_windows", "usage_percent", "calls", "voice_chat_offered", "pause_music_on_break", "focus_on_island",
        "todo_on_island", "calendar_on_island", "todo_beside_calendar", "clipboard_on_island", "clipboard_save_pinned", SHELF, "shelf_copied_files", "shelf_website_icons", "shelf_from_phone", "launcher_on_island", "plugin_updates", "plugins_update_themselves", "bar_ai", "bar_date", "bar_clock", "bar_battery", "bar_tasks", "shortcuts", "look_for_updates", "pet_visits", "pet_after_ai", "pet_after_notifications",
        "todo_on_island", "bar_ai", "bar_date", "bar_clock", "bar_battery", "bar_tasks", "shortcuts",
        "github_alerts", "github_checks", "github_review_requests", "github_reviews", "github_merges",
    ];
    if BOOLS.contains(&key) { return matches!(value, "yes" | "true" | "on" | "1" | "no" | "false" | "off" | "0"); }
    match key {
        "theme" => matches!(value, "solid" | "glass" | "picture"),
        "theme_colour" | "theme_line_colour" => unhex(value).is_some(),
        "theme_cover" | "theme_blur" | "theme_vivid" | "theme_edge" | "theme_shine" | "theme_corners" | "theme_line_width" => value.parse::<u32>().is_ok(),
        "theme_corner_style" => corner(value).is_some(),
        "theme_corners_before" => value.is_empty() || value.split_once(' ').is_some_and(|(style, size)| corner(style).is_some() && size.parse::<u32>().is_ok()),
        "theme_kit" => value.is_empty() || Kit::ALL.into_iter().any(|kit| kit_name(kit) == value),
        "auto_hide" => matches!(value, "off" | "apps" | "always"),
        "animations" => matches!(value, "windows" | "on" | "off"),
        "low_battery" | "settings_black" | "pet_minutes" | "focus_minutes" | "break_minutes" => value.parse::<u32>().is_ok(),
        "cover_tint_strength" => value.trim().parse::<i64>().is_ok(),
        "memory" => matches!(value, "off" | "open" | "bar"),
        "pet" => matches!(value, "no" | "off") || Animal::named(value).is_some(),
        "language" => crate::i18n::valid_code(value),
        "discord_app" => value.is_empty() || discord_id(value).is_some(),
        _ => match slot(key) {
            Some((_, "_place")) => value.split_whitespace().count() == 3 && value.split_whitespace().all(|v| v.parse::<u32>().is_ok()),
            Some((_, "")) => true,
            _ => true,
        },
    }
}

/// `latest` with what changed from `before` to `own`. Everything else in it
/// stays, also lines that make no sense.
fn merge_changes(before: &str, own: &str, latest: &str) -> String {
    if strip_bom(latest).trim().is_empty() {
        return own.to_owned();
    }
    let mut lines = strip_bom(latest).lines().map(str::to_owned).collect::<Vec<_>>();
    let old = values(before);
    for line in strip_bom(own).lines().filter(|line| {
        let trimmed = line.trim_start();
        !trimmed.is_empty() && !trimmed.starts_with('#')
    }) {
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim();
        if old.get(key).is_some_and(|old| *old == value.trim()) { continue; }
        let matches: Vec<usize> = lines.iter().enumerate().filter_map(|(i, candidate)| {
            let trimmed = candidate.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') { return None; }
            candidate.split_once('=').is_some_and(|(k, _)| k.trim() == key).then_some(i)
        }).collect();
        if let Some(&last) = matches.last() {
            lines[last] = line.to_owned();
            // Remove earlier duplicates for this changed key so parse_over's
            // last-wins rule always reflects the new value cleanly.
            for &earlier in matches[..matches.len() - 1].iter().rev() {
                lines.remove(earlier);
            }
        } else {
            lines.push(line.to_owned());
        }
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip() {
        let c = Config {
            theme: Theme {
                back: Back::Picture, tint: [1, 2, 3], blur: 9, line: [250, 9, 7], pen: 3, snow: true, tree: true, ribbon: true, angel: true, corner: Corner::Backslash, round: 8,
                kept: Some((Corner::Cut, 31)), kit: Some(Kit::Spider),
                pictures: [Some("C:\\a b\\c.png".into()), None, Some("C:\\d = e.png".into()), Some("/f.png".into()), Some("/g.png".into())],
                spots: [Spot { zoom: 120, across: 1, down: 2 }, Spot { zoom: 300, across: 100, down: 0 }, Spot::default(), Spot { zoom: 101, across: 3, down: 4 }, Spot { zoom: 140, across: 5, down: 6 }],
                ..Default::default()
            },
            active_custom: Some("ct-42".into()),
            cover_colours: true,
            cover_tint: true,
            cover_tint_strength: 55,
            notch: true,
            notch_split: true,
            split_long: true,
            settings_black: 80,
            fullscreen: true,
            stretchy: false,
            single: false,
            hide: Hide::Always,
            edge: false,
            alerts: false,
            motion: Motion::On,
            power: false,
            devices: false,
            locks: cfg!(target_os = "macos"),
            mics: false,
            layouts: cfg!(target_os = "macos"),
            levels: cfg!(target_os = "macos"),
            low: 15,
            memory: Memory::Bar,
            pet: Some(Animal::RedPanda),
            pet_names: vec![(Animal::Owl, "Mr. Hoot: the = 2nd".into()), (Animal::RedPanda, "\u{5c0f}\u{7ea2}".into())],
            visits: false,
            visit_minutes: 90,
            visit_done: true,
            visit_notice: true,
            hide_when_idle: true,
            wide: false,
            lyrics: false,
            lyrics_beside: true,
            replies: false,
            steps: false,
            step_files: false,
            private: true,
            updates: false,
            calls: false,
            numbers: false,
            hooked: false,
            logged: false,
            agent: false,
            commands: true,
            plugged: false,
            cursor: false,
            cursor_commands: true,
            grok: false,
            grok_commands: true,
            usage: false,
            startup: false,
            offered: true,
            focus: 50,
            rest: 10,
            quiet_break: true,
            focus_card: false,
            todo_card: true,
            calendar_card: false,
            todo_beside: false,
            clip_card: true,
            clip_save: true,
            shelf: false,
            shelf_copies: true,
            shelf_icons: false,
            shelf_phone: true,
            phone_folder: "D:\\From = my phone".into(),
            launcher_card: false,
            launcher_pins: vec!["Maker.App_1ab2!App".into(), "{6D8}\\Some App\\a = b.exe".into()],
            plugin_news: false,
            plugin_auto: true,
            plugin_pins: vec!["control".into(), "talk".into()],
            plugin_last: "talk".into(),
            bar_icon: "\u{1f338}".into(),
            bar_ai: false,
            bar_date: true,
            bar_clock: true,
            bar_battery: true,
            bar_tasks: true,
            shortcuts: false,
            keys: ["Win+F5".into(), String::new(), "Ctrl+Alt+P".into(), "Win+C".into(), "Win+K".into(), "Win+U".into()],
            lang: Lang::Code("zh-CN"),
            font: Some("Some Font".into()),
            favourite: Some("Player.exe".into()),
            notify: vec!["Mail".into(), "Team Chat".into()],
            looks: vec![("My buds, left = right".into(), (Thing::Buds(Buds::Hook), Tone::Pink)), ("耳机 Q45".into(), (Thing::Headphones, Tone::Silver))],
            discord_app: "123456789012345678".into(),
            github: true,
            github_checks: false,
            github_review_requests: false,
            github_reviews: true,
            github_merges: false,
        };
        assert_eq!(Config::parse(&c.text()), c);
        assert_eq!(Config::parse(&Config::default().text()), Config::default());
    }

    #[test]
    fn a_custom_themes_picture_is_kept_beside_the_users_own() {
        let mut c = Config::default();
        c.theme.back = Back::Picture;
        c.theme.lent = true;
        c.theme.pictures[0] = Some("/mine.png".into());
        c.theme.pictures[LENT] = Some("/theirs.png".into());
        let read = Config::parse(&c.text());
        assert_eq!(read, c);
        assert_eq!(read.theme.art(), Some(crate::theme::Art::File("/theirs.png".into())));
    }

    #[test]
    fn github_notifications_default_off_and_validate_booleans() {
        let defaults = Config::default();
        assert!(!defaults.github);
        assert!(defaults.github_checks);
        assert!(defaults.github_review_requests);
        assert!(defaults.github_reviews);
        assert!(defaults.github_merges);

        let parsed = Config::parse(
            "github_alerts = yes\ngithub_checks = no\ngithub_review_requests = false\ngithub_reviews = yes\ngithub_merges = 0\n",
        );
        assert!(parsed.github);
        assert_eq!(
            parsed.github_categories(),
            crate::sources::github::Categories {
                checks: false,
                review_requests: false,
                reviews: true,
                merged: false,
            }
        );

        // Invalid boolean value must be rejected by live Config::update.
        assert!(Config::update("github_alerts = maybe\n", &defaults).is_none());
        assert!(Config::update("github_review_requests = nope\n", &defaults).is_none());

        // Persistence round-trip via save_pending_at into a temp directory.
        let dir = std::env::temp_dir().join(format!("skylight-gh-cfg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.txt");
        let tracker = SaveTracker::new();
        let mut saved = Config::default();
        let updated = Config { github: true, github_reviews: false, ..saved.clone() };
        updated.save_pending_at(&mut saved, &path, &tracker).unwrap();
        let loaded = Config::parse(&fs::read_to_string(&path).unwrap());
        assert!(loaded.github);
        assert!(!loaded.github_reviews);
        assert!(loaded.github_checks);
        assert!(loaded.github_review_requests);
        assert!(loaded.github_merges);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_from_an_older_version_keeps_the_old_look() {
        let c = Config::parse("wide = no\nlyrics = no");
        assert_eq!((c.theme, c.notch, c.wide), (Theme::default(), false, false));
        // One that has a picture still shows it, in the middle.
        let c = Config::parse("theme = picture\ntheme_corners = 20\ntheme_picture = /a/b.png");
        assert_eq!((c.theme.art(), c.theme.spot()), (Some(crate::theme::Art::File("/a/b.png".into())), Spot::default()));
        assert_eq!((c.theme.corner, c.theme.round, c.theme.line), (Corner::Round, 20, [255; 3]));
    }

    #[test]
    fn settings_move_over_from_the_old_name_once() {
        let base = std::env::temp_dir().join(format!("skylight-test-move-{}", std::process::id()));
        let (old, new) = (base.join("Dynamic Islet"), base.join("Skylight"));
        let settings = |at: &Path| format!("notch = yes\ntheme_picture = {}\n", at.join("backgrounds").join("a.png").display());
        fs::create_dir_all(old.join("backgrounds")).unwrap();
        fs::write(old.join("backgrounds").join("a.png"), "picture").unwrap();
        fs::write(old.join("settings.txt"), settings(&old)).unwrap();
        take_over(&old, &new).unwrap();
        assert!(!old.exists() && new.join("backgrounds").join("a.png").exists());
        assert_eq!(fs::read_to_string(new.join("settings.txt")).unwrap(), settings(&new));
        // Never over settings that are already there.
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("settings.txt"), "notch = no").unwrap();
        take_over(&old, &new).unwrap();
        assert_eq!(fs::read_to_string(new.join("settings.txt")).unwrap(), settings(&new));
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn only_a_long_number_is_an_app_id() {
        assert_eq!(discord_id(" 1584995111119355997\n"), Some("1584995111119355997".into()));
        for junk in ["", "1234", "123456789012345678901", "15849951111193559a7", "https://discord.com/1584995111119355997"] {
            assert_eq!(discord_id(junk), None, "{junk}");
        }
        assert_eq!(Config::parse("discord_app = hello").discord_app, "");
    }

    #[test]
    fn there_is_no_pet_until_someone_wants_one() {
        for none in ["wide = yes", "pet = no", "pet = dragon"] {
            assert_eq!(Config::parse(none), Config { pet: None, ..Config::parse(none) }, "{none}");
        }
        for pet in Animal::ALL {
            let text = format!("pet = {}", pet.name().to_lowercase());
            assert_eq!(Config::parse(&text).pet, Some(pet));
            assert!(valid_value("pet", pet.name()));
        }
        assert!(valid_value("pet", "no") && !valid_value("pet", "dragon"));
        // It comes by unless told not to.
        assert!(Config::parse("pet = fox").visits && !Config::parse("pet_visits = no").visits);
        // How often is up to the user, within reason, and the rest is off at first.
        let every = |text: &str| Config::parse(text).visit_minutes;
        assert_eq!((every("pet = fox"), every("pet_minutes = 20"), every("pet_minutes = 0"), every("pet_minutes = x")), (45, 20, 5, 45));
        assert!(!Config::default().visit_done && !Config::default().visit_notice);
        assert!(valid_value("pet_minutes", "20") && !valid_value("pet_minutes", "often"));
        assert!(valid_value("pet_visits", "no") && !valid_value("pet_visits", "often"));
    }

    #[test]
    fn each_pet_keeps_its_own_nickname() {
        let mut c = Config::default();
        c.name_pet(Animal::Otter, "  Pebble ");
        c.name_pet(Animal::Fox, "Ru;by\n");
        c.name_pet(Animal::Owl, " ; ");
        assert_eq!((c.nickname(Animal::Otter), c.nickname(Animal::Fox), c.nickname(Animal::Owl)), (Some("Pebble"), Some("Ruby"), None));
        assert!(c.text().contains("pet_names = fox: Ruby; otter: Pebble\n"));
        assert_eq!(Config::parse(&c.text()), c);
        // One with an empty name is just an otter again, also in the file.
        let before = c.text();
        c.name_pet(Animal::Otter, "");
        c.name_pet(Animal::Fox, "");
        assert!(merge_changes(&before, &c.text(), &before).contains("pet_names = \n"));
        c.name_pet(Animal::Cat, &"\u{732b}".repeat(50));
        assert_eq!(c.nickname(Animal::Cat).map(|n| n.chars().count()), Some(NICKNAME));
        assert_eq!(Config::parse("pet_names = dragon: Smaug; fox; bear: ; pig: Truffle").pet_names, [(Animal::Pig, "Truffle".into())]);
    }

    #[test]
    fn ignores_junk() {
        assert_eq!(Config::parse("hello\n=\nunknown = 1\n# lyrics = no"), Config::default());
    }

    #[test]
    fn a_file_cut_off_after_any_line_resets_nothing() {
        let current = Config {
            wide: false, notch: true, focus: 40, discord_app: "123456789012345678".into(), ..Config::default()
        };
        let text = current.text();
        for (end, _) in text.match_indices('\n') {
            if let Some(live) = Config::update(&text[..=end], &current) {
                assert_eq!(live, current, "{}", &text[..=end]);
            }
        }
    }

    #[test]
    fn a_half_written_language_keeps_the_current_one() {
        // English until another is picked, but a file that follows the desktop still does.
        assert_eq!(Config::default().lang, Lang::Code("en"));
        assert_eq!(Config::update("language = system\n", &Config::default()).unwrap().lang, Lang::System);
        let current = Config { lang: Lang::Code("zh-CN"), ..Config::default() };
        assert!(Config::update("language = chi\n", &current).is_none());
        assert_eq!(Config::update("language = english\n", &current).unwrap().lang, Lang::Code("en"));
        assert_eq!(Config::update("language = chinese\n", &current).unwrap().lang, Lang::Code("zh-CN"));
        assert_eq!(Config::update("language = zh-CN\n", &current).unwrap().lang, Lang::Code("zh-CN"));
        assert_eq!(Config::update("language = turkish\n", &current).unwrap().lang, Lang::Code("tr"));
        assert_eq!(Config::update("language = khmer\n", &current).unwrap().lang, Lang::Code("km"));

        let legacy_zh = Config::parse("language = chinese\n");
        assert_eq!(legacy_zh.lang, Lang::Code("zh-CN"));
        let saved_zh = legacy_zh.text();
        assert!(saved_zh.contains("language = chinese\n"), "expected legacy value preserved:\n{saved_zh}");
        assert_eq!(Config::parse(&saved_zh).lang, Lang::Code("zh-CN"));

        let legacy_en = Config::parse("language = english\n");
        assert_eq!(legacy_en.lang, Lang::Code("en"));
        assert!(legacy_en.text().contains("language = english\n"));
    }

    #[test]
    fn external_settings_update_the_live_config_without_resetting_omitted_keys() {
        let current = Config { notch: true, wide: false, ..Config::default() };
        let updated = Config::update("wide = yes\n", &current).unwrap();
        assert!(updated.wide);
        assert!(updated.notch);
    }

    #[test]
    fn malformed_and_partial_lines_reject_the_whole_update() {
        let current = Config::default();
        assert!(Config::update("notch = no\nwide", &current).is_none());
        assert!(Config::update("notch = no\nthis line is half-written", &current).is_none());
        assert!(Config::update("notch = perhaps\n", &current).is_none());
        assert!(Config::update("", &current).is_none());
    }

    #[test]
    fn settings_window_save_keeps_an_external_edit() {
        let before = Config::default();
        let changed = Config { wide: false, ..before.clone() };
        let latest = before.text().replace("theme_snow = no", "theme_snow = yes");
        let merged = merge_changes(&before.text(), &changed.text(), &latest);
        let result = Config::parse(&merged);
        assert!(!result.wide);
        assert!(result.theme.snow);
    }

    #[test]
    fn a_save_goes_through_and_leaves_odd_lines_alone() {
        let dir = temp_dir("odd");
        let target = dir.join("settings.txt");
        let before = Config::default();
        let own = Config { wide: false, ..before.clone() };
        for odd in ["notch = yes\nunfinished\n", "lyrics = Yes\nlow_battery = 25.5\n", "# only a note\n", " \n", ""] {
            fs::write(&target, odd).unwrap();
            own.save_changes_at(&before, &target, &SaveTracker::new()).unwrap();
            let after = fs::read_to_string(&target).unwrap();
            assert!(!Config::parse(&after).wide, "{odd}");
            assert!(after.contains(odd.trim()), "{odd}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_value_that_makes_no_sense_leaves_the_default() {
        assert_eq!(Config::parse("lyrics = Yes\nconnect_ai_tool = maybe\nmemory = some"), Config::default());
    }

    #[test]
    fn own_save_tracker_handles_rapid_saves_delayed_events_and_reverts() {
        let tracker = SaveTracker::new();
        let a = "wide = yes\n";
        let b = "wide = no\n";
        let c = "notch = yes\n";
        let d = "notch = yes\nwide = no\n";

        // Rapid saves A then B: delayed/duplicate OS events for B stay ignored.
        tracker.begin_commit(a);
        tracker.begin_commit(b);
        let gen_b = tracker.generation();
        assert!(tracker.should_ignore(gen_b, b));
        assert!(tracker.should_ignore(gen_b, b));

        // External edit C is delivered and clears B's marker so reverting to B is noticed.
        assert!(!tracker.should_ignore(gen_b, c));
        assert!(!tracker.should_ignore(gen_b, b));

        // Concurrent save D starting after seen_gen keeps D's marker intact.
        tracker.begin_commit(b);
        let seen_gen = tracker.generation();
        tracker.begin_commit(d);
        assert!(!tracker.should_ignore(seen_gen, c));
        assert!(tracker.should_ignore(tracker.generation(), d));
    }

    #[test]
    fn update_handles_blank_lines_bom_crlf_tabs_and_rejects_empty_keys() {
        let current = Config::default();
        let text = "\u{feff}# header = ignored\r\n\r\nwide = no\r\n\r\ntheme_picture_place = 120\t25\t75\r\nfuture_key = 42\r\n\r\n";
        let updated = Config::update(text, &current).unwrap();
        assert!(!updated.wide);
        assert_eq!(updated.theme.spots[0], Spot { zoom: 120, across: 25, down: 75 });
        assert!(Config::update("# only = a comment\n\n", &current).is_none());
        assert!(Config::update("= value\n", &current).is_none());
        assert!(Config::update("   = value\n", &current).is_none());
        assert!(Config::update("wide = no\n\n= oops\n", &current).is_none());
    }

    #[test]
    fn merge_changes_updates_duplicate_keys_and_preserves_unknown_keys_and_comments() {
        let before = Config::default();
        let changed = Config { wide: false, ..before.clone() };
        let latest = "\u{feff}# my note\n\nwide = no\nwide = yes\ntheme_snow = yes\nfuture_key = keep\n";
        let merged = merge_changes(&before.text(), &changed.text(), latest);
        assert!(!Config::parse(&merged).wide);
        assert!(Config::parse(&merged).theme.snow);
        assert!(merged.contains("# my note"));
        assert!(merged.contains("future_key = keep"));
        assert_eq!(merged.matches("wide =").count(), 1);
    }

    #[test]
    fn event_filter_handles_rename_directions_rescan_and_nested_paths() {
        let dir = Path::new("/tmp/skylight-filter");
        let target = dir.join("settings.txt");
        let name = OsStr::new("settings.txt");
        let ev = |kind, paths: Vec<PathBuf>| notify::Event { kind, paths, attrs: Default::default() };

        assert!(is_relevant_event(&ev(EventKind::Create(notify::event::CreateKind::File), vec![target.clone()]), dir, dir, name));
        assert!(is_relevant_event(&ev(EventKind::Modify(ModifyKind::Data(notify::event::DataChange::Content)), vec![target.clone()]), dir, dir, name));
        assert!(is_relevant_event(&ev(EventKind::Modify(ModifyKind::Name(RenameMode::To)), vec![target.clone()]), dir, dir, name));
        assert!(is_relevant_event(&ev(EventKind::Modify(ModifyKind::Name(RenameMode::Any)), vec![target.clone()]), dir, dir, name));
        assert!(is_relevant_event(&ev(EventKind::Modify(ModifyKind::Name(RenameMode::Both)), vec![dir.join("tmp"), target.clone()]), dir, dir, name));

        // Renaming settings.txt away to backup must not trigger a reload.
        assert!(!is_relevant_event(&ev(EventKind::Modify(ModifyKind::Name(RenameMode::From)), vec![target.clone()]), dir, dir, name));
        assert!(!is_relevant_event(&ev(EventKind::Modify(ModifyKind::Name(RenameMode::Both)), vec![target.clone(), dir.join("settings.txt.bak")]), dir, dir, name));
        assert!(!is_relevant_event(&ev(EventKind::Access(notify::event::AccessKind::Any), vec![target.clone()]), dir, dir, name));
        assert!(!is_relevant_event(&ev(EventKind::Remove(notify::event::RemoveKind::File), vec![target.clone()]), dir, dir, name));
        assert!(!is_relevant_event(&ev(EventKind::Modify(ModifyKind::Any), vec![dir.join("backgrounds").join("settings.txt")]), dir, dir, name));

        // Rescan events (e.g. inotify queue overflow) always trigger a safe re-read.
        let rescan = notify::Event::new(EventKind::Other).set_flag(notify::event::Flag::Rescan);
        assert!(is_relevant_event(&rescan, dir, dir, name));
    }

    fn temp_dir(label: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "skylight-cfg-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn atomic_write_replaces_existing_file_and_rolls_back_on_failure() {
        let dir = temp_dir("atomic");
        let target = dir.join("settings.txt");
        let tracker = SaveTracker::new();

        Config::write_with_tracker(&target, "wide = yes\n", &tracker).unwrap();
        Config::write_with_tracker(&target, "wide = no\n", &tracker).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "wide = no\n");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        // Replacing a directory with a file fails; temp file must be cleaned up and marker rolled back.
        let blocked = dir.join("blocked");
        fs::create_dir(&blocked).unwrap();
        assert!(Config::write_with_tracker(&blocked, "notch = yes\n", &tracker).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        assert_eq!(tracker.state().last_saved.as_deref(), Some("wide = no\n"));

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn save_changes_merges_external_edits_and_returns_updated_config() {
        let dir = temp_dir("merge");
        let target = dir.join("settings.txt");
        let tracker = SaveTracker::new();
        let before = Config::default();
        fs::write(&target, before.text().replace("theme_snow = no", "theme_snow = yes")).unwrap();

        let own = Config { wide: false, ..before.clone() };
        let merged = own.save_changes_at(&before, &target, &tracker).unwrap().unwrap();
        assert!(merged.theme.snow);
        assert!(!merged.wide);

        let disk = Config::parse(&fs::read_to_string(&target).unwrap());
        assert!(disk.theme.snow);
        assert!(!disk.wide);

        // No leftover temp files.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn concurrent_saves_stay_valid_without_temp_leaks() {
        let dir = temp_dir("concurrent");
        let target = dir.join("settings.txt");
        let tracker = Arc::new(SaveTracker::new());
        let base = Config::default();
        fs::write(&target, base.text()).unwrap();

        let t1 = {
            let (target, tracker, base) = (target.clone(), Arc::clone(&tracker), base.clone());
            thread::spawn(move || {
                for i in 0..15 {
                    let next = Config { notch: i % 2 == 0, ..base.clone() };
                    next.save_changes_at(&base, &target, &tracker).unwrap();
                }
            })
        };
        let t2 = {
            let (target, tracker, base) = (target.clone(), Arc::clone(&tracker), base.clone());
            thread::spawn(move || {
                for i in 0..15 {
                    let next = Config { wide: i % 2 == 1, ..base.clone() };
                    next.save_changes_at(&base, &target, &tracker).unwrap();
                }
            })
        };
        t1.join().unwrap();
        t2.join().unwrap();

        let final_text = fs::read_to_string(&target).unwrap();
        let final_cfg = Config::update(&final_text, &base).unwrap();
        // Both threads finish on i = 14: notch = true, wide = false.
        assert!(final_cfg.notch);
        assert!(!final_cfg.wide);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rollback_does_not_resurrect_marker_after_external_observation() {
        let tracker = SaveTracker::new();
        let a = "wide = yes\n";
        let b = "wide = no\n";
        let c = "notch = yes\n";

        let _ = tracker.begin_commit(a);
        let (gen_b, prev) = tracker.begin_commit(b);
        // Simulate watcher observing external edit C between failed rename and rollback.
        assert!(!tracker.should_ignore(gen_b, c));
        tracker.rollback(gen_b, b, prev);
        // A later manual revert to A must not be swallowed.
        assert!(!tracker.should_ignore(gen_b, a));
    }

    #[test]
    fn save_changes_retries_on_external_conflict_and_errors_when_persistent() {
        let dir = temp_dir("conflict");
        let target = dir.join("settings.txt");
        let tracker = SaveTracker::new();
        let before = Config::default();
        let own = Config { wide: false, ..before.clone() };
        fs::write(&target, before.text()).unwrap();

        // Inject one conflicting external edit between merge read and rename.
        let mut injected = false;
        let target_hook = target.clone();
        let ext_text = before.text().replace("theme_snow = no", "theme_snow = yes");
        let merged = own
            .save_changes_with_hook(&before, &target, &tracker, || {
                if !injected {
                    injected = true;
                    fs::write(&target_hook, &ext_text).unwrap();
                }
            })
            .unwrap()
            .unwrap();
        assert!(merged.theme.snow);
        assert!(!merged.wide);
        let disk = Config::parse(&fs::read_to_string(&target).unwrap());
        assert!(disk.theme.snow);
        assert!(!disk.wide);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        // Persistent conflicts must fail instead of overwriting the external edit.
        let mut attempt = 0u32;
        let target_hook = target.clone();
        let base_text = before.text();
        let err = own
            .save_changes_with_hook(&before, &target, &tracker, || {
                attempt += 1;
                let updated = base_text.replace("low_battery = 20", &format!("low_battery = {}", 20 + attempt));
                fs::write(&target_hook, updated).unwrap();
            })
            .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::WouldBlock);
        let final_disk = Config::parse(&fs::read_to_string(&target).unwrap());
        assert_eq!(final_disk.low, 20 + attempt);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn settle_loop_ignores_unrelated_noise_without_breaking_or_starving() {
        let dir = temp_dir("settle");
        let target = dir.join("settings.txt");
        fs::write(&target, "wide = no\n").unwrap();
        let tracker = Arc::new(SaveTracker::new());
        let (send, receive) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let target_clone = target.clone();
        let dir_clone = dir.clone();
        let tracker_clone = Arc::clone(&tracker);
        let stop = Arc::new(AtomicBool::new(false));
        let handle = thread::spawn({
            let stop = Arc::clone(&stop);
            move || {
                let mut emit = |text: String, seen_gen: u64| {
                    let _ = done_tx.send((text, seen_gen));
                };
                let watcher: Mutex<Option<notify::RecommendedWatcher>> = Mutex::new(None);
                watch_loop(
                    receive,
                    &target_clone,
                    &dir_clone,
                    dir_clone.clone(),
                    OsStr::new("settings.txt"),
                    None,
                    &watcher,
                    &tracker_clone,
                    &stop,
                    Duration::from_millis(60),
                    Duration::from_millis(150),
                    &mut emit,
                );
            }
        });

        send.send(Ok(notify::Event::new(EventKind::Modify(ModifyKind::Any)).add_path(target.clone()))).unwrap();
        // Continuously send unrelated noise and transient errors; max_settle must
        // still fire instead of starving indefinitely.
        let noise_stop = Arc::new(AtomicBool::new(false));
        let noise_thread = thread::spawn({
            let send = send.clone();
            let noise_path = dir.join("usage.json");
            let noise_stop = Arc::clone(&noise_stop);
            move || {
                while !noise_stop.load(Ordering::Acquire) {
                    let noise = notify::Event::new(EventKind::Modify(ModifyKind::Any)).add_path(noise_path.clone());
                    if send.send(Ok(noise)).is_err() { break; }
                    let _ = send.send(Err(notify::Error::generic("transient")));
                    thread::sleep(Duration::from_millis(10));
                }
            }
        });

        let (text, _) = done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(text, "wide = no\n");

        noise_stop.store(true, Ordering::Release);
        drop(send);
        noise_thread.join().unwrap();
        handle.join().unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn watcher_reports_external_edits_and_skips_own_rapid_saves() {
        let dir = temp_dir("watch");
        let target = dir.join("settings.txt");
        let tracker = Arc::new(SaveTracker::new());
        let base = Config::default();
        fs::write(&target, base.text()).unwrap();

        let (seen_tx, seen_rx) = mpsc::channel();
        let watch = watch_at(target.clone(), Arc::clone(&tracker), move |text, _| {
            let _ = seen_tx.send(text);
        }).unwrap();

        // An isolated app save must stay silent past the settle window.
        let first = Config { notch: true, ..base.clone() };
        first.save_changes_at(&base, &target, &tracker).unwrap();
        assert!(seen_rx.recv_timeout(SETTLE + Duration::from_millis(200)).is_err());

        // Rapid app save followed immediately by an external atomic replace must
        // deliver the external edit as the first event observed.
        let second = Config { wide: false, ..first.clone() };
        second.save_changes_at(&first, &target, &tracker).unwrap();
        let external_tmp = dir.join("editor.tmp");
        let external_text = second.text().replace("theme_snow = no", "theme_snow = yes");
        fs::write(&external_tmp, &external_text).unwrap();
        fs::rename(&external_tmp, &target).unwrap();

        let received = seen_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let parsed = Config::update(&received, &second).unwrap();
        assert!(parsed.theme.snow);
        assert!(parsed.notch);
        assert!(!parsed.wide);

        // An external in-place edit must also be delivered.
        fs::write(&target, external_text.replace("theme_snow = yes", "theme_snow = no")).unwrap();
        let received2 = seen_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let parsed2 = Config::update(&received2, &parsed).unwrap();
        assert!(!parsed2.theme.snow);

        // Malformed write must leave active settings untouched.
        fs::write(&target, "theme_snow = yes\nunfinished").unwrap();
        let broken = seen_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(Config::update(&broken, &parsed2).is_none());

        // Invalid UTF-8 bytes must be ignored without stopping the watcher, and a
        // subsequent valid edit must still be delivered.
        fs::write(&target, [0xff, 0xfe, 0xfd]).unwrap();
        assert!(seen_rx.recv_timeout(SETTLE + Duration::from_millis(200)).is_err());
        fs::write(&target, external_text.replace("theme_snow = no", "theme_snow = yes")).unwrap();
        let recovered = seen_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(Config::update(&recovered, &parsed2).unwrap().theme.snow);

        drop(watch);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A link from one folder to a file in another. None where the system does
    /// not let this user make links, as on Windows without developer mode.
    fn link(label: &str) -> Option<(PathBuf, PathBuf, PathBuf)> {
        let base = temp_dir(label);
        let (dots, own) = (base.join("dotfiles"), base.join("own"));
        fs::create_dir_all(&dots).unwrap();
        fs::create_dir_all(&own).unwrap();
        let (real, link) = (dots.join("skylight.conf"), own.join("settings.txt"));
        fs::write(&real, Config::default().text()).unwrap();
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&real, &link);
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(&real, &link);
        if made.is_err() {
            eprintln!("skipped: links cannot be made here");
            fs::remove_dir_all(&base).unwrap();
            return None;
        }
        Some((base, real, link))
    }

    #[test]
    fn saving_through_a_link_keeps_the_link() {
        let Some((base, real, link)) = link("link-save") else { return };
        let before = Config::default();
        let own = Config { wide: false, ..before.clone() };
        own.save_changes_at(&before, &link, &SaveTracker::new()).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert!(!Config::parse(&fs::read_to_string(&real).unwrap()).wide);
        assert_eq!(fs::read_dir(real.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn an_edit_of_the_file_behind_a_link_is_seen() {
        let Some((base, real, link)) = link("link-watch") else { return };
        let (send, seen) = mpsc::channel();
        let watch = watch_at(link, Arc::new(SaveTracker::new()), move |text, _| { let _ = send.send(text); }).unwrap();
        // The thread starts looking behind the link a moment later.
        thread::sleep(Duration::from_millis(300));
        fs::write(&real, Config { wide: false, ..Config::default() }.text()).unwrap();
        // macOS can also tell of the link being made, just before the watch.
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            let text = seen.recv_timeout(until.saturating_duration_since(Instant::now())).unwrap();
            if !Config::update(&text, &Config::default()).unwrap().wide { break; }
        }
        drop(watch);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn config_watch_stays_alive_until_dropped_and_stops_cleanly() {
        let base = temp_dir("lifecycle");
        let nested = base.join("Skylight");
        let target = nested.join("settings.txt");
        let tracker = Arc::new(SaveTracker::new());

        let (seen_tx, seen_rx) = mpsc::channel();
        // watch_at creates the missing parent directory and returns the live owner.
        let watch = watch_at(target.clone(), Arc::clone(&tracker), move |text, _| {
            let _ = seen_tx.send(text);
        }).unwrap();
        assert!(nested.is_dir());
        assert!(watch.thread.as_ref().is_some_and(|t| !t.is_finished()));

        // Verify the watcher stays active after watch_at returned.
        fs::write(&target, "wide = no\n").unwrap();
        let first = seen_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(first, "wide = no\n");

        // Dropping ConfigWatch must stop the OS watch and join the worker thread.
        let stopped_flag = Arc::clone(&watch.stop);
        let start = Instant::now();
        drop(watch);
        assert!(stopped_flag.load(Ordering::Acquire));
        assert!(start.elapsed() < Duration::from_secs(2));

        // Subsequent edits after shutdown must not deliver events.
        fs::write(&target, "wide = yes\n").unwrap();
        assert!(seen_rx.recv_timeout(Duration::from_millis(250)).is_err());

        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn config_watch_returns_error_when_parent_cannot_be_created() {
        let dir = temp_dir("init-fail");
        let blocker = dir.join("not-a-dir");
        fs::write(&blocker, "file").unwrap();
        let tracker = Arc::new(SaveTracker::new());
        let err = match watch_at(blocker.join("settings.txt"), tracker, |_, _| {}) {
            Ok(_) => panic!("expected watcher initialization to fail"),
            Err(err) => err,
        };
        assert!(!err.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn failed_save_followed_by_successful_different_setting_preserves_both() {
        let dir = temp_dir("failed-save-recovery");
        let target = dir.join("settings.txt");
        let tracker = SaveTracker::new();
        let initial = Config::default();
        fs::write(&target, initial.text()).unwrap();

        // Phase 1: change A, force save failure without altering settings.txt,
        // restore write access, change B, save successfully -> both A and B persist.
        let mut saved = initial.clone();
        let mut live = initial.clone();
        live.notch = true;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let orig_mode = fs::metadata(&dir).unwrap().permissions().mode();
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
            let err = live.save_pending_at(&mut saved, &target, &tracker);
            fs::set_permissions(&dir, fs::Permissions::from_mode(orig_mode)).unwrap();
            assert!(err.is_err());
            assert_eq!(saved, initial);
            assert_eq!(fs::read_to_string(&target).unwrap(), initial.text());
        }
        #[cfg(not(unix))]
        {
            fs::write(&target, [0xff, 0xfe]).unwrap();
            assert!(live.save_pending_at(&mut saved, &target, &tracker).is_err());
            assert_eq!(saved, initial);
            fs::write(&target, initial.text()).unwrap();
        }

        // Now change B and save; pending A must be persisted alongside B.
        live.wide = false;
        assert!(live.save_pending_at(&mut saved, &target, &tracker).unwrap().is_none());
        assert_eq!(saved, live);
        let disk = Config::parse(&fs::read_to_string(&target).unwrap());
        assert!(disk.notch);
        assert!(!disk.wide);

        // Phase 2: unrelated external edit survives recovery of pending A + B.
        let mut saved2 = disk.clone();
        let mut live2 = disk.clone();
        live2.stretchy = false;
        fs::write(&target, [0xff, 0xfe]).unwrap();
        assert!(live2.save_pending_at(&mut saved2, &target, &tracker).is_err());
        assert_eq!(saved2, disk);

        // User fixes the unreadable file and adds an unrelated external edit.
        let external_text = disk.text().replace("theme_snow = no", "theme_snow = yes");
        fs::write(&target, &external_text).unwrap();
        live2.focus = 40;
        let merged = live2.save_pending_at(&mut saved2, &target, &tracker).unwrap().unwrap();
        assert!(!merged.stretchy);
        assert_eq!(merged.focus, 40);
        assert!(merged.theme.snow);
        assert_eq!(saved2, merged);

        let final_disk = Config::parse(&fs::read_to_string(&target).unwrap());
        assert!(!final_disk.stretchy);
        assert_eq!(final_disk.focus, 40);
        assert!(final_disk.theme.snow);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn watcher_recovers_after_parent_directory_is_removed_and_recreated() {
        let base = temp_dir("parent-recreate");
        let parent = base.join("Skylight");
        let target = parent.join("settings.txt");
        let tracker = Arc::new(SaveTracker::new());

        let (seen_tx, seen_rx) = mpsc::channel();
        let watch = watch_at(target.clone(), Arc::clone(&tracker), move |text, _| {
            let _ = seen_tx.send(text);
        }).unwrap();

        fs::write(&target, "wide = yes\n").unwrap();
        assert_eq!(seen_rx.recv_timeout(Duration::from_secs(5)).unwrap(), "wide = yes\n");

        // Remove the entire watched parent directory, recreate it and settings.txt,
        // then modify settings.txt and confirm the watcher re-attached and delivers it.
        fs::remove_dir_all(&parent).unwrap();
        thread::sleep(Duration::from_millis(50));
        fs::create_dir_all(&parent).unwrap();
        fs::write(&target, "wide = no\n").unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut saw_recreated = false;
        while Instant::now() < deadline {
            match seen_rx.recv_timeout(Duration::from_millis(250)) {
                Ok(text) if text == "wide = no\n" => {
                    saw_recreated = true;
                    break;
                }
                Ok(_) | Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        assert!(saw_recreated, "watcher did not observe recreated settings.txt");

        // Modify the recreated file to prove the new directory watch is active.
        fs::write(&target, "notch = yes\n").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut saw_modified = false;
        while Instant::now() < deadline {
            match seen_rx.recv_timeout(Duration::from_millis(250)) {
                Ok(text) if text == "notch = yes\n" => {
                    saw_modified = true;
                    break;
                }
                Ok(_) | Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        assert!(saw_modified, "watcher did not observe edit after parent directory recreation");

        drop(watch);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn watcher_retries_after_transient_reattach_failure() {
        struct FlakyWatch {
            remaining_failures: std::sync::atomic::AtomicUsize,
            watch_calls: std::sync::atomic::AtomicUsize,
            unwatch_calls: std::sync::atomic::AtomicUsize,
        }

        impl DirWatch for FlakyWatch {
            fn watch_dir(&self, _path: &Path) -> notify::Result<()> {
                self.watch_calls.fetch_add(1, Ordering::SeqCst);
                let prev = self.remaining_failures.load(Ordering::SeqCst);
                if prev > 0 {
                    self.remaining_failures.fetch_sub(1, Ordering::SeqCst);
                    return Err(notify::Error::generic("transient attach error"));
                }
                Ok(())
            }

            fn unwatch_dir(&self, _path: &Path) {
                self.unwatch_calls.fetch_add(1, Ordering::SeqCst);
            }
        }

        let base = temp_dir("reattach-retry");
        let parent = base.join("Skylight");
        let target = parent.join("settings.txt");
        fs::create_dir_all(&parent).unwrap();
        fs::write(&target, "wide = no\n").unwrap();

        let (send, receive) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let watcher = Arc::new(FlakyWatch {
            remaining_failures: std::sync::atomic::AtomicUsize::new(1),
            watch_calls: std::sync::atomic::AtomicUsize::new(0),
            unwatch_calls: std::sync::atomic::AtomicUsize::new(0),
        });
        let tracker = Arc::new(SaveTracker::new());
        let stop = Arc::new(AtomicBool::new(false));
        let canon_parent = fs::canonicalize(&parent).unwrap();
        let gp = canon_parent.parent().unwrap().to_path_buf();
        let parent_name = canon_parent.file_name().unwrap().to_os_string();

        let handle = thread::spawn({
            let (target, parent, canon_parent, watcher, tracker, stop) = (
                target.clone(),
                parent.clone(),
                canon_parent.clone(),
                Arc::clone(&watcher),
                Arc::clone(&tracker),
                Arc::clone(&stop),
            );
            move || {
                let mut emit = |text: String, seen_gen: u64| {
                    let _ = done_tx.send((text, seen_gen));
                };
                watch_loop(
                    receive,
                    &target,
                    &parent,
                    canon_parent,
                    OsStr::new("settings.txt"),
                    Some((&gp, parent_name.as_os_str())),
                    watcher.as_ref(),
                    &tracker,
                    &stop,
                    Duration::from_millis(20),
                    Duration::from_millis(60),
                    &mut emit,
                );
            }
        });

        // 1. Parent create event triggers unwatch + first reattach, which fails transiently.
        send.send(Ok(notify::Event::new(EventKind::Create(notify::event::CreateKind::Folder)).add_path(parent.clone()))).unwrap();
        assert!(done_rx.recv_timeout(Duration::from_millis(120)).is_err());
        assert_eq!(watcher.unwatch_calls.load(Ordering::SeqCst), 1);
        assert_eq!(watcher.watch_calls.load(Ordering::SeqCst), 1);

        // 2. A later unrelated filesystem event arrives while detached; watch_loop
        //    must retry reattachment and reconcile settings.txt immediately on success.
        send.send(Ok(notify::Event::new(EventKind::Modify(ModifyKind::Any)).add_path(base.join("other")))).unwrap();
        let (text, _) = done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(text, "wide = no\n");
        assert_eq!(watcher.watch_calls.load(Ordering::SeqCst), 2);

        drop(send);
        handle.join().unwrap();
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn watcher_error_event_reattach_waits_for_settle_window() {
        struct FlakyWatch {
            remaining_failures: std::sync::atomic::AtomicUsize,
            watch_calls: std::sync::atomic::AtomicUsize,
        }

        impl DirWatch for FlakyWatch {
            fn watch_dir(&self, _path: &Path) -> notify::Result<()> {
                self.watch_calls.fetch_add(1, Ordering::SeqCst);
                let prev = self.remaining_failures.load(Ordering::SeqCst);
                if prev > 0 {
                    self.remaining_failures.fetch_sub(1, Ordering::SeqCst);
                    return Err(notify::Error::generic("transient attach error"));
                }
                Ok(())
            }

            fn unwatch_dir(&self, _path: &Path) {}
        }

        let base = temp_dir("err-reattach-settle");
        let parent = base.join("Skylight");
        let target = parent.join("settings.txt");
        fs::create_dir_all(&parent).unwrap();
        fs::write(&target, "wide = yes\nunfinished").unwrap();

        let (send, receive) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let watcher = Arc::new(FlakyWatch {
            remaining_failures: std::sync::atomic::AtomicUsize::new(1),
            watch_calls: std::sync::atomic::AtomicUsize::new(0),
        });
        let tracker = Arc::new(SaveTracker::new());
        let stop = Arc::new(AtomicBool::new(false));
        let canon_parent = fs::canonicalize(&parent).unwrap();
        let gp = canon_parent.parent().unwrap().to_path_buf();
        let parent_name = canon_parent.file_name().unwrap().to_os_string();

        let handle = thread::spawn({
            let (target, parent, canon_parent, watcher, tracker, stop) = (
                target.clone(),
                parent.clone(),
                canon_parent.clone(),
                Arc::clone(&watcher),
                Arc::clone(&tracker),
                Arc::clone(&stop),
            );
            move || {
                let mut emit = |text: String, seen_gen: u64| {
                    let _ = done_tx.send((text, seen_gen));
                };
                watch_loop(
                    receive,
                    &target,
                    &parent,
                    canon_parent,
                    OsStr::new("settings.txt"),
                    Some((&gp, parent_name.as_os_str())),
                    watcher.as_ref(),
                    &tracker,
                    &stop,
                    // Long enough that a busy computer writes the file in time.
                    Duration::from_millis(800),
                    Duration::from_millis(1200),
                    &mut emit,
                );
            }
        });

        // First reattach fails transiently, leaving parent_attached = false.
        send.send(Ok(notify::Event::new(EventKind::Create(notify::event::CreateKind::Folder)).add_path(parent.clone()))).unwrap();
        assert!(done_rx.recv_timeout(Duration::from_millis(60)).is_err());
        assert_eq!(watcher.watch_calls.load(Ordering::SeqCst), 1);

        // An error event retries reattachment, then waits for the settle window
        // so the completed write made during settle is delivered instead of the
        // earlier partial file.
        send.send(Err(notify::Error::generic("os watcher hiccup"))).unwrap();
        thread::sleep(Duration::from_millis(20));
        // In one step, as it may be read at any time.
        let whole = base.join("whole.txt");
        fs::write(&whole, "wide = no\n").unwrap();
        fs::rename(&whole, &target).unwrap();
        let (text, _) = done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(text, "wide = no\n");
        assert_eq!(watcher.watch_calls.load(Ordering::SeqCst), 2);

        drop(send);
        handle.join().unwrap();
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn cover_colours_defaults_off_persists_and_preserves_theme_line() {
        let mut cfg = Config::default();
        assert!(!cfg.cover_colours);
        cfg.theme.line = [12, 34, 56];
        let text = cfg.text();
        assert!(text.contains("cover_colours = no\n"));
        assert!(text.contains("theme_line_colour = #0c2238\n"));

        cfg.cover_colours = true;
        let saved = cfg.text();
        assert!(saved.contains("cover_colours = yes\n"));
        assert!(saved.contains("theme_line_colour = #0c2238\n"));

        let parsed = Config::parse(&saved);
        assert!(parsed.cover_colours);
        assert_eq!(parsed.theme.line, [12, 34, 56]);

        // Invalid boolean value must not overwrite existing state.
        let mut invalid = saved.replace("cover_colours = yes", "cover_colours = maybe");
        invalid.push('\n');
        assert!(!Config::parse(&invalid).cover_colours);
    }

    #[test]
    fn cover_tint_defaults_off_persists_independently_and_preserves_theme_tint() {
        let mut cfg = Config::default();
        assert!(!cfg.cover_tint);
        assert_eq!(cfg.cover_tint_strength, 20);
        cfg.theme.tint = [10, 18, 48];
        cfg.theme.line = [12, 34, 56];

        let text = cfg.text();
        assert!(text.contains("cover_tint = no\n"));
        assert!(text.contains("cover_tint_strength = 20\n"));
        assert!(text.contains("theme_colour = #0a1230\n"));
        assert!(text.contains("theme_line_colour = #0c2238\n"));

        // Persists independently while cover_colours remains disabled.
        cfg.cover_tint = true;
        cfg.cover_tint_strength = 65;
        let saved = cfg.text();
        assert!(saved.contains("cover_colours = no\n"));
        assert!(saved.contains("cover_tint = yes\n"));
        assert!(saved.contains("cover_tint_strength = 65\n"));
        assert!(saved.contains("theme_colour = #0a1230\n"));
        assert!(saved.contains("theme_line_colour = #0c2238\n"));

        let parsed = Config::parse(&saved);
        assert!(!parsed.cover_colours);
        assert!(parsed.cover_tint);
        assert_eq!(parsed.cover_tint_strength, 65);
        assert_eq!(parsed.theme.tint, [10, 18, 48]);
        assert_eq!(parsed.theme.line, [12, 34, 56]);

        // Turning cover_tint off keeps the selected intensity.
        let mut disabled = parsed;
        disabled.cover_tint = false;
        let disabled_parsed = Config::parse(&disabled.text());
        assert!(!disabled_parsed.cover_tint);
        assert_eq!(disabled_parsed.cover_tint_strength, 65);

        // Existing config files without cover_tint or cover_tint_strength use safe defaults.
        let legacy: String = saved
            .lines()
            .filter(|l| !l.starts_with("cover_tint =") && !l.starts_with("cover_tint_strength ="))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let legacy_parsed = Config::parse(&legacy);
        assert!(!legacy_parsed.cover_tint);
        assert_eq!(legacy_parsed.cover_tint_strength, 20);

        // Out-of-range integer values clamp to 0–100; non-numeric values fall back to 20.
        assert!(valid_value("cover_tint_strength", "0"));
        assert!(valid_value("cover_tint_strength", "100"));
        assert!(valid_value("cover_tint_strength", "150"));
        assert!(valid_value("cover_tint_strength", "-10"));
        assert!(!valid_value("cover_tint_strength", "abc"));
        let over = saved.replace("cover_tint_strength = 65", "cover_tint_strength = 150");
        assert_eq!(Config::parse(&over).cover_tint_strength, 100);
        let under = saved.replace("cover_tint_strength = 65", "cover_tint_strength = -10");
        assert_eq!(Config::parse(&under).cover_tint_strength, 0);
        let bad_num = saved.replace("cover_tint_strength = 65", "cover_tint_strength = abc");
        assert_eq!(Config::parse(&bad_num).cover_tint_strength, 20);

        // Invalid boolean value is rejected by validation and leaves the setting off.
        assert!(!valid_value("cover_tint", "maybe"));
        assert!(valid_value("cover_tint", "yes"));
        assert!(valid_value("cover_tint", "no"));
        let mut invalid = saved.replace("cover_tint = yes", "cover_tint = maybe");
        invalid.push('\n');
        assert!(!Config::parse(&invalid).cover_tint);
    }
}
