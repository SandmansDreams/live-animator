//! Questions, problems and the settings screen.

use crate::app::App;
use crate::convert::Converting;
use crate::exporting::Sheet;
use crate::icons;
use crate::parts::{heading, modal, primary, reset, width_field};
use crate::theme;
use eframe::egui::{self, RichText};
use engine::recovery::Found;
use engine::settings::{self, Control, Setting, Value};
use engine::{Command, Project, Rate, Tick};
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
    /// Every shortcut, and what's typed to find one.
    Shortcuts(String),
    Export(Sheet),
    /// The app is closing before a file is finished.
    StillExporting,
    Problem(String),
    /// Reading another program's file.
    Converting(Converting),
    /// What's different in a file that was just converted, or in brushes from another app.
    Notes { heading: String, about: String, notes: Vec<String> },
    /// Whether to delete these brushes.
    DeleteBrushes { what: String, ids: Vec<String> },
    /// A video that was just placed has another frame rate than the project.
    Rates { name: String, rate: Rate },
    /// What a new frame rate does to everything that's already there: keep its frames instead of
    /// its timing, and whether clips change speed with them.
    NewRate { rate: Rate, keep: Keep, footage: Footage },
}

/// What stays the same when the frame rate changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// Everything stays at its moment.
    Timing,
    /// Everything stays on its frame. `clips` is whether video and sound do too.
    Frames { clips: bool },
}

/// The video and sound in a project, as far as a new frame rate goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Footage {
    None,
    Some,
    /// Some is linked to drawings or in a scene with them, so it has to change speed to stay in step.
    Tied,
}

impl App {
    pub(crate) fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.take() else { return };
        let id = egui::Id::unique("dialog");
        match dialog {
            Dialog::Problem(why) => {
                let r = modal(ctx, id).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.label(&why);
                    ui.add_space(8.0);
                    primary(ui, true, "OK").clicked()
                });
                if !r.inner && !r.should_close() {
                    self.dialog = Some(Dialog::Problem(why));
                }
            }
            Dialog::Converting(converting) => self.converting_ui(converting, ctx),
            Dialog::DeleteBrushes { what, ids } => {
                let r = modal(ctx, id).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.heading(format!("Delete {what}?"));
                    ui.label("This can't be undone. Anything painted with it stays as it is.");
                    ui.add_space(10.0);
                    ui.horizontal(|ui| (primary(ui, true, "Delete").clicked(), ui.button("Cancel").clicked())).inner
                });
                match r.inner {
                    (true, _) => self.delete_brushes(&ids),
                    (_, false) if !r.should_close() => self.dialog = Some(Dialog::DeleteBrushes { what, ids }),
                    _ => {}
                }
            }
            Dialog::Notes { heading, about, notes } => {
                let r = modal(ctx, id).show(ctx, |ui| {
                    ui.set_width(460.0);
                    ui.heading(&heading);
                    ui.label(&about);
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - 240.0).show(ui, |ui| {
                        notes.iter().for_each(|n| drop(ui.label(format!("•  {n}"))));
                    });
                    ui.add_space(10.0);
                    primary(ui, true, "OK").clicked()
                });
                if !r.inner && !r.should_close() {
                    self.dialog = Some(Dialog::Notes { heading, about, notes });
                }
            }
            Dialog::Rates { name, rate } => {
                let ours = self.project().rate;
                let r = modal(ctx, id).show(ctx, |ui| {
                    ui.set_width(430.0);
                    ui.heading("Which frame rate should this use?");
                    ui.label(format!("{name} was made for {rate} frames a second, and the project has {ours}."));
                    ui.add_space(10.0);
                    let keep = ui.button(format!("Convert the Video to {ours} fps")).on_hover_text("It plays at its normal speed. The file isn't changed.").clicked();
                    let change = ui.button(format!("Convert the Project to {rate} fps")).on_hover_text("If there's more than video and audio in it, you can choose what happens to that.").clicked();
                    (keep, change)
                });
                match r.inner {
                    (_, true) => {
                        let p = self.project();
                        if p.items().all(|i| p.is_footage(i)) { self.set_rate(rate, Keep::Timing) } else { self.ask_rate(rate) }
                    }
                    (true, _) => self.kept_rates.push((ours, rate)),
                    _ if r.should_close() => self.kept_rates.push((ours, rate)),
                    _ => self.dialog = Some(Dialog::Rates { name, rate }),
                }
            }
            Dialog::NewRate { rate, mut keep, footage } => {
                let r = modal(ctx, id).show(ctx, |ui| self.new_rate_ui(ui, rate, &mut keep, footage));
                match r.inner {
                    Some(true) => self.set_rate(rate, keep),
                    Some(false) => {}
                    None if r.should_close() => {}
                    None => self.dialog = Some(Dialog::NewRate { rate, keep, footage }),
                }
            }
            Dialog::Shortcuts(mut search) => {
                let r = modal(ctx, id).show(ctx, |ui| {
                    self.shortcuts_ui(ui, &mut search);
                    primary(ui, true, "Done").clicked()
                });
                if !r.inner && !r.should_close() {
                    self.dialog = Some(Dialog::Shortcuts(search));
                }
            }
            Dialog::Unsaved(then) => {
                #[derive(PartialEq)]
                enum Answer {
                    Save,
                    Drop,
                    Cancel,
                }
                let r = modal(ctx, id).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading(format!("Save changes to {}?", self.editor.name()));
                    ui.label("If you don't save, your latest changes are lost.");
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let mut answer = None;
                        for (label, a) in [("Save", Answer::Save), ("Don't Save", Answer::Drop), ("Cancel", Answer::Cancel)] {
                            let r = if a == Answer::Save { primary(ui, true, label) } else { ui.button(label) };
                            if r.clicked() {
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
                modal(ctx, id).show(ctx, |ui| {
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
                let r = modal(ctx, id).show(ctx, |ui| self.export_ui(ui, &mut sheet));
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
                let r = modal(ctx, id).show(ctx, |ui| {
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
                let r = modal(ctx, id).show(ctx, |ui| self.settings_ui(ui));
                if !r.inner && !r.should_close() {
                    self.dialog = Some(Dialog::Settings);
                }
            }
        }
    }

    /// Changes the frame rate, after asking what that should do to everything already there.
    pub fn ask_rate(&mut self, rate: Rate) {
        self.stop();
        let p = self.project();
        if p.items().next().is_none() {
            return self.set_rate(rate, Keep::Timing);
        }
        let footage = match (p.items().any(|i| p.is_footage(i)), p.has_tied_footage()) {
            (false, _) => Footage::None,
            (true, false) => Footage::Some,
            (true, true) => Footage::Tied,
        };
        self.dialog = Some(Dialog::NewRate { rate, keep: Keep::Timing, footage });
    }

    /// Returns whether to change it or to forget about it, once that's been chosen.
    fn new_rate_ui(&self, ui: &mut egui::Ui, rate: Rate, keep: &mut Keep, footage: Footage) -> Option<bool> {
        let ours = self.project().rate;
        ui.set_width(430.0);
        ui.heading(format!("Change from {ours} to {rate} fps?"));
        ui.add_space(6.0);
        if ui.radio(*keep == Keep::Timing, "Keep the timing").clicked() {
            *keep = Keep::Timing;
        }
        ui.indent("timing", |ui| ui.label(RichText::new("Everything stays at the same moment. Drawings move to the closest new frame.").weak()));
        ui.add_space(4.0);
        let frames = matches!(keep, Keep::Frames { .. });
        if ui.radio(frames, "Keep the frames").clicked() && !frames {
            *keep = Keep::Frames { clips: false };
        }
        let speed = (rate.fps() / ours.fps() * 1000.0).round() / 10.0;
        ui.indent("frames", |ui| {
            ui.label(RichText::new(format!("Every drawing, image and keyframe stays on the same frame, so the animation plays at {speed} % speed.")).weak());
            if footage == Footage::None {
                return;
            }
            let mut clips = *keep == Keep::Frames { clips: true };
            let help = "Otherwise they stay where they are, at the speed they have now. Sounds keep their pitch either way.";
            let r = ui.add_enabled(matches!(keep, Keep::Frames { .. }), egui::Checkbox::new(&mut clips, "Change the speed of video and audio too"));
            if r.on_hover_text(help).changed() {
                *keep = Keep::Frames { clips };
            }
            if footage == Footage::Tied && *keep == (Keep::Frames { clips: false }) {
                ui.label("Some of it is linked to drawings, or in a scene with them. Unless its speed changes too, it won't line up with them any more, and a scene can end before its sound does.");
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let change = primary(ui, true, "Change Frame Rate").clicked();
            let cancel = ui.button("Cancel").clicked();
            if change { Some(true) } else { cancel.then_some(false) }
        })
        .inner
    }

    fn set_rate(&mut self, rate: Rate, keep: Keep) {
        let old = self.project().rate;
        self.run(&match keep {
            Keep::Timing => Command::SetRate(rate),
            Keep::Frames { clips } => Command::SetRateKeepingFrames { rate, clips },
        });
        if self.project().rate != rate {
            return;
        }
        // The playhead stays on its frame or at its moment too, and so do the ones outside.
        let moved = |t: Tick| if keep == Keep::Timing { rate.snap(t) } else { rate.frames(old.frame_at(t)) };
        for i in &mut self.inside {
            i.outer_playhead = moved(i.outer_playhead);
        }
        self.go_to(rate.frame_at(moved(self.playhead)));
    }

    /// Built entirely from the engine's list of settings. Returns whether to close.
    fn settings_ui(&mut self, ui: &mut egui::Ui) -> bool {
        ui.set_width(520.0);
        ui.heading("Settings");
        egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - 190.0).show(ui, |ui| self.settings_list(ui));
        ui.add_space(12.0);
        primary(ui, true, "Done").clicked()
    }

    fn settings_list(&mut self, ui: &mut egui::Ui) {
        let mut group = "";
        for s in settings::ALL.iter().filter(|s| s.group != settings::PIXEL_BRUSH) {
            if s.group != group {
                group = s.group;
                ui.add_space(8.0);
                heading(ui, icons::settings(group), group);
            }
            ui.horizontal(|ui| {
                let name = ui.allocate_ui_with_layout(egui::vec2(150.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(150.0);
                    ui.label(s.name).on_hover_text(s.help).id
                });
                let name = name.inner;
                let current = self.user.get(s.key).filter(|v| s.accepts(v)).cloned().unwrap_or_else(|| s.default());
                if let Some(v) = control(ui, s, &current, name, false) {
                    self.set(s.key, v);
                    theme::apply(ui.ctx(), &self.user);
                }
                let usual = s.default();
                if reset(ui, s.name, (current != usual).then(|| s.words(&usual))) {
                    self.set(s.key, usual);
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
            && let Some(v) = ui.push_id("own", |ui| control(ui, s, own, name, false)).inner
        {
            self.run(&Command::SetSetting { key: s.key.into(), value: Some(v) });
        }
        let usual = s.default();
        if let Some(own) = own
            && ui.push_id("own reset", |ui| reset(ui, &format!("{} in this project", s.name), (*own != usual).then(|| s.words(&usual)))).inner
        {
            self.run(&Command::SetSetting { key: s.key.into(), value: Some(usual) });
        }
    }
}

/// The right control for a setting. Returns the new value once it's settled. `slide` is for numbers
/// that are changed often enough to want a slider.
pub fn control(ui: &mut egui::Ui, s: &Setting, current: &Value, name: egui::Id, slide: bool) -> Option<Value> {
    match (&s.control, current) {
        (Control::Toggle(_), Value::Toggle(on)) => {
            let mut on = *on;
            let label = if on { "On" } else { "Off" };
            ui.checkbox(&mut on, label).labelled_by(name).changed().then_some(Value::Toggle(on))
        }
        (Control::Number { min, max, unit, .. }, Value::Number(n)) => {
            let mut n = *n;
            let unit = if n == 1 { unit.strip_suffix('s').filter(|u| *u != "fp").unwrap_or(unit) } else { unit };
            if slide {
                // Small sizes matter most, so they get most of the room.
                let slider = egui::Slider::new(&mut n, *min..=*max).logarithmic(*max > 100).suffix(format!(" {unit}"));
                return ui.add(slider).labelled_by(name).changed().then_some(Value::Number(n));
            }
            let field = egui::DragValue::new(&mut n).range(*min..=*max).suffix(format!(" {unit}")).speed(0.2);
            ui.add(field).labelled_by(name).changed().then_some(Value::Number(n))
        }
        (Control::Width { min, max, .. }, Value::Number(_) | Value::Decimal(_)) => {
            let mut v = match current {
                Value::Decimal(v) => *v as f32,
                Value::Number(n) => *n as f32,
                _ => *min,
            };
            let (changed, _) = width_field(ui, &mut v, *min..=*max, name);
            // To a hundredth, so the file doesn't say 4.300000190734863.
            let v = (f64::from(v) * 100.0).round() / 100.0;
            changed.then_some(if v.fract() == 0.0 { Value::Number(v as i64) } else { Value::Decimal(v) })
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
