//! Draws the rows and controls of a page.

use super::*;

impl Settings {
    pub(super) fn draw_tabs(&self, c: &Canvas) -> Result<()> {
        let areas = tab_areas(self.page);
        let (Some(first), Some(last)) = (areas.first(), areas.last()) else { return Ok(()) };
        c.card((first.0, first.1, last.0 + last.2 - first.0, first.3), 14.0, &c.white(0.09)?);
        for (area, (page, name)) in areas.iter().zip(tabs(self.page)) {
            let here = *page == self.marked().1;
            let over = self.at.is_some_and(|at| inside(*area, at));
            let ink = c.white(if here { 1.0 } else if over { 0.85 } else { 0.65 })?;
            c.text.draw(c.dc, tr(name), style(13.5, 580.0, Align::Center), *area, &ink)?;
        }
        Ok(())
    }

    pub(super) fn draw_close(&self, c: &Canvas) -> Result<()> {
        let over = self.at.is_some_and(|at| inside(CLOSE, at));
        let (x, y) = (CLOSE.0 + CLOSE.2 / 2.0, CLOSE.1 + CLOSE.3 / 2.0);
        c.disc((x, y), CLOSE.2 / 2.0, &c.white(if over { 0.2 } else { 0.1 })?);
        icon(c, &icons::CROSS, (x, y), 15.0, if over { 1.0 } else { 0.7 })
    }

    pub(super) fn draw_side(&self, c: &Canvas) -> Result<()> {
        c.card((SIDE - 1.0, 24.0, 1.0, SIZE.1 - 48.0), 0.0, &c.white(0.08)?);
        c.card((18.0, 20.0, 25.0, 25.0), 6.5, &c.color(SKY, 1.0)?);
        icon(c, &icons::LOGO, (30.5, 32.5), 18.0, 1.0)?;
        c.text.draw(c.dc, "Skylight", style(16.0, 680.0, Align::Left), (52.0, 19.0, SIDE - 62.0, 27.0), &c.white(0.95)?)?;
        self.draw_find(c)?;
        for (i, s) in SECTIONS.iter().enumerate() {
            let y = SIDE_Y + i as f32 * TAB;
            let over = self.at.is_some_and(|(x, at)| beside(x, at) == Some(i));
            let here = i == section(self.page) && self.page != Page::Search;
            if over && !here {
                c.card((10.0, y + 3.0, SIDE - 20.0, TAB - 6.0), 13.0, &c.white(0.06)?);
            }
            c.card((19.0, y + TAB / 2.0 - 12.0, 24.0, 24.0), 7.0, &c.color(s.tint, 1.0)?);
            icon(c, s.icon, (31.0, y + TAB / 2.0), 15.0, 1.0)?;
            c.text.draw(c.dc, tr(s.name), style(14.5, 560.0, Align::Left), (53.0, y, SIDE - 66.0, TAB), &c.white(0.95)?)?;
        }
        Ok(())
    }

    fn draw_find(&self, c: &Canvas) -> Result<()> {
        let (x, y, w, h) = FIND;
        let over = self.at.is_some_and(|at| inside(FIND, at));
        c.card(FIND, 11.0, &c.white(if self.typing || over { 0.12 } else { 0.08 })?);
        if self.typing {
            c.frame(FIND, 11.0, 1.5, &c.color(BLUE, 1.0)?);
        }
        icon(c, &icons::SEARCH, (x + 18.0, y + h / 2.0), 17.0, if self.typing { 0.95 } else { QUIET })?;
        let how = style(13.5, 520.0, Align::Left);
        let (left, room) = (x + 33.0, w - 33.0 - 30.0);
        if self.query.is_empty() {
            c.text.draw(c.dc, tr("Search"), how, (left, y, room, h), &c.white(QUIET)?)?;
            let keys = if cfg!(target_os = "macos") { "\u{2318}F" } else { "Ctrl F" };
            if !self.typing {
                return c.text.draw(c.dc, keys, style(11.5, 520.0, Align::Right), (x + w - 60.0, y, 50.0, h), &c.white(QUIET)?);
            }
        }
        // The end of a long one is what is being typed.
        let mut shown = self.query.as_str();
        while c.text.width(shown, how)? > room {
            let mut rest = shown.chars();
            rest.next();
            shown = rest.as_str();
        }
        c.text.draw(c.dc, shown, how, (left, y, room + 6.0, h), &c.white(1.0)?)?;
        if self.typing {
            // A space at the end has no width of its own.
            let end = c.text.width(shown.trim_end(), how)? + if shown.ends_with(' ') { 4.0 } else { 0.0 };
            c.card((left + end + 1.0, y + 8.5, 1.6, h - 17.0), 0.8, &c.white(0.95)?);
        }
        if self.query.is_empty() { Ok(()) } else { icon(c, &icons::CROSS, (x + w - 16.0, y + h / 2.0), 14.0, 0.7) }
    }

    pub(super) fn draw_items(&self, ui: &Ui, c: &Canvas) -> Result<()> {
        // A card behind each group first.
        let mut group: Option<Range<f32>> = None;
        let mut groups = vec![];
        for (_, item, r) in self.placed() {
            match item {
                Item::Head(_) | Item::Group(_) | Item::Hint(_) | Item::Path(_) | Item::Guide(_) => groups.extend(group.take()),
                _ => group = Some(group.map_or(r.start, |g| g.start)..r.end),
            }
        }
        groups.extend(group);
        for g in groups {
            c.card((X, g.start, W, g.end - g.start), 12.0, &c.white(0.055)?);
        }
        let mut first = true;
        for (_, item, r) in self.placed() {
            let (y, h) = (r.start, r.end - r.start);
            if matches!(item, Item::Head(_) | Item::Group(_) | Item::Hint(_) | Item::Path(_)) {
                first = true;
            } else {
                if !first {
                    c.card((X + INSET, y - 0.5, W - INSET, 1.0), 0.0, &c.white(0.07)?);
                }
                first = false;
            }
            self.draw_item(ui, c, item, y, h)?;
        }
        Ok(())
    }

    pub(super) fn label(&self, c: &Canvas, text: &str, note: &str, y: f32, h: f32, w: f32, ink: Rgb, alpha: f32) -> Result<()> {
        let top = if note.is_empty() { y } else { y + h / 2.0 - 20.0 };
        let high = if note.is_empty() { h } else { 22.0 };
        c.text.draw(c.dc, text, style(14.5, 520.0, Align::Left), (X + INSET, top, w, high), &c.color(ink, alpha)?)?;
        if note.is_empty() {
            return Ok(());
        }
        c.text.draw(c.dc, note, style(12.0, 460.0, Align::Left), (X + INSET, top + 21.0, w, 17.0), &c.white(QUIET)?)
    }

    pub(super) fn draw_item(&self, ui: &Ui, c: &Canvas, item: &Item, y: f32, h: f32) -> Result<()> {
        let white = (1.0, 1.0, 1.0);
        let right = X + W - INSET;
        let middle = y + h / 2.0;
        let over = self.held.is_none()
            && self.spot().is_some_and(|(px, py)| (X..X + W).contains(&px) && (y..y + h).contains(&py));
        match item {
            Item::Head(_) | Item::Group(_) => {
                let title = match item { Item::Group(title) => title, Item::Head(title) => *title, _ => "" };
                let area = (X + INSET, y + h - 26.0, W, 20.0);
                c.text.draw(c.dc, title, style(12.5, 600.0, Align::Left), area, &c.white(QUIET)?)
            }
            Item::Hint(text) => {
                let how = c.text.fit(text, style(12.5, 480.0, Align::Left), W - INSET * 2.0)?;
                c.text.draw(c.dc, text, how, (X + INSET, y + 9.0, W - INSET * 2.0, 18.0), &c.white(QUIET)?)
            }
            Item::Path(page) => {
                let s = &SECTIONS[section(*page)];
                let line = y + 26.0;
                c.card((X + 2.0, line - 9.0, 18.0, 18.0), 5.0, &c.color(s.tint, 1.0)?);
                icon(c, s.icon, (X + 11.0, line), 11.0, 1.0)?;
                let tab = s.tabs.iter().find(|t| t.0 == *page).map_or("", |t| tr(t.1));
                let ink = if over { 1.0 } else { 0.75 };
                let how = style(13.0, 620.0, Align::Left);
                let text = if tab == tr(s.name) { tab.into() } else { format!("{} \u{203a} {tab}", tr(s.name)) };
                c.text.draw(c.dc, &text, how, (X + 27.0, line - 11.0, W - 60.0, 22.0), &c.white(ink)?)?;
                icon(c, &icons::MORE, (X + 27.0 + c.text.width(&text, how)? + 10.0, line + 0.5), 13.0, if over { 0.9 } else { 0.4 })
            }
            Item::Row(row) => {
                let ink = if row.pick == Some(Pick::Quit) { RED } else { white };
                let room = W - INSET * 2.0 - if row.end == End::Nothing { 0.0 } else { 90.0 };
                self.label(c, &row.label, &row.note, y, h, room, ink, if row.pick.is_some() { 1.0 } else { 0.5 })?;
                match row.end {
                    End::Switch(_) => draw_switch(c, right, middle),
                    End::More => icon(c, &icons::MORE, (right - 5.0, middle), 17.0, 0.45),
                    End::Word(word) => {
                        c.text.draw(c.dc, word, style(14.0, 560.0, Align::Right), (right - 90.0, y, 90.0, h), &c.white(QUIET)?)
                    }
                    End::Nothing => Ok(()),
                }
            }
            Item::Slide { label, note, unit, at, what, .. } => {
                self.label(c, label, note, y, h, W - INSET * 2.0 - SLIDER - if note.is_empty() { 92.0 } else { 70.0 }, white, 1.0)?;
                let x = right - SLIDER;
                let value = format!("{at}{unit}");
                c.text.draw(c.dc, &value, style(13.5, 540.0, Align::Right), (x - 92.0, y, 78.0, h), &c.white(0.55)?)?;
                match what {
                    // Colours show what they lead to.
                    Slide::Hue | Slide::Rich | Slide::Light | Slide::LineHue | Slide::LineRich => {
                        let (hue, rich, _) = to_hsv(self.theme.tint);
                        let (line, ..) = to_hsv(self.theme.line);
                        const STEPS: usize = 40;
                        for n in 0..STEPS {
                            let p = (n as f32 + 0.5) / STEPS as f32;
                            let shown = match what {
                                Slide::Hue => from_hsv(p, 0.75, 0.85),
                                Slide::Rich => from_hsv(hue, p, 0.7),
                                Slide::LineHue => from_hsv(p, 0.9, 1.0),
                                Slide::LineRich => from_hsv(line, p, 1.0),
                                _ => from_hsv(hue, rich, (p * LIGHT * 1.6).min(1.0)),
                            };
                            let w = SLIDER / STEPS as f32;
                            c.card((x + n as f32 * w, middle - 4.0, w + 0.6, 8.0), 0.0, &c.color(rgb(shown), 1.0)?);
                        }
                    }
                    _ => {
                        c.pill((x, middle - TRACK / 2.0, SLIDER, TRACK), &c.white(0.2)?);
                    }
                }
                Ok(())
            }
            Item::Choice { label, note, options, at, .. } => {
                let areas = choice_areas(options, middle);
                let all: f32 = areas.iter().map(|a| a.2).sum();
                self.label(c, label, note, y, h, W - INSET * 3.0 - all, white, 1.0)?;
                c.card((right - all, middle - 15.0, all, 30.0), 14.0, &c.white(0.09)?);
                for (n, (area, text)) in areas.into_iter().zip(options).enumerate() {
                    let on = *at == Some(n);
                    let ink = c.white(if on { 1.0 } else { 0.65 })?;
                    c.text.draw(c.dc, text, style(13.0, 560.0, Align::Center), area, &ink)?;
                }
                Ok(())
            }
            Item::List { label, note, options, at, .. } => {
                let button = list_areas(options, &(y..y + h)).0;
                self.label(c, label, note, y, h, button.0 - X - INSET * 2.0, white, 1.0)?;
                let lit = self.spot().is_some_and(|p| inside(button, p)) || self.open_list().is_some();
                c.card(button, 14.0, &c.white(if lit { 0.16 } else { 0.09 })?);
                let text = (button.0 + 14.0, button.1, button.2 - 42.0, button.3);
                c.text.draw(c.dc, at.map_or("", |n| &*options[n]), style(13.0, 560.0, Align::Left), text, &c.white(1.0)?)?;
                icon(c, &icons::DOWN, (button.0 + button.2 - 17.0, middle), 13.0, 0.6)
            }
            Item::Themes { active_preset, active_custom, custom } => {
                self.draw_themes(ui, c, *active_preset, active_custom.as_deref(), custom, y)
            }
            Item::Shapes { options, at } => {
                for ((area, _), (corner, _)) in buttons(item, y).into_iter().zip(options) {
                    let on = corner == at;
                    let over = self.spot().is_some_and(|p| inside(area, p));
                    c.card(area, 9.0, &c.white(if on { 0.16 } else if over { 0.12 } else { 0.06 })?);
                    if on {
                        c.frame(area, 9.0, 2.0, &c.color(BLUE, 1.0)?);
                    }
                    let mid = (area.0 + area.2 / 2.0, area.1 + 24.0);
                    match corner {
                        Corner::Round => c.pill((mid.0 - 17.0, mid.1 - 9.0, 34.0, 18.0), &c.white(0.85)?),
                        _ => {
                            let drawn = match corner {
                                Corner::Cut => &icons::CUT,
                                Corner::Slash => &icons::SLASH,
                                Corner::Backslash => &icons::BACKSLASH,
                                Corner::Hex => &icons::HEX,
                                // Only the ends of a bracket are lined.
                                Corner::Bracket => &icons::BRACKET_LINE,
                                _ => &icons::SHARP,
                            };
                            tinted(c, drawn, mid, 40.0, (1.0, 1.0, 1.0), 0.85)?;
                        }
                    }
                    let name = (area.0, area.1 + area.3 - 20.0, area.2, 16.0);
                    c.text.draw(c.dc, tr(crate::custom::corner_label(*corner)), style(11.5, 560.0, Align::Center), name, &c.white(if on { 1.0 } else { 0.65 })?)?;
                }
                Ok(())
            }
            Item::StudioBar { back, action } => self.draw_studio_bar(c, *back, action.as_ref(), y),
            Item::CustomRow { theme, active } => self.draw_custom_row(ui, c, theme, *active, y),
            Item::Preview(theme) => self.draw_preview(ui, c, theme, y),
            Item::RenameField { target, name } => self.draw_rename_field(c, target, name, y),
            Item::Input { label, note, value, hint, secret, target } => {
                let all = buttons(item, y);
                let field = all[0].0;
                self.label(c, label, note, y, h, field.0 - X - INSET * 2.0, white, 1.0)?;
                let typed = self.rename_edit.as_ref().filter(|(t, _)| t == target).map(|(_, s)| s.as_str());
                let text = match (typed, *secret) {
                    (Some(typed), true) => "\u{2022}".repeat(typed.chars().count().min(26)),
                    (None, true) if !value.is_empty() => "\u{2022}".repeat(10),
                    // The end of a long one is what is being typed.
                    (Some(typed), false) => typed.chars().skip(typed.chars().count().saturating_sub(26)).collect(),
                    _ => value.clone(),
                };
                self.draw_input(c, field, &text, typed.is_some())?;
                if text.is_empty() && typed.is_none() {
                    c.text.draw(c.dc, hint, style(13.0, 480.0, Align::Left), (field.0 + 10.0, field.1, field.2 - 20.0, field.3), &c.white(0.45)?)?;
                }
                if let Some((area, _)) = all.get(1) {
                    let over = self.spot().is_some_and(|at| inside(*area, at));
                    icon(c, &icons::TRASH, (area.0 + area.2 / 2.0, area.1 + area.3 / 2.0), 17.0, if over { 1.0 } else { 0.5 })?;
                }
                Ok(())
            }
            Item::Pets { at, now, names } => {
                self.draw_stage(c, *now, names, y)?;
                // While a press is dragged over them, only where it is lights up.
                let shown = if at == now { self.presented().and_then(|p| p.0) } else { *at };
                draw_pets(ui, c, *at, names, shown, y)
            }
            Item::Things => {
                for (n, (thing, (pixels, side))) in Thing::ALL.iter().zip(&self.things).enumerate() {
                    let (x, top) = (X + INSET + (n % PETS) as f32 * (PET.0 + 10.0), y + INSET + (n / PETS) as f32 * (PET.1 + 10.0));
                    let area = (x, top, PET.0, PET.1 - 24.0);
                    let over = self.at.is_some_and(|at| inside((x, top - self.scroll, PET.0, PET.1), at));
                    c.card(area, 10.0, &c.color((0.0, 0.0, 0.0), 0.55)?);
                    ui.gpu.rounded(c.dc, pixels, *side, (x + PET.0 / 2.0, top + area.3 / 2.0), PET.0, 0.0)?;
                    c.frame(area, 10.0, 1.0, &c.white(if over { 0.4 } else { 0.12 })?);
                    let label = (x - 4.0, top + PET.1 - 21.0, PET.0 + 8.0, 18.0);
                    c.text.draw(c.dc, bluetooth::called(*thing), style(12.5, 520.0, Align::Center), label, &c.white(if over { 1.0 } else { 0.7 })?)?;
                }
                Ok(())
            }
            Item::Link { label, note, good, button } => {
                let (area, _) = buttons(item, y).remove(0);
                let mut x = X + INSET;
                if let Some(good) = good {
                    let (tint, glyph, ink) = if *good { (GREEN, &icons::CHECK, white) } else { (AMBER, &icons::ALERT, (0.0, 0.0, 0.0)) };
                    c.disc((x + 13.0, middle), 13.0, &c.color(tint, 1.0)?);
                    tinted(c, glyph, (x + 13.0, middle), 20.0, ink, 1.0)?;
                    x += 40.0;
                }
                let w = area.0 - x - 12.0;
                c.text.draw(c.dc, label, style(15.0, 620.0, Align::Left), (x, middle - 22.0, w, 22.0), &c.white(1.0)?)?;
                c.text.draw(c.dc, note, style(13.0, 480.0, Align::Left), (x, middle, w, 20.0), &c.white(0.65)?)?;
                self.draw_button(c, button, area, 13.5)
            }
            Item::Plugin(p) => self.draw_plugin(ui, c, p, buttons(item, y), y),
            Item::Guide(shown) => self.draw_guide(c, shown, y),
            Item::Key { label, value, which } => {
                let waits = self.listening == Some(*which);
                self.label(c, label, "", y, h, 260.0, white, 1.0)?;
                let text = match (waits, value.as_str()) {
                    (true, _) => self.trouble.unwrap_or(tr("Press the keys\u{2026}")),
                    (_, "") => tr("None"),
                    (_, v) => v,
                };
                // Stored as on Windows; named as the Mac names them.
                #[cfg(target_os = "macos")]
                let text = &text.replace("Alt", "Option").replace("Win", "Cmd");
                let w = c.text.width(text, style(13.5, 580.0, Align::Center))? + 26.0;
                let area = (right - w, middle - 14.0, w, 28.0);
                c.card(area, 8.0, &if waits { c.color(BLUE, 0.9)? } else { c.white(if over { 0.18 } else { 0.12 })? });
                c.text.draw(c.dc, text, style(13.5, 580.0, Align::Center), area, &c.white(1.0)?)
            }
        }
    }

    pub(super) fn draw_plugin(&self, ui: &Ui, c: &Canvas, p: &Listed, buttons: Vec<(Area, Pick)>, y: f32) -> Result<()> {
        let alpha = if p.command.is_some() || p.offered { 1.0 } else { 0.5 };
        let at = (X + INSET + BADGE / 2.0, y + 14.0 + BADGE / 2.0);
        if let Some(logo) = &p.logo {
            parts::logo(ui, c, logo, at, BADGE)?;
        } else {
            c.card((at.0 - BADGE / 2.0, at.1 - BADGE / 2.0, BADGE, BADGE), 9.0, &c.white(0.1)?);
            icon(c, &icons::BOLT, at, 22.0, 0.7)?;
        }
        let (x, right) = (X + INSET + BADGE + 12.0, X + W - INSET);
        let mut room = right - x;
        let there = matches!(p.act, Some(Act::Do { pick: Pick::PluginSite(_), .. }));
        let site = buttons.iter().find(|b| !there && matches!(b.1, Pick::PluginSite(_))).map(|b| b.0);
        if p.command.is_some() {
            draw_switch(c, right, y + 24.0)?;
            room -= SWITCH.0 + 10.0;
        }
        let side = if p.command.is_some() { right - SWITCH.0 - 10.0 } else { right };
        if let Some((area, act)) = act(p, side, y) {
            match act {
                Act::Do { text, main, pick } => self.draw_button(c, &Button { text: text.clone(), main: *main, pick: pick.clone() }, area, 12.5)?,
                Act::Say(text) => c.text.draw(c.dc, text, style(12.5, 520.0, Align::Right), area, &c.white(QUIET)?)?,
            }
            room -= area.2 + 6.0;
        }
        let gear = buttons.iter().find(|b| b.0.2 < W && matches!(b.1, Pick::PluginSettings(_))).map(|b| b.0);
        for (area, shape) in [(gear, &icons::GEAR), (site, &icons::GO)].into_iter().filter_map(|(a, i)| Some((a?, i))) {
            let over = self.spot().is_some_and(|at| inside(area, at));
            icon(c, shape, (area.0 + area.2 / 2.0, area.1 + area.3 / 2.0), 20.0, if over { 1.0 } else { 0.5 })?;
            room -= area.2 + 6.0;
        }
        let name = style(14.5, 560.0, Align::Left);
        c.text.draw(c.dc, &p.name, name, (x, y + 11.0, room, 22.0), &c.white(alpha)?)?;
        let by = if p.about.author.is_empty() { String::new() } else { fill(tr("by {author}"), &[("author", &p.about.author)]) };
        let own = if p.about.own && !p.offered { tr("updated by its developer") } else { "" };
        let from = [by.as_str(), &p.about.version, own].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" \u{b7} ");
        let mut start = c.text.width(&p.name, name)? + 9.0;
        if p.mark == Mark::Checked && start + 16.0 < room {
            c.disc((x + start + 6.0, y + 22.5), 7.0, &c.color(BLUE, 1.0)?);
            icon(c, &icons::CHECK, (x + start + 6.0, y + 22.5), 11.0, 1.0)?;
            start += 20.0;
        }
        if p.mark == Mark::Doubt && start + 60.0 < room {
            let small = style(12.5, 540.0, Align::Left);
            c.text.draw(c.dc, tr("Not checked"), small, (x + start, y + 11.5, room - start, 22.0), &c.color(AMBER, 1.0)?)?;
            start += c.text.width(tr("Not checked"), small)? + 9.0;
        }
        if start + 40.0 < room {
            c.text.draw(c.dc, &from, style(12.5, 460.0, Align::Left), (x + start, y + 11.5, room - start, 22.0), &c.white(QUIET)?)?;
        }
        let mut top = y + 33.0;
        if !p.about.text.is_empty() {
            c.text.draw(c.dc, &p.about.text, style(13.0, 480.0, Align::Left), (x, top, room, 19.0), &c.white(0.75 * alpha)?)?;
            top += 20.0;
        }
        // The user agrees to this command, so none of it is cut off.
        let how = c.text.fit(&p.note, style(12.0, 460.0, Align::Left), right - x)?;
        c.text.draw(c.dc, &p.note, how, (x, top, right - x, 17.0), &c.white(QUIET)?)
    }

    pub(super) fn draw_button(&self, c: &Canvas, button: &Button, area: Area, size: f32) -> Result<()> {
        let over = self.spot().is_some_and(|at| inside(area, at));
        c.pill(area, &match (button.main, over) {
            (true, false) => c.color(BLUE, 1.0)?,
            (true, true) => c.color((0.2, 0.61, 1.0), 1.0)?,
            (false, over) => c.white(if over { 0.2 } else { 0.13 })?,
        });
        c.text.draw(c.dc, &button.text, style(size, 620.0, Align::Center), area, &c.white(1.0)?)
    }

    pub(super) fn draw_back(&self, c: &Canvas, area: Area, y: f32) -> Result<()> {
        let ink = if self.spot().is_some_and(|at| inside(area, at)) { 1.0 } else { 0.65 };
        icon(c, &icons::BACK, (X + 5.0, y + 9.0), 16.0, ink)?;
        c.text.draw(c.dc, tr("Back"), style(13.5, 560.0, Align::Left), (X + 17.0, y - 2.0, 50.0, 22.0), &c.white(ink)?)
    }

    pub(super) fn draw_guide(&self, c: &Canvas, s: &Shown, y: f32) -> Result<()> {
        let over = |area| self.spot().is_some_and(|at| inside(area, at));
        self.draw_back(c, buttons(&self.items[0], y).first().map_or((0.0, 0.0, 0.0, 0.0), |b| b.0), y)?;
        let (now, all) = (s.step.number(), s.step.all().len());
        let text = fill(tr("Step {now} of {all}"), &[("now", &now), ("all", &all)]);
        c.text.draw(c.dc, &text, style(13.0, 540.0, Align::Right), (X + W - 90.0, y - 2.0, 90.0, 22.0), &c.white(0.6)?)?;
        for i in 0..all {
            // The step of now is a longer dot.
            let (w, x) = if i + 1 == now { (18.0, 0.0) } else { (7.0, if i + 1 > now { 11.0 } else { 0.0 }) };
            let area = (X + W / 2.0 - 27.0 + i as f32 * 13.0 + x, y + 5.5, w, 7.0);
            c.pill(area, &if i < now { c.color(BLUE, 1.0)? } else { c.white(0.2)? });
        }

        let mut top = y + TITLE_Y;
        if let Some(warn) = &s.warn {
            c.card((X, top, W, 32.0), 9.0, &c.color(AMBER, 0.15)?);
            c.disc((X + 18.0, top + 16.0), 9.0, &c.color(AMBER, 1.0)?);
            tinted(c, &icons::ALERT, (X + 18.0, top + 16.0), 15.0, (0.0, 0.0, 0.0), 1.0)?;
            c.text.draw(c.dc, warn, style(13.0, 540.0, Align::Left), (X + 36.0, top, W - 46.0, 32.0), &c.color(AMBER, 1.0)?)?;
            top += WARN;
        }
        c.text.draw(c.dc, &s.title, style(20.0, 680.0, Align::Left), (X, top, W, 26.0), &c.white(1.0)?)?;
        // One line where it fits, however wide the font is.
        let how = c.text.fit(&s.text, style(14.5, 480.0, Align::Left), W)?;
        c.text.draw(c.dc, &s.text, how, (X, top + 27.0, W, 22.0), &c.white(0.75)?)?;

        let (main, other) = under(s, y);
        self.draw_button(c, &s.main, main, 15.0)?;
        if let Some(b) = &s.other {
            let ink = c.white(if over(other) { 1.0 } else { 0.6 })?;
            c.text.draw(c.dc, &b.text, style(13.0, 540.0, Align::Center), other, &ink)?;
        }
        Ok(())
    }
}

/// The track of a switch that ends at `right`. What moves in it lies on top.
pub(super) fn draw_switch(c: &Canvas, right: f32, middle: f32) -> Result<()> {
    let ((w, h), x) = (SWITCH, right - SWITCH.0);
    c.pill((x, middle - h / 2.0, w, h), &c.white(0.2)?);
    Ok(())
}
