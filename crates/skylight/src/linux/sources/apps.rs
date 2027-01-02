//! Programs, names and icons through desktop entries.

use super::{plain, stem, Browsers, Face};
use crate::sources::media::{art, Art};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Program file of a running process.
pub fn exe(pid: u32) -> Option<String> {
    let path = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    let path = path.to_string_lossy();
    // Set when the program was updated while it ran.
    Some(path.strip_suffix(" (deleted)").unwrap_or(&path).into())
}

/// An installed app, as its desktop entry describes it.
#[derive(Default, Debug, PartialEq)]
pub struct Entry {
    /// File name without the ending.
    pub id: String,
    pub file: PathBuf,
    pub name: String,
    pub icon: String,
    pub program: String,
    /// The same as it is written there, often with its folder.
    command: String,
    pub class: String,
    /// Not meant to be started by the user, such as what only opens a kind of file.
    pub hidden: bool,
    browser: bool,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").unwrap_or_default().into()
}

/// Folders that hold shared data, the user's own first.
fn data() -> Vec<PathBuf> {
    let own = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share"));
    let shared = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    let mut all = vec![own.clone(), own.join("flatpak/exports/share")];
    all.extend(shared.split(':').filter(|d| !d.is_empty()).map(PathBuf::from));
    all.extend(["/var/lib/snapd/desktop", "/var/lib/flatpak/exports/share"].map(PathBuf::from));
    all
}

/// Reads the main part of a desktop entry.
fn parse(id: &str, text: &str) -> Option<Entry> {
    let mut entry = Entry { id: id.into(), ..Default::default() };
    let mut main = false;
    for line in text.lines() {
        if line.starts_with('[') {
            main = line.trim() == "[Desktop Entry]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| main) else { continue };
        let value = value.trim();
        match key.trim() {
            "Name" => entry.name = value.into(),
            "Icon" => entry.icon = value.into(),
            "StartupWMClass" => entry.class = value.into(),
            "Exec" => {
                entry.command = command_of(value);
                entry.program = stem(&entry.command);
            }
            "NoDisplay" | "Hidden" => entry.hidden |= value == "true",
            "Type" => entry.hidden |= value != "Application",
            "Categories" => entry.browser = value.split(';').any(|c| c == "WebBrowser"),
            _ => {}
        }
    }
    (!entry.name.is_empty()).then_some(entry)
}

/// The program an `Exec` line starts, past any `env` in front of it.
fn command_of(exec: &str) -> String {
    let mut words = exec.split_whitespace().map(|w| w.trim_matches('"'));
    words.find(|w| !w.contains('=') && !w.ends_with("/env") && *w != "env").unwrap_or_default().into()
}

/// The folder that only one app has its programs in, such as /opt/google/chrome.
fn own_folder(program: &Path) -> Option<&Path> {
    let folder = program.parent()?;
    let shared = ["", "bin", "sbin", "lib", "lib64", "libexec", "games", "snapd"];
    (!shared.contains(&folder.file_name()?.to_str()?)).then_some(folder)
}

/// Where the program of an entry really is, past any links to it.
fn place(command: &str) -> Option<PathBuf> {
    if command.starts_with('/') {
        return std::fs::canonicalize(command).ok();
    }
    let path = std::env::var_os("PATH").filter(|_| !command.is_empty())?;
    std::env::split_paths(&path).find_map(|folder| std::fs::canonicalize(folder.join(command)).ok())
}

/// The entry that starts something else in the folder of this program, as the
/// one of Chrome does. None if the folder has several apps.
fn neighbour<'a>(all: &'a [Entry], path: &str) -> Option<&'a Entry> {
    let folder = own_folder(Path::new(path))?;
    let near: Vec<_> = all.iter().filter(|e| place(&e.command).is_some_and(|p| p.parent() == Some(folder))).collect();
    let first = near.iter().find(|e| !e.hidden).or(near.first())?;
    near.iter().all(|e| e.icon == first.icon).then_some(*first)
}

/// The apps there were at first.
pub fn entries() -> &'static [Entry] {
    static ALL: OnceLock<Vec<Entry>> = OnceLock::new();
    ALL.get_or_init(installed)
}

/// The apps there are now.
pub fn installed() -> Vec<Entry> {
    let mut all: Vec<Entry> = vec![];
    for folder in data() {
        for file in std::fs::read_dir(folder.join("applications")).into_iter().flatten().flatten() {
            let file = file.path();
            if file.extension().is_none_or(|e| e != "desktop") {
                continue;
            }
            let Some(id) = file.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
            // An entry nearer the user replaces one further away.
            if all.iter().any(|e| e.id == id) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            if let Some(entry) = parse(&id, &text) {
                all.push(Entry { file, ..entry });
            }
        }
    }
    all
}

/// The entry that best fits an app id or program file.
pub fn entry<'a>(all: &'a [Entry], id: &str, path: Option<&str>) -> Option<&'a Entry> {
    let id = id.to_lowercase();
    let program = path.map(stem).unwrap_or_default();
    let find = |fits: &dyn Fn(&Entry) -> bool| all.iter().find(|e| fits(e));
    find(&|e| e.id.to_lowercase() == id)
        // Names such as `org.gnome.Music` and `firefox_firefox`.
        .or_else(|| find(&|e| e.id.to_lowercase().rsplit(['.', '_']).next() == Some(id.as_str())))
        .or_else(|| find(&|e| e.class.to_lowercase() == id || e.name.to_lowercase() == id))
        .or_else(|| find(&|e| !program.is_empty() && e.program == program))
        .or_else(|| find(&|e| e.program == id))
        .or_else(|| neighbour(all, path?))
}

pub(super) fn find(id: &str, path: Option<&str>, side: u32) -> Option<Face> {
    let found = entry(entries(), id, path);
    if found.is_none() && path.is_none() {
        return None;
    }
    let name = found.map_or_else(|| plain(path.unwrap_or(id)), |e| e.name.clone());
    let icon = found.and_then(|e| picture(&e.icon, side)).map(Arc::new);
    Some(Face { name, icon })
}

/// An icon by name or path, drawn `side` pixels wide.
pub fn picture(name: &str, side: u32) -> Option<Art> {
    if name.is_empty() {
        return None;
    }
    let file = if name.starts_with('/') { PathBuf::from(name) } else { themed(name, "apps", side)? };
    draw(&file, side)
}

/// An icon that is not of an app, from its group in the themes.
pub fn themed_picture(name: &str, group: &str, side: u32) -> Option<Art> {
    draw(&themed(name, group, side)?, side)
}

/// The best file of an icon in the themes installed.
fn themed(name: &str, group: &str, side: u32) -> Option<PathBuf> {
    let mut best: Option<(u32, PathBuf)> = None;
    let roots = data().into_iter().map(|d| d.join("icons"));
    for root in roots.chain([home().join(".icons")]) {
        for theme in ["Yaru", "hicolor", "breeze", "Adwaita"] {
            // Breeze has the sizes inside the kind, the others around it.
            let inside = theme == "breeze";
            let folder = if inside { root.join(theme).join(group) } else { root.join(theme) };
            for size in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let size = size.path();
                let label = size.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                // Small drawn-for-symbols and double sizes are not wanted.
                if label.contains('@') || label.starts_with("symbolic") {
                    continue;
                }
                let pixels: u32 = label.split('x').next().and_then(|n| n.parse().ok()).unwrap_or(0);
                for (ending, worth) in [("svg", 10_000), ("png", pixels)] {
                    let apps = if inside { size.clone() } else { size.join(group) };
                    let file = apps.join(format!("{name}.{ending}"));
                    // The smallest that is big enough, else the biggest.
                    let score = if worth >= side { 20_000 - worth } else { worth };
                    if best.as_ref().is_none_or(|b| score > b.0) && file.is_file() {
                        best = Some((score, file));
                    }
                }
            }
        }
    }
    best.map(|b| b.1).or_else(|| {
        let flat = ["png", "svg"].map(|e| Path::new("/usr/share/pixmaps").join(format!("{name}.{e}")));
        flat.into_iter().find(|f| f.is_file())
    })
}

fn draw(file: &Path, side: u32) -> Option<Art> {
    let bytes = std::fs::read(file).ok()?;
    if file.extension().is_none_or(|e| e != "svg") {
        return crate::sources::media::decode(&bytes, side).ok();
    }
    let options = resvg::usvg::Options { resources_dir: file.parent().map(Into::into), ..Default::default() };
    let tree = resvg::usvg::Tree::from_data(&bytes, &options).ok()?;
    let mut out = tiny_skia::Pixmap::new(side, side)?;
    let size = tree.size();
    let zoom = side as f32 / size.width().max(size.height());
    let place = tiny_skia::Transform::from_translate(
        (side as f32 - size.width() * zoom) / 2.0,
        (side as f32 - size.height() * zoom) / 2.0,
    )
    .pre_scale(zoom, zoom);
    resvg::render(&tree, place, &mut out.as_mut());
    Some(art(out.take(), side, true))
}

impl Browsers {
    pub fn load() -> Self {
        // Players name browsers more briefly than their entries do.
        let known = ["firefox", "chromium", "chrome", "brave", "msedge", "vivaldi", "opera", "librewolf", "zen", "plasma-browser-integration"];
        let mut all: Vec<(String, String)> = known.iter().map(|n| (n.to_string(), n.to_string())).collect();
        all.extend(entries().iter().filter(|e| e.browser).map(|e| (e.name.to_lowercase(), e.program.clone())));
        Self(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_read_and_found() {
        let text = "[Desktop Entry]\nName=Web\nExec=env A=1 /snap/bin/firefox %u\nIcon=web\nCategories=Network;WebBrowser;\n[Desktop Action new]\nName=Other\n";
        let web = parse("firefox_firefox", text).unwrap();
        assert_eq!((web.name.as_str(), web.program.as_str(), web.browser), ("Web", "firefox", true));
        let all = [web];
        for (id, path) in [("firefox", None), ("Web", None), ("odd", Some("/usr/lib/firefox/firefox"))] {
            assert!(entry(&all, id, path).is_some(), "{id}");
        }
        assert!(entry(&all, "mail", None).is_none());
    }

    #[test]
    fn a_program_is_known_by_what_starts_it() {
        let dir = std::env::temp_dir().join(format!("skylight-apps-{}", std::process::id()));
        let dir = { std::fs::create_dir_all(&dir).unwrap(); std::fs::canonicalize(&dir).unwrap() };
        for folder in ["bin", "browser", "office"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        for file in ["browser/web-browser", "browser/web", "office/write", "office/draw", "office/main", "bin/tool", "bin/other"] {
            std::fs::write(dir.join(file), "").unwrap();
        }
        // As Chrome does it: a link to a script beside the program.
        std::os::unix::fs::symlink(dir.join("browser/web-browser"), dir.join("bin/web-browser-stable")).unwrap();
        let app = |id: &str, command: &str, more: &str| parse(id, &format!("[Desktop Entry]\nName={id}\nExec={} %U\nIcon={id}\n{more}", dir.join(command).display())).unwrap();
        let all = [
            Entry { icon: "Web".into(), ..app("Old", "bin/web-browser-stable", "NoDisplay=true\n") }, app("Web", "bin/web-browser-stable", ""),
            app("Write", "office/write", ""), app("Draw", "office/draw", ""), app("Tool", "bin/tool", ""),
        ];
        let named = |file: &str| { let path = dir.join(file); let path = path.to_str().unwrap(); entry(&all, path, Some(path)).map(|e| e.name.as_str()) };
        assert_eq!(named("browser/web"), Some("Web"));
        assert_eq!(named("office/draw"), Some("Draw"));
        // Either of them, or neither.
        assert_eq!(named("office/main"), None);
        // Programs in a shared folder have nothing to do with each other.
        assert_eq!(named("bin/other"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_is_not_for_the_user_is_hidden() {
        let hidden = |more: &str| parse("a", &format!("[Desktop Entry]\nName=A\nExec=a\n{more}\n")).unwrap().hidden;
        assert!(!hidden("Type=Application") && !hidden("NoDisplay=false") && !hidden(""));
        assert!(hidden("NoDisplay=true") && hidden("Hidden=true") && hidden("Type=Link"));
        // Only the entry itself counts, not something else it can do.
        assert!(!hidden("[Desktop Action new]\nNoDisplay=true"));
    }
}
