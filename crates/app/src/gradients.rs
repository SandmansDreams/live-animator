//! Gradients: choosing their colors in the panel, and placing them on the stage.

use crate::app::App;
use crate::icons;
use crate::panels::color_button;
use crate::parts::{button, grid};
use crate::select::Under;
use crate::theme::colors;
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use engine::gradient::MOST;
use engine::palette::color_of;
use engine::{Change, Color, Command, Gradient, Grip, Id, Paint, Past, Shape, Stop};
use geom::Vec2;
use std::sync::Arc;

/// How near a grip has to be to take hold of it, in points.
const NEAR: f32 = 10.0;
/// Room for the scroll bar, which would cover the last color.
const SCROLL: f32 = 12.0;

pub(crate) fn shown(Color([r, g, b, a]): Color) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Draws a gradient's colors from left to right, over checks where it's see-through.
pub(crate) fn ramp(paint: &egui::Painter, area: Rect, g: &Gradient) {
    paint.rect_filled(area, 0, Color32::from_gray(210));
    if g.stops.iter().any(|s| s.color.0[3] < 255) {
        let size = 5.0;
        for n in 0..(area.width() / size).ceil() as usize {
            for row in (0..(area.height() / size).ceil() as usize).filter(|row| (row + n) % 2 == 0) {
                let check = Rect::from_min_size(area.min + vec2(n as f32, row as f32) * size, vec2(size, size));
                paint.rect_filled(check.intersect(area), 0, Color32::from_gray(150));
            }
        }
    }
    let mut mesh = egui::Mesh::default();
    let steps = 64;
    for n in 0..=steps {
        let t = n as f32 / steps as f32;
        let (x, color) = (egui::lerp(area.x_range(), t), shown(g.color_at(t)));
        mesh.colored_vertex(pos2(x, area.top()), color);
        mesh.colored_vertex(pos2(x, area.bottom()), color);
        if n > 0 {
            let k = n * 2;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k, k + 1);
        }
    }
    paint.add(mesh);
}

impl App {
    /// What the line or fill color is: that of the shapes picked on the stage or the selected title,
    /// or else what's drawn with next.
    pub(crate) fn painting(&self, lines: bool) -> Paint {
        if let Some((Command::ChangeShapes { change: Change::Paint { paint, lines: l }, .. }, _)) = &self.trying
            && *l == lines
        {
            return paint.clone();
        }
        if let Some(s) = self.picked_shape(lines) {
            return s.paint.off(&s.bounds());
        }
        let title = self.selected_title().filter(|_| !lines).map(|(_, t)| t.words.paint.clone());
        title.unwrap_or_else(|| if lines { self.line.clone() } else { self.fill.clone() })
    }

    /// The first of the picked shapes that's a line, or a fill.
    fn picked_shape(&self, lines: bool) -> Option<Shape> {
        self.picked.as_ref()?.moved().find(|s| s.width.is_some() == lines)
    }

    /// The color that a swatch would change, and that a new swatch gets.
    pub(crate) fn coloring(&self) -> Color {
        let paint = self.painting(self.coloring_lines);
        paint.gradient().map_or_else(|| color_of(&self.project().palette, &paint), |g| g.stops[self.stop_in(g)].color)
    }
    fn stop_in(&self, g: &Gradient) -> usize {
        self.color_stop.min(g.stops.len() - 1)
    }
    /// Changes the chosen color of a gradient. `false` if what's painted with isn't one.
    pub(crate) fn color_stop_with(&mut self, color: Color) -> bool {
        let paint = self.painting(self.coloring_lines);
        let Some(g) = paint.gradient() else { return false };
        let mut new = g.clone();
        new.stops[self.stop_in(g)].color = color;
        self.paint_with(Paint::Gradient(Arc::new(new)), false);
        true
    }

    /// One color or a gradient, and the gradient's colors.
    pub(crate) fn paint_kind(&mut self, ui: &mut egui::Ui) {
        let paint = self.painting(self.coloring_lines);
        let now = paint.gradient().map(|g| g.round);
        ui.horizontal(|ui| {
            for (kind, name) in [(None, "One Color"), (Some(false), "Linear"), (Some(true), "Radial")] {
                if !ui.selectable_label(now == kind, name).clicked() || now == kind {
                    continue;
                }
                let color = self.coloring();
                let new = match (kind, paint.gradient()) {
                    (None, _) => Paint::Color(color),
                    (Some(round), Some(g)) => Paint::Gradient(Arc::new(Gradient { round, ..g.clone() }.tidy())),
                    (Some(round), None) => {
                        self.color_stop = 0;
                        Paint::Gradient(Arc::new(Gradient::from_color(color, round)))
                    }
                };
                self.paint_with(new, false);
            }
        });
        if let Some(g) = paint.gradient().filter(|_| now == self.painting(self.coloring_lines).gradient().map(|g| g.round)) {
            self.gradient_colors(ui, g);
        }
    }

    fn gradient_colors(&mut self, ui: &mut egui::Ui, g: &Gradient) {
        let c = colors(ui);
        let mut new = g.clone();
        // A drag settles when the mouse is let go.
        let mut trying = false;
        let (area, whole) = ui.allocate_exact_size(vec2(ui.available_width() - SCROLL, 38.0), Sense::click());
        whole.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Gradient colors"));
        let bar = Rect::from_min_size(area.min + vec2(7.0, 2.0), vec2(area.width() - 14.0, 20.0));
        ramp(ui.painter(), bar, g);
        ui.painter().rect_stroke(bar, 2, Stroke::new(1.0, c.line), StrokeKind::Outside);
        let along = |x: f32| ((x - bar.left()) / bar.width()).clamp(0.0, 1.0);
        let mut on_one = false;
        for (n, s) in g.stops.iter().enumerate() {
            let x = egui::lerp(bar.x_range(), s.at);
            let tab = Rect::from_center_size(pos2(x, bar.bottom() + 7.0), vec2(12.0, 13.0));
            let r = ui.interact(tab.expand(1.0), whole.id.with(n), Sense::click_and_drag());
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, n == self.stop_in(g), format!("Color {} of {}", n + 1, g.stops.len())));
            on_one |= r.hovered() || r.dragged();
            if r.clicked() || r.drag_started() {
                self.color_stop = n;
            }
            if r.dragged()
                && let Some(p) = r.interact_pointer_pos()
            {
                // Never past its neighbors, so they keep their order.
                let least = n.checked_sub(1).map_or(0.0, |b| g.stops[b].at);
                let most = g.stops.get(n + 1).map_or(1.0, |a| a.at);
                new.stops[n].at = along(p.x).clamp(least, most);
                trying = true;
            }
            let edge = if n == self.stop_in(g) { Stroke::new(2.0, c.accent) } else { Stroke::new(1.0, c.faint_text) };
            let Color([r, g, b, _]) = s.color;
            let point = vec![pos2(x, tab.top() - 3.0), tab.right_top() + vec2(0.0, 2.0), tab.right_bottom(), tab.left_bottom(), tab.left_top() + vec2(0.0, 2.0)];
            ui.painter().add(egui::Shape::convex_polygon(point, Color32::from_rgb(r, g, b), edge));
        }
        if !on_one
            && let Some(p) = whole.hover_pos()
        {
            ui.painter().vline(p.x.clamp(bar.left(), bar.right()), bar.y_range(), Stroke::new(1.0, c.accent));
        }
        let whole = whole.on_hover_text("Click to add a color. Drag the tabs under it to move the ones that are there.");
        if whole.clicked()
            && let Some(p) = whole.interact_pointer_pos()
        {
            if g.stops.len() < MOST {
                let at = along(p.x);
                let n = g.stops.iter().position(|s| s.at > at).unwrap_or(g.stops.len());
                new.stops.insert(n, Stop { at, color: g.color_at(at) });
                self.color_stop = n;
            } else {
                self.say(format!("A gradient can have up to {MOST} colors."));
            }
        }
        let n = self.stop_in(&new);
        grid("gradient").show(ui, |ui| {
            let mut percent = |ui: &mut egui::Ui, name: &str, help: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>| {
                let label = ui.label(name).on_hover_text(help).id;
                let mut shown = (*v * 100.0).round();
                let r = ui.add(egui::DragValue::new(&mut shown).range(range).speed(0.5).max_decimals(0).suffix(" %")).labelled_by(label);
                if r.changed() {
                    *v = shown / 100.0;
                    trying = true;
                }
            };
            let label = ui.label("Color").id;
            let picked = ui.horizontal(|ui| {
                let picked = color_button(ui, &mut new.stops[n].color).labelled_by(label).changed();
                let mut solid = f32::from(new.stops[n].color.0[3]) / 255.0;
                percent(ui, "Opacity", "How solid this color is. At 0 % it can't be seen.", &mut solid, 0.0..=100.0);
                new.stops[n].color.0[3] = (solid * 255.0).round() as u8;
                picked
            });
            ui.end_row();
            let least = n.checked_sub(1).map_or(0.0, |b| new.stops[b].at) * 100.0;
            let most = new.stops.get(n + 1).map_or(1.0, |a| a.at) * 100.0;
            percent(ui, "Position", "How far along the gradient this color is.", &mut new.stops[n].at, least..=most);
            ui.end_row();
            if new.round {
                percent(ui, "Highlight", "How far the first color is from the middle.", &mut new.focus, -98.0..=98.0);
                ui.end_row();
            }
            let label = ui.label("Past the end").id;
            let list = egui::ComboBox::from_id_salt("past").selected_text(new.past.name()).show_ui(ui, |ui| {
                for p in Past::ALL {
                    ui.selectable_value(&mut new.past, p, p.name());
                }
            });
            list.response.labelled_by(label);
            ui.end_row();
            trying |= picked.inner;
        });
        ui.horizontal(|ui| {
            if button(ui, icons::SWAP, "Reverse").on_hover_text("Turn the colors around").clicked() {
                new.stops.reverse();
                new.stops.iter_mut().for_each(|s| s.at = 1.0 - s.at);
                self.color_stop = new.stops.len() - 1 - n;
            }
            let more = new.stops.len() > 2;
            if ui.add_enabled_ui(more, |ui| button(ui, icons::TRASH, "Delete Color")).inner.clicked() {
                new.stops.remove(n);
            }
        });
        if new != *g {
            self.paint_with(Paint::Gradient(Arc::new(new)), trying);
        }
    }

    // ----- on the stage ---------------------------------------------------------------------------

    /// The gradient that can be adjusted on the stage, the layer it's on and what's painted with it.
    fn adjustable(&self) -> Option<(Id, Arc<Gradient>)> {
        let layer = self.picked.as_ref()?.layer;
        if let Some((Command::ChangeShapes { change: Change::Regrade { to, .. }, .. }, _)) = &self.trying {
            return Some((layer, to.clone()));
        }
        let Paint::Gradient(g) = self.picked_shape(self.coloring_lines)?.paint else { return None };
        Some((layer, g))
    }

    pub(crate) fn grip_at(&self, on_screen: Pos2, onto: &impl Fn(Vec2) -> Pos2) -> Option<Grip> {
        let (layer, g) = self.adjustable()?;
        let lies = self.drawing_lies(layer);
        let far = g.grips().into_iter().map(|(grip, p)| (grip, onto(lies.apply(p)).distance(on_screen)));
        far.filter(|f| f.1 <= NEAR).min_by(|a, b| a.1.total_cmp(&b.1)).map(|f| f.0)
    }

    /// Picks the shape under the pointer to lay a gradient on. `false` if there's none.
    pub(crate) fn pick_to_shade(&mut self, at: Vec2, reach: f32) -> bool {
        if let Some(Under::Item(id)) = self.under(at, reach) {
            let drawn = self.timeline().item(id).is_some_and(|(_, i)| i.tween.is_some());
            if !drawn {
                self.say("Gradients go on drawings. Titles have theirs under Colors.");
                return false;
            }
            // Its shapes can be got at, the same as by double-clicking it.
            self.selection.clear();
            self.shaping = Some(id);
        }
        let found = match self.under(at, reach) {
            Some(Under::Shape { layer, drawing, shape }) => Some((layer, drawing, shape)),
            Some(Under::Edge { layer, drawing, .. }) => {
                let lies = self.drawing_lies(layer);
                let local = self.drawing_from(layer).apply(at);
                engine::art::hit(drawing.shapes(), local, reach / lies.mean_scale().max(1e-3)).map(|shape| (layer, drawing, shape))
            }
            _ => None,
        };
        let Some((layer, drawing, shape)) = found else {
            self.picked = None;
            return false;
        };
        self.pick(layer, drawing, vec![shape]);
        self.color_stop = 0;
        true
    }

    /// Lays a gradient along a drag over the picked shape.
    pub(crate) fn lay_gradient(&mut self, from: Vec2, to: Vec2) {
        let lines = self.coloring_lines;
        let (Some(shape), Some(p)) = (self.picked_shape(lines), &self.picked) else { return };
        let back = self.drawing_from(p.layer);
        let own = if lines { &self.line } else { &self.fill };
        // The one it has, or the one that's drawn with, or a new one that starts from its color.
        let g = shape.paint.gradient().or(own.gradient()).cloned();
        let g = g.unwrap_or_else(|| Gradient::from_color(color_of(&self.project().palette, &shape.paint), false));
        self.regrade(shape.paint, g.along(back.apply(from), back.apply(to)));
    }

    /// Drags a grip from where it was before the drag began. `level` keeps the gradient level, upright
    /// or diagonal.
    pub(crate) fn pull_grip(&mut self, grip: Grip, from: Vec2, to: Vec2, level: bool) {
        let (Some(shape), Some(p)) = (self.picked_shape(self.coloring_lines), &self.picked) else { return };
        let back = self.drawing_from(p.layer);
        let Some(g) = shape.paint.gradient() else { return };
        let of = |grip: Grip| g.grips().into_iter().find(|g| g.0 == grip).map(|g| g.1);
        let Some(was) = of(grip) else { return };
        let mut to = was + back.apply(to) - back.apply(from);
        let other = match grip {
            Grip::Start => of(Grip::End),
            Grip::End => of(if g.round { Grip::Middle } else { Grip::Start }),
            Grip::Middle | Grip::Side => None,
        };
        if let Some(other) = other.filter(|_| level) {
            to = other + leveled(to - other);
        }
        if let Some(new) = g.pulled(grip, to) {
            self.regrade(shape.paint.clone(), new);
        }
    }

    fn regrade(&mut self, from: Paint, to: Gradient) {
        if to.has_room() {
            self.try_picked(Change::Regrade { from, to: Arc::new(to), lines: self.coloring_lines });
        }
    }

    /// The gradient's line or ring, with its grips.
    pub(crate) fn draw_grips(&self, paint: &egui::Painter, accent: Color32, onto: &impl Fn(Vec2) -> Pos2) {
        let Some((layer, g)) = self.adjustable() else { return };
        let lies = self.drawing_lies(layer);
        let seen = |p: Vec2| onto(lies.apply(p));
        let grips = g.grips();
        let of = |grip: Grip| grips.iter().find(|g| g.0 == grip).map(|g| seen(g.1));
        let draw = |points: Vec<Pos2>| {
            paint.add(egui::Shape::line(points.clone(), Stroke::new(3.0, Color32::from_black_alpha(110))));
            paint.add(egui::Shape::line(points, Stroke::new(1.5, Color32::WHITE)));
        };
        if g.round {
            let around = (0..=64).map(|n| (n as f32 / 64.0 * std::f32::consts::TAU).sin_cos());
            draw(around.map(|(y, x)| seen(g.place.apply(Vec2::new(x, y)))).collect());
        }
        if let (Some(from), Some(to)) = (of(if g.round { Grip::Middle } else { Grip::Start }), of(Grip::End)) {
            draw(vec![from, to]);
        }
        let ends = [g.stops.first(), g.stops.last()].map(|s| s.map_or(Color32::WHITE, |s| shown(Color([s.color.0[0], s.color.0[1], s.color.0[2], 255]))));
        for (grip, p) in &grips {
            let p = seen(*p);
            let (size, fill) = match grip {
                Grip::Middle => (5.0, if g.round { ends[0] } else { Color32::WHITE }),
                Grip::Start => (6.5, ends[0]),
                Grip::End => (6.5, ends[1]),
                Grip::Side => (4.5, Color32::WHITE),
            };
            paint.circle(p, size + 1.5, Color32::WHITE, Stroke::new(1.0, Color32::from_black_alpha(140)));
            paint.circle(p, size, fill, Stroke::new(1.5, accent));
        }
    }

    pub(crate) fn grip_cursor(&self, at: Pos2, onto: &impl Fn(Vec2) -> Pos2) -> CursorIcon {
        match self.grip_at(at, onto) {
            Some(Grip::Middle) => CursorIcon::Move,
            Some(_) => CursorIcon::Grab,
            None => CursorIcon::Crosshair,
        }
    }
}

/// Keeps a direction level, upright or diagonal.
pub(crate) fn leveled(by: Vec2) -> Vec2 {
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (by.y.atan2(by.x) / step).round() * step;
    Vec2::new(angle.cos(), angle.sin()) * by.length()
}
