//! How large the dock is right now, by hand or by itself, and whether it is there.

use super::*;

/// How long the pointer stays before a slim dock swells, and how long it is gone
/// before that gets slim or hides again. In milliseconds, as on the island.
const OPEN: u32 = 110;
const CLOSE: u32 = 300;
const LINGER: u32 = 550;
const CALLED: u32 = 1500;
const LOOK: u32 = 250;
/// By then a spring has come to rest.
const STILL: u32 = 320;
/// The part of the glass that can be pulled, from its upper edge, in DIPs.
const GRIP: f32 = 5.0;
/// The same at its ends, and how far beside them it can be taken as well.
const END: f32 = 10.0;
pub const BESIDE: f32 = 8.0;
/// What shows that: how wide it is, and how far inside of the end.
const HANDLE: (f32, f32) = (3.5, 4.0);
/// How far below the screen it goes, more than it is high.
const DEEP: f32 = 26.0;
/// While Escape is another way out.
pub const ESCAPE: i32 = 2;

/// It is being pulled.
pub struct Grip {
    /// Size of the icons then, and height of the pointer on the screen.
    from: (f32, i32),
    moved: bool,
    /// The most that there is room for.
    most: f32,
    /// How wide it was, for how many apps, and where the pointer was.
    wide: (f32, usize, i32),
}

#[derive(Default)]
pub struct Size {
    /// How large icons are drawn, in pixels. They are shown in any size.
    pub drawn: f32,
    pub shift: f32,
    pub grip: Option<Grip>,
    /// Size of the icons while it is pulled.
    pub held: Option<f32>,
    /// The pointer came to its upper edge from above.
    pub edge: bool,
    /// The pointer is at its left end if below 0, and at its right end if above.
    pub end: f32,
    /// When the edge was clicked last.
    tapped: Option<Instant>,
    /// A window fills the screen, so it is slim, unless somebody is there.
    working: bool,
    swollen: bool,
    /// The window in front fills the screen.
    pub filling: bool,
    pub unsaved: bool,
    /// Skylight has to hear of it as well.
    told: bool,
    place: Place,
    call: Edge,
    pub shown: bool,
    /// The upper end of what it keeps free, or that it keeps nothing.
    kept: Option<Option<i32>>,
}

impl Dock {
    // ---- How large ----

    /// Size of the icons as it should be now, in DIPs.
    pub(super) fn wanted(&self) -> f32 {
        let slim = self.size.working && !self.size.swollen;
        self.size.held.unwrap_or(if slim { self.config.size.min(stretch::SLIM) } else { self.config.size })
    }

    fn room(&self, size: f32, shift: f32) -> Room {
        Room {
            scale: self.ui.scale, most: if self.ui.motion { self.config.grow / 100.0 } else { 1.0 }, wide: self.screen.0 as f32,
            taken: if self.config.status { self.px(self.capsule.wide + EDGE).round() } else { 0.0 }, air: self.look.pad(size + 12.0), shift,
        }
    }

    pub(super) fn plan(&self, lines: &[bool], size: f32, shift: f32) -> Layout {
        Layout::new(lines, size, self.room(self.config.size, shift))
    }

    /// Icons are drawn for the size that the user wants.
    pub(super) fn drawn(&self) -> f32 {
        self.px(self.config.size).round()
    }

    /// Where on the screen its glass may be soon, so that what is behind is known.
    pub(super) fn reach(&self) -> RECT {
        let (top, low) = (self.strip_top(), layout::low(self.ui.scale));
        let rect = |l: &Layout| {
            let spill = l.wave.spill();
            ((l.left - spill).max(0.0) as i32, (l.right + spill).min(self.screen.0 as f32) as i32, top + l.top as i32)
        };
        let full = if self.size.grip.is_some() { stretch::MOST + stretch::RUBBER } else { self.config.size };
        let room = if self.size.grip.is_some() { 0 } else { self.config.apps };
        let (now, most) = (rect(&self.layout), rect(&self.plan(&lines(&self.keys_in(room)), full, self.size.shift)));
        let side = if self.config.status { self.side().top } else { i32::MAX };
        RECT { left: now.0.min(most.0), right: now.1.max(most.1), top: now.2.min(most.2).min(side), bottom: top + low as i32 }
    }

    /// The status items show what there is room for.
    pub(super) fn wear(&mut self, form: Form) -> Result<()> {
        self.capsule.form = form;
        let status = self.status.clone();
        self.capsule.show(&self.ui, &status).map(|_| ())
    }

    /// Goes to the size that it should have now.
    pub(super) fn stretch(&mut self) -> Result<()> {
        self.wear(Form::of(self.wanted()))?;
        self.relayout(true)?;
        // Its parts are others now.
        if self.part.take().is_some() {
            self.over_side(stage::pointer())?;
        }
        self.start(Timer::Still, STILL);
        Ok(())
    }

    /// It has its size, so all can be as sharp as it gets, and windows may take the rest
    /// of the screen. They are only resized once.
    pub(super) fn still(&mut self) -> Result<()> {
        if self.size.held.is_some() {
            return Ok(());
        }
        if std::mem::take(&mut self.size.unsaved) {
            self.config.save();
        }
        if std::mem::take(&mut self.size.told) {
            self.config.sized();
        }
        let icon = self.drawn();
        if icon != self.size.drawn {
            self.size.drawn = icon;
            for s in &mut self.slots {
                s.fit(&self.ui, icon)?;
            }
            self.z.InsertScalar(&"I".into(), icon)?;
        }
        self.dress()?;
        self.hold_room(false);
        self.see()?;
        self.glimpse();
        Ok(())
    }

    /// Keeps as much of the screen free as it needs at rest. Nothing if it hides.
    pub(super) fn hold_room(&mut self, again: bool) {
        let size = if self.size.working { self.config.size.min(stretch::SLIM) } else { self.config.size };
        let l = self.plan(&lines(&self.keys()), size, 0.0);
        let top = (self.config.hide == Hide::Never).then(|| self.base - (l.high + self.px(EDGE)).round() as i32);
        if self.size.kept.replace(top) == Some(top) && (!again || top.is_none()) {
            return;
        }
        match top {
            Some(top) => self.windows.reserve(top),
            None => self.windows.free(),
        }
    }

    /// Looks whether a window fills the screen. True if that changes how large it is.
    pub(super) fn work(&mut self) -> bool {
        let on = self.config.slim && self.config.hide == Hide::Never && self.desk.filled();
        if on && !self.size.working {
            // Not from under the pointer.
            self.size.swollen = self.inside.is_some() || self.part.is_some();
        }
        std::mem::replace(&mut self.size.working, on) != on
    }

    /// The pointer is at the dock.
    pub(super) fn near(&mut self) {
        self.stop(Timer::Rested);
        // Not while the pointer is on what can be pulled. It would move away from it.
        if self.size.working && !self.size.swollen && !self.size.edge && self.size.end == 0.0 {
            self.soon(Timer::Swell, OPEN);
        }
    }

    /// Back to its full size, around what the pointer is on.
    pub(super) fn swell(&mut self) -> Result<()> {
        if self.size.swollen || !self.size.working || self.size.grip.is_some() || !(self.inside.is_some() || self.part.is_some()) {
            return Ok(());
        }
        self.swell_now()
    }

    pub(super) fn swell_now(&mut self) -> Result<()> {
        if self.size.swollen || !self.size.working {
            return Ok(());
        }
        let slim = self.layout.clone();
        self.size.swollen = true;
        // The status items change first, as they leave less room then.
        self.wear(Form::of(self.wanted()))?;
        if self.inside.is_some() {
            let x = self.here(stage::pointer()).0;
            let to = slim.same(x, &self.plan(&lines(&self.keys()), self.config.size, 0.0));
            self.size.shift = to.map_or(0.0, |to| x - to);
        }
        self.leave_edge()?;
        self.stretch()
    }

    /// Whether somebody needs it.
    fn used(&self) -> bool {
        self.inside.is_some() || self.part.is_some() || self.size.edge || self.size.end != 0.0 || self.held_open()
    }

    fn held_open(&self) -> bool {
        self.panel.is_some() || self.quick.board.is_some() || self.press.is_some() || self.size.grip.is_some() || self.haul
    }

    /// The pointer left, or something closed.
    pub(super) fn away_soon(&mut self) {
        if self.size.place.peeking() {
            self.start(Timer::Rested, LINGER);
        } else if self.size.swollen {
            self.start(Timer::Rested, CLOSE);
        }
    }

    pub(super) fn rested(&mut self) -> Result<()> {
        if self.used() {
            // For a pointer that is there, leaving starts this again.
            if self.held_open() {
                self.away_soon();
            }
            return Ok(());
        }
        if self.size.place.peeking() {
            self.size.place.peek(false);
            self.present();
        }
        if std::mem::take(&mut self.size.swollen) {
            self.size.shift = 0.0;
            return self.stretch();
        }
        Ok(())
    }

    // ---- By hand ----

    /// Whether the pointer is on the upper edge, which it only is when it comes from
    /// above. From below it is on an icon, which is large then and reaches over it.
    pub(super) fn over_edge(&mut self, x: f32, y: f32) -> bool {
        let l = &self.layout;
        let on = self.inside.is_none() && !self.haul && (l.left..=l.right).contains(&x) && (l.top..l.top + self.px(GRIP)).contains(&y);
        if on {
            if !std::mem::replace(&mut self.size.edge, true) {
                stage::watch_leave(self.windows.input);
            }
            let _ = self.glass.glow(&self.ui, Some((x, l.top)), 0.4);
        } else {
            let _ = self.leave_edge();
        }
        on
    }

    /// Whether the pointer is on one of the ends of the glass.
    pub(super) fn over_end(&mut self, x: f32, y: f32) -> Result<bool> {
        let (l, wide, out) = (&self.layout, self.px(END), self.px(BESIDE));
        let end = if (l.left - out..l.left + wide).contains(&x) { -1.0 } else if (l.right - wide..=l.right + out).contains(&x) { 1.0 } else { 0.0 };
        if end == 0.0 || self.haul || y < l.top {
            return Ok(false);
        }
        if self.size.end != end {
            self.left()?;
            self.stop(Timer::Rested);
            self.size.end = end;
            self.show_handle()?;
            stage::watch_leave(self.windows.input);
        }
        self.glass.glow(&self.ui, Some((x, y)), 0.4)?;
        Ok(true)
    }

    /// A small bar at that end, which stays with it.
    fn show_handle(&mut self) -> Result<()> {
        let ui = &self.ui;
        let size = (HANDLE.0, (self.layout.high / ui.scale * 0.36).round());
        let ink = self.ink();
        self.handle.redraw(ui, size, |c| {
            c.card((0.0, 0.0, size.0, size.1), size.0 / 2.0, &c.color(ink, 0.8)?);
            Ok(())
        })?;
        let (from, inside) = if self.size.end < 0.0 { ("r.L", ui.px(HANDLE.1)) } else { ("r.R", -ui.px(HANDLE.0 + HANDLE.1)) };
        let y = format!("{} - z.S / 2 - {}", layout::low(ui.scale) - (layout::high(0.0, ui.scale) / 2.0), ui.px(size.1 / 2.0));
        ui.follow(&self.handle.visual, "Offset", &format!("Vector3({from} + {inside}, {y}, 0)"), &[("r", &self.rest), ("z", &self.z)])?;
        self.handle.show(ui, true)
    }

    pub(super) fn leave_edge(&mut self) -> Result<()> {
        let end = std::mem::take(&mut self.size.end) != 0.0;
        if end {
            self.handle.show(&self.ui, false)?;
        }
        if std::mem::take(&mut self.size.edge) || end { self.glass.glow(&self.ui, None, 0.0) } else { Ok(()) }
    }

    /// Takes hold of it.
    pub(super) fn grip(&mut self, at: (i32, i32)) -> Result<()> {
        let most = Layout::most(&lines(&self.keys()), self.room(self.config.size, 0.0));
        self.size.grip = Some(Grip { from: (self.layout.icon / self.ui.scale, at.1), moved: false, most, wide: (self.layout.right - self.layout.left, self.config.apps, at.0) });
        self.stop(Timer::Hover);
        self.stop(Timer::Swell);
        self.waiting.remove(&(Timer::Swell as usize));
        Ok(())
    }

    /// Follows the pointer, so that the edge is always right under it.
    pub(super) fn pull_size(&mut self, at: (i32, i32)) -> Result<()> {
        if self.size.end != 0.0 {
            return self.pull_end(at);
        }
        let (x, _) = self.here(at);
        let far = self.px(3.0) as i32;
        let Some(g) = &mut self.size.grip else { return Ok(()) };
        if !g.moved {
            let (dx, dy) = ((at.0 - g.wide.2).abs(), (at.1 - g.from.1).abs());
            if dx.max(dy) < far {
                return Ok(());
            }
            if dx > dy {
                // Sideways means how wide it is, wherever it was taken.
                self.size.edge = false;
                self.size.end = if x < (self.layout.left + self.layout.right) / 2.0 { -1.0 } else { 1.0 };
                self.inside = None;
                self.over = None;
                self.ui.spring(&self.p, "On", 0.0, CALM)?;
                self.show_handle()?;
                return self.pull_end(at);
            }
            g.moved = true;
            // From here on, so that it does not jump by what it took to begin.
            g.from.1 = at.1;
            self.drop_panel();
            self.say(None, "")?;
            // The size that is pulled is the one that is seen.
            self.size.swollen = self.size.working;
            // It bulges a little towards the finger.
            self.ui.spring(&self.p, "On", 0.3, CALM)?;
            let _ = unsafe { RegisterHotKey(Some(self.windows.input), ESCAPE, MOD_NOREPEAT, VK_ESCAPE.0 as u32) };
            self.size.held = Some(self.layout.icon / self.ui.scale);
            self.glimpse();
        }
        let Some(g) = &self.size.grip else { return Ok(()) };
        let raw = g.from.0 + (g.from.1 - at.1) as f32 / self.ui.scale;
        let size = stretch::pulled(raw, g.most);
        self.size.held = Some(size);
        self.p.InsertScalar(&"X".into(), x)?;
        let form = Form::of(size);
        if form != self.capsule.form {
            self.wear(form)?;
            self.capsule.place(&self.ui, self.side().right as f32, true)?;
            self.dress()?;
        }
        // Not in whole pixels, as it moves all the time.
        let icon = self.px(size);
        self.layout = self.plan(&lines(&self.keys()), size, self.size.shift);
        self.z.InsertScalar(&"S".into(), icon)?;
        self.z.InsertScalar(&"G".into(), layout::gap(icon))?;
        self.ui.spring(&self.z, "T", self.layout.to, CALM)?;
        let top = layout::low(self.ui.scale) - layout::high(icon, self.ui.scale);
        self.glass.glow(&self.ui, Some((x, top)), 0.5)?;
        self.say(None, &stretch::name(stretch::rest(size, stretch::MOST)))?;
        self.holder.SetOffset(Vector3 { x: x.round(), y: (top - self.px(12.0)).round(), z: 0.0 })
    }

    /// Makes it narrower or wider, so that its end is always right under the pointer.
    /// Apps move together or apart a little, until there is a place less or more.
    fn pull_end(&mut self, at: (i32, i32)) -> Result<()> {
        let far = self.px(3.0) as i32;
        let end = self.size.end;
        let Some(g) = &mut self.size.grip else { return Ok(()) };
        if !g.moved {
            if (at.0 - g.wide.2).abs() < far {
                return Ok(());
            }
            g.moved = true;
            g.wide.2 = at.0;
            self.drop_panel();
            let _ = unsafe { RegisterHotKey(Some(self.windows.input), ESCAPE, MOD_NOREPEAT, VK_ESCAPE.0 as u32) };
            self.glimpse();
        }
        let Some(g) = &self.size.grip else { return Ok(()) };
        // In the middle of the screen its other end moves as well.
        let middle = ((self.layout.left + self.layout.right) / 2.0 - self.screen.0 as f32 / 2.0 - self.size.shift).abs() < 2.0;
        let to = g.wide.0 + (at.0 - g.wide.2) as f32 * end * if middle { 2.0 } else { 1.0 };
        let (size, all) = (self.wanted(), self.apps.iter().filter(|a| a.group.is_none()).count());
        let wide = |room: usize| {
            let l = self.plan(&lines(&self.keys_in(room)), size, self.size.shift);
            l.right - l.left
        };
        let rooms = (fold::LEAST..all).chain([0]).map(|n| (n, wide(n)));
        let Some((room, rest)) = rooms.min_by(|a, b| (a.1 - to).abs().total_cmp(&(b.1 - to).abs())) else { return Ok(()) };
        if room != self.config.apps {
            self.config.apps = room;
            self.relayout(true)?;
            self.dress()?;
        }
        // Beyond its ends it gives way like rubber.
        let l = &self.layout;
        let over = to - rest;
        let over = if over.abs() < l.pitch { over } else { over.signum() * (l.pitch + self.px(stretch::rubber((over.abs() - l.pitch) / self.ui.scale))) };
        let count = l.whole.0.max(1.0);
        // Never so close that they touch.
        let over = over.max((l.icon - l.pitch) * 0.7 * count);
        for (name, v) in [("N", l.whole.0), ("F", l.whole.1), ("G", l.pitch - l.icon + over / count)] {
            self.z.InsertScalar(&name.into(), v)?;
        }
        let (x, top) = ((at.0 as f32).clamp(l.left, l.right), l.top);
        self.glass.glow(&self.ui, Some((x, top + l.high / 2.0)), 0.5)?;
        let says = if self.gone.is_empty() { "All apps".into() } else { format!("Away: {}", self.gone_names()) };
        self.say(None, &says)?;
        self.holder.SetOffset(Vector3 { x: x.round(), y: (top - self.px(12.0)).round(), z: 0.0 })
    }

    fn grip_ends(&mut self) -> Result<Option<Grip>> {
        let Some(g) = self.size.grip.take() else { return Ok(None) };
        if g.moved {
            let _ = unsafe { UnregisterHotKey(Some(self.windows.input), ESCAPE) };
            self.glass.glow(&self.ui, None, 0.0)?;
            self.say(None, "")?;
        }
        Ok(Some(g))
    }

    pub(super) fn let_go_size(&mut self) -> Result<()> {
        let Some(g) = self.grip_ends()? else { return Ok(()) };
        if self.size.end != 0.0 && g.moved {
            self.size.unsaved = true;
            return self.after_hand();
        }
        let size = self.size.held.take();
        if let Some(size) = size {
            return self.resize(stretch::rest(size, g.most));
        }
        // A second click brings back the usual size.
        let twice = Duration::from_millis(unsafe { GetDoubleClickTime() } as u64);
        if self.size.tapped.replace(Instant::now()).is_some_and(|t| t.elapsed() < twice) {
            self.size.tapped = None;
            if self.size.end != 0.0 {
                self.config.apps = 0;
                self.size.unsaved = true;
                return self.after_hand();
            }
            return self.resize(stretch::NORMAL);
        }
        Ok(())
    }

    /// Escape: it is as it was.
    pub fn cancel_size(&mut self) -> Result<()> {
        let Some(g) = self.grip_ends()? else { return Ok(()) };
        self.config.apps = g.wide.1;
        self.size.held = None;
        self.after_hand()
    }

    /// The user wants icons of this size.
    fn resize(&mut self, size: f32) -> Result<()> {
        if size != self.config.size {
            self.config.size = size;
            self.config.sized();
            self.size.unsaved = true;
        }
        self.after_hand()
    }

    fn after_hand(&mut self) -> Result<()> {
        self.leave_edge()?;
        self.inside = None;
        self.over = None;
        self.ui.spring(&self.p, "On", 0.0, CALM)?;
        self.stretch()?;
        self.away_soon();
        self.over_there()
    }

    /// The pointer may be anywhere, on the dock or not.
    fn over_there(&mut self) -> Result<()> {
        let at = stage::pointer();
        let l = &self.layout;
        let area = RECT { left: l.left as i32, right: l.right as i32, top: self.strip_top() + l.top as i32, bottom: self.base };
        if stage::inside(&area, at) { self.over_dock(at) } else { Ok(()) }
    }

    /// The wheel together with Ctrl.
    pub fn wheel_size(&mut self, by: f32) -> Result<()> {
        if self.size.grip.is_some() {
            return Ok(());
        }
        let most = Layout::most(&lines(&self.keys()), self.room(self.config.size, 0.0));
        self.size.swollen = self.size.working;
        let size = (self.config.size + by * 2.0).round().clamp(stretch::SLIM, most.max(stretch::SLIM));
        if size == self.config.size {
            return Ok(());
        }
        // What the pointer is on stays there.
        let (was, x) = (self.layout.clone(), self.here(stage::pointer()).0);
        self.config.size = size;
        self.size.unsaved = true;
        self.size.told = true;
        let to = was.same(x, &self.plan(&lines(&self.keys()), size, 0.0));
        self.size.shift = to.map_or(0.0, |to| x - to);
        self.stretch()
    }

    // ---- Whether it is there ----

    /// Shows or hides all of it, as things are now.
    pub(super) fn present(&mut self) {
        let on = self.ready && !self.covered && !self.aside;
        let there = on && !self.size.place.away();
        keys::pause(!on);
        let was = std::mem::replace(&mut self.size.shown, there);
        let deep = self.layout.high + self.px(EDGE + DEEP);
        if there {
            self.stop(Timer::Slid);
            self.windows.show(true, self.config.status);
            if self.quick.board.is_none() {
                let _ = self.capsule.glass.root.SetIsVisible(self.config.status);
            }
            let _ = self.ui.glide(&self.root, "Offset.Y", 0.0);
            self.glimpse();
            return;
        }
        self.drop_panel();
        let _ = self.drop_leaving();
        self.behind.0.watch(None, false);
        if on && was {
            self.windows.catch(false);
            let _ = self.ui.spring(&self.root, "Offset.Y", deep, CALM);
            self.start(Timer::Slid, STILL);
        } else if !on || self.size.place.away() && !was {
            // One that still slides away does so to its end.
            if !on {
                self.windows.show(false, false);
            }
            let _ = self.root.SetOffset(Vector3 { x: 0.0, y: if on { deep } else { 0.0 }, z: 0.0 });
        }
    }

    /// Does what the settings say about hiding and about keys.
    pub(super) fn follow_hiding(&mut self) {
        let hides = self.config.hide != Hide::Never;
        keys::hiding(hides);
        keys::watch(self.config.keys);
        // Looking all the time is only for those who want it.
        if hides {
            self.start(Timer::Watch, 1);
        } else {
            self.stop(Timer::Watch);
            if self.size.place.tuck(false) {
                self.present();
            }
        }
    }

    /// Makes way for windows, and comes back when they are gone or it is called.
    pub(super) fn watch(&mut self) -> Result<()> {
        if self.config.hide == Hide::Never {
            return Ok(());
        }
        self.start(Timer::Watch, LOOK);
        // Asked for even when not needed, as it tells about clicks since then.
        let pressed = stage::clicked();
        if !self.ready || self.covered || self.aside {
            return Ok(());
        }
        let l = &self.layout;
        let own = RECT { left: l.left as i32, right: l.right as i32, top: self.strip_top() + l.top as i32, bottom: self.base };
        let side = self.side();
        let places = if self.config.status { vec![own, side] } else { vec![own] };
        let over = self.config.hide == Hide::Always || self.desk.covers(&places);
        if self.size.place.tuck(over) {
            // Not from under the pointer.
            let used = self.used();
            self.size.place.peek(over && used);
            self.present();
            return Ok(());
        }
        let (x, y) = stage::pointer();
        let on = y >= self.edge() && places.iter().any(|p| (p.left..p.right).contains(&x));
        if self.size.call.look(on && self.size.place.away(), pressed) {
            return self.call(CALLED);
        }
        Ok(())
    }

    /// The last row of the screen.
    fn edge(&self) -> i32 {
        #[cfg(debug_assertions)]
        if stage::trying() {
            return self.base - 1;
        }
        self.screen.1 - 1
    }

    /// Brings a dock that hides, for so many milliseconds.
    pub(super) fn call(&mut self, time: u32) -> Result<()> {
        if self.size.place.away() {
            self.size.place.peek(true);
            self.present();
            self.start(Timer::Rested, time);
        }
        Ok(())
    }
}
