//! What the settings offer, in the quick menu and in the window, and what
//! happens when something is changed.

use super::*;
use crate::guide::Step;
use crate::island::pet::Why;
use crate::i18n::{Lang, fill, tr, tr_ctx};
#[cfg(windows)]
use crate::lens;
use crate::settings::Item;
use crate::sources::{bluetooth, github, pins};
use crate::sources::plugins::knobs::{Field, Kind as Knob};
use crate::sources::voice::BACK;
use crate::sources::picture::{self, Picture};
use crate::sources::reel::{self, Reel};
use crate::custom::CustomTheme;
use crate::theme::{set_accent, set_busy, angel, cute, set_angel, set_cute, on_paper, set_paper, from_hsv, Art, Back, Corner, BLUR, COVER, LIGHT, PEN, PRESETS, ROUND, VIVID, ZOOM, Theme};
use crate::render::text::Text;
use crate::shape::Under;
use crate::views::menu::{CustomFlag, End, Named, Pick, Row, Slide, Which};
use crate::{autostart, keys};
use skylight_model::{Buds, Thing, Tone};
use crate::config::discord_id;

use os::{FONTS, LIKE_SYSTEM, STARTUP, UNANIMATED};

const BUDS: [Buds; 3] = [Buds::Stem, Buds::Round, Buds::Hook];

/// What is said of a chat app, whether that is good, and the button beside it.
type Doing = (&'static str, Option<bool>, guide::Button);

const CORNERS: [Corner; 7] = [
    Corner::Round,
    Corner::Cut,
    Corner::Slash,
    Corner::Backslash,
    Corner::Sharp,
    Corner::Hex,
    Corner::Bracket,
];
const MOTIONS: [Motion; 3] = [Motion::Windows, Motion::On, Motion::Off];
const HIDING: [Hide; 3] = [Hide::Off, Hide::Apps, Hide::Always];
const MEMORY: [Shown; 3] = [Shown::Off, Shown::Open, Shown::Bar];
const SPONSOR: &str = "https://github.com/sponsors/COPPSARY";

/// Whether the to-do and the calendar share a card. Only a choice with both on.
fn cards(c: &Config) -> Option<Item> {
    (c.todo_card && c.calendar_card).then(|| Item::Choice {
        label: tr("To-do and calendar").into(), note: tr("Side by side on one card, or each on its own").into(),
        options: words([tr("One card"), tr("Two cards")]), at: Some(!c.todo_beside as usize), what: Which::Cards,
    })
}

fn words(all: impl IntoIterator<Item = &'static str>) -> Vec<std::borrow::Cow<'static, str>> {
    all.into_iter().map(Into::into).collect()
}

fn switch(label: &str, on: bool, pick: Pick) -> Row {
    Row::new(label, End::Switch(on), pick)
}

/// Offered for the icon on the bar.
const EMOJI: [&str; 6] = ["\u{1f338}", "\u{2b50}", "\u{1f525}", "\u{1f319}", "\u{1f431}", "\u{1f340}"];

/// Copied text that is short enough to be an icon.
fn short(text: &str) -> Option<String> {
    let text = text.trim();
    let fits = (1..=16).contains(&text.chars().count()) && !text.contains(|c: char| c.is_control() || c.is_whitespace());
    // A path would be taken for a picture.
    (fits && !std::path::Path::new(text).is_absolute()).then(|| text.into())
}

/// Brings up the chat app, where the question appears.
fn show_chat() {
    let all = sources::calls::running();
    let pids: Vec<u32> = all.into_iter().filter(|p| sources::voice::is(&p.1)).map(|p| p.0).collect();
    launch::focus_process(&pids);
}

/// Where one app is set up on the developer site.
fn app_page(id: &str) -> String {
    format!("{}/{id}/oauth2", sources::voice::DEVELOPERS)
}

/// The Calls page: the switch and the chat apps, or one step of a guide.
/// `messages` is how the app for those is doing, if the system lets it.
fn talk_items(
    calls: bool, own: bool, stage: &Stage, step: Option<Step>, gone: bool, warn: Option<String>, messages: Option<Doing>,
) -> Vec<Item> {
    if let Some(step) = step.filter(|s| s.messages() || *stage != Stage::On) {
        return vec![Item::Guide(Box::new(guide::shown(step, gone, stage, warn)))];
    }
    let chat = sources::voice::name();
    let (note, button) = stage.say();
    let note = match stage {
        Stage::Offer => tr("Not connected. Needs its desktop app, not the browser").into(),
        Stage::On => tr("Connected. The island shows who is talking").into(),
        _ => note,
    };
    let good = match stage {
        Stage::On => Some(true),
        Stage::Trouble(_) => Some(false),
        _ => None,
    };
    let mut items = vec![
        Item::Head(""),
        Item::Row(switch(tr("Show calls"), calls, Pick::Calls).note(tr("Time, mute and volume while the microphone is used").into())),
        Item::Head(tr("Who is talking")),
        Item::Link { label: chat.clone(), note, good, button },
    ];
    if own {
        let remove = Row::new(&fill(tr("Your own {chat} app"), &[("chat", &chat)]), End::Word(tr("Remove")), Pick::RemoveApp);
        items.push(Item::Row(remove.note(tr("Goes back to the one that comes with Skylight").into())));
    }
    if *stage != Stage::On {
        let how = Row::new(&fill(tr("{chat} does not let you in?"), &[("chat", &chat)]), End::More, Pick::Guide(Step::Make));
        items.push(Item::Row(how.note(tr("Four steps show how. Free, once, and takes a few minutes").into())));
    }
    if let Some((note, good, button)) = messages {
        items.push(Item::Head(tr("Who wrote to you")));
        items.push(Item::Link { label: notices::CHAT.into(), note: note.into(), good, button });
    }
    items
}

impl App {
    fn tool_on(&self, i: usize) -> bool {
        if self.pending.iter().any(|p| p.tool == i) {
            return false;
        }
        if i == 1 { self.config.logged } else { connect::connected(i) }
    }

    /// What the user wants from the tools besides the usual.
    pub(super) fn extra(&self) -> connect::Extra {
        connect::Extra {
            commands: self.config.commands,
            cursor_commands: self.config.cursor_commands,
            grok_commands: self.config.grok_commands,
            steps: self.config.steps,
        }
    }

    /// Brings the island and the connected tools in line with the switches for
    /// steps. While they are off the hook program is not started for them.
    fn set_steps(&mut self) -> Option<String> {
        if let Some(view) = &mut self.views.ai {
            view.steps = self.config.steps;
            view.hush();
        }
        let mut trouble = None;
        for tool in (0..ai::TOOLS.len()).filter(|t| *t != 1 && connect::connected(*t)) {
            if let Err(e) = connect::renew(tool, self.extra()) {
                trouble = Some(fill(tr("{} was not changed: {e}"), &[("", &ai::name(ai::TOOLS[tool])), ("e", &e)]));
            }
        }
        trouble
    }

    /// A choice on the card or in either settings page.
    pub(super) fn set_tool(&mut self, i: usize, on: bool) -> Result<Option<String>> {
        let extra = self.extra();
        let write = || connect::set(i, on, extra);
        if let Some(why) = connect::change(&mut self.pending, i, on, write) {
            return Ok(Some(why));
        }
        self.disconnect_trouble[i] = None;
        match i {
            0 => self.config.hooked = on,
            1 => self.config.logged = on,
            2 => self.config.agent = on,
            3 => self.config.plugged = on,
            4 => self.config.cursor = on,
            _ => self.config.grok = on,
        }
        if i == 0 {
            ai::recall();
        }
        ai::follow(self.config.logged);
        if let Some(view) = self.views.ai.as_mut().filter(|_| !on) {
            view.disconnect(&self.ui, i)?;
            self.sync_ai();
        }
        Ok(None)
    }

    /// Rows that are the same in the menu and in the window.
    fn rows(&self, page: Page, trouble: Option<String>) -> Vec<Row> {
        let c = &self.config;
        match page {
            Page::Music => {
                let mut rows = vec![
                    switch(tr("Synced lyrics"), c.lyrics, Pick::Lyrics).note(tr("Sends title and artist to a lyrics service").into()),
                ];
                // A split card has its own place for them.
                if c.lyrics && !self.split() {
                    let row = switch(tr("Lyrics beside the player"), c.lyrics_beside, Pick::LyricsBeside);
                    rows.push(row.note(tr("Off, the full lyrics open over it").into()));
                }
                rows.push(switch(tr("Pause during focus breaks"), c.quiet_break, Pick::Hush));
                rows
            }
            Page::Ai => {
                let mut rows = vec![];
                for (i, tool) in ai::TOOLS.into_iter().enumerate() {
                    let (found, on) = (connect::available(i), self.tool_on(i));
                    let heard = self.views.ai.as_ref().is_some_and(|v| v.heard(i));
                    let note = match (found, on, heard) {
                        (false, ..) => if cfg!(target_os = "macos") { tr("Not found on this Mac") } else { tr("Not found on this PC") },
                        (_, false, _) => tr_ctx("Off", "ai"),
                        // Switched on in the file, which never adds a hook.
                        (_, true, _) if i == 1 && !connect::connected(1) => tr("On. To answer it here, turn it off and on again"),
                        // It runs nothing of others until the user agrees.
                        (_, true, _) if i == 1 => tr("On. To answer it here, type /hooks in it and trust Skylight"),
                        (_, true, false) if i == 2 => tr("On. Appears after your next message"),
                        // It loads plugins only as it starts.
                        (_, true, false) if i == 3 => tr("On. Appears after you restart it"),
                        // Cursor reads its hooks for the next message.
                        (_, true, false) if i == 4 => tr("On. Appears after your next message"),
                        // Grok loads hooks when a session starts.
                        (_, true, false) if i == 5 => tr("On. Appears after you start a new session"),
                        (_, true, false) => tr("On. Appears after your next message in a terminal"),
                        (_, true, true) => tr_ctx("On", "ai"),
                    };
                    let note = ai_row_note(
                        trouble.as_deref(),
                        self.disconnect_trouble[i].as_deref(),
                        &ai::name(tool),
                        note,
                    );
                    let mut row = switch(&ai::name(tool), found && on, Pick::Tool(i)).note(note);
                    row.pick = row.pick.filter(|_| found);
                    rows.push(row);
                    if i == 2 && found && on {
                        let label = fill(tr("Approve {} commands here"), &[("", &ai::name(tool))]);
                        let note = tr("Asks before every one, even those it runs by itself");
                        rows.push(switch(&label, c.commands, Pick::Commands).note(note.into()));
                    }
                    if i == 4 && found && on {
                        let label = fill(tr("Approve {} commands here"), &[("", &ai::name(tool))]);
                        let note = tr("Asks before each shell command");
                        rows.push(switch(&label, c.cursor_commands, Pick::CursorCommands).note(note.into()));
                    }
                    if i == 5 && found && on {
                        let label = fill(tr("Approve {} commands here"), &[("", &ai::name(tool))]);
                        let note = tr("Asks before each shell command");
                        rows.push(switch(&label, c.grok_commands, Pick::GrokCommands).note(note.into()));
                    }
                }
                rows.push(switch(tr("Show AI usage"), c.usage, Pick::Usage).note(tr("Finished work and requests still appear").into()));
                if c.usage {
                    rows.push(switch(tr("Show usage as numbers"), c.numbers, Pick::Numbers));
                }
                rows.push(switch(tr("Show replies"), c.replies, Pick::Replies));
                let note = tr("On the bar, for a few seconds after you send a prompt");
                rows.push(switch(tr("Show what they are doing"), c.steps, Pick::Steps).note(note.into()));
                if c.steps {
                    let note = tr("Such as Hero.tsx. Off, it only says that a file is changed");
                    rows.push(switch(tr("With the name of the file"), c.step_files, Pick::StepFiles).note(note.into()));
                }
                rows
            }
            Page::System => {
                let apps = self.notices.choices();
                let mut rows = vec![];
                for (app, on) in apps {
                    let row = Row::new(&app, End::Switch(on), Pick::App(app.clone()));
                    if !notices::chat(&app) {
                        rows.push(row);
                        continue;
                    }
                    let note = match (on, cfg!(windows)) {
                        (true, true) => tr("Needs \u{201c}Use Windows notifications\u{201d} on in its own settings"),
                        _ => tr("Shows who wrote, never what they wrote"),
                    };
                    rows.push(row.note(note.into()));
                    #[cfg(windows)]
                    if on {
                        let hide = Row::new(&fill(tr("Hide the {app} pop-up"), &[("app", &app)]), End::More, Pick::Popups);
                        rows.push(hide.note(fill(tr("Click {app} there, then turn off notification banners"), &[("app", &app)])));
                    }
                }
                if rows.is_empty() {
                    let label = if cfg!(target_os = "macos") {
                        tr("macOS keeps them to itself").into()
                    } else {
                        tr("Apps appear here after they notify you").into()
                    };
                    rows.push(Row { label, note: String::new(), end: End::Nothing, pick: None });
                }
                rows
            }
            // In the window it looks different.
            Page::Talk => {
                let stage = self.stage();
                let note = if stage == Stage::Offer { tr("Not connected").into() } else { stage.say().0 };
                let mut rows = vec![
                    switch(tr("Show calls"), c.calls, Pick::Calls),
                    Row::new(&sources::voice::name(), End::More, Pick::Chat).note(note),
                ];
                rows.extend(self.messages().map(|m| {
                    let note = m.0.split(['.', '。']).next().unwrap_or_default();
                    Row::new(notices::CHAT, End::More, Pick::Chat).note(note.into())
                }));
                rows
            }
            _ => vec![],
        }
    }

    /// How the app for messages is doing. None on a Mac, which lets no app
    /// read the notifications of others.
    fn messages(&self) -> Option<Doing> {
        if cfg!(target_os = "macos") {
            return None;
        }
        let on = self.config.notify.iter().find(|a| notices::chat(a)).cloned();
        Some(guide::messages(on, self.notices.heard()))
    }

    fn timing(&self) -> Row {
        switch(tr("Show focus timer"), self.config.focus_card, Pick::Focus)
    }

    fn listing(&self) -> Row {
        switch(tr("Show to-do list"), self.config.todo_card, Pick::Todo)
    }

    /// The first page of the quick menu.
    fn first_rows(&self) -> Vec<Row> {
        let more = |label, page| Row::new(label, End::More, Pick::Page(page));
        let mut rows = vec![
            self.timing(),
            self.listing(),
            more(tr("Themes"), Page::Look),
            more(tr("Music"), Page::Music),
            more(tr("AI tools"), Page::Ai),
            more(tr("Notifications"), Page::System),
            more(tr("Calls"), Page::Talk),
            Row::new(tr("App launcher"), End::More, Pick::Launcher),
            Row::new(tr("Plugins"), End::More, Pick::PluginPage),
        ];
        if self.config.shelf && self.config.shelf_phone {
            rows.push(Row::new(tr("Connect a phone"), End::More, Pick::DialPhone));
        }
        rows.extend([
            Row::new(tr("All settings"), End::More, Pick::Window),
            Row::new(tr("Quit"), End::Nothing, Pick::Quit),
        ]);
        rows.splice(0..0, self.update_row());
        rows
    }

    /// The quick menu on the island. Everything else is in the window.
    pub(super) fn fill_menu(&mut self, page: Page, trouble: Option<String>) -> Result<()> {
        let (title, mut rows) = match page {
            Page::Look => {
                let active_custom = self.config.active_custom.as_deref();
                let now = if active_custom.is_some() { None } else { self.config.theme.preset() };
                let all = PRESETS.iter().enumerate();
                let mut rows = vec![Row::new(tr("Customize"), End::More, Pick::Window)];
                rows.extend(all.map(|(i, p)| {
                    Row::new(tr(p.name), if now == Some(i) { End::Word(tr_ctx("On", "theme")) } else { End::Nothing }, Pick::Theme(i))
                }));
                for ct in &self.custom_store.themes {
                    let on = active_custom == Some(ct.id.as_str());
                    rows.push(Row::new(&ct.name, if on { End::Word(tr_ctx("On", "theme")) } else { End::Nothing }, Pick::CustomTheme(ct.id.clone())));
                }
                rows.push(Row::new(tr("Custom"), End::More, Pick::OpenStudio));
                (tr("Themes"), rows)
            }
            Page::Music => (tr("Music"), self.rows(page, trouble)),
            Page::Ai => (tr("AI tools"), self.rows(page, trouble)),
            Page::System => (tr("Notifications"), self.rows(page, trouble)),
            Page::Talk => (tr("Calls"), self.rows(page, trouble)),
            _ => (tr("Quick settings"), self.first_rows()),
        };
        if let Some(note) = &self.save_trouble {
            rows.insert(0, Row { label: tr("Changes were not saved").into(), note: note.clone(), end: End::Nothing, pick: None });
        } else if let Some(note) = &self.watch_trouble {
            rows.insert(0, Row { label: tr("Live reload is off").into(), note: note.clone(), end: End::Nothing, pick: None });
        }
        if let Some(menu) = &mut self.views.menu {
            menu.fill(&self.ui, page, title, rows)?;
        }
        Ok(())
    }

    /// Everything on one page of the window.
    fn items(&self, page: Page, trouble: Option<String>) -> Vec<Item> {
        let c = &self.config;
        let t = &c.theme;
        let slide = |label: &'static str, unit: &'static str, range, at, what| Item::Slide { label: label.into(), note: String::new(), unit: unit.into(), range, at, what };
        let on = |label: &str, on, pick, note: &str| Item::Row(switch(label, on, pick).note(note.into()));
        let mut items = vec![Item::Head("")];
        match page {
            Page::Look => {
                items.push(Item::Themes {
                    active_preset: if c.active_custom.is_some() { None } else { t.preset() },
                    active_custom: c.active_custom.clone(),
                    custom: self.custom_store.tiles(),
                });
            }
            Page::Colours => {
                items.push(Item::Head(tr("Colour")));
                let [(h, s, v), (line, rich, _)] = self.shades;
                items.push(slide(tr("Hue"), "\u{b0}", (0, 360), (h * 360.0).round() as u32, Slide::Hue));
                items.push(slide(tr("Richness"), "%", (0, 100), (s * 100.0).round() as u32, Slide::Rich));
                items.push(slide(tr("Brightness"), "%", (0, 100), (v / LIGHT * 100.0).round().min(100.0) as u32, Slide::Light));
                if t.back != Back::Solid {
                    items.push(Item::Head(if t.back == Back::Glass { tr("Glass") } else { tr("Picture") }));
                    items.push(slide(tr("Blur"), " px", BLUR, t.blur, Slide::Blur));
                    items.push(slide(tr("Tint"), "%", COVER, t.cover, Slide::Cover));
                    items.push(slide(tr("Colour strength"), "%", VIVID, t.vivid, Slide::Vivid));
                }
                if t.art().is_some() {
                    let spot = t.spot();
                    items.push(slide(tr("Zoom"), "%", ZOOM, spot.zoom, Slide::Zoom));
                    items.push(slide(tr("Left to right"), "%", (0, 100), spot.across, Slide::Across));
                    items.push(slide(tr("Top to bottom"), "%", (0, 100), spot.down, Slide::Down));
                }
                items.push(Item::Head(tr("Corners")));
                items.push(Item::Shapes {
                    options: CORNERS.iter().enumerate().map(|(i, k)| (*k, Pick::Choose(Which::Corner, i))).collect(),
                    at: t.corner,
                });
                if sized(t.corner) {
                    items.push(slide(tr("Corner size"), " px", ROUND, t.round, Slide::Round));
                }
                items.push(Item::Head(tr("Outline")));
                items.push(slide(tr("Strength"), "%", (0, 100), t.edge, Slide::Edge));
                items.push(slide(tr("Width"), " px", PEN, t.pen, Slide::Pen));
                items.push(slide(tr("Hue"), "\u{b0}", (0, 360), (line * 360.0).round() as u32, Slide::LineHue));
                items.push(slide(tr("Richness"), "%", (0, 100), (rich * 100.0).round() as u32, Slide::LineRich));
                items.push(slide(tr("Light from above"), "%", (0, 100), t.shine, Slide::Shine));
                items.push(on(
                    tr("Colours from album cover"),
                    c.cover_colours,
                    Pick::CoverColours,
                    tr("Follows the current song's cover on the outline and light"),
                ));
                items.push(on(
                    tr("Dynamic background tint"),
                    c.cover_tint,
                    Pick::CoverTint,
                    tr("Tint the island background using the album cover's colours."),
                ));
                if c.cover_tint {
                    items.push(slide(tr("Tint intensity"), "%", (0, 100), c.cover_tint_strength, Slide::CoverTintStrength));
                }
            }
            Page::Extras => {
                items.push(Item::Head(tr("Christmas")));
                items.push(on(tr("Snow globe"), t.snow, Pick::Snow, tr("With any theme. Open, swipe or pull the island to shake it")));
                items.push(on(tr("Tree and lights"), t.tree, Pick::Tree, tr("With any theme. The trees show while the island is open")));
                items.push(Item::Head(tr("Ribbon")));
                items.push(on(tr("Bow and pattern"), t.ribbon, Pick::Ribbon, tr("With any theme. Takes the colour of the outline")));
                items.push(Item::Head(tr("Angel")));
                items.push(on(tr("Wings"), t.angel, Pick::Angel, tr("With any theme. The inside turns pearly on a light colour")));
                items.push(Item::Head(tr("Background picture")));
                let own = &t.pictures[t.slot()];
                let name = own.as_deref().map(std::path::Path::new).and_then(|p| p.file_name());
                let note = trouble.or(name.map(|n| n.to_string_lossy().into_owned()));
                let note = note.unwrap_or(match t.kit {
                    Some(_) => tr("This theme's own picture. You can use one of yours instead").into(),
                    None => tr("Any photo or image. A copy is kept, so you can move the original").into(),
                });
                items.push(Item::Row(Row::new(tr("Choose a picture"), End::More, Pick::Picture).note(note)));
                if own.is_some() {
                    let label = if t.kit.is_some() { tr("Use the original picture") } else { tr("Remove the picture") };
                    items.push(Item::Row(Row::new(label, End::Nothing, Pick::NoPicture)));
                }
            }
            Page::Studio => {
                items.push(Item::StudioBar { back: Page::Look, action: Some((tr("New Theme"), Pick::NewCustom)) });
                if let Some(note) = trouble.or_else(|| self.custom_trouble.clone()) {
                    items.push(Item::Row(Row { label: tr("Custom themes").into(), note, end: End::Nothing, pick: None }));
                }
                let renaming = self.settings.as_ref().and_then(|s| s.rename_edit.clone());
                if self.custom_store.themes.is_empty() {
                    items.push(Item::Head(tr("Your themes")));
                    items.push(Item::Row(
                        Row::new(tr("No custom themes yet"), End::Word(tr("Create")), Pick::NewCustom)
                            .note(tr("A new theme starts from the look you have now").into()),
                    ));
                } else {
                    items.push(Item::Head(tr("Your themes")));
                    for ct in &self.custom_store.themes {
                        if let Some((Named::Theme(ref rid), ref draft_name)) = renaming {
                            if rid == &ct.id {
                                items.push(Item::RenameField { target: Named::Theme(ct.id.clone()), name: draft_name.clone() });
                            }
                        }
                        let active = c.active_custom.as_deref() == Some(ct.id.as_str());
                        items.push(Item::CustomRow { theme: ct.clone(), active });
                    }
                }
                items.push(Item::Row(Row::new(tr("Import theme"), End::More, Pick::ImportCustom).note(tr("From a .skytheme file").into())));
            }
            Page::Editor => {
                items.push(Item::StudioBar { back: Page::Studio, action: Some((tr("Save"), Pick::SaveCustom)) });
                if let Some(note) = trouble.or_else(|| self.custom_trouble.clone()) {
                    items.push(Item::Row(Row { label: tr("Custom theme").into(), note, end: End::Nothing, pick: None }));
                }
                if let Some(draft) = &self.studio_draft {
                    items.push(Item::Preview(draft.clone()));
                    let renaming = self.settings.as_ref().and_then(|s| s.rename_edit.clone());
                    if let Some((Named::Draft, ref draft_name)) = renaming {
                        items.push(Item::RenameField { target: Named::Draft, name: draft_name.clone() });
                    } else {
                        items.push(Item::Row(Row::new(tr("Name"), End::Word(tr("Rename")), Pick::RenameDraft).note(draft.name.clone())));
                    }
                    if self.studio_base.as_ref().is_some_and(|base| base != draft) {
                        items.push(Item::Row(Row::new(tr("Reset changes"), End::Nothing, Pick::ResetCustom)));
                    }
                    items.push(Item::Row(Row::new(tr("Export theme"), End::More, Pick::ExportCustom).note(tr("Saved as one file in Downloads, picture included").into())));
                    items.push(Item::Head(tr("Background")));
                    let back_row = |label, back| {
                        let end = if draft.back == back { End::Word(tr_ctx("On", "theme")) } else { End::Nothing };
                        Item::Row(Row::new(label, end, Pick::CustomBack(back)))
                    };
                    items.push(back_row(tr("Solid colour"), Back::Solid));
                    items.push(back_row(tr("Glass blur"), Back::Glass));
                    items.push(back_row(tr("Background image"), Back::Picture));
                    let image_note = draft.image.clone().unwrap_or_else(|| {
                        tr("PNG, JPG, WebP, or GIF. Copied into Skylight custom-themes storage").into()
                    });
                    items.push(Item::Row(Row::new(
                        if draft.image.is_some() { tr("Change image") } else { tr("Import image") },
                        End::More,
                        Pick::ChooseCustomImage,
                    ).note(image_note)));
                    if draft.image.is_some() {
                        items.push(Item::Row(Row::new(tr("Remove image"), End::Nothing, Pick::RemoveCustomImage)));
                        items.push(slide(tr("Zoom"), "%", ZOOM, draft.spot.zoom, Slide::Zoom));
                        items.push(slide(tr("Left to right"), "%", (0, 100), draft.spot.across, Slide::Across));
                        items.push(slide(tr("Top to bottom"), "%", (0, 100), draft.spot.down, Slide::Down));
                    }
                    items.push(Item::Head(tr("Colour")));
                    let [(h, s, v), (line, rich, _)] = self.studio_shades;
                    items.push(slide(tr("Hue"), "\u{b0}", (0, 360), (h * 360.0).round() as u32, Slide::Hue));
                    items.push(slide(tr("Richness"), "%", (0, 100), (s * 100.0).round() as u32, Slide::Rich));
                    items.push(slide(tr("Brightness"), "%", (0, 100), (v / LIGHT * 100.0).round().min(100.0) as u32, Slide::Light));
                    if draft.back != Back::Solid {
                        items.push(Item::Head(if draft.back == Back::Glass { tr("Glass") } else { tr("Image") }));
                        items.push(slide(tr("Blur"), " px", BLUR, draft.blur, Slide::Blur));
                        items.push(slide(tr("Tint"), "%", COVER, draft.cover, Slide::Cover));
                        items.push(slide(tr("Colour strength"), "%", VIVID, draft.vivid, Slide::Vivid));
                    }
                    items.push(Item::Head(tr("Shape")));
                    items.push(Item::Shapes {
                        options: CORNERS.iter().map(|k| (*k, Pick::CustomCorner(*k))).collect(),
                        at: draft.corner,
                    });
                    if sized(draft.corner) {
                        items.push(slide(tr("Corner size"), " px", ROUND, draft.round, Slide::Round));
                    }
                    items.push(Item::Head(tr("Outline")));
                    items.push(slide(tr("Strength"), "%", (0, 100), draft.edge, Slide::Edge));
                    items.push(slide(tr("Width"), " px", PEN, draft.pen, Slide::Pen));
                    items.push(slide(tr("Hue"), "\u{b0}", (0, 360), (line * 360.0).round() as u32, Slide::LineHue));
                    items.push(slide(tr("Richness"), "%", (0, 100), (rich * 100.0).round() as u32, Slide::LineRich));
                    items.push(slide(tr("Light from above"), "%", (0, 100), draft.shine, Slide::Shine));
                    items.push(Item::Head(tr("Effects")));
                    items.push(on(tr("Snow globe"), draft.snow, Pick::CustomToggle(CustomFlag::Snow), tr("With any theme. Open, swipe or pull the island to shake it")));
                    items.push(on(tr("Tree and lights"), draft.tree, Pick::CustomToggle(CustomFlag::Tree), tr("The trees show while the island is open")));
                    items.push(on(tr("Ribbon"), draft.ribbon, Pick::CustomToggle(CustomFlag::Ribbon), tr("Bow and pattern in the outline colour")));
                    items.push(on(tr("Angel wings"), draft.angel, Pick::CustomToggle(CustomFlag::Angel), tr("Soft wings behind the island")));
                } else {
                    items.push(Item::Row(Row::new(tr("No theme selected"), End::Word(tr("Back")), Pick::OpenStudio)));
                }
            }
            Page::Island => {
                items.push(Item::Choice {
                    label: tr("Style").into(), note: tr("Floating, or joined to the edge of the screen").into(),
                    options: words([tr("Island"), tr("Notch")]), at: Some(c.notch as usize), what: Which::Style,
                });
                // Only a screen with a camera has the choice.
                let camera = self.windows.camera().is_some();
                if camera {
                    items.push(Item::Choice {
                        label: tr("Notch layout").into(), note: tr("Under the camera, or a part on each side of it").into(),
                        options: words([tr("Below"), tr("Split")]), at: Some(c.notch_split as usize), what: Which::NotchLayout,
                    });
                }
                if camera && c.notch_split {
                    items.push(Item::Choice {
                        label: tr("Split bar").into(), note: tr("Short leaves more of the menu bar free").into(),
                        options: words([tr("Short"), tr("Long")]), at: Some(c.split_long as usize), what: Which::SplitLength,
                    });
                }
                // Split, it is always the wide bar.
                if !(camera && c.notch_split) {
                    items.push(on(tr("Wide bar"), c.wide, Pick::Wide, tr("Music and AI usage side by side")));
                }
            }
            Page::Showing => {
                #[cfg(target_os = "linux")]
                let hiding = if crate::desk::missing() { tr("Sees all apps once its GNOME extension runs. Sign out and in") } else { tr("Over apps, or until you call it") };
                #[cfg(not(target_os = "linux"))]
                let hiding = tr("Over apps, or until you call it");
                items.push(Item::Choice {
                    label: tr("Auto hide").into(), note: hiding.into(),
                    options: words([tr("Off"), tr("Over apps"), tr_ctx("Always", "hide")]), at: HIDING.iter().position(|h| *h == c.hide), what: Which::Hide,
                });
                if c.hide != Hide::Off {
                    let key = if c.shortcuts && !c.keys[0].is_empty() { fill(tr("{} always works"), &[("", &c.keys[0])]) } else { tr("Set a shortcut to call it otherwise").into() };
                    items.push(on(tr("Rest on the top edge to call it"), c.edge, Pick::Edge, &key));
                    items.push(on(tr("Alerts while hidden"), c.alerts, Pick::Alerts, tr("Questions from AI tools always show")));
                }
                items.push(on(tr("Show over fullscreen apps"), c.fullscreen, Pick::Fullscreen, tr("Such as games and videos")));
                items.push(on(tr("Hide when nothing is active"), c.hide_when_idle, Pick::Idle, ""));
            }
            Page::Movement => {
                let note = if os::animations_on() { "" } else { tr(UNANIMATED) };
                items.push(Item::Choice {
                    label: tr("Animations").into(), note: note.into(), options: words([tr(LIKE_SYSTEM), tr("On"), tr("Off")]),
                    at: MOTIONS.iter().position(|m| *m == c.motion), what: Which::Animations,
                });
                items.push(Item::Choice {
                    label: tr("One swipe moves").into(), note: tr("Several goes further with a long or strong swipe").into(),
                    options: words([tr("One card"), tr("Several")]), at: Some(!c.single as usize), what: Which::Swipe,
                });
                items.push(on(tr("Stretch when pulled"), c.stretchy, Pick::Stretchy, tr("Follows your fingers and springs back")));
            }
            Page::Pet => {
                items.push(Item::Pets { at: c.pet, now: c.pet, names: c.pet_names.clone() });
                if c.pet.is_some() {
                    items.push(on(tr("Pops up now and then"), c.visits, Pick::Visits, tr("Just to say hi. Not in calls or focus rounds")));
                    if c.visits {
                        items.push(slide(tr("About every"), tr(" min"), (5, 120), c.visit_minutes.min(120), Slide::Visits));
                    }
                    items.push(on(tr("Comes when an AI tool is done"), c.visit_done, Pick::VisitDone, tr("Right after the card about it")));
                    // A Mac lets no app see the notifications of others.
                    if !cfg!(target_os = "macos") {
                        items.push(on(tr("Comes after notifications"), c.visit_notice, Pick::VisitNotice, tr("At most once a minute")));
                    }
                }
            }
            Page::System => {
                items.push(on(tr("Charging and power mode"), c.power, Pick::Power, tr("Also low battery and energy saver")));
                if c.power {
                    items.push(slide(tr("Low battery at"), "%", (5, 50), c.low, Slide::Low));
                }
                let keys = if cfg!(target_os = "macos") { "Caps Lock" } else { tr("Caps Lock, Num Lock and Scroll Lock") };
                items.push(on(tr("Lock keys"), c.locks, Pick::Locks, keys));
                items.push(on(tr("Microphone mute"), c.mics, Pick::Mics, ""));
                items.push(on(tr("Keyboard language"), c.layouts, Pick::Layouts, tr("The system shows this too")));
                // A Mac lets no app ask how bright its screen is.
                let levels = if cfg!(target_os = "macos") { tr("Volume") } else { tr("Volume and brightness") };
                items.push(on(levels, c.levels, Pick::Levels, tr("The system shows this too")));
                items.push(on(tr("Bluetooth devices"), c.devices, Pick::Devices, tr("Headphones, earbuds, keyboards and more")));
                if c.devices {
                    for (i, d) in bluetooth::worn().into_iter().take(4).enumerate() {
                        let (thing, tone) = c.look_of(&d);
                        if d.kind == bluetooth::Kind::Earbuds {
                            items.push(Item::Choice {
                                label: tr("Shape").into(), note: d.name.clone(), options: words([tr("Stem"), tr("Round"), tr("Sport")]),
                                at: BUDS.iter().position(|b| Thing::Buds(*b) == thing), what: Which::Shape(i as u8),
                            });
                        }
                        items.push(Item::Choice {
                            label: tr("Colour").into(), note: d.name.clone(),
                            options: words([tr("White"), tr("Black"), tr("Silver"), tr("Blue"), tr("Pink")]),
                            at: Tone::ALL.iter().position(|t| *t == tone), what: Which::Tone(i as u8),
                        });
                    }
                    items.push(Item::Head(tr("See how they come in")));
                    items.push(Item::Things);
                }
                items.push(Item::Head(tr("Memory")));
                items.push(Item::Choice {
                    label: tr("Memory use").into(), note: tr("Shows by itself when memory runs low").into(),
                    options: words([tr("Off"), tr("When open"), tr("Always")]), at: MEMORY.iter().position(|m| *m == c.memory), what: Which::Memory,
                });
            }
            Page::Notices => {
                items.push(Item::Head("GitHub"));
                items.push(on(tr("GitHub pull requests"), c.github, Pick::GitHub, &self.github_note()));
                if c.github {
                    items.push(on(tr("Checks"), c.github_checks, Pick::GitHubChecks, tr("Passed and failed check runs and statuses")));
                    items.push(on(tr("Review requests"), c.github_review_requests, Pick::GitHubReviewRequests, tr("When your review is requested or removed")));
                    items.push(on(tr("Reviews"), c.github_reviews, Pick::GitHubReviews, tr("Approvals, change requests and comments on your pull requests")));
                    items.push(on(tr("Merges"), c.github_merges, Pick::GitHubMerges, tr("When your pull requests are merged")));
                    let checking = matches!(self.github_status, github::GhStatus::Checking);
                    let mut row = Row::new(tr("Check now"), End::Word(if checking { tr("Checking\u{2026}") } else { tr("Check") }), Pick::GitHubCheck);
                    row.pick = row.pick.filter(|_| !checking);
                    items.push(Item::Row(row));
                }
                items.push(Item::Head(if cfg!(target_os = "macos") {
                    tr("Notifications from apps")
                } else {
                    tr("Apps that may show notifications")
                }));
                items.extend(self.rows(page, trouble).into_iter().map(Item::Row));
            }
            Page::Focus => {
                let add = if c.notch { tr("Add to notch") } else { tr("Add to island") };
                let card = switch(add, c.focus_card, Pick::Focus);
                items.push(Item::Row(card.note(tr("Swipe sideways on the open card to find it, then press play").into())));
                items.push(slide(tr("Work"), tr(" min"), (1, 120), c.focus.min(120), Slide::Work));
                items.push(slide(tr("Break"), tr(" min"), (1, 60), c.rest.min(60), Slide::Rest));
                items.push(on(tr("Pause music during breaks"), c.quiet_break, Pick::Hush, ""));
            }
            Page::Todo => {
                let add = if c.notch { tr("Add to notch") } else { tr("Add to island") };
                let card = switch(add, c.todo_card, Pick::Todo);
                let note = if c.calendar_card && c.todo_beside {
                    tr("It shows beside the month, on the Calendar card")
                } else {
                    tr("Swipe sideways on the open card to find it, then type a task")
                };
                items.push(Item::Row(card.note(note.into())));
                items.extend(cards(c));
            }
            Page::Calendar => {
                let add = if c.notch { tr("Add to notch") } else { tr("Add to island") };
                let card = switch(add, c.calendar_card, Pick::Calendar);
                items.push(Item::Row(card.note(tr("Swipe sideways on the open card to find it, or click the date on the bar").into())));
                items.extend(cards(c));
            }
            Page::Clips => {
                let add = if c.notch { tr("Add to notch") } else { tr("Add to island") };
                let card = switch(add, c.clip_card, Pick::Clips);
                items.push(Item::Row(card.note(tr("The last texts, links and pictures you copied, to copy again or drag out").into())));
                let broken = self.views.clips.as_ref().is_some_and(Clips::broken);
                let folder = pins::folder();
                let note = if broken { tr("Cannot read or write {path}") } else { tr("In {path}") };
                items.push(on(tr("Save pinned ones"), c.clip_save, Pick::ClipSave, &fill(note, &[("path", &folder.display())])));
                items.push(Item::Row(Row::new(tr("Clear everything"), End::Nothing, Pick::ClipClear).note(tr("Also pinned and saved ones").into())));
                items.push(Item::Hint(tr("The rest is only in memory, and gone when Skylight closes. What a password manager marks as secret is left out. Nothing is sent anywhere").into()));
            }
            Page::Shelf => {
                let card = switch(tr("Open when I drag files or links"), c.shelf, Pick::Shelf);
                items.push(Item::Row(card.note(tr("Drop them on the island, and drag them out where you need them").into())));
                if c.shelf {
                    items.push(on(tr("Keep files that I copy too"), c.shelf_copies, Pick::ShelfCopies, tr("Whenever you copy or cut files in another app")));
                    items.push(on(tr("Show icons of websites"), c.shelf_icons, Pick::ShelfIcons, tr("Asks the website of a link for its icon. It is told nothing else")));
                    items.push(on(tr("Connect a phone"), c.shelf_phone, Pick::ShelfPhone, tr("To send files here over your own network. It scans a code on the shelf")));
                    if c.shelf_phone {
                        let folder = crate::sources::phone::folder(&c.phone_folder);
                        let note = trouble.unwrap_or_else(|| folder.display().to_string());
                        items.push(Item::Row(Row::new(tr("Save its files to"), End::More, Pick::PhoneFolder).note(note)));
                        if !c.phone_folder.is_empty() {
                            items.push(Item::Row(Row::new(tr("Save them to your downloads again"), End::Nothing, Pick::PhoneHome)));
                        }
                    }
                }
                items.push(Item::Hint(tr("Files stay where they are, and are only ever copied. All of it is forgotten when Skylight closes").into()));
            }
            Page::Launcher => {
                let add = if c.notch { tr("Add to notch") } else { tr("Add to island") };
                let card = switch(add, c.launcher_card, Pick::LauncherCard);
                items.push(Item::Row(card.note(tr("Swipe sideways on the open card to find it").into())));
                items.push(Item::Row(Row::new(tr("App launcher"), End::More, Pick::Launcher).note(c.keys[4].clone())));
                items.push(Item::Hint(tr("Point at an app there and click its pin to keep it in front").into()));
            }
            Page::Plugins => {
                let plain = |label: &str, note: &str| Item::Row(Row { label: label.into(), note: note.into(), end: End::Nothing, pick: None });
                if let Some(trouble) = &trouble {
                    items.push(plain(tr("Changes were not saved"), trouble));
                }
                let all = plugins::list();
                if !all.is_empty() {
                    items.extend(all.into_iter().map(|p| Item::Plugin(Box::new(p))));
                    items.push(Item::Head(""));
                }
                items.push(Item::Row(Row::new(tr("Browse plugins"), End::More, Pick::Page(Page::Store))));
                items.push(Item::Row(Row::new(tr("Open the plugins folder"), End::More, Pick::PluginFolder)));
                if store::any() {
                    items.push(Item::Head(tr("Updates")));
                    items.push(on(tr("Look for new versions"), c.plugin_news, Pick::PluginNews, tr("Once a day, of plugins you installed here")));
                    if c.plugin_news {
                        items.push(on(tr("Install them by themselves"), c.plugin_auto, Pick::PluginAuto, tr("Not when they run or need something else than before")));
                    }
                }
                items.push(Item::Hint(tr("Plugins are made by others and can do all that you can. Only turn on those you trust").into()));
            }
            Page::Plugin => {
                items.push(Item::StudioBar { back: Page::Plugins, action: None });
                let Some(mut p) = self.plugin_page.as_ref().and_then(|id| plugins::list().into_iter().find(|p| p.id == *id)) else { return items };
                let (id, name, on) = (p.id.clone(), p.name.clone(), p.on);
                let fields = std::mem::take(&mut p.settings);
                p.alone = true;
                items.push(Item::Plugin(Box::new(p)));
                // The dock is not on the island.
                if on && id != plugins::DOCK {
                    let wide = c.wide || c.notch_split && self.windows.camera().is_some();
                    let note = if wide { tr("Its logo and a short value, beside the time") } else { tr("Needs Wide bar, under Island") };
                    let pin = switch(tr("Show on the closed island"), c.plugin_pins.contains(&id), Pick::PluginPin(id.clone()));
                    items.push(Item::Row(pin.note(note.into())));
                    items.push(Item::Hint(tr("Swipe sideways on the open card to find it").into()));
                }
                if let Some(trouble) = &trouble {
                    items.push(Item::Head(""));
                    items.push(Item::Row(Row { label: tr("Changes were not saved").into(), note: trouble.clone(), end: End::Nothing, pick: None }));
                }
                let values = plugins::knobs::values(&id, &fields);
                items.extend(plugin_settings(&id, fields, &values, on));
                items.push(Item::Hint(fill(tr("{name} gets what you set here. Skylight itself sends it nowhere"), &[("name", &name)])));
            }
            Page::Store => {
                let plain = |label: &str, note: &str| Item::Row(Row { label: label.into(), note: note.into(), end: End::Nothing, pick: None });
                if let Some(trouble) = &trouble {
                    items.push(plain(tr("Changes were not saved"), trouble));
                }
                let (stage, all) = store::offers();
                match stage {
                    store::Stage::Reading => items.push(plain(tr("Reading the list\u{2026}"), "")),
                    store::Stage::Offline => {
                        let again = Row::new(tr("The list could not be read"), End::Word(tr("Try again")), Pick::StoreAgain);
                        items.push(Item::Row(again.note(tr("Are you connected to the internet?").into())));
                    }
                    store::Stage::There => items.extend(all.into_iter().map(|p| Item::Plugin(Box::new(p)))),
                }
                items.push(Item::Head(""));
                items.push(Item::Row(Row::new(tr("Add your own to this list"), End::More, Pick::PluginSite(store::HOME.into()))));
                items.push(Item::Hint(tr("Someone from Skylight looked at each version here, but can miss things. Only install those you trust").into()));
            }
            Page::Bar => {
                // Split round a camera, it is always the wide bar.
                let room = if c.notch_split && self.windows.camera().is_some() {
                    tr("On both sides of the camera")
                } else if c.wide {
                    tr("Left of the music")
                } else {
                    tr("Needs Wide bar, under Island")
                };
                items.push(on(tr("Time"), c.bar_clock, Pick::BarClock, room));
                items.push(on(tr("Date"), c.bar_date, Pick::BarDate, tr("The weekday and the day")));
                items.push(on(tr("Battery"), c.bar_battery, Pick::BarBattery, tr("On a computer that has one")));
                items.push(on(tr("Tasks left"), c.bar_tasks, Pick::BarTasks, tr("Needs the to-do list")));
                items.push(on(tr("AI tools"), c.bar_ai, Pick::BarAi, tr("Usage and work in progress. Requests still pop up")));
                items.push(Item::Head(tr("Your icon")));
                let picture = std::path::Path::new(&c.bar_icon).is_absolute();
                let note = match &trouble {
                    Some(trouble) => trouble.clone(),
                    None if picture => tr("Using your picture").into(),
                    None => tr("Or copy your own and paste it below").into(),
                };
                items.push(Item::Choice {
                    label: tr("Emoji").into(), note, options: words(EMOJI),
                    at: EMOJI.iter().position(|e| *e == c.bar_icon), what: Which::BarIcon,
                });
                items.push(Item::Row(Row::new(tr("Paste emoji or emoticon"), End::Nothing, Pick::PasteIcon)));
                items.push(Item::Row(Row::new(tr("Choose a picture"), End::More, Pick::IconPicture).note(tr("Such as a PNG").into())));
                if !c.bar_icon.is_empty() {
                    items.push(Item::Row(Row::new(tr("Remove the icon"), End::Nothing, Pick::NoIcon)));
                }
            }
            Page::Keys => {
                let note = if self.taken.is_empty() { String::new() } else { fill(tr("{} in use elsewhere"), &[("", &self.taken.join(", "))]) };
                items.push(on(tr("Keyboard shortcuts"), c.shortcuts, Pick::Keys, &note));
                items.push(Item::Head(tr("Click one, then press the keys. Backspace removes it")));
                let labels = [tr("Open or close"), tr("Next player"), tr("Play or pause"), tr("Open the clipboard"), tr("App launcher"), tr("Plugins")];
                // The clipboard's does nothing without its card, nor the plugins' without any.
                let of_use = |which: usize| match which { 3 => c.clip_card, 5 => self.state.has(Kind::Plugin), _ => true };
                for (which, label) in labels.into_iter().enumerate().filter(|(which, _)| of_use(*which)) {
                    items.push(Item::Key { label, value: c.keys[which].clone(), which });
                }
            }
            Page::General => {
                items.push(on(tr(STARTUP), autostart::enabled(), Pick::Start, ""));
                // Linux has no way to keep a window out of screenshots.
                #[cfg(any(windows, target_os = "macos"))]
                let glass = match (cfg!(windows), t.back == Back::Glass && behind::hides()) {
                    (true, true) => tr("Glass always does this, or it would see itself"),
                    (true, false) => "",
                    // A Mac decides itself what recorders may see.
                    (false, _) => tr("Some screen recorders show it anyway"),
                };
                #[cfg(any(windows, target_os = "macos"))]
                items.push(on(tr("Hide from screenshots and sharing"), c.private, Pick::Private, glass));
                let langs = Lang::all();
                items.push(Item::List {
                    label: tr("Language").into(), note: String::new(),
                    options: langs.iter().map(|l| l.label().into()).collect(),
                    at: langs.iter().position(|l| *l == c.lang), what: Which::Language,
                });
                items.push(Item::Choice {
                    label: tr("Font").into(), note: String::new(), options: words(FONTS.iter().map(|f| tr(f.0))),
                    at: FONTS.iter().position(|f| f.1 == c.font.as_deref()), what: Which::Font,
                });
                // Older versions of Windows cannot look behind just one window.
                if !behind::hides() {
                    items.push(slide(tr("Glass to black"), "%", (0, 100), c.settings_black, Slide::Black));
                }
                items.push(Item::Head(""));
                items.push(Item::Row(self.version_row()));
                items.push(on(tr("Check for updates"), c.updates, Pick::Updates, tr("Asks GitHub every 4 hours. Installs nothing without your click")));
                items.push(Item::Row(Row::new(tr("Support Skylight"), End::More, Pick::Sponsor)));
                items.push(Item::Row(Row::new(tr("Quit Skylight"), End::Nothing, Pick::Quit)));
            }
            Page::Talk => {
                let mut talk = talk_items(c.calls, !c.discord_app.is_empty(), &self.stage(), self.step, self.gone, trouble, self.messages());
                if let Some(item) = self.diagnostic_item() {
                    talk.insert(0, item);
                }
                return talk;
            }
            _ => items.extend(self.rows(page, trouble).into_iter().map(Item::Row)),
        }
        if let Some(item) = self.diagnostic_item() {
            items.insert(0, item);
        }
        items
    }

    fn diagnostic_item(&self) -> Option<Item> {
        if let Some(note) = &self.save_trouble {
            Some(Item::Row(Row { label: tr("Changes were not saved").into(), note: note.clone(), end: End::Nothing, pick: None }))
        } else {
            self.watch_trouble.as_ref().map(|note| {
                Item::Row(Row { label: tr("Live reload is off").into(), note: note.clone(), end: End::Nothing, pick: None })
            })
        }
    }

    fn github_note(&self) -> String {
        github_status_note(self.config.github, &self.github_status)
    }

    /// Brings the window up to date, if it is open. With `only`, only when it
    /// shows that page.
    pub(super) fn fill_settings(&mut self, only: Option<Page>, trouble: Option<String>) -> Result<()> {
        let Some(page) = self.settings.as_ref().map(|s| s.page) else { return Ok(()) };
        // Results can be from any page.
        if only.is_some_and(|p| p != page && page != Page::Search) { Ok(()) } else { self.turn(page, trouble) }
    }

    fn turn(&mut self, page: Page, trouble: Option<String>) -> Result<()> {
        if page == Page::Plugins {
            self.sync_plugins()?;
        }
        let was = self.settings.as_ref().map(|s| s.page);
        if page == Page::Store && was != Some(page) {
            store::open();
        } else if page != Page::Store && was == Some(Page::Store) {
            store::close();
        }
        let items = match self.settings.as_ref().map(|s| s.sought()) {
            Some(Ok(typed)) if page == Page::Search => crate::settings::results(typed, |page| self.items(page, None)),
            _ => self.items(page, trouble),
        };
        let theme = self.shown_theme();
        match &mut self.settings {
            Some(s) => {
                s.sync_custom_thumbs(&self.custom_store, self.studio_draft.as_ref());
                s.fill(&self.ui, page, items, &theme)?;
                // What the last page was drawn with is of no use any more.
                if was != Some(page) {
                    self.ui.gpu.trim();
                }
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// How connecting the chat app is going.
    pub(super) fn stage(&self) -> Stage {
        if sources::voice::linked() && guide::pretended().is_none() {
            Stage::On
        } else if self.waiting {
            Stage::Waiting
        } else {
            self.trouble.clone().map_or(Stage::Offer, Stage::Trouble)
        }
    }

    /// Connecting the chat app worked or did not, or it was disconnected.
    pub(super) fn linked(&mut self, trouble: Option<Trouble>) -> Result<()> {
        let on = sources::voice::linked();
        // Signing out of another app says so too, while this one is asked.
        let asked = (on || trouble.is_some()) && std::mem::take(&mut self.waiting);
        self.trouble = trouble;
        let page = self.settings.as_ref().map(|s| s.page);
        // Someone in the middle of the other guide stays there.
        let busy = self.step.is_some_and(Step::messages);
        if on && !busy {
            self.step = None;
        } else if let Some(step) = self.trouble.as_ref().and_then(Trouble::step).filter(|_| page == Some(Page::Talk) && !busy) {
            self.go(Some(step));
        }
        self.follow_link()?;
        if self.state.view() == View::Expanded(Kind::Menu) && self.views.menu.as_ref().is_some_and(|m| m.page == Page::Talk) {
            self.fill_menu(Page::Talk, None)?;
        }
        self.fill_settings(Some(Page::Talk), None)?;
        // Otherwise nobody would see why nothing happens.
        if asked && self.trouble.is_some() && page.is_none() && self.views.call.as_ref().is_some_and(Call::offers) {
            return self.alert(Kind::Call);
        }
        self.refresh()
    }

    /// Brings the call card up to date with how connecting is going.
    fn follow_link(&mut self) -> Result<()> {
        let stage = self.stage();
        if let Some(call) = &mut self.views.call {
            call.follow(&self.ui, stage)?;
            self.shown = None;
        }
        Ok(())
    }

    fn go(&mut self, step: Option<Step>) {
        if step != self.step {
            (self.step, self.gone) = (step, false);
        }
    }

    /// Uses a copied ID of the user's own app.
    fn adopt(&mut self, id: String) {
        // A sign-in belongs to the app that made it.
        if let Some(chat) = &self.chat {
            chat.unlink();
        }
        self.config.discord_app = id;
        self.trouble = None;
        self.go(Some(Step::Allow));
    }

    /// The user is back at the window, maybe from the website.
    pub(super) fn returned(&mut self) -> Result<()> {
        let at = self.settings.as_ref().and_then(Settings::step);
        if at == Some(Step::Make) && self.gone {
            self.go(Some(Step::Copy));
        }
        if at.is_none() || self.step != Some(Step::Copy) {
            return Ok(());
        }
        // Not the one that is in use, which may be here because it is wrong.
        let copied = window::clipboard(self.windows.input).and_then(|text| discord_id(&text));
        let before = self.config.clone();
        if let Some(id) = copied.filter(|id| *id != before.discord_app) {
            self.adopt(id);
            self.follow(&before)?;
            self.save_config();
            self.follow_link()?;
        }
        if self.step == at {
            return Ok(());
        }
        if let Some(settings) = &mut self.settings {
            settings.turning();
        }
        self.fill_settings(Some(Page::Talk), None)
    }

    /// Shows the apps that are installed, ready to search.
    fn open_launcher(&mut self) -> Result<()> {
        self.key(5)
    }

    pub(super) fn open_settings(&mut self, page: Page) -> Result<()> {
        match &self.settings {
            Some(s) => s.front(),
            None => self.settings = Some(Settings::open(&self.ui, os::settings_proc(), self.config.settings_black as f32 / 100.0)?),
        }
        self.state.close();
        self.state.peek(false);
        self.state.reveal();
        self.state.quiet = false;
        self.look()?;
        self.turn(page, None)?;
        self.watch_settings();
        self.trimming = true;
        self.start(Timer::Trim, Duration::from_secs(3));
        Ok(())
    }

    /// Looks behind the settings only while something of it can be seen.
    pub(super) fn watch_settings(&mut self) {
        let area = self.settings.as_ref().filter(|_| self.config.settings_black < 100 && !behind::hides()).and_then(|s| s.frame.area());
        if area.is_some() || self.behind_settings.is_some() {
            let behind = self.behind_settings.get_or_insert_with(|| behind::Behind::start(Pane::Settings));
            #[cfg(windows)]
            behind.watch(area, crate::settings::haze(self.ui.scale));
            #[cfg(not(windows))]
            behind.watch(area);
        }
    }

    /// Other windows may have come or gone behind the settings.
    #[cfg(not(target_os = "linux"))]
    pub(super) fn glance(&self) {
        #[cfg(windows)]
        if let Some(behind) = &self.behind_settings {
            behind.again();
        }
    }

    pub(super) fn close_settings(&mut self) -> Result<()> {
        if self.settings.as_ref().is_some_and(Settings::listens) {
            self.set_keys();
        }
        store::close();
        self.settings = None;
        self.watch_settings();
        self.studio_draft = None;
        self.custom_store.live = crate::custom::lent_image(&self.config.theme);
        self.custom_store.sweep();
        self.dress()?;
        self.state.quiet = self.config.hide_when_idle;
        self.start(Timer::Trim, Duration::from_secs(1));
        self.look()?;
        self.refresh()
    }

    /// Something in the settings was clicked, in the window or in the menu.
    pub(super) fn picked(&mut self, pick: Pick, window: bool) -> Result<()> {
        let page = if window { self.settings.as_ref().map(|s| s.page) } else { self.views.menu.as_ref().map(|m| m.page) };
        let mut page = page.unwrap_or_default();
        let mut trouble = None;
        let before = self.config.clone();
        let (was, step) = (page, self.step);
        self.custom_store.live = crate::custom::lent_image(&before.theme);
        // Saving or choosing a custom theme is not a change on top of it.
        let restores = matches!(pick, Pick::CustomTheme(_) | Pick::SaveCustom);
        // A slider says so often while it moves, and is saved once let go.
        let save = !matches!(pick, Pick::Slide(_, _, false) | Pick::CustomSlide(_, _));
        let let_go = page != Page::Editor && matches!(pick, Pick::Slide(_, _, true));
        let c = &mut self.config;
        match pick {
            Pick::Page(to) => page = to,
            Pick::Window => return self.open_settings(Page::Look),
            Pick::Launcher => return self.open_launcher(),
            Pick::PluginPage if self.state.has(Kind::Plugin) => return self.key(6),
            Pick::PluginPage => return self.open_settings(Page::Plugins),
            Pick::DialPhone => return self.dial_phone(),
            Pick::Close => return self.close_settings(),
            Pick::Chat => return self.open_settings(Page::Talk),
            Pick::Theme(i) => {
                c.active_custom = None;
                c.theme.apply(i);
                self.shades = c.theme.shades();
                if c.theme.back == Back::Picture && c.theme.art().is_none() {
                    picture::choose(c.theme.slot());
                }
            }
            Pick::CustomTheme(id) => {
                if let Some(ct) = self.custom_store.get(&id) {
                    c.active_custom = Some(ct.id.clone());
                    c.theme = ct.to_theme(&self.custom_store, &c.theme);
                    self.shades = c.theme.shades();
                    self.loaded = None;
                }
            }
            Pick::OpenStudio => {
                self.custom_trouble = self.custom_store.trouble.clone();
                if !window {
                    return self.open_settings(Page::Studio);
                }
                page = Page::Studio;
            }
            Pick::NewCustom => {
                let id = self.custom_store.next_id();
                let name = self.custom_store.free_name();
                let draft = CustomTheme::from_theme(id, name, &c.theme, &self.custom_store);
                self.studio_shades = draft.to_theme(&self.custom_store, &c.theme).shades();
                self.studio_base = Some(draft.clone());
                self.studio_draft = Some(draft);
                self.custom_trouble = None;
                if let Some(s) = &mut self.settings {
                    s.rename_edit = None;
                }
                page = Page::Editor;
            }
            Pick::EditCustom(id) => {
                if let Some(ct) = self.custom_store.get(&id).cloned() {
                    self.studio_shades = ct.to_theme(&self.custom_store, &c.theme).shades();
                    self.studio_base = Some(ct.clone());
                    self.studio_draft = Some(ct);
                    self.custom_trouble = None;
                    if let Some(s) = &mut self.settings {
                        s.rename_edit = None;
                    }
                    page = Page::Editor;
                }
            }
            Pick::RenameCustom(id) => {
                if let Some(name) = self.custom_store.get(&id).map(|ct| ct.name.clone()) {
                    if let Some(s) = &mut self.settings {
                        s.start_rename(&self.ui, Named::Theme(id), name)?;
                    }
                }
            }
            Pick::RenameDraft => {
                if let Some(name) = self.studio_draft.as_ref().map(|d| d.name.clone()) {
                    if let Some(s) = &mut self.settings {
                        s.start_rename(&self.ui, Named::Draft, name)?;
                    }
                }
            }
            Pick::NamePet(pet) => {
                let name = c.nickname(pet).unwrap_or_default().to_owned();
                if let Some(s) = &mut self.settings {
                    s.start_rename(&self.ui, Named::Pet(pet), name)?;
                }
            }
            Pick::SetName(target, name) => match target {
                Named::Pet(pet) => c.name_pet(pet, &name),
                // Clicking into a secret and out again does not remove it.
                Named::Plugin(id, field) => {
                    let text = name.trim();
                    trouble = set_plugin(&id, |f| f.id == field, |f| (!text.is_empty() || f.kind != Knob::Secret).then(|| text.into()), true);
                }
                Named::Theme(id) => match self.custom_store.rename(&id, &name) {
                    Ok(()) => self.custom_trouble = None,
                    Err(e) => {
                        self.custom_trouble = Some(e);
                        if let Some(s) = &mut self.settings {
                            s.rename_edit = Some((Named::Theme(id), name));
                            s.rename_all_selected = true;
                        }
                    }
                },
                Named::Draft => {
                    let ignore = self.studio_draft.as_ref().map(|d| d.id.as_str());
                    match self.custom_store.validate_name(&name, ignore) {
                        Ok(clean) => {
                            if let Some(draft) = &mut self.studio_draft {
                                draft.name = clean;
                            }
                            self.custom_trouble = None;
                        }
                        Err(e) => {
                            self.custom_trouble = Some(e);
                            if let Some(s) = &mut self.settings {
                                s.rename_edit = Some((Named::Draft, name));
                                s.rename_all_selected = true;
                            }
                        }
                    }
                }
            },
            Pick::ResetCustom => {
                if let Some(base) = self.studio_base.clone() {
                    self.studio_shades = base.to_theme(&self.custom_store, &c.theme).shades();
                    self.studio_draft = Some(base);
                    self.custom_trouble = None;
                }
            }
            Pick::ExportCustom => {
                if let Some(draft) = &self.studio_draft {
                    self.custom_trouble = Some(match self.custom_store.export(draft, &crate::custom::downloads()) {
                        Ok(path) => fill(tr("Saved to {path}"), &[("path", &path.display())]),
                        Err(e) => e,
                    });
                }
            }
            Pick::ImportCustom => {
                picture::choose_custom_theme(self.custom_store.dir.clone());
                return Ok(());
            }
            Pick::PasteName => {
                if let Some(text) = window::clipboard(self.windows.input) {
                    if let Some(s) = &mut self.settings {
                        s.insert(&text);
                        page = s.sought().map_or_else(|before| before, |_| Page::Search);
                    }
                }
            }
            Pick::DuplicateCustom(id) => match self.custom_store.duplicate(&id) {
                Ok(_) => self.custom_trouble = None,
                Err(e) => self.custom_trouble = Some(e),
            },
            Pick::AskDeleteCustom(id, name) => {
                if let Some(s) = &mut self.settings {
                    s.open_delete_modal(&self.ui, id, name)?;
                    return Ok(());
                }
            }
            Pick::CancelDeleteCustom => {
                if let Some(s) = &mut self.settings {
                    s.delete_modal = None;
                }
                return Ok(());
            }
            Pick::ConfirmDeleteCustom(id) => {
                if let Some(s) = &mut self.settings {
                    s.delete_modal = None;
                }
                match self.custom_store.delete(&id) {
                    Ok(_) => {
                        self.custom_trouble = None;
                        if c.active_custom.as_deref() == Some(id.as_str()) {
                            c.active_custom = None;
                            self.loaded = None;
                            c.theme.apply(0);
                            self.shades = c.theme.shades();
                        }
                        if self.studio_draft.as_ref().is_some_and(|d| d.id == id) {
                            self.studio_draft = None;
                            if page == Page::Editor {
                                page = Page::Studio;
                            }
                        }
                    }
                    Err(e) => self.custom_trouble = Some(e),
                }
            }
            Pick::SaveCustom => {
                let pending_rename = self
                    .settings
                    .as_mut()
                    .and_then(|s| {
                        s.rename_all_selected = false;
                        s.rename_edit.take()
                    });
                let mut valid = true;
                if let Some((Named::Draft, pending_name)) = pending_rename {
                    let ignore = self.studio_draft.as_ref().map(|d| d.id.as_str());
                    match self.custom_store.validate_name(&pending_name, ignore) {
                        Ok(clean) => {
                            if let Some(draft) = &mut self.studio_draft {
                                draft.name = clean;
                            }
                        }
                        Err(e) => {
                            self.custom_trouble = Some(e);
                            if let Some(s) = &mut self.settings {
                                s.rename_edit = Some((Named::Draft, pending_name));
                                s.rename_all_selected = true;
                            }
                            valid = false;
                        }
                    }
                }
                if valid {
                    if let Some(draft) = self.studio_draft.clone() {
                        match self.custom_store.validate_name(&draft.name, Some(&draft.id)) {
                            Err(e) => self.custom_trouble = Some(e),
                            Ok(clean) => {
                                let mut to_save = draft;
                                to_save.name = clean;
                                match self.custom_store.upsert(to_save) {
                                    Ok(saved_id) => {
                                        self.custom_trouble = None;
                                        if let Some(ct) = self.custom_store.get(&saved_id) {
                                            let old_art = c.theme.art();
                                            c.active_custom = Some(saved_id);
                                            c.theme = ct.to_theme(&self.custom_store, &c.theme);
                                            if c.theme.art() != old_art {
                                                self.loaded = None;
                                            }
                                            self.shades = c.theme.shades();
                                        }
                                        self.studio_draft = None;
                                        page = Page::Studio;
                                    }
                                    Err(e) => self.custom_trouble = Some(e),
                                }
                            }
                        }
                    }
                }
            }
            Pick::ChooseCustomImage => {
                picture::choose_custom_image(self.custom_store.dir.clone());
                return Ok(());
            }
            Pick::RemoveCustomImage => {
                if let Some(draft) = &mut self.studio_draft {
                    draft.image = None;
                    if draft.back == Back::Picture {
                        draft.back = Back::Solid;
                    }
                }
            }
            Pick::CustomBack(back) => {
                if let Some(draft) = &mut self.studio_draft {
                    draft.back = back;
                }
            }
            Pick::CustomCorner(corner) => {
                if let Some(draft) = &mut self.studio_draft {
                    draft.corner = corner;
                }
            }
            Pick::CustomToggle(flag) => {
                if let Some(draft) = &mut self.studio_draft {
                    match flag {
                        CustomFlag::Snow => draft.snow ^= true,
                        CustomFlag::Tree => draft.tree ^= true,
                        CustomFlag::Ribbon => draft.ribbon ^= true,
                        CustomFlag::Angel => draft.angel ^= true,
                    }
                }
            }
            Pick::CustomSlide(what, to) => {
                if let Some(draft) = &mut self.studio_draft {
                    apply_custom_slide(draft, &mut self.studio_shades, what, to);
                }
            }
            Pick::Slide(what, to, _) if page == Page::Editor => {
                if let Some(draft) = &mut self.studio_draft {
                    apply_custom_slide(draft, &mut self.studio_shades, what, to);
                }
            }
            Pick::Slide(Slide::Plugin(n), to, done) => {
                if let Some(id) = &self.plugin_page {
                    trouble = set_plugin(id, |f| mark(&f.id) == n, |_| Some(to.into()), done);
                }
            }
            Pick::Slide(what, to, _) => {
                let part = to as f32 / 100.0;
                let slot = c.theme.slot();
                match what {
                    Slide::Cover => c.theme.cover = to,
                    Slide::CoverTintStrength => c.cover_tint_strength = to.min(100),
                    Slide::Blur => c.theme.blur = to,
                    Slide::Vivid => c.theme.vivid = to,
                    Slide::Edge => c.theme.edge = to,
                    Slide::Shine => c.theme.shine = to,
                    Slide::Round => c.theme.round = to,
                    Slide::Pen => c.theme.pen = to,
                    Slide::Zoom => c.theme.spots[slot].zoom = to,
                    Slide::Across => c.theme.spots[slot].across = to,
                    Slide::Down => c.theme.spots[slot].down = to,
                    Slide::Low => c.low = to,
                    Slide::Visits => c.visit_minutes = to,
                    Slide::Work => c.focus = to,
                    Slide::Rest => c.rest = to,
                    Slide::Plugin(_) => {}
                    Slide::Black => {
                        c.settings_black = to;
                        if let Some(s) = &mut self.settings {
                            s.set_black(&self.ui, part)?;
                        }
                        self.watch_settings();
                    }
                    Slide::Hue | Slide::Rich | Slide::Light => {
                        let shade = &mut self.shades[0];
                        *shade = recolour(*shade, what, if what == Slide::Hue { to as f32 / 360.0 } else { part });
                        c.theme.tint = from_hsv(shade.0, shade.1, shade.2);
                    }
                    Slide::LineHue | Slide::LineRich => {
                        let shade = &mut self.shades[1];
                        *shade = match what {
                            // White has no hue to show, so it gets some richness first.
                            Slide::LineHue => ((to as f32 / 360.0).min(0.999), if shade.1 < 0.08 { 0.9 } else { shade.1 }, 1.0),
                            _ => (shade.0, part, 1.0),
                        };
                        c.theme.line = from_hsv(shade.0, shade.1, shade.2);
                    }
                }
            }
            Pick::Choose(Which::Style, i) => c.notch = i == 1,
            Pick::Choose(Which::Corner, i) => c.theme.corner = CORNERS[i],
            Pick::Choose(Which::NotchLayout, i) => c.notch_split = i == 1,
            Pick::Choose(Which::SplitLength, i) => c.split_long = i == 1,
            Pick::Choose(Which::Animations, i) => c.motion = MOTIONS[i],
            Pick::Choose(Which::Swipe, i) => c.single = i == 0,
            Pick::Choose(Which::Cards, i) => c.todo_beside = i == 0,
            Pick::Choose(Which::Hide, i) => c.hide = HIDING[i],
            Pick::Choose(Which::Shape(n), i) => {
                if let Some(d) = bluetooth::worn().get(n as usize) {
                    let look = (Thing::Buds(BUDS[i]), c.look_of(d).1);
                    c.looks.retain(|l| l.0 != d.name);
                    c.looks.push((d.name.clone(), look));
                }
            }
            Pick::Choose(Which::Tone(n), i) => {
                if let Some(d) = bluetooth::worn().get(n as usize) {
                    let look = (c.look_of(d).0, Tone::ALL[i]);
                    c.looks.retain(|l| l.0 != d.name);
                    c.looks.push((d.name.clone(), look));
                }
            }
            Pick::Choose(Which::Plugin(n), i) => {
                if let Some(id) = &self.plugin_page {
                    let chosen = |f: &Field| if let Knob::Choice(all) = &f.kind { Some(all.get(i)?.0.clone().into()) } else { None };
                    trouble = set_plugin(id, |f| mark(&f.id) == n, chosen, true);
                }
            }
            Pick::Choose(Which::Memory, i) => c.memory = MEMORY[i],
            Pick::Choose(Which::Font, i) => c.font = FONTS[i].1.map(Into::into),
            Pick::Choose(Which::Language, i) => if let Some(lang) = Lang::all().get(i).copied() { c.lang = lang },
            Pick::Picture => picture::choose(c.theme.slot()),
            Pick::NoPicture => {
                let slot = c.theme.slot();
                if let Some(path) = c.theme.pictures[slot].take() {
                    picture::forget(&path, slot);
                }
                c.theme.centre(slot);
                if c.theme.back == Back::Picture && c.theme.art().is_none() {
                    c.active_custom = None;
                    self.loaded = None;
                    c.theme.apply(0);
                    self.shades = c.theme.shades();
                }
            }
            Pick::Key(which, keys) => {
                c.keys[which] = keys;
                self.set_keys();
            }
            // Shortcuts would act instead of being recorded.
            Pick::Listen => keys::clear(self.windows.input, c.keys.len()),
            Pick::Quiet => self.set_keys(),
            Pick::Fullscreen => c.fullscreen ^= true,
            Pick::Edge => c.edge ^= true,
            Pick::Alerts => c.alerts ^= true,
            Pick::Stretchy => c.stretchy ^= true,
            Pick::CoverColours => c.cover_colours ^= true,
            Pick::CoverTint => c.cover_tint ^= true,
            Pick::Pet(pet) => c.pet = pet,
            Pick::Visits => c.visits ^= true,
            Pick::VisitDone => c.visit_done ^= true,
            Pick::VisitNotice => c.visit_notice ^= true,
            Pick::Power => c.power ^= true,
            Pick::Devices => c.devices ^= true,
            Pick::Locks => c.locks ^= true,
            Pick::Mics => c.mics ^= true,
            Pick::Layouts => c.layouts ^= true,
            Pick::Levels => c.levels ^= true,
            Pick::GitHub => c.github ^= true,
            Pick::GitHubChecks => c.github_checks ^= true,
            Pick::GitHubReviewRequests => c.github_review_requests ^= true,
            Pick::GitHubReviews => c.github_reviews ^= true,
            Pick::GitHubMerges => c.github_merges ^= true,
            Pick::GitHubCheck => {
                if !matches!(self.github_status, github::GhStatus::Checking) {
                    if let Some(worker) = &self.github {
                        self.github_status = github::GhStatus::Checking;
                        worker.check_now();
                    }
                }
            }
            Pick::Focus => c.focus_card ^= true,
            Pick::Todo => c.todo_card ^= true,
            Pick::Calendar => c.calendar_card ^= true,
            Pick::Clips => c.clip_card ^= true,
            Pick::ClipSave => c.clip_save ^= true,
            Pick::ClipClear => self.clear_clips()?,
            Pick::Shelf => c.shelf ^= true,
            Pick::ShelfCopies => c.shelf_copies ^= true,
            Pick::ShelfIcons => c.shelf_icons ^= true,
            Pick::ShelfPhone => c.shelf_phone ^= true,
            Pick::PhoneFolder => picture::choose_folder(),
            Pick::PhoneHome => c.phone_folder.clear(),
            Pick::LauncherCard => c.launcher_card ^= true,
            Pick::BarClock => c.bar_clock ^= true,
            Pick::BarDate => c.bar_date ^= true,
            Pick::BarAi => {
                c.bar_ai ^= true;
                self.state.ai_off_bar = !c.bar_ai;
            }
            Pick::BarBattery => c.bar_battery ^= true,
            Pick::BarTasks => c.bar_tasks ^= true,
            Pick::Choose(Which::BarIcon, i) => c.bar_icon = EMOJI.get(i).copied().unwrap_or_default().into(),
            Pick::PasteIcon => match window::clipboard(self.windows.input).as_deref().and_then(short) {
                Some(text) => c.bar_icon = text,
                None => trouble = Some(tr("Copy one first: up to 16 characters, no spaces").into()),
            },
            Pick::IconPicture => picture::choose_icon(),
            Pick::NoIcon => c.bar_icon.clear(),
            Pick::Hush => c.quiet_break ^= true,
            Pick::Lyrics => c.lyrics ^= true,
            Pick::LyricsBeside => c.lyrics_beside ^= true,
            Pick::Snow => c.theme.snow ^= true,
            Pick::Tree => c.theme.tree ^= true,
            Pick::Ribbon => c.theme.ribbon ^= true,
            Pick::Angel => c.theme.angel ^= true,
            Pick::Wide => {
                c.wide ^= true;
                self.state.wide = c.wide;
            }
            Pick::Idle => {
                c.hide_when_idle ^= true;
                self.state.quiet = c.hide_when_idle && self.settings.is_none();
            }
            Pick::Private => c.private ^= true,
            Pick::Replies => {
                c.replies ^= true;
                if let Some(view) = self.views.ai.as_mut().filter(|_| !c.replies) {
                    view.forget_replies();
                }
            }
            Pick::Steps => {
                c.steps ^= true;
                trouble = self.set_steps();
            }
            Pick::StepFiles => {
                c.step_files ^= true;
                // One with its file may be on the bar now.
                if let Some(view) = &mut self.views.ai {
                    view.hush();
                }
            }
            Pick::Usage => {
                c.usage ^= true;
                self.state.no_ai = !c.usage;
            }
            Pick::Numbers => {
                c.numbers ^= true;
                if let Some(view) = &mut self.views.ai {
                    view.numbers = c.numbers;
                }
            }
            Pick::Keys => {
                c.shortcuts ^= true;
                self.set_keys();
            }
            Pick::App(app) => {
                if c.notify.contains(&app) { c.notify.retain(|n| *n != app) } else { c.notify.push(app) }
                self.notices.allow(c.notify.clone());
            }
            Pick::Plugin(id, command) => {
                self.awaited = (!plugins::runs(&id)).then(|| id.clone());
                trouble = plugins::switch(&id, command).err().map(|e| e.to_string());
                self.sync_plugins()?;
            }
            Pick::PluginSettings(id) => {
                self.plugin_page = Some(id);
                page = Page::Plugin;
            }
            Pick::PluginSet(id, field, value) => trouble = set_plugin(&id, |f| f.id == field, |_| Some(value), true),
            Pick::PluginType(id, field) => {
                // What is secret is not shown again, so that starts anew.
                let now = plugins::list().into_iter().find(|p| p.id == id).and_then(|p| {
                    let f = p.settings.iter().find(|f| f.id == field && f.kind != Knob::Secret)?;
                    Some(plugins::knobs::values(&id, std::slice::from_ref(f)).get(&field)?.as_str()?.to_owned())
                });
                if let Some(s) = &mut self.settings {
                    s.start_rename(&self.ui, Named::Plugin(id, field), now.unwrap_or_default())?;
                }
            }
            Pick::PluginDo(id, action) => plugins::click(&id, &action, None),
            Pick::PluginPin(id) => {
                let on = plugins::on();
                c.plugin_pins = plugin::pinned(&c.plugin_pins, &id, |id| on.iter().any(|o| o.id == id));
                self.pins_changed()?;
            }
            Pick::PluginSite(address) => launch::web(&address),
            Pick::StoreAgain => store::read(false, true),
            Pick::Install(id, command) => {
                // Not for a new version of one that is on.
                self.awaited = (!plugins::runs(&id)).then(|| id.clone());
                store::install(&id, &command);
            }
            Pick::Uninstall(id) => {
                trouble = store::remove(&id).err().map(|e| e.to_string());
                self.sync_plugins()?;
            }
            Pick::PluginNews => c.plugin_news ^= true,
            Pick::PluginAuto => c.plugin_auto ^= true,
            Pick::PluginFolder => {
                let folder = plugins::folder();
                let _ = std::fs::create_dir_all(&folder);
                // The system opens a folder as it does an address.
                launch::web(&folder.to_string_lossy());
            }
            Pick::Commands => {
                let extra = connect::Extra { commands: !c.commands, cursor_commands: c.cursor_commands, grok_commands: c.grok_commands, steps: c.steps };
                let failed = connect::set(2, true, extra).err();
                trouble = failed.map(|e| fill(tr("{} was not changed: {e}"), &[("", &ai::name(ai::AGENT)), ("e", &e)]));
                if trouble.is_none() {
                    c.commands ^= true;
                }
            }
            Pick::CursorCommands => {
                let extra = connect::Extra { commands: c.commands, cursor_commands: !c.cursor_commands, grok_commands: c.grok_commands, steps: c.steps };
                let failed = connect::set(4, true, extra).err();
                trouble = failed.map(|e| fill(tr("{} was not changed: {e}"), &[("", &ai::name(ai::CURSOR)), ("e", &e)]));
                if trouble.is_none() {
                    c.cursor_commands ^= true;
                }
            }
            Pick::GrokCommands => {
                let extra = connect::Extra { commands: c.commands, cursor_commands: c.cursor_commands, grok_commands: !c.grok_commands, steps: c.steps };
                let failed = connect::set(5, true, extra).err();
                trouble = failed.map(|e| fill(tr("{} was not changed: {e}"), &[("", &ai::name(ai::GROK)), ("e", &e)]));
                if trouble.is_none() {
                    c.grok_commands ^= true;
                }
            }
            Pick::Tool(i) => {
                trouble = self.set_tool(i, !self.tool_on(i))?;
                self.sync_connect()?;
                if window && self.views.menu.as_ref().is_some_and(|m| m.page == Page::Ai) {
                    self.fill_menu(Page::Ai, None)?;
                }
            }
            Pick::Calls => {
                c.calls ^= true;
                if !c.calls {
                    self.voice(None)?;
                    self.call(None)?;
                }
            }
            Pick::Voice => {
                if let Some(chat) = &self.chat {
                    self.trouble = guide::pretended();
                    if sources::voice::linked() && self.trouble.is_none() {
                        chat.unlink();
                    } else if self.trouble.is_none() {
                        chat.link();
                        self.waiting = true;
                        show_chat();
                    }
                }
            }
            Pick::ShowChat => show_chat(),
            Pick::Guide(step) => {
                self.go(Some(step));
                // What went wrong was with a step that is behind now.
                if window && !step.messages() && self.trouble.as_ref().and_then(Trouble::step).is_some_and(|s| s != step) {
                    self.trouble = None;
                }
                if !window {
                    return self.open_settings(Page::Talk);
                }
            }
            Pick::Unguide => self.go(None),
            Pick::Messages => {
                if !c.notify.iter().any(|a| notices::chat(a)) {
                    c.notify.push(notices::CHAT.into());
                }
                self.notices.allow(c.notify.clone());
                if self.step == Some(Step::Turn) {
                    self.go(Some(Step::Popup));
                }
            }
            Pick::ChatSettings => {
                self.gone = true;
                launch::web("tg://settings/notifications");
            }
            Pick::PasteApp => {
                let copied = window::clipboard(self.windows.input);
                match copied.and_then(|text| discord_id(&text)) {
                    Some(id) => self.adopt(id),
                    None => trouble = Some(tr("No ID copied yet. Click Copy under Application ID first").into()),
                }
            }
            Pick::RemoveApp => {
                if let Some(chat) = &self.chat {
                    chat.unlink();
                }
                c.discord_app.clear();
                (self.waiting, self.trouble) = (false, None);
            }
            Pick::CreateApp => {
                self.gone = true;
                launch::web(&format!("{}?new_application=true", sources::voice::DEVELOPERS));
            }
            Pick::Site => launch::web(sources::voice::DEVELOPERS),
            Pick::AppPage => {
                self.gone = true;
                window::copy(self.windows.input, BACK);
                launch::web(&app_page(&c.discord_app));
            }
            Pick::Popups => {
                #[cfg(windows)]
                launch::settings(launch::Place::Notifications);
                if self.step == Some(Step::Popup) {
                    self.go(Some(Step::Banner));
                }
            }
            Pick::Start => {
                c.startup = !autostart::enabled();
                autostart::set(c.startup);
            }
            Pick::Update => self.update_now()?,
            Pick::Example(thing) => self.status(Status::Example(bluetooth::Device::example(thing)))?,
            Pick::Search => page = self.settings.as_ref().map_or(page, |s| s.sought().map_or_else(|before| before, |_| Page::Search)),
            Pick::Later => self.leave_update()?,
            Pick::Updates => c.updates ^= true,
            Pick::Sponsor => launch::web(SPONSOR),
            Pick::Quit => os::quit(),
        }
        // A change on top of a custom theme makes it no longer that theme.
        if !restores && self.config.active_custom == before.active_custom && self.config.theme != before.theme {
            self.config.active_custom = None;
        }
        if window && was == Page::Editor && page != Page::Editor {
            self.studio_draft = None;
            self.custom_store.live = crate::custom::lent_image(&self.config.theme);
            self.custom_store.sweep();
        }
        self.follow(&before)?;
        // Shows the draft as it changes, and the saved look again after it.
        if window && (page == Page::Editor || (was == Page::Editor && self.config.theme == before.theme)) {
            self.dress()?;
            self.refresh()?;
        }
        // Leaves edits made in the file alone unless something changed here.
        if let_go || (save && (self.config != before || self.save_trouble.is_some())) {
            self.save_config();
        }
        self.follow_link()?;
        if window {
            // The steps have a page of their own.
            let page = if page == Page::Search && self.step.is_some() && self.step != step { Page::Talk } else { page };
            self.turn(page, trouble)?;
        } else {
            self.fill_menu(page, trouble)?;
            self.fill_settings(None, None)?;
        }
        self.refresh()
    }

    /// Applies what is different from `before`.
    pub(super) fn follow(&mut self, before: &Config) -> Result<()> {
        let now = self.config.clone();
        if let Some(chat) = self.chat.as_ref().filter(|_| now.discord_app != before.discord_app) {
            chat.use_app(&now.discord_app);
        }
        if now.motion != before.motion {
            self.ui.motion = moves(&now);
            self.watch();
        }
        if now.notch != before.notch {
            self.windows.hang(now.notch)?;
        }
        let words = now.lang != before.lang;
        if words {
            crate::i18n::set(now.lang);
            self.clock();
            // The menu's rows were written in the other language.
            let menu_page = self.views.menu.as_ref().map_or(Page::Main, |m| m.page);
            self.fill_menu(menu_page, None)?;
            if let Some(settings) = &self.settings {
                settings.frame.set_title(tr("Skylight settings"));
            }
        }
        if words || now.font != before.font {
            self.set_font()?;
            self.repaint()?;
        }
        if now.split_long != before.split_long {
            self.shown = None;
        }
        if now.theme != before.theme || now.notch != before.notch || now.private != before.private {
            self.dress()?;
        } else if now.cover_colours != before.cover_colours || now.cover_tint != before.cover_tint {
            self.apply_line(true)?;
        } else if now.cover_tint_strength != before.cover_tint_strength {
            self.apply_line(false)?;
        }
        if now.fullscreen != before.fullscreen {
            self.windows.show(!self.unseen());
        }
        if now.hide != before.hide {
            self.look()?;
        }
        if now.pet != before.pet {
            self.keep_pet()?;
        }
        if (now.pet, now.visits) != (before.pet, before.visits) {
            self.plan_visit();
            // It comes at once, so that one sees what was chosen.
            if now.pet.is_some() && now.visits {
                self.visit(Why::New)?;
            }
        } else if let (Some(pet), true) = (now.pet, now.pet_names != before.pet_names) {
            // It says how it likes the name.
            if now.visits && now.nickname(pet).is_some() && now.nickname(pet) != before.nickname(pet) {
                self.visit(Why::Named)?;
            }
        } else if now.visit_minutes != before.visit_minutes {
            self.plan_visit();
        }
        if now.memory != before.memory {
            self.measure()?;
        }
        if now.focus_card != before.focus_card {
            // A timer is not left running where it cannot be seen.
            if let Some(view) = self.views.focus.as_mut().filter(|_| !now.focus_card) {
                view.stop(&self.ui)?;
            }
            self.state.set_ready(Kind::Focus, now.focus_card);
            self.focus_changed();
        }
        if (now.todo_card, now.calendar_card, now.todo_beside) != (before.todo_card, before.calendar_card, before.todo_beside) {
            self.sort_cards()?;
            // Closes one that is open and no longer there.
            self.state.set_live(Kind::Todo, false);
            self.state.set_live(Kind::Calendar, false);
            if let Some(view) = self.views.reminder.as_mut().filter(|_| !now.todo_card) {
                view.clear();
                self.state.set_live(Kind::Reminder, false);
            }
            self.plan()?;
        }
        if now.launcher_card != before.launcher_card {
            self.state.set_ready(Kind::Launcher, now.launcher_card);
        }
        if now.launcher_pins != before.launcher_pins {
            if let Some(view) = &mut self.views.launcher {
                view.set_pins(&self.ui, &now.launcher_pins)?;
            }
        }
        if (now.shelf, now.shelf_copies, now.shelf_icons, now.shelf_phone) != (before.shelf, before.shelf_copies, before.shelf_icons, before.shelf_phone) {
            self.keep_shelf()?;
        }
        if now.phone_folder != before.phone_folder {
            crate::sources::phone::set_folder(crate::sources::phone::folder(&now.phone_folder));
        }
        if !now.clip_save && before.clip_save {
            self.save_clips(false);
        }
        if now.clip_card != before.clip_card {
            if now.clip_card { self.watch_clips()? } else { self.unwatch_clips()? }
        } else if now.clip_card && now.clip_save && !before.clip_save {
            self.save_clips(true);
        }
        if now.bar_icon != before.bar_icon {
            picture::forget_icon(&before.bar_icon);
            self.load_icon();
        }
        if (now.bar_clock, now.bar_date) != (before.bar_clock, before.bar_date) {
            self.clock();
        }
        if (now.focus, now.rest) != (before.focus, before.rest) {
            if let Some(view) = &mut self.views.focus {
                view.lengths(&self.ui, now.focus, now.rest)?;
            }
        }
        if (now.github, now.github_checks, now.github_review_requests, now.github_reviews, now.github_merges)
            != (before.github, before.github_checks, before.github_review_requests, before.github_reviews, before.github_merges)
        {
            self.sync_github();
        }
        Ok(())
    }

    /// Starts, updates, or stops the GitHub polling worker to match `self.config`.
    pub(super) fn sync_github(&mut self) {
        if !self.config.github {
            if self.github.take().is_some() || !self.github_queue.is_empty() || self.github_status != github::GhStatus::Idle {
                self.github_gen = self.github_gen.wrapping_add(1);
                self.github_queue.clear();
                self.github_status = github::GhStatus::Idle;
            }
            return;
        }
        let cats = self.config.github_categories();
        prune_github_queue(&mut self.github_queue, cats);
        if let Some(worker) = &self.github {
            worker.set_categories(cats);
        } else {
            self.github_gen = self.github_gen.wrapping_add(1);
            self.github_status = github::GhStatus::Checking;
            self.github = Some(github::Worker::start(
                cats,
                self.github_gen,
                Arc::clone(&self.github_gate),
            ));
        }
    }

    /// Applies `config` if it differs from the current one, returning whether
    /// anything changed.
    pub(super) fn sync_config(&mut self, mut config: Config) -> Result<bool> {
        let before = self.config.clone();
        // Never allow an external settings edit to enable AI-tool hooks or
        // silently alter command approval prompts.
        apply_external_ai_consent(&before, &mut config);
        if config == before {
            return Ok(false);
        }
        self.config = config;
        // First, and whatever becomes of the rest: a tool that was switched off
        // must not keep our hook because something could not be drawn.
        let disconnects = external_ai_disconnects(&before, &self.config);
        for tool in (0..disconnects.len()).filter(|t| disconnects[*t]) {
            // Nothing of ours is in a tool that still waits for an answer.
            if self.pending.iter().any(|p| p.tool == tool) {
                self.pending.retain(|p| p.tool != tool);
            } else {
                self.let_go(tool);
            }
        }
        if self.config.discord_app != before.discord_app {
            // A sign-in belongs to the app that made it.
            if let Some(chat) = &self.chat {
                chat.unlink();
            }
            (self.waiting, self.trouble) = (false, None);
        }
        if self.config.theme.back == Back::Picture && self.config.theme.art().is_none() {
            self.loaded = None;
        }
        // This edit is not seen again, so a step that fails does not stop the others.
        let mut done = self.follow(&before);
        self.shades = self.config.theme.shades();
        self.state.wide = self.config.wide;
        self.state.quiet = self.config.hide_when_idle && self.settings.is_none();
        self.state.no_ai = !self.config.usage;
        self.state.ai_off_bar = !self.config.bar_ai;
        if self.config.numbers != before.numbers {
            if let Some(view) = &mut self.views.ai {
                view.numbers = self.config.numbers;
            }
        }
        if !self.config.replies && before.replies {
            if let Some(view) = &mut self.views.ai {
                view.forget_replies();
            }
        }
        if self.config.steps != before.steps {
            if let Some(trouble) = self.set_steps() {
                eprintln!("skylight: {trouble}");
            }
        }
        if !self.config.step_files && before.step_files {
            if let Some(view) = &mut self.views.ai {
                view.hush();
            }
        }
        if !self.config.calls && before.calls {
            done = done.and(self.voice(None));
            done = done.and(self.call(None));
        }
        if self.config.notify != before.notify {
            self.notices.allow(self.config.notify.clone());
        }
        if self.config.plugin_pins != before.plugin_pins {
            self.pins_changed()?;
        }
        if self.config.shortcuts != before.shortcuts || self.config.keys != before.keys || self.config.clip_card != before.clip_card {
            self.set_keys();
        }
        if self.config.logged != before.logged {
            ai::follow(self.config.logged);
        }
        if let Some(view) = self.views.ai.as_mut().filter(|_| disconnects.contains(&true)) {
            for tool in (0..disconnects.len()).filter(|t| disconnects[*t]) {
                done = done.and(view.disconnect(&self.ui, tool));
            }
            self.sync_ai();
        }
        if disconnects.contains(&true) {
            done = done.and(self.sync_connect());
        }
        if self.config.startup != before.startup {
            autostart::set(self.config.startup);
        }
        if self.config.favourite != before.favourite {
            let seq = self.fav_sync.begin_external();
            let _ = self.player.send(media::Command::SetFavourite(self.config.favourite.clone(), seq));
        }
        done.map(|()| true)
    }

    /// Takes our hook out of a tool that was switched off in the file. An edit
    /// there may do that, but never add one. What went wrong stays on the
    /// tool's row until it is solved.
    pub(super) fn let_go(&mut self, tool: usize) {
        self.disconnect_trouble[tool] = connect::set(tool, false, connect::Extra::default()).err().map(|err| {
            let message = disconnect_error_message(tool, &err);
            eprintln!("skylight: {message}");
            message
        });
    }

    pub(super) fn save_config(&mut self) {
        match self.config.save_pending(&mut self.saved_config) {
            Ok(Some(merged)) => {
                self.save_trouble = None;
                let _ = self.sync_config(merged);
                self.saved_config = self.config.clone();
            }
            Ok(None) => {
                self.save_trouble = None;
            }
            Err(error) => {
                let message = save_error_message(&error);
                eprintln!("skylight: {message}");
                self.save_trouble = Some(message);
                let _ = self.fill_settings(None, None);
            }
        }
    }

    /// The look on the island: the draft in the theme editor, or else the saved one.
    pub(super) fn shown_theme(&self) -> Theme {
        let saved = &self.config.theme;
        self.studio_draft.as_ref().map_or_else(|| saved.clone(), |d| d.to_theme(&self.custom_store, saved))
    }

    /// Gives the island the look from the settings, or that of a draft.
    pub(super) fn dress(&mut self) -> Result<()> {
        let mut theme = self.shown_theme();
        // Text and icons stay as the saved look has them, not a draft.
        let saved = self.config.theme.clone();
        // A camera is black, so a white island cannot join it.
        if theme.paper() && self.windows.camera().is_some() {
            theme.tint = if theme.angel { [10, 18, 48] } else { [98, 10, 22] };
        }
        // Much is drawn only once, so a change of ink or icons paints it again.
        // As above, with no white island under a camera.
        let paper = saved.paper() && self.windows.camera().is_none();
        let inked = self.dressed && (paper, saved.ribbon, saved.angel) != (on_paper(), cute(), angel());
        set_paper(paper);
        set_cute(saved.ribbon);
        set_angel(saved.angel);
        set_accent(saved.line);
        // This one is only read when something is drawn.
        set_busy(theme.tree || theme.back == Back::Picture);
        let glass = theme.back == Back::Glass;
        // Glass must not see itself where it looks at the whole screen.
        self.windows.private(self.config.private || (glass && behind::hides()));
        if glass && self.behind.is_none() {
            self.behind = Some(behind::Behind::start(Pane::Island));
        }
        if self.loaded.is_none() {
            self.reel = None;
        }
        let loaded = self.loaded.as_ref().map(|l| l.0.clone());
        if let Some(art) = theme.art().filter(|art| loaded.as_ref() != Some(art)) {
            picture::open(art);
        }
        let under = match (theme.back, &self.loaded) {
            (Back::Glass, _) => Under::Screen(&self.screen),
            (Back::Picture, Some((_, aspect))) => Under::Picture(&self.picture, *aspect),
            _ => Under::Nothing,
        };
        let (main_theme, fill) = self.island_colours(theme);
        self.main.dress(&self.ui, &main_theme, fill, self.config.notch, under)?;
        // Too small for decorations.
        self.bubble.dress(&self.ui, &Theme { snow: false, tree: false, ribbon: false, angel: false, ..main_theme }, fill, false, under)?;
        if let Some(size) = self.seen.as_ref().map(|s| s.real) {
            self.main.seen(size)?;
            self.bubble.seen(size)?;
        }
        self.glaze()?;
        if inked {
            // The Ribbon theme has a font of its own.
            self.set_font()?;
            self.repaint()?;
        }
        self.tell_theme();
        self.watch();
        Ok(())
    }

    /// Returns `theme` with its outline/light line temporarily overridden by
    /// the playing song's album cover when enabled and not editing a draft.
    /// Also returns the effective background fill tint separately so Angel's
    /// pearl sheen keeps using the saved base tint and avoids redraws.
    pub(super) fn island_colours(&self, mut theme: Theme) -> (Theme, [u8; 3]) {
        let mut fill = theme.tint;
        if self.studio_draft.is_none() {
            let paper = theme.paper() && self.windows.camera().is_none();
            theme.line = effective_line(self.config.cover_colours, self.cover.accent, paper, theme.line);
            fill = effective_tint(self.config.cover_colours, self.config.cover_tint, self.config.cover_tint_strength, self.cover.accent, paper, theme.tint);
        }
        (theme, fill)
    }

    /// Updates the island outline, light colour, and optional cover background tint in place.
    pub(super) fn apply_line(&mut self, animate: bool) -> Result<()> {
        let (theme, fill) = self.island_colours(self.shown_theme());
        self.tell_theme();
        self.main.set_line(&self.ui, &theme, fill, animate)?;
        self.bubble.set_line(&self.ui, &Theme { snow: false, tree: false, ribbon: false, angel: false, ..theme }, fill, animate)?;
        #[cfg(windows)]
        self.polish(false)?;
        Ok(())
    }

    /// Shows what was seen of the screen through the glass. On Windows it is
    /// blurred already.
    pub(super) fn glaze(&mut self) -> Result<()> {
        let theme = self.shown_theme();
        let Some(shot) = self.seen.as_mut().filter(|_| theme.back == Back::Glass) else { return Ok(()) };
        #[cfg(not(windows))]
        self.screen.SetSurface(&self.ui.gpu.picture(&shot.pixels, shot.size)?)?;
        #[cfg(windows)]
        {
            self.ui.gpu.show(&self.screen, &shot.pixels, shot.size)?;
            // Only the first time, as it is not drawn from again.
            if !shot.rim.is_empty() {
                self.pane = Some(shot.pane());
            }
            self.polish(true)?;
        }
        Ok(())
    }

    /// Draws the edges of the glass, if they changed or `fresh` says that what is
    /// behind them did.
    #[cfg(windows)]
    pub(super) fn polish(&mut self, fresh: bool) -> Result<()> {
        let (theme, fill) = self.island_colours(self.shown_theme());
        let Some(pane) = self.pane.as_ref().filter(|_| theme.back == Back::Glass) else { return Ok(()) };
        self.main.polish(&self.ui, pane, &theme, fill, fresh)?;
        self.bubble.polish(&self.ui, pane, &theme, fill, fresh)
    }

    /// The theme's rounded font where the system has it, or else the chosen one.
    fn set_font(&mut self) -> Result<()> {
        self.ui.text = Text::new(font(&self.config))?;
        Ok(())
    }

    /// Draws again all that was drawn in other words, ink, icons or font. What
    /// the island holds stays.
    fn repaint(&mut self) -> Result<()> {
        self.ui.repaint_kept()?;
        for view in self.views.all() {
            view.repaint(&self.ui)?;
        }
        // The card that asks to connect is filled with what it asks about.
        self.sync_connect()?;
        self.extras.stale();
        self.extras_right.stale();
        // The divider of a split card is drawn when its height changes.
        self.ruled = (0.0, 0.0);
        self.shown = None;
        self.refresh()
    }

    /// Looks at the screen only while glass is on it, and moves the picture only
    /// while that is.
    pub(super) fn watch(&self) {
        if self.behind.is_none() && self.reel.is_none() {
            return;
        }
        let theme = self.shown_theme();
        let shows = self.drawn.2 > 0.0 && !self.still();
        if let Some(reel) = &self.reel {
            let on = theme.back == Back::Picture && theme.art().as_ref() == self.loaded.as_ref().map(|l| &l.0);
            reel.play(shows && on && self.ui.motion && !self.thrifty);
        }
        let Some(behind) = &self.behind else { return };
        let seen = theme.back == Back::Glass && shows;
        // A little more than the island, for springs that overshoot.
        let area = seen.then(|| self.windows.on_screen(0.0, CANVAS.0, self.drawn.2 + 24.0));
        #[cfg(not(windows))]
        behind.watch(area);
        #[cfg(windows)]
        behind.watch(area, {
            let blur = theme.blur as f32 * self.ui.scale;
            lens::Haze { blur, rim: blur * lens::RIM, vivid: theme.vivid as f32 / 100.0, dim: 0.38 }
        });
    }

    /// The user chose where the files of a phone go.
    pub(super) fn folder_chosen(&mut self, folder: std::path::PathBuf) -> Result<()> {
        // One that does not fit on a line of the settings file would be lost.
        let trouble = match folder.to_str().filter(|f| !f.contains(char::is_control) && f.trim() == *f) {
            Some(path) => {
                self.config.phone_folder = path.into();
                self.save_config();
                crate::sources::phone::set_folder(folder);
                None
            }
            None => Some(tr("This folder cannot be used").into()),
        };
        self.fill_settings(Some(Page::Shelf), trouble)
    }

    /// The user chose a picture for the icon on the bar.
    pub(super) fn icon_chosen(&mut self, chosen: std::result::Result<String, String>) -> Result<()> {
        let trouble = match chosen {
            Ok(path) => {
                let old = std::mem::replace(&mut self.config.bar_icon, path);
                if old != self.config.bar_icon {
                    picture::forget_icon(&old);
                }
                self.save_config();
                // Also when a file of the same name took its place.
                self.load_icon();
                self.refresh()?;
                None
            }
            Err(trouble) => Some(trouble),
        };
        self.fill_settings(Some(Page::Bar), trouble)
    }

    /// An image was imported (or failed to import) for the custom theme editor draft.
    pub(super) fn custom_image_chosen(&mut self, chosen: std::result::Result<String, String>) -> Result<()> {
        self.custom_store.live = crate::custom::lent_image(&self.config.theme);
        // The editor may have been left while the file was being chosen.
        if self.studio_draft.is_none() {
            if let Ok(filename) = &chosen {
                self.custom_store.remove_image_if_unused(filename);
            }
            return Ok(());
        }
        let trouble = match chosen {
            Ok(filename) => {
                if let Some(draft) = &mut self.studio_draft {
                    if let Some((pixels, _)) = self.custom_store.image_path(&filename).and_then(|p| picture::custom_source(&p)) {
                        (draft.tint, draft.line) = crate::custom::colours(&pixels);
                        self.studio_shades = [crate::theme::to_hsv(draft.tint), crate::theme::to_hsv(draft.line)];
                    }
                    draft.image = Some(filename);
                    draft.back = Back::Picture;
                    draft.spot = crate::theme::Spot::default();
                }
                self.custom_trouble = None;
                None
            }
            Err(err) => {
                self.custom_trouble = Some(err.clone());
                Some(err)
            }
        };
        self.dress()?;
        self.fill_settings(Some(Page::Editor), trouble)
    }

    /// A shared theme was read, or could not be.
    pub(super) fn custom_imported(&mut self, got: std::result::Result<CustomTheme, String>) -> Result<()> {
        let added = got.and_then(|mut theme| {
            theme.name = self.custom_store.unused_name(&theme.name);
            let name = theme.name.clone();
            self.custom_store.upsert(theme).map(|_| name)
        });
        self.custom_trouble = Some(match added {
            Ok(name) => fill(tr("Imported {name}"), &[("name", &name)]),
            Err(e) => e,
        });
        self.fill_settings(Some(Page::Studio), None)
    }

    /// A picture was read, or could not be.
    pub(super) fn pictured(&mut self, got: std::result::Result<Picture, String>) -> Result<()> {
        let picture = match got {
            Ok(picture) => picture,
            Err(trouble) => return self.fill_settings(Some(Page::Extras), Some(trouble)),
        };
        let theme = &mut self.config.theme;
        if let (Some(slot), Art::File(path)) = (picture.chosen, &picture.art) {
            if let Some(old) = theme.pictures[slot].replace(path.clone()).filter(|old| old != path) {
                picture::forget(&old, slot);
            }
            theme.centre(slot);
            if theme.slot() == slot {
                self.config.active_custom = None;
            }
            if theme.slot() == slot && theme.back != Back::Picture {
                theme.apply(PRESETS.iter().position(|p| p.back == Back::Picture).unwrap_or(0));
                self.shades = theme.shades();
            }
            self.save_config();
        }
        // The theme may be another one by now.
        if self.shown_theme().art().as_ref() == Some(&picture.art) {
            self.picture.SetSurface(&self.ui.gpu.picture(&picture.pixels, picture.size)?)?;
            self.film = None;
            self.reel = match &picture.art {
                Art::File(path) => Some(Reel::open(path)),
                Art::Own(_) => None,
            };
            self.loaded = Some((picture.art, aspect(picture.size)));
        }
        self.dress()?;
        self.fill_settings(None, None)
    }

    /// The next picture of a background that moves.
    pub(super) fn reeled(&mut self, frame: reel::Frame) -> Result<()> {
        if !self.reel.as_ref().is_some_and(|r| r.takes(&frame)) {
            return Ok(());
        }
        let (size, done) = (frame.size, self.project(&frame));
        // Also after trouble, or it would stand still from then on.
        if let Some(reel) = &self.reel {
            reel.shown(frame);
        }
        done?;
        let Some((_, shape)) = &mut self.loaded else { return Ok(()) };
        // The first one may have been only a part of the whole.
        let new = aspect(size);
        if (new / *shape - 1.0).abs() > 0.01 {
            *shape = new;
            return self.dress();
        }
        Ok(())
    }

    /// Draws over the last picture where that can be, as a new surface for each
    /// takes several times as long.
    fn project(&mut self, frame: &reel::Frame) -> Result<()> {
        if let Some((film, _)) = self.film.as_ref().filter(|f| f.1 == frame.size) {
            if self.ui.gpu.again(film, &frame.pixels, frame.size)? {
                return Ok(());
            }
        }
        let film = self.ui.gpu.picture(&frame.pixels, frame.size)?;
        self.picture.SetSurface(&film)?;
        self.film = Some((film, frame.size));
        Ok(())
    }

    pub(super) fn set_keys(&mut self) {
        keys::clear(self.windows.input, self.config.keys.len());
        let mut wanted = self.config.keys.clone();
        // Not kept from other apps when it would do nothing.
        if !self.config.clip_card {
            wanted[3].clear();
        }
        if !self.state.has(Kind::Plugin) {
            wanted[5].clear();
        }
        self.taken = if self.config.shortcuts { keys::set(self.windows.input, &wanted) } else { vec![] };
    }

    /// Puts a plugin on the bar, or takes it off.
    pub(super) fn pin_plugin(&mut self, id: &str) -> Result<()> {
        let on = plugins::on();
        self.config.plugin_pins = plugin::pinned(&self.config.plugin_pins, id, |id| on.iter().any(|o| o.id == id));
        self.save_config();
        self.pins_changed()
    }

    pub(super) fn pins_changed(&mut self) -> Result<()> {
        if let Some(view) = &mut self.views.plugins {
            view.pin(&self.ui, &self.config.plugin_pins)?;
        }
        self.plugins_changed()
    }

    /// Saves what is pinned from now on, or deletes what was saved.
    fn save_clips(&mut self, on: bool) {
        match &mut self.views.clips {
            Some(view) => view.save_pins(on),
            // The card is off, so nothing else knows of them.
            None if !on => drop(pins::forget(&pins::folder())),
            None => {}
        }
    }

    fn clear_clips(&mut self) -> Result<()> {
        match &mut self.views.clips {
            Some(view) => view.clear_all(&self.ui)?,
            None => drop(pins::forget(&pins::folder())),
        }
        // Pictures that became files as they were dragged out.
        #[cfg(target_os = "linux")]
        crate::drag::tidy();
        self.clips_changed()
    }

    /// Passes something on to the window, and does what it asks for.
    pub(super) fn adjust(&mut self, f: impl FnOnce(&mut Settings, &Ui) -> Result<Option<Pick>>) -> Result<()> {
        let Some(settings) = &mut self.settings else { return Ok(()) };
        match f(settings, &self.ui)? {
            Some(pick) => self.picked(pick, true),
            None => Ok(()),
        }
    }
}

/// The height of a picture for a width of 1.
fn aspect(size: (u32, u32)) -> f32 {
    size.1 as f32 / size.0.max(1) as f32
}

/// Moves one part of a colour. Black and grey have no hue to show, so they get
/// some light and richness first.
fn recolour((h, s, v): (f32, f32, f32), what: Slide, to: f32) -> (f32, f32, f32) {
    let lit = if v < 0.04 { 0.22 } else { v };
    match what {
        Slide::Hue => (to.min(0.999), if s < 0.08 { 0.7 } else { s }, lit),
        Slide::Rich => (h, to, lit),
        _ => (h, s, to * LIGHT),
    }
}

/// Whether the corner size changes anything about this shape.
fn sized(corner: Corner) -> bool {
    !matches!(corner, Corner::Sharp | Corner::Hex | Corner::Bracket)
}

fn apply_custom_slide(draft: &mut CustomTheme, shades: &mut [(f32, f32, f32); 2], what: Slide, to: u32) {
    let part = to as f32 / 100.0;
    match what {
        Slide::Cover => draft.cover = to.clamp(COVER.0, COVER.1),
        Slide::Blur => draft.blur = to.clamp(BLUR.0, BLUR.1),
        Slide::Vivid => draft.vivid = to.clamp(VIVID.0, VIVID.1),
        Slide::Edge => draft.edge = to.min(100),
        Slide::Shine => draft.shine = to.min(100),
        Slide::Round => draft.round = to.clamp(ROUND.0, ROUND.1),
        Slide::Pen => draft.pen = to.clamp(PEN.0, PEN.1),
        Slide::Zoom => draft.spot.zoom = to.clamp(ZOOM.0, ZOOM.1),
        Slide::Across => draft.spot.across = to.min(100),
        Slide::Down => draft.spot.down = to.min(100),
        Slide::Hue | Slide::Rich | Slide::Light => {
            let shade = &mut shades[0];
            *shade = recolour(*shade, what, if what == Slide::Hue { to as f32 / 360.0 } else { part });
            draft.tint = from_hsv(shade.0, shade.1, shade.2);
        }
        Slide::LineHue | Slide::LineRich => {
            let shade = &mut shades[1];
            *shade = match what {
                Slide::LineHue => ((to as f32 / 360.0).min(0.999), if shade.1 < 0.08 { 0.9 } else { shade.1 }, 1.0),
                _ => (shade.0, part, 1.0),
            };
            draft.line = from_hsv(shade.0, shade.1, shade.2);
        }
        Slide::CoverTintStrength | Slide::Low | Slide::Work | Slide::Rest | Slide::Visits | Slide::Black | Slide::Plugin(_) => {}
    }
}

fn apply_external_ai_consent(before: &Config, incoming: &mut Config) {
    if !before.hooked && incoming.hooked {
        incoming.hooked = false;
    }
    if !before.agent && incoming.agent {
        incoming.agent = false;
    }
    if !before.plugged && incoming.plugged {
        incoming.plugged = false;
    }
    if !before.cursor && incoming.cursor {
        incoming.cursor = false;
    }
    if !before.grok && incoming.grok {
        incoming.grok = false;
    }
    // Command approval prompts may only be changed explicitly in the settings window.
    incoming.commands = before.commands;
    incoming.cursor_commands = before.cursor_commands;
    incoming.grok_commands = before.grok_commands;
}

fn external_ai_disconnects(before: &Config, now: &Config) -> [bool; ai::TOOLS.len()] {
    [
        before.hooked && !now.hooked,
        before.logged && !now.logged,
        before.agent && !now.agent,
        before.plugged && !now.plugged,
        before.cursor && !now.cursor,
        before.grok && !now.grok,
    ]
}

fn save_error_message(error: &std::io::Error) -> String {
    fill(tr("Settings were not saved: {error}"), &[("error", &error)])
}

fn disconnect_error_message(tool: usize, error: &std::io::Error) -> String {
    fill(tr("{} was not disconnected: {error}"), &[("", &ai::name(ai::TOOLS[tool])), ("error", &error)])
}

fn ai_row_note(
    trouble: Option<&str>,
    disconnect_trouble: Option<&str>,
    tool_name: &str,
    default_note: &str,
) -> String {
    trouble
        .filter(|t| t.contains(tool_name))
        .or(disconnect_trouble)
        .unwrap_or(default_note)
        .to_owned()
}

fn github_status_note(enabled: bool, status: &github::GhStatus) -> String {
    github_status_note_at(enabled, status, github::now_epoch())
}

fn github_status_note_at(enabled: bool, status: &github::GhStatus, now_epoch: u64) -> String {
    if !enabled {
        return tr("Uses your existing gh CLI login. Skylight never requests or stores a token").into();
    }
    match status {
        github::GhStatus::Idle => tr("Uses your existing gh CLI login. Skylight never requests or stores a token").into(),
        github::GhStatus::Checking => tr("Checking pull requests via gh\u{2026}").into(),
        github::GhStatus::MissingCli => tr("Install the GitHub CLI (gh) from cli.github.com").into(),
        github::GhStatus::NotAuthenticated(_) => tr("Run `gh auth login` in a terminal to sign in").into(),
        github::GhStatus::RateLimited { message, reset_at } => {
            let base = if message.trim().is_empty() {
                tr("GitHub rate limit reached").into()
            } else {
                fill(tr("GitHub rate limit reached: {msg}"), &[("msg", &message.trim())])
            };
            match reset_at {
                Some(ts) => {
                    let secs = ts.saturating_sub(now_epoch);
                    let mins = secs.div_ceil(60).max(1);
                    if secs == 0 {
                        format!("{base} ({})", tr("resets shortly"))
                    } else {
                        format!("{base} ({})", fill(tr("resets in ~{mins} min"), &[("mins", &mins)]))
                    }
                }
                None => base,
            }
        }
        github::GhStatus::Error(msg) => msg.clone(),
        github::GhStatus::Ok { truncation, .. } if truncation.any() => {
            tr("Watching PRs via gh. Some lists hit page limits").into()
        }
        github::GhStatus::Ok { .. } => tr("Watching PRs via gh. Skylight never requests or stores a token").into(),
    }
}

/// All settings of the plugin `id` that matter now, in their groups.
fn plugin_settings(id: &str, fields: Vec<Field>, values: &serde_json::Map<String, serde_json::Value>, on: bool) -> Vec<Item> {
    let (mut items, mut group) = (vec![], Some(String::new()));
    for mut f in fields {
        if !f.group.is_empty() {
            group = Some(std::mem::take(&mut f.group));
        }
        // A group of which nothing matters has no title either.
        if f.counts(values) {
            items.extend(group.take().map(Item::Group));
            items.push(setting(id, f, values, on));
        }
    }
    items
}

/// Few and short enough to be seen side by side.
fn side_by_side(options: &[plugins::knobs::Choice]) -> bool {
    (2..=3).contains(&options.len()) && options.iter().map(|o| o.1.chars().count()).sum::<usize>() <= 26
}

/// A setting of the plugin `id` as a row of the window.
fn setting(id: &str, f: Field, values: &serde_json::Map<String, serde_json::Value>, on: bool) -> Item {
    let value = values.get(&f.id);
    let text = value.and_then(|v| v.as_str()).unwrap_or_default().to_owned();
    match f.kind {
        Knob::Switch => {
            let now = value.is_some_and(|v| *v == true);
            Item::Row(switch(&f.label, now, Pick::PluginSet(id.into(), f.id, (!now).into())).note(f.note))
        }
        Knob::Choice(mut all) => {
            let at = all.iter().position(|o| o.0 == text).or_else(|| {
                // Such as a device that is not connected now.
                let label = plugins::plain(&text, 36);
                (!label.is_empty()).then(|| { all.push((text, label)); all.len() - 1 })
            });
            let (label, note, few, what) = (f.label.into(), f.note, side_by_side(&all), Which::Plugin(mark(&f.id)));
            let options = all.into_iter().map(|o| o.1.into()).collect();
            if few { Item::Choice { label, note, options, at, what } } else { Item::List { label, note, options, at, what } }
        }
        Knob::Number(from, to, unit) => {
            let now = value.and_then(|v| v.as_u64()).map_or(from, |v| v as u32);
            Item::Slide { label: f.label.into(), note: f.note, unit: unit.into(), range: (from, to), at: now, what: Slide::Plugin(mark(&f.id)) }
        }
        Knob::Text | Knob::Secret => {
            let secret = f.kind == Knob::Secret;
            // Only that there is one.
            let value = if secret && !text.is_empty() { "x".into() } else { text };
            Item::Input { label: f.label, note: f.note, value, hint: f.hint, secret, target: Named::Plugin(id.into(), f.id) }
        }
        Knob::Button => Item::Row(Row { label: f.label, note: f.note, end: End::More, pick: on.then(|| Pick::PluginDo(id.into(), f.id)) }),
    }
}

/// A short stand-in for the id of a setting (FNV-1a).
fn mark(id: &str) -> u32 {
    id.bytes().fold(0x811c_9dc5, |m, b| (m ^ b as u32).wrapping_mul(0x0100_0193))
}

/// Changes the first setting of a plugin that `which` picks. Gives what went wrong.
fn set_plugin(id: &str, which: impl FnMut(&Field) -> bool, to: impl FnOnce(&Field) -> Option<serde_json::Value>, done: bool) -> Option<String> {
    let mut which = which;
    let p = plugins::list().into_iter().find(|p| p.id == id)?;
    let f = p.settings.iter().find(|f| which(f))?;
    plugins::set(id, f, to(f)?, done).err().map(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_of_a_plugin_come_in_groups_and_only_when_they_matter() {
        let fields = plugins::knobs::fields(&serde_json::json!({ "settings": [
            { "group": "Look", "id": "look", "type": "choice", "label": "Style", "options": ["island", "own"] },
            { "id": "glass", "type": "choice", "label": "Glass", "options": ["a", "b", "c", "d"], "when": { "id": "look", "is": "own" } },
            { "group": "Rest", "id": "size", "type": "number", "label": "Size", "note": "How large", "when": { "id": "look", "is": "own" } },
        ] }));
        let shown = |look: &str| {
            let values = serde_json::json!({ "look": look, "glass": "a", "size": 3 });
            plugin_settings("p", fields.clone(), values.as_object().unwrap(), true)
        };
        let few = shown("island");
        assert!(matches!(&few[..], [Item::Group(g), Item::Choice { .. }] if g == "Look"));
        let all = shown("own");
        // A click finds each by its id, wherever an update puts it.
        assert!(matches!(&all[..], [
            Item::Group(_), Item::Choice { .. }, Item::List { what: Which::Plugin(glass), .. },
            Item::Group(g), Item::Slide { note, what: Slide::Plugin(size), .. },
        ] if g == "Rest" && note == "How large" && *glass == mark("glass") && *size == mark("size")));
        assert_ne!(mark("glass"), mark("size"));
    }

    #[test]
    fn an_emoji_or_emoticon_can_be_the_icon() {
        for text in ["\u{1f98a}", ":)", "=)", r"¯\_(ツ)_/¯", " ^_^\n"] {
            assert_eq!(short(text).as_deref(), Some(text.trim()), "{text}");
        }
        for text in ["", "two words", "abcdefghijklmnopq"] {
            assert_eq!(short(text), None, "{text}");
        }
    }

    #[test]
    fn the_calls_page_asks_for_one_thing_at_a_time() {
        let links = |items: &[Item]| items.iter().filter(|i| matches!(i, Item::Link { .. })).count();
        let page = talk_items(true, false, &Stage::Offer, None, false, None, None);
        assert_eq!((page.len(), links(&page)), (5, 1));
        let both = || Some(guide::messages(None, false));
        assert_eq!(links(&talk_items(true, false, &Stage::Offer, None, false, None, both())), 2);
        // A step has the page to itself.
        let trouble = Stage::Trouble(sources::voice::Trouble::NotLetIn);
        assert!(matches!(&talk_items(true, false, &trouble, Some(Step::Make), false, None, both())[..], [Item::Guide(_)]));
        // Once connected there is nothing left to guide to.
        let on = talk_items(true, true, &Stage::On, Some(Step::Approve), true, None, None);
        assert!(links(&on) == 1 && matches!(&on[4], Item::Row(r) if r.pick == Some(Pick::RemoveApp)));
        // That says nothing about the guide to messages.
        assert!(matches!(&talk_items(true, false, &Stage::On, Some(Step::Turn), false, None, both())[..], [Item::Guide(_)]));
    }

    #[test]
    fn hue_shows_even_from_black() {
        let c = recolour((0.0, 0.0, 0.0), Slide::Hue, 0.6);
        let [r, _, b] = from_hsv(c.0, c.1, c.2);
        assert!(b > r + 20);
        // Going dark and back again keeps the colour.
        let dark = recolour(c, Slide::Light, 0.0);
        assert_eq!(recolour(dark, Slide::Light, 0.5).0, c.0);
    }

    #[test]
    fn external_ai_edits_disconnect_disabled_tools_and_never_enable_hooks() {
        let all_off = Config { hooked: false, logged: false, agent: false, plugged: false, cursor: false, grok: false, commands: true, cursor_commands: true, grok_commands: true, ..Config::default() };
        let mut incoming_on = Config { hooked: true, logged: true, agent: true, plugged: true, cursor: true, grok: true, commands: false, cursor_commands: false, grok_commands: false, ..Config::default() };
        apply_external_ai_consent(&all_off, &mut incoming_on);
        assert!(!incoming_on.hooked);
        assert!(!incoming_on.agent);
        assert!(!incoming_on.plugged);
        assert!(!incoming_on.cursor);
        assert!(!incoming_on.grok);
        assert!(incoming_on.commands);
        assert!(incoming_on.cursor_commands);
        assert!(incoming_on.grok_commands);
        assert!(incoming_on.logged);
        assert_eq!(external_ai_disconnects(&all_off, &incoming_on), [false; 6]);

        let all_on = Config { hooked: true, logged: true, agent: true, plugged: true, cursor: true, grok: true, commands: true, ..Config::default() };
        let mut incoming_off = all_off.clone();
        apply_external_ai_consent(&all_on, &mut incoming_off);
        assert_eq!(external_ai_disconnects(&all_on, &incoming_off), [true; 6]);
        assert_eq!(
            external_ai_disconnects(&all_on, &Config { hooked: false, logged: true, agent: true, ..all_on.clone() }),
            [true, false, false, false, false, false],
        );
    }

    #[test]
    fn error_messages_say_what_went_wrong() {
        let denied = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied");
        assert!(save_error_message(&denied).contains("denied"));
        let msg = disconnect_error_message(0, &denied);
        assert!(msg.contains(&ai::name(ai::TOOLS[0])));
        assert!(msg.contains("denied"));
    }

    #[test]
    fn disconnect_trouble_persists_through_config_refresh_for_all_tools() {
        let err0 = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied0");
        let err2 = std::io::Error::new(std::io::ErrorKind::InvalidData, "malformed2");
        let name0 = ai::name(ai::TOOLS[0]);
        let name2 = ai::name(ai::TOOLS[2]);

        let mut disconnect_trouble = [
            Some(disconnect_error_message(0, &err0)),
            None,
            Some(disconnect_error_message(2, &err2)),
        ];

        // Subsequent Event::Config calls fill_settings(None, None), passing trouble = None.
        // Both tool 0 and tool 2 failures must remain visible without discarding either one.
        let note0 = ai_row_note(None, disconnect_trouble[0].as_deref(), &name0, "Off");
        let note2 = ai_row_note(None, disconnect_trouble[2].as_deref(), &name2, "Off");
        assert!(note0.contains(&name0) && note0.contains("denied0"));
        assert!(note2.contains(&name2) && note2.contains("malformed2"));

        // A transient trouble for tool 0 overrides only tool 0, leaving tool 2 intact.
        let fresh0 = format!("{name0} was not changed: busy");
        assert_eq!(ai_row_note(Some(&fresh0), disconnect_trouble[0].as_deref(), &name0, "Off"), fresh0);
        assert_eq!(ai_row_note(Some(&fresh0), disconnect_trouble[2].as_deref(), &name2, "Off"), note2);

        // Once resolved, the row reverts to its normal note.
        disconnect_trouble[0] = None;
        assert_eq!(ai_row_note(None, disconnect_trouble[0].as_deref(), &name0, "Off"), "Off");
        assert_eq!(ai_row_note(None, disconnect_trouble[2].as_deref(), &name2, "Off"), note2);
    }

    #[test]
    fn github_status_notes_explain_auth_and_states() {
        let off = github_status_note(false, &github::GhStatus::MissingCli);
        assert!(off.contains("gh") && off.contains("never requests or stores a token"));

        let missing = github_status_note(true, &github::GhStatus::MissingCli);
        assert!(missing.contains("cli.github.com"));

        let unauth = github_status_note(true, &github::GhStatus::NotAuthenticated("401".into()));
        assert!(unauth.contains("gh auth login"));

        let limited = github_status_note_at(true, &github::GhStatus::RateLimited { message: "slow down".into(), reset_at: Some(1_000 + 601) }, 1_000);
        assert!(limited.contains("rate limit") && limited.contains("slow down") && limited.contains("~11 min"));

        let limited_now = github_status_note_at(true, &github::GhStatus::RateLimited { message: "".into(), reset_at: Some(900) }, 1_000);
        assert!(limited_now.contains("resets shortly"));

        let trunc = github::Truncation { requested: true, ..Default::default() };
        let ok_trunc = github_status_note(true, &github::GhStatus::Ok { last_poll_epoch: 1, tracked: 1, truncation: trunc });
        assert!(ok_trunc.contains("page limits"));

        let ok = github_status_note(true, &github::GhStatus::Ok { last_poll_epoch: 1, tracked: 1, truncation: github::Truncation::default() });
        assert!(ok.contains("never requests or stores a token"));
    }
}
