//! The studio for themes of one's own: its rows, its preview and its question.

use super::*;

impl Settings {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_custom_badge(
        &self,
        c: &Canvas,
        tile: Area,
        body: Area,
        back: Back,
        tint: [u8; 3],
        cover: u32,
        line: [u8; 3],
        pen: u32,
        corner: Corner,
        snow: bool,
        tree: bool,
        ribbon: bool,
        angel: bool,
        has_image: bool,
    ) -> Result<()> {
        let alpha = if back == Back::Solid { 1.0 } else { (cover as f32 / 100.0 + 0.12).min(1.0) };
        let mid = (body.0 + body.2 / 2.0, body.1 + body.3 / 2.0);
        match corner {
            Corner::Round => {
                c.pill(body, &c.color(rgb(tint), alpha)?);
                c.frame(body, body.3 / 2.0, (pen as f32).clamp(1.0, 2.5), &c.color(rgb(line), 0.9)?);
            }
            Corner::Cut | Corner::Slash | Corner::Backslash | Corner::Sharp | Corner::Hex | Corner::Bracket => {
                let (fill, stroke) = match corner {
                    Corner::Cut => (&icons::CUT, &icons::CUT_LINE),
                    Corner::Slash => (&icons::SLASH, &icons::SLASH_LINE),
                    Corner::Backslash => (&icons::BACKSLASH, &icons::BACKSLASH_LINE),
                    Corner::Hex => (&icons::HEX, &icons::HEX_LINE),
                    Corner::Bracket => (&icons::BRACKET, &icons::BRACKET_LINE),
                    _ => (&icons::SHARP, &icons::SHARP_LINE),
                };
                tinted(c, fill, mid, body.2 + 8.0, rgb(tint), alpha)?;
                tinted(c, stroke, mid, body.2 + 8.0, rgb(line), 0.95)?;
            }
        }
        if tree {
            snowed_in(c, (tile.0, tile.1), body, rgb(line))?;
        } else if snow {
            for (dx, dy, r) in [(16.0_f32, 9.0_f32, 1.0_f32), (29.0, 15.0, 0.9), (44.0, 8.0, 1.1), (56.0, 16.0, 0.9)] {
                c.disc((body.0 + dx.min(body.2 - 8.0), body.1 + dy.min(body.3 - 4.0)), r, &c.white(0.85)?);
            }
        }
        if ribbon {
            ribbon::bow(c, (body.0 + 10.0, body.1 + 3.0), 22.0, rgb(line))?;
        }
        if angel {
            for (wx, way) in [(body.0, -1.0), (body.0 + body.2, 1.0)] {
                angel::wing(c, (wx, body.1 - 2.0), way, 0.2, rgb(line))?;
            }
        }
        if back == Back::Picture && !has_image {
            tinted(c, &icons::PHOTO, mid, 16.0, (1.0, 1.0, 1.0), 0.9)?;
        }
        Ok(())
    }

    pub(super) fn draw_studio_bar(&self, c: &Canvas, back: Page, action: Option<&(&'static str, Pick)>, y: f32) -> Result<()> {
        let back_area = (X + 6.0, y + 7.0, 82.0, 30.0);
        let over_back = self.spot().is_some_and(|at| inside(back_area, at));
        let ink = if over_back { 1.0 } else { 0.72 };
        icon(c, &icons::BACK, (back_area.0 + 10.0, back_area.1 + 15.0), 15.0, ink)?;
        let back_label = match back {
            Page::Studio => tr("Library"),
            Page::Plugins => tr("Plugins"),
            _ => tr("Themes"),
        };
        c.text.draw(c.dc, back_label, style(13.5, 560.0, Align::Left), (back_area.0 + 22.0, back_area.1, 60.0, 30.0), &c.white(ink)?)?;
        if let Some((label, _)) = action {
            let w = wide(label);
            let area = (X + W - INSET - w, y + 6.0, w, 32.0);
            let over = self.spot().is_some_and(|at| inside(area, at));
            c.pill(area, &c.color(if over { (0.2, 0.61, 1.0) } else { BLUE }, 1.0)?);
            c.text.draw(c.dc, label, style(13.5, 620.0, Align::Center), area, &c.white(1.0)?)?;
        }
        Ok(())
    }

    pub(super) fn draw_custom_row(&self, ui: &Ui, c: &Canvas, theme: &CustomTheme, active: bool, y: f32) -> Result<()> {
        let thumb_area = (X + INSET, y + 10.0, 74.0, 52.0);
        let thumb = self
            .custom_thumbs
            .get(&theme.id)
            .map(|(_, _, sample)| sample)
            .or(self.sky.as_ref());
        if let Some((pixels, side)) = thumb {
            c.within(thumb_area, |c| {
                ui.gpu.rounded(c.dc, pixels, *side, (thumb_area.0 + thumb_area.2 / 2.0, thumb_area.1 + thumb_area.3 / 2.0), thumb_area.2, 8.0)
            })?;
        } else {
            c.card(thumb_area, 8.0, &c.color(rgb(theme.tint), 1.0)?);
        }
        let body = (thumb_area.0 + 9.0, thumb_area.1 + 14.0, thumb_area.2 - 18.0, 24.0);
        self.draw_custom_badge(
            c,
            thumb_area,
            body,
            theme.back,
            theme.tint,
            theme.cover,
            theme.line,
            theme.pen,
            theme.corner,
            theme.snow,
            theme.tree,
            theme.ribbon,
            theme.angel,
            theme.image.is_some(),
        )?;
        c.frame(thumb_area, 8.0, if active { 2.0 } else { 1.0 }, &if active { c.color(BLUE, 1.0)? } else { c.white(0.15)? });

        let text_x = thumb_area.0 + thumb_area.2 + 14.0;
        let sub = if active { format!("{} \u{b7} {}", theme.summary(), tr("Active")) } else { theme.summary() };
        c.text.draw(c.dc, &theme.name, style(14.5, 620.0, Align::Left), (text_x, y + 14.0, 190.0, 22.0), &c.white(1.0)?)?;
        c.text.draw(c.dc, &sub, style(12.0, 480.0, Align::Left), (text_x, y + 36.0, 190.0, 18.0), &c.white(if active { 0.78 } else { 0.52 })?)?;

        for (area, _, label, is_delete) in custom_row_buttons(theme, active, y) {
            let over = self.spot().is_some_and(|at| inside(area, at));
            if is_delete {
                c.card(area, 7.0, &c.color(if over { RED_600 } else { RED_400 }, if over { 0.95 } else { 0.18 })?);
                tinted(c, &icons::TRASH, (area.0 + area.2 / 2.0, area.1 + area.3 / 2.0), 14.0, if over { (1.0, 1.0, 1.0) } else { RED_400 }, 1.0)?;
            } else {
                let bg = if label == "Apply" {
                    c.color(if over { (0.2, 0.61, 1.0) } else { BLUE }, 0.92)?
                } else {
                    c.white(if over { 0.2 } else { 0.11 })?
                };
                c.card(area, 7.0, &bg);
                c.text.draw(c.dc, tr(label), style(12.0, 580.0, Align::Center), area, &c.white(1.0)?)?;
            }
        }
        Ok(())
    }

    pub(super) fn draw_preview(&self, ui: &Ui, c: &Canvas, theme: &CustomTheme, y: f32) -> Result<()> {
        let box_area = (X + INSET, y + 12.0, W - INSET * 2.0, PREVIEW_H - 24.0);
        let bg = self
            .custom_thumbs
            .get("__draft__")
            .or_else(|| self.custom_thumbs.get(&theme.id))
            .map(|(_, _, sample)| sample)
            .or(self.sky.as_ref());
        // Always clip strictly to box_area so large imported images never overflow
        // into the Save button, header, or controls below.
        c.within(box_area, |c| {
            if let Some((pixels, side)) = bg.filter(|_| theme.back != Back::Solid) {
                let size = box_area.2.max(box_area.3);
                ui.gpu.rounded(
                    c.dc,
                    pixels,
                    *side,
                    (box_area.0 + box_area.2 / 2.0, box_area.1 + box_area.3 / 2.0),
                    size,
                    0.0,
                )?;
            } else {
                c.card(box_area, 12.0, &c.color((0.08, 0.09, 0.12), 1.0)?);
            }

            let body_w = 248.0;
            let body_h = 60.0;
            let body = (
                box_area.0 + (box_area.2 - body_w) / 2.0,
                box_area.1 + (box_area.3 - body_h) / 2.0,
                body_w,
                body_h,
            );
            let alpha = if theme.back == Back::Solid { 1.0 } else { (theme.cover as f32 / 100.0 + 0.12).min(1.0) };
            let radius = (theme.round as f32).min(body_h / 2.0);
            match theme.corner {
                Corner::Round => {
                    c.card(body, radius, &c.color(rgb(theme.tint), alpha)?);
                    c.frame(body, radius, theme.pen as f32, &c.color(rgb(theme.line), theme.edge as f32 / 100.0)?);
                }
                Corner::Cut | Corner::Slash | Corner::Backslash | Corner::Sharp | Corner::Hex | Corner::Bracket => {
                    let (fill, stroke) = match theme.corner {
                        Corner::Cut => (&icons::CUT, &icons::CUT_LINE),
                        Corner::Slash => (&icons::SLASH, &icons::SLASH_LINE),
                        Corner::Backslash => (&icons::BACKSLASH, &icons::BACKSLASH_LINE),
                        Corner::Hex => (&icons::HEX, &icons::HEX_LINE),
                        Corner::Bracket => (&icons::BRACKET, &icons::BRACKET_LINE),
                        _ => (&icons::SHARP, &icons::SHARP_LINE),
                    };
                    let mid = (body.0 + body.2 / 2.0, body.1 + body.3 / 2.0);
                    tinted(c, fill, mid, body.2 + 28.0, rgb(theme.tint), alpha)?;
                    tinted(c, stroke, mid, body.2 + 28.0, rgb(theme.line), (theme.edge as f32 / 100.0).max(0.25))?;
                }
            }
            if theme.snow {
                for (dx, dy, r) in [(32.0, 14.0, 1.5), (70.0, 24.0, 1.2), (118.0, 12.0, 1.6), (170.0, 20.0, 1.3), (212.0, 15.0, 1.4)] {
                    c.disc((body.0 + dx, body.1 + dy), r, &c.white(0.85)?);
                }
            }
            if theme.tree {
                tree::plant(c, (body.0 + 36.0, body.1 + body.3 - 6.0), 22.0, true)?;
                tree::plant(c, (body.0 + body.2 - 36.0, body.1 + body.3 - 6.0), 18.0, false)?;
            }
            if theme.ribbon {
                ribbon::bow(c, (body.0 + 18.0, body.1 + 8.0), 34.0, rgb(theme.line))?;
            }
            if theme.angel {
                for (wx, way) in [(body.0, -1.0), (body.0 + body.2, 1.0)] {
                    angel::wing(c, (wx, body.1 + 2.0), way, 0.34, rgb(theme.line))?;
                }
            }
            let ink = if theme.back == Back::Solid && theme.tint == theme::PAPER {
                (0.17, 0.09, 0.11)
            } else {
                (1.0, 1.0, 1.0)
            };
            c.text.draw(c.dc, &theme.name, style(14.5, 640.0, Align::Center), body, &c.color(ink, 0.95)?)?;
            Ok(())
        })?;
        c.frame(box_area, 12.0, 1.0, &c.white(0.14)?);
        Ok(())
    }

    pub(super) fn draw_rename_field(&self, c: &Canvas, target: &Named, name: &str, y: f32) -> Result<()> {
        let editing = self.rename_edit.as_ref().filter(|(t, _)| t == target);
        let shown = editing.map_or(name, |(_, s)| s.as_str());
        self.draw_input(c, (X + INSET, y + 10.0, W - INSET * 2.0 - 96.0, 34.0), shown, editing.is_some())?;

        let btn = (X + W - INSET - 84.0, y + 12.0, 84.0, 30.0);
        let over = self.spot().is_some_and(|at| inside(btn, at));
        c.card(btn, 8.0, &if editing.is_some() { c.color(BLUE, 0.9)? } else { c.white(if over { 0.2 } else { 0.12 })? });
        c.text.draw(c.dc, if editing.is_some() { tr("Editing") } else { tr("Rename") }, style(13.0, 580.0, Align::Center), btn, &c.white(1.0)?)
    }

    /// A field with text in it, with a caret behind that while it is typed.
    pub(super) fn draw_input(&self, c: &Canvas, field: Area, shown: &str, editing: bool) -> Result<()> {
        let field_bg = if editing { (0.06, 0.07, 0.1) } else { (0.09, 0.09, 0.11) };
        c.card(field, 8.0, &c.color(field_bg, 1.0)?);
        let border = if editing { c.color(BLUE, 0.95)? } else { c.white(0.16)? };
        c.frame(field, 8.0, if editing { 1.6 } else { 1.0 }, &border);

        let text_x = field.0 + 10.0;
        let text_style = style(14.0, 520.0, Align::Left);
        let text_w = c.text.width(shown, text_style).unwrap_or(0.0).min(field.2 - 22.0);
        if editing && self.rename_all_selected && !shown.is_empty() {
            c.card((text_x - 2.0, field.1 + 7.0, text_w + 4.0, 20.0), 4.0, &c.color(BLUE, 0.42)?);
        }
        c.text.draw(c.dc, shown, text_style, (text_x, field.1, field.2 - 20.0, field.3), &c.white(1.0)?)?;
        if editing {
            // Visible caret at the end of the editable text.
            let cx = (text_x + text_w + 2.0).min(field.0 + field.2 - 8.0);
            c.card((cx, field.1 + 8.0, 1.8, 18.0), 0.9, &c.color((1.0, 1.0, 1.0), 0.95)?);
        }
        Ok(())
    }

    pub(super) fn draw_delete_modal(&self, c: &Canvas) -> Result<()> {
        // Backdrop dims the underlying settings UI.
        c.card((0.0, 0.0, SIZE.0, SIZE.1), 0.0, &c.color((0.0, 0.0, 0.0), 0.58)?);
        let (card, cancel, delete) = modal_layout();
        c.card((card.0, card.1 + 6.0, card.2, card.3), 18.0, &c.color((0.0, 0.0, 0.0), 0.4)?);
        c.card(card, 16.0, &c.color((0.145, 0.145, 0.16), 1.0)?);
        c.frame(card, 16.0, 1.0, &c.white(0.14)?);

        // 1. Centered trash-can icon at the top.
        let cx = card.0 + card.2 / 2.0;
        let icon_y = card.1 + 42.0;
        c.disc((cx, icon_y), 22.0, &c.color(RED_400, 0.16)?);
        tinted(c, &icons::TRASH, (cx, icon_y), 22.0, RED_400, 1.0)?;

        // 2. Centered heading.
        c.text.draw(
            c.dc,
            tr("Are you sure you want to delete this theme?"),
            style(15.5, 680.0, Align::Center),
            (card.0 + 18.0, card.1 + 78.0, card.2 - 36.0, 30.0),
            &c.white(1.0)?,
        )?;

        // 3. Centered warning.
        c.text.draw(
            c.dc,
            tr("This action cannot be undone."),
            style(13.0, 460.0, Align::Center),
            (card.0 + 18.0, card.1 + 114.0, card.2 - 36.0, 24.0),
            &c.white(0.65)?,
        )?;

        // 4. Centered horizontal row: Cancel (neutral) | Delete (red).
        let over_cancel = self.at.is_some_and(|at| inside(cancel, at));
        c.card(cancel, 9.0, &c.white(if over_cancel { 0.22 } else { 0.13 })?);
        c.text.draw(c.dc, tr("Cancel"), style(13.5, 600.0, Align::Center), cancel, &c.white(1.0)?)?;

        let over_delete = self.at.is_some_and(|at| inside(delete, at));
        c.card(delete, 9.0, &c.color(if over_delete { (0.93, 0.2, 0.2) } else { RED_600 }, 1.0)?);
        c.text.draw(c.dc, tr("Delete"), style(13.5, 620.0, Align::Center), delete, &c.white(1.0)?)?;
        Ok(())
    }
}

/// Centered delete confirmation modal card and its Cancel / Delete buttons.
pub(super) fn modal_layout() -> (Area, Area, Area) {
    let card = ((SIZE.0 - MODAL.0) / 2.0, (SIZE.1 - MODAL.1) / 2.0, MODAL.0, MODAL.1);
    let btn_w = 112.0;
    let btn_h = 36.0;
    let gap = 14.0;
    let row_x = card.0 + (card.2 - (btn_w * 2.0 + gap)) / 2.0;
    let row_y = card.1 + card.3 - 52.0;
    let cancel = (row_x, row_y, btn_w, btn_h);
    let delete = (row_x + btn_w + gap, row_y, btn_w, btn_h);
    (card, cancel, delete)
}

/// Action buttons inside a `CustomRow` item starting at `y`.
pub(super) fn custom_row_buttons(theme: &CustomTheme, active: bool, y: f32) -> Vec<(Area, Pick, &'static str, bool)> {
    let h = 28.0;
    let by = y + (CUSTOM_ROW_H - h) / 2.0;
    let mut right = X + W - INSET;
    let mut out = vec![];
    // Trash delete icon button (red).
    let del = (right - 30.0, by, 30.0, h);
    out.push((del, Pick::AskDeleteCustom(theme.id.clone(), theme.name.clone()), "", true));
    right -= 38.0;
    for (label, pick) in [
        ("Copy", Pick::DuplicateCustom(theme.id.clone())),
        ("Rename", Pick::RenameCustom(theme.id.clone())),
        ("Edit", Pick::EditCustom(theme.id.clone())),
    ] {
        let w = units(tr(label)) * 7.2 + 20.0;
        let area = (right - w, by, w, h);
        out.push((area, pick, label, false));
        right -= w + 6.0;
    }
    if !active {
        let label = "Apply";
        let w = units(tr(label)) * 7.2 + 22.0;
        let area = (right - w, by, w, h);
        out.push((area, Pick::CustomTheme(theme.id.clone()), label, false));
    }
    out
}
