//! The timeline along the bottom: layers, cels, frame groups, the ruler and the playhead.

use crate::app::App;
use crate::theme::{Colors, colors};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Modifiers, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use engine::settings::SNAP;
use engine::{Command, Edge, Id, Instance, Item, Kind, Layer, Project, Tick, Timeline};
use std::sync::Arc;

const NAMES: f32 = 170.0;
const ROW: f32 = 28.0;
const RULER: f32 = 22.0;
/// How close to an item's edge counts as grabbing the edge.
const GRIP: f32 = 5.0;
/// How far snapping reaches.
const PULL: f32 = 7.0;
/// Below this many points per frame, a group shows as one clip.
const OPEN_GROUPS: f32 = 10.0;

pub struct View {
    /// How wide a frame is, in points.
    pub scale: f32,
    /// The frame at the left edge.
    pub left: f32,
    width: f32,
    pub fit: bool,
    /// Bring the playhead into view.
    pub follow: bool,
}

impl Default for View {
    fn default() -> View {
        View { scale: 14.0, left: 0.0, width: 800.0, fit: false, follow: false }
    }
}

impl View {
    /// Zooms around a point on screen, given as a distance from the left edge.
    pub fn zoom(&mut self, by: f32, around: Option<f32>) {
        let around = around.unwrap_or(self.width / 2.0);
        let frame = self.left + around / self.scale;
        self.scale = (self.scale * by).clamp(0.05, 80.0);
        self.left = (frame - around / self.scale).max(0.0);
    }
}

/// Something being dragged on the timeline.
pub enum Drag {
    Items { items: Vec<Id>, grabbed: Id, from: Pos2, row: usize },
    Edge { item: Id, edge: Edge, from: Pos2 },
    Layer { layer: Id },
    /// A keyframe, and the frame it was on.
    Key { item: Id, frame: i64, from: Pos2 },
    Box { from: Pos2, before: Vec<Id> },
    Playhead,
}

/// Turns frames into places on screen and back.
#[derive(Clone, Copy)]
struct Map {
    origin: Pos2,
    left: f32,
    scale: f32,
}

impl Map {
    fn x(self, frame: f32) -> f32 {
        self.origin.x + (frame - self.left) * self.scale
    }
    fn frame(self, x: f32) -> f32 {
        self.left + (x - self.origin.x) / self.scale
    }
    fn row(self, y: f32) -> isize {
        ((y - self.origin.y) / ROW).floor() as isize
    }
}

impl App {
    pub(crate) fn timeline_ui(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            self.transport(ui);
            ui.add_space(8.0);
            let p = self.project();
            let (now, last) = (self.frame() + 1, self.last_frame() + 1);
            ui.label(format!("Frame {now} of {last}"));
            ui.label(egui::RichText::new(format!("{:.2} s at {} fps", self.playhead.seconds(), p.rate)).weak());
        });
        let c = colors(ui);
        let area = ui.available_rect_before_wrap();
        let tracks_x = area.left() + NAMES;
        self.view.width = (area.right() - tracks_x).max(50.0);
        self.move_view(ui, area, tracks_x);

        let ruler = Rect::from_min_max(pos2(tracks_x, area.top()), pos2(area.right(), area.top() + RULER));
        let body = Rect::from_min_max(pos2(area.left(), ruler.bottom()), area.max);
        ui.painter().rect_filled(Rect::from_min_max(area.min, pos2(area.right(), ruler.bottom())), 0, c.panel);
        ui.painter().rect_filled(body, 0, c.sunken);
        self.ruler(ui, c, ruler);

        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(body));
        rows.set_clip_rect(body.intersect(ui.clip_rect()));
        // Dragging moves cels here, so only the wheel and the bar scroll.
        let source = egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() };
        egui::ScrollArea::vertical().auto_shrink(false).scroll_source(source).show(&mut rows, |ui| self.rows(ui, c, body, tracks_x));
        self.playhead_line(ui, c, ruler, body);
        ui.allocate_rect(area, Sense::hover());
    }

    /// Scrolling, zooming, fitting and following the playhead.
    fn move_view(&mut self, ui: &Ui, area: Rect, tracks_x: f32) {
        let frames = self.project().rate.frame_at(self.timeline().end()) as f32;
        let now = self.frame() as f32;
        let v = &mut self.view;
        if std::mem::take(&mut v.fit) && frames > 0.0 {
            v.scale = (v.width / (frames * 1.05)).clamp(0.05, 80.0);
            v.left = 0.0;
        }
        if ui.rect_contains_pointer(area) {
            let (scroll, zoom, pointer) = ui.input(|i| (i.smooth_scroll_delta().x, i.zoom_delta(), i.pointer.hover_pos()));
            if zoom != 1.0 {
                v.zoom(zoom, pointer.map(|p| (p.x - tracks_x).max(0.0)));
            }
            v.left = (v.left - scroll / v.scale).max(0.0);
        }
        if std::mem::take(&mut v.follow) {
            let shown = v.width / v.scale;
            if now < v.left {
                v.left = now;
            } else if now + 1.0 > v.left + shown {
                v.left = (now - shown * 0.1).max(0.0);
            }
        }
    }

    fn map(&self, origin: Pos2) -> Map {
        Map { origin, left: self.view.left, scale: self.view.scale }
    }

    fn ruler(&mut self, ui: &mut Ui, c: &Colors, rect: Rect) {
        let m = self.map(rect.min);
        let fps = self.project().rate.fps().round() as i64;
        // The closest marks that leave room for their numbers.
        let step = [1, 2, 5, 10].into_iter().chain((0..).map(|k| (fps << k).max(1))).find(|s| *s as f32 * m.scale >= 46.0).unwrap_or(1);
        let paint = ui.painter().with_clip_rect(rect);
        let mut f = (m.left as i64 / step) * step;
        while m.x(f as f32) < rect.right() {
            let x = m.x(f as f32);
            paint.vline(x, rect.y_range(), Stroke::new(1.0, c.line));
            paint.text(pos2(x + 4.0, rect.center().y), Align2::LEFT_CENTER, f + 1, FontId::proportional(11.0), c.faint_text);
            f += step;
        }
        paint.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, c.line));
        let r = ui.interact(rect, ui.scope_id().with("ruler"), Sense::click_and_drag());
        r.widget_info(|| WidgetInfo::labeled(Role::Slider, true, "Ruler"));
        if r.drag_started() || r.clicked() {
            self.stop();
            self.drag = Some(Drag::Playhead);
        }
        if matches!(self.drag, Some(Drag::Playhead)) {
            if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
                self.go_to(m.frame(p.x).floor() as i64);
            }
            if !ui.input(|i| i.pointer.any_down()) {
                self.drag = None;
            }
        }
    }

    fn rows(&mut self, ui: &mut Ui, c: &Colors, body: Rect, tracks_x: f32) {
        let project = self.project().clone();
        let timeline = self.timeline().clone();
        let count = timeline.layers.len();
        let (all, _) = ui.allocate_exact_size(vec2(body.width(), (count as f32 * ROW).max(ui.available_height())), Sense::hover());
        let m = self.map(pos2(tracks_x, all.top()));
        let tracks = Rect::from_min_max(pos2(tracks_x, all.top()), all.max);

        // Under everything, for clicks on empty space.
        let empty = ui.interact(tracks, ui.scope_id().with("tracks"), Sense::click_and_drag());
        for (n, layer) in timeline.layers.iter().enumerate() {
            let row = Rect::from_min_size(pos2(all.left(), all.top() + n as f32 * ROW), vec2(all.width(), ROW));
            if !ui.is_rect_visible(row) {
                continue;
            }
            let active = layer.id == self.layer;
            ui.painter().rect_filled(row, 0, if active { c.row_active } else { c.row });
            ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, c.line));
            let track = Rect::from_min_max(pos2(tracks_x, row.top()), row.max);
            self.grid(ui, c, m, track);
            for item in &layer.items {
                self.item(ui, c, &project, layer, n, item, m, track);
            }
            self.name(ui, c, layer, Rect::from_min_max(row.min, pos2(tracks_x, row.bottom())));
        }
        self.empty_space(ui, &empty, &timeline, m);
        self.dragging(ui, c, &timeline, m, tracks);
    }

    fn grid(&self, ui: &Ui, c: &Colors, m: Map, track: Rect) {
        if m.scale < 6.0 {
            return;
        }
        let paint = ui.painter().with_clip_rect(track.intersect(ui.clip_rect()));
        let mut f = m.left.floor();
        while m.x(f) < track.right() {
            paint.vline(m.x(f), track.y_range(), Stroke::new(1.0, c.faint_line));
            f += 1.0;
        }
    }

    // ----- layer names ----------------------------------------------------------------------------

    fn name(&mut self, ui: &mut Ui, c: &Colors, layer: &Arc<Layer>, rect: Rect) {
        let id = ui.scope_id().with(("layer", layer.id));
        let r = ui.interact(rect, id, Sense::click_and_drag());
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, self.layer == layer.id, &layer.name));
        ui.painter().vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, c.line));

        let eye = Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), vec2(24.0, ROW - 4.0));
        let shown = ui.interact(eye, id.with("eye"), Sense::click());
        let hint = if layer.hidden { "Show" } else { "Hide" };
        shown.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{hint} {}", layer.name)));
        let color = if shown.hovered() { c.text } else { c.faint_text };
        draw_eye(ui, eye.center(), color, layer.hidden);
        if shown.on_hover_text(format!("{hint} this layer, picture and sound")).clicked() {
            self.run(&Command::HideLayer { layer: layer.id, hidden: !layer.hidden });
        }

        let text = Rect::from_min_max(pos2(rect.left() + 8.0, rect.top()), pos2(eye.left(), rect.bottom()));
        if self.renaming.as_ref().is_some_and(|(id, _)| *id == layer.id) {
            self.rename_box(ui, layer, text);
            return;
        }
        let color = if layer.hidden { c.faint_text } else { c.text };
        ui.painter().with_clip_rect(text.intersect(ui.clip_rect())).text(text.left_center(), Align2::LEFT_CENTER, &layer.name, FontId::proportional(13.0), color);

        if r.clicked() || r.secondary_clicked() || r.drag_started() {
            self.layer = layer.id;
        }
        if r.double_clicked() {
            self.renaming = Some((layer.id, layer.name.clone()));
        }
        if r.drag_started() {
            self.drag = Some(Drag::Layer { layer: layer.id });
        }
        r.context_menu(|ui| {
            if ui.button("Rename").clicked() {
                self.renaming = Some((layer.id, layer.name.clone()));
                ui.close();
            }
            if ui.add_enabled(self.can(crate::Action::DeleteLayer), egui::Button::new("Delete Layer")).clicked() {
                self.run(&Command::DeleteLayer(layer.id));
                ui.close();
            }
        });
    }

    fn rename_box(&mut self, ui: &mut Ui, layer: &Arc<Layer>, rect: Rect) {
        let Some((_, text)) = &mut self.renaming else { return };
        let r = ui.put(rect.shrink2(vec2(0.0, 3.0)), egui::TextEdit::singleline(text).id_salt("rename").hint_text("Layer name"));
        if !r.has_focus() && !r.lost_focus() {
            r.request_focus();
        }
        if r.lost_focus() {
            let (id, name) = self.renaming.take().unwrap_or((layer.id, String::new()));
            if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && name.trim() != layer.name {
                self.run(&Command::RenameLayer { layer: id, name });
            }
        }
    }

    // ----- items ----------------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn item(&mut self, ui: &mut Ui, c: &Colors, project: &Project, layer: &Layer, row: usize, item: &Item, m: Map, track: Rect) {
        let rate = project.rate;
        let x = |t: Tick| m.x(rate.frame_at(t) as f32);
        let rect = Rect::from_min_max(pos2(x(item.start), track.top() + 2.0), pos2(x(item.end()), track.bottom() - 3.0));
        if rect.right() < track.left() || rect.left() > track.right() {
            return;
        }
        let clip = track.intersect(ui.clip_rect());
        let paint = ui.painter().with_clip_rect(clip);
        let fade = |color: Color32| if layer.hidden { color.gamma_multiply(0.4) } else { color };
        let selected = self.selection.contains(&item.id);
        match &item.kind {
            // Cels always show one by one, however far out the view is.
            Kind::Cel(d) => draw_cel(&paint, c, rect, m.scale, d.is_empty(), &fade),
            Kind::Group(cels) if m.scale >= OPEN_GROUPS => {
                for cel in cels {
                    let start = item.start + cel.at;
                    let r = Rect::from_min_max(pos2(x(start), rect.top() + 3.0), pos2(x(start + cel.len), rect.bottom()));
                    draw_cel(&paint, c, r, m.scale, cel.drawing.is_empty(), &fade);
                }
                paint.rect_filled(Rect::from_min_size(rect.min, vec2(rect.width(), 3.0)), 0, fade(c.group));
                paint.rect_stroke(rect, 2, Stroke::new(1.0, fade(c.group)), StrokeKind::Inside);
            }
            Kind::Group(cels) => {
                paint.rect_filled(rect.shrink2(vec2(0.5, 0.0)), 3, fade(c.group));
                let inner = paint.with_clip_rect(rect.shrink(3.0).intersect(clip));
                inner.text(rect.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, format!("{} cels", cels.len()), FontId::proportional(11.0), c.text);
            }
            Kind::Instance(i) => draw_instance(&paint, c, project, item, i, rect, &x, &fade),
        }
        if selected {
            paint.rect_stroke(rect, 2, Stroke::new(2.0, c.accent), StrokeKind::Inside);
        }

        let r = ui.interact(rect.intersect(clip), ui.scope_id().with(("item", item.id)), Sense::click_and_drag());
        let (first, frames) = (rate.frame_at(item.start) + 1, rate.frame_at(item.len));
        let what = match &item.kind {
            Kind::Cel(_) => "Cel",
            Kind::Group(_) => "Frame group",
            Kind::Instance(i) => project.scene(i.scene).map_or("Scene", |s| s.name.as_str()),
        };
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, format!("{what} on {}, frame {first}, {frames} long", layer.name)));

        let edge = r.hover_pos().or(r.interact_pointer_pos()).and_then(|p| near_edge(rect, p.x));
        if r.hovered() && edge.is_some() && self.drag.is_none() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        let more = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        if r.clicked() || r.drag_started() {
            self.on_stage = false;
            self.picked = None;
        }
        if r.double_clicked() && item.instance().is_some() {
            return self.enter_in_place(item.id);
        }
        if r.clicked() {
            self.layer = layer.id;
            if !more {
                self.selection = vec![item.id];
                if let Some(p) = r.interact_pointer_pos() {
                    self.go_to(m.frame(p.x).floor() as i64);
                }
            } else if selected {
                self.selection.retain(|i| *i != item.id);
            } else {
                self.selection.push(item.id);
            }
        }
        if r.drag_started()
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            self.stop();
            self.layer = layer.id;
            if !selected {
                if !more {
                    self.selection.clear();
                }
                self.selection.push(item.id);
            }
            self.drag = Some(match near_edge(rect, from.x) {
                Some(edge) => Drag::Edge { item: item.id, edge, from },
                None => Drag::Items { items: self.selection.clone(), grabbed: item.id, from, row },
            });
        }
        if let Some(i) = item.instance().filter(|i| i.keys.len() > 1) {
            self.keyframes(ui, c, project, layer, item, i, rect, m, clip);
        }
    }

    /// The diamonds of an instance's keyframes, for clicking and dragging.
    #[allow(clippy::too_many_arguments)]
    fn keyframes(&mut self, ui: &mut Ui, c: &Colors, project: &Project, layer: &Layer, item: &Item, i: &Instance, rect: Rect, m: Map, clip: Rect) {
        let paint = ui.painter().with_clip_rect(clip);
        for (n, k) in i.keys.iter().enumerate() {
            let t = item.start + k.at;
            if !item.contains(t) {
                continue;
            }
            let frame = project.rate.frame_at(t);
            let at = pos2(m.x(frame as f32 + 0.5), rect.bottom() - 7.0);
            let size = (m.scale / 2.0).clamp(2.5, 5.0);
            // By its place in the list, so it's still the same one while it moves.
            let area = Rect::from_center_size(at, vec2(size * 2.0 + 2.0, 13.0)).intersect(clip);
            let r = ui.interact(area, ui.scope_id().with(("key", item.id, n)), Sense::click_and_drag());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Keyframe on {}, frame {}", layer.name, frame + 1)));
            let here = self.frame() == frame && self.selection.contains(&item.id);
            let fill = if here || r.hovered() { c.accent } else { c.text };
            diamond(&paint, at, size, fill, c.cel_edge);
            if r.clicked() || r.drag_started() {
                self.stop();
                (self.layer, self.selection, self.picked, self.on_stage) = (layer.id, vec![item.id], None, false);
            }
            if r.clicked() {
                self.go_to(frame);
            }
            if r.drag_started()
                && let Some(from) = ui.input(|i| i.pointer.press_origin())
            {
                self.drag = Some(Drag::Key { item: item.id, frame, from });
            }
            r.context_menu(|ui| {
                if ui.button("Delete Keyframe").clicked() {
                    self.run(&Command::DeleteKey { item: item.id, frame });
                    ui.close();
                }
            });
        }
    }

    fn empty_space(&mut self, ui: &Ui, r: &egui::Response, timeline: &Timeline, m: Map) {
        let more = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        let here = r.interact_pointer_pos();
        if r.clicked() || r.drag_started() {
            self.on_stage = false;
            self.picked = None;
        }
        if let Some(p) = here
            && (r.clicked() || r.drag_started())
            && let Some(l) = usize::try_from(m.row(p.y)).ok().and_then(|n| timeline.layers.get(n))
        {
            self.layer = l.id;
        }
        if r.clicked() {
            if !more {
                self.selection.clear();
            }
            if let Some(p) = here {
                self.go_to(m.frame(p.x).floor() as i64);
            }
        }
        if r.drag_started()
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            self.drag = Some(Drag::Box { from, before: if more { self.selection.clone() } else { Vec::new() } });
        }
    }

    // ----- dragging -------------------------------------------------------------------------------

    /// Works from the mouse itself, not from the thing under it, which moves as it's dragged.
    fn dragging(&mut self, ui: &Ui, c: &Colors, timeline: &Timeline, m: Map, tracks: Rect) {
        let rate = self.project().rate;
        let Some(drag) = self.drag.take() else { return };
        let (at, down, keys) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_down(), i.modifiers));
        let Some(at) = at else {
            self.drag = Some(drag);
            return;
        };
        match &drag {
            Drag::Playhead => {}
            Drag::Items { items, grabbed, from, row } => {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                let layers = m.row(at.y).clamp(0, timeline.layers.len() as isize - 1) - *row as isize;
                let frames = self.snapped(m, at.x - from.x, items, *grabbed, None, keys);
                let done = Command::MoveItems { items: items.clone(), frames, layers, insert: keys.alt };
                if frames == 0 && layers == 0 {
                    self.trying = None;
                } else {
                    self.try_out(done);
                }
            }
            Drag::Edge { item, edge, from } => {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                let frames = self.snapped(m, at.x - from.x, &[*item], *item, Some(*edge), keys);
                if frames == 0 {
                    self.trying = None;
                } else {
                    self.try_out(Command::ResizeItem { item: *item, edge: *edge, frames });
                }
            }
            Drag::Key { item, frame, from } => {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                if let Some((_, i)) = self.settled_timeline().item(*item) {
                    let (first, last) = (rate.frame_at(i.start), rate.frame_at(i.end()) - 1);
                    let to = (*frame + ((at.x - from.x) / m.scale).round() as i64).clamp(first, last);
                    if to == *frame {
                        self.trying = None;
                    } else {
                        self.try_out(Command::MoveKey { item: *item, frame: *frame, to });
                    }
                }
            }
            Drag::Layer { layer } => {
                let to = m.row(at.y).clamp(0, timeline.layers.len() as isize - 1) as usize;
                self.try_out(Command::MoveLayer { layer: *layer, to });
            }
            Drag::Box { from, before } => {
                let area = Rect::from_two_pos(*from, at);
                let paint = ui.painter().with_clip_rect(tracks.intersect(ui.clip_rect()));
                paint.rect(area, 0, c.accent.gamma_multiply(0.15), Stroke::new(1.0, c.accent), StrokeKind::Inside);
                self.selection.clone_from(before);
                for (n, l) in timeline.layers.iter().enumerate() {
                    let y = m.origin.y + n as f32 * ROW;
                    if y > area.bottom() || y + ROW < area.top() {
                        continue;
                    }
                    let x = |t: Tick| m.x(rate.frame_at(t) as f32);
                    let inside = l.items.iter().filter(|i| x(i.start) < area.right() && x(i.end()) > area.left());
                    self.selection.extend(inside.map(|i| i.id).filter(|id| !before.contains(id)));
                }
            }
        }
        if down {
            self.drag = Some(drag);
        } else {
            let selected = self.selection.clone();
            let keep = matches!(drag, Drag::Items { .. });
            self.commit();
            if keep {
                self.selection = selected;
            }
        }
    }

    /// How many frames a drag covers, after snapping. Holding Command turns snapping off.
    fn snapped(&self, m: Map, dx: f32, moving: &[Id], grabbed: Id, edge: Option<Edge>, keys: Modifiers) -> i64 {
        let frames = (dx / m.scale).round() as i64;
        let timeline = self.settled_timeline();
        let Some((_, item)) = timeline.item(grabbed) else { return frames };
        if keys.command || !self.is_on(SNAP) || dx.abs() < 3.0 {
            return frames;
        }
        let rate = self.project().rate;
        let (start, end) = (rate.frame_at(item.start), rate.frame_at(item.end()));
        let mine: &[i64] = match edge {
            Some(Edge::Start) => &[start],
            Some(Edge::End) => &[end],
            None => &[start, end],
        };
        let others = timeline.layers.iter().flat_map(|l| &l.items).filter(|i| !moving.contains(&i.id));
        let targets = others.flat_map(|i| [rate.frame_at(i.start), rate.frame_at(i.end())]).chain([self.frame(), 0]);
        targets
            .flat_map(|t| mine.iter().map(move |f| t - f))
            .filter(|by| *by != 0 || dx.abs() < PULL)
            .map(|by| (by, (by as f32 * m.scale - dx).abs()))
            .filter(|(_, off)| *off <= PULL)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(frames, |(by, _)| by)
    }

    fn playhead_line(&self, ui: &Ui, c: &Colors, ruler: Rect, body: Rect) {
        let m = self.map(ruler.min);
        let now = self.frame() as f32;
        let (x, end) = (m.x(now), m.x(now + 1.0));
        let clip = Rect::from_min_max(ruler.min, body.max);
        let paint = ui.painter().with_clip_rect(clip);
        paint.rect_filled(Rect::from_min_max(pos2(x, ruler.top()), pos2(end.max(x + 4.0), ruler.bottom())), 2, c.playhead.gamma_multiply(0.55));
        paint.vline(x, clip.y_range(), Stroke::new(1.5, c.playhead));
    }
}

fn diamond(paint: &egui::Painter, at: Pos2, r: f32, fill: Color32, edge: Color32) {
    let around = vec![at + vec2(0.0, -r), at + vec2(r, 0.0), at + vec2(0.0, r), at + vec2(-r, 0.0)];
    paint.add(egui::Shape::convex_polygon(around, fill, Stroke::new(1.0, edge)));
}

/// An instance is a named block, with a mark wherever its scene starts over.
#[allow(clippy::too_many_arguments)]
fn draw_instance(paint: &egui::Painter, c: &Colors, project: &Project, item: &Item, i: &Instance, rect: Rect, x: &dyn Fn(Tick) -> f32, fade: &dyn Fn(Color32) -> Color32) {
    let block = rect.shrink2(vec2(0.5, 0.0));
    paint.rect_filled(block, 3, fade(c.scene));
    let len = project.scene_len(i.scene);
    // One frame long means it holds still, so there's no loop to see.
    if i.looping && len > project.rate.frame() && x(item.start + len) - x(item.start) >= 5.0 {
        let mut t = item.start - Tick(i.offset.0.rem_euclid(len.0)) + len;
        while t < item.end() {
            let at = x(t);
            if at > paint.clip_rect().right() {
                break;
            }
            paint.vline(at, block.y_range(), Stroke::new(1.0, fade(c.cel_edge)));
            let notch = vec![pos2(at - 4.0, block.top()), pos2(at + 4.0, block.top()), pos2(at, block.top() + 5.0)];
            paint.add(egui::Shape::convex_polygon(notch, fade(c.text), Stroke::NONE));
            t = t + len;
        }
    }
    let name = project.scene(i.scene).map_or("", |s| s.name.as_str());
    let inner = paint.with_clip_rect(rect.shrink2(vec2(3.0, 0.0)).intersect(paint.clip_rect()));
    // Keyframes go along the bottom.
    let y = if i.keys.len() > 1 { rect.top() + 7.0 } else { rect.center().y };
    let size = if i.keys.len() > 1 { 10.0 } else { 11.0 };
    inner.text(pos2(rect.left() + 6.0, y), Align2::LEFT_CENTER, name, FontId::proportional(size), fade(c.text));
}

fn near_edge(rect: Rect, x: f32) -> Option<Edge> {
    // Narrow items keep a middle to grab.
    let grip = GRIP.min(rect.width() / 4.0);
    if x >= rect.right() - grip {
        Some(Edge::End)
    } else if x <= rect.left() + grip {
        Some(Edge::Start)
    } else {
        None
    }
}

fn draw_cel(paint: &egui::Painter, c: &Colors, rect: Rect, scale: f32, empty: bool, fade: &dyn Fn(Color32) -> Color32) {
    let gap = if scale >= 4.0 { 0.5 } else { 0.0 };
    paint.rect_filled(rect.shrink2(vec2(gap, 0.0)), if scale >= 6.0 { 2 } else { 0 }, fade(if empty { c.cel_empty } else { c.cel }));
    paint.vline(rect.left(), rect.y_range(), Stroke::new(1.0, fade(c.cel_edge)));
    if scale < 8.0 {
        return;
    }
    // A dot on the frame where the drawing is, and a line along its hold.
    let dot = pos2(rect.left() + scale / 2.0, rect.center().y + 4.0);
    let ink = fade(c.text);
    if empty {
        paint.circle_stroke(dot, 2.5, Stroke::new(1.0, ink));
    } else {
        paint.circle_filled(dot, 3.0, ink);
    }
    if rect.width() > scale * 1.5 {
        paint.hline(dot.x + 5.0..=rect.right() - 4.0, dot.y, Stroke::new(1.0, ink.gamma_multiply(0.45)));
    }
}

fn draw_eye(ui: &Ui, at: Pos2, color: Color32, closed: bool) {
    let stroke = Stroke::new(1.3, color);
    let paint = ui.painter();
    let lid = |up: f32| -> Vec<Pos2> {
        (0..=10).map(|k| k as f32 / 10.0).map(|t| at + vec2((t - 0.5) * 14.0, up * 5.0 * (std::f32::consts::PI * t).sin())).collect()
    };
    paint.line(lid(1.0), stroke);
    if closed {
        for (x, y) in [(-4.0, 4.0), (0.0, 5.0), (4.0, 4.0)] {
            paint.line_segment([at + vec2(x, y), at + vec2(x * 1.3, y + 3.0)], stroke);
        }
    } else {
        paint.line(lid(-1.0), stroke);
        paint.circle_filled(at, 2.2, color);
    }
}
