//! Where everything goes: menus on top, tools on the left, the stage in the middle, properties
//! on the right and the timeline along the bottom.

use crate::actions::{ALL, Action, MENUS};
use crate::app::{App, Tool};
use crate::theme::colors;
use eframe::egui::{self, RichText};
use crate::dialogs::control;
use crate::scenes::text_field;
use engine::palette::color_of;
use engine::settings::{self, BRUSH, ERASER, GAP, LINE, ONION, ONION_AFTER, ONION_BEFORE, PRESSURE, SMOOTH, SNAP_POINTS};
use engine::{Change, Color, Command, Ease, Edge, Kind, Paint, Place, Rate, Swatch};
use std::time::Duration;

const MESSAGE_LASTS: Duration = Duration::from_secs(5);

impl App {
    pub(crate) fn panels(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let c = colors(ui);
        egui::Panel::top("menus").show(ui, |ui| self.menus(ui));
        egui::Panel::bottom("timeline").resizable(true).default_size(250.0).size_range(130.0..=700.0).show(ui, |ui| self.timeline_ui(ui));
        egui::Panel::left("tools").resizable(false).exact_size(112.0).show(ui, |ui| self.tools(ui));
        egui::Panel::right("properties").resizable(true).default_size(264.0).size_range(250.0..=440.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.properties(ui));
        });
        // A color picker stays open while it's used, so its change settles when the mouse is let go.
        let coloring = matches!(
            self.trying,
            Some((Command::SetBackground(_) | Command::ChangeSwatch(_) | Command::ChangeShapes { change: Change::Paint { .. }, .. }, _))
        );
        if coloring && !ui.input(|i| i.pointer.any_down()) {
            self.commit();
        }
        egui::Panel::top("breadcrumbs").show(ui, |ui| self.breadcrumbs(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(c.around_stage)).show(ui, |ui| self.stage_ui(ui, frame, 20.0));
    }

    fn menus(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        egui::MenuBar::new().ui(ui, |ui| {
            for menu in MENUS {
                ui.menu_button(menu, |ui| {
                    ui.set_min_width(220.0);
                    for e in ALL.iter().filter(|e| e.menu == menu) {
                        if e.gap {
                            ui.separator();
                        }
                        let keys = e.keys.first().map(|k| ui.ctx().format_shortcut(k)).unwrap_or_default();
                        let button = egui::Button::new(self.action_name(e)).shortcut_text(keys);
                        if ui.add_enabled(self.can(e.action), button).clicked() {
                            ui.close();
                            self.act(e.action, &ui.ctx().clone());
                        }
                    }
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(why) = self.autosave.problem() {
                    ui.colored_label(c.playhead, "Autosave isn't working").on_hover_text(why);
                    // It keeps trying, so keep looking.
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                }
                if let Some((text, when)) = &self.message {
                    if let Some(left) = MESSAGE_LASTS.checked_sub(when.elapsed()) {
                        ui.colored_label(c.accent, text);
                        ui.ctx().request_repaint_after(left);
                    } else {
                        self.message = None;
                    }
                }
            });
        });
    }

    fn tools(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        for e in ALL.iter() {
            let Action::Tool(tool) = e.action else { continue };
            let key = e.keys.first().map(|k| ui.ctx().format_shortcut(k)).unwrap_or_default();
            let button = egui::Button::selectable(self.tool == tool, e.name);
            if ui.add_sized([96.0, 26.0], button).on_hover_text(format!("{} ({key})", e.name)).clicked() {
                self.act(e.action, &ui.ctx().clone());
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| self.well(ui, false));
        ui.horizontal(|ui| self.well(ui, true));
    }

    fn properties(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        self.tool_options(ui);
        match self.selection.as_slice() {
            _ if self.picked.is_some() => self.shape_properties(ui),
            [] if self.tool == Tool::Select => self.project_properties(ui),
            [] => {}
            [one] => self.item_properties(ui, *one),
            many => {
                ui.label(RichText::new(format!("{} items", many.len())).strong());
                let cels = self.selected_cels();
                ui.label(format!("{cels} {} in all", if cels == 1 { "cel" } else { "cels" }));
            }
        }
        ui.add_space(6.0);
        egui::CollapsingHeader::new("Colors").default_open(true).show(ui, |ui| self.swatches(ui));
        egui::CollapsingHeader::new("Onion skin").default_open(false).show(ui, |ui| self.options(ui, "onion", &[ONION, ONION_BEFORE, ONION_AFTER]));
        egui::CollapsingHeader::new("Library").default_open(true).show(ui, |ui| self.library(ui));
    }

    // ----- tools and colors -----------------------------------------------------------------------

    fn tool_options(&mut self, ui: &mut egui::Ui) {
        let (name, keys): (&str, &[&str]) = match self.tool {
            Tool::Select if !self.selection.is_empty() => return,
            Tool::Select => ("Select", &[SNAP_POINTS]),
            Tool::Brush => ("Brush", &[BRUSH, SMOOTH, PRESSURE]),
            Tool::Eraser => ("Eraser", &[ERASER, SMOOTH, PRESSURE]),
            Tool::Line => ("Line", &[LINE]),
            Tool::Rectangle => ("Rectangle", &[LINE]),
            Tool::Oval => ("Oval", &[LINE]),
            Tool::Bucket => ("Bucket", &[GAP]),
            Tool::Dropper => ("Eyedropper", &[]),
        };
        ui.label(RichText::new(name).strong());
        self.options(ui, "tool", keys);
        if matches!(self.tool, Tool::Rectangle | Tool::Oval) {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.with_fill, "Fill it");
                ui.checkbox(&mut self.with_line, "Outline it");
            });
        }
        if self.tool == Tool::Dropper {
            ui.label(RichText::new("Click artwork to use its color.").weak());
        }
        ui.add_space(6.0);
    }

    /// Rows of settings, by their keys.
    fn options(&mut self, ui: &mut egui::Ui, salt: &str, keys: &[&str]) {
        egui::Grid::new(salt).num_columns(2).show(ui, |ui| {
            for s in keys.iter().filter_map(|k| settings::find(k)) {
                let name = ui.label(s.name).on_hover_text(s.help).id;
                let now = settings::get(s.key, &self.editor.project().settings, &self.user);
                if let Some(v) = control(ui, s, &now, name) {
                    self.set(s.key, v);
                }
                ui.end_row();
            }
        });
    }

    /// The color that's drawn with. Swatches go to whichever was used last.
    fn well(&mut self, ui: &mut egui::Ui, lines: bool) {
        let paint = if lines { self.line } else { self.fill };
        let mut color = color_of(&self.project().palette, paint);
        let label = ui.selectable_label(self.coloring_lines == lines, if lines { "Line" } else { "Fill" });
        let label = label.on_hover_text(if lines { "Swatches set the line color" } else { "Swatches set the fill color" });
        if label.clicked() {
            self.coloring_lines = lines;
        }
        let r = color_button(ui, &mut color).labelled_by(label.id);
        if r.clicked() {
            self.coloring_lines = lines;
        }
        if r.changed() {
            self.coloring_lines = lines;
            self.paint_with(Paint::Color(color), true);
        }
    }

    /// Sets the fill or line color, and recolors what's selected on the stage. `trying` shows it
    /// without making it a step until the mouse is let go.
    fn paint_with(&mut self, paint: Paint, trying: bool) {
        let lines = self.coloring_lines;
        *if lines { &mut self.line } else { &mut self.fill } = paint;
        if self.picked.is_none() {
            return;
        }
        let change = Change::Paint { paint, lines };
        if trying {
            self.try_picked(change);
        } else {
            self.change_picked(change);
        }
    }

    fn swatches(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let palette = self.project().palette.clone();
        let current = if self.coloring_lines { self.line } else { self.fill };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for s in palette.iter() {
                let (rect, r) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current == s.paint(), &s.name));
                let Color([red, green, blue, _]) = s.color;
                let edge = if current == s.paint() { egui::Stroke::new(2.0, c.accent) } else { egui::Stroke::new(1.0, c.line) };
                ui.painter().rect(rect, 3, egui::Color32::from_rgb(red, green, blue), edge, egui::StrokeKind::Inside);
                if s.locked {
                    // A folded corner marks the locked ones.
                    let k = rect.right_top();
                    let fold = vec![k + egui::vec2(-9.0, 1.0), k + egui::vec2(-1.0, 1.0), k + egui::vec2(-1.0, 9.0)];
                    ui.painter().add(egui::Shape::convex_polygon(fold, c.accent, egui::Stroke::new(1.0, c.panel)));
                }
                if r.on_hover_text(if s.locked { format!("{} (locked)", s.name) } else { s.name.clone() }).clicked() {
                    self.swatch = Some(s.id);
                    self.paint_with(s.paint(), false);
                }
            }
        });
        if ui.button("Add Swatch").on_hover_text("Keep the current color as a swatch").clicked() {
            let new = Swatch::new(format!("Color {}", palette.len() + 1), color_of(&palette, current));
            let id = new.id;
            self.run(&Command::AddSwatch(new));
            self.swatch = Some(id);
        }
        let Some(s) = self.swatch.and_then(|id| palette.iter().find(|s| s.id == id)) else { return };
        ui.add_space(4.0);
        egui::Grid::new("swatch").num_columns(2).show(ui, |ui| {
            let label = ui.label("Swatch").id;
            if let Some(name) = text_field(ui, ("swatch name", s.id), &s.name, 130.0, label).filter(|n| !n.trim().is_empty()) {
                self.run(&Command::ChangeSwatch(Swatch { name: name.trim().to_owned(), ..s.clone() }));
            }
            ui.end_row();
            let label = ui.label("Swatch color").id;
            let mut color = s.color;
            if color_button(ui, &mut color).labelled_by(label).changed() {
                self.try_out(Command::ChangeSwatch(Swatch { color, ..s.clone() }));
            }
            ui.end_row();
        });
        let mut locked = s.locked;
        let help = "Artwork colored with a locked swatch changes whenever the swatch does.";
        if ui.checkbox(&mut locked, "Locked").on_hover_text(help).changed() {
            let new = Swatch { locked, ..s.clone() };
            let was = self.fill == s.paint() || self.line == s.paint();
            self.run(&Command::ChangeSwatch(new.clone()));
            if was {
                // Keep painting with it, now in the new way.
                *if self.coloring_lines { &mut self.line } else { &mut self.fill } = new.paint();
            }
        }
        if ui.button("Delete Swatch").clicked() {
            self.run(&Command::DeleteSwatch(s.id));
        }
    }

    // ----- what's selected ------------------------------------------------------------------------

    fn shape_properties(&mut self, ui: &mut egui::Ui) {
        let Some(p) = &self.picked else { return };
        let count = p.shapes.len();
        ui.label(RichText::new(if count == 1 { "Shape".to_owned() } else { format!("{count} shapes") }).strong());
        let width = p.moved().find_map(|s| s.width);
        if let Some(mut w) = width {
            ui.horizontal(|ui| {
                let name = ui.label("Line width").id;
                let r = ui.add(egui::DragValue::new(&mut w).range(0.5..=200.0).speed(0.2).max_decimals(1).suffix(" px")).labelled_by(name);
                if r.changed() {
                    self.try_picked(Change::Width(w));
                }
                if (r.drag_stopped() || r.lost_focus()) && self.trying.is_some() {
                    self.commit();
                }
            });
        }
        if ui.button("Make Scene").on_hover_text("Turn this into a scene you can reuse and tween (F8)").clicked() {
            self.act(Action::MakeScene, &ui.ctx().clone());
        }
    }

    fn item_properties(&mut self, ui: &mut egui::Ui, id: engine::Id) {
        let project = self.project().clone();
        let rate = project.rate;
        let Some((_, item)) = self.timeline().item(id).map(|(n, i)| (n, i.clone())) else { return };
        let title = match &item.kind {
            Kind::Cel(_) => "Cel".to_owned(),
            Kind::Group(cels) => format!("Frame group of {} cels", cels.len()),
            Kind::Instance(i) => format!("Instance of {}", project.scene(i.scene).map_or("a scene", |s| s.name.as_str())),
        };
        ui.label(RichText::new(title).strong());
        // Changes are worked out from where the item was before the drag began.
        let before = self.settled_timeline().item(id).map(|(_, i)| (rate.frame_at(i.start), rate.frame_at(i.len)));
        let Some((start0, len0)) = before else { return };
        egui::Grid::new("item").num_columns(2).show(ui, |ui| {
            let name = ui.label("Starts on frame").id;
            let mut start = rate.frame_at(item.start) + 1;
            let r = ui.add(egui::DragValue::new(&mut start).range(1..=1_000_000).speed(0.1)).labelled_by(name);
            self.settle(&r, || Command::MoveItems { items: vec![id], frames: start - 1 - start0, layers: 0, insert: false });
            ui.end_row();
            let name = ui.label(if matches!(item.kind, Kind::Cel(_)) { "Hold" } else { "Length" }).id;
            let mut len = rate.frame_at(item.len);
            let unit = if len == 1 { " frame" } else { " frames" };
            let r = ui.add(egui::DragValue::new(&mut len).range(1..=1_000_000).speed(0.1).suffix(unit)).labelled_by(name);
            self.settle(&r, || Command::ResizeItem { item: id, edge: Edge::End, frames: len - len0 });
            ui.end_row();
        });
        if let Some(i) = item.instance() {
            self.instance_properties(ui, id, &item, i);
        }
        if item.instance().is_none() && ui.button("Make Scene").on_hover_text("Turn this into a scene you can reuse and tween (F8)").clicked() {
            self.act(Action::MakeScene, &ui.ctx().clone());
        }
    }

    fn instance_properties(&mut self, ui: &mut egui::Ui, id: engine::Id, item: &engine::Item, i: &engine::Instance) {
        let mut looping = i.looping;
        if ui.checkbox(&mut looping, "Loop").on_hover_text("Start over when the scene runs out. Otherwise its last frame stays.").changed() {
            self.run(&Command::SetLooping { item: id, looping });
        }
        let rate = self.project().rate;
        let now = rate.frames(self.frame());
        if item.contains(now) {
            let frame = self.frame();
            let place = i.place_at(now - item.start);
            let mut p = place;
            egui::Grid::new("place").num_columns(2).show(ui, |ui| {
                let mut field = |ui: &mut egui::Ui, name: &str, v: &mut f32, per: f32, unit: &str| {
                    let label = ui.label(name).id;
                    let mut shown = *v * per;
                    let r = ui.add(egui::DragValue::new(&mut shown).speed(0.5).max_decimals(1).suffix(unit)).labelled_by(label);
                    if r.changed() {
                        *v = shown / per;
                    }
                    let places = vec![(id, Place { ..p_with(place, name, *v) })];
                    self.settle(&r, || Command::SetPlaces { places, frame });
                    ui.end_row();
                };
                field(ui, "X", &mut p.at.x, 1.0, " px");
                field(ui, "Y", &mut p.at.y, 1.0, " px");
                field(ui, "Width", &mut p.scale.x, 100.0, " %");
                field(ui, "Height", &mut p.scale.y, 100.0, " %");
                field(ui, "Turn", &mut p.turn, 1.0, "°");
            });
        }
        ui.horizontal(|ui| {
            let ctx = ui.ctx().clone();
            let here = i.keys.iter().any(|k| item.start + k.at == now);
            if ui.add_enabled(!here || i.keys.len() == 1, egui::Button::new("Add Keyframe")).on_hover_text("Set where it is at this moment (K)").clicked() {
                self.act(Action::AddKey, &ctx);
            }
            if ui.add_enabled(here && i.keys.len() > 1, egui::Button::new("Delete Keyframe")).clicked() {
                self.act(Action::DeleteKey, &ctx);
            }
        });
        // Between two keyframes, how it gets from one to the other.
        if i.keys.len() > 1
            && item.contains(now)
            && let Some(key) = i.keys.iter().rfind(|k| item.start + k.at <= now).or(i.keys.first())
        {
            ui.horizontal(|ui| {
                let label = ui.label("Easing").on_hover_text("How it moves from this keyframe to the next").id;
                let mut ease = key.ease;
                let shown = Ease::ALL.iter().find(|(e, _)| *e == ease).map_or("", |(_, n)| n);
                egui::ComboBox::from_id_salt("ease")
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for (e, name) in Ease::ALL {
                            ui.selectable_value(&mut ease, e, name);
                        }
                    })
                    .response
                    .labelled_by(label);
                if ease != key.ease {
                    self.run(&Command::SetEase { item: id, frame: self.frame(), ease });
                }
            });
        }
        if ui.button("Edit Scene").on_hover_text("Go inside it (double-click it on the stage)").clicked() {
            self.act(Action::OpenScene, &ui.ctx().clone());
        }
    }

    fn project_properties(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Project").strong());
        let project = self.project().clone();
        egui::Grid::new("project").num_columns(2).show(ui, |ui| {
            let (mut w, mut h) = project.stage;
            let name = ui.label("Stage width").id;
            let r = ui.add(egui::DragValue::new(&mut w).range(1..=16_384).suffix(" px")).labelled_by(name);
            self.settle(&r, || Command::SetStage(w, h));
            ui.end_row();
            let name = ui.label("Stage height").id;
            let r = ui.add(egui::DragValue::new(&mut h).range(1..=16_384).suffix(" px")).labelled_by(name);
            self.settle(&r, || Command::SetStage(w, h));
            ui.end_row();
            let name = ui.label("Frame rate").id;
            let mut rate = project.rate;
            ui.horizontal(|ui| {
                if let Some(typed) = text_field(ui, "typed rate", &rate.to_string(), 52.0, name) {
                    match typed.parse() {
                        Ok(r) => rate = r,
                        Err(()) => self.say(format!("Type a frame rate from 1 to {}, such as 24 or 29.97.", Rate::FASTEST)),
                    }
                }
                ui.label("fps");
                egui::ComboBox::from_id_salt("rate").width(24.0).show_ui(ui, |ui| {
                    for r in Rate::COMMON {
                        ui.selectable_value(&mut rate, r, format!("{r} fps"));
                    }
                })
                .response
                .on_hover_text("Common frame rates");
            });
            if rate != project.rate {
                self.stop();
                self.run(&Command::SetRate(rate));
                self.go_to(rate.nearest(self.playhead));
            }
            ui.end_row();
            let name = ui.label("Background").id;
            let mut color = project.background;
            let r = color_button(ui, &mut color).labelled_by(name);
            if r.changed() {
                self.try_out(Command::SetBackground(color));
            }
            ui.end_row();
        });
    }

    /// Shows a number's effect while it's being changed, then makes it one undo step.
    fn settle(&mut self, r: &egui::Response, command: impl FnOnce() -> Command) {
        if r.changed() {
            self.try_out(command());
        }
        if (r.drag_stopped() || r.lost_focus()) && self.trying.is_some() {
            self.commit();
        }
    }

    pub(crate) fn transport(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let play = if self.playing.is_some() { "Pause" } else { "Play" };
        for (label, action) in [("Start", Action::Start), (play, Action::Play), ("New Cel", Action::NewCel), ("New Layer", Action::NewLayer)] {
            if ui.button(label).clicked() {
                self.act(action, &ctx);
            }
        }
    }
}

/// A place with one of its numbers replaced, by the name it has on screen.
fn p_with(p: Place, name: &str, v: f32) -> Place {
    let mut p = p;
    match name {
        "X" => p.at.x = v,
        "Y" => p.at.y = v,
        "Width" => p.scale.x = v,
        "Height" => p.scale.y = v,
        _ => p.turn = v,
    }
    p
}

fn color_button(ui: &mut egui::Ui, color: &mut Color) -> egui::Response {
    let Color([r, g, b, a]) = *color;
    let mut rgb = [r, g, b];
    let response = ui.color_edit_button_srgb(&mut rgb);
    *color = Color([rgb[0], rgb[1], rgb[2], a]);
    response
}
