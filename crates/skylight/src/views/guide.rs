//! Small moving drawings of where to click: on the website of the voice chat
//! service, and in the settings that messages need. The compositor repeats
//! them, so they cost this process nothing.

use super::parts::{icon, tinted};
use crate::guide::Step;
use crate::i18n::{fill, tr, tr_ctx};
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::sources::notices::CHAT;
use crate::sources::voice;
use crate::ui::{ms, Canvas, Layer, Ui};
use windows::core::Result;
use windows::Foundation::Numerics::Vector3;
use windows::UI::Composition::*;

pub const SIZE: (f32, f32) = (572.0, 250.0);
type Rgb = (f32, f32, f32);
type At = (f32, f32);
type Area = (f32, f32, f32, f32);
const PAGE: Rgb = (0.17, 0.175, 0.2);
const PANEL: Rgb = (0.215, 0.22, 0.25);
const FIELD: Rgb = (0.11, 0.115, 0.135);
const VIOLET: Rgb = (0.35, 0.4, 0.95);
const GREEN: Rgb = (0.14, 0.6, 0.32);
const WHITE: Rgb = (1.0, 1.0, 1.0);
const TOP: Rgb = (0.25, 0.255, 0.285);
/// The bar of the browser or another window.
const BAR: f32 = 30.0;
const HAND: f32 = 26.0;
const RING: f32 = 46.0;

/// Something that appears on the page: from when to when, in milliseconds.
type Part = (u32, u32, fn(&Canvas) -> Result<()>);

struct Script {
    long: u32,
    /// Where the cursor is, and when.
    path: &'static [(u32, At)],
    clicks: &'static [u32],
    page: fn(&Canvas) -> Result<()>,
    parts: &'static [Part],
}

const NEVER: u32 = u32::MAX;

fn script(step: Step) -> Script {
    match step {
        Step::Make => Script {
            long: 6400,
            path: &[
                (0, (330.0, 215.0)), (900, (490.0, 63.0)), (1500, (490.0, 63.0)), (2100, (250.0, 124.0)), (3000, (250.0, 124.0)),
                (3400, (179.0, 162.0)), (3900, (179.0, 162.0)), (4400, (379.0, 205.0)), (5900, (379.0, 205.0)), (6400, (330.0, 215.0)),
            ],
            clicks: &[1100, 2250, 3550, 4600],
            page: list,
            parts: &[(1250, 5900, ask_name), (2500, 5900, named), (3650, 5900, ticked)],
        },
        Step::Copy => Script {
            long: 4400,
            path: &[(0, (420.0, 215.0)), (1100, (207.0, 187.0)), (3900, (207.0, 187.0)), (4400, (420.0, 215.0))],
            clicks: &[1400],
            page: about,
            parts: &[(1550, 3900, copied)],
        },
        Step::Allow => Script {
            long: 7600,
            path: &[
                (0, (400.0, 130.0)), (800, (520.0, 78.0)), (1700, (520.0, 78.0)), (2400, (215.0, 182.0)), (3900, (215.0, 182.0)),
                (4700, (494.0, 223.0)), (7100, (494.0, 223.0)), (7600, (400.0, 130.0)),
            ],
            clicks: &[1100, 2650, 5000],
            page: access,
            parts: &[(1200, 7100, public), (1500, 5200, unsaved), (2750, 7100, address), (5200, 7100, saved)],
        },
        Step::Approve => Script {
            long: 4600,
            path: &[(0, (470.0, 120.0)), (1100, (366.0, 212.0)), (4100, (366.0, 212.0)), (4600, (470.0, 120.0))],
            clicks: &[1400],
            page: question,
            parts: &[(1650, 4100, done)],
        },
        Step::Notify => Script {
            long: 5200,
            path: &[
                (0, (430.0, 215.0)), (900, (490.0, 86.0)), (1800, (490.0, 86.0)), (2600, (490.0, 152.0)), (4600, (490.0, 152.0)),
                (5200, (430.0, 215.0)),
            ],
            clicks: &[1200, 2900],
            page: notify,
            parts: &[(1300, 4900, |c| toggle(c, (470.0, 75.0), true)), (3000, 4900, |c| toggle(c, (470.0, 141.0), true))],
        },
        Step::Turn => Script {
            long: 4400,
            path: &[(0, (470.0, 215.0)), (1100, (506.0, 108.0)), (3900, (506.0, 108.0)), (4400, (470.0, 215.0))],
            clicks: &[1400],
            page: |c| alerts(c, false),
            parts: &[(1550, 3900, |c| toggle(c, (486.0, 97.0), true)), (1750, 3900, hide)],
        },
        Step::Popup => Script {
            long: 4400,
            path: &[(0, (330.0, 225.0)), (1100, (516.0, 170.0)), (3900, (516.0, 170.0)), (4400, (330.0, 225.0))],
            clicks: &[1400],
            page: |c| {
                alerts(c, true)?;
                hide(c)
            },
            parts: &[(1550, 3900, pressed)],
        },
        Step::Banner => Script {
            long: 4400,
            path: &[(0, (240.0, 215.0)), (1100, (69.0, 115.0)), (3900, (69.0, 115.0)), (4400, (240.0, 215.0))],
            clicks: &[1400],
            page: banners,
            parts: &[(1550, 3900, unticked)],
        },
    }
}

fn word(c: &Canvas, text: &str, size: f32, weight: f32, align: Align, area: Area, alpha: f32) -> Result<()> {
    c.text.draw(c.dc, text, style(size, weight, align), area, &c.white(alpha)?)
}

fn press(c: &Canvas, text: &str, area: Area, tint: Rgb) -> Result<()> {
    c.card(area, 6.0, &c.color(tint, 1.0)?);
    word(c, text, 12.0, 640.0, Align::Center, area, 1.0)
}

/// Stands for text that does not matter here.
fn dull(c: &Canvas, (x, y): At, w: f32, alpha: f32) -> Result<()> {
    c.pill((x, y, w, 7.0), &c.white(alpha)?);
    Ok(())
}

fn toggle(c: &Canvas, (x, y): At, on: bool) -> Result<()> {
    c.pill((x, y, 40.0, 22.0), &if on { c.color(GREEN, 1.0)? } else { c.white(0.22)? });
    c.disc((x + if on { 29.0 } else { 11.0 }, y + 11.0), 8.5, &c.white(1.0)?);
    Ok(())
}

fn tick(c: &Canvas, (x, y): At) -> Result<()> {
    c.card((x, y, 14.0, 14.0), 4.0, &c.color(VIOLET, 1.0)?);
    icon(c, &icons::CHECK, (x + 7.0, y + 7.0), 12.0, 1.0)
}

/// An empty window.
fn bare(c: &Canvas) -> Result<()> {
    c.card((0.0, 0.0, SIZE.0, SIZE.1), 12.0, &c.color(PAGE, 1.0)?);
    c.within((0.0, 0.0, SIZE.0, BAR), |c| {
        c.card((0.0, 0.0, SIZE.0, BAR * 2.0), 12.0, &c.color(TOP, 1.0)?);
        Ok(())
    })?;
    for i in 0..3 {
        c.disc((16.0 + i as f32 * 13.0, BAR / 2.0), 4.0, &c.white(0.2)?);
    }
    Ok(())
}

fn window(c: &Canvas, title: &str) -> Result<()> {
    bare(c)?;
    word(c, title, 11.0, 560.0, Align::Left, (62.0, 6.0, 300.0, 18.0), 0.7)
}

fn browser(c: &Canvas) -> Result<()> {
    bare(c)?;
    c.pill((62.0, 6.0, 300.0, 18.0), &c.white(0.07)?);
    let place = voice::DEVELOPERS.trim_start_matches("https://");
    word(c, place, 11.0, 480.0, Align::Left, (74.0, 6.0, 280.0, 18.0), 0.6)
}

/// The list of pages on the left of a window.
fn side(c: &Canvas, name: &str, at: usize) -> Result<()> {
    for i in 0..5 {
        let y = 48.0 + i as f32 * 32.0;
        if i == at {
            c.card((12.0, y - 8.0, 104.0, 24.0), 6.0, &c.white(0.13)?);
            word(c, name, 11.5, 600.0, Align::Left, (22.0, y - 8.0, 92.0, 24.0), 1.0)?;
        } else {
            dull(c, (22.0, y), 58.0 + (i * 17 % 30) as f32, 0.12)?;
        }
    }
    c.card((128.0, BAR, 1.0, SIZE.1 - BAR), 0.0, &c.white(0.07)?);
    Ok(())
}

fn list(c: &Canvas) -> Result<()> {
    browser(c)?;
    word(c, tr("Applications"), 17.0, 680.0, Align::Left, (24.0, 48.0, 200.0, 28.0), 0.95)?;
    press(c, tr("New Application"), (430.0, 49.0, 120.0, 28.0), VIOLET)?;
    for i in 0..4 {
        let x = 24.0 + i as f32 * 133.0;
        c.card((x, 96.0, 121.0, 120.0), 9.0, &c.color(PANEL, 1.0)?);
        c.disc((x + 60.0, 142.0), 21.0, &c.white(0.08)?);
        dull(c, (x + 28.0, 184.0), 64.0, 0.12)?;
    }
    Ok(())
}

const BOX: Area = (151.0, 52.0, 270.0, 176.0);

fn ask_name(c: &Canvas) -> Result<()> {
    c.within((0.0, BAR, SIZE.0, SIZE.1 - BAR), |c| {
        c.card((0.0, 0.0, SIZE.0, SIZE.1), 12.0, &c.color((0.0, 0.0, 0.0), 0.5)?);
        Ok(())
    })?;
    c.card(BOX, 10.0, &c.color(PANEL, 1.0)?);
    word(c, tr("Create an application"), 14.0, 660.0, Align::Center, (BOX.0, 60.0, BOX.2, 24.0), 1.0)?;
    word(c, tr("NAME"), 9.5, 640.0, Align::Left, (170.0, 90.0, 100.0, 16.0), 0.6)?;
    c.card((170.0, 108.0, 232.0, 30.0), 6.0, &c.color(FIELD, 1.0)?);
    c.frame((172.0, 155.0, 14.0, 14.0), 4.0, 1.4, &c.white(0.5)?);
    dull(c, (196.0, 158.5), 150.0, 0.18)?;
    word(c, tr_ctx("Cancel", "discord"), 12.0, 560.0, Align::Center, (270.0, 191.0, 60.0, 28.0), 0.7)?;
    press(c, tr_ctx("Create", "discord"), (340.0, 191.0, 64.0, 28.0), VIOLET)
}

fn named(c: &Canvas) -> Result<()> {
    word(c, tr("My island"), 13.0, 500.0, Align::Left, (181.0, 108.0, 200.0, 30.0), 0.95)
}

fn ticked(c: &Canvas) -> Result<()> {
    tick(c, (172.0, 155.0))
}

const NUMBER: &str = "1234567890123456789";

fn about(c: &Canvas) -> Result<()> {
    browser(c)?;
    side(c, tr_ctx("General", "discord"), 0)?;
    word(c, tr("General Information"), 16.0, 680.0, Align::Left, (150.0, 42.0, 260.0, 26.0), 0.95)?;
    c.card((150.0, 80.0, 60.0, 50.0), 9.0, &c.white(0.07)?);
    dull(c, (226.0, 88.0), 120.0, 0.13)?;
    dull(c, (226.0, 106.0), 250.0, 0.09)?;
    word(c, tr("APPLICATION ID"), 10.0, 660.0, Align::Left, (170.0, 138.0, 200.0, 16.0), 0.65)?;
    word(c, NUMBER, 13.0, 500.0, Align::Left, (170.0, 153.0, 260.0, 20.0), 0.95)?;
    press(c, tr_ctx("Copy", "discord"), (170.0, 176.0, 74.0, 26.0), VIOLET)?;
    dull(c, (170.0, 222.0), 210.0, 0.09)
}

fn copied(c: &Canvas) -> Result<()> {
    press(c, tr("Copied!"), (170.0, 176.0, 74.0, 26.0), GREEN)
}

const SWITCH: At = (500.0, 67.0);

fn access(c: &Canvas) -> Result<()> {
    browser(c)?;
    side(c, "OAuth2", 1)?;
    word(c, tr("Public Client"), 14.0, 640.0, Align::Left, (150.0, 56.0, 200.0, 24.0), 0.95)?;
    dull(c, (150.0, 85.0), 230.0, 0.1)?;
    toggle(c, SWITCH, false)?;
    c.card((150.0, 107.0, 392.0, 1.0), 0.0, &c.white(0.08)?);
    word(c, tr("Redirects"), 14.0, 640.0, Align::Left, (150.0, 118.0, 200.0, 24.0), 0.95)?;
    dull(c, (150.0, 149.0), 260.0, 0.1)?;
    press(c, tr("Add Redirect"), (150.0, 168.0, 104.0, 28.0), VIOLET)
}

fn public(c: &Canvas) -> Result<()> {
    toggle(c, SWITCH, true)
}

fn address(c: &Canvas) -> Result<()> {
    c.card((150.0, 166.0, 392.0, 32.0), 6.0, &c.color(FIELD, 1.0)?);
    c.frame((150.5, 166.5, 391.0, 31.0), 6.0, 1.2, &c.color(VIOLET, 1.0)?);
    word(c, voice::BACK, 13.0, 520.0, Align::Left, (162.0, 166.0, 360.0, 32.0), 0.95)
}

fn unsaved(c: &Canvas) -> Result<()> {
    c.card((142.0, 206.0, 416.0, 36.0), 8.0, &c.color(FIELD, 1.0)?);
    word(c, tr("You have unsaved changes"), 11.5, 520.0, Align::Left, (156.0, 206.0, 220.0, 36.0), 0.8)?;
    press(c, tr("Save Changes"), (440.0, 211.0, 108.0, 26.0), GREEN)
}

fn saved(c: &Canvas) -> Result<()> {
    c.disc((494.0, 224.0), 12.0, &c.color(GREEN, 1.0)?);
    icon(c, &icons::CHECK, (494.0, 224.0), 17.0, 1.0)
}

fn question(c: &Canvas) -> Result<()> {
    c.card((0.0, 0.0, SIZE.0, SIZE.1), 12.0, &c.color(PAGE, 1.0)?);
    c.within((0.0, 0.0, 150.0, SIZE.1), |c| {
        c.card((0.0, 0.0, 180.0, SIZE.1), 12.0, &c.color(FIELD, 1.0)?);
        Ok(())
    })?;
    for i in 0..6 {
        let y = 32.0 + i as f32 * 34.0;
        c.disc((28.0, y), 10.0, &c.white(0.1)?);
        dull(c, (48.0, y - 3.5), 50.0 + (i * 19 % 34) as f32, 0.1)?;
    }
    c.card((0.0, 0.0, SIZE.0, SIZE.1), 12.0, &c.color((0.0, 0.0, 0.0), 0.4)?);
    c.card((156.0, 18.0, 260.0, 214.0), 11.0, &c.color(PANEL, 1.0)?);
    c.card((268.0, 30.0, 36.0, 36.0), 9.0, &c.color((0.25, 0.64, 1.0), 1.0)?);
    icon(c, &icons::LOGO, (286.0, 48.0), 25.0, 1.0)?;
    word(c, tr("My island"), 14.0, 660.0, Align::Center, (156.0, 72.0, 260.0, 22.0), 1.0)?;
    word(c, tr("wants to access your account"), 11.5, 480.0, Align::Center, (156.0, 92.0, 260.0, 18.0), 0.6)?;
    for i in 0..2 {
        let y = 130.0 + i as f32 * 24.0;
        c.disc((184.0, y), 8.0, &c.color(GREEN, 1.0)?);
        icon(c, &icons::CHECK, (184.0, y), 12.0, 1.0)?;
        dull(c, (202.0, y - 3.5), 180.0 - i as f32 * 40.0, 0.15)?;
    }
    c.card((156.0, 184.0, 260.0, 1.0), 0.0, &c.white(0.08)?);
    word(c, tr("Cancel"), 12.0, 560.0, Align::Center, (172.0, 197.0, 60.0, 28.0), 0.7)?;
    press(c, tr("Authorize"), (322.0, 197.0, 84.0, 28.0), VIOLET)
}

fn done(c: &Canvas) -> Result<()> {
    c.card((156.0, 18.0, 260.0, 214.0), 11.0, &c.color(PANEL, 1.0)?);
    // No words, or it would look as if it were connected already.
    c.disc((286.0, 125.0), 30.0, &c.color(GREEN, 1.0)?);
    icon(c, &icons::CHECK, (286.0, 125.0), 42.0, 1.0)
}

fn notify(c: &Canvas) -> Result<()> {
    window(c, &fill(tr("{CHAT} · Notifications and Sounds"), &[("CHAT", &CHAT)]))?;
    for (text, y) in [(tr("Desktop notifications"), 74.0), (tr("Use Windows notifications"), 140.0)] {
        word(c, text, 14.0, 600.0, Align::Left, (60.0, y, 300.0, 24.0), 1.0)?;
        toggle(c, (470.0, y + 1.0), false)?;
        c.card((60.0, y + 45.0, 450.0, 1.0), 0.0, &c.white(0.08)?);
    }
    dull(c, (60.0, 208.0), 220.0, 0.09)
}

fn alerts(c: &Canvas, on: bool) -> Result<()> {
    window(c, tr("Skylight settings"))?;
    side(c, tr("Alerts"), 2)?;
    word(c, tr("Notifications"), 16.0, 680.0, Align::Left, (150.0, 44.0, 260.0, 26.0), 0.95)?;
    c.card((150.0, 82.0, 392.0, 52.0), 9.0, &c.color(PANEL, 1.0)?);
    word(c, CHAT, 13.0, 640.0, Align::Left, (166.0, 90.0, 200.0, 18.0), 1.0)?;
    word(c, tr("Shows who wrote, never what they wrote"), 10.5, 480.0, Align::Left, (166.0, 109.0, 280.0, 16.0), 0.6)?;
    toggle(c, (486.0, 97.0), on)
}

fn hide(c: &Canvas) -> Result<()> {
    c.card((150.0, 144.0, 392.0, 52.0), 9.0, &c.color(PANEL, 1.0)?);
    word(c, &fill(tr("Hide the {CHAT} pop-up"), &[("CHAT", &CHAT)]), 13.0, 640.0, Align::Left, (166.0, 152.0, 260.0, 18.0), 1.0)?;
    let note = fill(tr("Click {CHAT} there, then turn off notification banners"), &[("CHAT", &CHAT)]);
    word(c, &note, 10.5, 480.0, Align::Left, (166.0, 171.0, 330.0, 16.0), 0.6)?;
    icon(c, &icons::MORE, (516.0, 170.0), 16.0, 0.8)
}

fn pressed(c: &Canvas) -> Result<()> {
    c.frame((150.5, 144.5, 391.0, 51.0), 9.0, 1.6, &c.color(VIOLET, 1.0)?);
    Ok(())
}

fn banners(c: &Canvas) -> Result<()> {
    window(c, &fill(tr("Settings · Notifications · {CHAT}"), &[("CHAT", &CHAT)]))?;
    word(c, tr("Notifications"), 14.0, 640.0, Align::Left, (60.0, 48.0, 200.0, 24.0), 1.0)?;
    toggle(c, (470.0, 49.0), true)?;
    c.card((60.0, 88.0, 450.0, 1.0), 0.0, &c.white(0.08)?);
    for (text, y) in [(tr("Show notification banners"), 108.0), (tr("Show notifications in notification center"), 148.0)] {
        tick(c, (62.0, y))?;
        word(c, text, 13.0, 560.0, Align::Left, (90.0, y - 3.0, 320.0, 20.0), 1.0)?;
    }
    dull(c, (60.0, 196.0), 260.0, 0.09)
}

fn unticked(c: &Canvas) -> Result<()> {
    c.card((61.0, 107.0, 16.0, 16.0), 4.0, &c.color(PAGE, 1.0)?);
    c.frame((62.0, 108.0, 14.0, 14.0), 4.0, 1.4, &c.white(0.6)?);
    Ok(())
}

/// The drawing of one step.
pub struct Guide {
    pub root: ContainerVisual,
    pub step: Step,
    /// The surfaces, which live as long as they are seen.
    _layers: Vec<Layer>,
}

impl Guide {
    pub fn new(ui: &Ui, step: Step) -> Result<Self> {
        let s = script(step);
        let root = ui.c.CreateContainerVisual()?;
        root.SetSize(ui.v2(SIZE))?;
        let put = root.Children()?;
        let mut layers = vec![];
        let mut add = |to: &VisualCollection, layer: Layer, opacity: f32| -> Result<SpriteVisual> {
            // Layers start hidden and blurred.
            layer.look(ui, opacity, 0.0, 1.0, 1)?;
            to.InsertAtTop(&layer.visual)?;
            let visual = layer.visual.clone();
            layers.push(layer);
            Ok(visual)
        };
        add(&put, ui.layer(SIZE, |c| (s.page)(c))?, 1.0)?;
        for (from, to, draw) in s.parts {
            // Standing still, it shows how the page looks in the end.
            let last = s.parts.iter().map(|p| p.1).max() == Some(*to);
            let part = add(&put, ui.layer(SIZE, |c| draw(c))?, if !ui.motion && last && !hides(step, *from) { 1.0 } else { 0.0 })?;
            if ui.motion {
                fade(ui, &part, s.long, &[(0, 0.0), (*from, 0.0), (*from + 120, 1.0), (*to, 1.0), (*to + 200, 0.0), (s.long, 0.0)])?;
            }
        }

        // The cursor, with a ring that spreads when it clicks.
        let hand = ui.c.CreateContainerVisual()?;
        hand.SetSize(ui.v2((RING, RING)))?;
        let ring = add(&hand.Children()?, ui.layer((RING, RING), |c| {
            c.disc((RING / 2.0, RING / 2.0), RING / 2.0 - 3.0, &c.white(0.22)?);
            c.arc((RING / 2.0, RING / 2.0), RING / 2.0 - 3.0, 2.2, 1.0, &c.white(0.95)?)
        })?, if ui.motion { 0.0 } else { 1.0 })?;
        // Its point is in the middle of the ring.
        let arrow = add(&hand.Children()?, ui.layer((HAND, HAND), |c| {
            let at = (HAND / 2.0, HAND / 2.0);
            tinted(c, &icons::POINTER, at, HAND, (0.0, 0.0, 0.0), 1.0)?;
            tinted(c, &icons::POINTER, at, HAND * 0.8, WHITE, 1.0)
        })?, 1.0)?;
        arrow.SetOffset(ui.v3((RING / 2.0 - HAND * 0.23, RING / 2.0 - HAND * 0.15)))?;
        let at = |p: At| ui.v3((p.0 - RING / 2.0, p.1 - RING / 2.0));
        put.InsertAtTop(&hand)?;
        let target = s.clicks.last().map_or(0, |t| *t);
        let last = s.path.iter().rev().find(|p| p.0 <= target).or(s.path.last());
        // At the last click, which is where it stays without motion.
        hand.SetOffset(at(last.map_or((0.0, 0.0), |p| p.1)))?;
        if ui.motion {
            let a = ui.c.CreateVector3KeyFrameAnimation()?;
            for (when, p) in s.path {
                a.InsertKeyFrame(*when as f32 / s.long as f32, at(*p))?;
            }
            a.SetDuration(ms(s.long.into()))?;
            a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            hand.StartAnimation(&"Offset".into(), &a)?;

            let (mut glow, mut size) = (vec![(0, 0.0)], vec![(0, 0.35)]);
            for t in s.clicks {
                glow.extend([(*t - 1, 0.0), (*t + 40, 1.0), (*t + 480, 0.0)]);
                size.extend([(*t - 1, 0.35), (*t + 480, 1.0), (*t + 500, 0.35)]);
            }
            glow.push((s.long, 0.0));
            size.push((s.long, 0.35));
            fade(ui, &ring, s.long, &glow)?;
            let a = ui.c.CreateVector3KeyFrameAnimation()?;
            for (when, zoom) in size {
                a.InsertKeyFrame(when as f32 / s.long as f32, Vector3 { x: zoom, y: zoom, z: 1.0 })?;
            }
            a.SetDuration(ms(s.long.into()))?;
            a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            ring.StartAnimation(&"Scale".into(), &a)?;
        }
        Ok(Self { root, step, _layers: layers })
    }
}

/// Parts that would cover where to click, when nothing moves.
fn hides(step: Step, from: u32) -> bool {
    let click = script(step).clicks.last().copied().unwrap_or(NEVER);
    from > click
}

fn fade(ui: &Ui, on: &SpriteVisual, long: u32, keys: &[(u32, f32)]) -> Result<()> {
    let a = ui.c.CreateScalarKeyFrameAnimation()?;
    for (when, to) in keys {
        a.InsertKeyFrame(*when as f32 / long as f32, *to)?;
    }
    a.SetDuration(ms(long.into()))?;
    a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
    on.StartAnimation(&"Opacity".into(), &a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_rests_where_it_clicks() {
        for step in Step::CALLS.into_iter().chain(Step::MESSAGES) {
            let s = script(step);
            assert!(s.path.windows(2).all(|w| w[0].0 < w[1].0), "{step:?}");
            // Repeats without a jump.
            assert_eq!((s.path[0].1, s.path[0].0), (s.path[s.path.len() - 1].1, 0));
            assert_eq!(s.path[s.path.len() - 1].0, s.long);
            for t in s.clicks {
                let after = s.path.iter().position(|p| p.0 > *t).unwrap();
                assert_eq!(s.path[after - 1].1, s.path[after].1, "{step:?} moves at {t}");
            }
            assert!(s.parts.iter().all(|(from, to, _)| from < to && to + 200 <= s.long), "{step:?}");
        }
    }
}
