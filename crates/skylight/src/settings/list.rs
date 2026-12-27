//! A list to choose one thing from. It opens below its button, over the rest of
//! the page and all that moves on it.

use super::*;

/// How high one line of it is.
const OPTION: f32 = 32.0;

/// The list that is open: its options, the chosen one, what it sets, where it is
/// and which option is pointed at.
pub(super) struct OpenList<'a> {
    pub options: &'a [Cow<'static, str>],
    pub at: Option<usize>,
    pub what: Which,
    pub area: Area,
    pub over: Option<usize>,
}

/// The button of a list, in an item that starts at `y`, and the open list.
pub(super) fn list_areas(options: &[impl AsRef<str>], y: f32) -> (Area, Area) {
    let w = options.iter().map(|o| units(o.as_ref()) * 7.3).fold(0.0, f32::max) + 60.0;
    let button = (X + W - INSET - w, y + 8.0, w, 30.0);
    (button, (button.0, button.1 + button.3 + 5.0, w, OPTION * options.len() as f32 + 10.0))
}

impl Settings {
    pub(super) fn open_list(&self) -> Option<OpenList<'_>> {
        let (_, item, r) = self.placed().nth(self.unfolded?)?;
        let Item::List { options, at, what, .. } = item else { return None };
        let mut area = list_areas(options, r.start).1;
        // A long one moves up, so that its end stays in the window.
        area.1 = area.1.min(self.scroll + SIZE.1 - area.3 - 12.0).max(self.scroll + PAGE.1 + 4.0);
        let line = |n: usize| (area.0, area.1 + 5.0 + n as f32 * OPTION, area.2, OPTION);
        let over = self.spot().and_then(|at| (0..options.len()).find(|n| inside(line(*n), at)));
        Some(OpenList { options, at: *at, what: *what, area, over })
    }

    /// Draws the open list, or clears what is left of it.
    pub(super) fn paint_list(&mut self, ui: &Ui) -> Result<()> {
        let area = self.open_list().map(|l| l.area);
        if area.is_none() && !self.folded {
            return Ok(());
        }
        self.folded = area.is_some();
        // With room for its shadow.
        let (x, y, w, h) = area.map_or((0.0, 0.0, 1.0, 1.0), |(x, y, w, h)| (x - 4.0, y - 2.0, w + 8.0, h + 10.0));
        self.fold.visual.SetOffset(ui.v3((x, y)))?;
        self.fold.resize(ui, (w, h))?;
        self.fold.redraw_from(ui, (x, y), |c| self.open_list().map_or(Ok(()), |list| draw_list(c, &list)))
    }
}

fn draw_list(c: &Canvas, list: &OpenList) -> Result<()> {
    let area = list.area;
    c.card((area.0 - 2.0, area.1 + 3.0, area.2 + 4.0, area.3 + 3.0), 15.0, &c.color((0.0, 0.0, 0.0), 0.35)?);
    c.card(area, 14.0, &c.color((0.17, 0.17, 0.185), 1.0)?);
    c.frame(area, 14.0, 1.0, &c.white(0.16)?);
    for (n, text) in list.options.iter().enumerate() {
        let line = (area.0 + 5.0, area.1 + 5.0 + n as f32 * OPTION, area.2 - 10.0, OPTION);
        if list.over == Some(n) {
            c.card(line, 10.0, &c.color(BLUE, 1.0)?);
        }
        c.text.draw(c.dc, text, style(13.0, 560.0, Align::Left), (line.0 + 9.0, line.1, line.2 - 34.0, line.3), &c.white(1.0)?)?;
        if list.at == Some(n) {
            icon(c, &icons::CHECK, (line.0 + line.2 - 14.0, line.1 + line.3 / 2.0), 14.0, 1.0)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_opens_below_its_button_and_stays_on_the_page() {
        for options in [vec!["Khmer (ខ្មែរ)", "English", "Chinese (简体中文)", "Turkish (Türkçe)"], vec!["简体中文", "English"]] {
            let (button, open) = list_areas(&options, HEAD_Y);
            assert!(button.0 >= X + 200.0 && button.0 + button.2 <= X + W - INSET);
            assert!(open.1 >= button.1 + button.3 && (open.0, open.2) == (button.0, button.2));
            assert!(open.3 >= OPTION * options.len() as f32);
        }
    }
}
