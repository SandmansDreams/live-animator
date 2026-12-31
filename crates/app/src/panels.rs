//! Where everything goes: menus on top, tools on the left, the stage in the middle, properties
//! on the right and the timeline along the bottom.

use crate::actions::{ALL, Action, MENUS};
use crate::app::{App, Tool};
use crate::gradients::ramp;
use crate::icons;
use crate::menus::tweened;
use crate::parts::{Look, button, entry_of, filled, grid, heading, icon_button, keys_of, number, primary, reset, section, settled, tip, width_field};
use crate::theme::colors;
use crate::timeline::Edit;
use eframe::egui::{self, RichText};
use crate::dialogs::control;
use crate::scenes::{Named, text_field};
use engine::palette::color_of;
use engine::settings::{self, BRUSH, ERASER, GAP, LINE, LOOP, ONION, ONION_AFTER, ONION_BEFORE, PRESSURE, SCENES, SMOOTH, SNAP_POINTS};
use engine::{Change, Color, Command, Ease, Edge, Kind, Motion, Paint, Place, Rate, Swatch, Tick};
use std::time::Duration;

/// Below this width, the buttons over the timeline are only icons.
const NARROW: f32 = 1040.0;
/// How big each tool's button is, and how much room they all need in one column.
const TOOL: egui::Vec2 = egui::vec2(82.0, 33.0);
const TOOLS_TALL: f32 = 490.0;

const MESSAGE_LASTS: Duration = Duration::from_secs(5);

impl App {
    pub(crate) fn panels(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let c = colors(ui);
        egui::Panel::top("menus").show(ui, |ui| self.menus(ui));
        egui::Panel::bottom("status").resizable(false).exact_size(26.0).show(ui, |ui| self.status(ui));
        // However small the window gets, the stage keeps most of what's above the timeline.
        let most = (ui.available_height() * 0.6).clamp(131.0, 700.0);
        egui::Panel::bottom("timeline").resizable(true).default_size(250.0).size_range(130.0..=most).show(ui, |ui| self.timeline_ui(ui));
        // Two tools side by side when the window is too short for one long column.
        let columns = if ui.available_height() < TOOLS_TALL { 2 } else { 1 };
        egui::Panel::left("tools").resizable(false).exact_size(TOOL.x * columns as f32 + 14.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.tools(ui, columns));
        });
        if self.is_on(SCENES) {
            egui::Panel::left("scenes").resizable(true).default_size(168.0).size_range(130.0..=360.0).show(ui, |ui| self.scenes_panel(ui));
        }
        egui::Panel::right("properties").resizable(true).default_size(272.0).size_range(260.0..=440.0).show(ui, |ui| {
            // Always within reach, however long the properties get.
            let most = (ui.available_height() * 0.5).clamp(61.0, 600.0);
            egui::Panel::bottom("library").resizable(true).default_size(128.0).size_range(60.0..=most).show(ui, |ui| self.library(ui));
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.properties(ui));
        });
        // A color picker stays open while it's used, so its change settles when the mouse is let go.
        let coloring = matches!(
            self.trying,
            Some((Command::SetBackground(_) | Command::ChangeSwatch(_) | Command::SetTitle { .. }, _))
        ) || matches!(self.trying_change(), Some(Change::Paint { .. }));
        if coloring && !ui.input(|i| i.pointer.any_down()) && !ui.ctx().text_edit_focused() {
            self.commit();
        }
        egui::Panel::top("breadcrumbs").show(ui, |ui| self.breadcrumbs(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(c.around_stage)).show(ui, |ui| self.stage_ui(ui, frame, 20.0));
        self.toast(ui.ctx());
    }

    fn menus(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            for menu in MENUS {
                ui.menu_button(menu, |ui| {
                    ui.set_min_width(220.0);
                    for e in ALL.iter().filter(|e| e.menu == menu) {
                        if e.gap {
                            ui.separator();
                        }
                        self.menu_action(ui, e);
                        if e.action == Action::Open {
                            self.recent_menu(ui);
                        }
                    }
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Menus have their own tighter spacing.
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().button_padding = egui::vec2(10.0, 3.0);
                let export = primary(ui, true, "Export");
                if tip(export, "Export", &keys_of(ui, entry_of(Action::Export)), crate::help::about(Action::Export)).clicked() {
                    self.act(Action::Export, &ui.ctx().clone());
                }
                let import = button(ui, icons::of(Action::Import), "Import");
                if tip(import, "Import", &keys_of(ui, entry_of(Action::Import)), crate::help::about(Action::Import)).clicked() {
                    self.act(Action::Import, &ui.ctx().clone());
                }
                ui.add_space(6.0);
                for a in [Action::Redo, Action::Undo] {
                    self.action_button(ui, a, Look::Icon, false);
                }
            });
        });
    }

    /// Along the bottom: what can be done next, and what the app is busy with.
    fn status(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(why) = self.autosave.problem() {
                ui.colored_label(c.playhead, format!("{} Autosave isn't working", icons::WARNING)).on_hover_text(why);
                // It keeps trying, so keep looking.
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
            self.export_status(ui);
            if let Some(text) = self.import_status() {
                ui.label(text);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(RichText::new(icons::LIGHTBULB).color(c.faint_text));
                ui.add(egui::Label::new(RichText::new(self.hint()).weak()).truncate());
            });
        });
    }

    /// Something the app has just said, over the bottom of the stage, where it's hard to miss.
    fn toast(&mut self, ctx: &egui::Context) {
        let Some((text, when)) = &self.message else { return };
        let Some(left) = MESSAGE_LASTS.checked_sub(when.elapsed()) else {
            self.message = None;
            return;
        };
        ctx.request_repaint_after(left);
        let stage = self.stage_area();
        let area = egui::Area::new(egui::Id::unique("message")).order(egui::Order::Middle).interactable(false);
        area.pivot(egui::Align2::CENTER_BOTTOM).fixed_pos(stage.center_bottom() - egui::vec2(0.0, 14.0)).show(ctx, |ui| {
            let c = colors(ui);
            ui.set_max_width((stage.width() - 40.0).clamp(120.0, 460.0));
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::INFO).size(16.0).color(c.accent));
                    ui.label(text);
                });
            });
        });
    }

    fn tools(&mut self, ui: &mut egui::Ui, columns: usize) {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 0.0);
        ui.add_space(4.0);
        let all: Vec<_> = ALL.iter().filter(|e| matches!(e.action, Action::Tool(_))).collect();
        for some in all.chunks(columns) {
            ui.horizontal(|ui| {
                for e in some {
                    self.tool_button(ui, e, e.action == Action::Tool(self.tool), TOOL);
                }
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            for lines in [false, true] {
                ui.allocate_ui_with_layout(egui::vec2(TOOL.x / 2.0 - 1.0, 50.0), egui::Layout::top_down(egui::Align::Center), |ui| self.well(ui, lines));
            }
        });
    }

    fn properties(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        self.tool_options(ui);
        // Colors matter most while drawing, and what's selected matters most otherwise.
        let drawing = !self.tool.selects();
        if drawing {
            self.colors(ui);
        }
        match self.selection.as_slice() {
            _ if self.picked.is_some() => self.shape_properties(ui),
            [] if self.tool.selects() => self.project_properties(ui),
            [] => {}
            [one] => self.item_properties(ui, *one),
            many => {
                heading(ui, icons::STACK, &format!("{} items", many.len()));
                let cels = self.selected_cels();
                if cels > 0 {
                    ui.label(format!("{cels} {} in all", if cels == 1 { "cel" } else { "cels" }));
                }
            }
        }
        section(ui, icons::SPARKLE, "Effects", true, |ui| self.effects(ui));
        if !drawing {
            self.colors(ui);
        }
        section(ui, icons::of(Action::OnionSkin), "Onion skin", false, |ui| self.options(ui, "onion", &[ONION, ONION_BEFORE, ONION_AFTER]));
    }

    fn colors(&mut self, ui: &mut egui::Ui) {
        section(ui, icons::PALETTE, "Colors", true, |ui| {
            self.paint_kind(ui);
            ui.add_space(4.0);
            self.swatches(ui);
        });
    }

    // ----- tools and colors -----------------------------------------------------------------------

    fn tool_options(&mut self, ui: &mut egui::Ui) {
        let keys: &[&str] = match self.tool {
            _ if self.pixel_options().is_some() => self.pixel_options().unwrap_or_default(),
            Tool::Select | Tool::Lasso if !self.selection.is_empty() => return,
            Tool::Select | Tool::Lasso | Tool::Points => &[SNAP_POINTS],
            Tool::Brush => &[BRUSH, SMOOTH, PRESSURE],
            Tool::Eraser => &[ERASER, SMOOTH, PRESSURE],
            Tool::Line | Tool::Rectangle | Tool::Oval => &[LINE],
            Tool::Bucket => &[GAP],
            Tool::Gradient | Tool::Dropper | Tool::Text | Tool::PixelBrush => &[],
        };
        let e = entry_of(Action::Tool(self.tool));
        heading(ui, icons::of(e.action), e.name);
        if self.tool == Tool::PixelBrush {
            self.brush_button(ui);
        }
        self.options(ui, "tool", keys);
        if self.tool == Tool::PixelBrush {
            self.brush_details(ui);
        }
        if matches!(self.tool, Tool::Rectangle | Tool::Oval) {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.with_fill, "Fill it");
                ui.checkbox(&mut self.with_line, "Outline it");
            });
        }
        if let Some(p) = &self.points {
            ui.label(match p.at.len() {
                1 => "1 point selected".to_owned(),
                n => format!("{n} points selected"),
            });
            self.action_buttons(ui, &[Action::Group, Action::Ungroup]);
        }
        // The rest say what they do with their settings.
        if keys.is_empty() {
            ui.label(RichText::new(self.hint()).weak());
        }
    }

    /// Rows of settings, by their keys.
    pub(crate) fn options(&mut self, ui: &mut egui::Ui, salt: &str, keys: &[&str]) {
        grid(salt).num_columns(3).min_col_width(18.0).show(ui, |ui| {
            for s in keys.iter().filter_map(|k| settings::find(k)) {
                let name = ui.label(s.name).on_hover_text(s.help).id;
                let now = settings::get(s.key, &self.editor.project().settings, &self.user);
                if let Some(v) = control(ui, s, &now, name, true) {
                    self.set_here(s.key, v);
                }
                // A brush has its own idea of what's usual.
                let usual = self.of_the_brush(s.key).unwrap_or_else(|| s.default());
                if reset(ui, s.name, (now != usual).then(|| s.words(&usual))) {
                    self.set_here(s.key, usual);
                }
                ui.end_row();
            }
        });
    }

    /// The color that's drawn with. Swatches go to whichever was used last.
    fn well(&mut self, ui: &mut egui::Ui, lines: bool) {
        let paint = self.painting(lines);
        let mut color = color_of(&self.project().palette, &paint);
        let c = colors(ui);
        ui.spacing_mut().interact_size = egui::vec2(32.0, 24.0);
        let r = if let Some(g) = paint.gradient() {
            let (rect, r) = ui.allocate_exact_size(ui.spacing().interact_size, egui::Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, ""));
            ramp(ui.painter(), rect.shrink(1.0), g);
            r
        } else {
            color_button(ui, &mut color)
        };
        let label = ui.selectable_label(self.coloring_lines == lines, if lines { "Line" } else { "Fill" });
        if self.coloring_lines == lines {
            ui.painter().rect_stroke(r.rect.expand(1.5), 5, egui::Stroke::new(1.5, c.accent), egui::StrokeKind::Outside);
        }
        let r = r.labelled_by(label.id);
        let label = label.on_hover_text(if lines { "The color of lines and outlines. Swatches change this one while it's marked." } else { "The color that fills shapes, and that the brush draws with. Swatches change this one while it's marked." });
        if label.clicked() {
            self.coloring_lines = lines;
        }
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
    pub fn paint_with(&mut self, paint: Paint, trying: bool) {
        let lines = self.coloring_lines;
        *if lines { &mut self.line } else { &mut self.fill } = paint.clone();
        if self.picked.is_none() {
            let title = self.selected_title().filter(|_| !lines);
            if let Some((item, words)) = title.map(|(i, t)| (i.id, t.words.clone())) {
                let command = Command::SetTitle { item, words: engine::title::Words { paint, ..words } };
                if trying { self.try_out(command) } else { self.run(&command) }
            }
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
        let current = self.painting(self.coloring_lines);
        let color = self.coloring();
        let is_on = |s: &Swatch| if current.gradient().is_some() { s.color == color } else { current == s.paint() };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for s in palette.iter() {
                let (rect, r) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, is_on(s), &s.name));
                let Color([red, green, blue, _]) = s.color;
                let edge = if is_on(s) { egui::Stroke::new(2.0, c.accent) } else { egui::Stroke::new(1.0, c.line) };
                ui.painter().rect(rect, 3, egui::Color32::from_rgb(red, green, blue), edge, egui::StrokeKind::Inside);
                if s.locked {
                    // A folded corner marks the locked ones.
                    let k = rect.right_top();
                    let fold = vec![k + egui::vec2(-9.0, 1.0), k + egui::vec2(-1.0, 1.0), k + egui::vec2(-1.0, 9.0)];
                    ui.painter().add(egui::Shape::convex_polygon(fold, c.accent, egui::Stroke::new(1.0, c.panel)));
                }
                if r.on_hover_text(if s.locked { format!("{} (locked)", s.name) } else { s.name.clone() }).clicked() {
                    self.swatch = Some(s.id);
                    // In a gradient, it's for the color that's chosen.
                    if !self.color_stop_with(s.color) {
                        self.paint_with(s.paint(), false);
                    }
                }
            }
        });
        if button(ui, icons::PLUS, "Add Swatch").on_hover_text("Keep the current color as a swatch").clicked() {
            let new = Swatch::new(format!("Color {}", palette.len() + 1), color);
            let id = new.id;
            self.run(&Command::AddSwatch(new));
            self.swatch = Some(id);
        }
        let Some(s) = self.swatch.and_then(|id| palette.iter().find(|s| s.id == id)) else { return };
        ui.add_space(4.0);
        grid("swatch").show(ui, |ui| {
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
        if button(ui, icons::of(Action::TieColor), "Tie Color to Swatch").on_hover_text(crate::help::about(Action::TieColor)).clicked() {
            self.tie_color(Some(s.clone()));
        }
        if button(ui, icons::TRASH, "Delete Swatch").clicked() {
            self.run(&Command::DeleteSwatch(s.id));
        }
    }

    // ----- what's selected ------------------------------------------------------------------------

    fn shape_properties(&mut self, ui: &mut egui::Ui) {
        let Some(p) = &self.picked else { return };
        let count: usize = self.picks().map(|p| p.shapes.len()).sum();
        let (icon, name) = match (self.picked_groups(), count) {
            _ if self.picked_several() => (Action::EditShapes, format!("{} things selected", count + p.items.len())),
            ((1, 0), _) => (Action::Group, "Group".to_owned()),
            (_, 1) => (Action::EditShapes, "Shape".to_owned()),
            _ => (Action::EditShapes, format!("{count} shapes")),
        };
        heading(ui, icons::of(icon), &name);
        // While it's being changed the shapes still have the old one.
        let trying = if let Some(Change::Width(w)) = self.trying_change() { Some(*w) } else { None };
        let width = self.picks().find_map(|p| p.moved().find_map(|s| s.width)).map(|w| trying.unwrap_or(w));
        if let Some(mut w) = width {
            ui.horizontal(|ui| {
                let name = ui.label("Line width").id;
                let (changed, done) = width_field(ui, &mut w, 0.5..=200.0, name);
                if changed {
                    self.try_picked(Change::Width(w));
                }
                if done && self.trying.is_some() {
                    self.commit();
                }
            });
        }
        let one_layer = [Action::Tween, Action::TweenWhole, Action::MakeScene, Action::Group, Action::Ungroup, Action::LinesToFills];
        self.action_buttons(ui, if self.picked_several() { &one_layer[5..] } else { &one_layer });
    }

    fn item_properties(&mut self, ui: &mut egui::Ui, id: engine::Id) {
        let project = self.project().clone();
        let rate = project.rate;
        let Some((_, item)) = self.timeline().item(id).map(|(n, i)| (n, i.clone())) else { return };
        let title = match &item.kind {
            Kind::Cel(_) => "Cel".to_owned(),
            Kind::Group(cels) => format!("Frame group of {} cels", cels.len()),
            Kind::Instance(i) => format!("Instance of {}", project.scene(i.scene).map_or("a scene", |s| s.name.as_str())),
            Kind::Clip(c) => project.media(c.media).map_or_else(|| "Clip".to_owned(), |m| m.name.clone()),
            Kind::Title(_) => "Title".to_owned(),
        };
        heading(ui, icons::item(&project, &item), &title);
        // Changes are worked out from where the item was before the drag began.
        let before = self.settled_timeline().item(id).map(|(_, i)| (i.start, i.len));
        let Some((start0, len0)) = before else { return };
        grid("item").show(ui, |ui| {
            if let Some((what, name)) = self.named(id).map(|(what, name)| (what, name.to_owned())) {
                // It isn't the instance that has the name.
                let label = ui.label(if what == Named::Group { "Name" } else { "Scene name" }).id;
                if let Some(name) = text_field(ui, ("item name", id), &name, 130.0, label) {
                    self.rename(id, name);
                }
                ui.end_row();
            }
            let name = ui.label("Starts on frame").id;
            let mut start = rate.frame_at(item.start) + 1;
            let r = number(ui, &mut start, name, |d| d.range(1..=1_000_000).speed(0.1));
            self.settle(&r, || Command::MoveItems { items: vec![id], by: rate.frames(start - 1) - start0, layers: 0, insert: false });
            ui.end_row();
            let name = ui.label(if matches!(item.kind, Kind::Cel(_)) { "Hold" } else { "Length" }).id;
            let mut len = rate.count(item.len);
            let unit = if len == 1 { " frame" } else { " frames" };
            let r = number(ui, &mut len, name, |d| d.range(1..=1_000_000).speed(0.1).suffix(unit));
            self.settle(&r, || Command::ResizeItem { item: id, edge: Edge::End, by: rate.frames(len) - len0 });
            ui.end_row();
        });
        let off = item.start - rate.frames(rate.frame_at(item.start));
        if off != Tick::ZERO {
            ui.label(RichText::new(format!("Starts {:.1} ms into its frame", off.seconds() * 1000.0)).weak());
        }
        self.crossfade_properties(ui, &item);
        if let Some(t) = item.title() {
            self.title_properties(ui, &item, t);
        }
        if let Some(clip) = item.clip() {
            self.clip_properties(ui, &item, clip);
        }
        if let Some(i) = item.instance() {
            ui.horizontal(|ui| self.speed_field(ui, id, i.speed));
            let mut looping = i.looping;
            if ui.checkbox(&mut looping, "Loop").on_hover_text("Start over when the scene runs out. Otherwise its last frame stays.").changed() {
                self.run(&Command::SetLooping { item: id, looping });
            }
        }
        if let Some(m) = item.motion() {
            self.motion_properties(ui, id, &item, m);
        }
        let mut list = vec![Action::Tween, Action::RemoveTween, Action::EditShapes, Action::OpenScene];
        if matches!(item.kind, Kind::Cel(_) | Kind::Group(_)) {
            list.push(Action::MakeScene);
        }
        if item.title().is_some() {
            list.push(Action::BreakApart);
        }
        ui.add_space(4.0);
        self.action_buttons(ui, &list);
    }

    /// Where it is on the stage, and its keyframes.
    fn motion_properties(&mut self, ui: &mut egui::Ui, id: engine::Id, item: &engine::Item, i: &Motion) {
        let rate = self.project().rate;
        let now = rate.frames(self.frame());
        if item.contains(now) {
            let frame = self.frame();
            let place = i.place_at(now - item.start);
            let mut p = place;
            egui::Grid::new("place").num_columns(4).min_col_width(44.0).show(ui, |ui| {
                let mut field = |ui: &mut egui::Ui, name: &str, v: &mut f32, per: f32, unit: &str, last: bool| {
                    let label = ui.label(name).id;
                    let mut shown = *v * per;
                    let r = number(ui, &mut shown, label, |d| d.speed(0.5).max_decimals(1).suffix(unit));
                    if r.changed() {
                        *v = shown / per;
                    }
                    let places = vec![(id, Place { ..p_with(place, name, *v) })];
                    self.settle(&r, || Command::SetPlaces { places, frame });
                    if last {
                        ui.end_row();
                    }
                };
                field(ui, "X", &mut p.at.x, 1.0, " px", false);
                field(ui, "Y", &mut p.at.y, 1.0, " px", true);
                field(ui, "Width", &mut p.scale.x, 100.0, " %", false);
                field(ui, "Height", &mut p.scale.y, 100.0, " %", true);
                field(ui, "Turn", &mut p.turn, 1.0, "°", false);
                field(ui, "Skew", &mut p.skew, 1.0, "°", true);
            });
        }
        if self.selection_frame().is_some_and(|f| f.is_off_center()) && button(ui, icons::PIVOT, "Center Pivot").on_hover_text("Turn and scale around the middle again. The pivot is the small circle on the stage, and you can drag it.").clicked() {
            self.center_pivot();
        }
        // Until it moves, there's Create Motion Tween instead.
        if tweened(item).is_none() {
            return;
        }
        ui.horizontal(|ui| {
            let ctx = ui.ctx().clone();
            let here = i.keys.iter().any(|k| item.start + k.at == now);
            for (action, name, can) in [(Action::AddKey, "Add Keyframe", !here || i.keys.len() == 1), (Action::DeleteKey, "Delete Keyframe", here && i.keys.len() > 1)] {
                let r = ui.add_enabled(can, egui::Button::new(name));
                if tip(r, name, &keys_of(ui, entry_of(action)), crate::help::about(action)).clicked() {
                    self.act(action, &ctx);
                }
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
    }

    fn project_properties(&mut self, ui: &mut egui::Ui) {
        heading(ui, icons::SLIDERS_HORIZONTAL, "Project");
        let project = self.project().clone();
        grid("project").show(ui, |ui| {
            let (mut w, mut h) = project.stage;
            let name = ui.label("Stage width").id;
            let r = number(ui, &mut w, name, |d| d.range(1..=16_384).suffix(" px"));
            self.settle(&r, || Command::SetStage(w, h));
            ui.end_row();
            let name = ui.label("Stage height").id;
            let r = number(ui, &mut h, name, |d| d.range(1..=16_384).suffix(" px"));
            self.settle(&r, || Command::SetStage(w, h));
            ui.end_row();
            let name = ui.label("Frame rate").id;
            ui.horizontal(|ui| self.rate_control(ui, name));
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

    /// The project's frame rate, to type or pick from the common ones.
    pub(crate) fn rate_control(&mut self, ui: &mut egui::Ui, name: egui::Id) {
        let now = self.project().rate;
        let mut rate = now;
        if let Some(typed) = text_field(ui, "typed rate", &now.to_string(), 60.0, name) {
            match typed.parse() {
                Ok(r) => rate = r,
                Err(()) => self.say(format!("Type a frame rate from 1 to {}, such as 24 or 29.97.", Rate::FASTEST)),
            }
        }
        ui.label("fps");
        let common = egui::ComboBox::from_id_salt("rate").width(24.0).show_ui(ui, |ui| {
            for r in Rate::COMMON {
                ui.selectable_value(&mut rate, r, format!("{r} fps"));
            }
        });
        common.response.on_hover_text("Common frame rates");
        if rate != now {
            self.ask_rate(rate);
        }
    }

    /// Shows a number's effect while it's being changed, then makes it one undo step.
    pub(crate) fn settle(&mut self, r: &egui::Response, command: impl FnOnce() -> Command) {
        if r.changed() {
            self.try_out(command());
        }
        if settled(r) && self.trying.is_some() {
            self.commit();
        }
    }

    /// What's above the timeline: adding to it, the timeline's own tools, and playing it. Names
    /// give way to icons when the window is narrow.
    pub(crate) fn transport(&mut self, ui: &mut egui::Ui) {
        let narrow = ui.available_width() < NARROW;
        let (named, keyed) = if narrow { (Look::Icon, Look::Icon) } else { (Look::Named, Look::Keyed) };
        ui.spacing_mut().item_spacing.x = 4.0;
        self.action_button(ui, Action::NewCel, named, false);
        self.action_button(ui, Action::NewLayer, named, false);
        ui.separator();
        for (action, edit) in [(Action::MoveTool, Edit::Move), (Action::SplitTool, Edit::Split), (Action::StretchTool, Edit::Stretch)] {
            self.action_button(ui, action, keyed, self.edit == edit);
        }
        ui.separator();
        for a in [Action::Start, Action::PreviousFrame] {
            self.action_button(ui, a, Look::Icon, false);
        }
        let c = colors(ui);
        let (icon, name) = if self.playing.is_some() { (icons::PAUSE, "Pause") } else { (icons::PLAY, "Play") };
        let play = egui::Button::new(filled(icon, 15.0).color(c.on_accent)).fill(c.accent).min_size(egui::vec2(38.0, 26.0));
        let r = ui.add(play);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        if tip(r, name, &keys_of(ui, entry_of(Action::Play)), "").clicked() {
            self.act(Action::Play, &ui.ctx().clone());
        }
        for a in [Action::NextFrame, Action::End] {
            self.action_button(ui, a, Look::Icon, false);
        }
        let looping = self.is_on(LOOP);
        if tip(icon_button(ui, icons::REPEAT, "Loop", true, looping), "Loop", "", "Start again from the beginning at the end.").clicked() {
            self.set(LOOP, settings::Value::Toggle(!looping));
        }
        let level = self.recording_level();
        let (icon, name) = if level.is_some() { (filled(icons::STOP, 16.0), "Stop Recording") } else { (RichText::new(icons::of(Action::Record)), "Record") };
        let r = icon_button(ui, if level.is_some() { icon.color(c.playhead) } else { icon }, name, true, false);
        if tip(r, name, &keys_of(ui, entry_of(Action::Record)), crate::help::about(Action::Record)).clicked() {
            self.act(Action::Record, &ui.ctx().clone());
        }
        if let Some(level) = level {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(60.0, 8.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 2, c.sunken);
            let full = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * level.clamp(0.0, 1.0).sqrt(), rect.height()));
            ui.painter().rect_filled(full, 2, if level > 0.98 { c.playhead } else { c.wave });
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
        "Turn" => p.turn = v,
        _ => p.skew = v.clamp(-89.0, 89.0),
    }
    p
}

pub(crate) fn color_button(ui: &mut egui::Ui, color: &mut Color) -> egui::Response {
    let Color([r, g, b, a]) = *color;
    let mut rgb = [r, g, b];
    let response = ui.color_edit_button_srgb(&mut rgb);
    *color = Color([rgb[0], rgb[1], rgb[2], a]);
    response
}
