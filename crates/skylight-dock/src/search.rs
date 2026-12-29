//! What to ask Windows for, and which answers come first. The files are found by
//! the index of Windows itself. Nothing typed leaves the computer.

/// Pages of the Windows settings.
pub const PAGES: &[(&str, &str)] = &[
    ("Display", "ms-settings:display"), ("Night light", "ms-settings:nightlight"), ("Sound", "ms-settings:sound"),
    ("Notifications", "ms-settings:notifications"), ("Focus", "ms-settings:quiethours"), ("Power and battery", "ms-settings:powersleep"),
    ("Storage", "ms-settings:storagesense"), ("Multitasking", "ms-settings:multitasking"), ("Clipboard history", "ms-settings:clipboard"),
    ("Remote Desktop", "ms-settings:remotedesktop"), ("About this PC", "ms-settings:about"), ("Bluetooth and devices", "ms-settings:bluetooth"),
    ("Printers and scanners", "ms-settings:printers"), ("Mouse", "ms-settings:mousetouchpad"), ("Touchpad", "ms-settings:devices-touchpad"),
    ("Pen and Windows Ink", "ms-settings:pen"), ("AutoPlay", "ms-settings:autoplay"), ("USB", "ms-settings:usb"),
    ("Network and internet", "ms-settings:network-status"), ("Wi-Fi", "ms-settings:network-wifi"), ("Ethernet", "ms-settings:network-ethernet"),
    ("VPN", "ms-settings:network-vpn"), ("Mobile hotspot", "ms-settings:network-mobilehotspot"), ("Airplane mode", "ms-settings:network-airplanemode"),
    ("Proxy", "ms-settings:network-proxy"), ("Personalisation", "ms-settings:personalization"), ("Background and wallpaper", "ms-settings:personalization-background"),
    ("Colours, dark mode and transparency", "ms-settings:colors"), ("Themes", "ms-settings:themes"), ("Lock screen", "ms-settings:lockscreen"),
    ("Start menu", "ms-settings:personalization-start"), ("Taskbar", "ms-settings:taskbar"), ("Fonts", "ms-settings:fonts"),
    ("Installed apps", "ms-settings:appsfeatures"), ("Default apps", "ms-settings:defaultapps"), ("Startup apps", "ms-settings:startupapps"),
    ("Optional features", "ms-settings:optionalfeatures"), ("Your account", "ms-settings:yourinfo"), ("Sign-in options, PIN and password", "ms-settings:signinoptions"),
    ("Other users", "ms-settings:otherusers"), ("Date and time", "ms-settings:dateandtime"), ("Language and region", "ms-settings:regionlanguage"),
    ("Typing", "ms-settings:typing"), ("Game Mode", "ms-settings:gaming-gamemode"), ("Text size", "ms-settings:easeofaccess-display"),
    ("Animations and visual effects", "ms-settings:easeofaccess-visualeffects"), ("Magnifier", "ms-settings:easeofaccess-magnifier"),
    ("Captions", "ms-settings:easeofaccess-closedcaptioning"), ("Mouse pointer", "ms-settings:easeofaccess-mousepointer"),
    ("Privacy and security", "ms-settings:privacy"), ("Camera access", "ms-settings:privacy-webcam"), ("Microphone access", "ms-settings:privacy-microphone"),
    ("Location", "ms-settings:privacy-location"), ("Windows Security", "windowsdefender:"), ("Search permissions", "ms-settings:search-permissions"),
    ("Searching Windows", "ms-settings:cortana-windowssearch"), ("Windows Update", "ms-settings:windowsupdate"), ("Recovery", "ms-settings:recovery"),
    ("Activation", "ms-settings:activation"), ("For developers", "ms-settings:developers"),
];

/// How well a name fits, where less is better: from its start, from the start of
/// a word, by the first letters of its words, or anywhere.
pub fn fits(name: &str, typed: &str) -> Option<u8> {
    if name == typed {
        return Some(0);
    }
    if name.starts_with(typed) {
        return Some(1);
    }
    if name.match_indices(typed).any(|(at, _)| name[..at].chars().next_back().is_some_and(|c| !c.is_alphanumeric())) {
        return Some(2);
    }
    let firsts: String = name.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next()).collect();
    if typed.chars().count() > 1 && firsts.starts_with(typed) {
        return Some(3);
    }
    (typed.chars().count() > 2 && name.contains(typed)).then_some(4)
}

/// Places of the names that fit best, and of those as good the shorter first.
pub fn best<'a>(names: impl Iterator<Item = &'a str>, typed: &str, most: usize) -> impl Iterator<Item = usize> {
    let typed = typed.trim().to_lowercase();
    let mut found: Vec<(u8, usize, usize)> = names.enumerate()
        .filter_map(|(i, n)| Some((fits(&n.to_lowercase(), &typed)?, n.chars().count(), i)))
        .collect();
    found.sort();
    found.into_iter().take(most).map(|f| f.2)
}

/// The Start menu also has websites, manuals, and what removes an app.
pub fn starts(name: &str, id: &str) -> bool {
    let (name, id) = (name.to_lowercase(), id.to_lowercase());
    let ending = id.rsplit(['\\', '/']).next().and_then(|file| file.rsplit_once('.')).map_or("", |f| f.1);
    let file = id.contains('\\') && !["exe", "com", "bat", "cmd", "msc", "cpl", "lnk", "appref-ms", "jar"].contains(&ending);
    let removes = name.starts_with("uninstall") || id.rsplit('\\').next().is_some_and(|f| f.starts_with("unins"));
    !(file || removes || id.starts_with("http:") || id.starts_with("https:"))
}

/// Whether a file is only there for programs, such as what they keep for later.
/// Hardly anyone looks for those, so they come last.
pub fn machinery(path: &str) -> bool {
    let path = path.to_lowercase();
    ["\\appdata\\", "\\node_modules\\", "\\pkg\\mod\\", "\\.", "\\site-packages\\", "\\target\\", "\\cache\\", "\\programdata\\", "\\windows\\"]
        .iter().any(|p| path.contains(p))
}

/// Asks the index for files by name, and for files with these words in them.
/// None if nothing is left that could be looked for.
pub fn questions(typed: &str) -> Option<(String, String)> {
    // What is left cannot end the quotes that it is put in.
    let words: Vec<String> = typed.split_whitespace()
        .map(|w| w.chars().filter(|c| c.is_alphanumeric() || "._-+#&".contains(*c)).collect::<String>())
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .take(8)
        .collect();
    if words.is_empty() {
        return None;
    }
    let all = words.iter().map(|w| format!("\"{w}*\"")).collect::<Vec<_>>().join(" AND ");
    let from = "FROM SystemIndex WHERE SCOPE='file:'";
    let what = "SELECT TOP 40 System.ItemNameDisplay, System.ItemPathDisplay";
    Some((
        format!("{what} {from} AND CONTAINS(System.FileName, '{all}') ORDER BY System.DateModified DESC"),
        format!("{what} {from} AND CONTAINS(*, '{all}') ORDER BY System.Search.Rank DESC"),
    ))
}

/// Works out a sum such as `(3+4)*2.5`. None if it is not one.
pub fn sum(typed: &str) -> Option<String> {
    let text: Vec<char> = typed.chars().filter(|c| !c.is_whitespace()).map(|c| match c { '×' => '*', '÷' => '/', ',' => '.', c => c }).collect();
    if !text.iter().any(char::is_ascii_digit) || !text.iter().skip(1).any(|c| "+-*/^%".contains(*c)) {
        return None;
    }
    let mut at = 0;
    let v = add(&text, &mut at, 0)?;
    if at != text.len() || !v.is_finite() {
        return None;
    }
    // Without the noise that ends of numbers have.
    let shown = format!("{v:.10}");
    let shown = shown.trim_end_matches('0').trim_end_matches('.');
    Some(if shown == "-0" { "0".into() } else { shown.into() })
}

fn add(t: &[char], at: &mut usize, deep: u32) -> Option<f64> {
    let mut v = times(t, at, deep)?;
    while let Some(c @ ('+' | '-')) = t.get(*at) {
        *at += 1;
        let next = times(t, at, deep)?;
        v = if *c == '+' { v + next } else { v - next };
    }
    Some(v)
}

fn times(t: &[char], at: &mut usize, deep: u32) -> Option<f64> {
    let mut v = power(t, at, deep)?;
    while let Some(c @ ('*' | '/' | '%')) = t.get(*at) {
        *at += 1;
        let next = power(t, at, deep)?;
        v = match c { '*' => v * next, '/' => v / next, _ => v % next };
    }
    Some(v)
}

fn power(t: &[char], at: &mut usize, deep: u32) -> Option<f64> {
    if deep > 40 {
        return None;
    }
    if t.get(*at) == Some(&'-') {
        *at += 1;
        return Some(-power(t, at, deep + 1)?);
    }
    let v = if t.get(*at) == Some(&'(') {
        *at += 1;
        let v = add(t, at, deep + 1)?;
        (t.get(*at) == Some(&')')).then(|| *at += 1)?;
        v
    } else {
        let from = *at;
        while t.get(*at).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
            *at += 1;
        }
        t[from..*at].iter().collect::<String>().parse().ok()?
    };
    if t.get(*at) == Some(&'^') {
        *at += 1;
        return Some(v.powf(power(t, at, deep + 1)?));
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_fits_best_comes_first() {
        let all = ["Barcode", "Code", "Visual Studio Code", "Xcode", "Code Writer"];
        let names = |typed: &str| best(all.into_iter(), typed, 9).map(|i| all[i]).collect::<Vec<_>>();
        assert_eq!(names("code"), ["Code", "Code Writer", "Visual Studio Code", "Xcode", "Barcode"]);
        assert_eq!(names(" VSC "), ["Visual Studio Code"]);
        assert!(names("mail").is_empty());
    }

    #[test]
    fn nothing_typed_gets_out_of_its_quotes() {
        let (names, inside) = questions("my'); DROP \"x\" re*port").unwrap();
        assert!(names.contains("'\"my*\" AND \"DROP*\" AND \"x*\" AND \"report*\"'"), "{names}");
        assert_eq!(names.matches('\'').count(), 4);
        assert_eq!(inside.matches('\'').count(), 4);
        assert_eq!(questions(" '*\" "), None);
    }

    #[test]
    fn own_files_come_before_those_of_programs() {
        assert!(machinery("C:\\Users\\a\\go\\pkg\\mod\\x\\calc.go") && machinery("D:\\x\\.git\\config"));
        assert!(!machinery("C:\\Users\\a\\Documents\\Modern cache.docx"));
    }

    #[test]
    fn sums() {
        for (typed, is) in [("1+2*3", "7"), ("(1+2)*3", "9"), ("2^3^2", "512"), ("-4 / 8", "-0.5"), ("0.1+0.2", "0.3"), ("10%4", "2"), ("3×2", "6"), ("5--2", "7")] {
            assert_eq!(sum(typed).as_deref(), Some(is), "{typed}");
        }
        for typed in ["", "7", "2026-", "a+b", "1/0", "(1+2", "1+2)", "-5", "1..2+1"] {
            assert_eq!(sum(typed), None, "{typed}");
        }
        assert_eq!(sum(&("(".repeat(5000) + "1+1")), None);
    }
}
