//! Where everything goes: menus on top, tools on the left, the stage in the middle, properties
//! on the right and the timeline along the bottom.

use crate::actions::{ALL, Action, MENUS};
use crate::app::{App, Tool};
use crate::theme::colors;
use eframe::egui::{self, RichText};
use engine::{Color, Command, Edge, Kind, Rate};
use std::time::Duration;

const MESSAGE_LASTS: Duration = Duration::from_secs(5);

impl App {
    pub(crate) fn panels(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let c = colors(ui);
        egui::Panel::top("menus").show(ui, |ui| self.menus(ui));
        egui::Panel::bottom("timeline").resizable(true).default_size(250.0).size_range(130.0..=700.0).show(ui, |ui| self.timeline_ui(ui));
        egui::Panel::left("tools").resizable(false).exact_size(92.0).show(ui, |ui| self.tools(ui));
        egui::Panel::right("properties").resizable(true).default_size(230.0).size_range(190.0..=420.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.properties(ui));
        });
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
        for (tool, name, key) in [(Tool::Select, "Select", "V"), (Tool::Square, "Square", "P")] {
            let button = egui::Button::selectable(self.tool == tool, name);
            if ui.add_sized([76.0, 26.0], button).on_hover_text(format!("{name} ({key})")).clicked() {
                self.tool = tool;
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let name = ui.label("Color").id;
            color_button(ui, &mut self.color).labelled_by(name);
        });
    }

    fn properties(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        match self.selection.as_slice() {
            [] => self.project_properties(ui),
            [one] => self.item_properties(ui, *one),
            many => {
                ui.label(RichText::new(format!("{} items", many.len())).strong());
                let cels = self.selected_cels();
                ui.label(format!("{cels} cels in all"));
            }
        }
    }

    fn item_properties(&mut self, ui: &mut egui::Ui, id: engine::Id) {
        let project = self.project().clone();
        let rate = project.rate;
        let Some((_, item)) = project.main.item(id) else { return };
        let title = match &item.kind {
            Kind::Cel(_) => "Cel".to_owned(),
            Kind::Group(cels) => format!("Frame group of {} cels", cels.len()),
        };
        ui.label(RichText::new(title).strong());
        // Changes are worked out from where the item was before the drag began.
        let before = self.editor.project().main.item(id).map(|(_, i)| (rate.frame_at(i.start), rate.frame_at(i.len)));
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
            egui::ComboBox::from_id_salt("rate").selected_text(format!("{rate} fps")).show_ui(ui, |ui| {
                for r in Rate::COMMON {
                    ui.selectable_value(&mut rate, r, format!("{r} fps"));
                }
            })
            .response
            .labelled_by(name);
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
            // The color picker stays open while it's used, so settle when the mouse is let go.
            if matches!(self.trying, Some((Command::SetBackground(_), _))) && !ui.input(|i| i.pointer.any_down()) {
                self.commit();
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

fn color_button(ui: &mut egui::Ui, color: &mut Color) -> egui::Response {
    let Color([r, g, b, a]) = *color;
    let mut rgb = [r, g, b];
    let response = ui.color_edit_button_srgb(&mut rgb);
    *color = Color([rgb[0], rgb[1], rgb[2], a]);
    response
}
