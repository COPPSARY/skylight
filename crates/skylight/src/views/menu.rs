//! Settings, opened with a right-click. The app decides what the rows are.

use super::parts::icon;
use super::{left, Activity, Column, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::guide::Step;
use crate::pets::Animal;
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::ui::{Canvas, Layer, Ui};
use windows::core::Result;

const PAD: f32 = 22.0;
const HEAD: f32 = 50.0;
const ROW: f32 = 42.0;
const FOOT: f32 = 14.0;
/// More rows than this scroll.
/// Room for the first page with a phone to connect, and an update on top of it.
const SHOWN: usize = 12;
const GREEN: (f32, f32, f32) = (0.19, 0.82, 0.35);
const RED: (f32, f32, f32) = (1.0, 0.27, 0.23);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Page {
    #[default]
    Main,
    /// Themes. In the window also colours, glass and the picture.
    Look,
    /// Custom theme library and editor in the settings window.
    Studio,
    Editor,
    /// Only in the window, like the ones below it.
    Search,
    Colours,
    Extras,
    Island,
    Showing,
    Movement,
    System,
    Focus,
    Todo,
    Calendar,
    Clips,
    Shelf,
    Launcher,
    Plugins,
    /// The settings of one of them.
    Plugin,
    /// The plugins others made, reached from the page above.
    Store,
    Bar,
    Pet,
    Keys,
    Music,
    Ai,
    Notices,
    Talk,
    General,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomFlag {
    Snow,
    Tree,
    Ribbon,
    Angel,
}

/// Settings that are a number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slide {
    Cover,
    /// Strength of the dynamic album-cover background tint, 0–100%.
    CoverTintStrength,
    Blur,
    Vivid,
    Edge,
    Shine,
    Round,
    Pen,
    Zoom,
    Across,
    Down,
    Hue,
    Rich,
    Light,
    /// Hue and richness of the outline.
    LineHue,
    LineRich,
    Low,
    Visits,
    Work,
    Rest,
    /// The glass of the settings window.
    Black,
    /// A setting of the plugin on show, by the `mark` of its id. Its place in the
    /// list changes when the plugin is updated while its page is open.
    Plugin(u32),
}

/// Settings with a few values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    BarIcon,
    Style,
    Corner,
    Animations,
    Hide,
    Swipe,
    Memory,
    Font,
    Language,
    NotchLayout,
    SplitLength,
    /// The to-do and the calendar, on one card or two.
    Cards,
    /// Shape and colour of what is worn, by its place in the list.
    Shape(u8),
    Tone(u8),
    /// As with `Slide`.
    Plugin(u32),
}

/// What the name being typed is for.
#[derive(Clone, Debug, PartialEq)]
pub enum Named {
    /// The theme in the editor.
    Draft,
    /// A theme in the library, by its ID.
    Theme(String),
    Pet(Animal),
    /// A setting of a plugin, by both their IDs.
    Plugin(String, String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    /// Shows how a device of this kind comes in.
    Example(skylight_model::Thing),
    Theme(usize),
    /// Applies a user-created custom theme by stable unique ID.
    CustomTheme(String),
    /// Opens the Custom Theme Studio library.
    OpenStudio,
    NewCustom,
    EditCustom(String),
    RenameCustom(String),
    RenameDraft,
    /// Puts the clipboard into the name being typed.
    PasteName,
    SetName(Named, String),
    /// Starts typing a nickname for this pet.
    NamePet(Animal),
    DuplicateCustom(String),
    AskDeleteCustom(String, String),
    CancelDeleteCustom,
    ConfirmDeleteCustom(String),
    SaveCustom,
    /// Back to what the editor was opened with.
    ResetCustom,
    ExportCustom,
    ImportCustom,
    ChooseCustomImage,
    RemoveCustomImage,
    CustomBack(crate::theme::Back),
    CustomCorner(crate::theme::Corner),
    CustomToggle(CustomFlag),
    CustomSlide(Slide, u32),
    /// New value, and whether it was let go.
    Slide(Slide, u32, bool),
    Choose(Which, usize),
    /// Choose a background, or do without. A theme that comes with one goes
    /// back to that.
    Picture,
    NoPicture,
    /// A new shortcut, empty for none.
    Key(usize, String),
    /// Waits for keys, or stops waiting.
    Listen,
    Quiet,
    /// Opens the settings window, or closes it.
    Window,
    Close,
    Fullscreen,
    Edge,
    Alerts,
    Stretchy,
    /// Toggle taking the island outline and light colour from the album cover.
    CoverColours,
    /// Toggle subtly tinting the island background using the album cover's colours.
    CoverTint,
    /// Another pet, or none.
    Pet(Option<Animal>),
    Visits,
    VisitDone,
    VisitNotice,
    Power,
    Devices,
    Locks,
    Mics,
    Layouts,
    Levels,
    Page(Page),
    Focus,
    Todo,
    Calendar,
    Clips,
    ClipSave,
    ClipClear,
    Shelf,
    ShelfCopies,
    ShelfIcons,
    ShelfPhone,
    PhoneFolder,
    PhoneHome,
    /// Shows the code for a phone.
    DialPhone,
    BarClock,
    BarDate,
    BarAi,
    BarBattery,
    BarTasks,
    /// Take the icon for the bar from the clipboard, choose a picture for it,
    /// or do without.
    PasteIcon,
    IconPicture,
    NoIcon,
    Hush,
    Wide,
    Snow,
    Tree,
    Ribbon,
    Angel,
    Idle,
    Lyrics,
    /// The full lyrics beside the player, or over it.
    LyricsBeside,
    /// Show or leave out this AI tool.
    Tool(usize),
    /// Ask here before each command of the third tool.
    Commands,
    /// Ask here before each command of Cursor.
    CursorCommands,
    /// Ask here before each command of Grok.
    GrokCommands,
    Replies,
    /// What the AI tools are doing, and in which file.
    Steps,
    StepFiles,
    /// AI usage in the bar.
    Usage,
    Numbers,
    #[cfg_attr(not(windows), allow(dead_code))]
    Private,
    Keys,
    Calls,
    /// Connect or disconnect the voice chat app.
    Voice,
    /// Bring it to the front, where it asks for permission.
    ShowChat,
    /// Opens the page about it in the window.
    Chat,
    /// Show a step to an app of one's own there, or no longer.
    Guide(Step),
    Unguide,
    /// Show messages of the chat app, and go where it is told to notify.
    Messages,
    ChatSettings,
    /// Take the ID of that app from the clipboard, or do without it.
    PasteApp,
    RemoveApp,
    /// Go where one is made, to the list of them, or to its page with the
    /// address it needs copied.
    CreateApp,
    Site,
    AppPage,
    Start,
    /// Get the newer version, or look for one.
    Update,
    /// Show what fits to what was typed in the window.
    Search,
    /// Not now.
    Later,
    /// Look for newer versions at all.
    Updates,
    /// Opens the page where people can sponsor the project.
    Sponsor,
    Quit,
    /// Where the system lets an app notify without a pop-up.
    #[cfg_attr(not(windows), allow(dead_code))]
    Popups,
    /// Notifications of this app.
    App(String),
    /// Opens the app launcher.
    Launcher,
    /// The page of the plugins, or how to get some.
    PluginPage,
    LauncherCard,
    /// Switches a plugin on or off: its id, and the command the row shows.
    Plugin(String, Vec<String>),
    /// Opens the settings of a plugin.
    PluginSettings(String),
    /// Changes one of them, starts typing one, or runs the plugin with an action.
    PluginSet(String, String, serde_json::Value),
    PluginType(String, String),
    PluginDo(String, String),
    PluginFolder,
    /// The website a plugin names.
    PluginSite(String),
    /// On the closed island, or off it.
    PluginPin(String),
    /// Reads the list of plugins again.
    StoreAgain,
    /// Installs or updates one: its id, and the command the row shows.
    Install(String, Vec<String>),
    Uninstall(String),
    /// Looks for new versions, and installs them without a click.
    PluginNews,
    PluginAuto,
    /// GitHub pull request notifications and category switches.
    GitHub,
    GitHubChecks,
    GitHubReviewRequests,
    GitHubReviews,
    GitHubMerges,
    GitHubCheck,
}

#[derive(Clone, Copy, PartialEq)]
pub enum End {
    Switch(bool),
    /// Leads to another page.
    More,
    /// A word on the right, such as "Start" or "On".
    Word(&'static str),
    Nothing,
}

pub struct Row {
    pub label: String,
    /// Small second line.
    pub note: String,
    pub end: End,
    pub pick: Option<Pick>,
}

impl Row {
    pub fn new(label: &str, end: End, pick: Pick) -> Self {
        Self { label: label.into(), note: String::new(), end, pick: Some(pick) }
    }

    pub fn note(mut self, note: String) -> Self {
        self.note = note;
        self
    }
}

pub struct Menu {
    /// Width of the open card.
    wide_card: f32,
    pub page: Page,
    title: &'static str,
    rows: Vec<Row>,
    /// First row on screen, and scroll distance short of a full row.
    from: usize,
    rest: f32,
    /// Row under the pointer.
    over: Option<usize>,
    pick: Option<Pick>,
    card: Layer,
    /// Never shown; settings have no resting form.
    bubble: Layer,
}

impl Menu {
    pub fn new(ui: &Ui, main: &Shape) -> Result<Self> {
        let card = ui.layer((W, HEAD + ROW * SHOWN as f32 + FOOT), |_| Ok(()))?;
        card.visual.SetOffset(ui.v3((left(W), 0.0)))?;
        main.content.Children()?.InsertAtTop(&card.visual)?;
        let bubble = ui.layer((PILL, PILL), |_| Ok(()))?;
        Ok(Self {
            wide_card: W,
            page: Page::Main, title: "", rows: vec![], from: 0, rest: 0.0, over: None, pick: None, card, bubble,
        })
    }

    pub fn remove(self, main: &Shape) -> Result<()> {
        main.content.Children()?.Remove(&self.card.visual)
    }

    pub fn fill(&mut self, ui: &Ui, page: Page, title: &'static str, rows: Vec<Row>) -> Result<()> {
        if page != self.page {
            self.from = 0;
            self.over = None;
            self.card.pulse(ui)?;
        }
        self.page = page;
        self.title = title;
        self.rows = rows;
        self.draw(ui)
    }

    /// What was clicked since the last call.
    pub fn take(&mut self) -> Option<Pick> {
        self.pick.take()
    }

    pub fn unhover(&mut self, ui: &Ui) -> Result<()> {
        if self.over.take().is_some() { self.draw(ui) } else { Ok(()) }
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        let row = ((y - HEAD) / ROW).floor();
        let inside = row >= 0.0 && row < SHOWN as f32 && (0.0..=self.wide_card).contains(&x);
        Some(self.from + row as usize).filter(|r| inside && *r < self.rows.len())
    }

    fn draw(&self, ui: &Ui) -> Result<()> {
        self.card.redraw(ui, |c| {
            let sub = self.page != Page::Main;
            if sub {
                icon(c, &icons::BACK, (PAD + 5.0, 28.0), 20.0, 0.7)?;
            }
            let x = if sub { PAD + 22.0 } else { PAD };
            c.text.draw(c.dc, self.title, style(17.0, 680.0, Align::Left), (x, 15.0, 250.0, 26.0), &c.white(1.0)?)?;
            for (i, row) in self.rows.iter().enumerate().skip(self.from).take(SHOWN) {
                self.draw_row(c, row, HEAD + (i - self.from) as f32 * ROW, self.over == Some(i))?;
            }
            Ok(())
        })
    }

    fn draw_row(&self, c: &Canvas, row: &Row, y: f32, over: bool) -> Result<()> {
        let width = self.wide_card;
        if over && row.pick.is_some() {
            c.pill((PAD - 12.0, y + 1.0, width - PAD * 2.0 + 24.0, ROW - 2.0), &c.white(0.1)?);
        }
        let middle = y + ROW / 2.0;
        let quit = row.pick == Some(Pick::Quit);
        let ink = if quit { c.color(RED, 1.0)? } else { c.white(if row.pick.is_some() { 1.0 } else { 0.5 })? };
        let w = width - PAD * 2.0 - if row.end == End::Nothing { 0.0 } else { 60.0 };
        let high = if row.note.is_empty() { ROW } else { 26.0 };
        c.text.draw(c.dc, &row.label, style(15.0, 500.0, Align::Left), (PAD, y, w, high), &ink)?;
        if !row.note.is_empty() {
            c.text.draw(c.dc, &row.note, style(11.5, 500.0, Align::Left), (PAD, y + 22.0, w, 16.0), &c.white(0.5)?)?;
        }
        match row.end {
            End::Switch(on) => {
                let (sw, sh) = (42.0, 25.0);
                let x = width - PAD - sw;
                c.pill((x, middle - sh / 2.0, sw, sh), &if on { c.color(GREEN, 1.0)? } else { c.white(0.22)? });
                let knob = if on { x + sw - sh / 2.0 } else { x + sh / 2.0 };
                c.disc((knob, middle), sh / 2.0 - 2.0, &c.color((1.0, 1.0, 1.0), 1.0)?);
                Ok(())
            }
            End::More => icon(c, &icons::MORE, (width - PAD - 6.0, middle), 18.0, 0.45),
            End::Word(word) => {
                c.text.draw(c.dc, word, style(15.0, 600.0, Align::Right), (width - PAD - 80.0, y, 80.0, ROW), &c.white(0.55)?)
            }
            End::Nothing => Ok(()),
        }
    }
}

impl Activity for Menu {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, _: Form) -> (f32, f32) {
        (self.wide_card, HEAD + ROW * self.rows.len().clamp(1, SHOWN) as f32 + FOOT)
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        self.card.show(ui, form == Form::Expanded)
    }

    fn set_column(&mut self, ui: &Ui, col: Column) -> Result<()> {
        if self.wide_card == col.width {
            return Ok(());
        }
        self.wide_card = col.width;
        self.card.resize(ui, (col.width, HEAD + ROW * SHOWN as f32 + FOOT))?;
        self.card.visual.SetOffset(ui.v3((col.from, 0.0)))?;
        self.draw(ui)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        let over = self.row_at(x, y);
        if over != self.over {
            self.over = over;
            self.draw(ui)?;
        }
        if what == Pointer::Down {
            self.pick = match over {
                Some(row) => self.rows[row].pick.clone(),
                None if y < HEAD && self.page != Page::Main => Some(Pick::Page(Page::Main)),
                None => None,
            };
        }
        Ok(true)
    }

    fn scroll(&mut self, ui: &Ui, by: f32) -> Result<bool> {
        let end = self.rows.len().saturating_sub(SHOWN);
        self.rest += by;
        let rows = (self.rest / ROW).trunc();
        self.rest -= rows * ROW;
        let to = (self.from as f32 + rows).clamp(0.0, end as f32) as usize;
        if to != self.from {
            self.from = to;
            self.over = None;
            self.draw(ui)?;
        }
        // Lists that fit leave the gesture free to hide the island.
        Ok(end > 0 && (to > 0 || by > 0.0) && (to < end || by < 0.0))
    }

    fn open(&self) {}
}
