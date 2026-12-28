//! The kernel lists the lights of each keyboard, also of one that has no real
//! ones. X tells an app under Wayland nothing while another window has the keys.

use super::Lit;
use std::path::Path;

pub fn read() -> Lit {
    look(Path::new("/sys/class/leds"))
}

/// They are called input3::capslock and so on. The desktop keeps those of all
/// keyboards the same.
fn look(folder: &Path) -> Lit {
    let mut lit = [false; 3];
    for light in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = light.file_name();
        let Some(at) = name.to_str().and_then(|n| ["::capslock", "::numlock", "::scrolllock"].iter().position(|k| n.ends_with(k))) else { continue };
        let bright = std::fs::read_to_string(light.path().join("brightness")).unwrap_or_default();
        lit[at] |= !matches!(bright.trim(), "" | "0");
    }
    lit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_lights_of_every_keyboard() {
        let dir = std::env::temp_dir().join(format!("skylight-locks-{}", std::process::id()));
        assert_eq!(look(&dir), [false; 3]);
        let put = |light: &str, bright: &str| {
            std::fs::create_dir_all(dir.join(light)).unwrap();
            std::fs::write(dir.join(light).join("brightness"), bright).unwrap();
        };
        put("input3::capslock", "0\n");
        put("input3::numlock", "1\n");
        put("input3::scrolllock", "0\n");
        put("tpacpi::kbd_backlight", "2\n");
        assert_eq!(look(&dir), [false, true, false]);
        put("input9::capslock", "1\n");
        assert_eq!(look(&dir), [true, true, false]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
