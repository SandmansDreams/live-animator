//! The stage: shows the picture at the playhead, and turns pointer movement into drawing,
//! selecting and moving.

use crate::app::{App, Tool};
use crate::gradients::leveled;
use crate::painting::PixelStroke;
use crate::pen;
use crate::select::{Frame, Handle, Pull, Under};
use crate::theme::colors;
use eframe::egui::{self, Color32, CursorIcon, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, TextureId, Vec2 as Points, pos2, vec2};
use eframe::wgpu;
use engine::art::Grab;
use engine::corners::{self, Curves, Snap};
use engine::picture::Placed;
use engine::settings::{BRUSH, ERASER, GAP, HOLD, LINE, ONION, ONION_AFTER, ONION_BEFORE, PIXEL_SIZE, SMOOTH, SNAP_POINTS};
use engine::{Bend, Blend, Change, Color, Command, Drawing, Ease, Grip, Group, Id, Item, Kind, Look, Masking, Motion, Paint, Picture, Pixels, Place, Shape, Tick, evaluate_in, evaluate_layer, evaluate_open, groups};
use geom::brush::{self, Sample, Tip};
use geom::{Affine, Path, Vec2, raw};
use media::frames::Key;
use render::{Painter, VideoFrame, View};
use std::collections::HashMap;
use std::sync::Arc;

/// How close the pointer has to be to an edge to grab it, in points.
const REACH: f32 = 5.0;
/// Movement smaller than this is still a click.
const STILL: f32 = 3.0;
/// How near something a dragged corner or the end of a line snaps to it, in points.
const SNAP_REACH: f32 = 9.0;
/// How near to straight the path of a tween gets before it is, in points.
const STRAIGHTEN: f32 = 5.0;
/// How near to being one curve two curves become one, in points.
const UNIFY: f32 = 6.0;

/// The pictures from files that are showing. `None` is one that hasn't arrived.
type Stills = Vec<Option<Arc<VideoFrame>>>;

pub struct Stage {
    painter: Option<Painter>,
    texture: Option<TextureId>,
    /// What the texture shows, so it's only redrawn when that changes.
    drawn: Option<(Picture, View, Stills)>,
    /// Where it is on screen, in points.
    area: Rect,
    /// How big a stage pixel is in points, and which place is in the middle. Fits when `None`.
    zoom: Option<(f32, Vec2)>,
    /// How the stage lies on screen, in points.
    on_screen: Affine,
    /// The same for the timeline being edited, which can be inside a turned or scaled instance.
    within: Affine,
    gesture: Option<Gesture>,
    /// What's being drawn, as it's shown until the button or pen is lifted.
    live: Option<Arc<Drawing>>,
    /// Where a dragged corner or the end of a line has snapped to.
    snapped: Option<Vec2>,
    /// The current drawing taken apart around the group that's open, or for drawing under groups.
    split: Option<Split>,
    problem: Option<String>,
}

impl Default for Stage {
    fn default() -> Stage {
        Stage {
            painter: None,
            texture: None,
            drawn: None,
            area: Rect::NOTHING,
            zoom: None,
            on_screen: Affine::IDENTITY,
            within: Affine::IDENTITY,
            gesture: None,
            live: None,
            snapped: None,
            split: None,
            problem: None,
        }
    }
}

/// A drawing in the parts it has around a group: see [`groups::around`]. Parts with nothing in them
/// are left out.
struct Split {
    drawing: Id,
    inside: Vec<Id>,
    parts: [Option<Arc<Drawing>>; 4],
}

/// How many frames ahead to have pictures ready while playing.
const AHEAD: i64 = 10;
/// Shown while something is being scaled.
const SCALE_HINT: &str = if cfg!(target_os = "macos") { "Hold Option to scale around the pivot, or Shift to keep its shape." } else { "Hold Alt to scale around the pivot, or Shift to keep its shape." };

/// Something being done with the pointer held down. Places are on the timeline being edited.
enum Gesture {
    Stroke { samples: Vec<Sample>, erase: bool },
    /// The same with pixels.
    Paint(Box<PixelStroke>),
    /// A line, rectangle or oval.
    Span { from: Vec2 },
    /// A selection box. Letting go without moving selects `or`.
    Box { from: Vec2, or: Option<Id> },
    /// A loop around what should be selected. The keys are for if it turns out to be a click.
    Lasso { points: Vec<Vec2>, keys: egui::Modifiers },
    /// Moving what's selected. With `unpick`, letting go without moving takes what's under the
    /// pointer out of the selection.
    Move { from: Vec2, start: Start, unpick: bool },
    Handle { handle: Handle, from: Vec2, frame: Frame, start: Start },
    /// Pulling an edge or corner. With `more`, letting go without moving adds the shape to the
    /// selection, or takes it out.
    Reshape { layer: Id, grab: Grab, from: Vec2, more: bool },
    /// Dragging the picked points by one of them. Letting go without moving picks `or` instead.
    Points { point: Vec2, from: Vec2, or: Option<Vec<Vec2>> },
    /// Bending the path of a tween from a keyframe to the next. It was `path` before, and `grab` is
    /// how far along it was grabbed.
    Bend { item: Id, key: usize, path: raw::Cubic, grab: f32, from: Vec2 },
    /// Laying a gradient on the picked shape.
    Lay { from: Vec2 },
    /// Moving a part of a gradient.
    Grip { grip: Grip, from: Vec2 },
    /// Holds the place that was grabbed.
    Pan { from: Pos2, middle: Vec2 },
}

/// A place on the path of a tween: which keyframe it leads on from, and how far along the curve it
/// is.
struct Way {
    item: Id,
    key: usize,
    grab: f32,
    at: Vec2,
}

/// Adds a group to a picture, in its place among the others.
fn add_group(picture: &mut Picture, g: Group) {
    picture.groups.push(g);
    // Outer ones come first.
    picture.groups.sort_by_key(|g| (!g.background, g.from, std::cmp::Reverse(g.to)));
}

fn nearly_straight(c: &raw::Cubic, reach: f32) -> bool {
    let way = c[3] - c[0];
    let len = way.length();
    len > 0.0
        && [c[1], c[2]].iter().all(|p| {
            let (along, off) = ((*p - c[0]).dot(way) / len, (*p - c[0]).cross(way) / len);
            // A curve only gets three quarters of the way out to its handles.
            off.abs() * 0.75 < reach && (0.0..=len).contains(&along)
        })
}

/// Where the selection was when a drag began.
#[derive(Clone)]
struct Start {
    /// How far the shapes picked on each layer had been moved already.
    shapes: Vec<Affine>,
    places: Vec<(Id, Place)>,
    /// Whole painted drawings, and their layers.
    pixels: Vec<(Id, Pixels)>,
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
        self.stage.area = area;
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
        // Holding a pen still while drawing isn't asking for the menu.
        if !full_screen && self.stage.gesture.is_none() {
            response.context_menu(|ui| self.right_click_menu(ui, false));
        }
        let (scale, corner) = lie(&mut self.stage);

        let previewing = self.is_previewing();
        self.split_groups();
        let picture = if previewing { self.preview_picture(self.playhead) } else { None }.unwrap_or_else(|| self.picture());
        let view = if self.full_screen {
            View::whole(size, ((whole.x * scale * px).round() as u32, (whole.y * scale * px).round() as u32))
        } else {
            let to_pixels = Affine::scale(px, px).mul(&Affine::translate(-area.min.x, -area.min.y)).mul(&self.stage.on_screen);
            let [r, g, b, _] = c.around_stage.to_array();
            View { size: ((area.width() * px).round() as u32, (area.height() * px).round() as u32), to_pixels, around: Some(Color([r, g, b, 255])) }
        };
        let shown = if self.full_screen { Rect::from_min_size(corner, whole * scale) } else { area };
        let stills = self.stills(&picture);
        self.stage.show(frame, picture, view, stills);
        if let Some(t) = self.stage.texture {
            ui.painter().image(t, shown, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if previewing && !self.full_screen {
            ui.painter().text(area.left_top() + vec2(10.0, 8.0), egui::Align2::LEFT_TOP, "Quick preview", egui::FontId::proportional(13.0), c.text);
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
        self.welcome(ui, Rect::from_min_size(corner, whole * scale));
        if usable(self.within()) {
            self.overlay(ui, &response, self.stage.on_screen.mul(&self.within()));
        }
    }

    /// Where to begin, on the stage of a project with nothing in it.
    fn welcome(&self, ui: &egui::Ui, stage: Rect) {
        let p = self.project();
        if p.main.layers.iter().any(|l| !l.items.is_empty()) || !p.scenes.is_empty() || self.stage.gesture.is_some() || stage.width() < 340.0 {
            return;
        }
        let Color([r, g, b, _]) = p.background;
        let dark = u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b) < 1280;
        let ink = if dark { Color32::from_white_alpha(150) } else { Color32::from_black_alpha(135) };
        let paint = ui.painter().with_clip_rect(ui.painter().clip_rect().intersect(stage));
        let top = stage.top() + stage.height() * 0.68;
        let line = |down: f32, size: f32, text: &str| paint.text(pos2(stage.center().x, top + down), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(size), ink);
        line(0.0, 26.0, &format!("{}  {}  {}", crate::icons::tool_icon(Tool::Brush), crate::icons::media(engine::MediaKind::Video), crate::icons::media(engine::MediaKind::Audio)));
        line(28.0, 15.0, "Draw here to start");
        line(48.0, 12.5, "or drop in a video, a sound or a picture");
    }

    pub(crate) fn stage_area(&self) -> Rect {
        if self.full_screen { Rect::NOTHING } else { self.stage.area }
    }

    /// The pictures from videos and images that a picture needs, as far as they're ready. Asks for
    /// the rest, and for the ones that come next.
    fn stills(&self, picture: &Picture) -> Vec<Option<Arc<VideoFrame>>> {
        let keys = |p: &Picture| -> Vec<Key> { p.drawings.iter().filter_map(|d| d.drawing.still()).map(|s| (s.media, s.at)).collect() };
        let now = keys(picture);
        let previewing = self.is_previewing();
        if previewing || !self.project().media.is_empty() {
            let rate = self.project().rate;
            let end = self.end().0.max(1);
            let next = |n| {
                let t = engine::Tick((self.playhead + rate.frames(n)).0 % end);
                if previewing { self.preview_picture(t) } else { None }.unwrap_or_else(|| evaluate_in(self.project(), self.which(), t))
            };
            let ahead = if self.playing.is_some() { AHEAD } else { 2 };
            self.sources.frames.want(&now, &(1..=ahead).flat_map(|n| keys(&next(n))).collect::<Vec<_>>());
        }
        now.iter().map(|k| self.sources.frames.closest(*k)).collect()
    }

    /// Where the timeline of the scene at `n` lies on the one it was opened in place from.
    fn placed_in_outer(&self, n: usize) -> Affine {
        let step = &self.inside[n];
        let which = n.checked_sub(1).map(|n| self.inside[n].scene);
        let item = self.project().timeline(which).and_then(|t| t.item(step.instance?).map(|(_, i)| i));
        let own = item.and_then(|item| Some(item.instance()?.motion.matrix_at(step.outer_playhead - item.start)));
        let moved = self.project().timeline(which).zip(item).map(|(t, i)| t.moved_by_effects(i, step.outer_playhead, self.project().stage));
        moved.unwrap_or(Affine::IDENTITY).mul(&own.unwrap_or(Affine::IDENTITY))
    }

    /// The outermost timeline that still shows, as a place in `inside`.
    pub(crate) fn first_in_place(&self) -> usize {
        self.inside.iter().rposition(|i| i.instance.is_none()).map_or(0, |n| n + 1)
    }

    /// How the timeline being edited lies on the stage.
    pub(crate) fn within(&self) -> Affine {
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

    /// What the timeline being edited shows at the playhead. If the current layer is a mask, that can
    /// be seen itself, and so can everything it masks.
    pub(crate) fn shown_now(&self) -> Picture {
        let mask = (self.playing.is_none() && !self.full_screen).then_some(self.layer);
        evaluate_open(self.project(), self.which(), self.playhead, mask)
    }

    /// What to show on the stage. Inside a scene opened in place, everything around it is faded.
    fn picture(&self) -> Picture {
        const FADED: f32 = 0.3;
        let project = self.project();
        let mut picture = self.shown_now();
        if self.playing.is_none() && !self.full_screen {
            self.onion(&mut picture);
        }
        // Where new artwork goes: under any groups, or right on top of what's loose in the open one.
        let under_groups = self.show_split(&mut picture, FADED);
        let from = if let Some(Gesture::Paint(p)) = &self.stage.gesture { p.from() } else { None };
        let repainted = picture.drawings.iter().position(|p| Some(p.drawing.id) == from && p.tint.is_none());
        if let (Some(n), Some(drawing)) = (repainted, &self.stage.live) {
            let old = &mut picture.drawings[n];
            (old.drawing, old.live) = (drawing.clone(), true);
        } else if let Some(drawing) = &self.stage.live {
            // On top of its own layer, under the ones above.
            let timeline = self.timeline();
            let n = timeline.layers.iter().position(|l| l.id == self.layer).unwrap_or(0);
            let on = |p: &Placed| timeline.item(p.item).map(|(m, _)| m);
            // A mask can be in there more than once, before some of what it masks.
            let at = picture.drawings.iter().rposition(|p| on(p).is_some_and(|m| m >= n)).map_or(0, |k| k + 1);
            // It gets the effects of the drawing it's going into.
            let joins = at.checked_sub(1).is_some_and(|k| on(&picture.drawings[k]) == Some(n));
            let (at, joins) = under_groups.map_or((at, joins), |at| (at, true));
            // Shapes are still where they were drawn on the stage.
            let lies = if drawing.pixels().is_some() { self.drawing_lies(self.layer) } else { Affine::IDENTITY };
            picture.insert(at, vec![Placed { live: true, ..Placed::new(drawing.clone(), lies, self.layer) }], joins);
            if timeline.mask_of(n).is_some()
                && let Some(g) = picture.groups.iter_mut().find(|g| g.from == at + 1 && matches!(g.look, Look::Masked { .. } | Look::Blend(_)))
                && matches!(g.look, Look::Masked { .. })
            {
                // The first thing on the lowest masked layer. It's masked as well.
                g.from = at;
            }
            if let Some(l) = timeline.layers.get(n).filter(|l| !joins && l.blend != Blend::Normal && l.masking != Masking::Mask) {
                add_group(&mut picture, Group { from: at, to: at + 1, look: Look::Blend(l.blend), background: false });
            }
        }
        if let Some(Gesture::Stroke { samples, erase: true }) = &self.stage.gesture
            && let Some(now) = self.drawing_on(self.layer)
        {
            let along = Arc::new(self.sweep(samples, true).transformed(&self.drawing_from(self.layer)));
            // Groups don't get rubbed out with it.
            let loose = self.stage.split.as_ref().filter(|s| s.drawing == now.id).map_or(Some(now.id), |s| s.parts[1].as_ref().map(|d| d.id));
            for p in picture.drawings.iter_mut().filter(|p| Some(p.drawing.id) == loose && p.tint.is_none()) {
                p.cut = Some(along.clone());
            }
        }
        // Outer timelines, back to the one that isn't opened in place.
        let mut within = Affine::IDENTITY;
        let mut around: Option<Picture> = None;
        for (n, step) in self.inside.iter().enumerate().skip(self.first_in_place()) {
            let which = n.checked_sub(1).map(|n| self.inside[n].scene);
            let layer = step.instance.and_then(|i| Some(project.timeline(which)?.layers[project.timeline(which)?.item(i)?.0].id));
            let mut outer = evaluate_open(project, which, step.outer_playhead, layer);
            outer.retain(|p| Some(p.item) != step.instance);
            for p in &mut outer.drawings {
                (p.at, p.alpha) = (within.mul(&p.at), p.alpha * FADED);
            }
            match &mut around {
                Some(all) => all.cover_with(outer),
                None => around = Some(outer),
            }
            within = within.mul(&self.placed_in_outer(n));
        }
        for p in &mut picture.drawings {
            p.at = within.mul(&p.at);
        }
        match around {
            Some(mut all) => {
                all.cover_with(picture);
                all
            }
            None => picture,
        }
    }

    /// Takes the current drawing apart if its groups have to look different from the rest of it, or if
    /// something is being drawn under them.
    fn split_groups(&mut self) {
        let drawing = matches!(self.stage.gesture, Some(Gesture::Stroke { .. } | Gesture::Span { .. }));
        let now = self.drawing_on(self.layer).filter(|d| (drawing || !self.opened().is_empty()) && d.still().is_none() && d.shapes().iter().any(|s| !s.groups.is_empty()));
        let Some(now) = now.filter(|_| self.playing.is_none() && !self.full_screen) else { return self.stage.split = None };
        let inside = self.opened().to_vec();
        if self.stage.split.as_ref().is_some_and(|s| s.drawing == now.id && s.inside == inside) {
            return;
        }
        let part = |r: std::ops::Range<usize>| (!r.is_empty()).then(|| Arc::new(Drawing::new(now.shapes()[r].to_vec())));
        self.stage.split = Some(Split { drawing: now.id, parts: groups::around(now.shapes(), &inside).map(part), inside });
    }

    /// Puts the parts of the split drawing in its place. What's outside the open group is faded.
    /// Returns where something new would go.
    fn show_split(&self, picture: &mut Picture, faded: f32) -> Option<usize> {
        let split = self.stage.split.as_ref()?;
        let n = picture.drawings.iter().position(|p| p.drawing.id == split.drawing && p.tint.is_none())?;
        let whole = picture.drawings[n].clone();
        let part = |(k, d): (usize, &Option<Arc<Drawing>>)| {
            let alpha = if k == 0 || k == 3 { whole.alpha * faded } else { whole.alpha };
            Some(Placed { drawing: d.clone()?, alpha, ..whole.clone() })
        };
        let parts: Vec<Placed> = split.parts.iter().enumerate().filter_map(part).collect();
        let under = split.parts[..2].iter().flatten().count();
        let mut parts = parts.into_iter();
        // There's always one, or it wouldn't have been split.
        picture.drawings[n] = parts.next()?;
        picture.insert(n + 1, parts.collect(), true);
        Some(n + under)
    }

    /// Adds faint views of what comes before and after, under the current layer.
    fn onion(&self, picture: &mut Picture) {
        if !self.is_on(ONION) {
            return;
        }
        let timeline = self.timeline();
        let Some((n, layer)) = timeline.layers.iter().enumerate().find(|(_, l)| l.id == self.layer && !l.hidden) else { return };
        let mut all = Vec::new();
        for (back, most, tint) in [(true, ONION_BEFORE, [230, 60, 60, 255]), (false, ONION_AFTER, [40, 160, 80, 255])] {
            let near = self.around(layer, back, self.setting(most) as usize);
            all.extend(near.into_iter().enumerate().map(|(k, drawings)| (0.38 / (1.0 + 0.7 * k as f32), Color(tint), drawings)));
        }
        let on = |p: &Placed| timeline.item(p.item).map(|(m, _)| m);
        let at = picture.drawings.iter().rposition(|p| on(p).is_some_and(|m| m > n)).map_or(0, |k| k + 1);
        // Each goes in under the ones before it, so the nearest end up on top.
        for (alpha, tint, drawings) in all {
            let count = drawings.len();
            // A scene can have pieces that overlap, so it's faded as a whole.
            let alone = if count == 1 { alpha } else { 1.0 };
            picture.insert(at, drawings.into_iter().map(|p| Placed { alpha: alone, tint: Some(tint), ..p }).collect(), false);
            if count > 1 {
                add_group(picture, Group { from: at, to: at + count, look: Look::Fade(alpha), background: false });
            }
        }
    }

    /// The nearest things a layer shows before or after this moment, nearest first. A drawing
    /// counts once however long it's held. Whatever moves, and scenes, count on every frame that
    /// looks different.
    fn around(&self, layer: &engine::Layer, back: bool, most: usize) -> Vec<Vec<Placed>> {
        /// Something that holds still inside a scene isn't worth looking through for longer.
        const FAR: usize = 60;
        let rate = self.project().rate;
        let same = |a: &[Placed], b: &[Placed]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.drawing.id == b.drawing.id && a.at == b.at);
        let (mut found, mut looked) = (Vec::new(), 0);
        let mut last: Option<Vec<Placed>> = None;
        let mut f = self.frame();
        let mut here = true;
        while f >= 0 && found.len() < most && looked < FAR {
            looked += 1;
            let t = rate.frames(f);
            let past = |start: Tick, end: Tick| if back { rate.frame_at(start) - 1 } else { rate.count(end) };
            let step = if back { f - 1 } else { f + 1 };
            let Some(item) = layer.item_at(t) else {
                // Straight to the next one along.
                here = false;
                let next = if back { layer.items.iter().rfind(|i| i.end() <= t).map(|i| rate.count(i.end()) - 1) } else { layer.items.iter().find(|i| i.start > t).map(|i| rate.count(i.start)) };
                match next {
                    Some(n) if n != f => f = n,
                    _ => break,
                }
                continue;
            };
            let moves = item.motion().is_some_and(|m| m.keys.len() > 1);
            let cel = item.cels().into_iter().find(|c| item.start + c.at <= t && t < item.start + c.at + c.len);
            f = match (&item.kind, cel) {
                (Kind::Clip(_), _) => past(item.start, item.end()),
                (Kind::Cel(_) | Kind::Group(_), None) => step,
                (_, Some(c)) if !moves => {
                    if !here {
                        found.push(vec![Placed::new(c.drawing.clone(), self.lies_at(item, t), item.id)]);
                    }
                    last = None;
                    past(item.start + c.at, item.start + c.at + c.len)
                }
                _ => {
                    let now = evaluate_layer(self.project(), self.which(), layer.id, t);
                    if !here && !now.is_empty() && !last.as_ref().is_some_and(|l| same(l, &now)) {
                        found.push(now.clone());
                    }
                    last = Some(now);
                    let still = !moves && item.effects.is_empty() && item.instance().is_none_or(|i| self.project().scene_len(i.scene) <= rate.frame());
                    if still { past(item.start, item.end()) } else { step }
                }
            };
            here = false;
        }
        found
    }

    /// The size of the brush or eraser, how much it smooths, and how close its edge has to be.
    fn tip(&self, erase: bool) -> (f32, f32, f32) {
        let smooth = self.setting(SMOOTH) as f32 / 100.0;
        (self.setting(if erase { ERASER } else { BRUSH }) as f32, 0.2 + smooth * smooth * 12.0, (0.35 / self.stage_scale()).clamp(0.05, 0.35))
    }
    /// A finished stroke. Takes longer the longer the stroke is, so it's only for the end of one.
    fn outline(&self, samples: &[Sample], erase: bool) -> Path {
        let (size, smoothing, tolerance) = self.tip(erase);
        brush::outline(samples, &Tip::round(size), smoothing, tolerance)
    }
    /// The same for a stroke that isn't finished, in pieces that overlap.
    fn sweep(&self, samples: &[Sample], erase: bool) -> Path {
        let (size, smoothing, tolerance) = self.tip(erase);
        brush::sweep(samples, size, smoothing, tolerance)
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
        let (events, at, keys) = ui.input(|i| (i.events.clone(), i.pointer.interact_pos(), i.modifiers));
        let pressures = self.pen.take();
        let pressures = if self.feels_pressure() { pressures } else { Vec::new() };
        let over = response.contains_pointer();

        for e in &events {
            let egui::Event::PointerButton { pos, button, pressed: true, .. } = e else { continue };
            // The first click outside a menu only closes it.
            if !over || self.stage.gesture.is_some() || self.dialog.is_some() || egui::Popup::is_any_open(&ctx) {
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
        if response.secondary_clicked()
            && self.stage.gesture.is_none()
            && let Some(at) = at
        {
            self.right_click(place(at), REACH / scale);
        }
        if response.double_clicked()
            && (self.tool.selects() || self.tool == Tool::Points)
            && let Some(at) = at
        {
            self.double_click(place(at), REACH / scale, keys);
        }
    }

    fn press(&mut self, at: Vec2, on_screen: Pos2, pressure: f32, reach: f32, keys: egui::Modifiers, onto: &impl Fn(Vec2) -> Pos2) {
        self.commit();
        self.on_stage = true;
        let erase = self.tool == Tool::Eraser || (matches!(self.tool, Tool::Brush | Tool::PixelBrush) && self.pen.is_eraser());
        if !self.tool.selects() {
            if self.tool != Tool::Gradient {
                self.picked = None;
            }
            self.selection.clear();
        }
        if self.tool == Tool::PixelBrush || (erase && self.pixels_here().is_some()) {
            let stroke = self.start_painting(Sample::new(at, pressure), erase);
            self.stage.gesture = stroke.map(|s| Gesture::Paint(Box::new(s)));
            return;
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
            Tool::Bucket if let Some(d) = self.pixels_here() => {
                let at = self.drawing_from(self.layer).apply(at);
                if let Some(pixels) = d.pixels() {
                    self.fill_pixels(pixels, at);
                }
                None
            }
            Tool::PixelBrush => None,
            Tool::Bucket => {
                let into = self.drawing_from(self.layer);
                let (at, gap) = (into.apply(at), self.setting(GAP) as f32 * into.mean_scale());
                self.run(&Command::Fill { layer: self.layer, frame: self.frame(), at, paint: self.fill.clone(), gap, inside: self.opened().to_vec() });
                None
            }
            Tool::Gradient => {
                self.finish_merging();
                if let Some(grip) = self.grip_at(on_screen, onto) {
                    Some(Gesture::Grip { grip, from: at })
                } else {
                    (self.on_picked(at, reach) || self.pick_to_shade(at, reach)).then_some(Gesture::Lay { from: at })
                }
            }
            Tool::Text => {
                self.finish_merging();
                self.press_text(at, reach);
                None
            }
            Tool::Dropper => {
                self.finish_merging();
                self.take_color(at, reach);
                None
            }
            Tool::Points => {
                self.finish_merging();
                let picked = self.press_point(at, reach, keys.shift || keys.command);
                Some(picked.map_or(Gesture::Box { from: at, or: None }, |(point, or)| Gesture::Points { point, from: at, or }))
            }
            Tool::Lasso => {
                self.finish_merging();
                if self.grabs(at, on_screen, reach, onto) {
                    self.press_select(at, on_screen, reach, keys, onto)
                } else {
                    Some(Gesture::Lasso { points: vec![at], keys })
                }
            }
            Tool::Select => {
                self.finish_merging();
                self.press_select(at, on_screen, reach, keys, onto)
            }
        };
    }

    /// Selects what's under the pointer, for the menu that's about to open.
    fn right_click(&mut self, at: Vec2, reach: f32) {
        self.stop();
        self.commit();
        self.finish_merging();
        self.on_stage = true;
        if self.tool == Tool::Points {
            // Those that are picked already stay, whichever of them it's on.
            let _ = self.press_point(at, reach, false);
            return;
        }
        if self.on_picked(at, reach) {
            return;
        }
        match self.under(at, reach) {
            Some(Under::Item(id)) => {
                if !self.picked_items().contains(&id) {
                    self.picked = None;
                    self.selection = vec![id];
                }
                self.follow_selected_layer();
            }
            Some(Under::Shape { .. } | Under::Edge { .. }) => {
                if let Some((layer, drawing, shape)) = self.shape_under(at, reach) {
                    let shapes = engine::art::with_outlines(drawing.shapes(), &self.whole(layer, &drawing, shape));
                    self.pick(layer, drawing, shapes);
                }
            }
            None if self.selection_frame().is_some_and(|f| f.contains(at)) => {}
            None => {
                self.picked = None;
                self.selection.clear();
            }
        }
    }

    fn start(&self) -> Start {
        let now = self.project().rate.frames(self.frame());
        let items = self.picked_items();
        let all: Vec<&Item> = items.iter().filter_map(|id| self.timeline().item(*id)).map(|(_, i)| i).filter(|i| i.contains(now)).collect();
        let pixels = |i: &&Item| {
            let layer = self.timeline().item(i.id).map(|(n, _)| self.timeline().layers[n].id)?;
            Some((layer, i.drawing_at(self.playhead).filter(|_| self.is_loose_pixels(i))?.pixels()?.clone()))
        };
        Start {
            shapes: self.picks().map(|p| p.by).collect(),
            places: all.iter().filter_map(|i| Some((i.id, i.motion()?.place_at(now - i.start)))).collect(),
            pixels: all.iter().filter_map(pixels).collect(),
        }
    }

    /// Whether a press takes hold of what's selected already, by a handle or anywhere on it.
    fn grabs(&self, at: Vec2, on_screen: Pos2, reach: f32, onto: &impl Fn(Vec2) -> Pos2) -> bool {
        let frame = self.selection_frame().filter(|_| self.selected_pixels().is_none());
        frame.is_some_and(|f| f.handle_at(on_screen, onto).is_some())
            || self.on_picked(at, reach)
            || matches!(self.under(at, reach), Some(Under::Item(id)) if self.picked_items().contains(&id))
    }

    fn press_select(&mut self, at: Vec2, on_screen: Pos2, reach: f32, keys: egui::Modifiers, onto: &impl Fn(Vec2) -> Pos2) -> Option<Gesture> {
        if let Some(frame) = self.selection_frame().filter(|_| self.selected_pixels().is_none())
            && let Some(handle) = frame.handle_at(on_screen, onto)
            // Those keys select more, or less.
            && !(handle == Handle::Pivot && (keys.shift || keys.command))
        {
            return Some(Gesture::Handle { handle, from: at, frame, start: self.start() });
        }
        self.press_on(at, reach, keys)
    }

    /// Selects what's at a place, or gets ready to.
    fn press_on(&mut self, at: Vec2, reach: f32, keys: egui::Modifiers) -> Option<Gesture> {
        if let Some(way) = self.path_at(at, reach, keys.alt)
            && let Some(path) = self.timeline().item(way.item).and_then(|(_, i)| i.motion()?.path(way.key))
        {
            return Some(Gesture::Bend { item: way.item, key: way.key, path, grab: way.grab, from: at });
        }
        let more = keys.shift || keys.command;
        // Shapes that are already picked can be dragged by any part of them.
        if self.on_picked(at, reach) {
            return Some(Gesture::Move { from: at, start: self.start(), unpick: more });
        }
        match self.under(at, reach) {
            Some(Under::Item(id)) if !self.picked_items().contains(&id) && self.is_backdrop(id) => {
                if !more {
                    self.picked = None;
                    self.selection.clear();
                }
                Some(Gesture::Box { from: at, or: Some(id) })
            }
            Some(Under::Item(id)) => {
                let had = self.picked_items().contains(&id);
                if !had && !more {
                    self.picked = None;
                    self.selection.clear();
                }
                if self.picked.is_none()
                    && let Some((n, _)) = self.timeline().item(id)
                {
                    self.layer = self.timeline().layers[n].id;
                }
                self.add_item(id);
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
                    self.pick_more(layer, &drawing, shape, at, reach);
                    return None;
                }
                let whole = self.whole(layer, &drawing, shape);
                self.pick(layer, drawing, whole);
                Some(Gesture::Move { from: at, start: self.start(), unpick: false })
            }
            // Thin artwork is hard to hit, so anywhere in the selection's box will do.
            None if self.selection_frame().is_some_and(|f| f.contains(at)) => Some(Gesture::Move { from: at, start: self.start(), unpick: false }),
            None => {
                if !more {
                    self.picked = None;
                    self.selection.clear();
                }
                Some(Gesture::Box { from: at, or: None })
            }
        }
    }

    /// Moves what the selection turns around. For whole items that's kept, and for shapes only until
    /// something else is selected.
    pub(crate) fn set_pivot(&mut self, pivot: Vec2) {
        if let Some(p) = &mut self.picked {
            p.pivot = Some(pivot);
        } else if let [item] = self.selection[..] {
            self.try_out(Command::SetPivot { item, pivot });
        }
    }
    /// Puts it back in the middle.
    pub(crate) fn center_pivot(&mut self) {
        if let Some(f) = self.selection_frame() {
            self.set_pivot(f.rect.center());
            self.commit();
        }
    }

    fn double_click(&mut self, at: Vec2, reach: f32, keys: egui::Modifiers) {
        if let Some(way) = self.path_at(at, reach, keys.alt) {
            let bent = self.timeline().item(way.item).and_then(|(_, i)| i.motion()?.keys.get(way.key)).is_some_and(|k| k.bend.is_some());
            if bent {
                self.run(&Command::BendPath { item: way.item, key: way.key, bend: None });
            }
            return;
        }
        match self.under(at, reach) {
            Some(Under::Item(id)) if self.timeline().item(id).is_some_and(|(_, i)| i.title().is_some()) => self.edit_title(id),
            Some(Under::Item(id)) if self.timeline().item(id).is_some_and(|(_, i)| i.tween.is_some()) => self.edit_shapes(id),
            Some(Under::Item(id)) => self.enter_in_place(id),
            Some(Under::Shape { .. } | Under::Edge { .. }) => {
                if let Some((layer, drawing, shape)) = self.shape_under(at, reach) {
                    if self.enter_group(layer, &drawing, shape) || self.tool == Tool::Points {
                        return;
                    }
                    // Everything of its color that it's joined to, and the lines around it if it's a fill.
                    let joined = engine::art::joined(drawing.shapes(), shape);
                    let shapes = engine::art::with_outlines(drawing.shapes(), &joined);
                    self.pick(layer, drawing, shapes);
                }
            }
            None if self.leave_group() || self.shaping.take().is_some() => {}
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
                    let path = self.sweep(samples, false);
                    self.stage.live = Some(Arc::new(Drawing::new(vec![self.filled(path)])));
                }
            }
            Gesture::Paint(stroke) => {
                stroke.go(moved);
                self.stage.live = Some(stroke.shown());
            }
            Gesture::Span { from } => {
                let (start, end) = self.line_ends(*from, at, scale, keys);
                let shapes = if from.distance(at) * scale < STILL { Vec::new() } else { self.span(start, end, keys) };
                self.stage.live = Some(Arc::new(Drawing::new(shapes)));
            }
            Gesture::Box { .. } => {}
            Gesture::Lasso { points, .. } => {
                for s in moved {
                    if points.last().is_none_or(|l| l.distance(s.at) * scale > 1.0) {
                        points.push(s.at);
                    }
                }
            }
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
            Gesture::Handle { handle, from, frame, start } => match frame.pull(*handle, *from, at, keys.shift, keys.alt) {
                Pull::Turn(degrees) => {
                    let c = frame.turns_around();
                    let turn = Affine::translate(c.x, c.y).mul(&Affine::rotate(degrees.to_radians())).mul(&Affine::translate(-c.x, -c.y));
                    self.try_moving(start, &turn, |p| Place { turn: p.turn + degrees, at: turn.apply(p.at), ..*p });
                }
                Pull::Scale { by, fixed } => {
                    self.say(SCALE_HINT);
                    let (by, fixed) = self.picked.as_ref().map_or((by, fixed), |p| p.resized(&frame.rect, by, fixed, keys.shift));
                    let local = Affine::translate(fixed.x, fixed.y).mul(&Affine::scale(by.x, by.y)).mul(&Affine::translate(-fixed.x, -fixed.y));
                    let whole = frame.at.mul(&local).mul(&frame.at.inverse().unwrap_or(Affine::IDENTITY));
                    self.try_moving(start, &whole, |p| Place { scale: Vec2::new(p.scale.x * by.x, p.scale.y * by.y), at: whole.apply(p.at), ..*p });
                }
                Pull::Pivot(to) if self.trying.is_some() || (at - *from).length() * scale >= STILL => {
                    // It snaps to the box, which is where a joint often is.
                    let spot = frame.nearest_spot(to);
                    let near = frame.at.apply(spot).distance(frame.at.apply(to)) * scale < SNAP_REACH;
                    self.set_pivot(if near && !keys.command { spot } else { to });
                }
                Pull::Pivot(_) => {}
            },
            Gesture::Bend { item, key, path, grab, from } => {
                if self.trying.is_some() || (at - *from).length() * scale >= STILL {
                    let back = self.moved(*item).inverse().unwrap_or(Affine::IDENTITY);
                    let bent = raw::bend(path, *grab, back.apply(at) - back.apply(*from)).unwrap_or(*path);
                    // Close to straight is straight, or it would be hard to get back to.
                    let bend = (!nearly_straight(&bent, STRAIGHTEN / scale)).then(|| Bend::of(&bent));
                    let was = self.settled_timeline().item(*item).and_then(|(_, i)| i.motion()?.keys.get(*key)).and_then(|k| k.bend);
                    if bend == was {
                        self.trying = None;
                    } else {
                        self.try_out(Command::BendPath { item: *item, key: *key, bend });
                    }
                }
            }
            Gesture::Lay { from } => {
                if self.trying.is_some() || from.distance(at) * scale >= STILL {
                    self.lay_gradient(*from, if keys.shift { *from + leveled(at - *from) } else { at });
                }
            }
            Gesture::Grip { grip, from } => {
                if self.trying.is_some() || from.distance(at) * scale >= STILL {
                    self.pull_grip(*grip, *from, at, keys.shift);
                }
            }
            Gesture::Reshape { layer, grab, from, .. } => {
                if self.trying.is_some() || (at - *from).length() * scale >= STILL {
                    self.layer = *layer;
                    self.picked = None;
                    let back = self.drawing_from(*layer);
                    let by = back.apply(at) - back.apply(*from);
                    self.pull(*layer, *grab, &[], by, scale * self.drawing_lies(*layer).mean_scale().max(1e-3), keys);
                }
            }
            Gesture::Points { point, from, .. } => {
                if self.trying.is_some() || (at - *from).length() * scale >= STILL {
                    let layer = self.layer;
                    let back = self.drawing_from(layer);
                    let by = back.apply(at) - back.apply(*from);
                    let points = self.points.as_ref().map(|p| p.at.clone()).unwrap_or_default();
                    self.pull(layer, Grab::Corner(*point), &points, by, scale * self.drawing_lies(layer).mean_scale().max(1e-3), keys);
                }
            }
        }
        self.stage.gesture = Some(gesture);
    }

    /// Pulls an edge or corner as far as `by`, or to what it snaps to near there. Holding Shift
    /// keeps the curves on a corner as they are next to it, and Command turns snapping off. If there are
    /// picked `points`, they all go along with the corner.
    fn pull(&mut self, layer: Id, grab: Grab, points: &[Vec2], by: Vec2, scale: f32, keys: egui::Modifiers) {
        let frame = self.frame();
        let mut by = by;
        self.stage.snapped = None;
        if let Grab::Corner(p) = grab
            && self.is_on(SNAP_POINTS)
            && !keys.command
            && let Some(item) = self.settled_timeline().layer(layer).and_then(|l| l.item_at(self.playhead))
            && let Some(drawing) = item.drawing_at(self.playhead)
            && let loose = groups::loose(drawing.shapes(), self.opened_on(layer))
            && let with = if points.is_empty() { groups::together(&loose, &[p]) } else { points.to_vec() }
            && let Some(snap) = corners::snap(&loose, p, &with, p + by, SNAP_REACH / scale)
        {
            by = snap.at() - p;
            self.stage.snapped = Some(self.drawing_lies(layer).apply(snap.at()));
        }
        // A point that has joined something has to stay a point.
        let unify = if self.stage.snapped.is_some() { 0.0 } else { UNIFY / scale };
        let curves = if keys.shift { Curves::Stiff } else { Curves::Flow { unify } };
        let inside = self.opened_on(layer).to_vec();
        self.try_out(match points {
            [] => Command::Reshape { layer, frame, grab, by, curves, inside },
            points => Command::MovePoints { layer, frame, points: points.to_vec(), by, curves, inside },
        });
    }

    fn try_moving(&mut self, start: &Start, by: &Affine, place: impl Fn(&Place) -> Place) {
        let shapes = self.picks().zip(&start.shapes).map(|(p, was)| {
            let within = self.drawing_from(p.layer).mul(by).mul(&self.drawing_lies(p.layer));
            p.command(Change::Move(within.mul(was)))
        });
        let mut all: Vec<Command> = shapes.collect();
        all.extend(start.pixels.iter().map(|(layer, was)| self.moved_pixels(*layer, was, by)));
        if !start.places.is_empty() {
            // Effects can move an item too, and the drag is about where it's seen.
            let seen = |(id, p): &(Id, Place)| {
                let moved = self.moved(*id);
                let new = place(&Place { at: moved.apply(p.at), ..*p });
                (*id, Place { at: moved.inverse().map_or(p.at, |back| back.apply(new.at)), ..new })
            };
            let places = start.places.iter().map(seen).collect();
            all.push(Command::SetPlaces { places, frame: self.frame() });
        }
        self.try_together(all);
    }

    /// Puts new shapes on the current layer.
    fn draw(&mut self, shapes: Vec<Shape>, ctx: &egui::Context) {
        if shapes.iter().all(|s| s.path.is_empty()) {
            return;
        }
        let into = self.drawing_from(self.layer);
        let shapes = shapes.into_iter().map(|s| Shape { groups: self.opened().to_vec(), ..if into == Affine::IDENTITY { s } else { s.transformed(&into) } }).collect();
        self.draw_later(Command::Draw { layer: self.layer, frame: self.frame(), hold: self.setting(HOLD), shapes }, ctx);
    }
    /// Says why if the current layer can't be drawn on here.
    fn may_draw(&mut self) -> bool {
        let nothing = Command::Draw { layer: self.layer, frame: self.frame(), hold: 1, shapes: Vec::new() };
        let refused = nothing.draw_loosely(self.project()).err();
        refused.map(|why| self.say(why.0)).is_none()
    }

    /// Where a drag starts and ends. With Alt held, both ends of a line snap to the artwork. Shift
    /// decides which way it goes, so then only the start does.
    fn line_ends(&mut self, from: Vec2, to: Vec2, scale: f32, keys: egui::Modifiers) -> (Vec2, Vec2) {
        self.stage.snapped = None;
        if self.tool != Tool::Line || !keys.alt {
            return (from, to);
        }
        let start = self.landing(from, scale).unwrap_or(from);
        if !keys.shift {
            // Not where it started, or there'd be no line.
            self.stage.snapped = self.landing(to, scale).filter(|p| p.distance(start) * scale >= STILL);
        }
        (start, self.stage.snapped.unwrap_or(to))
    }

    /// The corner that the end of a line would snap to, on any layer that shows, or else the place on
    /// a line.
    fn landing(&self, at: Vec2, scale: f32) -> Option<Vec2> {
        let mut found: Vec<(bool, f32, Vec2)> = Vec::new();
        for l in self.settled_timeline().layers.iter().filter(|l| !l.hidden) {
            let Some(drawing) = l.item_at(self.playhead).and_then(|i| i.drawing_at(self.playhead)) else { continue };
            let (lies, back) = (self.drawing_lies(l.id), self.drawing_from(l.id));
            if let Some(s) = corners::land(drawing.shapes(), back.apply(at), SNAP_REACH / scale * back.mean_scale()) {
                let p = lies.apply(s.at());
                found.push((matches!(s, Snap::Line(_)), p.distance(at), p));
            }
        }
        found.into_iter().min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))).map(|f| f.2)
    }

    fn filled(&self, path: Path) -> Shape {
        Shape::fill(path, self.fill.clone()).painted(&self.fill)
    }
    fn lined(&self, path: Path, width: f32) -> Shape {
        Shape::line(path, self.line.clone(), width).painted(&self.line)
    }

    /// The shapes a drag with the line, rectangle or oval tool makes.
    fn span(&self, from: Vec2, to: Vec2, keys: egui::Modifiers) -> Vec<Shape> {
        let mut by = to - from;
        let width = self.amount(LINE);
        if self.tool == Tool::Line {
            if keys.shift {
                by = leveled(by);
            }
            return vec![self.lined(Path::line(from, from + by), width)];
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
        let fill = self.with_fill.then(|| self.filled(path.clone()));
        fill.into_iter().chain(self.with_line.then(|| self.lined(path.clone(), width))).collect()
    }

    fn release(&mut self, at: Vec2, scale: f32, ctx: &egui::Context) {
        match self.stage.gesture.take() {
            Some(Gesture::Stroke { samples, erase: true }) => {
                let along = self.outline(&samples, true).transformed(&self.drawing_from(self.layer));
                if self.drawing_on(self.layer).is_some() && !along.is_empty() {
                    self.run(&Command::Erase { layer: self.layer, frame: self.frame(), along, inside: self.opened().to_vec() });
                }
            }
            Some(Gesture::Stroke { samples, erase: false }) => {
                self.stage.live = None;
                let path = self.outline(&samples, false);
                self.draw(vec![self.filled(path)], ctx);
            }
            Some(Gesture::Paint(stroke)) => {
                self.stage.live = None;
                self.finish_painting(*stroke);
            }
            Some(Gesture::Span { .. }) => {
                self.stage.snapped = None;
                if let Some(drawing) = self.stage.live.take() {
                    self.draw(drawing.shapes().to_vec(), ctx);
                }
            }
            Some(Gesture::Box { from, or }) => {
                if from.distance(at) * scale >= STILL {
                    let area = geom::Rect::from_points(from, at);
                    if self.tool == Tool::Points { self.pick_points_in(area) } else { self.pick_inside(&Path::rect(area.min.x, area.min.y, area.width(), area.height())) }
                } else if let Some(id) = or {
                    self.add_item(id);
                    if self.picked.is_none()
                        && let Some((n, _)) = self.timeline().item(id)
                    {
                        self.layer = self.timeline().layers[n].id;
                    }
                }
            }
            Some(Gesture::Lasso { points, keys }) => {
                if points.iter().all(|p| p.distance(points[0]) * scale < STILL) {
                    // Only a click.
                    self.stage.gesture = self.press_on(points[0], REACH / scale, keys);
                    return self.release(at, scale, ctx);
                }
                let along = geom::fit_curve(&points, 1.0 / scale, 8.0 / scale, true);
                // Where the loop crosses itself is inside it too.
                self.pick_inside(&geom::planar::union(&[(&along, geom::FillRule::NonZero)]).unwrap_or(along));
            }
            Some(Gesture::Move { unpick, .. }) if self.trying.is_none() => match self.under(at, REACH / scale) {
                // A click on nothing, inside the selection's box.
                None => {
                    self.picked = None;
                    self.selection.clear();
                }
                Some(Under::Item(id)) if unpick => self.drop_item(id),
                Some(_) if unpick => self.unpick(at, REACH / scale),
                Some(_) => {}
            },
            Some(Gesture::Move { .. } | Gesture::Handle { .. } | Gesture::Bend { .. } | Gesture::Lay { .. } | Gesture::Grip { .. }) => self.commit(),
            Some(Gesture::Points { or, .. }) => {
                self.stage.snapped = None;
                if let Some((Command::MovePoints { by, .. }, _)) = &self.trying {
                    let by = *by;
                    self.commit();
                    self.points_moved(by);
                } else if let Some(or) = or {
                    self.pick_points(or);
                }
            }
            Some(Gesture::Reshape { more, .. }) => {
                self.stage.snapped = None;
                // Without a drag, it was a click on the shape.
                if self.trying.is_some() {
                    self.commit();
                } else if let Some((layer, drawing, shape)) = self.shape_under(at, REACH / scale) {
                    if more { self.pick_more(layer, &drawing, shape, at, REACH / scale) } else { self.pick(layer, drawing, vec![shape]) }
                }
            }
            Some(Gesture::Pan { .. }) | None => {}
        }
    }

    fn take_color(&mut self, at: Vec2, reach: f32) {
        let picture = self.shown_now();
        let found = picture.drawings.iter().enumerate().rev().filter(|(n, _)| !picture.is_masked(*n, at)).find_map(|(_, p)| {
            let local = p.at.inverse()?.apply(at);
            if let Some(s) = engine::art::hit(p.drawing.shapes(), local, reach).and_then(|n| p.drawing.shapes().get(n)) {
                return Some((s.paint.off(&s.bounds()), s.width.is_some()));
            }
            if let Some(Color([r, g, b, _])) = p.drawing.pixels().and_then(|p| p.color_at(local)) {
                return Some((Paint::Color(Color([r, g, b, 255])), self.coloring_lines));
            }
            let still = p.drawing.still()?;
            let within = still.within(local)?;
            let color = color_in(&*self.sources.frames.closest((still.media, still.at))?, within)?;
            Some((Paint::Color(color), self.coloring_lines))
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
        let dragged = matches!(self.stage.gesture, Some(Gesture::Move { .. } | Gesture::Handle { .. }));
        for p in self.picks().filter(|_| !dragged) {
            for s in p.shapes.iter().filter_map(|n| p.from.shapes().get(*n)) {
                for l in s.path.flatten(&self.drawing_lies(p.layer).mul(&p.by), 0.5 / scale) {
                    let points: Vec<Pos2> = l.points.iter().map(|q| onto(*q)).collect();
                    let line = Stroke::new(1.5, c.accent);
                    paint.add(if l.closed { egui::Shape::closed_line(points, line) } else { egui::Shape::line(points, line) });
                }
            }
        }
        self.motion_path(&paint, c.accent, onto);
        if self.tool == Tool::Gradient {
            self.draw_grips(&paint, c.accent, onto);
        }
        if self.tool == Tool::Points {
            self.draw_points(&paint, c.accent, at.map(place), REACH / scale, onto);
        }
        if self.tool.selects() {
            let handles = !matches!(self.stage.gesture, Some(Gesture::Move { .. })) && self.selected_pixels().is_none();
            if self.selection.len() > 1 || self.picked_several() {
                // Only what's under the playhead has a place on the stage.
                for id in self.picked_items() {
                    if let Some(f) = self.instance_frame(id) {
                        f.draw(&paint, c.accent, false, onto);
                    }
                }
            } else if let Some(mut f) = self.selection_frame() {
                if let Some((Command::ChangeShapes { change: Change::Move(by), .. }, _)) = &self.trying {
                    f.at = self.picked.as_ref().map_or(Affine::IDENTITY, |p| self.drawing_lies(p.layer)).mul(by);
                    f.rect = self.picked.as_ref().map_or(f.rect, |p| p.bounds(by));
                }
                f.draw(&paint, c.accent, handles, onto);
            }
        }
        if let Some(Gesture::Box { from, .. }) = &self.stage.gesture
            && let Some(at) = at
        {
            paint.rect(Rect::from_two_pos(onto(*from), at), 0, c.accent.gamma_multiply(0.12), Stroke::new(1.0, c.accent), StrokeKind::Inside);
        }

        if let Some(Gesture::Lasso { points, .. }) = &self.stage.gesture {
            let line: Vec<Pos2> = points.iter().map(|p| onto(*p)).collect();
            // It will be closed straight across.
            if let [first, .., last] = line.as_slice() {
                paint.line_segment([*first, *last], Stroke::new(1.0, c.accent.gamma_multiply(0.5)));
            }
            paint.add(egui::Shape::line(line, Stroke::new(1.5, c.accent)));
        }

        // Before a line is started, where it would start.
        let starts = at.filter(|_| self.tool == Tool::Line && self.stage.gesture.is_none() && ui.input(|i| i.modifiers.alt));
        if let Some(p) = self.stage.snapped.or_else(|| self.landing(place(starts?), scale)) {
            paint.circle(onto(p), 6.0, Color32::TRANSPARENT, Stroke::new(3.5, Color32::WHITE));
            paint.circle(onto(p), 6.0, Color32::TRANSPARENT, Stroke::new(2.0, c.accent));
        }

        let Some(at) = at else { return };
        let cursor = match self.tool {
            Tool::Brush => if self.show_size(&paint, at, BRUSH, Some(&self.fill), scale) < 4.0 { CursorIcon::Crosshair } else { CursorIcon::None },
            Tool::PixelBrush => if self.show_size(&paint, at, PIXEL_SIZE, Some(&self.fill), scale) < 4.0 { CursorIcon::Crosshair } else { CursorIcon::None },
            Tool::Eraser => if self.show_size(&paint, at, ERASER, None, scale) < 4.0 { CursorIcon::Crosshair } else { CursorIcon::None },
            Tool::Text => CursorIcon::Text,
            Tool::Gradient => self.grip_cursor(at, onto),
            Tool::Line | Tool::Rectangle | Tool::Oval => {
                if self.tool == Tool::Line || self.with_line {
                    self.show_size(&paint, at, LINE, Some(&self.line), scale);
                }
                // It still shows exactly where the line will go.
                CursorIcon::Crosshair
            }
            Tool::Bucket | Tool::Dropper => CursorIcon::Crosshair,
            Tool::Points if self.stage.gesture.is_none() && self.on_point(place(at), REACH / scale) => CursorIcon::PointingHand,
            Tool::Points => CursorIcon::Default,
            Tool::Select | Tool::Lasso if self.stage.gesture.is_some() => return,
            Tool::Lasso if !self.grabs(place(at), at, REACH / scale, onto) => CursorIcon::Crosshair,
            Tool::Select | Tool::Lasso => match self.selection_frame().filter(|_| self.selected_pixels().is_none()).and_then(|f| f.handle_at(at, onto)) {
                Some(Handle::Turn) => CursorIcon::Grab,
                Some(Handle::Pivot) => CursorIcon::PointingHand,
                Some(Handle::Scale(x, y)) => match (x, y) {
                    (0, _) => CursorIcon::ResizeVertical,
                    (_, 0) => CursorIcon::ResizeHorizontal,
                    _ if x == y => CursorIcon::ResizeNwSe,
                    _ => CursorIcon::ResizeNeSw,
                },
                None if let Some(way) = self.path_at(place(at), REACH / scale, ui.input(|i| i.modifiers.alt)) => {
                    paint.circle(onto(way.at), 4.0, Color32::WHITE, Stroke::new(1.5, c.accent));
                    CursorIcon::PointingHand
                }
                None => match self.under(place(at), REACH / scale) {
                    Some(Under::Edge { layer, grab, drawing }) if self.picked.is_none() => {
                        let lies = self.drawing_lies(layer);
                        self.show_grab(&paint, c.accent, grab, &|p| onto(lies.apply(p)));
                        if let Grab::Corner(p) = grab {
                            // Whatever would come along.
                            for q in self.grouped_with(layer, drawing.shapes(), p) {
                                self.show_grab(&paint, c.accent, Grab::Corner(q), &|p| onto(lies.apply(p)));
                            }
                        }
                        CursorIcon::PointingHand
                    }
                    Some(Under::Item(id)) if !self.selection.contains(&id) && self.is_backdrop(id) => CursorIcon::Default,
                    Some(_) => CursorIcon::Move,
                    None if self.selection_frame().is_some_and(|f| f.contains(place(at))) => CursorIcon::Move,
                    None => CursorIcon::Default,
                },
            },
        };
        ui.ctx().set_cursor_icon(cursor);
    }

    /// Shows how big what's drawn next will be, in the color it'll have. Says how far it reaches from
    /// the pointer on screen.
    fn show_size(&self, paint: &egui::Painter, at: Pos2, setting: &str, color: Option<&Paint>, scale: f32) -> f32 {
        let size = self.amount(setting) * scale / 2.0;
        let shown = size.max(1.5);
        // Once it's drawing, the drawing itself shows this.
        if let Some(color) = color.filter(|_| self.stage.gesture.is_none()) {
            let Color([r, g, b, a]) = engine::palette::color_of(&self.project().palette, color);
            paint.circle_filled(at, shown, Color32::from_rgba_unmultiplied(r, g, b, (f32::from(a) * 0.55) as u8));
        }
        paint.circle_stroke(at, shown + 0.75, Stroke::new(1.5, Color32::from_white_alpha(200)));
        paint.circle_stroke(at, shown, Stroke::new(1.0, Color32::from_black_alpha(200)));
        size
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

    /// The one thing that's selected, if it moves.
    fn selected_moving(&self) -> Option<(&Item, &Motion)> {
        let [one] = self.selection.as_slice() else { return None };
        let (_, item) = self.timeline().item(*one)?;
        Some((item, item.motion().filter(|m| m.keys.len() > 1)?))
    }

    /// Where its path is seen at a moment, counted from its start.
    fn seen_at(&self, item: &Item, t: Tick, p: Vec2) -> Vec2 {
        self.timeline().moved_by_effects(item, item.start + t, self.project().stage).apply(p)
    }

    /// Places along that path, close enough together for a bend to look smooth. Every so many of them
    /// is a frame, and that's the number that comes with them.
    fn path_seen(&self) -> Option<(usize, Vec<(Tick, Vec2)>)> {
        let (item, motion) = self.selected_moving()?;
        let rate = self.project().rate;
        let frames = rate.count(item.len).clamp(1, 2000);
        let each = (150 / frames).max(1);
        let place = |n: i64| {
            let t = Tick(rate.frame().0 * n / each);
            (t, self.seen_at(item, t, motion.place_at(t).at))
        };
        Some((each as usize, (0..=(frames - 1) * each).map(place).collect()))
    }

    /// The part of the selected item's path at a place. The item itself comes first, unless `over`.
    fn path_at(&self, at: Vec2, reach: f32, over: bool) -> Option<Way> {
        let (item, motion) = self.selected_moving()?;
        if !over && self.selection_frame().is_some_and(|f| f.contains(at)) {
            return None;
        }
        let (_, points) = self.path_seen()?;
        let near = points.windows(2).map(|w| {
            let ((t0, a), (t1, b)) = (w[0], w[1]);
            let (way, to) = (b - a, at - a);
            let share = if way.length() > 0.0 { (to.dot(way) / way.dot(way)).clamp(0.0, 1.0) } else { 0.0 };
            (t0 + Tick(((t1 - t0).0 as f64 * f64::from(share)) as i64), a.lerp(b, share))
        });
        let (t, on) = near.min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at))).filter(|n| n.1.distance(at) <= reach)?;
        let (key, grab) = motion.on_path(t)?;
        // One that jumps has no way there, and right at a keyframe there's nothing to pull.
        (motion.keys[key].ease != Ease::Jump).then(|| Way { item: item.id, key, grab: grab.clamp(0.1, 0.9), at: on })
    }

    /// The path a tweened item takes, with a dot for each frame.
    fn motion_path(&self, paint: &egui::Painter, color: Color32, onto: &impl Fn(Vec2) -> Pos2) {
        let (Some((item, i)), Some((each, points))) = (self.selected_moving(), self.path_seen()) else { return };
        let points: Vec<Pos2> = points.iter().map(|p| onto(p.1)).collect();
        for p in points.iter().step_by(each) {
            paint.circle_filled(*p, 1.8, color.gamma_multiply(0.8));
        }
        paint.add(egui::Shape::line(points, Stroke::new(1.0, color.gamma_multiply(0.5))));
        for k in &i.keys {
            let p = onto(self.seen_at(item, k.at, k.place.at));
            let r = 4.5;
            let diamond = vec![p + vec2(0.0, -r), p + vec2(r, 0.0), p + vec2(0.0, r), p + vec2(-r, 0.0)];
            paint.add(egui::Shape::convex_polygon(diamond, Color32::WHITE, Stroke::new(1.5, color)));
        }
    }
}

impl Stage {
    /// `stills` are the pictures from videos and images, in the order they come in `picture`.
    fn show(&mut self, frame: &eframe::Frame, picture: Picture, view: View, stills: Vec<Option<Arc<VideoFrame>>>) {
        let same = |old: &[Option<Arc<VideoFrame>>]| old.iter().map(|f| f.as_ref().map(Arc::as_ptr)).eq(stills.iter().map(|f| f.as_ref().map(Arc::as_ptr)));
        if self.drawn.as_ref().is_some_and(|(p, v, s)| *p == picture && *v == view && same(s)) {
            return;
        }
        let Some(gpu) = frame.wgpu_render_state() else { return };
        self.problem = self.redraw(gpu, &picture, &view, &stills).err();
        self.drawn = Some((picture, view, stills));
    }

    fn redraw(&mut self, gpu: &eframe::egui_wgpu::RenderState, picture: &Picture, view: &View, stills: &[Option<Arc<VideoFrame>>]) -> Result<(), String> {
        let painter = match &mut self.painter {
            Some(p) => p,
            none => none.insert(Painter::new(&gpu.device)?),
        };
        let ready: HashMap<Key, &Arc<VideoFrame>> = picture
            .drawings
            .iter()
            .filter_map(|p| p.drawing.still())
            .zip(stills)
            .filter_map(|(s, f)| Some(((s.media, s.at), f.as_ref()?)))
            .collect();
        painter.draw(&gpu.device, &gpu.queue, picture, view, &|id, at| ready.get(&(id, at)).map(|f| (*f).clone()))?;
        let resized = self.drawn.as_ref().is_none_or(|(_, v, _)| v.size != view.size);
        let Some(texture) = painter.view().filter(|_| resized) else { return Ok(()) };
        let mut renderer = gpu.renderer.write();
        match self.texture {
            Some(id) => renderer.update_egui_texture_from_wgpu_texture(&gpu.device, texture, wgpu::FilterMode::Linear, id),
            None => self.texture = Some(renderer.register_native_texture(&gpu.device, texture, wgpu::FilterMode::Linear)),
        }
        Ok(())
    }
}

/// The color at a place in a picture, given from 0 to 1 each way.
fn color_in(frame: &VideoFrame, at: Vec2) -> Option<Color> {
    let pixels = frame.to_rgba8();
    let (w, h) = (frame.width as usize, frame.height as usize);
    let (x, y) = (((at.x * w as f32) as usize).min(w.checked_sub(1)?), ((at.y * h as f32) as usize).min(h.checked_sub(1)?));
    let p = pixels.get((y * w + x) * 4..)?.first_chunk::<4>()?;
    Some(Color([p[0], p[1], p[2], 255]))
}
