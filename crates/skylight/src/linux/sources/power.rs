//! The kernel knows the battery, and UPower tells when something changes.

use super::Reading;
use crate::sources::{bus, post, Desktop, Event};
use std::path::Path;
use windows::core::Result;

const PROFILES: &str = "org.freedesktop.UPower.PowerProfiles";

/// None on a computer without a battery.
pub fn read() -> Option<Reading> {
    look(Path::new("/sys/class/power_supply"))
}

fn look(folder: &Path) -> Option<Reading> {
    let (mut plugged, mut battery) = (false, None);
    for supply in std::fs::read_dir(folder).ok()?.flatten() {
        let get = |name: &str| std::fs::read_to_string(supply.path().join(name)).unwrap_or_default().trim().to_string();
        match get("type").as_str() {
            // Those of a mouse or headphones say so.
            "Battery" if get("scope") != "Device" => battery = battery.or(get("capacity").parse::<u8>().ok()),
            "Battery" => {}
            _ => plugged |= get("online") == "1",
        }
    }
    // Saving power is one of the power modes here, not a state of its own.
    battery.map(|percent| Reading { plugged, percent: percent.min(100), saver: false })
}

/// The number Windows has for a power mode.
fn number(profile: &str) -> i32 {
    match profile {
        "power-saver" => 1,
        "balanced" => 2,
        "performance" => 4,
        _ => 0,
    }
}

/// From now on changes arrive as events.
pub fn start(_: u32) -> Result<()> {
    crate::sources::work("lock", || {
        let Some(bus) = bus::session() else { return };
        for blank in bus::blanks(&bus).into_iter().flatten() {
            post(Event::Locked(blank));
        }
    });
    crate::sources::work("power", || {
        let Some(bus) = bus::system() else { return };
        // The power modes are below the same path.
        let Some(news) = bus::changes(&bus, "/org/freedesktop/UPower") else { return };
        let now = bus::proxy(&bus, PROFILES, "/org/freedesktop/UPower/PowerProfiles", PROFILES);
        if let Some(profile) = now.and_then(|p| p.get_property::<String>("ActiveProfile").ok()) {
            post(Event::PowerMode(number(&profile)));
        }
        for (_, interface, new) in news {
            if interface != PROFILES {
                post(Event::Desktop(Desktop::Power));
            } else if let Some(profile) = new.get("ActiveProfile").and_then(bus::text) {
                post(Event::PowerMode(number(&profile)));
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_battery_of_the_computer_only() {
        let dir = std::env::temp_dir().join(format!("skylight-power-{}", std::process::id()));
        let put = |supply: &str, files: &[(&str, &str)]| {
            std::fs::create_dir_all(dir.join(supply)).unwrap();
            files.iter().for_each(|(name, text)| std::fs::write(dir.join(supply).join(name), text).unwrap());
        };
        put("hidpp_battery_0", &[("type", "Battery\n"), ("scope", "Device\n"), ("capacity", "7\n")]);
        assert_eq!(look(&dir), None);
        put("BAT0", &[("type", "Battery\n"), ("capacity", "64\n")]);
        put("AC", &[("type", "Mains\n"), ("online", "1\n")]);
        assert_eq!(look(&dir), Some(Reading { plugged: true, percent: 64, saver: false }));
        put("AC", &[("online", "0\n")]);
        assert_eq!(look(&dir).map(|r| r.plugged), Some(false));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
