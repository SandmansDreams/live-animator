//! Questions, problems and the settings screen.

use crate::app::App;
use crate::convert::Converting;
use crate::exporting::Sheet;
use crate::theme;
use eframe::egui::{self, RichText};
use engine::recovery::Found;
use engine::settings::{self, Control, Setting, Value};
use engine::{Command, Project, Rate};
use std::sync::Arc;

/// What was about to happen when unsaved work got in the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    New,
    Open,
    /// A project dropped on the window.
    OpenThis(std::path::PathBuf),
    Quit,
}

pub enum Dialog {
    Unsaved(Then),
    Recover(Vec<Found>),
    Settings,
    Export(Sheet),
    /// The app is closing before a file is finished.
    StillExporting,
    Problem(String),
    /// Reading another program's file.
    Converting(Converting),
    /// What's different in a file that was just converted.
    Converted { name: String, notes: Vec<String> },
    /// A video that was just placed has another frame rate than the project.
    Rates { name: String, rate: Rate },
}

impl App {
    pub(crate) fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.take() else { return };
        let id = egui::Id::unique("dialog");
        match dialog {
            Dialog::Problem(why) => {
                let r = egui::Modal::new(id).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.label(&why);
                    ui.add_space(8.0);
                    ui.button("OK").clicked()
                });
                if !r.inner && !r.should_close() {
                    self.dialog = Some(Dialog::Problem(why));
                }
            }
            Dialog::Converting(converting) => self.converting_ui(converting, ctx),
            Dialog::Converted { name, notes } => {
                let r = egui::Modal::new(id).show(ctx, |ui| {
                    ui.set_width(460.0);
                    ui.heading(format!("{name} is now a project"));
                    ui.label("The original stays as it was. This is what's different here:");
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - 240.0).show(ui, |ui| {
                        notes.iter().for_each(|n| drop(ui.label(format!("•  {n}"))));
                    });
                    ui.add_space(10.0);
                    ui.button("OK").clicked()
                });
                if !r.inner && !r.should_close() {
                    self.dialog = Some(Dialog::Converted { name, notes });
                }
            }
            Dialog::Rates { name, rate } => {
                let ours = self.project().rate;
                let r = egui::Modal::new(id).show(ctx, |ui| {
                    ui.set_width(430.0);
                    ui.heading("Which frame rate should this use?");
                    ui.label(format!("{name} was made for {rate} frames a second, and the project has {ours}."));
                    ui.add_space(10.0);
                    let keep = ui.button(format!("Convert the Video to {ours} fps")).on_hover_text("It plays at its normal speed. The file isn't changed.").clicked();
                    let change = ui.button(format!("Convert the Project to {rate} fps")).on_hover_text("Everything in the project stays at the same moment.").clicked();
                    (keep, change)
                });
                match r.inner {
                    (_, true) => {
                        self.run(&Command::SetRate(rate));
                        self.go_to(rate.nearest(self.playhead));
                    }
                    (true, _) => self.kept_rates.push((ours, rate)),
                    _ if r.should_close() => self.kept_rates.push((ours, rate)),
                    _ => self.dialog = Some(Dialog::Rates { name, rate }),
                }
            }
            Dialog::Unsaved(then) => {
                #[derive(PartialEq)]
                enum Answer {
                    Save,
                    Drop,
                    Cancel,
                }
                let r = egui::Modal::new(id).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading(format!("Save changes to {}?", self.editor.name()));
                    ui.label("If you don't save, your latest changes are lost.");
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let mut answer = None;
                        for (label, a) in [("Save", Answer::Save), ("Don't Save", Answer::Drop), ("Cancel", Answer::Cancel)] {
                            if ui.button(label).clicked() {
                                answer = Some(a);
                            }
                        }
                        answer
                    })
                    .inner
                });
                match r.inner {
                    Some(Answer::Save) => self.save(false, Some(then), ctx),
                    Some(Answer::Drop) => self.go_on(then, ctx),
                    Some(Answer::Cancel) => {}
                    None if r.should_close() => {}
                    None => self.dialog = Some(Dialog::Unsaved(then)),
                }
            }
            Dialog::Recover(mut found) => {
                let mut open = None;
                let mut discard = None;
                let mut later = false;
                egui::Modal::new(id).show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.heading("Live Animator didn't close properly");
                    ui.label("Here's the work that hadn't been saved.");
                    ui.add_space(8.0);
                    for (n, f) in found.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(f.name()).strong());
                                ui.label(RichText::new(ago(f.when)).weak());
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Discard").clicked() {
                                    discard = Some(n);
                                }
                                if ui.button("Recover").clicked() {
                                    open = Some(n);
                                }
                            });
                        });
                    }
                    ui.add_space(8.0);
                    later = ui.button("Decide Later").clicked();
                });
                if let Some(n) = discard {
                    found.remove(n).discard();
                }
                if let Some(n) = open {
                    // Any others are offered again next time.
                    self.recover(found.remove(n));
                } else if !later && !found.is_empty() {
                    self.dialog = Some(Dialog::Recover(found));
                }
            }
            Dialog::Export(mut sheet) => {
                let r = egui::Modal::new(id).show(ctx, |ui| self.export_ui(ui, &mut sheet));
                match r.inner {
                    Some(true) => self.choose_export(sheet.choice),
                    Some(false) => {}
                    None if r.should_close() => {}
                    None => self.dialog = Some(Dialog::Export(sheet)),
                }
            }
            Dialog::StillExporting => {
                // It may have finished while this was open.
                let Some(name) = self.export_name() else { return };
                let r = egui::Modal::new(id).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading(format!("{name} isn't finished"));
                    ui.label("If you quit now, there won't be a file.");
                    ui.add_space(10.0);
                    ui.horizontal(|ui| (ui.button("Keep Going").clicked(), ui.button("Stop and Quit").clicked())).inner
                });
                match r.inner {
                    (_, true) => {
                        self.cancel_export();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    (true, _) => {}
                    _ if r.should_close() => {}
                    _ => self.dialog = Some(Dialog::StillExporting),
                }
            }
            Dialog::Settings => {
                let r = egui::Modal::new(id).show(ctx, |ui| self.settings_ui(ui));
                if !r.inner && !r.should_close() {
                    self.dialog = Some(Dialog::Settings);
                }
            }
        }
    }

    /// Built entirely from the engine's list of settings. Returns whether to close.
    fn settings_ui(&mut self, ui: &mut egui::Ui) -> bool {
        ui.set_width(520.0);
        ui.heading("Settings");
        egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - 190.0).show(ui, |ui| self.settings_list(ui));
        ui.add_space(12.0);
        ui.button("Done").clicked()
    }

    fn settings_list(&mut self, ui: &mut egui::Ui) {
        let mut group = "";
        for s in settings::ALL {
            if s.group != group {
                group = s.group;
                ui.add_space(10.0);
                ui.label(RichText::new(group).strong());
            }
            ui.horizontal(|ui| {
                let name = ui.allocate_ui_with_layout(egui::vec2(150.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(150.0);
                    ui.label(s.name).on_hover_text(s.help).id
                });
                let name = name.inner;
                let current = self.user.get(s.key).filter(|v| s.accepts(v)).cloned().unwrap_or_else(|| s.default());
                if let Some(v) = control(ui, s, &current, name) {
                    self.set(s.key, v);
                    theme::apply(ui.ctx(), &self.user);
                }
                if s.per_project {
                    self.override_ui(ui, s, &current, name);
                }
            });
        }
    }

    fn override_ui(&mut self, ui: &mut egui::Ui, s: &Setting, current: &Value, name: egui::Id) {
        let project: Arc<Project> = self.editor.project().clone();
        let own = project.settings.get(s.key);
        let mut on = own.is_some();
        ui.add_space(12.0);
        if ui.checkbox(&mut on, "This project only").on_hover_text("Use a different value for this project.").changed() {
            self.run(&Command::SetSetting { key: s.key.into(), value: on.then(|| current.clone()) });
        }
        if let Some(own) = own
            && let Some(v) = ui.push_id("own", |ui| control(ui, s, own, name)).inner
        {
            self.run(&Command::SetSetting { key: s.key.into(), value: Some(v) });
        }
    }
}

/// The right control for a setting. Returns the new value once it's settled.
pub fn control(ui: &mut egui::Ui, s: &Setting, current: &Value, name: egui::Id) -> Option<Value> {
    match (&s.control, current) {
        (Control::Toggle(_), Value::Toggle(on)) => {
            let mut on = *on;
            let label = if on { "On" } else { "Off" };
            ui.checkbox(&mut on, label).labelled_by(name).changed().then_some(Value::Toggle(on))
        }
        (Control::Number { min, max, unit, .. }, Value::Number(n)) => {
            let mut n = *n;
            let unit = if n == 1 { unit.strip_suffix('s').filter(|u| *u != "fp").unwrap_or(unit) } else { unit };
            let field = egui::DragValue::new(&mut n).range(*min..=*max).suffix(format!(" {unit}")).speed(0.2);
            ui.add(field).labelled_by(name).changed().then_some(Value::Number(n))
        }
        (Control::Choice(all), Value::Text(t)) => {
            let mut picked = t.clone();
            let label = all.iter().find(|(k, _)| k == t).map_or("", |(_, l)| l);
            egui::ComboBox::from_id_salt(s.key).selected_text(label).show_ui(ui, |ui| {
                for (k, l) in *all {
                    ui.selectable_value(&mut picked, (*k).to_owned(), *l);
                }
            })
            .response
            .labelled_by(name);
            (picked != *t).then_some(Value::Text(picked))
        }
        _ => None,
    }
}

fn ago(when: std::time::SystemTime) -> String {
    let minutes = when.elapsed().map_or(0, |d| d.as_secs() / 60);
    let some = |n: u64, what: &str| format!("Last changed {n} {what}{} ago", if n == 1 { "" } else { "s" });
    match minutes {
        0 => "Last changed less than a minute ago".into(),
        1..60 => some(minutes, "minute"),
        60..1440 => some(minutes / 60, "hour"),
        _ => some(minutes / 1440, "day"),
    }
}
