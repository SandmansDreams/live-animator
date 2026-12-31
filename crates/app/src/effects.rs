//! The effects of whatever is selected, crossfades between items, and fades at their ends.

use crate::app::App;
use crate::panels::color_button;
use crate::parts::{number, reset};
use crate::theme::{Colors, colors};
use crate::timeline::{Drag, Map, diamond};
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, RichText, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};
use engine::effects::{ALL, Knob, KnobKind, reach};
use engine::{Blend, Color, Command, Edge, Effect, Id, Item, Kind, Layer, Masking, Target, Tick, What};

/// Whose effects the panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Whose {
    #[default]
    Item,
    Layer,
    Everything,
}

pub(crate) const BLEND: &str = "How this layer's colors mix with everything under it.";

/// How far a fade's handle stays from the end of its item, which is for trimming.
const INSET: f32 = 11.0;
/// Items narrower than this don't have fade handles.
const ROOM: f32 = 44.0;

impl App {
    // ----- the panel ------------------------------------------------------------------------------

    pub(crate) fn effects(&mut self, ui: &mut Ui) {
        // Without anything selected, there's always a current layer.
        let whose = if self.whose == Whose::Item && self.selection.is_empty() { Whose::Layer } else { self.whose };
        let on: Vec<Target> = match whose {
            Whose::Item => self.selection.iter().map(|id| Target::Item(*id)).collect(),
            Whose::Layer => vec![Target::Layer(self.layer)],
            Whose::Everything => vec![Target::Timeline(self.which())],
        };
        ui.horizontal(|ui| {
            let everything = if self.which().is_some() { "Scene" } else { "Everything" };
            let tabs = [
                (Whose::Item, if self.selection.len() > 1 { "Items" } else { "Item" }, "Effects on what's selected"),
                (Whose::Layer, "Layer", "Effects on everything on the current layer"),
                (Whose::Everything, everything, "Effects on the finished picture and sound"),
            ];
            for (w, name, help) in tabs {
                let tab = egui::Button::selectable(whose == w, name);
                if ui.add_enabled(w != Whose::Item || !self.selection.is_empty(), tab).on_hover_text(help).clicked() {
                    self.whose = w;
                }
            }
        });
        if whose == Whose::Layer {
            self.blend_row(ui);
        }
        if let [on] = on.as_slice() {
            let list = self.project().effects(*on).unwrap_or_default().to_vec();
            for (n, e) in list.iter().enumerate() {
                ui.push_id(e.id, |ui| self.effect(ui, *on, e, n, list.len()));
            }
        } else {
            ui.label(RichText::new("Select one item to change its effects.").weak());
        }
        let add = ui.menu_button(format!("{}  Add Effect", crate::icons::PLUS), |ui| {
            let project = self.project().clone();
            for a in ALL.iter().filter(|a| on.iter().any(|t| project.takes(*t, a.what))) {
                if ui.button(a.name).on_hover_text(a.help).clicked() {
                    ui.close();
                    let selected = self.selection.clone();
                    self.run(&Command::AddEffect { on: on.clone(), what: a.what });
                    self.selection = selected;
                }
            }
        });
        add.response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Add Effect"));
    }

    /// How the current layer mixes with what's under it.
    fn blend_row(&mut self, ui: &mut Ui) {
        let Some(layer) = self.timeline().layer(self.layer).filter(|l| l.masking != Masking::Mask) else { return };
        let (layer, now) = (layer.id, layer.blend);
        ui.horizontal(|ui| {
            let name = ui.label("Blend mode").on_hover_text(BLEND).id;
            let list = egui::ComboBox::from_id_salt("blend mode").selected_text(now.name()).height(520.0).show_ui(ui, |ui| self.blend_modes(ui, layer, now));
            list.response.labelled_by(name);
            if reset(ui, "Blend mode", (now != Blend::Normal).then(|| Blend::Normal.name().into())) {
                self.run(&Command::SetBlend { layer, blend: Blend::Normal });
            }
        });
    }

    /// The list of blend modes, for a layer.
    pub(crate) fn blend_modes(&mut self, ui: &mut Ui, layer: Id, now: Blend) {
        for (n, some) in Blend::ALL.iter().enumerate() {
            if n > 0 {
                ui.separator();
            }
            for b in *some {
                if ui.selectable_label(*b == now, b.name()).on_hover_text(b.help()).clicked() {
                    self.run(&Command::SetBlend { layer, blend: *b });
                    ui.close();
                }
            }
        }
    }

    fn effect(&mut self, ui: &mut Ui, on: Target, e: &Effect, n: usize, count: usize) {
        let about = e.what.about();
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let mut working = !e.off;
            let name = crate::parts::strong(about.name);
            if ui.checkbox(&mut working, name).on_hover_text(about.help).changed() {
                self.run(&Command::TurnEffect { on, effect: e.id, off: !working });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let menu = ui.menu_button("…", |ui| {
                    for (name, to) in [("Move Up", n.checked_sub(1)), ("Move Down", Some(n + 1).filter(|to| *to < count))] {
                        if ui.add_enabled(to.is_some(), egui::Button::new(name)).clicked() {
                            ui.close();
                            self.run(&Command::MoveEffect { on, effect: e.id, to: to.unwrap_or(n) });
                        }
                    }
                    if crate::parts::menu_item(ui, crate::icons::TRASH, "Remove", true).clicked() {
                        ui.close();
                        self.run(&Command::RemoveEffect { on, effect: e.id });
                    }
                });
                menu.response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{} options", about.name)));
            });
        });
        ui.add_enabled_ui(!e.off, |ui| {
            egui::Grid::new("knobs").num_columns(4).min_col_width(18.0).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                let mut left = about.knobs;
                while let Some((k, after)) = left.split_first() {
                    left = after;
                    if k.kind == KnobKind::Mixed {
                        left = &after[2..];
                        self.color_knob(ui, on, e, [k, &after[0], &after[1]]);
                    } else {
                        self.knob(ui, on, e, k);
                    }
                    ui.end_row();
                }
            });
        });
    }

    fn knob(&mut self, ui: &mut Ui, on: Target, e: &Effect, k: &Knob) {
        let frame = self.frame();
        let mut v = e.get(k.key, self.effect_time(on));
        let name = ui.label(k.name).id;
        let set = |value: f32| Command::SetKnob { on, effect: e.id, to: vec![(k.key.to_owned(), value)], frame };
        if k.kind == KnobKind::Switch {
            let mut yes = v > 0.5;
            if ui.checkbox(&mut yes, "").labelled_by(name).changed() {
                self.run(&set(f32::from(u8::from(yes))));
            }
            ui.label("");
            if reset(ui, k.name, (v != k.usual).then(|| if k.usual > 0.5 { "on" } else { "off" }.into())) {
                self.run(&set(k.usual));
            }
            return;
        }
        let step = match k.unit {
            " s" => 0.02,
            " dB" => 0.1,
            " : 1" => 0.05,
            _ => 0.5,
        };
        let decimals = if k.unit == " s" { 2 } else { 1 };
        let r = number(ui, &mut v, name, |d| d.range(k.min..=k.max).speed(step).max_decimals(decimals).suffix(k.unit));
        self.settle(&r, || set(v));
        if k.kind == KnobKind::Number {
            self.knob_keys(ui, on, e, k.name, &[k.key]);
        } else {
            ui.label("");
        }
        // What it is now, and not what it's being dragged to, or the button would come and go.
        if reset(ui, k.name, ((e.get(k.key, self.effect_time(on)) - k.usual).abs() > 1e-4).then(|| format!("{}{}", k.usual, k.unit))) {
            self.run(&set(k.usual));
        }
    }

    /// A color, which is three of an effect's values.
    fn color_knob(&mut self, ui: &mut Ui, on: Target, e: &Effect, knobs: [&Knob; 3]) {
        let (name, keys) = (knobs[0].name, knobs.map(|k| k.key));
        let now = self.effect_time(on);
        let [r, g, b] = keys.map(|k| e.get(k, now).round() as u8);
        let mut color = Color([r, g, b, 255]);
        let label = ui.label(name).id;
        if color_button(ui, &mut color).labelled_by(label).changed() {
            let to = keys.iter().zip(color.0).map(|(k, v)| ((*k).to_owned(), f32::from(v))).collect();
            // It settles when the mouse is let go.
            self.try_out(Command::SetKnob { on, effect: e.id, to, frame: self.frame() });
        }
        self.knob_keys(ui, on, e, name, &keys);
        if reset(ui, name, knobs.iter().any(|k| e.get(k.key, now).round() != k.usual.round()).then(|| "its first color".into())) {
            let to = knobs.iter().map(|k| (k.key.to_owned(), k.usual)).collect();
            self.run(&Command::SetKnob { on, effect: e.id, to, frame: self.frame() });
        }
    }

    /// The moment at the playhead, as an effect's keyframes count it.
    fn effect_time(&self, on: Target) -> Tick {
        (self.project().rate.frames(self.frame()) - self.project().effects_start(on)).max(Tick::ZERO)
    }

    /// The button that adds or takes away a keyframe at the playhead.
    fn knob_keys(&mut self, ui: &mut Ui, on: Target, e: &Effect, name: &str, keys: &[&str]) {
        let (rate, frame) = (self.project().rate, self.frame());
        let start = self.project().effects_start(on);
        let marks = e.marks(keys[0]);
        let here = marks.iter().any(|m| rate.frame_at(start + m.at) == frame);
        let (rect, r) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
        let what = format!("{name} keyframe");
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, here, &what));
        let c = colors(ui);
        let edge = if here || r.hovered() { c.accent } else if marks.is_empty() { c.faint_text } else { c.text };
        diamond(ui.painter(), rect.center(), 5.0, if here { c.accent } else { Color32::TRANSPARENT }, edge);
        let help = if here { "Take away this keyframe" } else { "Add a keyframe here, so this changes over time" };
        if r.on_hover_text(help).clicked() {
            self.run(&Command::KeyKnob { on, effect: e.id, keys: keys.iter().map(|k| (*k).to_owned()).collect(), frame, set: !here });
        }
    }

    // ----- crossfades -----------------------------------------------------------------------------

    /// The items that a crossfade for the selection would lead into: each selected one that comes
    /// right after another, or else the one right after it.
    pub(crate) fn crossfade_into(&self) -> Vec<Id> {
        let timeline = self.timeline();
        let mut found = Vec::new();
        for i in self.tween_items() {
            let Some((n, _)) = timeline.item(i.id) else { continue };
            let items = &timeline.layers[n].items;
            let into = if items.iter().any(|b| b.end() == i.start) { Some(i) } else { items.iter().find(|a| a.start == i.end()) };
            found.extend(into.map(|i| i.id).filter(|id| !found.contains(id)));
        }
        found
    }

    /// Whether everything a crossfade could go on has one already.
    pub(crate) fn crossfaded(&self) -> bool {
        let into = self.crossfade_into();
        !into.is_empty() && into.iter().all(|id| self.timeline().item(*id).is_some_and(|(_, i)| i.into.is_some()))
    }

    pub(crate) fn toggle_crossfade(&mut self) {
        let len = (!self.crossfaded()).then(|| Tick::from_seconds(1.0));
        let selected = self.selection.clone();
        for item in self.crossfade_into() {
            // Linked ones come along, and may have been selected too.
            if self.timeline().item(item).is_some_and(|(_, i)| i.into.is_some() == len.is_none()) {
                self.run(&Command::SetTransition { item, len });
            }
        }
        self.selection = selected;
    }

    /// How long the crossfade into an item is, for the properties panel.
    pub(crate) fn crossfade_properties(&mut self, ui: &mut Ui, item: &Item) {
        let Some(into) = item.into else { return };
        ui.horizontal(|ui| {
            let name = ui.label("Crossfade").on_hover_text("How long the item before it takes to turn into this one").id;
            let mut seconds = into.len.seconds() as f32;
            let r = number(ui, &mut seconds, name, |d| d.range(0.04..=60.0).speed(0.02).max_decimals(2).suffix(" s"));
            let id = item.id;
            self.settle(&r, || Command::SetTransition { item: id, len: Some(Tick::from_seconds(f64::from(seconds))) });
            if ui.button("Remove").on_hover_text("Go straight from one to the other").clicked() {
                self.run(&Command::SetTransition { item: id, len: None });
            }
        });
    }

    /// Marks where each item on a layer turns into the next.
    pub(crate) fn draw_crossfades(ui: &Ui, c: &Colors, layer: &Layer, m: Map, track: Rect) {
        let paint = ui.painter().with_clip_rect(track.intersect(ui.clip_rect()));
        for pair in layer.items.windows(2) {
            let half = reach(Some(&pair[0]), &pair[1]);
            if half == Tick::ZERO {
                continue;
            }
            let at = pair[1].start;
            let r = Rect::from_min_max(pos2(m.at(at - half), track.top() + 2.0), pos2(m.at(at + half), track.bottom() - 3.0));
            paint.rect(r, 2, c.accent.gamma_multiply(0.22), Stroke::new(1.0, c.accent), egui::StrokeKind::Inside);
            // One going down as the other comes up.
            paint.line_segment([r.left_top(), r.right_bottom()], Stroke::new(1.2, c.accent));
            paint.line_segment([r.left_bottom(), r.right_top()], Stroke::new(1.2, c.accent));
        }
    }

    // ----- fades ----------------------------------------------------------------------------------

    /// The slopes of an item's fades, and what drags them.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fades(&mut self, ui: &mut Ui, c: &Colors, item: &Item, name: &str, rect: Rect, m: Map, clip: Rect) {
        let paint = ui.painter().with_clip_rect(clip.intersect(rect));
        let fade = item.effects.iter().find(|e| e.what == What::Fade && !e.off);
        let selected = self.selection.contains(&item.id);
        for (edge, key) in [(Edge::Start, "start"), (Edge::End, "end")] {
            let seconds = fade.map_or(0.0, |e| e.get(key, Tick::ZERO));
            let len = Tick::from_seconds(f64::from(seconds)).min(item.len);
            let (end, into) = if edge == Edge::Start { (rect.left(), 1.0) } else { (rect.right(), -1.0) };
            let wide = m.at(item.start + len) - m.at(item.start);
            let to = end + into * wide;
            if wide > 0.5 {
                let above = vec![pos2(end, rect.top()), pos2(to, rect.top()), pos2(end, rect.bottom())];
                paint.add(egui::Shape::convex_polygon(above, Color32::from_black_alpha(90), Stroke::NONE));
                paint.line_segment([pos2(end, rect.bottom()), pos2(to, rect.top())], Stroke::new(1.2, c.text));
            }
            if !selected || rect.width() < ROOM || (matches!(item.kind, Kind::Cel(_) | Kind::Group(_)) && fade.is_none()) {
                continue;
            }
            let at = pos2(end + into * wide.max(INSET).min(rect.width() - INSET), rect.top() + 5.0);
            let r = ui.interact(Rect::from_center_size(at, vec2(11.0, 11.0)).intersect(clip), ui.scope_id().with(("fade", item.id, key)), Sense::drag());
            r.widget_info(|| WidgetInfo::labeled(Role::Slider, true, format!("Fade {} of {name}", if edge == Edge::Start { "in" } else { "out" })));
            paint.circle(at, 3.5, if r.hovered() { c.accent } else { Color32::WHITE }, Stroke::new(1.0, c.cel_edge));
            if r.hovered() || r.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
            if r.drag_started()
                && let Some(from) = ui.input(|i| i.pointer.press_origin())
            {
                self.drag = Some(Drag::Fade { item: item.id, edge, was: len, from });
            }
            r.on_hover_text(if edge == Edge::Start { "Drag to fade in" } else { "Drag to fade out" });
        }
    }

    pub(crate) fn drag_fade(&mut self, ui: &Ui, (item, edge, was): (Id, Edge, Tick), by: f32, m: Map, at: Pos2) {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        let len = (was + m.span(if edge == Edge::Start { by } else { -by })).max(Tick::ZERO);
        if len == was {
            self.trying = None;
        } else {
            self.try_out(Command::SetFade { item, edge, len });
        }
        self.show_by_mouse(ui, at, &format!("{:.2} s", len.seconds()));
    }
}
