//! What the sound server knows, through the tools that come with it.

use serde_json::Value;
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;

/// A device or a stream of an app.
#[derive(Clone, Default)]
pub struct Node {
    pub id: u32,
    /// Such as "Audio/Sink" or "Stream/Output/Audio".
    pub class: String,
    pub name: String,
    pub description: String,
    pub pid: Option<u32>,
    pub running: bool,
    /// On the same scale as the desktop's sliders.
    pub volume: f32,
    pub muted: bool,
    /// Records what a speaker plays rather than a microphone.
    pub monitor: bool,
}

#[derive(Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    /// (from, to) node ids.
    pub links: Vec<(u32, u32)>,
    pub sink: String,
    pub source: String,
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn graph() -> Graph {
    let all: Value = run("pw-dump", &[]).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    read(&all)
}

fn number(v: &Value) -> Option<u32> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok()).map(|n| n as u32)
}

pub fn read(all: &Value) -> Graph {
    let all = all.as_array().map(Vec::as_slice).unwrap_or_default();
    let kind = |o: &Value, what: &str| o["type"].as_str().is_some_and(|t| t.ends_with(what));
    let pid = |p: &Value| number(&p["application.process.id"]).or_else(|| number(&p["pipewire.sec.pid"]));
    // Some streams name their process only through their client.
    let clients: HashMap<u32, u32> = all
        .iter()
        .filter(|o| kind(o, ":Client"))
        .filter_map(|o| Some((number(&o["id"])?, pid(&o["info"]["props"])?)))
        .collect();
    let mut graph = Graph::default();
    for o in all {
        let info = &o["info"];
        let p = &info["props"];
        if kind(o, ":Node") {
            let text = |k: &str| p[k].as_str().unwrap_or_default().to_string();
            let set = &info["params"]["Props"][0];
            let channels = set["channelVolumes"].as_array();
            let loudest = channels.map(|c| c.iter().filter_map(Value::as_f64).fold(0.0, f64::max));
            graph.nodes.push(Node {
                id: number(&o["id"]).unwrap_or_default(),
                class: text("media.class"),
                name: text("node.name"),
                description: text("node.description"),
                pid: number(&p["application.process.id"])
                    .or_else(|| clients.get(&number(&p["client.id"])?).copied()),
                running: info["state"] == "running",
                volume: loudest.map_or(1.0, |v| v.cbrt() as f32),
                muted: set["mute"] == true,
                monitor: p["stream.capture.sink"] == true || p["stream.capture.sink"] == "true"
                    || p["stream.monitor"] == true || p["stream.monitor"] == "true",
            });
        } else if kind(o, ":Link") {
            if let (Some(from), Some(to)) = (number(&info["output-node-id"]), number(&info["input-node-id"])) {
                graph.links.push((from, to));
            }
        } else if kind(o, ":Metadata") && o["props"]["metadata.name"] == "default" {
            for entry in o["metadata"].as_array().into_iter().flatten() {
                let name = entry["value"]["name"].as_str().unwrap_or_default().to_string();
                match entry["key"].as_str() {
                    Some("default.audio.sink") => graph.sink = name,
                    Some("default.audio.source") => graph.source = name,
                    _ => {}
                }
            }
        }
    }
    graph
}

/// Volume and mute of a device or stream, by id or by a default's name.
pub fn level(of: &str) -> Option<(f32, bool)> {
    let text = run("wpctl", &["get-volume", of])?;
    let volume = text.split_whitespace().nth(1)?.parse().ok()?;
    Some((volume, text.contains("MUTED")))
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Change {
    Volume,
    Mute,
}

/// Changes are made on their own thread, and only the newest of a kind, so a
/// slider being dragged never waits.
pub fn change(of: String, what: Change, to: f32) {
    static WORK: OnceLock<Sender<(String, Change, f32)>> = OnceLock::new();
    let send = WORK.get_or_init(|| {
        let (send, receive) = channel::<(String, Change, f32)>();
        std::thread::spawn(move || {
            while let Ok(first) = receive.recv() {
                let mut wanted = HashMap::new();
                let mut order = vec![];
                for (of, what, to) in std::iter::once(first).chain(receive.try_iter()) {
                    let key = (of, what);
                    if wanted.insert(key.clone(), to).is_none() {
                        order.push(key);
                    }
                }
                for key in order {
                    let value = wanted[&key];
                    let _ = match key.1 {
                        Change::Volume => run("wpctl", &["set-volume", &key.0, &format!("{value:.3}")]),
                        Change::Mute => run("wpctl", &["set-mute", &key.0, if value > 0.5 { "1" } else { "0" }]),
                    };
                }
            }
        });
        send
    });
    let _ = send.send((of, what, to));
}

pub fn set_default(id: u32) -> bool {
    run("wpctl", &["set-default", &id.to_string()]).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_streams_devices_and_defaults() {
        let dump = serde_json::json!([
            { "id": 9, "type": "PipeWire:Interface:Client", "info": { "props": { "pipewire.sec.pid": 77 } } },
            { "id": 40, "type": "PipeWire:Interface:Node", "info": { "state": "running",
              "props": { "media.class": "Stream/Output/Audio", "client.id": 9, "node.name": "player" },
              "params": { "Props": [{ "channelVolumes": [0.125, 0.064], "mute": false }] } } },
            { "id": 3, "type": "PipeWire:Interface:Metadata", "props": { "metadata.name": "default" },
              "metadata": [{ "key": "default.audio.sink", "value": { "name": "speakers" } }] },
        ]);
        let g = read(&dump);
        assert_eq!(g.sink, "speakers");
        let n = &g.nodes[0];
        assert_eq!((n.pid, n.running, n.muted, n.monitor), (Some(77), true, false, false));
        assert!((n.volume - 0.5).abs() < 0.001);
    }
}
