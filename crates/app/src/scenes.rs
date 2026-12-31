//! Going into scenes and back out, and the library that lists them.

use crate::app::App;
use crate::theme::colors;
use eframe::egui::{self, RichText};
use crate::actions::Action;
use crate::icons;
use crate::parts::{Look, Mark, button, heading, nothing, row, strong};
use engine::settings::ONION;
use engine::{Command, Id, Kind, Tick};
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
            ui.label(RichText::new(icons::HOUSE).color(c.faint_text));
            if self.inside.is_empty() && self.opened().is_empty() {
                ui.label(strong("Main timeline"));
            } else if ui.button("Main timeline").clicked() {
                to = Some(0);
            }
            for (n, i) in self.inside.iter().enumerate() {
                ui.label(RichText::new(icons::CARET_RIGHT).color(c.faint_text));
                let name = self.project().scene(i.scene).map_or_else(String::new, |s| s.name.clone());
                if n + 1 == self.inside.len() && self.opened().is_empty() {
                    ui.label(strong(name));
                } else if ui.button(name).clicked() {
                    to = Some(n + 1);
                }
            }
            let groups = self.opened().len();
            for n in 1..=groups {
                ui.label(RichText::new(icons::CARET_RIGHT).color(c.faint_text));
                if n == groups {
                    ui.label(strong("Group"));
                } else if ui.button("Group").clicked() {
                    while self.opened().len() > n {
                        self.leave_group();
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                self.action_button(ui, Action::FullScreen, Look::Icon, false);
                let zoom = format!("{:.0} %", self.stage_scale() * 100.0);
                if ui.button(zoom).on_hover_text("How big the stage is shown. Click to fit it in the window.").clicked() {
                    self.fit_stage();
                }
                self.action_button(ui, Action::Preview, Look::Icon, false);
                let onion = self.is_on(ONION);
                self.action_button(ui, Action::OnionSkin, Look::Icon, onion);
                if !self.inside.is_empty() {
                    ui.label(RichText::new("Changes here show in every instance of this scene").weak());
                }
            });
        });
        if let Some(depth) = to {
            while self.leave_group() {}
            self.leave_to(depth);
        }
    }

    /// The media half of the library. The scenes have a panel of their own.
    pub(crate) fn library(&mut self, ui: &mut egui::Ui) {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, icons::PLUS, "Add Files…").on_hover_text(crate::help::about(Action::Import)).clicked() {
                    self.choose_files(crate::import::To::Library);
                }
                heading(ui, icons::media(engine::MediaKind::Video), "Media");
            });
        });
        egui::ScrollArea::vertical().id_salt("media list").auto_shrink(false).show(ui, |ui| self.media_library(ui));
    }

    /// Every scene in the project, with the main timeline at the top.
    pub(crate) fn scenes_panel(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let project = self.project().clone();
        if let Some(scene) = self.chosen.and_then(|id| project.scene(id)) {
            egui::Panel::bottom("scene").show(ui, |ui| self.chosen_scene(ui, scene, project.uses(scene.id)));
        }
        ui.add_space(4.0);
        heading(ui, icons::FILM_SLATE, "Scenes");
        if project.scenes.len() > SEARCHABLE {
            ui.add(egui::TextEdit::singleline(&mut self.scene_search).hint_text("Find a scene").desired_width(f32::INFINITY));
        } else {
            self.scene_search.clear();
        }
        egui::ScrollArea::vertical().id_salt("scene list").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let here = self.inside.last().map(|i| i.scene);
            let mark = if here.is_none() { Mark::Open } else { Mark::None };
            if row(ui, (icons::HOUSE, c.faint_text), "Main timeline".into(), mark, egui::Sense::click()).on_hover_text("Go to the main timeline").clicked() {
                self.leave_to(0);
            }
            if project.scenes.is_empty() {
                nothing(ui, icons::FILM_SLATE, "Reuse artwork as many times as you like. Select it, then press F8 to make a scene.");
            }
            let wanted = self.scene_search.trim().to_lowercase();
            for s in project.scenes.iter().filter(|s| wanted.is_empty() || s.name.to_lowercase().contains(&wanted)) {
                self.scene_row(ui, s, here == Some(s.id));
            }
        });
    }

    fn scene_row(&mut self, ui: &mut egui::Ui, s: &engine::Scene, open: bool) {
        let c = colors(ui);
        if self.is_renaming(s.id) && !self.renaming_on_timeline() {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::hover());
            return self.rename_box(ui, rect);
        }
        let mark = if open {
            Mark::Open
        } else if self.chosen == Some(s.id) {
            Mark::Chosen
        } else {
            Mark::None
        };
        // An id of its own, so its menu stays open when what's shown around the list changes.
        let own = egui::UiBuilder::new().scope_id(egui::Id::unique(("scene row", s.id)));
        let r = ui.scope_builder(own, |ui| row(ui, (icons::FILM_SLATE, c.scene), RichText::new(&s.name), mark, egui::Sense::click())).inner;
        if r.clicked() || r.secondary_clicked() {
            self.chosen = Some(s.id);
        }
        if r.double_clicked() {
            self.open_scene(s.id);
        }
        r.context_menu(|ui| {
            for (icon, label, what) in [
                (icons::of(Action::OpenScene), "Open", Do::Open),
                (icons::PLUS, "Place", Do::Place),
                (icons::of(Action::Rename), "Rename", Do::Rename),
                (icons::TRASH, "Delete Scene", Do::Delete),
            ] {
                if crate::parts::menu_item(ui, icon, label, true).clicked() {
                    ui.close();
                    self.do_to_scene(s, what);
                }
            }
        });
        r.on_hover_text(format!("{}\nDouble-click to open it, or right-click for more", s.name));
    }

    /// What can be done with the scene that's chosen in the list.
    fn chosen_scene(&mut self, ui: &mut egui::Ui, scene: &engine::Scene, uses: usize) {
        ui.add_space(4.0);
        let name = ui.label("Name").id;
        if let Some(name) = text_field(ui, ("scene name", scene.id), &scene.name, f32::INFINITY, name) {
            self.rename(scene.id, name);
        }
        let rate = self.project().rate;
        let frames = rate.count(self.project().scene_len(scene.id));
        let plural = |n: i64, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
        ui.label(RichText::new(format!("{}, {}", plural(frames, "frame"), plural(uses as i64, "instance"))).weak());
        ui.horizontal_wrapped(|ui| {
            let help = "Add an instance on the current layer, or on a new one if there's no room";
            for (icon, label, help, what) in [
                (icons::PLUS, "Place", help, Do::Place),
                (icons::of(Action::OpenScene), "Open", "Edit it on its own timeline", Do::Open),
                (icons::TRASH, "Delete", "Take it out of the project", Do::Delete),
            ] {
                if button(ui, icon, label).on_hover_text(help).clicked() {
                    self.do_to_scene(scene, what);
                }
            }
        });
        ui.add_space(4.0);
    }

    fn do_to_scene(&mut self, s: &engine::Scene, what: Do) {
        match what {
            Do::Open => self.open_scene(s.id),
            Do::Place => {
                let (w, h) = self.project().stage;
                let middle = Vec2::new(w as f32 / 2.0, h as f32 / 2.0);
                self.run(&Command::PlaceScene { scene: s.id, layer: self.layer, frame: self.frame(), at: middle });
                self.tool = crate::Tool::Select;
            }
            Do::Rename => self.start_renaming(s.id),
            Do::Delete => self.run(&Command::DeleteScene(s.id)),
        }
    }

    // ----- renaming -------------------------------------------------------------------------------

    /// What something that can be renamed is, and its name. An instance goes by the name of its
    /// scene.
    pub(crate) fn named(&self, id: Id) -> Option<(Named, &str)> {
        let scene = |id| self.project().scene(id).map(|s| (Named::Scene(id), s.name.as_str()));
        if let Some(l) = self.timeline().layer(id) {
            return Some((Named::Layer, &l.name));
        }
        let Some((_, item)) = self.timeline().item(id) else { return scene(id) };
        match &item.kind {
            Kind::Group(_) => Some((Named::Group, &item.name)),
            Kind::Instance(i) => scene(i.scene),
            Kind::Cel(_) | Kind::Clip(_) | Kind::Title(_) => None,
        }
    }

    /// What Rename is for: the selected item, or else the current layer.
    pub(crate) fn to_rename(&self) -> Option<Id> {
        match self.selection.as_slice() {
            [] if self.picked.is_none() => Some(self.layer),
            [one] => self.named(*one).map(|_| *one),
            _ => None,
        }
    }

    pub(crate) fn start_renaming(&mut self, id: Id) {
        self.renaming = self.named(id).map(|(_, name)| (id, name.to_owned()));
    }

    pub(crate) fn is_renaming(&self, id: Id) -> bool {
        self.renaming.as_ref().is_some_and(|(r, _)| *r == id)
    }

    /// Whether what's being renamed is a layer or item on this timeline, not a scene in the list.
    pub(crate) fn renaming_on_timeline(&self) -> bool {
        self.renaming.as_ref().is_some_and(|(id, _)| self.project().scene(*id).is_none())
    }

    /// The box for whatever is being renamed. It's done once it's left, unless that was by Escape.
    pub(crate) fn rename_box(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let what = self.renaming.as_ref().and_then(|(id, _)| self.named(*id)).map_or("New", |(what, _)| what.word());
        let hint = format!("{what} name");
        let Some((_, text)) = &mut self.renaming else { return };
        let r = ui.put(rect, egui::TextEdit::singleline(text).id_salt("rename").hint_text(hint));
        if !r.has_focus() && !r.lost_focus() {
            r.request_focus();
        }
        if r.lost_focus()
            && let Some((id, name)) = self.renaming.take()
            && !ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.rename(id, name);
        }
    }

    /// Gives a layer, group or scene another name. For an instance, it's the scene that gets it.
    pub(crate) fn rename(&mut self, id: Id, name: String) {
        let Some((what, was)) = self.named(id) else { return };
        if was == name.trim() {
            return;
        }
        self.run(&match what {
            Named::Layer => Command::RenameLayer { layer: id, name },
            Named::Group => Command::RenameGroup { item: id, name },
            Named::Scene(scene) => Command::RenameScene { scene, name },
        });
    }
}

/// Something that can be renamed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Named {
    Layer,
    Group,
    Scene(Id),
}

impl Named {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Named::Layer => "Layer",
            Named::Group => "Group",
            Named::Scene(_) => "Scene",
        }
    }
}

/// With more scenes than this, there's a box for finding one.
const SEARCHABLE: usize = 12;

#[derive(Clone, Copy)]
enum Do {
    Open,
    Place,
    Rename,
    Delete,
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
