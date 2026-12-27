//! Text the user writes on the island. The caret stays at the end.

use super::parts::{icon, tinted};
use crate::render::icons;
use crate::render::text::{style, Align, Style, Text};
use crate::ui::Canvas;
use windows::core::Result;

pub const FIELD: f32 = 36.0;
/// Longest text taken, in characters.
const MOST: usize = 4000;
const LINE: Style = style(14.0, 480.0, Align::Left);

#[derive(Debug, PartialEq)]
pub enum Key {
    Changed,
    Send,
    Leave,
    Paste,
    Nothing,
}

#[derive(Default)]
pub struct Draft {
    pub text: String,
    /// First half of a character that comes in two.
    half: Option<u16>,
}

impl Draft {
    /// Takes one unit of typed text, as Windows sends it.
    pub fn key(&mut self, unit: u16) -> Key {
        let half = self.half.take();
        match unit {
            8 => return if self.text.pop().is_some() { Key::Changed } else { Key::Nothing },
            // Ctrl+Backspace takes a word.
            127 => {
                let rest = self.text.trim_end().rfind(char::is_whitespace).map_or(0, |i| {
                    i + self.text[i..].chars().next().map_or(1, char::len_utf8)
                });
                self.text.truncate(rest);
                return Key::Changed;
            }
            13 => return Key::Send,
            22 => return Key::Paste,
            27 => return Key::Leave,
            0xd800..=0xdbff => {
                self.half = Some(unit);
                return Key::Nothing;
            }
            _ => {}
        }
        let units = [half, Some(unit)];
        let typed = char::decode_utf16(units.into_iter().flatten()).filter_map(|c| c.ok());
        self.put(&typed.collect::<String>())
    }

    pub fn put(&mut self, text: &str) -> Key {
        let room = MOST.saturating_sub(self.text.chars().count());
        let text = text.replace("\r\n", "\n");
        let before = self.text.len();
        self.text.extend(text.chars().filter(|c| !c.is_control() || *c == '\n').take(room));
        if self.text.len() > before { Key::Changed } else { Key::Nothing }
    }

    pub fn take(&mut self) -> String {
        self.half = None;
        std::mem::take(&mut self.text).trim().into()
    }

    pub fn empty(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// The end of `text` that fits on one line.
fn end(text: &Text, all: &str, room: f32) -> Result<String> {
    let line: Vec<char> = all.chars().map(|c| if c == '\n' { ' ' } else { c }).collect();
    // Never more than this fits, so long texts cost no more to measure.
    let line = &line[line.len().saturating_sub(160)..];
    let (mut from, mut to) = (0, line.len());
    while from < to {
        let half = (from + to) / 2;
        let part: String = line[half..].iter().collect();
        if text.width(&part, LINE)? <= room { to = half } else { from = half + 1 }
    }
    Ok(line[from..].iter().collect())
}

/// Draws the field alone. What is written keeps this far from its two ends.
fn field(c: &Canvas, draft: &Draft, typing: bool, hint: &str, (x, y, wide): (f32, f32, f32), ends: (f32, f32)) -> Result<()> {
    c.pill((x, y, wide, FIELD), &c.white(if typing { 0.16 } else { 0.1 })?);
    let (left, room) = (x + ends.0, wide - ends.0 - ends.1);
    let shown = end(c.text, &draft.text, room)?;
    if draft.text.is_empty() {
        c.text.draw(c.dc, hint, LINE, (left + if typing { 5.0 } else { 0.0 }, y, room, FIELD), &c.white(0.45)?)?;
    } else {
        c.text.draw(c.dc, &shown, LINE, (left, y, room + 8.0, FIELD), &c.white(0.95)?)?;
    }
    if typing {
        // Spaces at the end count for the caret, though not for the width.
        let tail = shown.len() - shown.trim_end().len();
        let at = left + c.text.width(&shown, LINE)? + tail as f32 * 3.6 + 1.5;
        c.line((at, y + 10.0), (at, y + FIELD - 10.0), 1.6, &c.white(0.9)?)?;
    }
    Ok(())
}

/// Draws the field with its round button. `ready` lights the button.
pub fn draw(c: &Canvas, draft: &Draft, typing: bool, hint: &str, ready: bool, (x, y, w): (f32, f32, f32)) -> Result<()> {
    field(c, draft, typing, hint, (x, y, w - FIELD - 8.0), (15.0, 17.0))?;
    let at = (x + w - FIELD / 2.0, y + FIELD / 2.0);
    c.disc(at, FIELD / 2.0, &c.white(if ready { 0.95 } else { 0.1 })?);
    tinted(c, &icons::SEND, at, 19.0, if ready { crate::theme::inverse() } else { crate::theme::ink() }, if ready { 1.0 } else { 0.4 })
}

/// Draws a field to search with, and a cross to empty it.
pub fn search(c: &Canvas, draft: &Draft, typing: bool, hint: &str, (x, y, w): (f32, f32, f32)) -> Result<()> {
    field(c, draft, typing, hint, (x, y, w), (37.0, 38.0))?;
    icon(c, &icons::SEARCH, (x + 21.0, y + FIELD / 2.0), 17.0, 0.5)?;
    if draft.text.is_empty() { Ok(()) } else { icon(c, &icons::CROSS, (x + w - FIELD / 2.0, y + FIELD / 2.0), 14.0, 0.55) }
}

/// True when `px` is on the button rather than the text.
pub fn on_button(px: f32, (x, w): (f32, f32)) -> bool {
    px > x + w - FIELD - 4.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Draft {
        let mut d = Draft::default();
        text.encode_utf16().for_each(|u| { d.key(u); });
        d
    }

    #[test]
    fn typing_builds_text_in_any_script() {
        assert_eq!(typed("Yes, \u{1794}\u{17b6}\u{1791} \u{1f642}").text, "Yes, \u{1794}\u{17b6}\u{1791} \u{1f642}");
        // Half a character is never kept.
        let mut d = Draft::default();
        d.key(0xd83d);
        d.key(b'a' as u16);
        assert_eq!(d.text, "a");
    }

    #[test]
    fn erasing_takes_a_letter_or_a_word() {
        let mut d = typed("one two three");
        assert_eq!((d.key(8), d.text.as_str()), (Key::Changed, "one two thre"));
        d.key(127);
        assert_eq!(d.text, "one two ");
        d.key(127);
        d.key(127);
        assert_eq!(d.key(8), Key::Nothing);
        assert_eq!(d.text, "");
    }

    #[test]
    fn keys_that_are_not_text_do_not_write() {
        let mut d = typed("a");
        assert_eq!([d.key(13), d.key(27), d.key(22), d.key(1)], [Key::Send, Key::Leave, Key::Paste, Key::Nothing]);
        assert_eq!(d.text, "a");
        d.put(&"x".repeat(MOST * 2));
        assert_eq!(d.text.chars().count(), MOST);
        assert_eq!((typed("  ok ").take().as_str(), typed(" ").empty()), ("ok", true));
    }
}
