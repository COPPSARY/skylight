//! Where everything is: the sections on the side, and the tabs of each.

use super::*;

pub(super) struct Section {
    pub name: &'static str,
    pub icon: &'static Icon,
    pub tint: Rgb,
    /// Its pages, with what the tab of each says.
    pub tabs: &'static [(Page, &'static str)],
}

pub(super) const SECTIONS: [Section; 8] = [
    Section {
        name: "Look", icon: &icons::DROP, tint: (0.35, 0.34, 0.84),
        tabs: &[(Page::Look, "Themes"), (Page::Colours, "Colours"), (Page::Extras, "Extras")],
    },
    Section {
        name: "Island", icon: &icons::ISLAND, tint: (0.3, 0.3, 0.33),
        tabs: &[(Page::Island, "Shape"), (Page::Showing, "Showing"), (Page::Bar, "Bar"), (Page::Movement, "Movement")],
    },
    Section {
        name: "Notifications", icon: &icons::BELL, tint: (1.0, 0.27, 0.23),
        tabs: &[(Page::Notices, "Apps"), (Page::System, "System")],
    },
    Section {
        name: "Connections", icon: &icons::PLUG, tint: (0.19, 0.72, 0.35),
        tabs: &[(Page::Talk, "Chat"), (Page::Ai, "AI tools")],
    },
    Section {
        name: "Cards", icon: &icons::STAR, tint: (1.0, 0.58, 0.0),
        tabs: &[
            (Page::Music, "Music"), (Page::Focus, "Focus"), (Page::Todo, "To-do"), (Page::Calendar, "Calendar"), (Page::Clips, "Clipboard"),
            // The other systems have no shelf yet.
            #[cfg(windows)]
            (Page::Shelf, "Shelf"),
        ],
    },
    Section { name: "Pet", icon: &icons::PAW, tint: (0.93, 0.36, 0.6), tabs: &[(Page::Pet, "Pet")] },
    Section {
        name: "Plugins", icon: &icons::BOLT, tint: (0.55, 0.36, 0.9),
        tabs: &[(Page::Plugins, "Installed"), (Page::Store, "Browse")],
    },
    Section {
        name: "General", icon: &icons::MIXER, tint: (0.45, 0.45, 0.5),
        tabs: &[(Page::General, "General"), (Page::Launcher, "Launcher"), (Page::Keys, "Shortcuts")],
    },
];

/// Everything a section or a tab is called.
#[cfg(test)]
pub fn names() -> impl std::iter::Iterator<Item = &'static str> {
    SECTIONS.iter().flat_map(|s| std::iter::once(s.name).chain(s.tabs.iter().map(|t| t.1)))
}

/// The section that a page is in. The studio is reached from the themes.
pub(super) fn section(page: Page) -> usize {
    let page = match page {
        Page::Studio | Page::Editor => Page::Look,
        Page::Plugin => Page::Plugins,
        _ => page,
    };
    SECTIONS.iter().position(|s| s.tabs.iter().any(|t| t.0 == page)).unwrap_or(0)
}

/// The tabs above a page. The studio, the search and a page that is alone have none.
pub(super) fn tabs(page: Page) -> &'static [(Page, &'static str)] {
    let all = SECTIONS[section(page)].tabs;
    if all.len() < 2 || matches!(page, Page::Studio | Page::Editor | Page::Plugin | Page::Search) { &[] } else { all }
}

/// Where each tab is. They end beside the button to close.
pub(super) fn tab_areas(page: Page) -> Vec<Area> {
    let widths: Vec<f32> = tabs(page).iter().map(|t| units(tr(t.1)) * 7.4 + 28.0).collect();
    let mut x = CLOSE.0 - 12.0 - widths.iter().sum::<f32>();
    widths.into_iter().map(|w| { x += w; (x - w, TABS_AT, w, TABS_H) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_one_tab() {
        let all: Vec<Page> = SECTIONS.iter().flat_map(|s| s.tabs).map(|t| t.0).collect();
        for (i, page) in all.iter().enumerate() {
            assert!(!all[i + 1..].contains(page), "{page:?}");
            assert!(SECTIONS[section(*page)].tabs.iter().any(|t| t.0 == *page));
        }
        // All but the quick menu, the search, and the studio with its editor.
        assert_eq!(all.len(), if cfg!(windows) { 23 } else { 22 });
        assert!(SIDE_Y + SECTIONS.len() as f32 * TAB < SIZE.1);
    }

    #[test]
    fn tabs_leave_room_for_the_title() {
        for s in &SECTIONS {
            let areas = tab_areas(s.tabs[0].0);
            assert!(areas.first().is_none_or(|a| a.0 >= X + units(s.name) * 13.0), "{}", s.name);
            assert!(areas.windows(2).all(|a| (a[0].0 + a[0].2 - a[1].0).abs() < 0.01));
        }
    }
}
