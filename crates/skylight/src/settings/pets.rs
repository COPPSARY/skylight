//! The page of the pets: the one that is pointed at or chosen moves about on top
//! and can get a name, with all of them below.

use super::*;
use crate::shape::GLINT;
use crate::views::parts::color;
use crate::views::pet::{Film, Reel};
use crate::views::touch::Thumb;
use windows::Foundation::Numerics::Vector2;
use windows::UI::Composition::*;

/// How high a tile is, with the name below it.
pub(super) const ANIMAL: f32 = 90.0;
/// How high the place of the pet on top is, and where it stands in it.
pub(super) const STAGE: f32 = 120.0;
const STANDS: f32 = 28.0;

/// Glass in the colour of a pet, as wide as the page: how strong the colour is from
/// the corner above on the left to the other one.
struct Pane {
    root: ShapeVisual,
    stops: [CompositionColorGradientStop; 3],
}

const COLOUR: [(f32, f32); 3] = [(0.0, 0.44), (0.55, 0.16), (1.0, 0.27)];

impl Pane {
    fn new(ui: &Ui, put: &ContainerVisual) -> Result<Self> {
        let c = &ui.c;
        let size = (W - INSET * 2.0, STAGE - 14.0);
        let outline = c.CreateRoundedRectangleGeometry()?;
        outline.SetSize(ui.v2((size.0 - 1.0, size.1 - 1.0)))?;
        outline.SetCornerRadius(ui.v2((22.0, 22.0)))?;
        let across = || -> Result<CompositionLinearGradientBrush> {
            let brush = c.CreateLinearGradientBrush()?;
            brush.SetStartPoint(Vector2 { x: 0.0, y: 0.0 })?;
            brush.SetEndPoint(Vector2 { x: 1.0, y: 1.0 })?;
            Ok(brush)
        };
        let stop = |at, part| c.CreateColorGradientStopWithOffsetAndColor(at, color((1.0, 1.0, 1.0), part));
        let (fill, line) = (across()?, across()?);
        let stops = [stop(COLOUR[0].0, 0.0)?, stop(COLOUR[1].0, 0.0)?, stop(COLOUR[2].0, 0.0)?];
        stops.iter().try_for_each(|s| fill.ColorStops()?.Append(s))?;
        GLINT.iter().try_for_each(|(at, part)| line.ColorStops()?.Append(&stop(*at, part * 0.6)?))?;
        let shape = c.CreateSpriteShapeWithGeometry(&outline)?;
        shape.SetFillBrush(&fill)?;
        shape.SetStrokeBrush(&line)?;
        shape.SetStrokeThickness(ui.scale)?;
        let root = c.CreateShapeVisual()?;
        root.SetSize(ui.v2(size))?;
        root.Shapes()?.Append(&shape)?;
        put.Children()?.InsertAtTop(&root)?;
        Ok(Self { root, stops })
    }

    fn tint(&self, tint: Rgb) -> Result<()> {
        self.stops.iter().zip(COLOUR).try_for_each(|(stop, (_, part))| stop.SetColor(color(tint, part)))
    }
}

/// What moves on this page: the glass below the pet on show, the glass on the
/// chosen one, and that pet itself.
pub(super) struct Shows {
    pane: Pane,
    thumb: Thumb,
    place: ContainerVisual,
    reel: Reel,
    now: Option<(Option<Animal>, bool)>,
}

impl Settings {
    /// The pet that is pointed at, or else the chosen one, and where its place
    /// begins. None on other pages.
    pub(super) fn presented(&self) -> Option<(Option<Animal>, f32)> {
        self.placed().find_map(|(_, item, r)| {
            let Item::Pets { now, .. } = item else { return None };
            // The one that gets a name stays.
            if let Some((Named::Pet(pet), _)) = &self.rename_edit {
                return Some((Some(*pet), r.start + INSET));
            }
            let over = self.spot().and_then(|at| buttons(item, r.start).into_iter().find(|b| inside(b.0, at)));
            Some((if let Some((_, Pick::Pet(Some(pet)))) = over { Some(pet) } else { *now }, r.start + INSET))
        })
    }

    /// Has that pet move about in its place, or takes all of it away.
    pub(super) fn present(&mut self, ui: &Ui) -> Result<()> {
        let chosen = self.placed().find_map(|(_, item, r)| if let Item::Pets { at, .. } = item { Some(chosen_area(r.start, *at)) } else { None });
        let (Some((animal, y)), Some(chosen)) = (self.presented(), chosen) else {
            let Some(old) = self.pet.take() else { return Ok(()) };
            self.under.Children()?.Remove(&old.pane.root)?;
            self.under.Children()?.Remove(&old.thumb.root)?;
            return self.sheet.Children()?.Remove(&old.place);
        };
        let dot = dot(ui.scale) * 2.0;
        if self.pet.is_none() {
            let (pane, thumb) = (Pane::new(ui, &self.under)?, Thumb::new(ui, &self.under, true)?);
            let place = ui.c.CreateContainerVisual()?;
            self.sheet.Children()?.InsertAtTop(&place)?;
            let reel = Reel::new(ui, (COLUMNS, ROWS), dot, &place)?;
            self.pet = Some(Shows { pane, thumb, place, reel, now: None });
        }
        let Some(shows) = &mut self.pet else { return Ok(()) };
        shows.thumb.go(ui, Some(chosen))?;
        shows.pane.root.SetOffset(ui.v3((X + INSET + 0.5, y + 0.5)))?;
        let high = dot * ROWS as f32 / ui.scale;
        let to = ui.v3((X + INSET + STANDS, y + (STAGE - 14.0 - high) / 2.0));
        shows.place.SetOffset(Vector3 { x: to.x.round(), y: to.y.round(), z: 0.0 })?;
        if shows.now.replace((animal, ui.motion)) != Some((animal, ui.motion)) {
            shows.pane.tint(animal.map_or(NOBODY, Animal::tint))?;
            shows.place.SetOpacity(if animal.is_some() { 1.0 } else { 0.0 })?;
            if let Some(animal) = animal {
                shows.reel.load(ui, &Film::preview(animal, ui.motion), ui.motion)?;
            }
        }
        Ok(())
    }

    /// The pet that is pointed at or else chosen, and what it is like. It is not
    /// drawn here itself, as it moves.
    pub(super) fn draw_stage(&self, c: &Canvas, now: Option<Animal>, names: &[(Animal, String)], y: f32) -> Result<()> {
        let shown = self.presented().and_then(|p| p.0);
        let stage = (X + INSET, y + INSET, W - INSET * 2.0, STAGE - 14.0);
        let tint = shown.map_or(NOBODY, Animal::tint);
        let middle = (stage.0 + STANDS + 40.0, stage.1 + stage.3 / 2.0);
        glow(c, middle, 52.0, tint, 0.05)?;
        let (left, wide) = (stage.0 + 146.0, stage.2 - 162.0);
        let (large, small) = (style(19.0, 700.0, Align::Left), style(13.0, 480.0, Align::Left));
        let Some(pet) = shown else {
            tinted(c, &icons::PAW, middle, 44.0, (1.0, 1.0, 1.0), 0.35)?;
            c.text.draw(c.dc, tr("No pet yet"), large, (left, stage.1 + 27.0, wide, 25.0), &c.white(1.0)?)?;
            return c.text.draw(c.dc, tr("Choose one and it moves in at once"), small, (left, stage.1 + 53.0, wide, 19.0), &c.white(0.72)?);
        };
        let (top, name) = (stage.1 + 27.0, nickname(names, pet));
        let typed = self.rename_edit.as_ref().filter(|(what, _)| *what == Named::Pet(pet));
        let (button, says) = naming(y, name);
        let mut about = tr(pet.about());
        if let Some((_, typed)) = typed {
            let field = (left - 10.0, top - 5.0, 250.0, 28.0);
            self.draw_input(c, field, typed, true)?;
            if typed.is_empty() {
                c.text.draw(c.dc, tr(pet.name()), style(14.0, 520.0, Align::Left), (left + 8.0, field.1, 200.0, field.3), &c.white(0.35)?)?;
            }
            about = tr("Enter saves it. Leave it empty for no name");
        } else {
            // What it is stays there, beside a name of its own.
            let room = if now == shown { button.0 - left - 10.0 } else { wide };
            let title = name.unwrap_or(tr(pet.name()));
            c.text.draw(c.dc, title, large, (left, top, room, 25.0), &c.white(1.0)?)?;
            let x = c.text.width(title, large).unwrap_or(0.0) + 9.0;
            if name.is_some() && x + 40.0 < room {
                c.text.draw(c.dc, tr(pet.name()), small, (left + x, top + 3.0, room - x, 20.0), &c.white(0.5)?)?;
            }
            if now == shown {
                let over = self.spot().is_some_and(|at| inside(button, at));
                c.pill(button, &c.white(if over { 0.24 } else { 0.14 })?);
                c.text.draw(c.dc, tr(says), style(12.5, 580.0, Align::Center), button, &c.white(1.0)?)?;
            }
        }
        c.text.draw(c.dc, about, small, (left, top + 26.0, wide, 19.0), &c.white(0.72)?)
    }
}

/// The colour of having no pet.
const NOBODY: Rgb = (0.6, 0.6, 0.65);

/// A light without an edge.
fn glow(c: &Canvas, at: (f32, f32), radius: f32, tint: Rgb, part: f32) -> Result<()> {
    let faint = c.color(tint, part)?;
    (1..=8).for_each(|i| c.disc(at, radius * (i as f32 / 8.0).powf(0.8), &faint));
    Ok(())
}

/// The glass on the chosen one, which has its name on it as well.
fn chosen_area(y: f32, now: Option<Animal>) -> Area {
    let n = now.and_then(|pet| Animal::ALL.iter().position(|a| *a == pet)).map_or(0, |n| n + 1);
    around(pet_tile(y, n))
}

fn around((x, y, w, h): Area) -> Area {
    (x - 3.0, y - 3.0, w + 6.0, h + 4.0)
}

/// The pet on this tile. The first has none.
pub(super) fn pet(tile: usize) -> Option<Animal> {
    Some(Animal::ALL[tile.checked_sub(1)?])
}

pub(super) fn nickname(names: &[(Animal, String)], pet: Animal) -> Option<&str> {
    names.iter().find(|n| n.0 == pet).map(|n| n.1.as_str())
}

/// The button to name the chosen pet, in an item that starts at `y`.
pub(super) fn naming(y: f32, name: Option<&str>) -> (Area, &'static str) {
    let text = if name.is_some() { "Rename" } else { "Give it a name" };
    let w = units(tr(text)) * 6.8 + 24.0;
    ((X + W - INSET * 2.0 - w + 4.0, y + INSET + 26.0, w, 27.0), text)
}

/// Where a tile is, with its name, in an item that starts at `y`.
pub(super) fn pet_tile(y: f32, n: usize) -> Area {
    let x = X + INSET + (n % PETS) as f32 * (PET.0 + 10.0);
    (x, y + INSET + STAGE + (n / PETS) as f32 * (ANIMAL + 10.0), PET.0, ANIMAL)
}

/// `shown` is the one that is pointed at or else chosen.
pub(super) fn draw_pets(ui: &Ui, c: &Canvas, now: Option<Animal>, names: &[(Animal, String)], shown: Option<Animal>, y: f32) -> Result<()> {
    // Half as large again as on the bar, and on whole pixels like there.
    let dot = (3.0 * ui.scale).floor().max(1.0) / ui.scale;
    let whole = |v: f32| (v * ui.scale).round() / ui.scale;
    for n in 0..=Animal::ALL.len() {
        let (pet, (x, top, w, h)) = (pet(n), pet_tile(y, n));
        let (on, over) = (pet == now, pet.is_some() && pet == shown);
        let area = (x, top, w, h - 24.0);
        let middle = (x + w / 2.0, top + area.3 / 2.0);
        if over && !on {
            c.card(around((x, top, w, h)), 13.0, &c.white(0.07)?);
        }
        glow(c, middle, 34.0, pet.map_or(NOBODY, Animal::tint), if on || over { 0.045 } else { 0.026 })?;
        if let Some(pet) = pet {
            let corner = (x + (w - dot * COLUMNS as f32) / 2.0, top + (area.3 - dot * ROWS as f32) / 2.0);
            pet.portrait().paint(c, (whole(corner.0), whole(corner.1)), dot)?;
        } else {
            c.pill((middle.0 - 9.0, middle.1 - 1.5, 18.0, 3.0), &c.white(0.5)?);
        }
        let label = (x - 4.0, top + h - 21.0, w + 8.0, 18.0);
        let style = style(12.5, if on { 640.0 } else { 520.0 }, Align::Center);
        let name = pet.map_or(tr("None"), |p| nickname(names, p).unwrap_or(tr(p.name())));
        c.text.draw(c.dc, name, style, label, &c.white(if on || over { 1.0 } else { 0.7 })?)?;
    }
    Ok(())
}
