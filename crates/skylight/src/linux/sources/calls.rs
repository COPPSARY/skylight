//! Microphones and who listens to them, as the sound server reports it.

use super::{Call, Seen, LOOK};
use crate::sources::apps::{exe, stem, Faces};
use crate::sources::pipewire::{change, graph, level, Change, Graph, Node};
use crate::sources::{post, Event};

/// Parts of the desktop that listen only to draw a level meter.
const OWN: [&str; 7] =
    ["gnome-control-center", "gnome-shell", "pavucontrol", "gsd-media-keys", "plasmashell", "systemsettings", "kded6"];
const MIC: &str = "@DEFAULT_AUDIO_SOURCE@";

/// `side` is the icon size in pixels.
pub fn start(side: u32) {
    crate::sources::work("calls", move || {
        let mut faces = Faces::new(side);
        let mut seen = Seen::default();
        loop {
            if let Some(change) = seen.look(listeners(&graph())) {
                post(Event::Call(change.map(|path| {
                    let face = faces.get(&path, Some(&path));
                    let pids = running().into_iter().filter(|r| r.1 == path).map(|r| r.0).collect();
                    let since = crate::sources::ai::now() - LOOK.as_secs() as i64;
                    Box::new(Call { name: face.name, icon: face.icon, path, pids, since })
                })));
            }
            std::thread::sleep(LOOK);
        }
    });
}

/// Streams recording from a microphone, with their programs.
fn recording(all: &Graph) -> impl Iterator<Item = (&Node, String)> {
    all.nodes
        .iter()
        .filter(|n| n.class == "Stream/Input/Audio" && n.running && !n.monitor)
        .filter_map(|n| Some((n, exe(n.pid.filter(|p| *p != std::process::id())?)?)))
        .filter(|(_, path)| !OWN.contains(&stem(path).as_str()))
}

fn listeners(all: &Graph) -> Vec<String> {
    let mut found = vec![];
    for (_, path) in recording(all) {
        if !found.contains(&path) {
            found.push(path);
        }
    }
    found
}

pub fn running() -> Vec<(u32, String)> {
    let entries = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    let pids = entries.filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok());
    pids.filter_map(|p| Some((p, exe(p)?))).collect()
}

/// The microphones an app listens to.
pub struct Mic {
    devices: Vec<String>,
    /// Switched off from here, so it must be switched on again.
    ours: bool,
}

impl Mic {
    pub fn of(path: &str) -> Self {
        let all = graph();
        let mine: Vec<u32> = recording(&all).filter(|r| stem(&r.1) == stem(path)).map(|r| r.0.id).collect();
        let mut devices: Vec<String> = all
            .nodes
            .iter()
            .filter(|n| n.class.starts_with("Audio/Source"))
            .filter(|n| all.links.iter().any(|(from, to)| *from == n.id && mine.contains(to)))
            .map(|n| n.id.to_string())
            .collect();
        if devices.is_empty() && !mine.is_empty() {
            devices.push(MIC.into());
        }
        Self { devices, ours: false }
    }

    pub fn found(&self) -> bool {
        !self.devices.is_empty()
    }

    pub fn muted(&self) -> bool {
        // What was just asked for may not have happened yet.
        self.ours || (self.found() && self.devices.iter().all(|d| level(d).is_some_and(|l| l.1)))
    }

    pub fn mute(&mut self, on: bool) {
        for d in &self.devices {
            change(d.clone(), Change::Mute, on as u8 as f32);
        }
        self.ours = on;
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        // Never leave the microphone off after the call.
        if self.ours {
            for d in &self.devices {
                let _ = std::process::Command::new("wpctl").args(["set-mute", d, "0"]).status();
            }
        }
    }
}
