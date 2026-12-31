//! What's selected on the stage, and the box around it with handles to scale and turn it.

use crate::app::App;
use eframe::egui::{self, Pos2, Stroke, pos2, vec2};
use engine::art::{self, Grab};
use engine::{Change, Command, Drawing, Id, Kind, Paint, Shape, Swatch, groups};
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
    /// What they turn around, before `by`, if it isn't the middle.
    pub pivot: Option<Vec2>,
    /// The drawing in the project that shows all this. If it's another one now, this is stale.
    pub now: Id,
    /// What's picked on other layers along with this. Those have nothing in here themselves.
    pub others: Vec<Picked>,
    /// Scenes, tweens and other whole items that are selected along with it.
    pub items: Vec<Id>,
}

impl Picked {
    /// The box around them, before `by` has been done to it.
    pub fn bounds(&self, by: &Affine) -> Rect {
        self.shapes.iter().filter_map(|n| self.from.shapes().get(*n)).fold(Rect::EMPTY, |r, s| r.union(&s.bounds_before(by)))
    }
    /// How far to scale their points so that the box around them, which is `whole`, gets scaled `by`
    /// around `fixed`. Lines don't get any thicker, so it isn't quite the same.
    pub fn resized(&self, whole: &Rect, by: Vec2, fixed: Vec2, keep: bool) -> (Vec2, Vec2) {
        let paths = self.shapes.iter().filter_map(|n| self.from.shapes().get(*n)).fold(Rect::EMPTY, |r, s| r.union(&s.path.bounds()));
        // One way at a time: the box and the points in it, each as where it begins and how wide it is.
        let one = |(box_from, box_wide): (f32, f32), (from, wide): (f32, f32), by: f32, fixed: f32| {
            if wide < 1e-3 || box_wide < 1e-3 {
                return (1.0, fixed);
            }
            let points = (box_wide * by.abs() - (box_wide - wide)).max(wide * 0.01);
            (points.copysign(by) / wide, from + (fixed - box_from) / box_wide * wide)
        };
        let (x, at_x) = one((whole.min.x, whole.width()), (paths.min.x, paths.width()), by.x, fixed.x);
        let (y, at_y) = one((whole.min.y, whole.height()), (paths.min.y, paths.height()), by.y, fixed.y);
        let most = if whole.width() > whole.height() { x.abs() } else { y.abs() };
        let by = if keep { Vec2::new(most.copysign(x), most.copysign(y)) } else { Vec2::new(x, y) };
        (by, Vec2::new(at_x, at_y))
    }
    /// The same shapes, taking where they've been moved to as where they are.
    pub fn put_down(mut self) -> Picked {
        if self.by != Affine::IDENTITY {
            let (all, shapes) = art::put_down(self.from.shapes(), &self.shapes, &self.moved().collect::<Vec<_>>());
            self.shapes = shapes;
            self.from = Arc::new(Drawing::new(all));
            self.pivot = self.pivot.map(|p| self.by.apply(p));
            self.by = Affine::IDENTITY;
        }
        self
    }
    /// The shapes where they are now.
    pub fn moved(&self) -> impl Iterator<Item = Shape> {
        self.shapes.iter().filter_map(|n| self.from.shapes().get(*n)).map(|s| s.moved(&self.by))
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
    /// What it turns around, in the same space as `rect`.
    pub pivot: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    /// Which sides it moves: -1 for left or top, 1 for right or bottom, 0 for neither.
    Scale(i8, i8),
    Turn,
    /// The point that it turns around.
    Pivot,
}

const SCALES: [(i8, i8); 8] = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)];
const GRIP: f32 = 7.0;
const STALK: f32 = 22.0;
/// The pivot is easier to miss than the other handles, so that it isn't in the way of moving things.
const PIVOT_GRIP: f32 = 5.0;
/// In a box smaller than this on screen, a pivot in the middle would be in the way of dragging the
/// whole thing, which is mostly done by its middle. Zooming in makes room for it.
const PIVOT_ROOM: f32 = 100.0;
/// Unless it's this far from the middle.
const PIVOT_AWAY: f32 = 20.0;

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
    /// The point it turns around, on the timeline being edited.
    pub fn turns_around(&self) -> Vec2 {
        self.at.apply(self.pivot)
    }
    /// Whether the pivot has been put anywhere but in the middle.
    pub fn is_off_center(&self) -> bool {
        self.pivot.distance(self.rect.center()) > 0.01
    }
    fn shows_pivot(&self, to_screen: &impl Fn(Vec2) -> Pos2) -> bool {
        let side = |a: (i8, i8), b: (i8, i8)| to_screen(self.at.apply(self.point(a.0, a.1))).distance(to_screen(self.at.apply(self.point(b.0, b.1))));
        let off = to_screen(self.turns_around()).distance(to_screen(self.center()));
        off >= PIVOT_AWAY || side((-1, 0), (1, 0)).min(side((0, -1), (0, 1))) >= PIVOT_ROOM
    }
    /// The corner, side or middle of the box that's closest to a place in it.
    pub fn nearest_spot(&self, p: Vec2) -> Vec2 {
        let spots = SCALES.iter().map(|(x, y)| self.point(*x, *y));
        spots.fold(self.rect.center(), |best, q| if q.distance(p) < best.distance(p) { q } else { best })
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
        let pivot = to_screen(self.turns_around());
        if pivot.distance(p) <= PIVOT_GRIP && self.shows_pivot(to_screen) {
            return Some(Handle::Pivot);
        }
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
        if self.shows_pivot(to_screen) {
            let p = to_screen(self.turns_around());
            paint.circle(p, 4.5, egui::Color32::TRANSPARENT, Stroke::new(3.0, egui::Color32::WHITE));
            paint.circle(p, 4.5, egui::Color32::TRANSPARENT, Stroke::new(1.5, color));
            paint.circle_filled(p, 1.5, color);
        }
    }

    /// What dragging a handle does: how much it scales each way with the opposite side staying
    /// put, or the pivot with `centered`, how far it turns, or where the pivot goes.
    pub fn pull(&self, handle: Handle, from: Vec2, to: Vec2, even: bool, centered: bool) -> Pull {
        match handle {
            Handle::Turn => {
                let (a, b) = (from - self.turns_around(), to - self.turns_around());
                let turn = (a.cross(b).atan2(a.dot(b))).to_degrees();
                Pull::Turn(if even { (turn / 15.0).round() * 15.0 } else { turn })
            }
            Handle::Pivot => Pull::Pivot(self.at.inverse().map_or(self.pivot, |back| self.pivot + back.apply(to) - back.apply(from))),
            Handle::Scale(x, y) => {
                let fixed = if centered { self.pivot } else { self.point(-x, -y) };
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
    /// Where it is now, in the box's own space.
    Pivot(Vec2),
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
        // While they're being dragged the drawing keeps changing.
        if self.picked.is_none() || self.trying.is_some() {
            return;
        }
        let stale = |p: &Picked| p.frame != self.frame() || self.is_locked(p.layer) || self.drawing_on(p.layer).is_none_or(|d| d.id != p.now);
        let gone = |id: &Id| self.timeline().item(*id).is_none_or(|(n, i)| !i.contains(self.playhead) || self.timeline().layers[n].locked);
        if self.picks().any(stale) || self.picked.iter().flat_map(|p| &p.items).any(gone) {
            let (mut picks, mut items) = (self.picks().cloned().collect::<Vec<_>>(), self.picked_items());
            picks.retain(|p| !stale(p));
            items.retain(|id| !gone(id));
            self.set_picks(picks, items);
        }
    }

    // ----- things on several layers ---------------------------------------------------------------

    /// What's picked on each layer. The first is the one that's worked on, where it can only be one.
    pub(crate) fn picks(&self) -> impl Iterator<Item = &Picked> {
        self.picked.iter().flat_map(|p| std::iter::once(p).chain(&p.others))
    }
    /// The whole items selected on the stage, with or without shapes.
    pub(crate) fn picked_items(&self) -> Vec<Id> {
        self.picked.as_ref().map_or_else(|| self.selection.clone(), |p| p.items.clone())
    }
    fn set_picks(&mut self, picks: Vec<Picked>, items: Vec<Id>) {
        let mut picks = picks.into_iter().filter(|p| !p.shapes.is_empty()).map(|p| Picked { others: Vec::new(), items: Vec::new(), ..p });
        let first = picks.next();
        self.selection = if first.is_none() { items.clone() } else { Vec::new() };
        self.picked = first.map(|p| Picked { others: picks.collect(), items, ..p });
    }
    /// Whether shapes are selected along with something on another layer.
    pub(crate) fn picked_several(&self) -> bool {
        self.picked.as_ref().is_some_and(|p| !p.others.is_empty() || !p.items.is_empty())
    }
    /// For what only works on one layer. It says so if there are more.
    pub(crate) fn on_several_layers(&mut self) -> bool {
        let several = self.picked_several();
        if several {
            self.say("That only works on one layer at a time. Things on several layers can be moved, recolored and deleted together.");
        }
        several
    }
    /// Selects one more whole item, or none if it already is.
    pub(crate) fn add_item(&mut self, id: Id) {
        let items = self.picked.as_mut().map_or(&mut self.selection, |p| &mut p.items);
        if !items.contains(&id) {
            items.push(id);
        }
    }
    pub(crate) fn drop_item(&mut self, id: Id) {
        self.selection.retain(|i| *i != id);
        if let Some(p) = &mut self.picked {
            p.items.retain(|i| *i != id);
        }
    }

    /// Which of the shapes picked on one layer is at a place, wherever they've been moved to.
    fn shape_of(&self, p: &Picked, at: Vec2, reach: f32) -> Option<usize> {
        let lies = self.drawing_lies(p.layer);
        let back = lies.mul(&p.by).inverse()?;
        art::hit(p.from.shapes(), back.apply(at), reach / lies.mean_scale().max(1e-3))
    }
    pub(crate) fn on_picked(&self, at: Vec2, reach: f32) -> bool {
        self.picks().any(|p| self.shape_of(p, at, reach).is_some_and(|n| p.shapes.contains(&n)))
    }
    /// Takes the shape under the pointer out of those picked.
    pub(crate) fn unpick(&mut self, at: Vec2, reach: f32) {
        let mut picks: Vec<Picked> = self.picks().cloned().collect();
        let on = |p: &Picked| self.shape_of(p, at, reach).filter(|n| p.shapes.contains(n));
        let Some((p, n)) = picks.iter_mut().find_map(|p| on(p).map(|n| (p, n))) else { return };
        let whole = groups::unit(p.from.shapes(), n, self.opened_on(p.layer));
        p.shapes.retain(|s| !whole.contains(s));
        self.set_picks(picks, self.picked_items());
    }
    /// Adds a shape to what's selected, on whichever layer it is, or takes it out.
    pub(crate) fn pick_more(&mut self, layer: Id, drawing: &Arc<Drawing>, shape: usize, at: Vec2, reach: f32) {
        let open = self.opened_on(layer).to_vec();
        let whole = self.whole(layer, drawing, shape);
        // Going out of a group starts again on its layer.
        let same = self.opened.1 == open;
        let (mut picks, items) = (self.picks().cloned().collect::<Vec<_>>(), self.picked_items());
        let old = picks.iter().position(|p| p.layer == layer).map(|n| picks.remove(n)).filter(|p| same && p.now == drawing.id);
        self.pick(layer, drawing.clone(), whole);
        let Some(mut new) = self.picked.take() else { return self.set_picks(picks, items) };
        if let Some(old) = old {
            // Where they've been moved to, which may be over something else.
            let old = old.put_down();
            if let Some(n) = self.shape_of(&old, at, reach) {
                let whole = groups::unit(old.from.shapes(), n, &open);
                let mut shapes = old.shapes.clone();
                if shapes.contains(&n) {
                    shapes.retain(|s| !whole.contains(s));
                } else {
                    shapes.extend(whole.into_iter().filter(|s| !old.shapes.contains(s)));
                }
                new = Picked { shapes, ..old };
            }
        }
        picks.insert(0, new);
        self.set_picks(picks, items);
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
        self.picked = (!shapes.is_empty()).then(|| Picked { layer, frame: self.frame(), from, shapes, by: Affine::IDENTITY, pivot: None, now: now.id, others: Vec::new(), items: Vec::new() });
    }

    /// Shows what a change to the picked shapes would do, without making it yet.
    pub(crate) fn try_picked(&mut self, change: Change) {
        let (picks, items) = self.ready_for(&change);
        self.try_together(changes(&picks, &change));
        self.set_picks(picks, items);
    }
    /// What's picked, taking where it's been moved to as where it is.
    fn ready_for(&self, change: &Change) -> (Vec<Picked>, Vec<Id>) {
        let down = |p: &Picked| if matches!(change, Change::Move(_)) { p.clone() } else { p.clone().put_down() };
        (self.picks().map(down).collect(), self.picked_items())
    }
    pub(crate) fn try_together(&mut self, mut all: Vec<Command>) {
        match all.len() {
            0 => self.trying = None,
            1 => self.try_out(all.remove(0)),
            _ => self.try_out(Command::Together(all)),
        }
    }
    /// The change to the picked shapes that's being shown.
    pub(crate) fn trying_change(&self) -> Option<&Change> {
        let of = |c: &'_ Command| matches!(c, Command::ChangeShapes { .. });
        let command = match &self.trying.as_ref()?.0 {
            Command::Together(all) => all.iter().find(|c| of(c))?,
            one => one,
        };
        if let Command::ChangeShapes { change, .. } = command { Some(change) } else { None }
    }

    /// Changes the picked shapes. Moves are remembered, so a later one starts from the original.
    pub(crate) fn change_picked(&mut self, change: Change) {
        let (picks, items) = self.ready_for(&change);
        let mut commands = changes(&picks, &change);
        // Whole items only take part in being moved, which comes with its own commands, and deleted.
        if matches!(change, Change::Delete) && !items.is_empty() {
            commands.push(Command::Empty(items.clone()));
        }
        self.set_picks(picks, items);
        self.change_together(commands);
    }

    /// Makes changes to the picked shapes and what's selected with them, as one step.
    pub(crate) fn change_together(&mut self, mut commands: Vec<Command>) {
        let (mut picks, items) = (self.picks().cloned().collect::<Vec<_>>(), self.picked_items());
        let mut deleted = false;
        for c in &commands {
            let Command::ChangeShapes { layer, change, from, shapes, .. } = c else { continue };
            let Some(p) = picks.iter_mut().find(|p| p.layer == *layer) else { continue };
            match change {
                Change::Move(by) => p.by = *by,
                Change::Delete => deleted = true,
                // Where they end up in the new drawing.
                _ => {
                    (p.from, p.shapes, p.by) = (from.clone(), shapes.clone(), Affine::IDENTITY);
                    p.shapes = c.apply(self.editor.project()).map(|d| d.shapes).unwrap_or_default();
                }
            }
        }
        let changed: Vec<(Id, bool)> = commands.iter().filter_map(|c| if let Command::ChangeShapes { layer, change, .. } = c { Some((*layer, matches!(change, Change::Move(_)))) } else { None }).collect();
        let command = match commands.len() {
            0 => return,
            1 => commands.remove(0),
            _ => Command::Together(commands),
        };
        if self.run_for(&command).is_none() || deleted {
            return if deleted { (self.picked, self.selection) = (None, Vec::new()) } else { self.picked = None };
        }
        for (layer, moved) in changed {
            let (Some(now), Some(p)) = (self.drawing_on(layer), picks.iter_mut().find(|p| p.layer == layer)) else { continue };
            if !moved {
                p.from = now.clone();
            }
            p.now = now.id;
        }
        self.set_picks(picks, items);
    }

    /// The box around whatever is selected on the stage.
    pub(crate) fn selection_frame(&self) -> Option<Frame> {
        if self.picked_several() {
            return None;
        }
        if let Some(p) = &self.picked {
            let rect = p.bounds(&p.by);
            return (rect.width() + rect.height() > 0.0).then_some(Frame { rect, at: self.drawing_lies(p.layer).mul(&p.by), pivot: p.pivot.unwrap_or(rect.center()) });
        }
        let [one] = self.selection.as_slice() else { return None };
        self.instance_frame(*one)
    }

    pub(crate) fn instance_frame(&self, id: Id) -> Option<Frame> {
        let p = self.project();
        let timeline = self.timeline();
        let (n, item) = timeline.item(id)?;
        let moves = item.motion().is_some() || self.is_loose_pixels(item);
        if !moves || !item.contains(self.playhead) || !timeline.layers[n].in_reach() {
            return None;
        }
        let now = p.rate.frames(self.frame());
        let t = now - item.start;
        let rect = match &item.kind {
            Kind::Instance(i) => p.scene_bounds(i.scene, i.scene_time(t, p.scene_len(i.scene), p.rate.frame())),
            Kind::Clip(c) => p.media(c.media).map(|m| Rect::new(0.0, 0.0, m.size.0 as f32, m.size.1 as f32))?,
            Kind::Title(t) => t.bounds(),
            Kind::Cel(_) | Kind::Group(_) => item.drawing_at(self.playhead)?.bounds().fold(Rect::EMPTY, |a, b| a.union(&b)),
        };
        (!rect.is_empty()).then(|| Frame { rect, at: self.lies_at(item, now), pivot: item.motion().map_or(rect.center(), |m| m.pivot) })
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

    /// The topmost thing at a place on the timeline being edited.
    pub(crate) fn under(&self, at: Vec2, reach: f32) -> Option<Under> {
        let picture = self.shown_now();
        let timeline = self.timeline();
        for (_, p) in picture.drawings.iter().enumerate().rev().filter(|(n, _)| !picture.is_masked(*n, at)) {
            // What's under something on a locked layer can still be got at.
            let Some((n, item)) = timeline.item(p.item).filter(|(n, _)| !timeline.layers[*n].locked) else { continue };
            let Some(back) = p.at.inverse() else { continue };
            let (local, reach) = (back.apply(at), reach / p.at.mean_scale().max(1e-3));
            let layer = timeline.layers[n].id;
            let open = self.opened_on(layer);
            let hit = groups::hit(p.drawing.shapes(), local, reach, open);
            let painted = p.drawing.pixels().is_some_and(|p| p.color_at(local).is_some());
            if (item.motion().is_some() && self.shaping != Some(item.id)) || p.drawing.pixels().is_some() {
                let title = item.title().is_some_and(|t| t.bounds().contains(local));
                if hit.is_some() || title || painted || p.drawing.still().is_some_and(|s| s.within(local).is_some()) {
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

    /// Picks what a selection box or a lasso covers, cutting any shapes that cross it. The current
    /// layer goes first. If nothing there is inside, it's whole items on any layer, or else the shapes
    /// on the topmost layer that has some.
    pub(crate) fn pick_inside(&mut self, along: &geom::Path) {
        self.picked = None;
        self.selection.clear();
        if along.bounds().is_empty() || self.pick_shapes_inside(self.layer, along) {
            return;
        }
        let touched = |f: Frame| {
            let its = geom::Path::rect(f.rect.min.x, f.rect.min.y, f.rect.width(), f.rect.height()).transformed(&f.at);
            geom::planar::intersect(&its, art::RULE, along).is_none_or(|both| !both.is_empty())
        };
        let timeline = self.timeline().clone();
        let showing = timeline.layers.iter().filter(|l| l.in_reach()).filter_map(|l| l.item_at(self.playhead));
        self.selection = showing
            .filter(|i| !self.is_backdrop(i.id))
            .filter(|i| self.instance_frame(i.id).is_some_and(touched))
            .map(|i| i.id)
            .collect();
        if self.selection.is_empty() {
            let _ = timeline.layers.iter().any(|l| self.pick_shapes_inside(l.id, along));
        }
    }
    /// `false` if none of the shapes on a layer are inside.
    fn pick_shapes_inside(&mut self, layer: Id, along: &geom::Path) -> bool {
        let shows = self.timeline().layer(layer).is_some_and(|l| l.in_reach()) && !self.moves_whole(layer);
        let Some(d) = self.drawing_on(layer).filter(|_| shows) else { return false };
        let within = along.transformed(&self.drawing_from(layer));
        let Some((shapes, inside)) = art::cut(d.shapes(), &within, self.opened_on(layer)).filter(|c| !c.1.is_empty()) else { return false };
        self.pick(layer, Arc::new(Drawing::new(shapes)), inside);
        true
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

/// Colors, wherever they're used.
impl App {
    /// Selects every shape and title that shows now and has the same color as something selected.
    pub(crate) fn select_color(&mut self) {
        let mut paints: Vec<Paint> = self.picks().flat_map(|p| p.shapes.iter().filter_map(|n| Some(p.from.shapes().get(*n)?.paint.clone()))).collect();
        let timeline = self.timeline().clone();
        let title = |i: &engine::Item| i.title().map(|t| t.words.paint.clone());
        paints.extend(self.picked_items().iter().filter_map(|id| title(timeline.item(*id)?.1)));
        let has = |p: &Paint| paints.iter().any(|q| q.alike(p));

        let (layer, shaping, lines) = (self.layer, self.shaping, self.coloring_lines);
        let mut layers: Vec<&engine::Layer> = timeline.layers.iter().map(|l| &**l).filter(|l| l.in_reach()).collect();
        // The current one stays the one that's worked on.
        layers.sort_by_key(|l| l.id != layer);
        let items: Vec<Id> = layers.iter().filter_map(|l| l.item_at(self.playhead)).filter(|i| title(i).is_some_and(|p| has(&p))).map(|i| i.id).collect();
        let mut picks = Vec::new();
        for l in layers {
            let Some(d) = self.drawing_on(l.id).filter(|_| !self.moves_whole(l.id) && l.item_at(self.playhead).is_some_and(|i| i.title().is_none())) else { continue };
            let same = (0..d.shapes().len()).filter(|n| has(&d.shapes()[*n].paint)).collect();
            self.pick(l.id, d, same);
            picks.extend(self.picked.take());
            self.shaping = shaping;
        }
        self.layer = picks.first().map_or(layer, |p| p.layer);
        self.coloring_lines = lines;
        let here = picks.iter().map(|p| p.shapes.len()).sum::<usize>() + items.len();
        self.set_picks(picks, items);
        let more = engine::palette::count(self.project(), &paints).saturating_sub(here);
        self.say(match more {
            0 => format!("Selected {here}. Nothing else in the project has this color."),
            1 => format!("Selected {here}. There is 1 more in the project with this color. Tie Color to Swatch changes them all together."),
            _ => format!("Selected {here}. There are {more} more in the project with this color. Tie Color to Swatch changes them all together."),
        });
    }

    /// Ties everything in the project that has the current color to a locked swatch: this one, or else
    /// one with that color, or a new one.
    pub(crate) fn tie_color(&mut self, swatch: Option<Swatch>) {
        let palette = self.project().palette.clone();
        let color = swatch.as_ref().map_or_else(|| self.coloring(), |s| s.color);
        let same = || palette.iter().filter(|s| s.color == color).max_by_key(|s| s.locked).cloned();
        let to = swatch.or_else(same).unwrap_or_else(|| Swatch::new(format!("Color {}", palette.len() + 1), color));
        let (id, plain) = (to.id, Paint::Color(color));
        let count = engine::palette::count(self.project(), std::slice::from_ref(&plain));
        let (mut picks, items) = (self.picks().cloned().collect::<Vec<_>>(), self.picked_items());
        if self.run_for(&Command::TieColor { color, to }).is_none() {
            return;
        }
        for paint in [&mut self.fill, &mut self.line] {
            if *paint == plain {
                *paint = Paint::Swatch(id);
            }
        }
        self.swatch = Some(id);
        // The same shapes are still in the same order.
        picks.retain(|p| p.from.id == p.now);
        for p in &mut picks {
            if let Some(now) = self.drawing_on(p.layer) {
                (p.now, p.from) = (now.id, now);
            }
        }
        self.set_picks(picks, items);
        self.say(format!("Tied {count} to the swatch. Changing it in the Colors panel changes them all."));
    }
}

/// A change to everything that's picked and can have it.
fn changes(picks: &[Picked], change: &Change) -> Vec<Command> {
    let can = |s: &Shape| match change {
        Change::Paint { lines, .. } | Change::Regrade { lines, .. } => s.width.is_some() == *lines,
        Change::Width(_) | Change::Fill => s.width.is_some(),
        _ => true,
    };
    // One alone still says why if it can't.
    let some = |p: &&Picked| picks.len() == 1 || p.shapes.iter().filter_map(|n| p.from.shapes().get(*n)).any(can);
    picks.iter().filter(some).map(|p| p.command(change.clone())).collect()
}

pub fn screen(p: Vec2) -> Pos2 {
    pos2(p.x, p.y)
}
