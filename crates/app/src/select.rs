//! What's selected on the stage, and the box around it with handles to scale and turn it.

use crate::app::App;
use eframe::egui::{self, Pos2, Stroke, pos2, vec2};
use engine::art::{self, Grab};
use engine::{Change, Command, Drawing, Id, Kind, Place, Shape, groups};
use geom::{Affine, Rect, Vec2};
use std::sync::Arc;

/// Shapes picked up from a drawing, with all their places in that drawing's own space. They're kept apart from the drawing they came from until
/// something else is selected, so passing over other shapes on the way does no damage.
#[derive(Clone)]
pub struct Picked {
    pub layer: Id,
    pub frame: i64,
    /// The drawing before any of this. A selection box cuts it, but only here so far.
    pub from: Arc<Drawing>,
    pub shapes: Vec<usize>,
    /// How far they've been moved since.
    pub by: Affine,
    /// The drawing in the project that shows all this. If it's another one now, this is stale.
    pub now: Id,
}

impl Picked {
    pub fn bounds(&self) -> Rect {
        self.shapes.iter().filter_map(|n| self.from.shapes().get(*n)).fold(Rect::EMPTY, |r, s| r.union(&s.bounds()))
    }
    /// The same shapes, taking where they've been moved to as where they are.
    pub fn put_down(mut self) -> Picked {
        if self.by != Affine::IDENTITY {
            let (all, shapes) = art::put_down(self.from.shapes(), &self.shapes, &self.moved().collect::<Vec<_>>());
            self.shapes = shapes;
            self.from = Arc::new(Drawing::new(all));
            self.by = Affine::IDENTITY;
        }
        self
    }
    /// The shapes where they are now.
    pub fn moved(&self) -> impl Iterator<Item = Shape> {
        self.shapes.iter().filter_map(|n| self.from.shapes().get(*n)).map(|s| s.transformed(&self.by))
    }
    pub fn command(&self, change: Change) -> Command {
        Command::ChangeShapes { layer: self.layer, frame: self.frame, from: self.from.clone(), shapes: self.shapes.clone(), change }
    }
}

/// The box around the selection: a rectangle in its own space, and how that lies on the timeline
/// being edited.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub rect: Rect,
    pub at: Affine,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    /// Which sides it moves: -1 for left or top, 1 for right or bottom, 0 for neither.
    Scale(i8, i8),
    Turn,
}

const SCALES: [(i8, i8); 8] = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)];
const GRIP: f32 = 7.0;
const STALK: f32 = 22.0;

impl Frame {
    fn point(&self, x: i8, y: i8) -> Vec2 {
        let side = |v: i8, a: f32, b: f32| match v {
            -1 => a,
            0 => (a + b) / 2.0,
            _ => b,
        };
        Vec2::new(side(x, self.rect.min.x, self.rect.max.x), side(y, self.rect.min.y, self.rect.max.y))
    }
    pub fn contains(&self, at: Vec2) -> bool {
        self.at.inverse().is_some_and(|back| self.rect.contains(back.apply(at)))
    }
    pub fn center(&self) -> Vec2 {
        self.at.apply(self.point(0, 0))
    }
    /// Where the turning handle is on screen.
    fn stalk(&self, to_screen: &impl Fn(Vec2) -> Pos2) -> (Pos2, Pos2) {
        let top = to_screen(self.at.apply(self.point(0, -1)));
        let out = top - to_screen(self.center());
        let out = if out.length() > 1.0 { out.normalized() } else { vec2(0.0, -1.0) };
        (top, top + out * STALK)
    }
    pub fn handle_at(&self, p: Pos2, to_screen: &impl Fn(Vec2) -> Pos2) -> Option<Handle> {
        if self.stalk(to_screen).1.distance(p) <= GRIP {
            return Some(Handle::Turn);
        }
        let near = |(x, y): &(i8, i8)| to_screen(self.at.apply(self.point(*x, *y))).distance(p);
        let best = SCALES.iter().filter(|s| near(s) <= GRIP).min_by(|a, b| near(a).total_cmp(&near(b)))?;
        Some(Handle::Scale(best.0, best.1))
    }
    pub fn draw(&self, paint: &egui::Painter, color: egui::Color32, handles: bool, to_screen: &impl Fn(Vec2) -> Pos2) {
        let corner = |x, y| to_screen(self.at.apply(self.point(x, y)));
        let around = vec![corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)];
        paint.add(egui::Shape::closed_line(around, Stroke::new(1.0, color)));
        if !handles {
            return;
        }
        let (top, knob) = self.stalk(to_screen);
        paint.line_segment([top, knob], Stroke::new(1.0, color));
        paint.circle(knob, 4.5, egui::Color32::WHITE, Stroke::new(1.5, color));
        for (x, y) in SCALES {
            let r = egui::Rect::from_center_size(corner(x, y), vec2(8.0, 8.0));
            paint.rect(r, 1, egui::Color32::WHITE, Stroke::new(1.5, color), egui::StrokeKind::Middle);
        }
    }

    /// What dragging a handle does: how much it scales each way with the opposite side staying
    /// put, or the middle with `centered`, or how far it turns.
    pub fn pull(&self, handle: Handle, from: Vec2, to: Vec2, even: bool, centered: bool) -> Pull {
        match handle {
            Handle::Turn => {
                let (a, b) = (from - self.center(), to - self.center());
                let turn = (a.cross(b).atan2(a.dot(b))).to_degrees();
                Pull::Turn(if even { (turn / 15.0).round() * 15.0 } else { turn })
            }
            Handle::Scale(x, y) => {
                let fixed = if centered { self.point(0, 0) } else { self.point(-x, -y) };
                let back = self.at.inverse().unwrap_or(Affine::IDENTITY);
                let (was, is) = (self.point(x, y) - fixed, back.apply(to) - back.apply(from));
                let along = |side: i8, was: f32, is: f32| if side == 0 || was.abs() < 1e-3 { 1.0 } else { keep_off_zero((was + is) / was) };
                let mut by = Vec2::new(along(x, was.x, is.x), along(y, was.y, is.y));
                if even {
                    let most = if x == 0 || (y != 0 && by.y.abs() > by.x.abs()) { by.y } else { by.x };
                    by = Vec2::new(most, most);
                }
                Pull::Scale { by, fixed }
            }
        }
    }
}

/// Scaling to exactly nothing can't be undone by scaling back.
fn keep_off_zero(v: f32) -> f32 {
    if v.abs() < 0.01 { 0.01_f32.copysign(v) } else { v }
}

#[derive(Clone, Copy, Debug)]
pub enum Pull {
    /// `fixed` is in the box's own space.
    Scale { by: Vec2, fixed: Vec2 },
    Turn(f32),
}

/// What's under the pointer on the stage.
pub enum Under {
    /// An instance, video, image or tweened drawing, which moves as a whole.
    Item(Id),
    Shape { layer: Id, drawing: Arc<Drawing>, shape: usize },
    /// The edge or corner of a shape.
    Edge { layer: Id, drawing: Arc<Drawing>, grab: Grab },
}

impl App {
    /// The drawing showing on a layer at the playhead.
    pub(crate) fn drawing_on(&self, layer: Id) -> Option<Arc<Drawing>> {
        self.timeline().layer(layer)?.item_at(self.playhead)?.drawing_at(self.playhead).cloned()
    }

    /// How a layer's drawing lies on the timeline at the playhead. Only tweens and effects put one
    /// anywhere but where it was drawn.
    pub(crate) fn drawing_lies(&self, layer: Id) -> Affine {
        let now = self.project().rate.frames(self.frame());
        let Some(l) = self.timeline().layer(layer) else { return Affine::IDENTITY };
        match l.item_at(self.playhead) {
            Some(i) => self.lies_at(i, now),
            None => {
                let moved = |e| engine::effects::moved(e, now, self.project().stage);
                moved(&self.timeline().effects).mul(&moved(&l.effects))
            }
        }
    }
    /// How a drawing on the timeline being edited lies at a moment.
    pub(crate) fn lies_at(&self, item: &engine::Item, t: engine::Tick) -> Affine {
        let own = item.motion().map_or(Affine::IDENTITY, |m| m.matrix_at(t - item.start));
        self.timeline().moved_by_effects(item, t, self.project().stage).mul(&own)
    }
    /// Where the effects on an item put it at the playhead, on top of its own place.
    pub(crate) fn moved(&self, id: Id) -> Affine {
        let now = self.project().rate.frames(self.frame());
        let item = self.timeline().item(id).map(|(_, i)| i);
        item.map_or(Affine::IDENTITY, |i| self.timeline().moved_by_effects(i, now, self.project().stage))
    }
    /// The other way: turns places on the timeline into places in the layer's drawing.
    pub(crate) fn drawing_from(&self, layer: Id) -> Affine {
        self.drawing_lies(layer).inverse().unwrap_or(Affine::IDENTITY)
    }
    /// Whether what a layer shows now moves in one piece.
    pub(crate) fn moves_whole(&self, layer: Id) -> bool {
        let item = self.timeline().layer(layer).and_then(|l| l.item_at(self.playhead));
        item.is_some_and(|i| i.motion().is_some() && self.shaping != Some(i.id))
    }
    /// Lets the shapes of a tweened drawing be changed one by one.
    pub(crate) fn edit_shapes(&mut self, item: Id) {
        self.stop();
        self.picked = None;
        self.selection = vec![item];
        self.follow_selected_layer();
        self.selection.clear();
        self.tool = crate::Tool::Select;
        self.on_stage = true;
        self.shaping = Some(item);
        self.say("You can change its shapes now. Press Esc to go back to moving it.");
    }

    /// Shapes stay picked only while the drawing they're in is still the one that shows.
    pub(crate) fn drop_stale_picks(&mut self) {
        // Selecting something else, or leaving the drawing, ends working on its shapes.
        let there = |id| self.timeline().item(id).is_some_and(|(_, i)| i.tween.is_some() && i.contains(self.playhead));
        if self.trying.is_none() && self.shaping.is_some_and(|id| !self.selection.is_empty() || !there(id)) {
            self.shaping = None;
        }
        let Some(p) = &self.picked else { return };
        // While they're being dragged the drawing keeps changing.
        if self.trying.is_none() && (p.frame != self.frame() || self.drawing_on(p.layer).is_none_or(|d| d.id != p.now)) {
            self.picked = None;
        }
    }

    pub(crate) fn pick(&mut self, layer: Id, from: Arc<Drawing>, shapes: Vec<usize>) {
        let Some(now) = self.drawing_on(layer) else { return };
        self.layer = layer;
        self.selection.clear();
        // Swatches go to whichever kind was picked, if it's all one kind.
        let lines = shapes.iter().filter(|n| from.shapes().get(**n).is_some_and(|s| s.width.is_some())).count();
        if lines == 0 || lines == shapes.len() {
            self.coloring_lines = lines > 0;
        }
        if !shapes.is_empty() {
            self.shaping = self.timeline().layer(layer).and_then(|l| l.item_at(self.playhead)).filter(|i| i.tween.is_some()).map(|i| i.id);
        }
        self.picked = (!shapes.is_empty()).then(|| Picked { layer, frame: self.frame(), from, shapes, by: Affine::IDENTITY, now: now.id });
    }

    /// Shows what a change to the picked shapes would do, without making it yet.
    pub(crate) fn try_picked(&mut self, change: Change) {
        let Some(p) = self.picked.take() else { return };
        let p = if matches!(change, Change::Move(_)) { p } else { p.put_down() };
        self.try_out(p.command(change));
        self.picked = Some(p);
    }

    /// Changes the picked shapes. Moves are remembered, so a later one starts from the original.
    pub(crate) fn change_picked(&mut self, change: Change) {
        let Some(mut p) = self.picked.take() else { return };
        let (moved, deleted) = (matches!(change, Change::Move(_)), matches!(change, Change::Delete));
        if let Change::Move(by) = &change {
            p.by = *by;
        } else {
            p = p.put_down();
        }
        let Some(done) = self.run_for(&p.command(change)) else { return };
        let Some(now) = self.drawing_on(p.layer).filter(|_| !deleted) else { return };
        if !moved {
            (p.from, p.shapes) = (now.clone(), done.shapes);
        }
        p.now = now.id;
        self.picked = Some(p);
    }

    /// The box around whatever is selected on the stage.
    pub(crate) fn selection_frame(&self) -> Option<Frame> {
        if let Some(p) = &self.picked {
            let rect = p.bounds();
            return (rect.width() + rect.height() > 0.0).then_some(Frame { rect, at: self.drawing_lies(p.layer).mul(&p.by) });
        }
        let [one] = self.selection.as_slice() else { return None };
        self.instance_frame(*one)
    }

    pub(crate) fn instance_frame(&self, id: Id) -> Option<Frame> {
        let p = self.project();
        let timeline = self.timeline();
        let (n, item) = timeline.item(id)?;
        item.motion().filter(|_| item.contains(self.playhead) && !timeline.layers[n].hidden)?;
        let now = p.rate.frames(self.frame());
        let t = now - item.start;
        let rect = match &item.kind {
            Kind::Instance(i) => p.scene_bounds(i.scene, i.scene_time(t, p.scene_len(i.scene), p.rate.frame())),
            Kind::Clip(c) => p.media(c.media).map(|m| Rect::new(0.0, 0.0, m.size.0 as f32, m.size.1 as f32))?,
            Kind::Title(t) => t.bounds(),
            Kind::Cel(_) | Kind::Group(_) => item.drawing_at(self.playhead)?.bounds().fold(Rect::EMPTY, |a, b| a.union(&b)),
        };
        (!rect.is_empty()).then(|| Frame { rect, at: self.lies_at(item, now) })
    }

    /// Whether it's a video or image covering the whole stage, which is easy to move by mistake.
    pub(crate) fn is_backdrop(&self, id: Id) -> bool {
        let is_clip = self.timeline().item(id).is_some_and(|(_, i)| i.clip().is_some());
        let (w, h) = self.project().stage;
        let corners = [(0.0, 0.0), (w as f32, 0.0), (0.0, h as f32), (w as f32, h as f32)];
        let inside = |f: &Frame, (x, y): (f32, f32)| {
            let Some(p) = f.at.inverse().map(|back| back.apply(Vec2::new(x, y))) else { return false };
            // Rounding can leave a corner just outside.
            p.x >= f.rect.min.x - 1.0 && p.x <= f.rect.max.x + 1.0 && p.y >= f.rect.min.y - 1.0 && p.y <= f.rect.max.y + 1.0
        };
        is_clip && self.instance_frame(id).is_some_and(|f| corners.into_iter().all(|c| inside(&f, c)))
    }

    /// The places of the selected items at the playhead.
    pub(crate) fn selected_places(&self) -> Vec<(Id, Place)> {
        let now = self.project().rate.frames(self.frame());
        self.selected().filter_map(|i| Some((i.id, i.motion().filter(|_| i.contains(now))?.place_at(now - i.start)))).collect()
    }

    /// The topmost thing at a place on the timeline being edited.
    pub(crate) fn under(&self, at: Vec2, reach: f32) -> Option<Under> {
        let picture = self.shown_now();
        let timeline = self.timeline();
        for (_, p) in picture.drawings.iter().enumerate().rev().filter(|(n, _)| !picture.is_masked(*n, at)) {
            let Some((n, item)) = timeline.item(p.item) else { continue };
            let Some(back) = p.at.inverse() else { continue };
            let (local, reach) = (back.apply(at), reach / p.at.mean_scale().max(1e-3));
            let layer = timeline.layers[n].id;
            let open = self.opened_on(layer);
            let hit = groups::hit(p.drawing.shapes(), local, reach, open);
            if item.motion().is_some() && self.shaping != Some(item.id) {
                let title = item.title().is_some_and(|t| t.bounds().contains(local));
                if hit.is_some() || title || p.drawing.still().is_some_and(|s| s.within(local).is_some()) {
                    return Some(Under::Item(item.id));
                }
                continue;
            }
            let drawing = p.drawing.clone();
            // Only what's loose can be pulled at. A group that covers it is in the way.
            if hit.is_none_or(|n| drawing.shapes()[n].groups == open)
                && let Some(grab) = art::grab(drawing.shapes(), local, reach, open)
            {
                return Some(Under::Edge { layer, drawing, grab });
            }
            if let Some(shape) = hit {
                return Some(Under::Shape { layer, drawing, shape });
            }
        }
        None
    }

    /// Picks what a selection box covers, cutting any shapes that cross it.
    pub(crate) fn pick_box(&mut self, area: Rect) {
        self.picked = None;
        self.selection.clear();
        if area.is_empty() {
            return;
        }
        let whole = self.moves_whole(self.layer);
        let within = geom::Path::rect(area.min.x, area.min.y, area.width(), area.height()).transformed(&self.drawing_from(self.layer));
        if let Some(d) = self.drawing_on(self.layer).filter(|_| !whole && self.timeline().layer(self.layer).is_some_and(|l| !l.hidden))
            && let Some((shapes, inside)) = art::cut(d.shapes(), &within, self.opened())
            && !inside.is_empty()
        {
            return self.pick(self.layer, Arc::new(Drawing::new(shapes)), inside);
        }
        let timeline = self.timeline().clone();
        let showing = timeline.layers.iter().filter(|l| !l.hidden).filter_map(|l| l.item_at(self.playhead));
        self.selection = showing
            .filter(|i| !self.is_backdrop(i.id))
            .filter(|i| self.instance_frame(i.id).is_some_and(|f| !f.rect.transformed(&f.at).intersect(&area).is_empty()))
            .map(|i| i.id)
            .collect();
    }

    /// The shape at a place, and the layer and drawing it's in. Its edges count too.
    pub(crate) fn shape_under(&self, at: Vec2, reach: f32) -> Option<(Id, Arc<Drawing>, usize)> {
        match self.under(at, reach)? {
            Under::Item(_) => None,
            Under::Shape { layer, drawing, shape } => Some((layer, drawing, shape)),
            Under::Edge { layer, drawing, .. } => {
                let local = self.drawing_from(layer).apply(at);
                let shape = groups::hit(drawing.shapes(), local, reach / self.drawing_lies(layer).mean_scale().max(1e-3), self.opened_on(layer))?;
                Some((layer, drawing, shape))
            }
        }
    }
}

pub fn screen(p: Vec2) -> Pos2 {
    pos2(p.x, p.y)
}
