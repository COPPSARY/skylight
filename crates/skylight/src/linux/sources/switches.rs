//! `pw-dump` says when the volume or the microphone changes, and the desktop
//! when the language does. The lights of the keyboard and the brightness of the
//! screen are files of the kernel. X tells an app under Wayland nothing while
//! another window has the keys.

use super::{percent, Of, Reading, Want};
use crate::sources::{bus, pipewire, post, work, Event};
use serde_json::Value;
use std::collections::HashMap;
use std::io::BufReader;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};
use zbus::blocking::MessageIterator;

/// Until the sound server is asked again after it went away.
const AGAIN: Duration = Duration::from_secs(10);
const SOURCES: &str = "org.gnome.desktop.input-sources";

type Sound = (Of<(u8, bool)>, Of<bool>);

/// What the threads heard last.
static SOUND: Mutex<Sound> = Mutex::new((None, None));
static LANGUAGE: Mutex<Option<String>> = Mutex::new(None);

/// Whether the system has to be asked, as it does not say by itself.
pub fn asks(want: Want) -> bool {
    want.locks || want.levels
}

/// Keeps what is new, and says so.
fn tell<T: PartialEq>(to: &Mutex<T>, new: T) {
    let old = std::mem::replace(&mut *to.lock().unwrap(), new);
    if old != *to.lock().unwrap() {
        post(Event::Switched);
    }
}

#[derive(Default)]
pub struct Watch {
    listener: Option<Listener>,
    tried: Option<Instant>,
}

impl Watch {
    pub fn read(&mut self, want: Want) -> Reading {
        let sound = want.levels || want.mic;
        if self.listener.as_mut().is_some_and(|l| !sound || l.0.try_wait().is_ok_and(|end| end.is_some())) {
            self.listener = None;
            *SOUND.lock().unwrap() = (None, None);
        }
        if sound && self.listener.is_none() && self.tried.is_none_or(|t| t.elapsed() > AGAIN) {
            self.tried = Some(Instant::now());
            self.listener = listen();
        }
        if want.language {
            static ONCE: Once = Once::new();
            ONCE.call_once(|| { work("language", || { languages(); }); });
        }
        let (volume, mic) = *SOUND.lock().unwrap();
        Reading {
            locks: want.locks.then(|| lights(Path::new("/sys/class/leds"))),
            mic: mic.filter(|_| want.mic),
            sound: volume.filter(|_| want.levels),
            light: if want.levels { screen(Path::new("/sys/class/backlight")) } else { None },
            language: LANGUAGE.lock().unwrap().clone().filter(|_| want.language).map(|name| (0, (name, String::new()))),
        }
    }
}

/// Stops when it is no longer needed.
struct Listener(Child);

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn listen() -> Option<Listener> {
    let mut start = Command::new("pw-dump");
    start.arg("--monitor").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    // It would wait for the next change before it notices that the island is gone.
    unsafe { start.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }) };
    let mut child = start.spawn().ok()?;
    let out = child.stdout.take()?;
    work("sound", move || follow(out));
    Some(Listener(child))
}

/// Each change comes as a list of what is different.
fn follow(out: ChildStdout) {
    let mut known = HashMap::new();
    for news in serde_json::Deserializer::from_reader(BufReader::new(out)).into_iter::<Vec<Value>>() {
        let Ok(news) = news else { return };
        if merge(&mut known, news) {
            tell(&SOUND, sound(&known));
        }
    }
}

/// Keeps the devices and which of them are in use. True if any of that is new.
fn merge(known: &mut HashMap<u64, Value>, news: Vec<Value>) -> bool {
    let mut any = false;
    for mut one in news {
        let Some(id) = one["id"].as_u64() else { continue };
        let class = one["info"]["props"]["media.class"].as_str().unwrap_or_default();
        let chosen = one["props"]["metadata.name"] == "default";
        if class.starts_with("Audio/") || chosen {
            // Of what is in use, only the part that changed is told.
            let old = known.remove(&id).filter(|_| chosen);
            if let (Some(mut old), Some(new)) = (old, one["metadata"].as_array_mut()) {
                let old = old["metadata"].as_array_mut().map(std::mem::take).unwrap_or_default();
                let kept: Vec<_> = old.into_iter().filter(|o| new.iter().all(|n| n["key"] != o["key"])).collect();
                new.extend(kept);
            }
            known.insert(id, one);
            any = true;
        } else if one["type"].is_null() {
            // It went away.
            any |= known.remove(&id).is_some();
        }
    }
    any
}

fn sound(known: &HashMap<u64, Value>) -> Sound {
    let all = pipewire::read(&Value::Array(known.values().cloned().collect()));
    let of = |name: &str| all.nodes.iter().find(|n| !name.is_empty() && n.name == name);
    let speaker = of(&all.sink).map(|n| (n.id as u64, (percent(n.volume), n.muted)));
    (speaker, of(&all.source).map(|n| (n.id as u64, n.muted)))
}

/// Waits for the desktop to switch the language, for as long as the app runs.
fn languages() -> Option<()> {
    let bus = bus::session()?;
    let kde = crate::kde::session();
    let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal);
    let rule = if kde {
        rule.interface("org.kde.KeyboardLayouts").ok()?
    } else {
        rule.interface("ca.desrt.dconf.Writer").ok()?.member("Notify").ok()?
    };
    let news = MessageIterator::for_match_rule(rule.build(), &bus, None).ok()?;
    let look = || tell(&LANGUAGE, if kde { plasma(&bus) } else { gnome() });
    look();
    for message in news {
        let Ok(message) = message else { continue };
        // The settings of everything else change too.
        let ours = kde || message.body().deserialize::<(String, Vec<String>, String)>().is_ok_and(|(start, ends, _)| {
            let folder = "/org/gnome/desktop/input-sources/";
            start.starts_with(folder) || ends.iter().any(|end| format!("{start}{end}").starts_with(folder))
        });
        if ours {
            look();
        }
    }
    Some(())
}

fn plasma(bus: &zbus::blocking::Connection) -> Option<String> {
    let layouts = bus::proxy(bus, "org.kde.keyboard", "/Layouts", "org.kde.KeyboardLayouts")?;
    let now: u32 = layouts.call("getLayout", &()).ok()?;
    let all: Vec<(String, String, String)> = layouts.call("getLayoutsList", &()).ok()?;
    all.into_iter().nth(now as usize).map(|l| l.2)
}

/// GNOME keeps them in the order of their last use.
fn gnome() -> Option<String> {
    let out = Command::new("gsettings").args(["get", SOURCES, "mru-sources"]).stderr(Stdio::null()).output().ok()?;
    let id = first(&String::from_utf8_lossy(&out.stdout))?;
    let list = std::fs::read_to_string("/usr/share/X11/xkb/rules/evdev.lst").unwrap_or_default();
    Some(name(&list, &id).unwrap_or(id))
}

/// The second word of the first pair in `[('xkb', 'us'), ('xkb', 'kh')]`.
fn first(list: &str) -> Option<String> {
    list.split('\'').nth(3).filter(|id| !id.is_empty()).map(Into::into)
}

/// What a layout such as `us` or `us+dvorak` is called.
fn name(list: &str, id: &str) -> Option<String> {
    let (part, start) = match id.split_once('+') {
        Some((layout, variant)) => ("! variant", [variant.to_string(), format!("{layout}:")]),
        None => ("! layout", [id.to_string(), String::new()]),
    };
    list.lines().skip_while(|l| l.trim() != part).skip(1).take_while(|l| !l.starts_with('!')).find_map(|line| {
        let (key, rest) = line.trim().split_once(char::is_whitespace)?;
        let rest = rest.trim_start().strip_prefix(&start[1])?;
        (key == start[0]).then(|| rest.trim().to_string())
    })
}

/// The lights of every keyboard, also of one that has no real ones. They are
/// called input3::capslock and so on, and the desktop keeps them all the same.
fn lights(folder: &Path) -> [bool; 3] {
    let mut lit = [false; 3];
    for light in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = light.file_name();
        let Some(at) = name.to_str().and_then(|n| ["::capslock", "::numlock", "::scrolllock"].iter().position(|k| n.ends_with(k))) else { continue };
        lit[at] |= number(&light.path().join("brightness")).is_some_and(|b| b > 0.0);
    }
    lit
}

/// Brightness of the built-in screen in percent.
fn screen(folder: &Path) -> Option<u8> {
    let path = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).min()?;
    let most = number(&path.join("max_brightness")).filter(|m| *m > 0.0)?;
    Some(percent(number(&path.join("brightness"))? / most))
}

fn number(file: &Path) -> Option<f32> {
    std::fs::read_to_string(file).ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_lights_of_every_keyboard_and_the_screen() {
        let dir = std::env::temp_dir().join(format!("skylight-switches-{}", std::process::id()));
        assert_eq!((lights(&dir), screen(&dir)), ([false; 3], None));
        let put = |file: &str, text: &str| {
            let file = dir.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        put("leds/input3::capslock/brightness", "0\n");
        put("leds/input3::numlock/brightness", "1\n");
        put("leds/input3::scrolllock/brightness", "0\n");
        put("leds/tpacpi::kbd_backlight/brightness", "2\n");
        assert_eq!(lights(&dir.join("leds")), [false, true, false]);
        put("leds/input9::capslock/brightness", "1\n");
        assert_eq!(lights(&dir.join("leds")), [true, true, false]);
        put("light/intel_backlight/max_brightness", "400\n");
        put("light/intel_backlight/brightness", "100\n");
        assert_eq!(screen(&dir.join("light")), Some(25));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn follows_the_devices_in_use() {
        let node = |id: u32, class: &str, name: &str, level: f64, mute: bool| serde_json::json!({
            "id": id, "type": "PipeWire:Interface:Node", "info": { "props": { "media.class": class, "node.name": name },
            "params": { "Props": [{ "channelVolumes": [level], "mute": mute }] } } });
        let chosen = serde_json::json!({ "id": 3, "type": "PipeWire:Interface:Metadata", "props": { "metadata.name": "default" }, "metadata": [
            { "key": "default.audio.sink", "value": { "name": "speakers" } }, { "key": "default.audio.source", "value": { "name": "mic" } }] });
        let mut known = HashMap::new();
        let start = vec![node(40, "Audio/Sink", "speakers", 0.125, false), node(41, "Audio/Source", "mic", 1.0, false), node(50, "Stream/Output/Audio", "player", 1.0, false), chosen];
        assert!(merge(&mut known, start));
        assert_eq!(sound(&known), (Some((40, (50, false))), Some((41, false))));
        assert!(!merge(&mut known, vec![node(50, "Stream/Output/Audio", "player", 0.5, false)]));
        assert!(merge(&mut known, vec![node(41, "Audio/Source", "mic", 1.0, true)]));
        assert_eq!(sound(&known), (Some((40, (50, false))), Some((41, true))));
        assert!(merge(&mut known, vec![serde_json::json!({ "id": 41, "info": null })]));
        assert_eq!(sound(&known).1, None);
    }

    #[test]
    fn another_microphone_leaves_the_speaker() {
        let node = |id: u32, class: &str, name: &str, level: f64| serde_json::json!({
            "id": id, "type": "PipeWire:Interface:Node", "info": { "props": { "media.class": class, "node.name": name },
            "params": { "Props": [{ "channelVolumes": [level], "mute": false }] } } });
        let chosen = |what: &str, name: &str| serde_json::json!({ "id": 3, "type": "PipeWire:Interface:Metadata", "props": { "metadata.name": "default" },
            "metadata": [{ "subject": 0, "key": what, "value": { "name": name } }] });
        let mut known = HashMap::new();
        merge(&mut known, vec![node(40, "Audio/Sink", "speakers", 0.125), node(41, "Audio/Source", "mic", 1.0), node(42, "Audio/Source", "headset", 1.0), node(43, "Audio/Sink", "headphones", 1.0)]);
        // One at a time, as when the computer starts.
        merge(&mut known, vec![chosen("default.audio.sink", "speakers")]);
        merge(&mut known, vec![chosen("default.audio.source", "mic")]);
        assert_eq!(sound(&known), (Some((40, (50, false))), Some((41, false))));
        merge(&mut known, vec![chosen("default.audio.source", "headset")]);
        merge(&mut known, vec![node(40, "Audio/Sink", "speakers", 1.0)]);
        assert_eq!(sound(&known), (Some((40, (100, false))), Some((42, false))));
        merge(&mut known, vec![chosen("default.audio.sink", "headphones")]);
        assert_eq!(sound(&known), (Some((43, (100, false))), Some((42, false))));
        // Nothing is told of an entry that went away.
        merge(&mut known, vec![serde_json::json!({ "id": 3, "type": "PipeWire:Interface:Metadata", "props": { "metadata.name": "default" }, "metadata": [] })]);
        assert_eq!(sound(&known).0, Some((43, (100, false))));
        assert_eq!(known[&3]["metadata"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn layouts_have_names() {
        let list = "! model\n  pc105  Generic\n\n! layout\n  us              English (US)\n  kh              Khmer (Cambodia)\n\n! variant\n  dvorak          fr: French (Dvorak)\n  dvorak          us: English (Dvorak)\n\n! option\n";
        assert_eq!(name(list, "kh").as_deref(), Some("Khmer (Cambodia)"));
        assert_eq!(name(list, "us+dvorak").as_deref(), Some("English (Dvorak)"));
        assert_eq!((name(list, "dvorak"), name(list, "libpinyin")), (None, None));
        assert_eq!(first("[('xkb', 'kh'), ('xkb', 'us')]\n").as_deref(), Some("kh"));
        assert_eq!(first("@a(ss) []\n"), None);
    }
}
