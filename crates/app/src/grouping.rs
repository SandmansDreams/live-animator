//! Groups on the stage: going inside a shape group and back out, and picking points to group.

use crate::actions::Action;
use crate::app::{App, Tool};
use crate::select::Under;
use eframe::egui::{self, Color32, Pos2, Stroke};
use engine::{Change, Command, Drawing, Id, Shape, groups};
use geom::{Rect, Vec2};
use std::cell::RefCell;
use std::sync::Arc;

/// Points picked with the Points tool, as places in the drawing they're in.
pub(crate) struct Points {
    pub(crate) layer: Id,
    frame: i64,
    /// The drawing they were last seen in.
    now: Id,
    pub(crate) at: Vec<Vec2>,
}

/// The points of a drawing that can be dragged, and the ones that are grouped. Finding them takes a
/// moment, so they're kept.
#[derive(Default)]
pub(crate) struct Spots(RefCell<Option<Found>>);

struct Found {
    drawing: Id,
    inside: Vec<Id>,
    all: Arc<[Vec2]>,
    tied: Arc<[Vec2]>,
}

impl Spots {
    fn of(&self, drawing: &Drawing, inside: &[Id]) -> (Arc<[Vec2]>, Arc<[Vec2]>) {
        let mut kept = self.0.borrow_mut();
        let found = match kept.take().filter(|f| f.drawing == drawing.id && f.inside == inside) {
            Some(found) => found,
            None => {
                let loose = groups::loose(drawing.shapes(), inside);
                let tied = loose.iter().flat_map(|s| s.ties.iter().map(|t| t.at)).collect();
                Found { drawing: drawing.id, inside: inside.to_vec(), all: groups::points(&loose).into(), tied }
            }
        };
        let found = kept.insert(found);
        (found.all.clone(), found.tied.clone())
    }
}

/// What Group and Ungroup are about.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Grouping {
    Items,
    Shapes,
    Points,
}

fn is_one_of(p: Vec2, points: &[Vec2]) -> bool {
    points.iter().any(|q| q.distance(p) < 0.3)
}

impl App {
    // ----- inside a group -------------------------------------------------------------------------

    /// The shape groups that are open on a layer, each in the one before.
    pub(crate) fn opened_on(&self, layer: Id) -> &[Id] {
        if self.opened.0 == layer && self.layer == layer { &self.opened.1 } else { &[] }
    }
    /// The same for the current layer. New artwork goes in there.
    pub(crate) fn opened(&self) -> &[Id] {
        self.opened_on(self.layer)
    }

    /// Goes one group further out. `false` if none is open.
    pub(crate) fn leave_group(&mut self) -> bool {
        let layer = self.layer;
        if self.opened().is_empty() {
            return false;
        }
        (self.picked, self.points) = (None, None);
        self.opened.0 = layer;
        self.opened.1.pop();
        true
    }

    /// Opens the group that a shape is in, one further in than now. `false` if it's loose.
    pub(crate) fn enter_group(&mut self, layer: Id, drawing: &Drawing, shape: usize) -> bool {
        let depth = self.opened_on(layer).len();
        let Some(into) = drawing.shapes().get(shape).and_then(|s| s.groups.get(..=depth)) else { return false };
        self.opened = (layer, into.to_vec());
        self.layer = layer;
        (self.picked, self.points) = (None, None);
        self.selection.clear();
        true
    }

    /// What a click on a shape picks: the whole group it's in, or only the shape. A click on something
    /// outside the open group goes back out to it.
    pub(crate) fn whole(&mut self, layer: Id, drawing: &Drawing, shape: usize) -> Vec<usize> {
        let shapes = drawing.shapes();
        let Some(s) = shapes.get(shape) else { return Vec::new() };
        let open = groups::shared(self.opened_on(layer), s).to_vec();
        let whole = groups::unit(shapes, shape, &open);
        self.opened = (layer, open);
        whole
    }

    /// Picks the rest of any group that only part of is picked, as the gradient tool can.
    pub(crate) fn pick_whole_groups(&mut self) {
        let open = self.opened().to_vec();
        if let Some(p) = &mut self.picked {
            let mut all: Vec<usize> = p.shapes.iter().flat_map(|n| groups::unit(p.from.shapes(), *n, &open)).collect();
            all.sort_unstable();
            all.dedup();
            p.shapes = all;
        }
    }

    /// Groups that are gone can't stay open, and neither can points that aren't there stay picked.
    pub(crate) fn drop_stale_groups(&mut self) {
        if self.trying.is_some() {
            return;
        }
        if self.opened.0 != self.layer {
            self.opened.1.clear();
        }
        if !self.opened().is_empty() {
            let shown = self.drawing_on(self.layer);
            let there = |open: &[Id]| shown.as_ref().is_some_and(|d| d.shapes().iter().any(|s| s.groups.starts_with(open)));
            while !self.opened.1.is_empty() && !there(&self.opened.1) {
                self.opened.1.pop();
                self.points = None;
            }
        }
        let Some(p) = &self.points else { return };
        if self.tool != Tool::Points || p.layer != self.layer || p.frame != self.frame() {
            self.points = None;
            return;
        }
        let Some(d) = self.drawing_on(p.layer) else { return self.points = None };
        if d.id != p.now {
            let (all, _) = self.spots.of(&d, self.opened());
            let there = p.at.iter().filter_map(|p| all.iter().find(|q| q.distance(*p) < 0.3)).copied().collect();
            self.pick_points(there);
        }
    }

    // ----- points ---------------------------------------------------------------------------------

    pub(crate) fn pick_points(&mut self, at: Vec<Vec2>) {
        let now = self.drawing_on(self.layer).map(|d| d.id);
        self.points = now.filter(|_| !at.is_empty()).map(|now| Points { layer: self.layer, frame: self.frame(), now, at });
    }

    /// The current layer's drawing, if its points can be got at.
    fn pointed(&self) -> Option<Arc<Drawing>> {
        let shows = self.timeline().layer(self.layer).is_some_and(|l| l.in_reach()) && !self.moves_whole(self.layer);
        self.drawing_on(self.layer).filter(|_| shows)
    }

    /// The point nearest to a place, in the drawing.
    fn point_at(&self, at: Vec2, reach: f32) -> Option<Vec2> {
        let (all, _) = self.spots.of(&*self.pointed()?, self.opened());
        let lies = self.drawing_lies(self.layer);
        let off = |p: &Vec2| lies.apply(*p).distance(at);
        all.iter().filter(|p| off(p) <= reach).min_by(|a, b| off(a).total_cmp(&off(b))).copied()
    }

    /// Picks the point under the pointer, with any it's grouped with. Returns it, and what to pick
    /// instead if it isn't dragged.
    pub(crate) fn press_point(&mut self, at: Vec2, reach: f32, more: bool) -> Option<(Vec2, Option<Vec<Vec2>>)> {
        let Some(p) = self.point_at(at, reach) else {
            if !more {
                self.points = None;
            }
            // It can be on another layer, or in something that moves.
            match self.under(at, reach) {
                Some(Under::Shape { layer, drawing, shape }) => {
                    self.layer = layer;
                    self.whole(layer, &drawing, shape);
                    if drawing.shapes()[shape].groups.len() > self.opened().len() {
                        self.say("That's a group. Double-click it to get at its points.");
                    }
                }
                Some(Under::Edge { layer, .. }) => self.layer = layer,
                Some(Under::Item(id)) if self.timeline().item(id).is_some_and(|(_, i)| i.tween.is_some()) => {
                    self.selection = vec![id];
                    self.follow_selected_layer();
                    self.selection.clear();
                    self.shaping = Some(id);
                }
                _ => {}
            }
            return None;
        };
        let drawing = self.pointed()?;
        let with = groups::together(&groups::loose(drawing.shapes(), self.opened()), &[p]);
        let had = self.points.as_ref().map(|p| p.at.clone()).unwrap_or_default();
        match (more, is_one_of(p, &had)) {
            (true, true) => Some((p, Some(had.into_iter().filter(|q| !is_one_of(*q, &with)).collect()))),
            (true, false) => {
                self.pick_points(had.into_iter().chain(with).collect());
                Some((p, None))
            }
            (false, true) => Some((p, Some(with))),
            (false, false) => {
                self.pick_points(with);
                Some((p, None))
            }
        }
    }

    /// Adds the points in a selection box, with any they're grouped with.
    pub(crate) fn pick_points_in(&mut self, area: Rect) {
        let Some(drawing) = self.pointed() else { return };
        let (all, _) = self.spots.of(&drawing, self.opened());
        let lies = self.drawing_lies(self.layer);
        let mut some = self.points.as_ref().map(|p| p.at.clone()).unwrap_or_default();
        some.extend(all.iter().filter(|p| area.contains(lies.apply(**p))));
        self.pick_all(&drawing, some);
    }
    pub(crate) fn pick_every_point(&mut self) {
        let Some(drawing) = self.pointed() else { return };
        let (all, _) = self.spots.of(&drawing, self.opened());
        self.pick_points(all.to_vec());
    }
    fn pick_all(&mut self, drawing: &Drawing, some: Vec<Vec2>) {
        let mut each: Vec<Vec2> = Vec::new();
        for p in some {
            if !is_one_of(p, &each) {
                each.push(p);
            }
        }
        let with = groups::together(&groups::loose(drawing.shapes(), self.opened()), &each);
        self.pick_points(with);
    }

    /// After a drag, the picked points are where they were dragged to.
    pub(crate) fn points_moved(&mut self, by: Vec2) {
        if let Some(p) = &mut self.points {
            p.at.iter_mut().for_each(|q| *q = *q + by);
        }
    }

    /// Shows the points of the current drawing. Grouped ones have a ring around them.
    pub(crate) fn draw_points(&self, paint: &egui::Painter, color: Color32, near: Option<Vec2>, reach: f32, onto: &impl Fn(Vec2) -> Pos2) {
        let Some(drawing) = self.pointed() else { return };
        let (all, tied) = self.spots.of(&drawing, self.opened());
        let lies = self.drawing_lies(self.layer);
        let by = if let Some((Command::MovePoints { by, .. }, _)) = &self.trying { *by } else { Vec2::ZERO };
        let picked: Vec<Vec2> = self.points.iter().flat_map(|p| &p.at).map(|p| *p + by).collect();
        let under = near.filter(|_| !self.drawing_now()).and_then(|at| self.point_at(at, reach));
        let shows = paint.clip_rect().expand(8.0);
        for p in all.iter() {
            let on = onto(lies.apply(*p));
            if !shows.contains(on) {
                continue;
            }
            let (chosen, bigger) = (is_one_of(*p, &picked), under.is_some_and(|u| u.distance(*p) < 0.3));
            if is_one_of(*p, &tied) {
                paint.circle_stroke(on, 6.5, Stroke::new(3.0, Color32::from_white_alpha(200)));
                paint.circle_stroke(on, 6.5, Stroke::new(1.5, color));
            }
            paint.circle(on, if bigger { 4.5 } else { 3.2 }, if chosen { color } else { Color32::WHITE }, Stroke::new(1.5, color));
        }
    }

    pub(crate) fn on_point(&self, at: Vec2, reach: f32) -> bool {
        self.point_at(at, reach).is_some()
    }

    /// The points that move along with one, in the drawing that's settled.
    pub(crate) fn grouped_with(&self, layer: Id, shapes: &[Shape], p: Vec2) -> Vec<Vec2> {
        if shapes.iter().all(|s| s.ties.is_empty()) {
            return vec![p];
        }
        groups::together(&groups::loose(shapes, self.opened_on(layer)), &[p])
    }

    // ----- grouping -------------------------------------------------------------------------------

    pub(crate) fn grouping(&self) -> Grouping {
        if self.points.is_some() {
            Grouping::Points
        } else if self.picked.is_some() {
            Grouping::Shapes
        } else {
            Grouping::Items
        }
    }

    /// How many groups are picked on the stage, and how many loose shapes.
    pub(crate) fn picked_groups(&self) -> (usize, usize) {
        self.picked.as_ref().map_or((0, 0), |p| {
            let (groups, loose) = groups::count(p.from.shapes(), &p.shapes, self.opened());
            (groups.len(), loose)
        })
    }

    pub(crate) fn can_group(&self) -> bool {
        match self.grouping() {
            Grouping::Items => self.selection.len() > 1,
            Grouping::Shapes => self.picked_groups() != (1, 0),
            Grouping::Points => self.points.as_ref().is_some_and(|p| p.at.len() > 1),
        }
    }
    pub(crate) fn can_ungroup(&self) -> bool {
        match self.grouping() {
            Grouping::Items => self.selected().any(|i| matches!(i.kind, engine::Kind::Group(_))),
            Grouping::Shapes => self.picked_groups().0 > 0,
            Grouping::Points => self.pointed().is_some_and(|d| {
                let (_, tied) = self.spots.of(&d, self.opened());
                self.points.iter().flat_map(|p| &p.at).any(|p| is_one_of(*p, &tied))
            }),
        }
    }

    pub(crate) fn group(&mut self, action: Action) {
        let tie = action == Action::Group;
        match self.grouping() {
            Grouping::Items if tie => self.run(&Command::Group(self.selection.clone())),
            Grouping::Items => self.run(&Command::Ungroup(self.selection.clone())),
            Grouping::Shapes => {
                self.pick_whole_groups();
                let depth = self.opened().len();
                self.change_picked(if tie { Change::Group(depth) } else { Change::Ungroup(depth) });
            }
            Grouping::Points => {
                let points = self.points.as_ref().map(|p| p.at.clone()).unwrap_or_default();
                let (layer, frame, inside) = (self.layer, self.frame(), self.opened().to_vec());
                self.run(&Command::TiePoints { layer, frame, points, tie, inside });
            }
        }
    }
}
