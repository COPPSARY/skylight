//! The themes to choose from.

use super::*;

impl Settings {
    pub(super) fn draw_themes(
        &self,
        ui: &Ui,
        c: &Canvas,
        active_preset: Option<usize>,
        active_custom: Option<&str>,
        custom: &[CustomTile],
        y: f32,
    ) -> Result<()> {
        for (n, p) in PRESETS.iter().enumerate() {
            let area = theme_tile_area(y, n);
            let (x, top) = (area.0, area.1);
            let sample = p.kit.and_then(|k| self.samples[k as usize].as_ref()).or(self.sky.as_ref());
            if p.tree {
                c.within((x + 1.0, top + 1.0, TILE.0 - 2.0, area.3 - 2.0), |c| winter(c, (x, top)))?;
            } else if p.ribbon {
                // Its own colour, with the pattern in white.
                let (r, g, b) = rgb(p.line);
                c.card(area, 10.0, &c.color((r * 0.75, g * 0.75, b * 0.75), 1.0)?);
                c.within((x + 3.0, top + 3.0, TILE.0 - 6.0, area.3 - 6.0), |c| ribbon::pattern(c, area, 17.0, (1.0, 1.0, 1.0)))?;
            } else if p.angel {
                c.card(area, 10.0, &c.color((1.0, 1.0, 1.0), 1.0)?);
                c.within((x + 3.0, top + 3.0, TILE.0 - 6.0, area.3 - 6.0), |c| angel::word(c, (area.0 + area.2 / 2.0, area.1 + 17.0), area.2 * 0.55, rgb(p.line)))?;
            } else if let Some((pixels, side)) = sample {
                ui.gpu.rounded(c.dc, pixels, *side, (x + TILE.0 / 2.0, top + area.3 / 2.0), TILE.0, 0.0)?;
            }
            // Smaller for Angel, to have room for the word and the wings.
            let body = if p.angel {
                (x + 20.0, top + 34.0, TILE.0 - 40.0, 24.0)
            } else {
                (x + 13.0, top + 20.0, TILE.0 - 26.0, 27.0)
            };
            let alpha = if p.back == Back::Solid { 1.0 } else { (p.cover as f32 / 100.0 + 0.12).min(1.0) };
            if p.kit.is_some() {
                let (fill, line) = match p.corner() {
                    Corner::Slash => (&icons::SLASH, &icons::SLASH_LINE),
                    Corner::Backslash => (&icons::BACKSLASH, &icons::BACKSLASH_LINE),
                    Corner::Sharp => (&icons::SHARP, &icons::SHARP_LINE),
                    Corner::Hex => (&icons::HEX, &icons::HEX_LINE),
                    Corner::Bracket => (&icons::BRACKET, &icons::BRACKET_LINE),
                    _ => (&icons::CUT, &icons::CUT_LINE),
                };
                let middle = (x + TILE.0 / 2.0, top + 34.0);
                tinted(c, fill, middle, 72.0, rgb(p.tint), 0.85)?;
                tinted(c, line, middle, 72.0, rgb(p.line), 1.0)?;
            } else {
                c.pill(body, &c.color(rgb(p.tint), alpha)?);
                if p.back != Back::Solid {
                    c.frame((body.0 + 0.5, body.1 + 0.5, body.2 - 1.0, body.3 - 1.0), body.3 / 2.0, 1.0, &c.white(0.5)?);
                }
            }
            if p.tree {
                snowed_in(c, (x, top), body, rgb(p.line))?;
            }
            if p.angel {
                c.frame(body, body.3 / 2.0, 2.0, &c.color(rgb(p.line), 1.0)?);
                for (x, way) in [(body.0, -1.0), (body.0 + body.2, 1.0)] {
                    angel::wing(c, (x, body.1 - 3.0), way, 0.26, rgb(p.line))?;
                }
            }
            if p.ribbon {
                c.frame(body, body.3 / 2.0, 2.0, &c.color(rgb(p.line), 1.0)?);
                ribbon::pattern(c, (body.0 + 18.0, body.1 + 2.0, body.2 - 30.0, body.3 - 4.0), 11.0, rgb(p.line))?;
                ribbon::bow(c, (body.0 + 10.0, body.1 + 3.0), 30.0, rgb(p.line))?;
            }
            if p.back == Back::Picture && p.kit.is_none() {
                tinted(c, &icons::PHOTO, (x + TILE.0 / 2.0, top + 33.5), 18.0, (1.0, 1.0, 1.0), 1.0)?;
            }
            let on = active_custom.is_none() && active_preset == Some(n);
            let edge = if on { c.color(BLUE, 1.0)? } else { c.white(0.12)? };
            c.frame(area, 10.0, if on { 2.4 } else { 1.0 }, &edge);
            let label = (x, top + TILE.1 - 21.0, TILE.0, 18.0);
            c.text.draw(c.dc, tr(p.name), style(12.5, if on { 640.0 } else { 520.0 }, Align::Center), label, &c.white(if on { 1.0 } else { 0.7 })?)?;
        }

        // User-created custom theme tiles, always before the special Custom tile.
        for (idx, ct) in custom.iter().enumerate() {
            let n = PRESETS.len() + idx;
            let area = theme_tile_area(y, n);
            let (x, top) = (area.0, area.1);
            let thumb = self
                .custom_thumbs
                .get(&ct.id)
                .map(|(_, _, sample)| sample)
                .or(self.sky.as_ref());
            if let Some((pixels, side)) = thumb {
                c.within(area, |c| {
                    ui.gpu.rounded(c.dc, pixels, *side, (x + TILE.0 / 2.0, top + area.3 / 2.0), TILE.0, 0.0)
                })?;
            } else {
                c.card(area, 10.0, &c.color(rgb(ct.tint), 1.0)?);
            }
            let body = (x + 13.0, top + 20.0, TILE.0 - 26.0, 27.0);
            self.draw_custom_badge(
                c,
                area,
                body,
                ct.back,
                ct.tint,
                ct.cover,
                ct.line,
                ct.pen,
                ct.corner,
                ct.snow,
                ct.tree,
                ct.ribbon,
                ct.angel,
                ct.has_image,
            )?;
            let on = active_custom == Some(ct.id.as_str());
            let edge = if on { c.color(BLUE, 1.0)? } else { c.white(0.12)? };
            c.frame(area, 10.0, if on { 2.4 } else { 1.0 }, &edge);

            // Top-right red delete icon (user-created themes only).
            let del = delete_icon_area(area);
            let hover_del = self.spot().is_some_and(|at| inside(del, at));
            let del_bg = if hover_del { RED_600 } else { (0.08, 0.08, 0.1) };
            c.disc((del.0 + del.2 / 2.0, del.1 + del.3 / 2.0), del.2 / 2.0, &c.color(del_bg, if hover_del { 0.95 } else { 0.72 })?);
            let trash_color = if hover_del { (1.0, 1.0, 1.0) } else { RED_400 };
            tinted(c, &icons::TRASH, (del.0 + del.2 / 2.0, del.1 + del.3 / 2.0), 13.0, trash_color, 1.0)?;

            let label = (x, top + TILE.1 - 21.0, TILE.0, 18.0);
            c.text.draw(c.dc, &ct.name, style(12.5, if on { 640.0 } else { 520.0 }, Align::Center), label, &c.white(if on { 1.0 } else { 0.7 })?)?;
        }

        // Special Custom tile — ALWAYS LAST.
        let last = PRESETS.len() + custom.len();
        let area = theme_tile_area(y, last);
        let over = self.spot().is_some_and(|at| inside((area.0, area.1, area.2, TILE.1), at));
        c.card(area, 10.0, &c.white(if over { 0.14 } else { 0.08 })?);
        c.frame(area, 10.0, 1.2, &c.white(if over { 0.35 } else { 0.18 })?);
        tinted(c, &icons::PLUS, (area.0 + area.2 / 2.0, area.1 + area.3 / 2.0), 22.0, (1.0, 1.0, 1.0), if over { 1.0 } else { 0.75 })?;
        let label = (area.0, area.1 + TILE.1 - 21.0, TILE.0, 18.0);
        c.text.draw(c.dc, tr("Custom"), style(12.5, 580.0, Align::Center), label, &c.white(if over { 1.0 } else { 0.8 })?)?;
        Ok(())
    }
}

/// Top-left area of tile `index` inside `Item::Themes` starting at `y`.
pub(super) fn theme_tile_area(y: f32, index: usize) -> Area {
    let x = X + INSET + (index % TILES) as f32 * (TILE.0 + 12.0);
    let top = y + INSET + (index / TILES) as f32 * (TILE.1 + 10.0);
    (x, top, TILE.0, TILE.1 - 24.0)
}

/// Hitbox for the top-right delete icon on a user-created custom theme tile.
pub(super) fn delete_icon_area(tile: Area) -> Area {
    let s = 22.0;
    (tile.0 + tile.2 - s - 3.0, tile.1 + 3.0, s, s)
}

/// What is behind the sample of the Christmas theme: hills at night.
pub(super) fn winter(c: &Canvas, (x, top): (f32, f32)) -> Result<()> {
    let middle = (x + TILE.0 / 2.0, top + 34.0);
    c.card((x + 1.0, top + 1.0, TILE.0 - 2.0, TILE.1 - 26.0), 9.0, &c.color((0.09, 0.15, 0.33), 1.0)?);
    tinted(c, &icons::HILL_BACK, middle, TILE.0, (0.45, 0.57, 0.8), 1.0)?;
    for (across, down, side) in [(8.0, 22.0, 1.0), (30.0, 14.5, 0.8), (52.0, 16.0, 1.1), (74.0, 14.0, 0.8), (91.0, 24.0, 1.1), (6.0, 38.0, 0.8), (92.0, 41.0, 0.9)] {
        c.disc((x + across, top + down), side, &c.white(0.85)?);
    }
    // A string of lights in two bows.
    let half = TILE.0 / 2.0;
    let string = |i: usize| {
        let bow = (i % 12) as f32 / 12.0;
        (x + i as f32 / 12.0 * half, top + 2.5 + 20.0 * bow * (1.0 - bow))
    };
    let wire = c.color((0.05, 0.3, 0.17), 1.0)?;
    for i in 0..24 {
        c.line(string(i), string(i + 1), 1.0, &wire)?;
    }
    for (n, i) in [2, 4, 6, 8, 10, 14, 16, 18, 20, 22].into_iter().enumerate() {
        let (at, ink) = (string(i), tree::INKS[n % tree::INKS.len()]);
        c.disc((at.0, at.1 + 1.6), 3.4, &c.color(ink, 0.22)?);
        c.disc((at.0, at.1 + 1.6), 1.7, &c.color(ink, 1.0)?);
    }
    Ok(())
}

/// Snow in that sample's island, and trees in front of it.
pub(super) fn snowed_in(c: &Canvas, (x, top): (f32, f32), body: (f32, f32, f32, f32), line: Rgb) -> Result<()> {
    let snow = c.color((0.95, 0.97, 1.0), 1.0)?;
    c.within((body.0, body.1 + body.3 - 5.0, body.2, 5.0), |c| {
        c.pill(body, &snow);
        Ok(())
    })?;
    c.frame((body.0 + 0.5, body.1 + 0.5, body.2 - 1.0, body.3 - 1.0), body.3 / 2.0, 1.0, &c.color(line, 1.0)?);
    for (across, down, side) in [(15.0, 9.0, 1.1), (25.0, 16.0, 0.9), (34.0, 7.0, 1.3), (43.0, 14.0, 1.0), (52.0, 8.0, 0.9), (60.0, 15.0, 1.2)] {
        c.disc((body.0 + across, body.1 + down), side, &c.white(0.9)?);
    }
    tinted(c, &icons::HILL, (x + TILE.0 / 2.0, top + 34.0), TILE.0, (0.95, 0.97, 1.0), 1.0)?;
    tree::plant(c, (x + TILE.0 - 30.0, top + 63.0), 18.0, false)?;
    tree::plant(c, (x + TILE.0 - 16.0, top + 62.0), 26.0, false)?;
    let (ground, size) = ((x + 19.0, top + 63.0), 37.0);
    tree::plant(c, ground, size, true)?;
    for (i, at) in [(12.6, 7.0), (10.2, 9.3), (14.6, 13.6), (9.2, 13.2), (7.2, 18.4), (12.0, 17.6), (16.6, 18.4)].into_iter().enumerate() {
        let on = (ground.0 + (at.0 - 12.0) * size / 24.0, ground.1 + (at.1 - 24.0) * size / 24.0);
        c.disc(on, 1.2, &c.color(tree::INKS[(i + 1) % tree::INKS.len()], 1.0)?);
    }
    Ok(())
}
