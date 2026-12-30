//! The stage: shows the picture at the playhead, and turns pointer movement into drawing,
//! selecting and moving.

use crate::app::{App, Tool};
use crate::pen;
use crate::select::{Frame, Handle, Pull, Under};
use crate::theme::colors;
use eframe::egui::{self, Color32, CursorIcon, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, TextureId, Vec2 as Points, pos2, vec2};
use eframe::wgpu;
use engine::art::Grab;
use engine::corners::{self, Curves};
use engine::project::Placed;
use engine::settings::{BRUSH, ERASER, GAP, HOLD, LINE, ONION, ONION_AFTER, ONION_BEFORE, PRESSURE, SMOOTH, SNAP_POINTS};
use engine::{Change, Color, Command, Drawing, Id, Picture, Place, Shape, evaluate_in};
use geom::brush::{self, Sample, Tip};
use geom::{Affine, Path, Vec2};
use render::{Painter, View};
use std::sync::Arc;

/// How close the pointer has to be to an edge to grab it, in points.
const REACH: f32 = 5.0;
/// Movement smaller than this is still a click.
const STILL: f32 = 3.0;
/// How near something a dragged corner snaps to it, in points.
const SNAP_REACH: f32 = 9.0;
/// How near to being one curve two curves become one, in points.
const UNIFY: f32 = 6.0;

#[derive(Default)]
pub struct Stage {
    painter: Option<Painter>,
    texture: Option<TextureId>,
    /// What the texture shows, so it's only redrawn when that changes.
    drawn: Option<(Picture, View)>,
    /// How big a stage pixel is in points, and which place is in the middle. Fits when `None`.
    zoom: Option<(f32, Vec2)>,
    /// How the stage lies on screen, in points.
    on_screen: Affine,
    /// The same for the timeline being edited, which can be inside a turned or scaled instance.
    within: Affine,
    gesture: Option<Gesture>,
    /// What's being drawn: the command it will be, and its shapes to show until then.
    live: Option<(Command, Arc<Drawing>)>,
    /// Where a dragged corner has snapped to.
    snapped: Option<Vec2>,
    problem: Option<String>,
}

/// Something being done with the pointer held down. Places are on the timeline being edited.
enum Gesture {
    Stroke { samples: Vec<Sample>, erase: bool },
    /// A line, rectangle or oval.
    Span { from: Vec2 },
    /// A selection box.
    Box { from: Vec2 },
    /// Moving what's selected. With `unpick`, letting go without moving takes what's under the
    /// pointer out of the selection.
    Move { from: Vec2, start: Start, unpick: bool },
    Handle { handle: Handle, from: Vec2, frame: Frame, start: Start },
    /// Pulling an edge or corner. With `more`, letting go without moving adds the shape to the
    /// selection, or takes it out.
    Reshape { layer: Id, grab: Grab, from: Vec2, more: bool },
    /// Holds the place that was grabbed.
    Pan { from: Pos2, middle: Vec2 },
}

/// Where the selection was when a drag began.
#[derive(Clone)]
enum Start {
    Shapes(Affine),
    Instances(Vec<(Id, Place)>),
}

impl App {
    /// Fits the stage in the window again.
    pub(crate) fn fit_stage(&mut self) {
        self.stage.zoom = None;
    }
    pub(crate) fn drawing_now(&self) -> bool {
        self.stage.gesture.is_some()
    }
    pub(crate) fn drop_gesture(&mut self) -> bool {
        if self.stage.gesture.is_some() {
            self.stage.snapped = None;
            self.trying = None;
        }
        self.stage.live = None;
        self.stage.gesture.take().is_some()
    }

    pub(crate) fn stage_ui(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame, margin: f32) {
        let c = colors(ui);
        let area = ui.available_rect_before_wrap();
        let response = ui.interact(area, ui.scope_id().with("stage"), Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "Stage"));
        let full_screen = self.full_screen;
        let size = self.project().stage;
        let whole = vec2(size.0 as f32, size.1 as f32);
        let room = (area.size() - Points::splat(margin * 2.0)).max(vec2(1.0, 1.0));
        let fit = ((room.x / whole.x).min(room.y / whole.y), Vec2::new(whole.x / 2.0, whole.y / 2.0));
        if !self.full_screen {
            self.move_stage(ui, &response, area, fit);
        }

        let px = ui.ctx().pixels_per_point();
        let lie = |stage: &mut Stage| {
            let (scale, middle) = stage.zoom.filter(|_| !full_screen).unwrap_or(fit);
            // On whole pixels, so edges stay crisp.
            let snap = |v: f32| (v * px).round() / px;
            let corner = pos2(snap(area.center().x - middle.x * scale), snap(area.center().y - middle.y * scale));
            stage.on_screen = Affine::translate(corner.x, corner.y).mul(&Affine::scale(scale, scale));
            (scale, corner)
        };
        lie(&mut self.stage);
        // Before the picture is drawn, so it shows where the pointer is now and not a step behind.
        let usable = |within: Affine| !full_screen && within.determinant().abs() > 1e-9;
        if usable(self.within()) {
            self.pointer(ui, &response, self.within());
        }
        let (scale, corner) = lie(&mut self.stage);

        let picture = self.picture();
        let view = if self.full_screen {
            View::whole(size, ((whole.x * scale * px).round() as u32, (whole.y * scale * px).round() as u32))
        } else {
            let to_pixels = Affine::scale(px, px).mul(&Affine::translate(-area.min.x, -area.min.y)).mul(&self.stage.on_screen);
            let [r, g, b, _] = c.around_stage.to_array();
            View { size: ((area.width() * px).round() as u32, (area.height() * px).round() as u32), to_pixels, around: Some(Color([r, g, b, 255])) }
        };
        let shown = if self.full_screen { Rect::from_min_size(corner, whole * scale) } else { area };
        self.stage.show(frame, picture, view);
        if let Some(t) = self.stage.texture {
            ui.painter().image(t, shown, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if let Some(why) = &self.stage.problem {
            ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, format!("The stage can't be drawn. {why}"), egui::FontId::proportional(14.0), c.text);
        }
        if self.full_screen {
            if self.playing.is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::None);
            }
            return;
        }
        if usable(self.within()) {
            self.overlay(ui, &response, self.stage.on_screen.mul(&self.within()));
        }
    }

    /// Where the timeline of the scene at `n` lies on the one it was opened in place from.
    fn placed_in_outer(&self, n: usize) -> Affine {
        let step = &self.inside[n];
        let which = n.checked_sub(1).map(|n| self.inside[n].scene);
        let item = self.project().timeline(which).and_then(|t| t.item(step.instance?).map(|(_, i)| i));
        item.and_then(|item| Some(item.instance()?.matrix_at(step.outer_playhead - item.start))).unwrap_or(Affine::IDENTITY)
    }

    /// The outermost timeline that still shows, as a place in `inside`.
    fn first_in_place(&self) -> usize {
        self.inside.iter().rposition(|i| i.instance.is_none()).map_or(0, |n| n + 1)
    }

    /// How the timeline being edited lies on the stage.
    fn within(&self) -> Affine {
        (self.first_in_place()..self.inside.len()).fold(Affine::IDENTITY, |at, n| at.mul(&self.placed_in_outer(n)))
    }

    /// Scrolling and zooming the stage.
    fn move_stage(&mut self, ui: &egui::Ui, response: &egui::Response, area: Rect, fit: (f32, Vec2)) {
        let (scroll, zoom, at) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.pointer.hover_pos()));
        if !response.contains_pointer() || (scroll == Points::ZERO && zoom == 1.0) {
            return;
        }
        let (scale, middle) = self.stage.zoom.unwrap_or(fit);
        let new = (scale * zoom).clamp(0.02, 64.0);
        let mut middle = middle;
        if zoom != 1.0
            && let Some(p) = at
            && let Some(back) = self.stage.on_screen.inverse()
        {
            // The place under the pointer stays under it.
            let off = p - area.center();
            middle = back.apply(Vec2::new(p.x, p.y)) - Vec2::new(off.x, off.y) * (1.0 / new);
        }
        self.stage.zoom = Some((new, middle - Vec2::new(scroll.x, scroll.y) * (1.0 / new)));
    }

    /// What to show on the stage. Inside a scene opened in place, everything around it is faded.
    fn picture(&self) -> Picture {
        const FADED: f32 = 0.3;
        let project = self.project();
        let mut picture = evaluate_in(project, self.which(), self.playhead);
        if self.playing.is_none() && !self.full_screen {
            self.onion(&mut picture.drawings);
        }
        if let Some((_, drawing)) = &self.stage.live {
            // On top of its own layer, under the ones above.
            let timeline = self.timeline();
            let n = timeline.layers.iter().position(|l| l.id == self.layer).unwrap_or(0);
            let at = picture.drawings.iter().position(|p| timeline.item(p.item).is_some_and(|(m, _)| m < n)).unwrap_or(picture.drawings.len());
            picture.drawings.insert(at, Placed::new(drawing.clone(), Affine::IDENTITY, self.layer));
        }
        if let Some(Gesture::Stroke { samples, erase: true }) = &self.stage.gesture
            && let Some(now) = self.drawing_on(self.layer)
        {
            let along = Arc::new(self.outline(samples, true));
            for p in picture.drawings.iter_mut().filter(|p| p.drawing.id == now.id && p.tint.is_none()) {
                p.cut = Some(along.clone());
            }
        }
        // Outer timelines, back to the one that isn't opened in place.
        let mut within = Affine::IDENTITY;
        let mut around: Vec<Placed> = Vec::new();
        for (n, step) in self.inside.iter().enumerate().skip(self.first_in_place()) {
            let which = n.checked_sub(1).map(|n| self.inside[n].scene);
            let outer = evaluate_in(project, which, step.outer_playhead).drawings.into_iter();
            around.extend(
                outer.filter(|p| Some(p.item) != step.instance).map(|p| Placed { at: within.mul(&p.at), alpha: p.alpha * FADED, ..p }),
            );
            within = within.mul(&self.placed_in_outer(n));
        }
        for p in &mut picture.drawings {
            p.at = within.mul(&p.at);
        }
        picture.drawings = around.into_iter().chain(picture.drawings).collect();
        picture
    }

    /// Adds faint views of the cels before and after this one, under the current layer.
    fn onion(&self, drawings: &mut Vec<Placed>) {
        if !self.is_on(ONION) {
            return;
        }
        let timeline = self.timeline();
        let Some((n, layer)) = timeline.layers.iter().enumerate().find(|(_, l)| l.id == self.layer && !l.hidden) else { return };
        let cels: Vec<_> = layer.items.iter().flat_map(|i| i.cels().into_iter().map(|c| (i.start + c.at, i.start + c.at + c.len, i.id, c.drawing))).collect();
        let before = cels.iter().rev().filter(|c| c.1 <= self.playhead).take(self.setting(ONION_BEFORE) as usize);
        let after = cels.iter().filter(|c| c.0 > self.playhead).take(self.setting(ONION_AFTER) as usize);
        let ghost = |k: usize, c: &(engine::Tick, engine::Tick, Id, Arc<Drawing>), tint: [u8; 4]| Placed {
            alpha: 0.38 / (1.0 + 0.7 * k as f32),
            tint: Some(Color(tint)),
            ..Placed::new(c.3.clone(), Affine::IDENTITY, c.2)
        };
        let mut ghosts: Vec<Placed> = before.enumerate().map(|(k, c)| ghost(k, c, [230, 60, 60, 255])).collect();
        ghosts.extend(after.enumerate().map(|(k, c)| ghost(k, c, [40, 160, 80, 255])));
        ghosts.reverse();
        let at = drawings.iter().position(|p| timeline.item(p.item).is_some_and(|(m, _)| m <= n)).unwrap_or(drawings.len());
        drawings.splice(at..at, ghosts);
    }

    fn outline(&self, samples: &[Sample], erase: bool) -> Path {
        let zoom = self.stage_scale();
        let size = self.setting(if erase { ERASER } else { BRUSH }) as f32;
        let smooth = self.setting(SMOOTH) as f32 / 100.0;
        brush::outline(samples, &Tip::round(size), 0.2 + smooth * smooth * 12.0, (0.35 / zoom).clamp(0.05, 0.35))
    }
    /// Points on screen for each stage pixel.
    pub(crate) fn stage_scale(&self) -> f32 {
        self.stage.on_screen.mean_scale().max(1e-3)
    }

    /// Where a place on the timeline being edited is on screen.
    pub fn on_screen(&self, at: Vec2) -> Pos2 {
        crate::select::screen(self.stage.within.apply(at))
    }

    // ----- the pointer ----------------------------------------------------------------------------

    fn pointer(&mut self, ui: &egui::Ui, response: &egui::Response, within: Affine) {
        let ctx = ui.ctx().clone();
        let to_screen = self.stage.on_screen.mul(&within);
        self.stage.within = to_screen;
        let Some(back) = to_screen.inverse() else { return };
        let place = |p: Pos2| back.apply(Vec2::new(p.x, p.y));
        let onto = |p: Vec2| crate::select::screen(to_screen.apply(p));
        let scale = to_screen.mean_scale().max(1e-3);
        let (events, at, keys) = ui.input(|i| (i.events.clone(), i.pointer.latest_pos(), i.modifiers));
        let pressures = self.pen.take();
        let pressures = if self.is_on(PRESSURE) { pressures } else { Vec::new() };
        let over = response.contains_pointer();

        for e in &events {
            let egui::Event::PointerButton { pos, button, pressed: true, .. } = e else { continue };
            if !over || self.stage.gesture.is_some() || self.dialog.is_some() {
                continue;
            }
            if *button == PointerButton::Middle {
                let middle = self.stage.zoom.map_or_else(|| Vec2::new(self.project().stage.0 as f32 / 2.0, self.project().stage.1 as f32 / 2.0), |z| z.1);
                self.stage.zoom = Some((self.stage_scale(), middle));
                self.stage.gesture = Some(Gesture::Pan { from: *pos, middle });
            } else if *button == PointerButton::Primary {
                self.stop();
                ctx.memory_mut(|m| m.stop_text_input());
                self.press(place(*pos), *pos, pressures.first().copied().unwrap_or(1.0), REACH / scale, keys, &onto);
            }
        }
        if let Some(at) = at
            && self.stage.gesture.is_some()
        {
            let moved: Vec<Sample> = pen::path(&events, &pressures).into_iter().map(|(p, f)| Sample::new(place(p), f)).collect();
            self.drag_to(place(at), at, &moved, scale, keys);
            // A click can press and let go within one frame.
            let let_go = events.iter().any(|e| matches!(e, egui::Event::PointerButton { pressed: false, .. }));
            if let_go || !ui.input(|i| i.pointer.any_down()) {
                self.release(place(at), scale, &ctx);
            }
        }
        if response.double_clicked()
            && self.tool == Tool::Select
            && let Some(at) = at
        {
            self.double_click(place(at), REACH / scale);
        }
    }

    fn press(&mut self, at: Vec2, on_screen: Pos2, pressure: f32, reach: f32, keys: egui::Modifiers, onto: &impl Fn(Vec2) -> Pos2) {
        self.commit();
        self.on_stage = true;
        let erase = self.tool == Tool::Eraser || (self.tool == Tool::Brush && self.pen.is_eraser());
        if self.tool != Tool::Select {
            self.picked = None;
            self.selection.clear();
        }
        let draws = matches!(self.tool, Tool::Brush | Tool::Eraser | Tool::Line | Tool::Rectangle | Tool::Oval);
        if draws && !self.may_draw() {
            return;
        }
        self.stage.gesture = match self.tool {
            Tool::Brush | Tool::Eraser => {
                if erase {
                    // Erasing works on the finished drawing.
                    self.finish_merging();
                }
                Some(Gesture::Stroke { samples: vec![Sample::new(at, pressure)], erase })
            }
            Tool::Line | Tool::Rectangle | Tool::Oval => Some(Gesture::Span { from: at }),
            Tool::Bucket => {
                self.run(&Command::Fill { layer: self.layer, frame: self.frame(), at, paint: self.fill, gap: self.setting(GAP) as f32 });
                None
            }
            Tool::Dropper => {
                self.finish_merging();
                self.take_color(at, reach);
                None
            }
            Tool::Select => {
                self.finish_merging();
                self.press_select(at, on_screen, reach, keys, onto)
            }
        };
    }

    fn start(&self) -> Start {
        self.picked.as_ref().map_or_else(|| Start::Instances(self.selected_places()), |p| Start::Shapes(p.by))
    }

    fn press_select(&mut self, at: Vec2, on_screen: Pos2, reach: f32, keys: egui::Modifiers, onto: &impl Fn(Vec2) -> Pos2) -> Option<Gesture> {
        if let Some(frame) = self.selection_frame()
            && let Some(handle) = frame.handle_at(on_screen, onto)
        {
            return Some(Gesture::Handle { handle, from: at, frame, start: self.start() });
        }
        let more = keys.shift || keys.command;
        // Shapes that are already picked can be dragged by any part of them.
        if let Some(p) = &self.picked
            && let Some(back) = p.by.inverse()
            && let Some(n) = engine::art::hit(p.from.shapes(), back.apply(at), reach)
            && p.shapes.contains(&n)
        {
            return Some(Gesture::Move { from: at, start: self.start(), unpick: more });
        }
        match self.under(at, reach) {
            Some(Under::Instance(id)) => {
                self.picked = None;
                if let Some((n, _)) = self.timeline().item(id) {
                    self.layer = self.timeline().layers[n].id;
                }
                let had = self.selection.contains(&id);
                if !had && !more {
                    self.selection.clear();
                }
                if !had {
                    self.selection.push(id);
                }
                Some(Gesture::Move { from: at, start: self.start(), unpick: had && more })
            }
            Some(Under::Edge { layer, grab, .. }) => {
                if !more {
                    self.layer = layer;
                }
                Some(Gesture::Reshape { layer, grab, from: at, more })
            }
            Some(Under::Shape { layer, drawing, shape }) => {
                if more {
                    self.pick_more(layer, &drawing, shape);
                    return None;
                }
                self.pick(layer, drawing, vec![shape]);
                Some(Gesture::Move { from: at, start: self.start(), unpick: false })
            }
            // Thin artwork is hard to hit, so anywhere in the selection's box will do.
            None if self.selection_frame().is_some_and(|f| f.contains(at)) => Some(Gesture::Move { from: at, start: self.start(), unpick: false }),
            None => {
                if !more {
                    self.picked = None;
                    self.selection.clear();
                }
                Some(Gesture::Box { from: at })
            }
        }
    }

    /// Takes the shape under the pointer out of those picked.
    fn unpick(&mut self, at: Vec2, reach: f32) {
        let Some(p) = &mut self.picked else { return };
        let Some(back) = p.by.inverse() else { return };
        if let Some(n) = engine::art::hit(p.from.shapes(), back.apply(at), reach) {
            p.shapes.retain(|s| *s != n);
        }
        if p.shapes.is_empty() {
            self.picked = None;
        }
    }

    /// Adds a shape to those picked, or takes it away.
    fn pick_more(&mut self, layer: Id, drawing: &Arc<Drawing>, shape: usize) {
        let same = self.picked.as_ref().filter(|p| p.from.id == drawing.id && p.by == Affine::IDENTITY);
        let mut shapes = same.map(|p| p.shapes.clone()).unwrap_or_default();
        if shapes.contains(&shape) {
            shapes.retain(|n| *n != shape);
        } else {
            shapes.push(shape);
        }
        self.pick(layer, drawing.clone(), shapes);
    }

    fn double_click(&mut self, at: Vec2, reach: f32) {
        match self.under(at, reach) {
            Some(Under::Instance(id)) => self.enter_in_place(id),
            Some(Under::Shape { layer, drawing, shape }) => {
                let shapes = self.with_outline(&drawing, shape);
                self.pick(layer, drawing, shapes);
            }
            Some(Under::Edge { .. }) => {}
            None => self.leave_scene(),
        }
    }

    fn drag_to(&mut self, at: Vec2, on_screen: Pos2, moved: &[Sample], scale: f32, keys: egui::Modifiers) {
        let Some(mut gesture) = self.stage.gesture.take() else { return };
        match &mut gesture {
            Gesture::Pan { from, middle } => {
                let by = (*from - on_screen) / self.stage_scale();
                self.stage.zoom = Some((self.stage_scale(), *middle + Vec2::new(by.x, by.y)));
            }
            Gesture::Stroke { samples, erase } => {
                for s in moved {
                    if samples.last().is_none_or(|l| l.at.distance(s.at) * scale > 0.75) {
                        samples.push(*s);
                    }
                }
                if !*erase {
                    let path = self.outline(samples, false);
                    self.try_drawing(vec![Shape::fill(path, self.fill)]);
                }
            }
            Gesture::Span { from } => {
                let shapes = if from.distance(at) * scale < STILL { Vec::new() } else { self.span(*from, at, keys) };
                self.try_drawing(shapes);
            }
            Gesture::Box { .. } => {}
            Gesture::Move { from, start, .. } => {
                let mut by = at - *from;
                if keys.shift {
                    by = if by.x.abs() > by.y.abs() { Vec2::new(by.x, 0.0) } else { Vec2::new(0.0, by.y) };
                }
                if self.trying.is_some() || by.length() * scale >= STILL {
                    let moved = |p: &Place| Place { at: p.at + by, ..*p };
                    self.try_moving(start, &Affine::translate(by.x, by.y), moved);
                }
            }
            Gesture::Handle { handle, from, frame, start } => match frame.pull(*handle, *from, at, keys.shift) {
                Pull::Turn(degrees) => {
                    let c = frame.center();
                    let turn = Affine::translate(c.x, c.y).mul(&Affine::rotate(degrees.to_radians())).mul(&Affine::translate(-c.x, -c.y));
                    self.try_moving(start, &turn, |p| Place { turn: p.turn + degrees, at: turn.apply(p.at), ..*p });
                }
                Pull::Scale { by, fixed } => {
                    let local = Affine::translate(fixed.x, fixed.y).mul(&Affine::scale(by.x, by.y)).mul(&Affine::translate(-fixed.x, -fixed.y));
                    let whole = frame.at.mul(&local).mul(&frame.at.inverse().unwrap_or(Affine::IDENTITY));
                    self.try_moving(start, &whole, |p| Place { scale: Vec2::new(p.scale.x * by.x, p.scale.y * by.y), at: whole.apply(p.at), ..*p });
                }
            },
            Gesture::Reshape { layer, grab, from, .. } => {
                let by = at - *from;
                if self.trying.is_some() || by.length() * scale >= STILL {
                    self.layer = *layer;
                    self.picked = None;
                    self.pull(*layer, *grab, by, scale, keys);
                }
            }
        }
        self.stage.gesture = Some(gesture);
    }

    /// Pulls an edge or corner as far as `by`, or to what it snaps to near there. Holding Shift
    /// keeps the curves on a corner as they are next to it, and Command turns snapping off.
    fn pull(&mut self, layer: Id, grab: Grab, by: Vec2, scale: f32, keys: egui::Modifiers) {
        let frame = self.frame();
        let mut by = by;
        self.stage.snapped = None;
        if let Grab::Corner(p) = grab
            && self.is_on(SNAP_POINTS)
            && !keys.command
            && let Some(item) = self.settled_timeline().layer(layer).and_then(|l| l.item_at(self.playhead))
            && let Some(drawing) = item.drawing_at(self.playhead)
            && let Some(snap) = corners::snap(drawing.shapes(), p, p + by, SNAP_REACH / scale)
        {
            by = snap.at() - p;
            self.stage.snapped = Some(snap.at());
        }
        // A point that has joined something has to stay a point.
        let unify = if self.stage.snapped.is_some() { 0.0 } else { UNIFY / scale };
        let curves = if keys.shift { Curves::Stiff } else { Curves::Flow { unify } };
        self.try_out(Command::Reshape { layer, frame, grab, by, curves });
    }

    fn try_moving(&mut self, start: &Start, by: &Affine, place: impl Fn(&Place) -> Place) {
        match start {
            Start::Shapes(was) => {
                if let Some(p) = &self.picked {
                    self.try_out(p.command(Change::Move(by.mul(was))));
                }
            }
            Start::Instances(all) => {
                let places = all.iter().map(|(id, p)| (*id, place(p))).collect();
                self.try_out(Command::SetPlaces { places, frame: self.frame() });
            }
        }
    }

    /// Shows new shapes on the current layer without merging them yet.
    fn try_drawing(&mut self, shapes: Vec<Shape>) {
        let drawing = Arc::new(Drawing::new(shapes.clone()));
        let command = Command::Draw { layer: self.layer, frame: self.frame(), hold: self.setting(HOLD), shapes };
        self.stage.live = Some((command, drawing));
    }
    /// Says why if the current layer can't be drawn on here.
    fn may_draw(&mut self) -> bool {
        let nothing = Command::Draw { layer: self.layer, frame: self.frame(), hold: 1, shapes: Vec::new() };
        let refused = nothing.draw_loosely(self.project()).err();
        refused.map(|why| self.say(why.0)).is_none()
    }

    /// The shapes a drag with the line, rectangle or oval tool makes.
    fn span(&self, from: Vec2, to: Vec2, keys: egui::Modifiers) -> Vec<Shape> {
        let mut by = to - from;
        let width = self.setting(LINE) as f32;
        if self.tool == Tool::Line {
            if keys.shift {
                let step = std::f32::consts::FRAC_PI_4;
                let angle = (by.y.atan2(by.x) / step).round() * step;
                by = Vec2::new(angle.cos(), angle.sin()) * by.length();
            }
            return vec![Shape::line(Path::line(from, from + by), self.line, width)];
        }
        if keys.shift {
            let side = by.x.abs().max(by.y.abs());
            by = Vec2::new(side.copysign(by.x), side.copysign(by.y));
        }
        let r = geom::Rect::from_points(from, from + by);
        let mut path = match self.tool {
            Tool::Oval => Path::ellipse(r.center().x, r.center().y, r.width() / 2.0, r.height() / 2.0),
            _ => Path::rect(r.min.x, r.min.y, r.width(), r.height()),
        };
        path.close_explicitly();
        let fill = self.with_fill.then(|| Shape::fill(path.clone(), self.fill));
        fill.into_iter().chain(self.with_line.then(|| Shape::line(path.clone(), self.line, width))).collect()
    }

    fn release(&mut self, at: Vec2, scale: f32, ctx: &egui::Context) {
        match self.stage.gesture.take() {
            Some(Gesture::Stroke { samples, erase: true }) => {
                let along = self.outline(&samples, true);
                if self.drawing_on(self.layer).is_some() && !along.is_empty() {
                    self.run(&Command::Erase { layer: self.layer, frame: self.frame(), along });
                }
            }
            Some(Gesture::Stroke { .. } | Gesture::Span { .. }) => {
                if let Some((command, _)) = self.stage.live.take()
                    && matches!(&command, Command::Draw { shapes, .. } if shapes.iter().any(|s| !s.path.is_empty()))
                {
                    self.draw_later(command, ctx);
                }
            }
            Some(Gesture::Box { from }) => {
                if from.distance(at) * scale >= STILL {
                    self.pick_box(geom::Rect::from_points(from, at));
                }
            }
            Some(Gesture::Move { unpick, .. }) if self.trying.is_none() => match self.under(at, REACH / scale) {
                // A click on nothing, inside the selection's box.
                None => {
                    self.picked = None;
                    self.selection.clear();
                }
                Some(Under::Instance(id)) if unpick => self.selection.retain(|i| *i != id),
                Some(_) if unpick => self.unpick(at, REACH / scale),
                Some(_) => {}
            },
            Some(Gesture::Move { .. } | Gesture::Handle { .. }) => self.commit(),
            Some(Gesture::Reshape { more, .. }) => {
                self.stage.snapped = None;
                // Without a drag, it was a click on the shape.
                if self.trying.is_some() {
                    self.commit();
                } else if let Some(Under::Edge { layer, drawing, .. }) = self.under(at, REACH / scale)
                    && let Some(shape) = engine::art::hit(drawing.shapes(), at, REACH / scale)
                {
                    if more { self.pick_more(layer, &drawing, shape) } else { self.pick(layer, drawing, vec![shape]) }
                }
            }
            Some(Gesture::Pan { .. }) | None => {}
        }
    }

    fn take_color(&mut self, at: Vec2, reach: f32) {
        let picture = evaluate_in(self.project(), self.which(), self.playhead);
        let found = picture.drawings.iter().rev().find_map(|p| {
            let local = p.at.inverse()?.apply(at);
            let n = engine::art::hit(p.drawing.shapes(), local, reach)?;
            p.drawing.shapes().get(n).map(|s| (s.paint, s.width.is_some()))
        });
        match found {
            Some((paint, true)) => self.line = paint,
            Some((paint, false)) => self.fill = paint,
            None => self.say("There's no color there to pick up."),
        }
    }

    // ----- what's drawn over the picture ----------------------------------------------------------

    fn overlay(&self, ui: &egui::Ui, response: &egui::Response, to_screen: Affine) {
        let Some(back) = to_screen.inverse() else { return };
        let place = |p: Pos2| back.apply(Vec2::new(p.x, p.y));
        let onto = &|p: Vec2| crate::select::screen(to_screen.apply(p));
        let scale = to_screen.mean_scale().max(1e-3);
        let at = ui.input(|i| i.pointer.latest_pos()).filter(|_| response.contains_pointer());
        let c = colors(ui);
        let paint = ui.painter().with_clip_rect(response.rect);
        if self.playing.is_some() {
            return;
        }
        if let Some(p) = &self.picked
            && !matches!(self.stage.gesture, Some(Gesture::Move { .. } | Gesture::Handle { .. }))
        {
            for s in p.shapes.iter().filter_map(|n| p.from.shapes().get(*n)) {
                for l in s.path.flatten(&p.by, 0.5 / scale) {
                    let points: Vec<Pos2> = l.points.iter().map(|q| onto(*q)).collect();
                    let line = Stroke::new(1.5, c.accent);
                    paint.add(if l.closed { egui::Shape::closed_line(points, line) } else { egui::Shape::line(points, line) });
                }
            }
        }
        self.motion_path(&paint, c.accent, onto);
        if self.tool == Tool::Select {
            let handles = !matches!(self.stage.gesture, Some(Gesture::Move { .. }));
            if self.selection.len() > 1 {
                for id in &self.selection {
                    if let Some(f) = self.instance_frame(*id) {
                        f.draw(&paint, c.accent, false, onto);
                    }
                }
            } else if let Some(mut f) = self.selection_frame() {
                if let Some((Command::ChangeShapes { change: Change::Move(by), .. }, _)) = &self.trying {
                    f.at = *by;
                }
                f.draw(&paint, c.accent, handles, onto);
            }
        }
        if let Some(Gesture::Box { from }) = &self.stage.gesture
            && let Some(at) = at
        {
            paint.rect(Rect::from_two_pos(onto(*from), at), 0, c.accent.gamma_multiply(0.12), Stroke::new(1.0, c.accent), StrokeKind::Inside);
        }

        if let Some(p) = self.stage.snapped {
            paint.circle(onto(p), 6.0, Color32::TRANSPARENT, Stroke::new(3.5, Color32::WHITE));
            paint.circle(onto(p), 6.0, Color32::TRANSPARENT, Stroke::new(2.0, c.accent));
        }

        let Some(at) = at else { return };
        let cursor = match self.tool {
            Tool::Brush | Tool::Eraser => {
                let size = self.setting(if self.tool == Tool::Eraser { ERASER } else { BRUSH }) as f32 * scale / 2.0;
                paint.circle_stroke(at, size.max(1.5), Stroke::new(2.0, Color32::from_white_alpha(170)));
                paint.circle_stroke(at, size.max(1.5), Stroke::new(1.0, Color32::from_black_alpha(200)));
                if size < 4.0 { CursorIcon::Crosshair } else { CursorIcon::None }
            }
            Tool::Line | Tool::Rectangle | Tool::Oval | Tool::Bucket | Tool::Dropper => CursorIcon::Crosshair,
            Tool::Select if self.stage.gesture.is_some() => return,
            Tool::Select => match self.selection_frame().and_then(|f| f.handle_at(at, onto)) {
                Some(Handle::Turn) => CursorIcon::Grab,
                Some(Handle::Scale(x, y)) => match (x, y) {
                    (0, _) => CursorIcon::ResizeVertical,
                    (_, 0) => CursorIcon::ResizeHorizontal,
                    _ if x == y => CursorIcon::ResizeNwSe,
                    _ => CursorIcon::ResizeNeSw,
                },
                None => match self.under(place(at), REACH / scale) {
                    Some(Under::Edge { grab, .. }) if self.picked.is_none() => {
                        self.show_grab(&paint, c.accent, grab, onto);
                        CursorIcon::PointingHand
                    }
                    Some(_) => CursorIcon::Move,
                    None if self.selection_frame().is_some_and(|f| f.contains(place(at))) => CursorIcon::Move,
                    None => CursorIcon::Default,
                },
            },
        };
        ui.ctx().set_cursor_icon(cursor);
    }

    /// Lights up the edge or corner a drag would pull.
    fn show_grab(&self, paint: &egui::Painter, color: Color32, grab: Grab, onto: &impl Fn(Vec2) -> Pos2) {
        match grab {
            Grab::Corner(p) => {
                paint.circle(onto(p), 4.0, Color32::WHITE, Stroke::new(1.5, color));
            }
            Grab::Edge(curve, _) => {
                let points = (0..=24).map(|k| onto(geom::walk::cubic_point(&curve, k as f32 / 24.0))).collect();
                paint.add(egui::Shape::line(points, Stroke::new(2.0, color)));
            }
        }
    }

    /// The path a tweened instance takes, with a dot for each frame.
    fn motion_path(&self, paint: &egui::Painter, color: Color32, onto: &impl Fn(Vec2) -> Pos2) {
        let [one] = self.selection.as_slice() else { return };
        let rate = self.project().rate;
        let Some((_, item)) = self.timeline().item(*one) else { return };
        let Some(i) = item.instance().filter(|i| i.keys.len() > 1) else { return };
        let frames = rate.frame_at(item.len).min(2000);
        let points: Vec<Pos2> = (0..frames).map(|f| onto(i.place_at(rate.frames(f)).at)).collect();
        for p in &points {
            paint.circle_filled(*p, 1.8, color.gamma_multiply(0.8));
        }
        paint.add(egui::Shape::line(points, Stroke::new(1.0, color.gamma_multiply(0.5))));
        for k in &i.keys {
            let p = onto(k.place.at);
            let r = 4.5;
            let diamond = vec![p + vec2(0.0, -r), p + vec2(r, 0.0), p + vec2(0.0, r), p + vec2(-r, 0.0)];
            paint.add(egui::Shape::convex_polygon(diamond, Color32::WHITE, Stroke::new(1.5, color)));
        }
    }
}

impl Stage {
    fn show(&mut self, frame: &eframe::Frame, picture: Picture, view: View) {
        if self.drawn.as_ref().is_some_and(|(p, v)| *p == picture && *v == view) {
            return;
        }
        let Some(gpu) = frame.wgpu_render_state() else { return };
        self.problem = self.redraw(gpu, &picture, &view).err();
        self.drawn = Some((picture, view));
    }

    fn redraw(&mut self, gpu: &eframe::egui_wgpu::RenderState, picture: &Picture, view: &View) -> Result<(), String> {
        let painter = match &mut self.painter {
            Some(p) => p,
            none => none.insert(Painter::new(&gpu.device)?),
        };
        painter.draw(&gpu.device, &gpu.queue, picture, view)?;
        let resized = self.drawn.as_ref().is_none_or(|(_, v)| v.size != view.size);
        let Some(texture) = painter.view().filter(|_| resized) else { return Ok(()) };
        let mut renderer = gpu.renderer.write();
        match self.texture {
            Some(id) => renderer.update_egui_texture_from_wgpu_texture(&gpu.device, texture, wgpu::FilterMode::Linear, id),
            None => self.texture = Some(renderer.register_native_texture(&gpu.device, texture, wgpu::FilterMode::Linear)),
        }
        Ok(())
    }
}
