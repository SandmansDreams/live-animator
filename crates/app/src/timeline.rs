//! The timeline along the bottom: layers, cels, frame groups, the ruler and the playhead.

use crate::actions::Action;
use crate::app::App;
use crate::clips::{on_volume_line, volume_area};
use crate::icons;
use crate::menus::tweened;
use crate::parts::icon_font;
use crate::theme::{Colors, colors};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Modifiers, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use engine::settings::SNAP;
use engine::{Blend, Command, Edge, Id, Instance, Item, Kind, Layer, Level, Masking, Media, Motion, Onto, Project, Rate, Tick, Timeline};
use std::collections::HashSet;
use std::sync::Arc;

const GUIDE: &str = "Only here to work from. It's never in an export.";

const NAMES: f32 = 184.0;
const ROW: f32 = 28.0;
/// Layers with clips are taller, to leave room for waveforms.
const CLIP_ROW: f32 = 50.0;
const RULER: f32 = 22.0;
/// How close to an item's edge counts as grabbing the edge.
const GRIP: f32 = 5.0;
/// How wide a frame can be, in points. All the way out, half a day fits in the window.
const ZOOM: (f32, f32) = (0.001, 80.0);
/// Items narrower than this can only be moved, as there's no aiming at an edge or a volume line.
/// With a whole film in view, most of them are.
const NARROW: f32 = 6.0;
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
    /// Where the layers were last drawn, and where each one's row begins without anything that's
    /// only being tried out.
    tracks: Rect,
    tops: Vec<f32>,
    /// What was selected when this redraw began, and what that's linked by. Quicker to look things
    /// up in than the selection itself.
    selected: HashSet<Id>,
    links: HashSet<Id>,
    /// The last right-click in empty space was under all the layers.
    under: bool,
}

/// What the mouse does to items on the timeline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edit {
    #[default]
    Move,
    Split,
    Stretch,
}

impl Default for View {
    fn default() -> View {
        View { scale: 14.0, left: 0.0, width: 800.0, fit: false, follow: false, tracks: Rect::NOTHING, tops: Vec::new(), selected: HashSet::new(), links: HashSet::new(), under: false }
    }
}

impl View {
    /// Zooms around a point on screen, given as a distance from the left edge.
    pub fn zoom(&mut self, by: f32, around: Option<f32>) {
        let around = around.unwrap_or(self.width / 2.0);
        let frame = self.left + around / self.scale;
        self.scale = (self.scale * by).clamp(ZOOM.0, ZOOM.1);
        self.left = (frame - around / self.scale).max(0.0);
    }
}

/// Something being dragged on the timeline.
pub enum Drag {
    Items { items: Vec<Id>, grabbed: Id, from: Pos2, row: usize },
    Edge { item: Id, edge: Edge, from: Pos2, stretch: bool },
    /// A file from the library that isn't on the timeline yet.
    New { media: Id },
    /// The volume line or one of its points. `at` is where on the sound it was grabbed.
    Volume { item: Id, was: Vec<Level>, point: Option<usize>, at: Tick, from: Pos2, area: Rect },
    /// How long an item's fade is. `was` is how long it had been.
    Fade { item: Id, edge: Edge, was: Tick, from: Pos2 },
    Layer { layer: Id },
    /// A keyframe, and the frame it was on.
    Key { item: Id, frame: i64, from: Pos2 },
    Box { from: Pos2, before: Vec<Id> },
    Playhead,
}

/// Turns times into places on screen and back.
#[derive(Clone, Copy)]
pub(crate) struct Map<'a> {
    pub origin: Pos2,
    left: f32,
    pub scale: f32,
    pub rate: Rate,
    /// How far down each layer's row starts, and where the last one ends.
    tops: &'a [f32],
}

impl Map<'_> {
    pub fn x(self, frame: f32) -> f32 {
        self.origin.x + (frame - self.left) * self.scale
    }
    /// Where a moment is, which can be partway through a frame.
    pub fn at(self, t: Tick) -> f32 {
        self.origin.x + (t.0 as f64 / self.rate.frame().0 as f64 - f64::from(self.left)) as f32 * self.scale
    }
    fn frame(self, x: f32) -> f32 {
        self.left + (x - self.origin.x) / self.scale
    }
    pub fn time(self, x: f32) -> Tick {
        Tick(((f64::from(self.left) + f64::from(x - self.origin.x) / f64::from(self.scale)) * self.rate.frame().0 as f64) as i64)
    }
    /// How long something this wide lasts.
    pub fn span(self, dx: f32) -> Tick {
        Tick((f64::from(dx) / f64::from(self.scale) * self.rate.frame().0 as f64) as i64)
    }
    /// The row at a height. Below the last one it's one more than there are.
    fn row(self, y: f32) -> isize {
        self.tops.partition_point(|t| *t <= y - self.origin.y) as isize - 1
    }
    fn top(self, n: usize) -> f32 {
        self.origin.y + self.tops.get(n).copied().unwrap_or_default()
    }
    fn count(self) -> isize {
        self.tops.len() as isize - 1
    }
}

impl App {
    pub(crate) fn timeline_ui(&mut self, ui: &mut Ui) {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            self.transport(ui);
            ui.separator();
            let (now, last) = (self.frame() + 1, self.last_frame() + 1);
            ui.label(format!("Frame {now} of {last}"));
            ui.label(egui::RichText::new(format!("{:.2} s", self.playhead.seconds())).weak());
            ui.separator();
            // Here too, so it's in reach whatever tool is in use and whatever is selected.
            let name = ui.label(egui::RichText::new(icons::TIMER).weak()).on_hover_text("Frame rate");
            name.widget_info(|| WidgetInfo::labeled(Role::Label, true, "Frame rate"));
            self.rate_control(ui, name.id);
        });
        ui.add_space(2.0);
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
        let frames = self.project().rate.count(self.timeline().last_end()) as f32;
        let now = self.frame() as f32;
        let v = &mut self.view;
        if std::mem::take(&mut v.fit) && frames > 0.0 {
            v.scale = (v.width / (frames * 1.05)).clamp(ZOOM.0, ZOOM.1);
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

    fn map<'a>(&self, origin: Pos2, tops: &'a [f32]) -> Map<'a> {
        Map { origin, left: self.view.left, scale: self.view.scale, rate: self.project().rate, tops }
    }

    /// Rows keep their height during a drag, so they don't jump about under the mouse.
    fn tops(&self, of: &Timeline) -> Vec<f32> {
        let settled = self.settled_timeline();
        let mut y = 0.0;
        let heights = of.layers.iter().map(|l| {
            let l = settled.layer(l.id).unwrap_or(l);
            if l.items.iter().any(|i| i.clip().is_some()) { CLIP_ROW } else { ROW }
        });
        let ends = heights.map(|h| {
            y += h;
            y
        });
        std::iter::once(0.0).chain(ends).collect()
    }

    /// Where a file dropped at a place on screen goes. `None` if that's not on the timeline.
    pub(crate) fn timeline_place(&self, p: Pos2, keys: Modifiers) -> Option<(Id, Tick, Onto)> {
        if !self.view.tracks.contains(p) {
            return None;
        }
        let m = self.map(self.view.tracks.min, &self.view.tops);
        // Not the layers on screen, because those can include what's being dragged.
        let layers = &self.settled_timeline().layers;
        let row = usize::try_from(m.row(p.y)).unwrap_or(0);
        let at = self.nearest(m, p.x, keys);
        let onto = if keys.alt { Onto::Insert } else { Onto::Overwrite };
        layers.get(row).map(|l| (l.id, at, onto)).or_else(|| layers.last().map(|l| (l.id, at, Onto::Bottom)))
    }

    /// The moment under the mouse, pulled to the start of the nearest frame or to anything closer
    /// by. Holding Command turns that off.
    fn nearest(&self, m: Map, x: f32, keys: Modifiers) -> Tick {
        let t = m.time(x).max(Tick::ZERO);
        if keys.command || !self.is_on(SNAP) {
            return t;
        }
        let frame = m.rate.snap(t);
        let near = self.targets(&[]).into_iter().map(|e| (e, (m.at(e) - x).abs())).filter(|(_, off)| *off <= PULL);
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map_or(frame, |(e, _)| e)
    }

    /// What things snap to: the edges of items, the playhead and the start.
    fn targets(&self, moving: &[Id]) -> Vec<Tick> {
        let rate = self.project().rate;
        let moving: HashSet<Id> = moving.iter().copied().collect();
        let others = self.settled_timeline().layers.iter().flat_map(|l| &l.items).filter(|i| !moving.contains(&i.id));
        others.flat_map(|i| [i.start, i.end()]).chain([rate.frames(self.frame()), Tick::ZERO]).collect()
    }

    fn ruler(&mut self, ui: &mut Ui, c: &Colors, rect: Rect) {
        let m = self.map(rect.min, &[]);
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
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                self.scrub_to(m.frame(p.x).floor() as i64);
            }
            if !ui.input(|i| i.pointer.any_down()) {
                self.drag = None;
            }
        }
    }

    fn rows(&mut self, ui: &mut Ui, c: &Colors, body: Rect, tracks_x: f32) {
        let project = self.project().clone();
        let timeline = self.timeline().clone();
        let tops = self.tops(&timeline);
        let tall = tops.last().copied().unwrap_or_default();
        let (all, _) = ui.allocate_exact_size(vec2(body.width(), (tall + ROW).max(ui.available_height())), Sense::hover());
        let tracks = Rect::from_min_max(pos2(tracks_x, all.top()), all.max);
        let m = self.map(tracks.min, &tops);
        self.view.selected = self.selection.iter().copied().collect();
        self.view.links = self.selected().filter_map(|i| i.link).collect();

        // There's always some space under the last layer, for dropping things into.
        let empty = ui.interact(tracks, ui.scope_id().with("tracks"), Sense::click_and_drag());
        let names = Rect::from_min_max(pos2(all.left(), all.top() + tall), pos2(tracks_x, all.bottom()));
        let under_names = ui.interact(names, ui.scope_id().with("under names"), Sense::click());
        if under_names.secondary_clicked() {
            self.view.under = true;
            self.selection.clear();
        }
        under_names.context_menu(|ui| self.empty_menu(ui));
        let chosen = self.layers();
        for (n, layer) in timeline.layers.iter().enumerate() {
            let row = Rect::from_min_max(pos2(all.left(), m.top(n)), pos2(all.right(), m.top(n + 1)));
            if !ui.is_rect_visible(row) {
                continue;
            }
            ui.painter().rect_filled(row, 0, if chosen.contains(&layer.id) { c.row_active } else { c.row });
            ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, c.line));
            let track = Rect::from_min_max(pos2(tracks_x, row.top()), row.max);
            self.grid(ui, c, m, track);
            for item in &layer.items {
                self.item(ui, c, &project, layer, n, item, m, track);
            }
            App::draw_crossfades(ui, c, layer, m, track);
            self.split_line(ui, c, m, track);
            self.name(ui, c, layer, chosen.contains(&layer.id), Rect::from_min_max(row.min, pos2(tracks_x, row.bottom())));
            if layer.id == self.layer {
                // The one that's drawn on, among however many are selected.
                let edge = Rect::from_min_max(row.min + vec2(0.0, 3.0), pos2(row.left() + 3.0, row.bottom() - 4.0));
                ui.painter().rect_filled(edge, 2, c.accent);
            }
        }
        self.empty_space(ui, &empty, &timeline, m);
        self.rename_item(ui, &timeline, m, tracks);
        self.dragging(ui, c, &timeline, m, tracks);
        if let Some((layer, at, onto)) = self.files_over.and_then(|p| self.timeline_place(p, ui.input(|i| i.modifiers))) {
            let paint = ui.painter().with_clip_rect(tracks.intersect(ui.clip_rect()));
            let row = timeline.layers.iter().position(|l| l.id == layer).filter(|_| onto != Onto::Bottom).unwrap_or(timeline.layers.len());
            let bottom = if onto == Onto::Bottom { m.top(row) + ROW } else { m.top(row + 1) };
            let area = Rect::from_min_max(pos2(m.at(at), m.top(row)), pos2(tracks.right(), bottom));
            paint.rect_filled(area, 0, c.accent.gamma_multiply(0.2));
            paint.vline(area.left(), area.y_range(), Stroke::new(2.0, c.accent));
        }
        self.view.tracks = tracks.intersect(ui.clip_rect());
        // Counted from the top of what can be seen, in case it's scrolled.
        let hidden = self.view.tracks.top() - tracks.top();
        self.view.tops = self.tops(self.settled_timeline()).iter().map(|t| t - hidden).collect();
    }

    /// Where the split tool would split.
    fn split_line(&self, ui: &Ui, c: &Colors, m: Map, track: Rect) {
        let Some(p) = ui.input(|i| i.pointer.hover_pos()).filter(|p| self.edit == Edit::Split && track.contains(*p) && ui.rect_contains_pointer(track)) else { return };
        let x = m.at(self.nearest(m, p.x, ui.input(|i| i.modifiers)));
        ui.painter().with_clip_rect(track.intersect(ui.clip_rect())).vline(x, track.y_range(), Stroke::new(1.5, c.playhead));
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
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

    fn name(&mut self, ui: &mut Ui, c: &Colors, layer: &Arc<Layer>, chosen: bool, rect: Rect) {
        let id = ui.scope_id().with(("layer", layer.id));
        let r = ui.interact(rect, id, Sense::click_and_drag());
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, &layer.name));
        ui.painter().vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, c.line));

        let eye = Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), vec2(24.0, ROW - 4.0));
        let shown = ui.interact(eye, id.with("eye"), Sense::click());
        let hint = if layer.hidden { "Show" } else { "Hide" };
        shown.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{hint} {}", layer.name)));
        let color = if shown.hovered() { c.text } else { c.faint_text };
        let icon = if layer.hidden { icons::EYE_SLASH } else { icons::EYE };
        ui.painter().text(eye.center(), Align2::CENTER_CENTER, icon, icon_font(15.0), color);
        if shown.on_hover_text(format!("{hint} this layer, picture and sound")).clicked() {
            self.run(&Command::HideLayer { layer: layer.id, hidden: !layer.hidden });
        }
        let lock = eye.translate(vec2(-22.0, 0.0));
        let pad = ui.interact(lock, id.with("lock"), Sense::click());
        let hint = if layer.locked { "Unlock" } else { "Lock" };
        pad.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{hint} {}", layer.name)));
        let color = if layer.locked { c.accent } else if pad.hovered() { c.text } else { c.faint_text };
        ui.painter().text(lock.center(), Align2::CENTER_CENTER, if layer.locked { icons::LOCKED } else { icons::UNLOCKED }, icon_font(14.0), color);
        let about = if layer.locked { "Unlock this layer" } else { "Lock this layer, so nothing on it can be changed by accident" };
        if pad.on_hover_text(about).clicked() {
            self.lock_layer(layer.id);
        }

        // What's masked is set in under its mask, with a line down the side.
        let inset = if layer.masking == Masking::Masked { 14.0 } else { 0.0 };
        if inset > 0.0 {
            ui.painter().vline(rect.left() + 14.0, rect.y_range(), Stroke::new(1.0, c.faint_text));
        }
        let kind = icons::layer(self.project(), layer);
        ui.painter().text(rect.left_center() + vec2(8.0 + inset, 0.0), Align2::LEFT_CENTER, kind, icon_font(15.0), c.faint_text);
        let text = Rect::from_min_max(pos2(rect.left() + 29.0 + inset, rect.top()), pos2(lock.left(), rect.bottom()));
        if self.is_renaming(layer.id) {
            return self.rename_box(ui, text.shrink2(vec2(0.0, 3.0)));
        }
        let color = if layer.hidden { c.faint_text } else { c.text };
        let mut free = text;
        for (mark, _) in [("fx", layer.effects.iter().any(|e| !e.off)), ("guide", layer.guide), ("mask", layer.masking == Masking::Mask), ("blend", layer.blend != Blend::Normal && layer.masking != Masking::Mask)].iter().filter(|m| m.1) {
            let drawn = ui.painter().text(free.right_center() - vec2(2.0, 0.0), Align2::RIGHT_CENTER, *mark, FontId::proportional(10.0), c.faint_text);
            free.max.x = drawn.left() - 4.0;
        }
        ui.painter().with_clip_rect(free.intersect(ui.clip_rect())).text(text.left_center(), Align2::LEFT_CENTER, &layer.name, FontId::proportional(12.5), color);

        if r.clicked() {
            self.choose_layer(layer.id, ui.input(|i| i.modifiers));
        } else if r.secondary_clicked() || r.drag_started() {
            self.layer = layer.id;
        }
        if r.double_clicked() {
            self.renaming = Some((layer.id, layer.name.clone()));
        }
        if r.drag_started() {
            self.drag = Some(Drag::Layer { layer: layer.id });
        }
        r.context_menu(|ui| {
            if crate::parts::menu_item(ui, icons::of(Action::Rename), "Rename", true).clicked() {
                self.renaming = Some((layer.id, layer.name.clone()));
                ui.close();
            }
            let mut locked = layer.locked;
            if ui.checkbox(&mut locked, "Locked").on_hover_text(crate::help::about(Action::LockLayer)).clicked() {
                self.lock_layer(layer.id);
                ui.close();
            }
            let mut guide = layer.guide;
            if ui.checkbox(&mut guide, "Guide Layer").on_hover_text(GUIDE).clicked() {
                self.run(&Command::SetGuide { layer: layer.id, guide });
                ui.close();
            }
            self.menu_actions(ui, &[Action::MaskLayer]);
            if self.can(Action::MaskedLayer) {
                self.menu_actions(ui, &[Action::MaskedLayer]);
            }
            if layer.masking != Masking::Mask {
                ui.menu_button("Blend Mode", |ui| self.blend_modes(ui, layer.id, layer.blend)).response.on_hover_text(crate::effects::BLEND);
            }
            ui.separator();
            self.new_layer_buttons(ui, layer.id, false);
            ui.separator();
            if crate::parts::menu_item(ui, icons::TRASH, "Delete Layer", self.can(Action::DeleteLayer)).clicked() {
                self.run(&Command::DeleteLayer(layer.id));
                ui.close();
            }
        });
    }

    // ----- items ----------------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn item(&mut self, ui: &mut Ui, c: &Colors, project: &Project, layer: &Layer, row: usize, item: &Item, m: Map, track: Rect) {
        let rate = project.rate;
        let x = |t: Tick| m.at(t);
        let rect = Rect::from_min_max(pos2(x(item.start), track.top() + 2.0), pos2(x(item.end()), track.bottom() - 3.0));
        if rect.right() < track.left() || rect.left() > track.right() {
            return;
        }
        let clip = track.intersect(ui.clip_rect());
        let paint = ui.painter().with_clip_rect(clip);
        let fade = |color: Color32| if layer.hidden { color.gamma_multiply(0.4) } else { color };
        let selected = self.view.selected.contains(&item.id);
        match &item.kind {
            // Cels always show one by one, however far out the view is.
            Kind::Cel(_) if item.tween.is_some() => {
                paint.rect_filled(rect.shrink2(vec2(0.5, 0.0)), 2, fade(c.tween));
                paint.vline(rect.left(), rect.y_range(), Stroke::new(1.0, fade(c.cel_edge)));
            }
            Kind::Cel(d) => draw_cel(&paint, c, rect, m.scale, d.is_empty(), &fade),
            Kind::Group(cels) if m.scale >= OPEN_GROUPS => {
                let band = if item.name.is_empty() { 3.0 } else { 10.0 };
                for cel in cels {
                    let start = item.start + cel.at;
                    let r = Rect::from_min_max(pos2(x(start), rect.top() + band), pos2(x(start + cel.len), rect.bottom()));
                    draw_cel(&paint, c, r, m.scale, cel.drawing.is_empty(), &fade);
                }
                let band = Rect::from_min_size(rect.min, vec2(rect.width(), band));
                paint.rect_filled(band, 0, fade(c.group));
                let seen = band.intersect(clip);
                paint.with_clip_rect(seen).text(seen.left_center() + vec2(5.0, 0.0), Align2::LEFT_CENTER, &item.name, FontId::proportional(9.0), fade(c.text));
                paint.rect_stroke(rect, 2, Stroke::new(1.0, fade(c.group)), StrokeKind::Inside);
            }
            Kind::Group(cels) => {
                paint.rect_filled(rect.shrink2(vec2(0.5, 0.0)), 3, fade(c.group));
                let inner = paint.with_clip_rect(rect.shrink(3.0).intersect(clip));
                // Keyframes go along the bottom.
                let (up, size) = if item.tween.is_some() { (5.0, 10.0) } else { (0.0, 11.0) };
                let name = if item.name.is_empty() { format!("{} cels", cels.len()) } else { item.name.clone() };
                inner.text(rect.left_center() + vec2(18.0, -up), Align2::LEFT_CENTER, name, FontId::proportional(size), c.text);
            }
            Kind::Instance(i) => draw_instance(&paint, c, project, item, i, rect, &x, &fade),
            Kind::Clip(clip) => self.draw_clip(&paint, c, project, item, clip, rect, m, &fade),
            Kind::Title(t) => {
                paint.rect_filled(rect.shrink2(vec2(0.5, 0.0)), 3, fade(c.title));
                let inner = paint.with_clip_rect(rect.shrink(3.0).intersect(clip));
                let up = if t.motion.keys.len() > 1 { 5.0 } else { 0.0 };
                let text = t.words.text.split_whitespace().collect::<Vec<_>>().join(" ");
                inner.text(rect.left_center() + vec2(18.0, -up), Align2::LEFT_CENTER, format!("{}  {text}", icons::item(project, item)), FontId::proportional(11.0), fade(c.text));
            }
        }
        if item.effects.iter().any(|e| !e.off) && rect.width() > 24.0 {
            paint.text(rect.right_top() + vec2(-14.0, 8.0), Align2::RIGHT_CENTER, "fx", FontId::proportional(10.0), fade(c.text));
        }
        // Where its effects have keyframes.
        for mark in item.effects.iter().filter(|e| !e.off).flat_map(|e| e.dials.values()).flat_map(|d| d.marks()).filter(|k| k.at >= Tick::ZERO && k.at < item.len) {
            paint.circle_filled(pos2(m.x(rate.frame_at(item.start + mark.at) as f32 + 0.5), rect.bottom() - 4.5), 2.0, fade(c.volume));
        }
        if selected {
            paint.rect_stroke(rect, 2, Stroke::new(2.0, c.picked), StrokeKind::Inside);
        } else if item.link.is_some_and(|l| self.view.links.contains(&l)) {
            paint.rect_stroke(rect, 2, Stroke::new(1.5, c.picked.gamma_multiply(0.5)), StrokeKind::Inside);
        }

        let r = ui.interact(rect.intersect(clip), ui.scope_id().with(("item", item.id)), Sense::click_and_drag());
        let (first, frames) = (rate.frame_at(item.start) + 1, rate.count(item.len));
        let what = match &item.kind {
            Kind::Cel(_) => "Cel",
            Kind::Group(_) if !item.name.is_empty() => &item.name,
            Kind::Group(_) => "Frame group",
            Kind::Instance(i) => project.scene(i.scene).map_or("Scene", |s| s.name.as_str()),
            Kind::Clip(c) => project.media(c.media).map_or("Clip", |m| m.name.as_str()),
            Kind::Title(_) => "Title",
        };
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, format!("{what} on {}, frame {first}, {frames} long", layer.name)));

        self.item_menu(&r, item, layer.id);
        let keys = ui.input(|i| i.modifiers);
        if self.edit == Edit::Split {
            if r.clicked()
                && let Some(p) = r.interact_pointer_pos()
            {
                (self.layer, self.on_stage) = (layer.id, false);
                self.run(&Command::Split { items: vec![item.id], at: self.nearest(m, p.x, keys) });
            }
            return;
        }
        // The volume line gives way to the edges, or short sounds couldn't be trimmed.
        let line = if item.sound().is_some() && self.edit == Edit::Move && rect.width() >= NARROW { Some(volume_area(rect)) } else { None };
        let on_line = |p: Pos2| near_edge(rect, p.x).is_none() && line.is_some_and(|a| on_volume_line(item, a, m, p));
        let edge = r.hover_pos().or(r.interact_pointer_pos()).and_then(|p| near_edge(rect, p.x));
        if r.hovered() && edge.is_some() && self.drag.is_none() {
            edge_cursor(ui, self.edit == Edit::Stretch || keys.alt);
        } else if self.drag.is_none() && r.hover_pos().is_some_and(on_line) {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        let more = keys.command || keys.shift;
        if r.clicked() || r.drag_started() {
            self.on_stage = false;
            self.picked = None;
            self.fresh = None;
        }
        if r.double_clicked()
            && let Some(p) = r.interact_pointer_pos()
        {
            if on_line(p) {
                return self.add_level(item, m.time(p.x) - item.start);
            }
            // Keyframes go along the bottom, so that part of a moving scene is for them.
            let on_keys = tweened(item).is_some() && p.y > rect.bottom() - 13.0;
            if item.instance().is_some() && !on_keys {
                return self.enter_in_place(item.id);
            }
            if item.sound().is_none() {
                return self.key_at(layer.id, Some(item), m.frame(p.x).floor() as i64);
            }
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
            // The volume can be changed while listening to it.
            if !on_line(from) {
                self.stop();
            }
            self.layer = layer.id;
            if !selected {
                if !more {
                    self.selection.clear();
                }
                self.selection.push(item.id);
            }
            self.drag = Some(match (near_edge(rect, from.x), item.sound(), line) {
                (Some(edge), ..) => Drag::Edge { item: item.id, edge, from, stretch: self.edit == Edit::Stretch || keys.alt },
                (None, Some(s), Some(area)) if on_line(from) => {
                    Drag::Volume { item: item.id, was: s.levels.clone(), point: None, at: m.time(from.x) - item.start, from, area }
                }
                _ => Drag::Items { items: self.selection.clone(), grabbed: item.id, from, row },
            });
        }
        if let Some(i) = tweened(item) {
            self.keyframes(ui, c, project, layer, item, i, rect, m, clip);
        }
        if let Some(area) = line {
            self.volume_points(ui, c, layer, item, area, m, clip);
        }
        if self.edit == Edit::Move {
            self.fades(ui, c, item, what, rect, m, clip);
        }
    }

    /// The diamonds of an item's keyframes, for clicking and dragging.
    #[allow(clippy::too_many_arguments)]
    fn keyframes(&mut self, ui: &mut Ui, c: &Colors, project: &Project, layer: &Layer, item: &Item, i: &Motion, rect: Rect, m: Map, clip: Rect) {
        let paint = ui.painter().with_clip_rect(clip);
        let middle = |k: &engine::Key| m.x(project.rate.frame_at(item.start + k.at) as f32 + 0.5).clamp(rect.left(), rect.right());
        if let [a, .., b] = i.keys.as_slice() {
            // The movement from the first one to the last.
            paint.hline(middle(a)..=middle(b), rect.bottom() - 7.0, Stroke::new(1.5, c.text.gamma_multiply(0.45)));
        }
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
            let here = self.frame() == frame && self.view.selected.contains(&item.id);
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
                if crate::parts::menu_item(ui, icons::of(Action::DeleteKey), "Delete Keyframe", true).clicked() {
                    self.run(&Command::DeleteKey { item: item.id, frame });
                    ui.close();
                }
                if n + 1 < i.keys.len() {
                    self.ease_menu(ui, item.id, frame, k.ease);
                }
            });
        }
    }

    /// What double-clicking a frame does: a keyframe for whatever moves, a copy of a drawing that
    /// can be changed from there on, or a new cel where there's nothing.
    fn key_at(&mut self, layer: Id, item: Option<&Item>, frame: i64) {
        self.stop();
        self.go_to(frame);
        (self.layer, self.picked) = (layer, None);
        let t = self.project().rate.frames(frame);
        match item {
            Some(i) if i.cels().is_empty() || tweened(i).is_some() => {
                self.selection = vec![i.id];
                if !i.motion().is_some_and(|m| m.keys.len() > 1 && m.keys.iter().any(|k| i.start + k.at == t)) {
                    self.run(&Command::AddKey { item: i.id, frame });
                }
            }
            // A cel that starts here is as good as a keyframe already.
            Some(i) if i.cels().iter().any(|c| i.start + c.at == t) => self.selection = vec![i.id],
            _ => {
                let hold = self.setting(engine::settings::HOLD);
                self.run(&Command::NewCel { layer, frame, hold, copy: item.is_some() });
            }
        }
    }

    /// The box for renaming a group or instance, over the item itself. Short ones get some more
    /// room to type in.
    fn rename_item(&mut self, ui: &mut Ui, timeline: &Timeline, m: Map, tracks: Rect) {
        let Some((id, _)) = &self.renaming else { return };
        let Some((row, item)) = timeline.item(*id) else { return };
        let left = m.at(item.start).clamp(tracks.left(), (tracks.right() - 150.0).max(tracks.left()));
        let right = m.at(item.end()).clamp(left + 150.0, (left + 300.0).min(tracks.right()).max(left + 150.0));
        self.rename_box(ui, Rect::from_min_max(pos2(left, m.top(row) + 3.0), pos2(right, m.top(row) + ROW - 3.0)));
    }

    /// What right-clicking an empty part of the timeline offers.
    fn empty_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(190.0);
        let under = self.view.under;
        let beside = if under { self.timeline().layers.last().map_or(self.layer, |l| l.id) } else { self.layer };
        self.new_layer_buttons(ui, beside, under);
        ui.separator();
        if under {
            return self.menu_actions(ui, &[Action::Import, Action::SelectAll, Action::Fit]);
        }
        self.menu_actions(ui, &[Action::NewCel]);
        if !self.to_reach_playhead().is_empty() {
            self.menu_actions(ui, &[Action::ExtendTo]);
        }
        self.menu_actions(ui, &[Action::Paste, Action::SelectAll, Action::Fit]);
    }

    /// For adding a layer just above or below another one.
    fn new_layer_buttons(&mut self, ui: &mut Ui, beside: Id, below: bool) {
        for (label, guide) in [("New Layer", false), ("New Guide Layer", true)] {
            let icon = icons::of(if guide { Action::NewGuide } else { Action::NewLayer });
            let mut r = crate::parts::menu_item(ui, icon, label, true);
            if guide {
                r = r.on_hover_text(GUIDE);
            }
            if r.clicked() {
                self.run(&Command::AddLayer { beside: Some(beside), below, guide });
                ui.close();
            }
        }
        if !below {
            self.menu_actions(ui, &[Action::NewMask]);
        }
    }

    fn empty_space(&mut self, ui: &Ui, r: &egui::Response, timeline: &Timeline, m: Map) {
        if r.secondary_clicked()
            && let Some(p) = r.interact_pointer_pos()
        {
            let row = usize::try_from(m.row(p.y)).ok().and_then(|n| timeline.layers.get(n));
            self.view.under = row.is_none();
            (self.picked, self.on_stage) = (None, false);
            self.selection.clear();
            if let Some(l) = row {
                self.layer = l.id;
                // New cels and what's pasted go where the click was.
                self.go_to(m.frame(p.x).floor() as i64);
            }
        }
        r.context_menu(|ui| self.empty_menu(ui));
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
                self.more_layers.1.clear();
            }
            if let Some(p) = here {
                self.go_to(m.frame(p.x).floor() as i64);
                let row = usize::try_from(m.row(p.y)).ok().and_then(|n| timeline.layers.get(n));
                if r.double_clicked()
                    && self.edit == Edit::Move
                    && let Some(l) = row
                {
                    self.key_at(l.id, None, m.frame(p.x).floor() as i64);
                }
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
        let (at, down, keys) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.any_down(), i.modifiers));
        let Some(at) = at else {
            self.drag = Some(drag);
            return;
        };
        match &drag {
            Drag::Playhead => {}
            Drag::Items { items, grabbed, from, row } => {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                let layers = m.row(at.y).clamp(0, m.count() - 1) - *row as isize;
                let by = self.snapped(m, at.x - from.x, items, *grabbed, None, keys);
                let done = Command::MoveItems { items: items.clone(), by, layers, insert: keys.alt };
                if by == Tick::ZERO && layers == 0 {
                    self.trying = None;
                } else {
                    self.try_out(done);
                }
            }
            Drag::Edge { item, edge, from, stretch } => {
                edge_cursor(ui, *stretch);
                let by = self.snapped(m, at.x - from.x, &[*item], *item, Some(*edge), keys);
                let (item, edge) = (*item, *edge);
                if by == Tick::ZERO {
                    self.trying = None;
                } else {
                    self.try_out(if *stretch { Command::Stretch { items: self.selection.clone(), item, edge, by } } else { Command::ResizeItem { item, edge, by } });
                }
            }
            Drag::New { media } => self.drag_new(ui, c, *media, at, keys),
            Drag::Volume { item, was, point, at: grabbed, from, area } => {
                self.drag_volume(ui, *item, was, (*point, *grabbed), at - *from, *from, *area, m, keys);
            }
            Drag::Key { item, frame, from } => {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                if let Some((_, i)) = self.settled_timeline().item(*item) {
                    let (first, last) = (rate.frame_at(rate.round_up(i.start)), rate.count(i.end()) - 1);
                    let to = (*frame + ((at.x - from.x) / m.scale).round() as i64).clamp(first, last);
                    if to == *frame {
                        self.trying = None;
                    } else {
                        self.try_out(Command::MoveKey { item: *item, frame: *frame, to });
                    }
                }
            }
            Drag::Fade { item, edge, was, from } => self.drag_fade(ui, (*item, *edge, *was), at.x - from.x, m, at),
            Drag::Layer { layer } => {
                let to = m.row(at.y).clamp(0, m.count() - 1) as usize;
                self.try_out(Command::MoveLayer { layer: *layer, to });
            }
            Drag::Box { from, before } => {
                let area = Rect::from_two_pos(*from, at);
                let paint = ui.painter().with_clip_rect(tracks.intersect(ui.clip_rect()));
                paint.rect(area, 0, c.accent.gamma_multiply(0.15), Stroke::new(1.0, c.accent), StrokeKind::Inside);
                self.selection.clone_from(before);
                let before: HashSet<Id> = before.iter().copied().collect();
                for (n, l) in timeline.layers.iter().enumerate() {
                    if l.locked || m.top(n) > area.bottom() || m.top(n + 1) < area.top() {
                        continue;
                    }
                    let inside = l.items.iter().filter(|i| m.at(i.start) < area.right() && m.at(i.end()) > area.left());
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
            match drag {
                Drag::New { media } => self.drop_new(ui.ctx(), media, at),
                _ if keep => self.selection = selected,
                _ => {}
            }
        }
    }

    /// How far a drag goes, after snapping. Clips can go between frames while Command is held.
    fn snapped(&self, m: Map, dx: f32, moving: &[Id], grabbed: Id, edge: Option<Edge>, keys: Modifiers) -> Tick {
        let rate = m.rate;
        let by = m.span(dx);
        let whole = rate.snap(by);
        let timeline = self.settled_timeline();
        let Some((_, item)) = timeline.item(grabbed) else { return whole };
        let along = self.along_with(moving);
        let free = timeline.find_all(&along).iter().all(|(_, i)| i.clip().is_some());
        if keys.command || !self.is_on(SNAP) {
            return if free { by } else { whole };
        }
        if dx.abs() < 3.0 {
            return Tick::ZERO;
        }
        let mine: &[Tick] = match edge {
            Some(Edge::Start) => &[item.start],
            Some(Edge::End) => &[item.end()],
            None => &[item.start, item.end()],
        };
        // Without anything close by, clips go to the start of a frame.
        let first = mine[0];
        let framed = if free { rate.snap(first + by) - first } else { whole };
        self.targets(&along)
            .into_iter()
            .flat_map(|t| mine.iter().map(move |f| t - *f))
            .map(|to| if free { to } else { rate.snap(to) })
            .filter(|to| *to != Tick::ZERO || dx.abs() < PULL)
            .map(|to| (to, (to.0 - by.0).abs()))
            .filter(|(_, off)| m.span(PULL).0 >= *off)
            .min_by_key(|(_, off)| *off)
            .map_or(framed, |(to, _)| to)
    }

    /// Items together with everything linked to them.
    pub(crate) fn along_with(&self, items: &[Id]) -> Vec<Id> {
        let all = || self.settled_timeline().layers.iter().flat_map(|l| &l.items);
        let items: HashSet<Id> = items.iter().copied().collect();
        let links: HashSet<Id> = all().filter(|i| items.contains(&i.id)).filter_map(|i| i.link).collect();
        all().filter(|i| items.contains(&i.id) || i.link.is_some_and(|l| links.contains(&l))).map(|i| i.id).collect()
    }

    /// Shows a file from the library where it would go.
    fn drag_new(&mut self, ui: &Ui, c: &Colors, media: Id, at: Pos2, keys: Modifiers) {
        let Some(m) = self.settled_media(media) else { return };
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        let name = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dragged file")));
        let text = name.layout_no_wrap(m.name.clone(), FontId::proportional(12.0), c.text);
        let place = Rect::from_min_size(at + vec2(12.0, 10.0), text.size());
        name.rect_filled(place.expand(4.0), 3, c.panel);
        name.galley(place.min, text, c.text);
        match self.timeline_place(at, keys) {
            Some((layer, at, onto)) => self.try_out(Command::PlaceMedia { media: vec![m], layer, at, skip: Tick::ZERO, onto }),
            None => self.trying = None,
        }
    }

    /// Letting go over the timeline has already placed it.
    fn drop_new(&mut self, ctx: &egui::Context, media: Id, at: Pos2) {
        if self.stage_area().contains(at)
            && let Some(m) = self.settled_media(media)
        {
            self.place(vec![m], self.layer, self.playhead, Onto::FreeSpace);
        }
        self.follow_selected();
        ctx.request_repaint();
    }

    fn settled_media(&self, id: Id) -> Option<Media> {
        self.editor.project().media(id).cloned()
    }

    fn playhead_line(&self, ui: &Ui, c: &Colors, ruler: Rect, body: Rect) {
        let m = self.map(ruler.min, &[]);
        let now = self.frame() as f32;
        let (x, end) = (m.x(now), m.x(now + 1.0));
        let clip = Rect::from_min_max(ruler.min, body.max);
        let paint = ui.painter().with_clip_rect(clip);
        paint.rect_filled(Rect::from_min_max(pos2(x, ruler.top()), pos2(end.max(x + 4.0), ruler.bottom())), 2, c.playhead.gamma_multiply(0.55));
        paint.vline(x, clip.y_range(), Stroke::new(1.5, c.playhead));
    }
}

pub(crate) fn diamond(paint: &egui::Painter, at: Pos2, r: f32, fill: Color32, edge: Color32) {
    let around = vec![at + vec2(0.0, -r), at + vec2(r, 0.0), at + vec2(0.0, r), at + vec2(-r, 0.0)];
    paint.add(egui::Shape::convex_polygon(around, fill, Stroke::new(1.0, edge)));
}

/// An instance is a named block, with a mark wherever its scene starts over.
#[allow(clippy::too_many_arguments)]
fn draw_instance(paint: &egui::Painter, c: &Colors, project: &Project, item: &Item, i: &Instance, rect: Rect, x: &dyn Fn(Tick) -> f32, fade: &dyn Fn(Color32) -> Color32) {
    let block = rect.shrink2(vec2(0.5, 0.0));
    paint.rect_filled(block, 3, fade(c.scene));
    let len = project.scene_len(i.scene);
    let lap = i.takes(len);
    // One frame long means it holds still, so there's no loop to see.
    if i.looping && len > project.rate.frame() && x(item.start + lap) - x(item.start) >= 5.0 {
        let mut t = item.start - i.takes(Tick(i.offset.0.rem_euclid(len.0))) + lap;
        while t < item.end() {
            let at = x(t);
            if at > paint.clip_rect().right() {
                break;
            }
            paint.vline(at, block.y_range(), Stroke::new(1.0, fade(c.cel_edge)));
            let notch = vec![pos2(at - 4.0, block.top()), pos2(at + 4.0, block.top()), pos2(at, block.top() + 5.0)];
            paint.add(egui::Shape::convex_polygon(notch, fade(c.text), Stroke::NONE));
            t = t + lap;
        }
    }
    let name = project.scene(i.scene).map_or("", |s| s.name.as_str());
    let inner = paint.with_clip_rect(rect.shrink2(vec2(3.0, 0.0)).intersect(paint.clip_rect()));
    // Keyframes go along the bottom.
    let y = if i.motion.keys.len() > 1 { rect.top() + 7.0 } else { rect.center().y };
    let size = if i.motion.keys.len() > 1 { 10.0 } else { 11.0 };
    inner.text(pos2(rect.left() + 6.0, y), Align2::LEFT_CENTER, format!("{}  {name}", icons::FILM_SLATE), FontId::proportional(size), fade(c.text));
}

/// The mouse over an edge that can be dragged. Stretching has its own: the usual arrows, between two
/// lines they push apart. No system has a cursor like that, so it's drawn.
fn edge_cursor(ui: &Ui, stretch: bool) {
    let at = ui.input(|i| i.pointer.latest_pos()).filter(|_| stretch);
    let Some(at) = at else { return ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal) };
    ui.ctx().set_cursor_icon(CursorIcon::None);
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("stretch cursor")));
    // The light edge keeps it visible over anything.
    for (width, color) in [(5.0, Color32::WHITE), (2.0, Color32::BLACK)] {
        let line = |a: egui::Vec2, b: egui::Vec2| {
            painter.line_segment([at + a, at + b], Stroke::new(width, color));
            // Round ends, so the light edge goes all the way around.
            painter.circle_filled(at + a, width / 2.0, color);
            painter.circle_filled(at + b, width / 2.0, color);
        };
        line(vec2(-7.0, 0.0), vec2(7.0, 0.0));
        for side in [-1.0, 1.0] {
            line(vec2(12.0 * side, -7.0), vec2(12.0 * side, 7.0));
            line(vec2(7.5 * side, 0.0), vec2(4.0 * side, -3.5));
            line(vec2(7.5 * side, 0.0), vec2(4.0 * side, 3.5));
        }
    }
}

fn near_edge(rect: Rect, x: f32) -> Option<Edge> {
    if rect.width() < NARROW {
        return None;
    }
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
    let dot = pos2(rect.left() + scale / 2.0, rect.center().y + 4f32.min(rect.height() / 2.0 - 4.0));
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
