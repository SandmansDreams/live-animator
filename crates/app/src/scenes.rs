//! Going into scenes and back out, and the library that lists them.

use crate::app::App;
use crate::theme::colors;
use eframe::egui::{self, RichText};
use engine::{Command, Id, Tick};
use geom::Vec2;

/// A scene that's open, and what to go back to.
#[derive(Clone, Debug)]
pub struct Inside {
    pub scene: Id,
    /// The instance it was opened through. Opened from the library, it has none.
    pub instance: Option<Id>,
    /// Where the timeline outside is. It moves along with this one.
    pub outer_playhead: Tick,
    /// How many times the scene has gone around since its very start.
    lap: i64,
    outer_layer: Id,
}

impl App {
    /// Opens a scene where it stands, with everything around it still showing.
    pub(crate) fn enter_in_place(&mut self, instance: Id) {
        self.finish_merging();
        let p = self.project().clone();
        let Some((_, item)) = self.timeline().item(instance) else { return };
        let Some(i) = item.instance() else { return };
        let len = p.scene_len(i.scene);
        let (scene, t) = (i.scene, i.scene_time(self.playhead - item.start, len, p.rate.frame()));
        let lap = if i.looping { (i.offset + i.covers(self.playhead - item.start)).0.div_euclid(len.0) } else { 0 };
        self.go_inside(Inside { scene, instance: Some(instance), outer_playhead: self.playhead, lap, outer_layer: self.layer }, t);
    }

    /// Opens a scene by itself, on its own timeline.
    pub(crate) fn open_scene(&mut self, scene: Id) {
        self.finish_merging();
        self.leave_to(0);
        self.go_inside(Inside { scene, instance: None, outer_playhead: self.playhead, lap: 0, outer_layer: self.layer }, Tick::ZERO);
    }

    fn go_inside(&mut self, inside: Inside, playhead: Tick) {
        let Some(scene) = self.project().scene(inside.scene) else { return };
        let layer = scene.timeline.layers[0].id;
        self.stop();
        self.chosen = Some(inside.scene);
        self.inside.push(inside);
        (self.layer, self.playhead) = (layer, playhead);
        self.selection.clear();
        self.picked = None;
        self.view.left = 0.0;
        self.view.follow = true;
    }

    /// Moves the timelines around this one to the moment that goes with the playhead, so what's
    /// around a scene keeps going while the scene plays.
    pub(crate) fn follow_outside(&mut self) {
        let mut t = self.playhead;
        for n in (self.first_in_place()..self.inside.len()).rev() {
            let Some(outer) = self.outer_time(n, self.inside[n].lap, t) else { return };
            self.inside[n].outer_playhead = outer;
            t = outer;
        }
    }

    /// When the timeline outside the scene at `n` in `inside` shows moment `t` of the scene, the
    /// `lap`th time around. Stays where the instance can be seen.
    fn outer_time(&self, n: usize, lap: i64, t: Tick) -> Option<Tick> {
        let item = self.instance_of(n)?;
        let i = item.instance()?;
        let rate = self.project().rate;
        let whole = Tick(lap * self.project().scene_len(i.scene).0) + t;
        let outer = (item.start + i.takes(whole - i.offset)).max(item.start).min(item.end() - Tick(1));
        // On the frame it's in. Being a hair early is only rounding.
        Some(rate.frames(rate.frame_at(outer + Tick(1000).min(item.end() - Tick(1) - outer))))
    }

    /// The instance that the scene at `n` in `inside` was opened through.
    fn instance_of(&self, n: usize) -> Option<&engine::Item> {
        let which = n.checked_sub(1).map(|n| self.inside[n].scene);
        Some(self.project().timeline(which)?.item(self.inside[n].instance?)?.1)
    }

    /// The scene has played to its end and starts over. Around it, time goes on for as long as the
    /// instance does, and then goes back to where it began.
    pub(crate) fn next_lap(&mut self) {
        for n in (self.first_in_place()..self.inside.len()).rev() {
            let Some(item) = self.instance_of(n) else { return };
            let Some(i) = item.instance() else { return };
            let len = self.project().scene_len(i.scene).0;
            let lap = self.inside[n].lap + 1;
            if i.looping && item.start + i.takes(Tick(lap * len) - i.offset) < item.end() {
                self.inside[n].lap = lap;
                return;
            }
            self.inside[n].lap = if i.looping { i.offset.0.div_euclid(len) } else { 0 };
        }
    }

    /// Goes back out of the scene that's open, if there is one.
    pub(crate) fn leave_scene(&mut self) {
        self.leave_to(self.inside.len().saturating_sub(1));
    }

    /// Goes back out until only this many scenes are open.
    pub(crate) fn leave_to(&mut self, depth: usize) {
        if depth >= self.inside.len() {
            return;
        }
        self.finish_merging();
        self.stop();
        let left = self.inside.drain(depth..).next();
        self.picked = None;
        self.selection.clear();
        if let Some(i) = left {
            (self.playhead, self.layer) = (i.outer_playhead, i.outer_layer);
            self.selection.extend(i.instance);
            self.view.follow = true;
        }
    }

    /// After an undo, a scene that's open may not exist any more.
    pub(crate) fn leave_missing_scenes(&mut self) {
        let p = self.editor.project();
        let there = |n: usize, i: &Inside| {
            let outer = n.checked_sub(1).map(|n| self.inside[n].scene);
            let placed = |id| p.timeline(outer).and_then(|t| t.item(id)).and_then(|(_, item)| item.instance()).is_some_and(|x| x.scene == i.scene);
            p.scene(i.scene).is_some() && i.instance.is_none_or(placed)
        };
        let good = self.inside.iter().enumerate().take_while(|(n, i)| there(*n, i)).count();
        if good < self.inside.len() {
            let i = self.inside.drain(good..).next();
            if let Some(i) = i {
                (self.playhead, self.layer) = (i.outer_playhead, i.outer_layer);
            }
            self.stop();
        }
    }

    /// Where you are, with a way back to each timeline outside.
    pub(crate) fn breadcrumbs(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let mut to = None;
        ui.horizontal(|ui| {
            if self.inside.is_empty() {
                ui.label(RichText::new("Main timeline").strong());
            } else if ui.button("Main timeline").clicked() {
                to = Some(0);
            }
            for (n, i) in self.inside.iter().enumerate() {
                ui.label(RichText::new("›").color(c.faint_text));
                let name = self.project().scene(i.scene).map_or_else(String::new, |s| s.name.clone());
                if n + 1 == self.inside.len() {
                    ui.label(RichText::new(name).strong());
                } else if ui.button(name).clicked() {
                    to = Some(n + 1);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let zoom = format!("{:.0} %", self.stage_scale() * 100.0);
                if ui.button(zoom).on_hover_text("How big the stage is shown. Click to fit it in the window.").clicked() {
                    self.fit_stage();
                }
                if !self.inside.is_empty() {
                    ui.label(RichText::new("Changes here show in every instance of this scene").weak());
                }
            });
        });
        if let Some(depth) = to {
            self.leave_to(depth);
        }
    }

    pub(crate) fn library(&mut self, ui: &mut egui::Ui) {
        let project = self.project().clone();
        if ui.button("Import…").on_hover_text("Add videos, audio and images. You can also drop files on the window.").clicked() {
            self.choose_files(crate::import::To::Library);
        }
        self.media_library(ui);
        if project.scenes.is_empty() {
            ui.label(RichText::new("Select artwork or cels, then choose Make Scene to reuse them.").weak());
            return;
        }
        if !project.media.is_empty() {
            ui.add_space(6.0);
        }
        for s in &project.scenes {
            let r = ui.selectable_label(self.chosen == Some(s.id), &s.name);
            if r.clicked() {
                self.chosen = Some(s.id);
            }
            if r.double_clicked() {
                self.open_scene(s.id);
            }
        }
        let Some(scene) = self.chosen.and_then(|id| project.scene(id)) else { return };
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let stage = project.stage;
            let middle = Vec2::new(stage.0 as f32 / 2.0, stage.1 as f32 / 2.0);
            if ui.button("Place").on_hover_text("Add an instance on the current layer, or on a new one if there's no room").clicked() {
                self.run(&Command::PlaceScene { scene: scene.id, layer: self.layer, frame: self.frame(), at: middle });
                self.tool = crate::Tool::Select;
            }
            if ui.button("Open").on_hover_text("Edit it on its own timeline").clicked() {
                self.open_scene(scene.id);
            }
            if ui.button("Delete").clicked() {
                self.run(&Command::DeleteScene(scene.id));
            }
        });
        ui.horizontal(|ui| {
            let name = ui.label("Name").id;
            if let Some(name) = text_field(ui, ("scene name", scene.id), &scene.name, 130.0, name) {
                self.run(&Command::RenameScene { scene: scene.id, name });
            }
        });
        let uses = project.uses(scene.id);
        ui.label(RichText::new(format!("{uses} {}", if uses == 1 { "instance" } else { "instances" })).weak());
    }
}

/// A box for renaming something. Returns the new text once it's been typed and left.
pub fn text_field(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, current: &str, width: f32, name: egui::Id) -> Option<String> {
    let id = ui.make_persistent_id(salt);
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| current.to_owned());
    let r = ui.add(egui::TextEdit::singleline(&mut text).id(id.with("box")).desired_width(width)).labelled_by(name);
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return None;
    }
    ui.data_mut(|d| d.remove::<String>(id));
    let kept = r.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape));
    (kept && text.trim() != current).then_some(text)
}
