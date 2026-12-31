//! How clips look on the timeline, and changing a sound's volume there.

use crate::actions::Action;
use crate::app::App;
use crate::theme::{Colors, colors};
use crate::timeline::{Drag, Map, diamond};
use eframe::egui::{self, Align2, Color32, FontId, Modifiers, Pos2, Rect, Role, Sense, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2};
use engine::clip::{gain, level_at};
use engine::{Clip, Command, Id, Item, Layer, Level, MediaKind, Part, Project, Tick};
use media::State;

/// How much room a clip's name takes, above its waveform.
const NAME: f32 = 14.0;
/// How close to the volume line counts as grabbing it.
const NEAR: f32 = 4.0;

/// Where a sound's waveform and volume line go.
pub(crate) fn volume_area(rect: Rect) -> Rect {
    Rect::from_min_max(pos2(rect.left(), rect.top() + NAME.min(rect.height() / 2.0)), rect.max - vec2(0.0, 1.0))
}

/// How high up a level sits, from 0 to 1. Spread out so the levels used most have the most room.
fn height(db: f32) -> f32 {
    let up = (db - Level::SILENT) / (Level::LOUDEST - Level::SILENT);
    up.clamp(0.0, 1.0).powi(2)
}
fn level_from(height: f32) -> f32 {
    Level::SILENT + (Level::LOUDEST - Level::SILENT) * height.clamp(0.0, 1.0).sqrt()
}
fn y_of(db: f32, area: Rect) -> f32 {
    area.bottom() - height(db) * area.height()
}

pub(crate) fn in_words(db: f32) -> String {
    if db <= Level::SILENT { "Silent".into() } else { format!("{db:+.1} dB") }
}

pub(crate) fn on_volume_line(item: &Item, area: Rect, m: Map, p: Pos2) -> bool {
    let Some(s) = item.sound() else { return false };
    (y_of(level_at(&s.levels, m.time(p.x) - item.start), area) - p.y).abs() <= NEAR
}

impl App {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_clip(&self, paint: &egui::Painter, c: &Colors, project: &Project, item: &Item, clip: &Clip, rect: Rect, m: Map, fade: &dyn Fn(Color32) -> Color32) {
        let Some(file) = project.media(clip.media) else { return };
        let missing = matches!(self.sources.pool.state(file.id), State::Missing(_));
        let color = match (&clip.part, file.kind) {
            _ if missing => c.missing,
            (Part::Sound(_), _) => c.sound,
            (_, MediaKind::Image) => c.image,
            _ => c.video,
        };
        let block = if rect.width() > 3.0 { rect.shrink2(vec2(0.5, 0.0)) } else { rect };
        paint.rect_filled(block, 3, fade(color));
        let clipped = paint.with_clip_rect(block.intersect(paint.clip_rect()));
        if let Some(s) = clip.sound().filter(|_| !missing) {
            let area = volume_area(rect);
            let wave = self.sources.waves.get(file, s.stream);
            let middle = area.center().y;
            let half = area.height() / 2.0 - 1.0;
            let ink = fade(c.wave);
            let mut mesh = egui::Mesh::default();
            let seen = block.intersect(clipped.clip_rect());
            let mut x = seen.left().floor();
            while x < seen.right() {
                let (a, b) = (m.time(x) - item.start, m.time(x + 1.0) - item.start);
                if let Some((lo, hi)) = wave.between(clip.media_time(a.max(Tick::ZERO)), clip.media_time(b.min(item.len))) {
                    let g = gain(level_at(&s.levels, a));
                    let at = |v: f32| middle - (v * g).clamp(-1.0, 1.0) * half;
                    let (top, bottom) = (at(hi), at(lo));
                    let grow = ((1.0 - (bottom - top)) / 2.0).max(0.0);
                    mesh.add_colored_rect(Rect::from_min_max(pos2(x, top - grow), pos2(x + 1.0, bottom + grow)), ink);
                }
                x += 1.0;
            }
            clipped.add(mesh);
            // The volume, as a line from point to point.
            let y = |t: Tick| y_of(level_at(&s.levels, t), area);
            let mut line = vec![pos2(rect.left(), y(Tick::ZERO))];
            line.extend(s.levels.iter().filter(|l| l.at > Tick::ZERO && l.at < item.len).map(|l| pos2(m.at(item.start + l.at), y_of(l.db, area))));
            line.push(pos2(rect.right(), y(item.len)));
            clipped.add(egui::Shape::line(line, Stroke::new(1.2, fade(c.volume))));
        }
        let mut name = file.name.clone();
        if clip.speed != 1.0 {
            name = format!("{name}  {:.0} %", clip.speed * 100.0);
        }
        if missing {
            name = format!("Missing: {name}");
        }
        clipped.text(rect.left_top() + vec2(6.0, 8.0), Align2::LEFT_CENTER, name, FontId::proportional(10.5), fade(c.text));
    }

    // ----- volume ---------------------------------------------------------------------------------

    /// Adds a point to the volume line without changing how it sounds.
    pub(crate) fn add_level(&mut self, item: &Item, at: Tick) {
        let Some(s) = item.sound() else { return };
        let mut levels = s.levels.clone();
        // A volume that's the same all through has a point that doesn't show.
        if let [only] = levels.as_mut_slice()
            && only.at == Tick::ZERO
        {
            only.at = at;
        } else {
            levels.push(Level { at, db: level_at(&s.levels, at) });
        }
        self.run(&Command::SetLevels { item: item.id, levels });
    }

    /// The points of the volume line, for dragging and deleting.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn volume_points(&mut self, ui: &mut Ui, c: &Colors, layer: &Layer, item: &Item, area: Rect, m: Map, clip: Rect) {
        let Some(s) = item.sound() else { return };
        if let [only] = s.levels.as_slice()
            && only.at == Tick::ZERO
        {
            return;
        }
        for (n, l) in s.levels.iter().enumerate().filter(|(_, l)| l.at >= Tick::ZERO && l.at <= item.len) {
            let at = pos2(m.at(item.start + l.at), y_of(l.db, area));
            let touch = Rect::from_center_size(at, Vec2::splat(11.0)).intersect(clip);
            let r = ui.interact(touch, ui.scope_id().with(("level", item.id, n)), Sense::click_and_drag());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Volume point {} on {}", n + 1, layer.name)));
            diamond(&ui.painter().with_clip_rect(clip), at, 4.0, if r.hovered() { c.accent } else { c.volume }, c.cel_edge);
            if r.drag_started()
                && let Some(from) = ui.input(|i| i.pointer.press_origin())
            {
                self.stop_unless_playing();
                (self.selection, self.picked, self.on_stage) = (vec![item.id], None, false);
                self.drag = Some(Drag::Volume { item: item.id, was: s.levels.clone(), point: Some(n), at: l.at, from, area });
            }
            r.context_menu(|ui| {
                if ui.button("Delete Volume Point").clicked() {
                    let mut levels = s.levels.clone();
                    levels.remove(n);
                    self.run(&Command::SetLevels { item: item.id, levels });
                    ui.close();
                }
            });
            r.on_hover_text(in_words(l.db));
        }
    }

    /// Volume can be changed while listening to it, but not while recording.
    fn stop_unless_playing(&mut self) {
        if self.recording.is_some() {
            self.stop();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn drag_volume(&mut self, ui: &Ui, item: Id, was: &[Level], (point, grabbed): (Option<usize>, Tick), by: Vec2, from: Pos2, area: Rect, m: Map, keys: Modifiers) {
        let Some(len) = self.settled_timeline().item(item).map(|(_, i)| i.len) else { return };
        let up = |y: f32| level_from((area.bottom() - y) / area.height().max(1.0));
        // From where the line really was, not from where it was grabbed.
        let start = point.and_then(|n| was.get(n)).map_or_else(|| level_at(was, grabbed), |l| l.db);
        let mut to = up(y_of(start, area) + by.y);
        if to.abs() < 0.7 && !keys.command {
            to = 0.0;
        }
        let change = to - start;
        let mut levels = was.to_vec();
        if let Some(l) = point.and_then(|n| levels.get_mut(n)) {
            l.db = to;
            let n = point.unwrap_or_default();
            let least = n.checked_sub(1).and_then(|k| was.get(k)).map_or(Tick::ZERO, |b| b.at + Tick(1));
            let most = was.get(n + 1).map_or(len, |a| a.at - Tick(1));
            l.at = (l.at + m.span(by.x)).min(most).max(least);
        } else if levels.is_empty() {
            levels.push(Level { at: Tick::ZERO, db: to });
        } else {
            // The points on both sides go together, so the line keeps its slope.
            let after = levels.partition_point(|l| l.at <= grabbed);
            for n in [after.checked_sub(1), Some(after)].into_iter().flatten() {
                if let Some(l) = levels.get_mut(n) {
                    l.db += change;
                }
            }
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        self.show_by_mouse(ui, from + by, &in_words(to));
        if levels == was {
            self.trying = None;
        } else {
            self.try_out(Command::SetLevels { item, levels });
        }
    }

    /// Shows a value next to the mouse while it's being dragged.
    pub(crate) fn show_by_mouse(&self, ui: &Ui, at: Pos2, value: &str) {
        let c = colors(ui);
        let paint = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dragged value")));
        let text = paint.layout_no_wrap(value.to_owned(), FontId::proportional(12.0), c.text);
        let place = Rect::from_min_size(at + vec2(12.0, -22.0), text.size());
        paint.rect_filled(place.expand(4.0), 3, c.panel);
        paint.galley(place.min, text, c.text);
    }

    // ----- menus ----------------------------------------------------------------------------------

    /// What a right-click on an item offers.
    pub(crate) fn item_menu(&mut self, r: &egui::Response, item: &Item, layer: Id) {
        if r.secondary_clicked() {
            (self.layer, self.picked, self.on_stage) = (layer, None, false);
            if !self.selection.contains(&item.id) {
                self.selection = vec![item.id];
            }
        }
        r.context_menu(|ui| self.right_click_menu(ui, true));
    }

    pub(crate) fn speed_field(&mut self, ui: &mut Ui, id: Id, speed: f64) {
        let name = ui.label("Speed").on_hover_text("Or drag its edges with the Stretch tool. Sounds keep their pitch.").id;
        let mut speed = speed * 100.0;
        let range = Clip::SPEEDS.start() * 100.0..=Clip::SPEEDS.end() * 100.0;
        let r = ui.add(egui::DragValue::new(&mut speed).range(range).speed(0.5).max_decimals(1).suffix(" %")).labelled_by(name);
        self.settle(&r, || Command::SetSpeed { items: vec![id], speed: speed / 100.0 });
    }

    /// The speed and volume of a clip, for the properties panel.
    pub(crate) fn clip_properties(&mut self, ui: &mut Ui, item: &Item, clip: &Clip) {
        let id = item.id;
        let c = colors(ui);
        let project = self.project().clone();
        let is_image = project.media(clip.media).is_some_and(|m| m.kind == MediaKind::Image);
        egui::Grid::new("clip").num_columns(2).show(ui, |ui| {
            if !is_image {
                self.speed_field(ui, id, clip.speed);
                ui.end_row();
            }
            if let Some(s) = clip.sound() {
                let name = ui.label("Volume").on_hover_text("At the playhead. Drag the line on the clip to change it there, and double-click the line to add a point.").id;
                let at = (self.playhead - item.start).max(Tick::ZERO).min(item.len);
                let now = level_at(&s.levels, at);
                let mut db = now;
                let field = egui::DragValue::new(&mut db).range(Level::SILENT..=Level::LOUDEST).speed(0.1).max_decimals(1).suffix(" dB");
                let r = ui.add(field).labelled_by(name);
                self.settle(&r, || {
                    let mut levels = s.levels.clone();
                    if levels.is_empty() {
                        levels.push(Level { at: Tick::ZERO, db: 0.0 });
                    }
                    levels.iter_mut().for_each(|l| l.db += db - now);
                    Command::SetLevels { item: id, levels }
                });
                ui.end_row();
            }
        });
        ui.horizontal_wrapped(|ui| {
            for a in [Action::BreakApart, Action::Unlink] {
                self.action_button(ui, a);
            }
        });
        if let State::Missing(why) = self.sources.pool.state(clip.media) {
            ui.colored_label(c.playhead, why);
            if ui.button("Find File…").clicked() {
                self.choose_files(crate::import::To::Replace(clip.media));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_and_heights_go_both_ways() {
        for db in [-60.0, -40.0, -12.0, 0.0, 6.0, 12.0] {
            assert!((level_from(height(db)) - db).abs() < 0.01, "{db}");
        }
    }
}
