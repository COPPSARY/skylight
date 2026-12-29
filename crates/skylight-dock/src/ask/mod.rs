//! What quick settings ask of Windows. What loads much of Windows runs in the helper.

pub mod awake;
pub mod load;
pub mod media;
pub mod notes;
mod modes;
mod monitors;
pub mod power;
mod radio;
pub mod screen;
mod sound;
pub mod wifi;

use serde_json::{json, Value};
use wifi::Wifi;

#[derive(Default)]
pub struct Ask {
    wifi: Option<Wifi>,
    media: media::Media,
}

impl Ask {
    fn wifi(&mut self) -> Option<&Wifi> {
        if self.wifi.is_none() {
            self.wifi = Wifi::open();
        }
        self.wifi.as_ref()
    }

    /// None for what it does not know. An answer may be empty.
    pub fn answer(&mut self, v: &Value) -> Option<Value> {
        let text = |what: &str| v[what].as_str().unwrap_or_default();
        let on = v["to"].as_bool().unwrap_or(false);
        Some(match text("do") {
            "quick" => {
                let mut a = self.all();
                a["n"] = v["n"].clone();
                a
            }
            "set" => {
                let done = match text("what") {
                    "wifi" => radio::set(radio::WIFI, on),
                    "blue" => radio::set(radio::BLUE, on),
                    "air" => radio::fly(on),
                    "dark" => modes::set_dark(on),
                    "night" => modes::set_night(on),
                    "quiet" => modes::set_quiet(on),
                    "mic" => sound::silence(on),
                    _ => return None,
                };
                let mut a = self.all();
                a["n"] = v["n"].clone();
                a["failed_to"] = json!(done.is_err().then(|| text("what")));
                a
            }
            "nets" => {
                let nets = self.wifi().map(|w| {
                    if on {
                        w.scan();
                    }
                    w.nets()
                });
                match nets {
                    Some(Ok(all)) => json!({ "nets": all }),
                    // Windows only tells which networks are near when it may tell where one is.
                    Some(Err(e)) => json!({ "nets": [], "closed": e.code().0 as u32 & 0xffff == 5 }),
                    None => json!({ "nets": [] }),
                }
            }
            "mode" => {
                let done = v["to"].as_u64().is_some_and(|to| power::set(to as usize));
                json!({ "modes": { "now": power::mode(), "done": done } })
            }
            "near" => json!({ "near": radio::near() }),
            "song" => self.media.now(text("have"), v["side"].as_u64().unwrap_or(87).clamp(16, 512) as u32),
            "play" => {
                self.media.control(text("what"));
                json!({ "ok": true })
            }
            "sounds" => json!({ "speakers": sound::speakers(), "voices": sound::voices() }),
            "monitors" => json!({ "monitors": monitors::read() }),
            "shine" => {
                monitors::set(text("id"), v["to"].as_f64().unwrap_or(1.0) as f32);
                json!({ "ok": true })
            }
            "speaker" => {
                let _ = sound::pick(text("id"));
                json!({ "speakers": sound::speakers(), "voices": sound::voices() })
            }
            "voice" => {
                sound::loud(text("exe"), v["to"].as_f64().unwrap_or(1.0) as f32);
                json!({ "ok": true })
            }
            _ => return None,
        })
    }

    fn all(&mut self) -> Value {
        let (wifi, blue) = radio::state();
        let name = self.wifi().and_then(Wifi::name);
        json!({ "quick": {
            "wifi": wifi, "name": name, "blue": blue, "air": radio::flying(),
            "dark": modes::dark(), "night": modes::night(), "quiet": modes::quiet(), "mic": sound::silent(), "mode": power::mode(),
        }})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only reads. What it prints depends on the computer.
    #[test]
    fn this_computer_answers() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        let mut a = Ask::default();
        for what in ["quick", "quick", "nets", "near", "sounds", "monitors", "song", "song"] {
            let from = std::time::Instant::now();
            let v = a.answer(&json!({ "do": what })).unwrap();
            // Names of networks and devices stay out of what tests print.
            let count = |k: &str| v[k].as_array().map(Vec::len);
            println!("{what} {:?} nets {:?} near {:?} speakers {:?} voices {:?} closed {}", from.elapsed(), count("nets"), count("near"), count("speakers"), count("voices"), v["closed"]);
            if what == "quick" {
                let q = &v["quick"];
                println!("  wifi {} named {} blue {} air {} dark {} night {} quiet {}", q["wifi"], q["name"].is_string(), q["blue"], q["air"], q["dark"], q["night"], q["quiet"]);
                assert!(q["dark"].is_boolean());
            }
            if what == "song" {
                // Only that it was answered in time, and not what is heard here.
                assert!(v["song"].is_object());
            }
        }
        assert!(a.answer(&json!({ "do": "nothing" })).is_none());
    }
}
