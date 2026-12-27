//! The icon of a website, asked from that website only. Of a link nothing but
//! the name of its site is used, as opening the link itself could do something.

use super::picture;
use super::shelf::Thumb;
use super::web::fetch;
use std::collections::HashMap;
use std::io::Error;
use std::sync::Mutex;

/// Most bytes of a start page that are searched, and of an icon.
const PAGE: usize = 512 << 10;
const ICON: usize = 512 << 10;
/// Icons that are tried before giving up.
const TRIES: usize = 4;

/// What was found so far, also that there was nothing.
static FOUND: Mutex<Option<HashMap<String, Option<Thumb>>>> = Mutex::new(None);

/// The name of the site in an address, without a port or a user.
pub fn host(link: &str) -> Option<&str> {
    let rest = link.split_once("://")?.1;
    let whole = rest.split(['/', '?', '#']).next()?;
    let name = whole.rsplit('@').next()?;
    let name = name.split(':').next()?;
    (!name.is_empty()).then_some(name)
}

/// Whether it is a site on the internet, and not something in this network.
fn public(host: &str) -> bool {
    let last = host.rsplit('.').next().unwrap_or_default();
    let inside = ["local", "localhost", "lan", "home", "internal", "intranet", "corp", "arpa", "test"];
    let plain = host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
    // Numbers at the end are an address of a computer.
    plain && host.contains('.') && !last.is_empty() && !last.bytes().any(|b| b.is_ascii_digit() && !last.starts_with("xn--"))
        && !inside.contains(&last.to_ascii_lowercase().as_str())
}

/// The icon of the site that this link leads to. Takes a while, and needs a
/// thread that `picture::prepare` was called on.
pub fn of(link: &str) -> Option<Thumb> {
    // On a port of its own it is seldom a public site.
    let own = link.split_once("://")?.1.split(['/', '?', '#']).next()?.contains(':');
    let host = host(link).filter(|h| public(h) && !own)?.to_ascii_lowercase();
    let mut known = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = known.get_or_insert_default().get(&host) {
        return found.clone();
    }
    drop(known);
    let found = look(&host);
    known = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    known.get_or_insert_default().insert(host, found.clone());
    found
}

fn look(host: &str) -> Option<Thumb> {
    let page = String::from_utf8_lossy(&get(host, "/", PAGE, true).unwrap_or_default()).into_owned();
    let mut all = named(&page, host);
    all.push((host.into(), "/favicon.ico".into()));
    all.into_iter().take(TRIES).find_map(|(host, path)| {
        let bytes = get(&host, &path, ICON, false).ok()?;
        picture::thumb(&largest(&bytes).unwrap_or(bytes))
    })
}

/// A file of a site. `part` is true if its start is enough.
fn get(host: &str, path: &str, most: usize, part: bool) -> std::io::Result<Vec<u8>> {
    let mut all = vec![];
    let done = fetch(host, path, usize::MAX, &mut |more| {
        all.extend_from_slice(more);
        if all.len() > most { Err(Error::other("enough")) } else { Ok(()) }
    });
    if part && !all.is_empty() { Ok(all) } else { done.map(|()| all) }
}

/// The value of something in a tag, whichever quotes it has.
fn value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let small = tag.to_ascii_lowercase();
    let mut from = 0;
    loop {
        let at = from + small[from..].find(name)?;
        from = at + name.len();
        let before = small[..at].chars().next_back();
        let rest = tag[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=').filter(|_| before.is_some_and(|c| c.is_whitespace() || c == '"' || c == '\'')) else { continue };
        let rest = rest.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''));
        return match quote {
            Some(q) => rest[1..].split(q).next(),
            None => rest.split(|c: char| c.is_whitespace() || c == '>').next(),
        };
    }
}

/// The icons that a page names, the best first, as site and path.
fn named(page: &str, host: &str) -> Vec<(String, String)> {
    let mut all = vec![];
    // A tag may be written in any case, and that keeps every place the same.
    let small = page.to_ascii_lowercase();
    for (at, _) in small.match_indices("<link") {
        let Some(end) = small[at..].find('>') else { break };
        let tag = &page[at..at + end];
        let (Some(rel), Some(href)) = (value(tag, "rel"), value(tag, "href")) else { continue };
        let rel = rel.to_ascii_lowercase();
        let touch = rel.contains("apple-touch-icon");
        if !touch && !rel.split_whitespace().any(|r| r == "icon") {
            continue;
        }
        let kind = value(tag, "type").unwrap_or_default().to_ascii_lowercase();
        // These cannot be drawn here.
        if kind.contains("svg") || href.split(['?', '#']).next().is_some_and(|p| p.to_ascii_lowercase().ends_with(".svg")) {
            continue;
        }
        let side: u32 = value(tag, "sizes").and_then(|s| s.split(['x', 'X']).next()?.trim().parse().ok()).unwrap_or(if touch { 180 } else { 16 });
        let Some(place) = place(&href.trim().replace("&amp;", "&"), host) else { continue };
        // Large enough is best, and among those the smallest.
        let rank = if side >= 64 { (0, side) } else { (1, u32::MAX - side) };
        all.push((rank, place));
    }
    all.sort_by_key(|a| a.0);
    all.dedup_by(|a, b| a.1 == b.1);
    all.into_iter().map(|a| a.1).take(TRIES - 1).collect()
}

/// Where a path on the start page of `host` leads.
fn place(href: &str, host: &str) -> Option<(String, String)> {
    let lower = href.to_ascii_lowercase();
    let there = if lower.starts_with("https://") { Some(&href[8..]) } else { href.strip_prefix("//") };
    let (site, path) = match there {
        Some(rest) => match rest.find('/') {
            Some(at) => (rest[..at].to_ascii_lowercase(), rest[at..].to_string()),
            None => return None,
        },
        // Such as data: or http:.
        None if href.split(['/', '?', '#']).next().is_some_and(|p| p.contains(':')) => return None,
        None => (host.into(), format!("/{}", href.trim_start_matches("./").trim_start_matches('/'))),
    };
    let good = public(&site) && !path.contains(|c: char| c.is_whitespace() || c.is_control());
    good.then_some((site, path))
}

/// The largest picture of an icon file, as a file with only that.
fn largest(ico: &[u8]) -> Option<Vec<u8>> {
    let short = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?) as usize);
    if (short(0)?, short(2)?) != (0, 1) {
        return None;
    }
    let side = |i: usize| ico.get(6 + i * 16).map(|s| if *s == 0 { 256 } else { u32::from(*s) });
    let at = 6 + (0..usize::from(short(4)?)).max_by_key(|i| (side(*i), short(6 + i * 16 + 6)))? * 16;
    let (size, from) = (long(at + 8)?, long(at + 12)?);
    let picture = ico.get(from..from.checked_add(size)?)?;
    if picture.starts_with(b"\x89PNG") {
        return Some(picture.to_vec());
    }
    let mut one = vec![0, 0, 1, 0, 1, 0];
    one.extend_from_slice(ico.get(at..at + 12)?);
    one.extend_from_slice(&22u32.to_le_bytes());
    one.extend_from_slice(picture);
    Some(one)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_known_by_its_link() {
        assert_eq!(host("https://user:pw@www.example.com:8080/a?b@c#d"), Some("www.example.com"));
        assert_eq!((host("https://"), host("nothing")), (None, None));
        for good in ["example.com", "a.b-c.co.uk", "xn--bcher-kva.example", "example.xn--p1ai"] {
            assert!(public(good), "{good}");
        }
        for inside in ["localhost", "192.168.1.1", "nas", "printer.local", "a.internal", "[::1]", "10.0.0.5", ""] {
            assert!(!public(inside), "{inside}");
        }
        // Nothing is asked of these, so this is quick.
        assert!(of("http://192.168.1.1/admin").is_none() && of("https://example.com:8443/").is_none());
    }

    #[test]
    fn the_best_icon_of_a_page_comes_first() {
        let page = r#"<HEAD><link rel="stylesheet" href="/a.css"><LINK REL='shortcut icon' HREF='/small.ico'>
            <link rel=icon type="image/svg+xml" href="/x.svg"><link rel="icon" sizes="96x96" href="img/96.png?v=1&amp;b=2">
            <link rel="mask-icon" href="/mask.png"><link href="//cdn.example.net/touch.png" rel="apple-touch-icon">"#;
        let own = |path: &str| ("example.com".to_string(), path.to_string());
        assert_eq!(named(page, "example.com"), [own("/img/96.png?v=1&b=2"), ("cdn.example.net".into(), "/touch.png".into()), own("/small.ico")]);
        for odd in ["<link rel=icon href=data:image/png;base64,xx>", "<link rel=icon href=//localhost/a.png>", "<link rel=icon", "<link href='/a'>", ""] {
            assert!(named(odd, "example.com").is_empty(), "{odd}");
        }
    }

    #[test]
    fn the_largest_picture_of_an_icon_file_is_used() {
        let entry = |side: u8, size: u32, from: u32| [&[side, side, 0, 0, 1, 0, 32, 0][..], &size.to_le_bytes(), &from.to_le_bytes()].concat();
        let png = b"\x89PNG and more";
        let file = [&[0, 0, 1, 0, 2, 0][..], &entry(16, 4, 38), &entry(0, png.len() as u32, 42), b"tiny", png].concat();
        assert_eq!(largest(&file).unwrap(), png);
        let file = [&[0, 0, 1, 0, 1, 0][..], &entry(16, 4, 22), b"tiny"].concat();
        assert_eq!(largest(&file).unwrap(), file);
        assert!(largest(b"\x89PNG").is_none() && largest(&file[..24]).is_none() && largest(&[]).is_none());
    }

    /// Needs the network: `cargo test -p skylight -- --ignored real_sites`.
    #[test]
    #[ignore]
    fn real_sites_have_an_icon() {
        picture::prepare();
        for link in ["https://github.com/COPPSARY/skylight", "https://www.wikipedia.org/", "https://www.youtube.com/watch?v=x"] {
            let (pixels, side) = of(link).unwrap_or_else(|| panic!("{link}"));
            assert!(side >= 16 && pixels.len() == (side * side * 4) as usize, "{link}");
        }
    }
}
