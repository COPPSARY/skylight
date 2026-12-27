//! App launcher: browse installed apps and launch one.

use super::{left, Activity, Form, Pointer, EXPANDED_WIDTH as W, PILL};
use crate::render::icons;
use crate::render::text::{style, Align};
use crate::shape::Shape;
use crate::ui::{Layer, Ui};
use crate::views::parts::tinted;
use windows::core::Result;

const PAD: f32 = 22.0;
const ROW_H: f32 = 34.0;
const HEAD: f32 = 44.0;
const MAX_ROWS: usize = 7;
const H: f32 = HEAD + ROW_H * MAX_ROWS as f32 + 14.0;
const COMPACT: f32 = 180.0;

#[derive(Clone)]
struct AppItem {
    name: String,
    id: String,
    exec_hint: String,
}

pub struct LauncherView {
    apps: Vec<AppItem>,
    from: usize,
    over: Option<usize>,
    form: Form,
    card: Layer,
    pill: Layer,
    bubble: Layer,
}

impl LauncherView {
    pub fn new(ui: &Ui, main: &Shape, bubble: &Shape) -> Result<Self> {
        let mut me = Self {
            apps: load_apps(),
            from: 0,
            over: None,
            form: Form::Hidden,
            card: ui.layer((W, H), |_| Ok(()))?,
            pill: ui.layer((COMPACT, PILL), |_| Ok(()))?,
            bubble: ui.layer((PILL, PILL), |_| Ok(()))?,
        };
        for (layer, w) in [(&me.card, W), (&me.pill, COMPACT)] {
            layer.visual.SetOffset(ui.v3((left(w), 0.0)))?;
            main.content.Children()?.InsertAtTop(&layer.visual)?;
        }
        bubble.pinned.Children()?.InsertAtTop(&me.bubble.visual)?;
        me.draw(ui)?;
        Ok(me)
    }

    pub fn refresh_apps(&mut self, ui: &Ui) -> Result<()> {
        self.apps = load_apps();
        self.from = 0;
        self.over = None;
        self.draw(ui)
    }

    fn draw(&mut self, ui: &Ui) -> Result<()> {
        let apps = self.apps.clone();
        let from = self.from;
        let over = self.over;
        let total = apps.len();
        match self.form {
            Form::Hidden | Form::Bar(_) | Form::Wings(..) | Form::Step => self.bubble.redraw(ui, |c| {
                let middle = (PILL / 2.0, PILL / 2.0);
                c.disc(middle, 12.0, &c.color((0.36, 0.78, 0.98), 0.22)?);
                tinted(c, &icons::ISLAND, middle, 17.0, (0.36, 0.78, 0.98), 1.0)
            }),
            Form::Compact => self.pill.redraw(ui, |c| {
                let middle = (PILL / 2.0 + 1.0, PILL / 2.0);
                tinted(c, &icons::ISLAND, middle, 18.0, (0.36, 0.78, 0.98), 1.0)?;
                let label = format!("Apps ({total})");
                let area = (PILL + 8.0, 0.0, COMPACT - PILL - 16.0, PILL);
                c.text.draw(c.dc, &label, style(14.0, 600.0, Align::Left), area, &c.white(0.96)?)
            }),
            Form::Expanded => self.card.redraw(ui, |c| {
                c.text.draw(c.dc, "Apps", style(18.0, 700.0, Align::Left), (PAD, 12.0, 120.0, 28.0), &c.white(1.0)?)?;
                let hint = format!("{total} installed");
                c.text.draw(c.dc, &hint, style(12.5, 500.0, Align::Right), (W - PAD - 140.0, 16.0, 140.0, 20.0), &c.white(0.5)?)?;
                let y0 = HEAD;
                for (i, app) in apps.iter().skip(from).take(MAX_ROWS).enumerate() {
                    let row = from + i;
                    let y = y0 + i as f32 * ROW_H;
                    if over == Some(row) {
                        c.pill((PAD - 8.0, y + 2.0, W - (PAD - 8.0) * 2.0, ROW_H - 4.0), &c.white(0.10)?);
                    }
                    let dot = (PAD + 8.0, y + ROW_H / 2.0);
                    c.disc(dot, 10.0, &c.color((0.36, 0.78, 0.98), 0.18)?);
                    tinted(c, &icons::GO, dot, 14.0, (0.36, 0.78, 0.98), 0.95)?;
                    let name_x = PAD + 28.0;
                    c.text.draw(c.dc, &app.name, style(14.0, 560.0, Align::Left), (name_x, y, W - name_x - PAD - 10.0, ROW_H), &c.white(0.96)?)?;
                }
                if apps.is_empty() {
                    c.text.draw(c.dc, "No applications found", style(14.0, 500.0, Align::Left), (PAD, y0 + 8.0, W - PAD * 2.0, 24.0), &c.white(0.55)?)?;
                }
                Ok(())
            }),
        }
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        if !(0.0..=W).contains(&x) { return None; }
        let row = ((y - HEAD) / ROW_H).floor();
        if row < 0.0 || row >= MAX_ROWS as f32 { return None; }
        let idx = self.from + row as usize;
        (idx < self.apps.len()).then_some(idx)
    }
}

impl Activity for LauncherView {
    fn repaint(&mut self, ui: &Ui) -> Result<()> {
        self.draw(ui)
    }

    fn size(&self, form: Form) -> (f32, f32) {
        if form == Form::Expanded { (W, H) } else { (COMPACT, PILL) }
    }

    fn arrange(&mut self, ui: &Ui, form: Form) -> Result<()> {
        self.form = form;
        self.draw(ui)?;
        self.pill.show(ui, form == Form::Compact)?;
        self.card.show(ui, form == Form::Expanded)
    }

    fn bubble(&self) -> &Layer {
        &self.bubble
    }

    fn pointer(&mut self, ui: &Ui, what: Pointer, x: f32, y: f32) -> Result<bool> {
        match what {
            Pointer::Move => {
                let over = self.row_at(x, y);
                if over != self.over {
                    self.over = over;
                    self.draw(ui)?;
                }
                Ok(self.over.is_some())
            }
            Pointer::Up => {
                let Some(idx) = self.row_at(x, y) else { return Ok(false); };
                if let Some(app) = self.apps.get(idx) {
                    // prefer desktop entry id for linux; fall back to program name
                    let target = if !app.id.is_empty() { app.id.clone() } else { app.exec_hint.clone() };
                    if !target.is_empty() {
                        crate::launch::focus(&target);
                    }
                }
                Ok(true)
            }
            Pointer::Down => Ok(self.row_at(x, y).is_some()),
        }
    }

    fn scroll(&mut self, ui: &Ui, delta: f32) -> Result<bool> {
        if self.apps.len() <= MAX_ROWS { return Ok(false); }
        let max_from = self.apps.len().saturating_sub(MAX_ROWS);
        let next = if delta > 0.0 {
            self.from.saturating_sub(1)
        } else if delta < 0.0 {
            (self.from + 1).min(max_from)
        } else {
            self.from
        };
        if next == self.from { return Ok(false); }
        self.from = next;
        self.draw(ui)?;
        Ok(true)
    }

    fn open(&self) {}
}

fn load_apps() -> Vec<AppItem> {
    #[cfg(target_os = "linux")]
    {
        let mut items: Vec<AppItem> = crate::sources::apps::entries()
            .iter()
            .filter(|e| !e.name.is_empty())
            .map(|e| AppItem {
                name: e.name.clone(),
                id: e.id.clone(),
                exec_hint: e.program.clone(),
            })
            .collect();
        items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        items.dedup_by(|a, b| a.name.to_lowercase() == b.name.to_lowercase() && a.id == b.id);
        return items;
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}
