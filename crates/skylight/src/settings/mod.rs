//! The settings window. The app decides what is on each page; this draws it
//! and says what was changed. Changes show on the island at once.

use crate::custom::{CustomStore, CustomTheme, CustomTile};
use crate::guide::{Button, Shown, Step};
use crate::i18n::{fill, tr};
use crate::pets::{Animal, COLUMNS, NICKNAME, ROWS};
use crate::render::icons::{self, Icon};
use crate::render::text::{style, Align};
use crate::sources::behind::Shot;
use crate::sources::bluetooth::{self, called, Device};
use crate::sources::picture;
use crate::sources::plugins::{Act, Listed, Mark};
use crate::theme::{from_hsv, rgb, to_hsv, Back, Corner, Kit, Theme, LIGHT, PRESETS};
use crate::angel;
use crate::ribbon;
use crate::theme;
use crate::tree;
use crate::ui::{Canvas, Layer, Ui};
use crate::views::call::AMBER;
use crate::views::controls::{BLUE, GREEN, SWITCH};
use crate::views::guide::{Guide, SIZE as ART};
use crate::views::held::Stage;
use crate::views::menu::{End, Named, Page, Pick, Row, Slide, Which};
use crate::views::pet::dot;
use crate::views::parts::{self, icon, tinted};
use crate::views::roll::{self, Glide};
use crate::views::touch::{run1, Bead, Thumb};
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};
use skylight_model::{Film, Thing};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::Vector3;
use windows::UI::Composition::{ContainerVisual, Visual};

mod draw;
mod find;
mod glass;
mod list;
mod live;
mod map;
#[cfg(test)]
pub use map::names;
pub use find::results;
mod pets;
mod studio;
mod themes;
use glass::Glass;
#[cfg(windows)]
pub use glass::haze;
use list::*;
use live::*;
use map::*;
use pets::*;
use studio::*;
use themes::*;

#[cfg_attr(windows, path = "../windows/settings.rs")]
#[cfg_attr(target_os = "macos", path = "../mac/settings.rs")]
#[cfg_attr(target_os = "linux", path = "../linux/settings.rs")]
mod frame;
pub use frame::{Frame, Proc};
#[cfg(windows)]
pub use frame::follow;

/// Keys as Windows numbers them.
pub const ESCAPE: u32 = 0x1b;
const ENTER: u32 = 0x0d;
const BACK: u32 = 0x08;
const DELETE: u32 = 0x2e;

const SIZE: (f32, f32) = (820.0, 600.0);
const SIDE: f32 = 196.0;
const TAB: f32 = 44.0;
const SIDE_Y: f32 = 108.0;
/// The field to search in, above the sections.
const FIND: Area = (10.0, 60.0, SIDE - 20.0, 34.0);
/// The tabs of a section, beside its title.
const TABS_AT: f32 = 17.0;
const TABS_H: f32 = 32.0;
const CLOSE: Area = (SIZE.0 - 44.0, 19.0, 28.0, 28.0);
const PAD: f32 = 26.0;
/// Where the page starts, and how wide it is.
const X: f32 = SIDE + PAD;
const W: f32 = SIZE.0 - SIDE - PAD * 2.0;
const HEAD_Y: f32 = 66.0;
/// What scrolls lies right of the side and below the title.
const PAGE: (f32, f32) = (SIDE, HEAD_Y - 14.0);
const INSET: f32 = 16.0;
const SLIDER: f32 = 200.0;
const TILES: usize = 5;
const TILE: (f32, f32) = ((W - 2.0 * INSET - 12.0 * 4.0) / 5.0, 92.0);
/// The same for the pets.
const PETS: usize = 6;
const PET: (f32, f32) = ((W - 2.0 * INSET - 10.0 * 5.0) / 6.0, 80.0);
const RED: (f32, f32, f32) = (1.0, 0.27, 0.23);
/// Red-400 (#F87171) and Red-600 (#DC2626) for custom-theme deletion UI.
const RED_400: Rgb = (0.973, 0.443, 0.443);
const RED_600: Rgb = (0.863, 0.149, 0.149);
const MODAL: (f32, f32) = (380.0, 224.0);
const PREVIEW_H: f32 = 148.0;
const CUSTOM_ROW_H: f32 = 72.0;
const SHAPE_H: f32 = 76.0;

/// The colour of the logo.
const SKY: Rgb = (0.25, 0.64, 1.0);

type Rgb = (f32, f32, f32);
/// How strong the ink of less important text is.
const QUIET: f32 = 0.62;
/// A box: x, y, width and height.
type Area = (f32, f32, f32, f32);

/// The guide, from its top: way back, warning, title, text, drawing, buttons.
const WARN: f32 = 42.0;
const TITLE_Y: f32 = 32.0;
const DRAWING_Y: f32 = 94.0;
const MAIN_H: f32 = 42.0;
const GUIDE: f32 = 500.0;
const LINK: f32 = 68.0;
/// The logo of a plugin, and the switch beside it.
const BADGE: f32 = 38.0;
/// A click this soon after the page turned by itself was meant for the page
/// before. Coming back to the window turns it, often with that same click.
const SETTLE: Duration = Duration::from_millis(350);

pub enum Item {
    /// Starts a new group, with a small title above it.
    Head(&'static str),
    /// The same, with a title that a plugin gave it.
    Group(String),
    Row(Row),
    Slide { label: Cow<'static, str>, note: String, unit: Cow<'static, str>, range: (u32, u32), at: u32, what: Slide },
    Choice { label: Cow<'static, str>, note: String, options: Vec<Cow<'static, str>>, at: Option<usize>, what: Which },
    /// One of several, from a list that opens on a click.
    List { label: Cow<'static, str>, note: String, options: Vec<Cow<'static, str>>, at: Option<usize>, what: Which },
    /// Built-in themes, followed by user-created custom themes, followed by the
    /// special `Custom` tile (always last).
    Themes {
        active_preset: Option<usize>,
        active_custom: Option<String>,
        custom: Vec<CustomTile>,
    },
    /// The shapes, drawn, to click on one.
    Shapes { options: Vec<(Corner, Pick)>, at: Corner },
    /// Top navigation bar for Custom Theme Studio library and editor.
    StudioBar {
        back: Page,
        action: Option<(&'static str, Pick)>,
    },
    /// One custom theme entry inside the Studio library.
    CustomRow {
        theme: CustomTheme,
        active: bool,
    },
    /// Live preview card inside the Custom Theme Studio editor.
    Preview(CustomTheme),
    /// Inline rename input for a theme.
    RenameField {
        target: Named,
        name: String,
    },
    /// A text of a plugin to type, or a secret. That shows only that it is there.
    Input { label: String, note: String, value: String, hint: String, secret: bool, target: Named },
    /// All pets, the one on the bar, and their nicknames.
    /// `now` is the chosen one, and `at` the one with the glass on it, which is
    /// another only while a press is dragged over them.
    Pets { at: Option<Animal>, now: Option<Animal>, names: Vec<(Animal, String)> },
    /// All kinds of devices, to click on one and see how it comes in.
    Things,
    /// A shortcut, by its place in the settings.
    Key { label: &'static str, value: String, which: usize },
    /// Something to connect: its name, how that is going, and the button.
    Link { label: String, note: String, good: Option<bool>, button: Button },
    /// A plugin: what it says about itself, its command, and its switch.
    Plugin(Box<Listed>),
    /// A line of plain text that explains something.
    Hint(String),
    /// Says which page the results below it are on, and leads there.
    Path(Page),
    /// One step of the guide. It has the page to itself.
    Guide(Box<Shown>),
}

impl Item {
    fn height(&self) -> f32 {
        match self {
            Self::Head(title) if title.is_empty() => 16.0,
            Self::Group(title) if title.is_empty() => 16.0,
            Self::Head(_) | Self::Group(_) => 40.0,
            Self::Row(r) if !r.note.is_empty() => 56.0,
            Self::Choice { note, .. } | Self::Slide { note, .. } | Self::List { note, .. } if !note.is_empty() => 58.0,
            Self::Link { .. } => LINK,
            Self::Plugin(p) => if p.about.text.is_empty() { 66.0 } else { 85.0 },
            Self::Hint(_) => 34.0,
            Self::Input { note, .. } => if note.is_empty() { 50.0 } else { 58.0 },
            Self::Path(_) => 44.0,
            Self::Guide(_) => GUIDE,
            Self::Themes { custom, .. } => {
                let total = PRESETS.len() + custom.len() + 1;
                INSET * 2.0 + (TILE.1 + 10.0) * total.div_ceil(TILES) as f32 - 10.0
            }
            Self::StudioBar { .. } => 44.0,
            Self::Shapes { .. } => SHAPE_H,
            Self::CustomRow { .. } => CUSTOM_ROW_H,
            Self::Preview(_) => PREVIEW_H,
            Self::RenameField { .. } => 54.0,
            Self::Pets { .. } => INSET * 2.0 + STAGE + (ANIMAL + 10.0) * (Animal::ALL.len() + 1).div_ceil(PETS) as f32 - 10.0,
            Self::Things => INSET * 2.0 + (PET.1 + 10.0) * Thing::ALL.len().div_ceil(PETS) as f32 - 10.0,
            _ => 46.0,
        }
    }
}

/// What is lit below the pointer: a section, a tab, something on the page, and
/// whether a button lies over it all.
type Lit = (Option<usize>, Option<usize>, Option<(usize, usize)>, bool);

/// A device as it stands on its card, in the middle of a square.
fn still(thing: Thing, side: u32) -> Vec<u8> {
    let high = (side as f32 / 1.42) as u32;
    let model = thing.model(Device::example(thing).look().1);
    let mut film = Film::new((side, high));
    model.draw(&mut film, model.long);
    let mut pixels = vec![0; (side * side * 4) as usize];
    let from = ((side - high) / 2 * side * 4) as usize;
    let picture = film.picture().pixels;
    pixels[from..from + picture.len()].copy_from_slice(&picture);
    pixels
}

/// Whether all of a row does something, and lights up for it. Not one with a
/// switch, which answers by itself.
fn presses(item: &Item) -> bool {
    match item {
        Item::Row(row) => row.pick.is_some() && !matches!(row.end, End::Switch(_)),
        // One without settings has only its switch.
        Item::Plugin(p) => p.command.is_some() && !p.alone && !p.settings.is_empty(),
        _ => false,
    }
}

/// The section at a place on the side.
fn beside(x: f32, y: f32) -> Option<usize> {
    ((0.0..SIDE).contains(&x) && y >= SIDE_Y).then(|| ((y - SIDE_Y) / TAB) as usize).filter(|i| *i < SECTIONS.len())
}

/// A press on something that counts once it is let go there.
struct Aim {
    at: (f32, f32),
    /// Where that is in the window, and what it does. Without a button there it is
    /// only the place that was pressed.
    area: Area,
    what: Option<Pick>,
    /// What looked different then.
    lit: Lit,
    /// The switch that is held, by item, how far it is pulled, and the most it was.
    turns: Option<(usize, f32, f32)>,
}

/// Let go this far beside it, it still counts. A hand that shakes less than this
/// does not pull a switch.
const NEAR: f32 = 18.0;
const PULLED: f32 = 6.0;
/// So far beside a switch it still counts.
const EASY: f32 = 6.0;

/// What a press can be dragged along, to choose where it is let go.
#[derive(Clone, Copy)]
enum Along {
    Side,
    Tabs,
    /// Pills or tiles on the page, by item.
    Item(usize),
}

/// The one of these areas that is under the pointer, or else closest to it.
fn closest(areas: impl Iterator<Item = Area>, (x, y): (f32, f32)) -> Option<usize> {
    let away = |(left, top, w, h): Area| {
        let (dx, dy) = ((left - x).max(x - left - w).max(0.0), (top - y).max(y - top - h).max(0.0));
        dx * dx + dy * dy
    };
    areas.map(away).enumerate().min_by(|a, b| a.1.total_cmp(&b.1)).map(|a| a.0)
}

/// Where the glass lies on a section at the side.
fn side_glass(i: usize) -> Area {
    (10.0, SIDE_Y + i as f32 * TAB + 3.0, SIDE - 20.0, TAB - 6.0)
}

/// Buttons that lie on the themes to choose from: the bin on one of the user's own,
/// and the tile that makes another.
fn small_ones(item: &Item, y: f32) -> Vec<(Area, Pick)> {
    let Item::Themes { custom, .. } = item else { return vec![] };
    let bins = custom.iter().enumerate().map(|(n, t)| (delete_icon_area(theme_tile_area(y, PRESETS.len() + n)), Pick::AskDeleteCustom(t.id.clone(), t.name.clone())));
    let more = theme_tile_area(y, PRESETS.len() + custom.len());
    bins.chain([((more.0, more.1, more.2, TILE.1), Pick::OpenStudio)]).collect()
}

/// What an item has to choose one of, where each is and what it picks.
fn tiles(item: &Item, r: Range<f32>) -> Vec<(Area, Pick)> {
    match item {
        // All of the row counts, above and below the pills too.
        Item::Choice { options, what, .. } => choice_areas(options, 0.0)
            .into_iter()
            .enumerate()
            .map(|(n, a)| ((a.0, r.start, a.2, r.end - r.start), Pick::Choose(*what, n)))
            .collect(),
        Item::Shapes { .. } => buttons(item, r.start),
        Item::Pets { .. } => buttons(item, r.start).into_iter().filter(|b| matches!(b.1, Pick::Pet(_))).collect(),
        Item::Themes { custom, .. } => (0..PRESETS.len())
            .map(Pick::Theme)
            .chain(custom.iter().map(|t| Pick::CustomTheme(t.id.clone())))
            .enumerate()
            .map(|(n, pick)| {
                let tile = theme_tile_area(r.start, n);
                ((tile.0, tile.1, tile.2, TILE.1), pick)
            })
            .collect(),
        _ => vec![],
    }
}

/// Width of a button, from the text in it.
fn wide(text: &str) -> f32 {
    units(text) * 7.6 + 36.0
}

/// Character count where CJK and full-width glyphs count for almost two Latin ones,
/// and Khmer signs above or below a letter for none.
pub fn units(text: &str) -> f32 {
    let mut before = ' ';
    text.chars().map(|c| {
        // The letter after a coeng goes below the one before it.
        let below = std::mem::replace(&mut before, c) == '\u{17d2}';
        match c {
            '\u{200b}' | '\u{17b7}'..='\u{17bd}' | '\u{17c6}' | '\u{17c9}'..='\u{17d3}' => 0.0,
            '\u{1780}'..='\u{17b3}' if below => 0.3,
            '\u{1780}'..='\u{17ff}' => 1.3,
            _ if fullwidth(c) => 1.85,
            _ => 1.0,
        }
    }).sum()
}

fn fullwidth(c: char) -> bool {
    matches!(c as u32,
        0x2e80..=0x303f | 0x3040..=0x9fff | 0xac00..=0xd7af | 0xf900..=0xfaff
        | 0xff00..=0xff60 | 0xffe0..=0xffe6 | 0x20000..=0x3ffff)
}

fn inside((x, y, w, h): Area, (px, py): (f32, f32)) -> bool {
    (x..x + w).contains(&px) && (y..y + h).contains(&py)
}

/// Where the main button of a guide is, with the quiet one under it.
fn under(s: &Shown, y: f32) -> (Area, Area) {
    let top = y + drawing(s) + ART.1 + 14.0;
    let centred = |w: f32, y, h| (X + (W - w) / 2.0, y, w, h);
    (centred(wide(&s.main.text).max(250.0), top, MAIN_H), centred(s.other.as_ref().map_or(0.0, |b| wide(&b.text)), top + MAIN_H + 5.0, 28.0))
}

fn drawing(s: &Shown) -> f32 {
    DRAWING_Y + if s.warn.is_some() { WARN } else { 0.0 }
}

/// The buttons of an item that starts at `y`, and what each one does.
fn buttons(item: &Item, y: f32) -> Vec<(Area, Pick)> {
    match item {
        Item::Path(page) => vec![((X, y + 12.0, W, 28.0), Pick::Page(*page))],
        Item::Link { button, .. } => {
            let w = wide(&button.text);
            vec![((X + W - INSET - w, y + LINK / 2.0 - 17.0, w, 34.0), button.pick.clone())]
        }
        Item::Plugin(p) => {
            // The command has the whole width below, so that all of it is seen.
            let right = X + W - INSET - if p.command.is_some() { SWITCH.0 + 10.0 } else { 0.0 };
            let act = act(p, right, y);
            let right = act.as_ref().map_or(right, |a| a.0.0 - 6.0);
            let act = act.and_then(|(area, act)| if let Act::Do { pick, .. } = act { Some((area, pick.clone())) } else { None });
            // A button that leads to the website needs no arrow beside it.
            let there = matches!(act, Some((_, Pick::PluginSite(_))));
            let set = (!p.settings.is_empty() && !p.alone).then(|| Pick::PluginSettings(p.id.clone()));
            let gear = set.clone().map(|s| ((right - 28.0, y + 10.0, 28.0, 28.0), s));
            let right = right - if gear.is_some() { 30.0 } else { 0.0 };
            let site = p.about.website.clone().filter(|_| !there).map(|w| ((right - 28.0, y + 10.0, 28.0, 28.0), Pick::PluginSite(w)));
            // The row opens its settings if it has any.
            let whole = (X, y, W, item.height());
            let end = X + W - INSET - SWITCH.0;
            let switch = (end - 8.0, y, SWITCH.0 + INSET + 8.0, 48.0);
            let turn = p.command.clone().map(|c| (switch, Pick::Plugin(p.id.clone(), c)));
            act.into_iter().chain(gear).chain(site).chain(turn).chain(set.map(|s| (whole, s))).collect()
        }
        Item::Input { value, secret, target, .. } => {
            let Named::Plugin(id, field) = target else { return vec![] };
            let bin = *secret && !value.is_empty();
            let right = X + W - INSET - if bin { 34.0 } else { 0.0 };
            let top = y + (item.height() - 34.0) / 2.0;
            let mut all = vec![((right - 236.0, top, 236.0, 34.0), Pick::PluginType(id.clone(), field.clone()))];
            if bin {
                all.push(((right + 6.0, top + 3.0, 28.0, 28.0), Pick::PluginSet(id.clone(), field.clone(), "".into())));
            }
            all
        }
        Item::Guide(s) => {
            let back = s.step.before().map_or(Pick::Unguide, Pick::Guide);
            let (main, other) = under(s, y);
            let mut all = vec![((X - 8.0, y - 6.0, 76.0, 30.0), back), (main, s.main.pick.clone())];
            all.extend(s.other.as_ref().map(|b| (other, b.pick.clone())));
            all
        }
        // With half of the space between them, so that it does not flicker.
        Item::Pets { now, names, .. } => (0..=Animal::ALL.len())
            .map(|n| (pet_tile(y, n), Pick::Pet(pet(n))))
            .map(|((x, y, w, h), pick)| ((x - 5.0, y - 5.0, w + 10.0, h + 10.0), pick))
            .chain(now.map(|pet| (naming(y, nickname(names, pet)).0, Pick::NamePet(pet))))
            .collect(),
        Item::Shapes { options, .. } => {
            let gap = 6.0;
            let n = options.len() as f32;
            let w = (W - INSET * 2.0 - gap * (n - 1.0)) / n;
            options.iter().enumerate()
                .map(|(i, o)| ((X + INSET + i as f32 * (w + gap), y + 6.0, w, SHAPE_H - 12.0), o.1.clone()))
                .collect()
        }
        Item::StudioBar { back, action } => {
            let mut all = vec![((X + 6.0, y + 7.0, 82.0, 30.0), Pick::Page(*back))];
            if let Some((label, pick)) = action {
                let w = wide(label);
                all.push(((X + W - INSET - w, y + 6.0, w, 32.0), pick.clone()));
            }
            all
        }
        Item::CustomRow { theme, active } => {
            custom_row_buttons(theme, *active, y)
                .into_iter()
                .map(|(a, p, _, _)| (a, p))
                .collect()
        }
        Item::RenameField { target, .. } => {
            let w = 84.0;
            let btn = (X + W - INSET - w, y + 12.0, w, 30.0);
            let pick = match target {
                Named::Theme(id) => Pick::RenameCustom(id.clone()),
                _ => Pick::RenameDraft,
            };
            vec![(btn, pick)]
        }
        _ => vec![],
    }
}

/// What is on the right of a plugin that starts at `y`, and where.
fn act(p: &Listed, right: f32, y: f32) -> Option<(Area, &Act)> {
    let act = p.act.as_ref()?;
    let w = match act {
        Act::Do { text, .. } => units(text) * 7.2 + 28.0,
        Act::Say(text) => units(text) * 7.0 + 8.0,
    };
    Some(((right - w, y + 10.0, w, 28.0), act))
}

/// Widths of the parts of a choice, from the text in them.
fn parts(options: &[impl AsRef<str>]) -> Vec<f32> {
    options.iter().map(|o| units(o.as_ref()) * 7.1 + 22.0).collect()
}

pub struct Settings {
    pub frame: Frame,
    pub page: Page,
    /// The tab that was open last in each section.
    last: [Page; SECTIONS.len()],
    title: &'static str,
    items: Vec<Item>,
    theme: Theme,
    /// How far down the page is or will be, and how it gets there.
    scroll: f32,
    glide: Glide,
    /// Shows where on the page one is, after it moved. How long it was drawn.
    bar: Layer,
    barred: f32,
    at: Option<(f32, f32)>,
    /// Slider being held, by item.
    held: Option<usize>,
    /// How far beside the middle of its knob, and whether it moved since.
    off: f32,
    slid: bool,
    aim: Option<Aim>,
    /// What a press is choosing from, and the one it has reached.
    sweep: Option<(Along, usize)>,
    /// The list that is open, by item.
    unfolded: Option<usize>,
    /// Shortcut waiting for its keys.
    listening: Option<usize>,
    trouble: Option<&'static str>,
    glass: Glass,
    /// What is behind the window, as last seen.
    seen: Option<Box<Shot>>,
    /// The page, which scrolls: what is below its text, the text, and what is above.
    sheet: ContainerVisual,
    under: ContainerVisual,
    text: Layer,
    over: ContainerVisual,
    /// The open list, above all that moves on the page. Empty and tiny until then.
    fold: Layer,
    folded: bool,
    live: Live,
    /// Glass on what is pressed, and a light on the row below the pointer.
    bead: Bead,
    wash: Layer,
    /// The same for what does not scroll.
    top: Bead,
    /// The side and the title, with the thumbs below them.
    side: Layer,
    head: Layer,
    thumbs: [Thumb; 2],
    /// Asks before a theme is deleted, over all else. Empty and tiny until then.
    ask: Layer,
    /// Height of the page as it was drawn last.
    tall: f32,
    /// Where the light is, and whether the question was drawn.
    washed: Option<Area>,
    asked: bool,
    /// The pet on show, only while that is seen.
    pet: Option<Shows>,
    /// The moving drawing of a step, only while it is seen.
    art: Option<Guide>,
    /// The page turned without a click.
    turned: Option<Instant>,
    /// Pieces of the pictures that come with themes, and their size. Only there
    /// while a page shows them.
    samples: [Option<(Vec<u8>, u32)>; Kit::ALL.len()],
    /// How large they were read. 0 while there are none.
    pictured: u32,
    /// What the other themes are shown on.
    sky: Option<(Vec<u8>, u32)>,
    /// The devices, only while they are shown.
    things: Vec<(Vec<u8>, u32)>,
    /// Cached square thumbnails for custom theme images, keyed by theme ID.
    custom_thumbs: HashMap<String, (Option<String>, crate::theme::Spot, (Vec<u8>, u32))>,
    /// Centered delete confirmation modal: (theme_id, theme_name).
    pub delete_modal: Option<(String, String)>,
    /// Active inline rename input: what it is for, and the edited text.
    pub rename_edit: Option<(Named, String)>,
    /// Whether the entire inline rename text is selected (auto Ctrl+A on focus).
    pub rename_all_selected: bool,
    /// What was typed to search for, whether more goes there, and the page to go
    /// back to.
    query: String,
    typing: bool,
    before: Page,
    /// When a key last did something else than writing.
    used: Option<Instant>,
    /// The first half of a character that comes in two.
    half: Option<u16>,
    /// The draft's image, read once while its sliders move.
    draft_source: Option<(String, Vec<u8>, (u32, u32))>,
}

impl Settings {
    pub fn open(ui: &Ui, proc: Proc, black: f32) -> Result<Self> {
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2(SIZE))?;
        let glass = Glass::new(ui, SIZE, black)?;
        // All that glass held by a finger bends, and that glass on top of it.
        let (seen, held) = (ui.c.CreateContainerVisual()?, ui.c.CreateContainerVisual()?);
        for v in [&seen, &held] {
            v.SetSize(ui.v2(SIZE))?;
            root.Children()?.InsertAtTop(v)?;
        }
        let stage = Stage::new(&seen, &held);
        seen.Children()?.InsertAtTop(&glass.root)?;
        let plain = |put: &ContainerVisual| -> Result<ContainerVisual> {
            let v = ui.c.CreateContainerVisual()?;
            v.SetSize(ui.v2(SIZE))?;
            put.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        let drawn = |put: &ContainerVisual, size| -> Result<Layer> {
            let layer = ui.layer(size, |_| Ok(()))?;
            layer.look(ui, 1.0, 0.0, 1.0, 1)?;
            put.Children()?.InsertAtTop(&layer.visual)?;
            Ok(layer)
        };
        let nothing = (1.0, 1.0);
        let window = plain(&seen)?;
        // What scrolled under the title is cut off.
        let edge = |v: f32| v * ui.scale;
        window.SetClip(&ui.c.CreateInsetClipWithInsets(edge(SIDE), edge(PAGE.1), 0.0, edge(1.0))?)?;
        let sheet = plain(&window)?;
        let (under, wash) = (plain(&sheet)?, drawn(&sheet, nothing)?);
        wash.look(ui, 0.0, 0.0, 1.0, 1)?;
        let bead = Bead::new(ui, &plain(&sheet)?)?;
        let text = drawn(&sheet, nothing)?;
        text.visual.SetOffset(ui.v3(PAGE))?;
        let over = plain(&sheet)?;
        let fold = drawn(&sheet, nothing)?;
        let below = plain(&seen)?;
        let thumbs = [Thumb::new(ui, &below, true)?.over(&stage), Thumb::new(ui, &below, false)?.over(&stage)];
        let top = Bead::new(ui, &plain(&seen)?)?;
        let (side, head, ask) = (drawn(&seen, (SIDE, SIZE.1))?, drawn(&seen, (SIZE.0 - SIDE, PAGE.1))?, drawn(&seen, nothing)?);
        let bar = drawn(&seen, (roll::BAR, 1.0))?;
        bar.look(ui, 0.0, 0.0, 1.0, 1)?;
        bar.visual.SetOffset(ui.v3((SIZE.0 - 9.0, PAGE.1)))?;
        head.visual.SetOffset(ui.v3((SIDE, 0.0)))?;
        let frame = Frame::open(ui, proc, SIZE, glass::ROUND, &root)?;
        Ok(Self {
            frame, glass, seen: None, page: Page::Look, last: std::array::from_fn(|i| SECTIONS[i].tabs[0].0), title: "", items: vec![], theme: Theme::default(), scroll: 0.0,
            glide: Glide::new(0.0), bar, barred: 0.0, top, off: 0.0, slid: false, aim: None,
            at: None, held: None, sweep: None, unfolded: None, listening: None, trouble: None, sheet, under, text, over, fold, folded: true, live: Live::over(stage), bead, wash, side, head, thumbs, ask, tall: 0.0, washed: None, asked: false, pet: None, art: None, turned: None,
            pictured: 0,
            samples: Default::default(),
            sky: None,
            things: vec![],
            custom_thumbs: HashMap::new(),
            delete_modal: None,
            rename_edit: None,
            rename_all_selected: false,
            query: String::new(),
            typing: false,
            before: Page::Look,
            used: None,
            half: None,
            draft_source: None,
        })
    }

    /// How black the glass is, from 0 to 1.
    pub fn set_black(&mut self, ui: &Ui, black: f32) -> Result<()> {
        self.glass.set_black(ui, black, self.seen.as_deref_mut())
    }

    /// Another picture of what is behind the window.
    pub fn show_behind(&mut self, ui: &Ui, mut shot: Box<Shot>) -> Result<()> {
        self.glass.show(ui, Some(&mut shot))?;
        self.seen = Some(shot);
        Ok(())
    }

    /// Whether the window can be moved by this place, which does nothing else.
    pub fn grips(&self, x: f32, y: f32) -> bool {
        let taken = inside(CLOSE, (x, y)) || tab_areas(self.page).into_iter().any(|a| inside(a, (x, y)));
        y < PAGE.1 && !taken && self.delete_modal.is_none()
    }

    pub fn front(&self) {
        self.frame.front();
    }

    pub fn open_delete_modal(&mut self, ui: &Ui, id: String, name: String) -> Result<()> {
        self.rename_edit = None;
        self.rename_all_selected = false;
        self.delete_modal = Some((id, name));
        self.draw(ui)
    }

    pub fn start_rename(&mut self, ui: &Ui, target: Named, current: String) -> Result<()> {
        self.delete_modal = None;
        self.rename_edit = Some((target, current));
        self.rename_all_selected = true;
        self.draw(ui)
    }

    pub fn sync_custom_thumbs(&mut self, store: &CustomStore, draft: Option<&CustomTheme>) {
        let tile = |piece| picture::cut(piece, (TILE.1 - 24.0) / TILE.0, 10.0 / TILE.0);
        let mut active_keys = std::collections::HashSet::new();
        for t in &store.themes {
            active_keys.insert(t.id.clone());
            let wants = t.image.clone();
            let needs_load = self
                .custom_thumbs
                .get(&t.id)
                .is_none_or(|(cached, spot, _)| *cached != wants || *spot != t.spot);
            if needs_load {
                self.custom_thumbs.remove(&t.id);
                if let Some(filename) = wants.as_deref() {
                    if let Some(path) = store.image_path(filename) {
                        if let Some(sample) = picture::custom_sample(&path, t.spot).map(tile) {
                            self.custom_thumbs.insert(t.id.clone(), (wants, t.spot, sample));
                        }
                    }
                }
            }
        }
        if let Some(d) = draft {
            let key = "__draft__".to_owned();
            active_keys.insert(key.clone());
            let wants = d.image.clone();
            let needs_load = self
                .custom_thumbs
                .get(&key)
                .is_none_or(|(cached, spot, _)| *cached != wants || *spot != d.spot);
            if needs_load {
                self.custom_thumbs.remove(&key);
                if let Some(filename) = wants.as_deref() {
                    if self.draft_source.as_ref().is_none_or(|s| s.0 != filename) {
                        self.draft_source = store
                            .image_path(filename)
                            .and_then(|path| picture::custom_source(&path))
                            .map(|(pixels, size)| (filename.to_owned(), pixels, size));
                    }
                    if let Some((_, pixels, size)) = &self.draft_source {
                        let sample = picture::custom_crop(pixels, *size, d.spot);
                        self.custom_thumbs.insert(key, (wants, d.spot, sample));
                    }
                }
            }
        }
        self.custom_thumbs.retain(|k, _| active_keys.contains(k));
        if draft.is_none() {
            self.draft_source = None;
        }
    }

    pub fn fill(&mut self, ui: &Ui, page: Page, items: Vec<Item>, theme: &Theme) -> Result<()> {
        let turned = page != self.page;
        if matches!(self.sweep, Some((Along::Item(_), _))) && (turned || items.len() != self.items.len()) {
            self.sweep = None;
        }
        if turned {
            self.scroll = 0.0;
            self.held = None;
            self.aim = None;
            self.unfolded = None;
            self.listening = None;
            self.rename_edit = None;
            self.rename_all_selected = false;
        }
        if page == Page::Search {
            if turned {
                self.before = self.page;
            }
        } else if !self.query.is_empty() {
            self.query.clear();
            self.typing = false;
        }
        self.page = page;
        if !tabs(page).is_empty() {
            self.last[section(page)] = page;
        }
        self.title = match page {
            Page::Studio => tr("Custom Theme Studio"),
            Page::Editor => tr("Edit Custom Theme"),
            Page::Search => tr("Search"),
            _ => tr(SECTIONS[section(page)].name),
        };
        let grew = items.len() != self.items.len();
        self.items = items;
        self.mark_item();
        self.theme = theme.clone();
        self.pictures(ui);
        self.scroll = self.scroll.min(self.longest());
        self.illustrate(ui)?;
        self.jump(ui)?;
        if turned && ui.motion {
            // The page comes in from a little below.
            let to = -self.scroll * ui.scale;
            let sheet: Visual = self.sheet.cast()?;
            run1(ui, &sheet, "Offset.Y", &[(0.0, to + 14.0 * ui.scale), (1.0, to)], 300)?;
            run1(ui, &sheet, "Opacity", &[(0.0, 0.0), (1.0, 1.0)], 200)?;
        } else if grew && ui.motion && page != Page::Search {
            // Rows came or went, so others are elsewhere. That is easier on the eyes.
            run1(ui, &self.sheet.cast()?, "Opacity", &[(0.0, 0.35), (1.0, 1.0)], 220)?;
        }
        if turned {
            self.forget_list(ui)?;
        }
        self.draw(ui)
    }

    /// Reads the pictures of the themes for a page that shows them, and drops them
    /// on any other.
    fn pictures(&mut self, ui: &Ui) {
        if !self.items.iter().any(|i| matches!(i, Item::Things)) {
            self.things = vec![];
        } else if self.things.is_empty() {
            let wide = (PET.0 * ui.scale).ceil() as u32;
            self.things = Thing::ALL.map(|thing| (still(thing, wide), wide)).into();
        }
        // The preview is as wide as the page.
        let wide = self.items.iter().map(|i| match i {
            Item::Preview(_) => W,
            Item::Themes { .. } | Item::CustomRow { .. } => TILE.0,
            _ => 0.0,
        });
        let side = (wide.fold(0.0, f32::max) * ui.scale).ceil() as u32;
        if side == self.pictured {
            return;
        }
        self.pictured = side;
        let tile = |piece| picture::cut(piece, (TILE.1 - 24.0) / TILE.0, 10.0 / TILE.0);
        let small = self.items.iter().any(|i| matches!(i, Item::Themes { .. }));
        self.sky = if side > 0 { picture::sky(side).map(tile) } else { None };
        self.samples = Kit::ALL.map(|kit| if small { picture::sample(kit, side).map(tile) } else { None });
    }

    /// Puts the drawing that belongs to the page into it, or takes it away.
    fn illustrate(&mut self, ui: &Ui) -> Result<()> {
        theme::in_the_dark(|| self.sketch(ui))
    }

    fn sketch(&mut self, ui: &Ui) -> Result<()> {
        let step = self.items.iter().find_map(|i| if let Item::Guide(s) = i { Some(s.step) } else { None });
        let put = self.sheet.Children()?;
        if self.art.as_ref().map(|a| a.step) != step {
            if let Some(old) = self.art.take() {
                put.Remove(&old.root)?;
            }
            if let Some(step) = step {
                let art = Guide::new(ui, step)?;
                put.InsertAtTop(&art.root)?;
                self.art = Some(art);
            }
        }
        let Some(art) = &self.art else { return Ok(()) };
        let y = self.placed().find_map(|(_, i, r)| if let Item::Guide(s) = i { Some(r.start + drawing(s)) } else { None });
        art.root.SetOffset(ui.v3((X, y.unwrap_or(0.0))))
    }

    /// The page is about to turn by itself.
    pub fn turning(&mut self) {
        self.turned = Some(Instant::now());
    }

    /// The step of the guide on show.
    pub fn step(&self) -> Option<Step> {
        self.art.as_ref().map(|a| a.step)
    }

    /// What the user searches for. With nothing typed, the page to go back to.
    pub fn sought(&self) -> std::result::Result<&str, Page> {
        match self.query.trim() {
            "" if self.page == Page::Search => Err(self.before),
            "" => Err(self.page),
            typed => Ok(typed),
        }
    }

    /// Whether a key does something here, so that the window need not have it.
    pub fn hears(&self, key: u32) -> bool {
        self.listens() || (self.typing || !self.query.is_empty()) && matches!(key, BACK | ENTER | ESCAPE)
    }

    /// True while the next keys go to a shortcut, an open list, the delete modal,
    /// or rename input.
    pub fn listens(&self) -> bool {
        self.listening.is_some() || self.unfolded.is_some() || self.delete_modal.is_some() || self.rename_edit.is_some()
    }

    fn longest(&self) -> f32 {
        let all: f32 = self.items.iter().map(Item::height).sum();
        (HEAD_Y + all + PAD - SIZE.1).max(0.0)
    }

    /// Puts the page where it is scrolled to, at once.
    fn jump(&mut self, ui: &Ui) -> Result<()> {
        self.glide = Glide::new(self.scroll);
        roll::put(ui, &self.sheet.cast()?, "Offset.Y", -self.scroll)
    }

    /// A place in the window, on the page as it is right now.
    fn down_to(&self, y: f32) -> f32 {
        y + self.glide.at(Instant::now()).0
    }

    /// Where the pointer is on the page, which may be scrolled.
    fn spot(&self) -> Option<(f32, f32)> {
        self.at.filter(|at| at.0 >= SIDE && at.1 >= PAGE.1).map(|at| (at.0, at.1 + self.scroll))
    }

    /// Items with the space each takes from top to bottom, before any scrolling.
    fn placed(&self) -> impl Iterator<Item = (usize, &Item, Range<f32>)> {
        let mut y = HEAD_Y;
        self.items.iter().enumerate().map(move |(i, item)| {
            let from = y;
            y += item.height();
            (i, item, from..y)
        })
    }

    pub fn wheel(&mut self, ui: &Ui, delta: f32) -> Result<()> {
        let to = (self.scroll - delta * 0.6).clamp(0.0, self.longest());
        if to == self.scroll || self.held.is_some() || self.sweep.is_some() || self.aim.is_some() {
            return Ok(());
        }
        self.scroll = to;
        self.show_bar(ui)?;
        // The notch of a wheel is a long way, and goes on from the speed of the one
        // before. A finger on a touchpad moves a little at a time.
        let now = Instant::now();
        if !ui.motion || delta.abs() * 0.6 < roll::NOTCH && self.glide.rests(now) {
            self.jump(ui)?;
        } else {
            self.glide.go(to, now);
            roll::run(ui, &self.sheet.cast()?, -to, -self.glide.speed)?;
        }
        self.point(ui)
    }

    /// A thin bar on the right, for a moment.
    fn show_bar(&mut self, ui: &Ui) -> Result<()> {
        let room = SIZE.1 - PAGE.1 - 40.0;
        let long = (room * room / (room + self.longest())).max(roll::SHORTEST);
        if long != self.barred {
            self.barred = long;
            self.bar.resize(ui, (roll::BAR, long))?;
            self.bar.redraw(ui, |c| { c.pill((0.0, 0.0, roll::BAR, long), &c.white(0.35)?); Ok(()) })?;
        }
        let at = PAGE.1 + 4.0 + (room - long) * self.scroll / self.longest().max(1.0);
        let bar: Visual = self.bar.visual.cast()?;
        ui.near(&bar, "Offset", ui.v3((SIZE.0 - 9.0, at)))?;
        run1(ui, &bar, "Opacity", &[(0.0, 1.0), (0.7, 1.0), (1.0, 0.0)], roll::SEEN)
    }

    pub fn left(&mut self, ui: &Ui) -> Result<()> {
        let was = self.lit();
        self.at = None;
        self.point(ui)?;
        self.present(ui)?;
        self.relight(ui, was)
    }

    pub fn moved(&mut self, ui: &Ui, x: f32, y: f32) -> Result<Option<Pick>> {
        if let Some((along, marked)) = self.sweep {
            // Only the highlight goes along. Nothing changes until the press ends.
            let down = self.down_to(y);
            // The glass goes with the finger, and what it is on most counts.
            let glass = self.glass_areas(along);
            let at = match along {
                Along::Side => (x, self.thumbs[0].pull(ui, y, &glass)?.unwrap_or(y)),
                Along::Tabs => (self.thumbs[1].pull(ui, x, &glass)?.unwrap_or(x), y),
                Along::Item(i) => (self.live.pull(ui, &self.items[i], x)?.unwrap_or(x), down),
            };
            let to = closest(self.choices(along).iter().map(|c| c.0), at);
            if let Some(to) = to.filter(|to| *to != marked) {
                // What was lit below the press goes out, now that it has left.
                self.at = None;
                self.sweep = Some((along, to));
                self.show_sweep(ui)?;
            }
            return Ok(None);
        }
        if let Some(aim) = &mut self.aim {
            self.at = Some((x, y));
            if let Some((i, by, most)) = &mut aim.turns {
                *by = x - aim.at.0;
                *most = most.max(by.abs());
                self.live.pull_switch(ui, &self.items[*i], *by)?;
            }
            self.top.follow(ui, (x, y))?;
            self.bead.follow(ui, (x, self.down_to(y)))?;
            return Ok(None);
        }
        let was = self.lit();
        self.at = Some((x, y));
        if let Some(i) = self.held {
            self.slid = true;
            return Ok(self.slide(i, x, false));
        }
        self.point(ui)?;
        self.present(ui)?;
        self.relight(ui, was)?;
        Ok(None)
    }

    /// Draws only what looks different with the pointer elsewhere.
    fn relight(&mut self, ui: &Ui, was: Lit) -> Result<()> {
        let now = self.lit();
        if now == was {
            return Ok(());
        }
        theme::in_the_dark(|| {
            if now.0 != was.0 {
                self.side.redraw(ui, |c| self.draw_side(c))?;
            }
            if (now.1, now.3) != (was.1, was.3) {
                self.paint_head(ui)?;
                self.paint_ask(ui)?;
            }
            if now.2 != was.2 {
                self.text.redraw_from(ui, PAGE, |c| self.draw_items(ui, c))?;
                self.paint_list(ui)?;
            }
            Ok(())
        })
    }

    /// Puts the light on the row below the pointer.
    fn point(&mut self, ui: &Ui) -> Result<()> {
        let row = self.spot().filter(|at| self.held.is_none() && self.unfolded.is_none() && self.delete_modal.is_none() && (X..X + W).contains(&at.0)).and_then(|at| {
            self.placed().find(|(_, _, r)| r.contains(&at.1)).filter(|(_, i, _)| presses(i)).map(|(_, _, r)| r)
        });
        let area = row.map(|r| (X + 5.0, r.start + 3.0, W - 10.0, r.end - r.start - 6.0));
        if area == self.washed {
            return Ok(());
        }
        if let Some((x, y, w, h)) = area {
            if self.washed.is_none_or(|b| b.3 != h) {
                self.wash.resize(ui, (w, h))?;
                self.wash.redraw(ui, |c| { c.card((0.0, 0.0, w, h), 9.0, &c.white(0.07)?); Ok(()) })?;
            }
            self.wash.visual.SetOffset(ui.v3((x, y)))?;
        }
        self.washed = area;
        ui.ease(&self.wash.visual, "Opacity", if area.is_some() { 1.0 } else { 0.0 }, if ui.motion { 110 } else { 1 })
    }

    /// What looks different below the pointer: a section, a tab, a button or a
    /// tile on the page, or anything over it.
    fn lit(&self) -> Lit {
        let Some((x, y)) = self.at else { return (None, None, None, false) };
        // The field to search in counts as one more.
        let section = beside(x, y).or(inside(FIND, (x, y)).then_some(SECTIONS.len()));
        let tab = tab_areas(self.page).into_iter().position(|a| inside(a, (x, y)));
        let on = self.spot().and_then(|at| {
            self.placed().find(|(_, _, r)| r.contains(&at.1)).and_then(|(n, item, r)| {
                // The Mac draws the whole page on the processor, so it leaves out
                // the tiles that look the same with the pointer on them.
                let same = cfg!(target_os = "macos");
                let mut areas: Vec<Area> = buttons(item, r.start)
                    .into_iter()
                    .filter(|b| !(same && matches!(b.1, Pick::Pet(_))))
                    .map(|b| b.0)
                    .collect();
                if let Item::Themes { custom, .. } = item {
                    let last = PRESETS.len() + custom.len();
                    for i in 0..=last {
                        let tile = theme_tile_area(r.start, i);
                        if !same || i == last {
                            areas.extend([delete_icon_area(tile), tile]);
                        } else if i >= PRESETS.len() {
                            // Only the bin on a theme of one's own lights up.
                            areas.push(delete_icon_area(tile));
                        }
                    }
                }
                if let Item::List { options, .. } = item {
                    areas.push(list_areas(options, &r).0);
                }
                let key = matches!(item, Item::Key { .. }).then_some((n, usize::MAX));
                areas.iter().position(|a| inside(*a, at)).map(|i| (n, i)).or(key)
            })
        });
        // An open list lies over the rest.
        let on = if let Some(list) = self.open_list() { list.over.map(|n| (usize::MAX, n)) } else { on };
        let modal = self.delete_modal.is_some() && [modal_layout().1, modal_layout().2].iter().any(|a| inside(*a, (x, y)));
        (section, tab, on, inside(CLOSE, (x, y)) || modal)
    }

    pub fn up(&mut self, ui: &Ui, x: f32) -> Result<Option<Pick>> {
        self.bead.let_go(ui)?;
        self.top.let_go(ui)?;
        if let Some((along, n)) = self.sweep.take() {
            match along {
                Along::Side => self.thumbs[0].let_go(ui)?,
                Along::Tabs => self.thumbs[1].let_go(ui)?,
                Along::Item(i) => self.live.let_go(ui, &self.items[i])?,
            }
            return Ok(self.choices(along).into_iter().nth(n).map(|c| c.1));
        }
        if let Some(aim) = self.aim.take() {
            return self.let_aim_go(ui, &aim, x);
        }
        let Some(i) = self.held.take() else { return Ok(None) };
        self.live.let_go(ui, &self.items[i])?;
        Ok(self.slide(i, x, true))
    }

    /// Does what was pressed, if it is still there and the finger did not leave it.
    fn let_aim_go(&mut self, ui: &Ui, aim: &Aim, x: f32) -> Result<Option<Pick>> {
        let here = (x, self.at.map_or(aim.at.1, |at| at.1));
        let mut meant = inside(within(aim.area, -NEAR), here);
        if let Some((i, by, most)) = aim.turns {
            if let Some(item) = self.items.get(i) {
                self.live.let_go(ui, item)?;
                let across = self.live.drop_switch(ui, item, if most > PULLED { by } else { 0.0 })?;
                // Pulled across it counts wherever the finger is, and pulled back it does not.
                if most > PULLED {
                    meant = across;
                }
            }
        }
        self.at = Some(aim.at);
        // An open list lies over the rows below it, and closes with this.
        let covered = self.unfolded.is_some();
        let pick = if meant && self.aimed(aim.at) == (aim.area, aim.what.clone()) { self.act(aim.at) } else { None };
        // The words beside a switch do nothing.
        let down = self.down_to(aim.at.1);
        let words = aim.what.is_none() && self.placed().any(|(_, item, r)| r.contains(&down) && idle(item, &r, covered));
        let pick = pick.filter(|_| !words || aim.at.0 < SIDE);
        self.at = Some(here);
        if pick.is_none() && aim.turns.is_some() {
            // Whatever became of it, the switch shows what is set.
            self.settle(ui)?;
        }
        self.point(ui)?;
        self.present(ui)?;
        self.relight(ui, aim.lit)?;
        Ok(pick)
    }

    /// Where the glass of a choice can lie.
    fn glass_areas(&self, along: Along) -> Vec<Area> {
        match along {
            Along::Side => (0..SECTIONS.len()).map(side_glass).collect(),
            Along::Tabs => tab_areas(self.page).into_iter().map(|a| within(a, 2.0)).collect(),
            Along::Item(_) => vec![],
        }
    }

    fn slide(&mut self, i: usize, x: f32, done: bool) -> Option<Pick> {
        let x = x - self.off;
        let Some(Item::Slide { range, at, what, .. }) = self.items.get_mut(i) else { return None };
        // The knob stays within its track.
        let part = ((x - (X + W - INSET - SLIDER) - PILL.0 / 2.0) / (SLIDER - PILL.0)).clamp(0.0, 1.0);
        *at = range.0 + ((range.1 - range.0) as f32 * part).round() as u32;
        Some(Pick::Slide(*what, *at, done))
    }

    pub fn down(&mut self, ui: &Ui, x: f32, y: f32) -> Result<Option<Pick>> {
        // In case the last press never ended.
        (self.sweep, self.aim, self.slid) = (None, None, false);
        if !self.goes_along(x, y) {
            self.at = Some((x, y));
            // The page turned below the pointer just now.
            if self.turned.take().is_some_and(|t| t.elapsed() < SETTLE) {
                return Ok(None);
            }
            let (area, what) = self.aimed((x, y));
            let down = self.down_to(y);
            let turns = self.placed().find(|(_, item, r)| r.contains(&down) && switch_area(item, r).is_some_and(|a| inside(a, (x, down)))).map(|(i, ..)| i);
            let turns = turns.filter(|_| what.is_some());
            if let Some(i) = turns {
                self.live.grab(ui, &self.items[i], x)?;
            } else if what == Some(Pick::Close) {
                self.top.press_on(ui, CLOSE)?;
            } else if what.is_some() && self.unfolded.is_none() && self.delete_modal.is_none() {
                self.press(ui, (x, down))?;
            }
            self.aim = Some(Aim { at: (x, y), area, what, lit: self.lit(), turns: turns.map(|i| (i, 0.0, 0.0)) });
            return Ok(None);
        }
        let pick = self.act((x, y));
        if let Some((along, _)) = self.sweep {
            self.show_sweep(ui)?;
            match along {
                Along::Side => self.thumbs[0].grab(ui, y)?,
                Along::Tabs => self.thumbs[1].grab(ui, x)?,
                Along::Item(i) => self.live.grab(ui, &self.items[i], x)?,
            }
        }
        if let Some(i) = self.held {
            self.live.grab(ui, &self.items[i], x)?;
            self.point(ui)?;
        }
        Ok(pick)
    }

    fn act(&mut self, (x, y): (f32, f32)) -> Option<Pick> {
        let typing = self.typing;
        let pick = self.hit(x, y);
        // At least it takes the cursor out of the field.
        if pick.is_none() && typing && !self.typing { Some(Pick::Search) } else { pick }
    }

    /// Whether what is at this place goes with the finger: a choice, or a slider.
    /// Anything else counts once it is let go.
    fn goes_along(&self, x: f32, y: f32) -> bool {
        let first = self.delete_modal.is_some() || self.listening.is_some() || self.unfolded.is_some() || self.rename_edit.is_some();
        if first || inside(FIND, (x, y)) || inside(CLOSE, (x, y)) {
            return false;
        }
        if x < SIDE {
            return beside(x, y).is_some();
        }
        if tab_areas(self.page).into_iter().any(|a| inside(a, (x, y))) {
            return true;
        }
        if y < HEAD_Y - 12.0 || !(X..X + W).contains(&x) {
            return false;
        }
        let y = self.down_to(y);
        let Some((_, item, r)) = self.placed().find(|(_, _, r)| r.contains(&y)) else { return false };
        if small_ones(item, r.start).iter().any(|s| inside(s.0, (x, y))) {
            return false;
        }
        matches!(item, Item::Slide { .. }) && x >= X + W - INSET - SLIDER - 12.0 || tiles(item, r).iter().any(|t| inside(t.0, (x, y)))
    }

    /// The button at a place of the window, where it is there and what it does.
    fn aimed(&self, (x, y): (f32, f32)) -> (Area, Option<Pick>) {
        let nothing = ((x, y, 0.0, 0.0), None);
        if let Some((id, _)) = &self.delete_modal {
            let (_, cancel, delete) = modal_layout();
            let both = [(cancel, Pick::CancelDeleteCustom), (delete, Pick::ConfirmDeleteCustom(id.clone()))];
            return both.into_iter().find(|b| inside(b.0, (x, y))).map_or(nothing, |(a, p)| (a, Some(p)));
        }
        if self.unfolded.is_some() || self.listening.is_some() || x < SIDE {
            return nothing;
        }
        if inside(CLOSE, (x, y)) {
            return (CLOSE, Some(Pick::Close));
        }
        if y < HEAD_Y - 12.0 || !(X..X + W).contains(&x) {
            return nothing;
        }
        let down = self.down_to(y);
        let Some((_, item, r)) = self.placed().find(|(_, _, r)| r.contains(&down)) else { return nothing };
        let row = if let Item::Row(Row { pick: Some(pick), .. }) = item {
            let area = switch_area(item, &r).map_or((X, r.start, W, r.end - r.start), |a| within(a, -EASY));
            Some((area, pick.clone())).filter(|b| inside(b.0, (x, down)))
        } else {
            None
        };
        let found = small_ones(item, r.start).into_iter().chain(buttons(item, r.start)).find(|b| inside(b.0, (x, down))).or(row);
        found.map_or(nothing, |((left, top, w, h), pick)| ((left, top - (down - y), w, h), Some(pick)))
    }

    /// Glass on the button or the row below the pointer.
    fn press(&self, ui: &Ui, at: (f32, f32)) -> Result<()> {
        let Some((_, item, r)) = self.placed().find(|(_, _, r)| r.contains(&at.1)) else { return Ok(()) };
        // A plugin is a button as a whole, below those on it.
        // The glass that slides to a chosen pet is enough.
        let button = buttons(item, r.start).into_iter().filter(|b| !matches!(b.1, Pick::Pet(_) | Pick::Plugin(..))).map(|b| b.0).find(|a| inside(*a, at));
        let row = presses(item).then_some((X + 5.0, r.start + 3.0, W - 10.0, r.end - r.start - 6.0));
        match button.filter(|a| a.2 < W).or(row) {
            Some(area) => self.bead.press_on(ui, area),
            None => Ok(()),
        }
    }

    fn hit(&mut self, x: f32, y: f32) -> Option<Pick> {
        self.at = Some((x, y));
        self.trouble = None;
        self.typing = false;
        if let Some((id, _)) = self.delete_modal.clone() {
            let (card, cancel, delete) = modal_layout();
            if inside(cancel, (x, y)) || !inside(card, (x, y)) {
                self.delete_modal = None;
                return Some(Pick::CancelDeleteCustom);
            }
            if inside(delete, (x, y)) {
                self.delete_modal = None;
                return Some(Pick::ConfirmDeleteCustom(id));
            }
            // Swallow clicks inside the modal so they never hit underlying tiles.
            return None;
        }
        if self.turned.take().is_some_and(|t| t.elapsed() < SETTLE) {
            return None;
        }
        if self.listening.take().is_some() {
            return Some(Pick::Quiet);
        }
        if let Some(OpenList { what, over, .. }) = self.open_list() {
            // A click beside it only closes it.
            self.unfolded = None;
            return Some(over.map_or(Pick::Quiet, |n| Pick::Choose(what, n)));
        }
        let page = self.down_to(y);
        if let Some((target, name)) = self.rename_edit.take() {
            let save_hit = self.placed().find_map(|(_, item, r)| {
                if let Item::StudioBar { action: Some((_, Pick::SaveCustom)), .. } = item {
                    buttons(item, r.start)
                        .into_iter()
                        .find(|(area, pick)| *pick == Pick::SaveCustom && inside(*area, (x, page)))
                        .map(|_| Pick::SaveCustom)
                } else {
                    None
                }
            });
            self.rename_all_selected = false;
            if save_hit.is_some() {
                // Put it back temporarily so SaveCustom can validate and commit it.
                self.rename_edit = Some((target, name));
                return Some(Pick::SaveCustom);
            }
            return Some(Pick::SetName(target, name));
        }
        if inside(FIND, (x, y)) {
            if x > FIND.0 + FIND.2 - 30.0 {
                self.query.clear();
            }
            self.typing = true;
            return Some(Pick::Search);
        }
        if x < SIDE {
            // Chosen where the press ends, so that it can be dragged along first.
            self.sweep = beside(x, y).map(|i| (Along::Side, i));
            return None;
        }
        if inside(CLOSE, (x, y)) {
            return Some(Pick::Close);
        }
        if let Some(i) = tab_areas(self.page).into_iter().position(|a| inside(a, (x, y))) {
            self.sweep = Some((Along::Tabs, i));
            return None;
        }
        if y < HEAD_Y - 12.0 || !(X..X + W).contains(&x) {
            return None;
        }
        let y = page;
        let (i, r) = self.placed().find(|(_, _, r)| r.contains(&y)).map(|(i, _, r)| (i, r))?;
        let from = r.start;
        // The bin on a theme and the tile to make one are buttons of their own.
        if let Some((_, pick)) = small_ones(&self.items[i], from).into_iter().find(|b| inside(b.0, (x, y))) {
            return Some(pick);
        }
        // One of several is chosen where the press ends, as above.
        if let Some(n) = tiles(&self.items[i], r).iter().position(|t| inside(t.0, (x, y))) {
            self.sweep = Some((Along::Item(i), n));
            return None;
        }
        match &self.items[i] {
            Item::Row(row) => row.pick.clone(),
            item @ (Item::Path(_) | Item::Link { .. } | Item::Plugin(_) | Item::Input { .. } | Item::Guide(_) | Item::StudioBar { .. } | Item::CustomRow { .. } | Item::RenameField { .. } | Item::Pets { .. }) => {
                buttons(item, from).into_iter().find(|b| inside(b.0, (x, y))).map(|b| b.1)
            }
            Item::Slide { range, at, .. } if x >= X + W - INSET - SLIDER - 12.0 => {
                // Taken beside its middle, the knob does not jump there.
                let part = (at - range.0) as f32 / (range.1 - range.0).max(1) as f32;
                let off = x - (X + W - INSET - SLIDER + PILL.0 / 2.0 + (SLIDER - PILL.0) * part);
                self.off = if off.abs() <= PILL.0 / 2.0 + 2.0 { off } else { 0.0 };
                self.held = Some(i);
                self.slide(i, x, false)
            }
            Item::List { options, .. } => {
                if !inside(list_areas(options, &(from..from + self.items[i].height())).0, (x, y)) {
                    return None;
                }
                self.unfolded = Some(i);
                Some(Pick::Quiet)
            }
            Item::Things => {
                let (column, row) = (((x - X - INSET) / (PET.0 + 10.0)).floor(), ((y - from - INSET) / (PET.1 + 10.0)).floor());
                let on = column >= 0.0 && column < PETS as f32 && row >= 0.0;
                on.then(|| Thing::ALL.get(row as usize * PETS + column as usize)).flatten().map(|t| Pick::Example(*t))
            }
            Item::Key { which, .. } => {
                self.listening = Some(*which);
                Some(Pick::Listen)
            }
            _ => None,
        }
    }

    /// A character was typed, as the keyboard layout or input method has it.
    pub fn typed(&mut self, unit: u16) -> Option<Pick> {
        let name = self.rename_edit.is_some();
        // The letter of a new shortcut is no writing.
        if !name && (self.listens() || self.used.is_some_and(|t| t.elapsed() < Duration::from_millis(250))) {
            return None;
        }
        // Ctrl+V.
        if unit == 22 {
            return (name || self.typing).then_some(Pick::PasteName);
        }
        // Ctrl+F.
        if unit == 6 && !name {
            self.typing = true;
            return Some(Pick::Search);
        }
        if (0xd800..0xdc00).contains(&unit) {
            self.half = Some(unit);
            return None;
        }
        let units = self.half.take().into_iter().chain([unit]);
        let text: String = char::decode_utf16(units).filter_map(|c| c.ok()).collect();
        if name {
            self.insert(&text);
            return Some(Pick::Quiet);
        }
        let new = text.chars().any(|c| !c.is_control() && (!self.query.is_empty() || !c.is_whitespace()));
        new.then(|| {
            // Anywhere in the window, writing starts a search.
            if !std::mem::replace(&mut self.typing, true) {
                self.query.clear();
            }
            self.insert(&text);
            Pick::Search
        })
    }

    /// Adds to the name being typed, in the place of all that is selected.
    pub fn insert(&mut self, text: &str) {
        let mut new = text.chars().filter(|c| !c.is_control()).peekable();
        let Some((what, name)) = &mut self.rename_edit else {
            if self.typing {
                let room = 48usize.saturating_sub(self.query.chars().count());
                self.query.extend(new.take(room));
                self.scroll = 0.0;
            }
            return;
        };
        if new.peek().is_none() {
            return;
        }
        if std::mem::take(&mut self.rename_all_selected) {
            name.clear();
        }
        let most = match what {
            Named::Pet(_) => NICKNAME,
            Named::Plugin(..) => crate::sources::plugins::knobs::LONG,
            _ => 48,
        };
        let room = most.saturating_sub(name.chars().count());
        name.extend(new.take(room));
    }

    /// A key was pressed. Handles delete modal Escape, inline rename keys,
    /// and shortcut recording.
    pub fn key(&mut self, key: u32) -> Option<Pick> {
        if self.delete_modal.is_some() {
            if key == ESCAPE {
                self.delete_modal = None;
                return Some(Pick::CancelDeleteCustom);
            }
            return None;
        }
        if let Some((target, mut name)) = self.rename_edit.take() {
            let [ctrl, ..] = self.frame.held();
            if key == ESCAPE {
                self.rename_all_selected = false;
                return Some(Pick::Quiet);
            }
            if key == ENTER {
                self.rename_all_selected = false;
                return Some(Pick::SetName(target, name));
            }
            if ctrl && key == 0x41 {
                // Ctrl+A selects the entire name.
                self.rename_all_selected = true;
                self.rename_edit = Some((target, name));
                return Some(Pick::Quiet);
            }
            if key == BACK || key == DELETE {
                if self.rename_all_selected {
                    name.clear();
                    self.rename_all_selected = false;
                } else {
                    name.pop();
                }
            }
            self.rename_edit = Some((target, name));
            return Some(Pick::Quiet);
        }
        if self.unfolded.is_some() {
            return (key == ESCAPE).then(|| {
                self.unfolded = None;
                Pick::Quiet
            });
        }
        if self.listening.is_none() {
            match key {
                ESCAPE => {
                    self.query.clear();
                    self.typing = false;
                }
                BACK if self.frame.held()[0] => self.query.clear(),
                BACK => { self.query.pop(); }
                // On to the page of the best result.
                ENTER => return self.items.iter().find_map(|i| if let Item::Path(page) = i { Some(Pick::Page(*page)) } else { None }),
                _ => return None,
            }
            self.scroll = 0.0;
            return Some(Pick::Search);
        }
        self.used = Some(Instant::now());
        let which = self.listening?;
        if key == ESCAPE {
            self.listening = None;
            return Some(Pick::Quiet);
        }
        if key == BACK || key == DELETE {
            self.listening = None;
            return Some(Pick::Key(which, String::new()));
        }
        let name = match key {
            0x30..=0x39 | 0x41..=0x5a => (key as u8 as char).to_string(),
            0x70..=0x87 => format!("F{}", key - 0x6f),
            0x20 => "Space".into(),
            // Only a modifier so far.
            _ => return None,
        };
        let mods = self.frame.held().into_iter().zip(["Ctrl", "Alt", "Shift", "Win"]);
        let mut all: Vec<&str> = mods.filter(|m| m.0).map(|m| m.1).collect();
        if !all.iter().any(|m| *m != "Shift") {
            self.trouble = Some(if cfg!(target_os = "macos") {
                tr("Hold Control, Option or Command as well")
            } else {
                tr("Hold Ctrl, Alt or Win as well")
            });
            return Some(Pick::Listen);
        }
        all.push(&name);
        self.listening = None;
        Some(Pick::Key(which, all.join("+")))
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        theme::in_the_dark(|| self.paint(ui))?;
        self.settle(ui)
    }

    fn paint(&mut self, ui: &Ui) -> Result<()> {
        // No picture can be larger than this.
        let tall = (HEAD_Y + self.items.iter().map(Item::height).sum::<f32>() + PAD).clamp(SIZE.1, 16000.0 / ui.scale);
        if tall != self.tall {
            self.text.resize(ui, (SIZE.0 - PAGE.0, tall - PAGE.1))?;
            self.tall = tall;
        }
        self.text.redraw_from(ui, PAGE, |c| self.draw_items(ui, c))?;
        self.paint_list(ui)?;
        self.side.redraw(ui, |c| self.draw_side(c))?;
        self.paint_head(ui)?;
        self.paint_ask(ui)
    }

    fn paint_head(&self, ui: &Ui) -> Result<()> {
        self.head.redraw_from(ui, (SIDE, 0.0), |c| {
            c.text.draw(c.dc, self.title, style(22.0, 700.0, Align::Left), (X, 18.0, W, 30.0), &c.white(1.0)?)?;
            self.draw_tabs(c)?;
            self.draw_close(c)
        })
    }

    fn paint_ask(&mut self, ui: &Ui) -> Result<()> {
        if self.delete_modal.is_some() || self.asked {
            self.asked = self.delete_modal.is_some();
            self.ask.resize(ui, if self.asked { SIZE } else { (1.0, 1.0) })?;
            self.ask.redraw(ui, |c| if self.delete_modal.is_some() { self.draw_delete_modal(c) } else { Ok(()) })?;
        }
        Ok(())
    }

    /// Sends what moves by itself to where it belongs now.
    fn settle(&mut self, ui: &Ui) -> Result<()> {
        self.present(ui)?;
        let mut live = std::mem::take(&mut self.live);
        let items: Vec<_> = self.placed().collect();
        let done = live.sync(ui, (&self.under, &self.over), &items, self.held.filter(|_| self.slid));
        drop(items);
        self.live = live;
        done?;
        self.mark(ui)
    }

    /// What can be chosen along that, where each one is and what it picks. Those
    /// on the page are counted before any scrolling.
    fn choices(&self, along: Along) -> Vec<(Area, Pick)> {
        match along {
            Along::Side => self.last.iter().enumerate().map(|(i, page)| ((0.0, SIDE_Y + i as f32 * TAB, SIDE, TAB), Pick::Page(*page))).collect(),
            Along::Tabs => tab_areas(self.page).into_iter().zip(tabs(self.page)).map(|(a, t)| (a, Pick::Page(t.0))).collect(),
            Along::Item(i) => self.placed().nth(i).map_or_else(Vec::new, |(_, item, r)| tiles(item, r)),
        }
    }

    /// The pages that the glass on the side and the one on the tabs stand for.
    fn marked(&self) -> (Page, Page) {
        match self.sweep {
            Some((Along::Side, i)) => (self.last[i], self.page),
            Some((Along::Tabs, i)) => (self.page, tabs(self.page).get(i).map_or(self.page, |t| t.0)),
            _ => (self.page, self.page),
        }
    }

    /// Puts the highlight of an item where a press on it has got to. What is
    /// chosen stays as it is.
    fn mark_item(&mut self) {
        let Some((Along::Item(i), n)) = self.sweep else { return };
        match self.items.get_mut(i) {
            Some(Item::Choice { at, .. }) => *at = Some(n),
            Some(Item::Shapes { options, at }) => *at = options.get(n).map_or(*at, |o| o.0),
            Some(Item::Pets { at, .. }) => *at = pets::pet(n),
            Some(Item::Themes { active_preset, active_custom, custom }) => {
                *active_preset = (n < PRESETS.len()).then_some(n);
                *active_custom = n.checked_sub(PRESETS.len()).and_then(|n| custom.get(n)).map(|t| t.id.clone());
            }
            _ => {}
        }
    }

    /// Puts the glass on the chosen section and tab.
    fn mark(&self, ui: &Ui) -> Result<()> {
        let (side, tab) = self.marked();
        self.thumbs[0].go(ui, (side != Page::Search).then(|| side_glass(section(side))))?;
        let tab = tabs(self.page).iter().position(|t| t.0 == tab).map(|i| within(tab_areas(self.page)[i], 2.0));
        self.thumbs[1].go(ui, tab)
    }

    /// Shows how far a press has got, without choosing anything yet.
    fn show_sweep(&mut self, ui: &Ui) -> Result<()> {
        self.mark_item();
        self.draw(ui)
    }

}

/// Whether a press on this row, beside its switch, does nothing.
fn idle(item: &Item, r: &Range<f32>, covered: bool) -> bool {
    !covered && matches!(item, Item::Row(_)) && switch_area(item, r).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_option_that_lies_over_a_switch_counts() {
        let row = Item::Row(Row::new("Clock", End::Switch(true), Pick::Quiet));
        let place = 100.0..100.0 + row.height();
        // Its words do nothing, but the list that is open over them does.
        assert!(idle(&row, &place, false));
        assert!(!idle(&row, &place, true));
        assert!(!idle(&Item::Row(Row::new("More", End::More, Pick::Quiet)), &place, false));
    }

    #[test]
    fn the_sidebar_ends_at_the_windows_edge() {
        let y = SIDE_Y + TAB / 2.0;
        assert_eq!(beside(SIDE / 2.0, y), Some(0));
        assert_eq!(beside(-1.0, y), None);
        assert_eq!(beside(SIDE, y), None);
    }

    #[test]
    fn a_drag_reaches_what_is_closest_and_stops_at_the_ends() {
        let rows = |at| closest((0..4).map(|i| (0.0, 100.0 + i as f32 * 40.0, 200.0, 40.0)), at);
        assert_eq!(rows((50.0, 150.0)), Some(1));
        assert_eq!(rows((-40.0, 150.0)), Some(1));
        assert_eq!(rows((260.0, 150.0)), Some(1));
        assert_eq!(rows((50.0, -20.0)), Some(0));
        assert_eq!(rows((50.0, 900.0)), Some(3));
        assert_eq!(closest(std::iter::empty(), (0.0, 0.0)), None);
    }

    #[test]
    fn everything_to_choose_from_can_be_dragged_over() {
        let pets = Item::Pets { at: None, now: Some(Animal::ALL[0]), names: vec![] };
        let all = tiles(&pets, 100.0..600.0);
        // One for each and one for none, without the button to name the pet.
        assert_eq!(all.len(), Animal::ALL.len() + 1);
        for (n, (area, pick)) in all.iter().enumerate() {
            assert!(*pick == Pick::Pet(pets::pet(n)));
            assert_eq!(closest(all.iter().map(|t| t.0), (area.0 + area.2 / 2.0, area.1 + area.3 / 2.0)), Some(n));
        }

        let themes = Item::Themes { active_preset: Some(0), active_custom: None, custom: vec![] };
        assert_eq!(tiles(&themes, 0.0..600.0).len(), PRESETS.len());

        let pills = Item::Choice { label: "Style".into(), note: String::new(), options: vec!["Island".into(), "Notch".into()], at: Some(0), what: Which::Style };
        let both = tiles(&pills, 100.0..158.0);
        assert!(both[1].1 == Pick::Choose(Which::Style, 1));
        assert_eq!((both[0].0 .1, both[0].0 .3), (100.0, 58.0));
    }

    #[test]
    fn a_step_fits_without_scrolling() {
        use crate::guide::{shown, Stage};
        assert!(HEAD_Y + GUIDE + PAD <= SIZE.1);
        for step in Step::CALLS.into_iter().chain(Step::MESSAGES) {
            for gone in [false, true] {
                let s = shown(step, gone, &Stage::Offer, Some("Something is wrong".into()));
                for (area, _) in buttons(&Item::Guide(Box::new(s)), 0.0) {
                    assert!(area.1 + area.3 <= GUIDE && area.0 >= X - 8.0 && area.0 + area.2 <= X + W);
                }
            }
        }
    }

    #[test]
    fn custom_tile_is_always_last_and_delete_icon_sits_top_right() {
        for count in [0usize, 1, 7] {
            let custom: Vec<CustomTile> = (0..count)
                .map(|i| CustomTile {
                    id: format!("custom-{i}"),
                    name: format!("Theme {i}"),
                    back: crate::theme::Back::Solid,
                    tint: [20, 30, 40],
                    cover: 50,
                    line: [255, 255, 255],
                    pen: 1,
                    corner: crate::theme::Corner::Round,
                    snow: false,
                    tree: false,
                    ribbon: false,
                    angel: false,
                    has_image: false,
                })
                .collect();
            let item = Item::Themes { active_preset: None, active_custom: None, custom };
            let total = PRESETS.len() + count + 1;
            let expected_rows = total.div_ceil(TILES);
            let h = item.height();
            let min_h = INSET * 2.0 + expected_rows as f32 * TILE.1 + (expected_rows - 1) as f32 * 10.0;
            assert!(h >= min_h, "height {h} too small for {count} custom themes (expected >= {min_h})");
            let custom_btn = theme_tile_area(0.0, total - 1);
            for i in 0..count {
                let tile = theme_tile_area(0.0, PRESETS.len() + i);
                assert!(tile.1 < custom_btn.1 || (tile.1 == custom_btn.1 && tile.0 < custom_btn.0));
                let del = delete_icon_area(tile);
                assert!(del.0 >= tile.0 + tile.2 / 2.0);
                assert!(del.1 >= tile.1 && del.1 + del.3 <= tile.1 + tile.3);
                assert!(del.0 + del.2 <= tile.0 + tile.2);
            }
        }
    }

    #[test]
    fn delete_modal_is_centered_with_side_by_side_buttons() {
        let (card, cancel, delete) = modal_layout();
        assert!(((card.0 + card.2 / 2.0) - SIZE.0 / 2.0).abs() < 0.01);
        assert!(((card.1 + card.3 / 2.0) - SIZE.1 / 2.0).abs() < 0.01);
        assert!((cancel.1 - delete.1).abs() < 0.01);
        assert!(cancel.0 + cancel.2 < delete.0);
        assert!(cancel.0 >= card.0 && delete.0 + delete.2 <= card.0 + card.2);
        assert!(cancel.1 + cancel.3 <= card.1 + card.3);
    }

    #[test]
    fn a_plugin_that_cannot_run_has_no_switch() {
        use crate::sources::plugins::About;
        let item = |command: Option<&str>, website: Option<&str>| Item::Plugin(Box::new(Listed {
            id: "p".into(), name: "P".into(), on: false, note: String::new(), logo: None, command: command.map(|c| vec![c.into()]), settings: vec![], alone: false,
            about: About { website: website.map(Into::into), ..Default::default() }, mark: Mark::None, act: None, offered: false,
        }));
        let site = Pick::PluginSite("https://a".into());
        let turn = Pick::Plugin("p".into(), vec!["c".into()]);
        let picks = |item: &Item| buttons(item, 0.0).into_iter().map(|b| b.1).collect::<Vec<_>>();
        assert!(picks(&item(None, None)) == []);
        assert!(picks(&item(None, Some("https://a"))) == std::slice::from_ref(&site));
        // The link comes first, as the switch takes the whole row.
        assert!(picks(&item(Some("c"), Some("https://a"))) == [site, turn]);
        let (link, _) = buttons(&item(Some("c"), Some("https://a")), 0.0).remove(0);
        assert!(link.0 + link.2 <= X + W - INSET - SWITCH.0);
    }

    #[test]
    fn a_plugin_with_settings_opens_them_beside_its_switch() {
        use crate::sources::plugins::About;
        let settings = crate::sources::plugins::knobs::fields(&serde_json::json!({ "settings": [{ "id": "a", "type": "text", "label": "A" }] }));
        let item = |alone| Item::Plugin(Box::new(Listed {
            id: "p".into(), name: "P".into(), on: true, note: String::new(), logo: None, command: Some(vec!["c".into()]), settings: settings.clone(), alone,
            about: About { website: Some("https://a".into()), ..Default::default() }, mark: Mark::None, act: None, offered: false,
        }));
        let all = buttons(&item(false), 0.0);
        let at = |x: f32, y: f32| all.iter().find(|b| inside(b.0, (x, y))).map(|b| b.1.clone());
        let (open, turn) = (Pick::PluginSettings("p".into()), Pick::Plugin("p".into(), vec!["c".into()]));
        assert!(at(X + 20.0, 30.0) == Some(open.clone()));
        assert!(at(X + W - INSET - SWITCH.0 / 2.0, 24.0) == Some(turn));
        let (gear, site) = (all[0].0, all[1].0);
        assert!(all[0].1 == open && all[1].1 == Pick::PluginSite("https://a".into()));
        assert!(site.0 + site.2 <= gear.0 && gear.0 + gear.2 <= X + W - INSET - SWITCH.0 - 8.0);
        // On their page only the switch does something.
        let there = buttons(&item(true), 0.0);
        assert!(there.iter().all(|b| b.1 != open) && !there.iter().any(|b| inside(b.0, (X + 20.0, 30.0))));
    }

    #[test]
    fn only_a_secret_that_is_there_can_be_removed() {
        let item = |value: &str, secret| Item::Input {
            label: "Key".into(), note: String::new(), value: value.into(), hint: String::new(), secret, target: Named::Plugin("p".into(), "k".into()),
        };
        assert_eq!([item("", true), item("x", false), item("x", true)].map(|i| buttons(&i, 0.0).len()), [1, 1, 2]);
        let all = buttons(&item("x", true), 0.0);
        assert!(all[0].0.0 + all[0].0.2 <= all[1].0.0 && all[1].0.0 + all[1].0.2 <= X + W - INSET + 0.1);
    }

    #[test]
    fn the_buttons_of_a_plugin_do_not_overlap() {
        use crate::sources::plugins::About;
        let install = Pick::Install("p".into(), vec!["c".into()]);
        let site = Pick::PluginSite("https://a".into());
        for command in [None, Some(vec!["c".to_string()])] {
            let act = Act::Do { text: "Install again".into(), main: true, pick: install.clone() };
            let item = |act| Item::Plugin(Box::new(Listed {
                id: "p".into(), name: "P".into(), on: false, note: String::new(), logo: None, command: command.clone(), settings: vec![], alone: false,
                about: About { website: Some("https://a".into()), ..Default::default() }, mark: Mark::Checked, act: Some(act), offered: command.is_none(),
            }));
            let all = buttons(&item(act), 0.0);
            assert!(all[0].1 == install && all[1].1 == site);
            assert!(all[1].0.0 + all[1].0.2 <= all[0].0.0 && all[0].0.0 + all[0].0.2 <= X + W - INSET);
            assert!(command.is_none() || all[0].0.0 + all[0].0.2 <= X + W - INSET - SWITCH.0);
            let visit = Act::Do { text: "Get it".into(), main: true, pick: site.clone() };
            assert_eq!(buttons(&item(visit), 0.0).iter().filter(|b| b.1 == site).count(), 1);
            // A word alone does nothing.
            assert!(!buttons(&item(Act::Say("Added".into())), 0.0).iter().any(|b| b.1 == install));
        }
    }

    #[test]
    fn chinese_buttons_and_choices_are_sized_wider_than_latin() {
        assert_eq!(wide("Allow"), 5.0 * 7.6 + 36.0);
        assert!(wide("连接 Discord") >= "连接 Discord".chars().filter(|c| !c.is_ascii()).count() as f32 * 14.0 + 20.0);
        let ws = parts(&["关闭", "跟随系统", "English"]);
        assert!(ws[0] >= 2.0 * 13.0 + 16.0);
        assert!(ws[1] >= 4.0 * 13.0 + 16.0);
        assert_eq!(ws[2], 7.0 * 7.1 + 22.0);
    }
}
