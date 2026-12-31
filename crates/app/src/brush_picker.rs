//! Choosing, saving and importing pixel brushes, in the panel of the pixel brush.
//!
//! Choosing a brush sets the pixel brush's settings, so everything about it can be changed from there.
//! The saved brush only changes when that's asked for.

use crate::app::{App, Tool};
use crate::dialogs::Dialog;
use crate::icons;
use crate::parts::{button, icon_button, icon_font, section, strong};
use crate::scenes::text_field;
use crate::theme::colors;
use brushes::{Brush, Library, MINE, sample_stroke, store};
use eframe::egui::{self, Align2, Color32, ColorImage, Rect, RichText, Role, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, WidgetInfo, pos2, vec2};
use engine::PixelTip;
use engine::settings::{self, *};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// What's left after choosing the brush and its size: everything about how it's stamped.
const DETAILS: &[&str] = &[
    PIXEL_FLOW, PIXEL_SPACING, PIXEL_SCATTER, PIXEL_COUNT, PIXEL_ANGLE, PIXEL_ROUND, PIXEL_FOLLOW,
    PIXEL_TURNS, PIXEL_SIZES, PIXEL_OPACITIES, PIXEL_PAPER, PIXEL_PAPER_SIZE,
];
/// The size of a stroke in the list.
const STROKE: egui::Vec2 = vec2(116.0, 30.0);
const ROW: f32 = 36.0;

/// What came out of some files.
struct Read {
    brushes: Vec<Brush>,
    notes: Vec<String>,
    failed: Vec<String>,
}

pub struct BrushPicker {
    library: Library,
    /// What's wrong with the brushes, until it's been said.
    problem: Option<String>,
    /// What strokes look like, by brush.
    strokes: HashMap<String, TextureHandle>,
    /// The same for the chosen brush with its settings as they are now, and what those were.
    now: Option<(String, Values, TextureHandle)>,
    reading: Vec<Receiver<Read>>,
    /// Sets that are folded away in the list.
    folded: HashSet<String>,
    /// The list was just opened, so it has to show where the chosen brush is.
    opened: bool,
}

impl BrushPicker {
    pub fn open(folder: &Path) -> BrushPicker {
        let (library, problem) = Library::open(folder);
        BrushPicker { library, problem, strokes: HashMap::new(), now: None, reading: Vec::new(), folded: HashSet::new(), opened: false }
    }
    pub fn is_reading(&self) -> bool {
        !self.reading.is_empty()
    }
}

/// A stroke as a white picture, to be colored when it's shown.
fn drawn(ui: &Ui, tip: PixelTip) -> TextureHandle {
    let size = (STROKE * ui.ctx().pixels_per_point()).round();
    let size = (size.x as u32, size.y as u32);
    let pixels = sample_stroke(tip, size).into_iter().map(Color32::from_white_alpha).collect();
    ui.ctx().load_texture("brush", ColorImage::new([size.0 as usize, size.1 as usize], pixels), TextureOptions::LINEAR)
}

enum Row {
    Set(String),
    Brush(Brush),
}

impl App {
    /// The settings of the pixel brush as they are now.
    fn brush_values(&self) -> Values {
        OF_A_BRUSH.iter().map(|key| ((*key).to_owned(), settings::get(key, &self.project().settings, &self.user))).collect()
    }
    /// The pixel brush, ready to paint with at the stage's own size.
    pub(crate) fn brush_now(&mut self) -> PixelTip {
        let how = self.brush_values();
        let id = self.picker.library.chosen().id.clone();
        self.picker.library.tip(&id, &how)
    }
    /// The name of the pixel brush.
    pub fn brush_name(&self) -> &str {
        &self.picker.library.chosen().name
    }

    fn said(&mut self, done: Result<(), String>) {
        if let Err(why) = done {
            self.say(why);
        }
    }

    pub(crate) fn choose_brush(&mut self, id: &str) {
        let Some(brush) = self.picker.library.find(id).cloned() else { return };
        let done = self.picker.library.choose(id);
        self.said(done);
        for (key, v) in brush.values() {
            if settings::get(key, &self.project().settings, &self.user) != v {
                self.set_here(key, v);
            }
        }
    }

    pub(crate) fn delete_brushes(&mut self, ids: &[String]) {
        let chosen = ids.contains(&self.picker.library.chosen().id);
        let done = self.picker.library.delete(ids);
        self.said(done);
        self.picker.strokes.retain(|id, _| !ids.contains(id));
        if chosen {
            let next = self.picker.library.chosen().id.clone();
            self.choose_brush(&next);
        }
    }

    // ----- importing --------------------------------------------------------------------------------

    /// Reads brushes from files in the background.
    pub(crate) fn import_brushes(&mut self, paths: Vec<PathBuf>) {
        let (send, done) = channel();
        let (folder, wake) = (self.picker.library.folder().to_owned(), self.sources.wake.clone());
        std::thread::spawn(move || {
            let mut all = Read { brushes: Vec::new(), notes: Vec::new(), failed: Vec::new() };
            for path in paths {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                match brushes::read(&path).and_then(|f| Ok((store(&folder, f.brushes)?, f.notes))) {
                    Ok((brushes, notes)) => {
                        all.brushes.extend(brushes);
                        all.notes.extend(notes.into_iter().map(|n| format!("{name}: {n}")));
                    }
                    Err(why) => all.failed.push(format!("{name}: {why}")),
                }
            }
            let _ = send.send(all);
            wake();
        });
        self.picker.reading.push(done);
    }

    pub(crate) fn poll_brushes(&mut self) {
        if let Some(why) = self.picker.problem.take() {
            crate::log::add(&why);
            self.say("Your saved brushes couldn't be read. The log says where they are.");
        }
        // Not in the middle of a stroke, which this would change.
        if self.drawing_now() || self.drag.is_some() {
            return;
        }
        let mut read = Vec::new();
        self.picker.reading.retain(|r| match r.try_recv() {
            Ok(all) => {
                read.push(all);
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => false,
        });
        for all in read {
            let count = all.brushes.len();
            if count > 0 {
                let done = self.picker.library.add(all.brushes);
                self.said(done);
                let first = self.picker.library.chosen().id.clone();
                self.choose_brush(&first);
                self.tool = Tool::PixelBrush;
                self.say(if count == 1 { "Added a brush. It's ready to paint with.".to_owned() } else { format!("Added {count} brushes. The first is ready to paint with.") });
            }
            if !all.failed.is_empty() {
                self.dialog = Some(Dialog::Problem(format!("Some brushes couldn't be imported.\n\n{}", all.failed.join("\n"))));
            } else if !all.notes.is_empty() {
                self.dialog = Some(Dialog::Notes { heading: "The brushes are here".into(), about: "This is what's different about them:".into(), notes: all.notes });
            }
        }
    }

    // ----- the panel --------------------------------------------------------------------------------

    /// Shows the brush, and opens the list of them.
    pub(crate) fn brush_button(&mut self, ui: &mut Ui) {
        let (how, id) = (self.brush_values(), self.picker.library.chosen().id.clone());
        if self.picker.now.as_ref().is_none_or(|(i, h, _)| *i != id || *h != how) {
            let tip = self.picker.library.tip(&id, &how);
            self.picker.now = Some((id.clone(), how.clone(), drawn(ui, tip)));
        }
        let c = colors(ui);
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
        let name = self.brush_name().to_owned();
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Brush: {name}")));
        let v = ui.visuals().widgets.style(&r);
        ui.painter().rect(rect, 6, v.weak_bg_fill, v.bg_stroke, StrokeKind::Inside);
        if let Some((_, _, stroke)) = &self.picker.now {
            paint_stroke(ui, stroke, rect.left_center() + vec2(8.0, 0.0), c.text);
        }
        name_in(ui, rect.with_min_x(rect.left() + STROKE.x + 16.0).with_max_x(rect.right() - 22.0), &name, c.text);
        ui.painter().text(rect.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, icons::CARET_DOWN, icon_font(12.0), c.faint_text);
        self.picker.opened |= r.clicked();
        let r = r.on_hover_text("Choose another brush");
        egui::Popup::from_toggle_button_response(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| self.brush_list(ui));

        let brush = self.picker.library.chosen().clone();
        let changed = brush.values().any(|(key, v)| how.get(key) != Some(&v));
        ui.horizontal(|ui| {
            let small = |ui: &mut Ui, name: &str, about: &str| ui.add_enabled(changed, egui::Button::new(name)).on_hover_text(about).clicked();
            if small(ui, "Reset", "Go back to how this brush was saved.") {
                self.choose_brush(&brush.id);
            }
            if !brush.is_starter() && small(ui, "Update", "Keep these settings in this brush.") {
                let done = self.picker.library.change(&brush.id, |b| b.how.clone_from(&how));
                self.said(done);
                self.picker.strokes.remove(&brush.id);
            }
            if ui.button("Save as New").on_hover_text("Keep the brush as it is now in a list of your own.").clicked() {
                let taken: HashSet<&str> = self.picker.library.all().map(|b| b.name.as_str()).collect();
                let base = brush.name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
                let name = (2..).map(|n| format!("{base} {n}")).find(|n| !taken.contains(n.as_str())).unwrap_or_default();
                let done = self.picker.library.save_as(&name, &brush.id, how.clone()).map(|_| ());
                let kept = done.is_ok();
                self.said(done);
                if kept {
                    self.say(format!("Saved as {name}. You can rename it in the list of brushes."));
                }
            }
        });
        ui.add_space(2.0);
    }

    /// What a setting is in the chosen brush, if brushes have it.
    pub(crate) fn of_the_brush(&self, key: &str) -> Option<Value> {
        self.picker.library.chosen().values().find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    /// The rest of its settings.
    pub(crate) fn brush_details(&mut self, ui: &mut Ui) {
        section(ui, icons::BRUSH_TIP, "Brush details", false, |ui| self.options(ui, "brush details", DETAILS));
    }

    fn brush_list(&mut self, ui: &mut Ui) {
        ui.set_width(286.0);
        let mut rows = Vec::new();
        for b in self.picker.library.all() {
            if !rows.iter().rev().find_map(|r| if let Row::Set(s) = r { Some(*s == b.set) } else { None }).unwrap_or(false) {
                rows.push(Row::Set(b.set.clone()));
            }
            if !self.picker.folded.contains(&b.set) {
                rows.push(Row::Brush(b.clone()));
            }
        }
        // The strokes of a big pack take a moment, so they come a few at a time.
        let mut fresh = 3;
        ui.spacing_mut().item_spacing.y = 2.0;
        let high = (ui.ctx().content_rect().height() * 0.5).clamp(160.0, 420.0);
        let mut list = egui::ScrollArea::vertical().max_height(high).auto_shrink([false, true]);
        if std::mem::take(&mut self.picker.opened) {
            let chosen = &self.picker.library.chosen().id;
            let at = rows.iter().position(|r| matches!(r, Row::Brush(b) if b.id == *chosen)).unwrap_or(0);
            list = list.vertical_scroll_offset((at as f32 * (ROW + 2.0) - high / 2.0).max(0.0));
        }
        list.show_rows(ui, ROW, rows.len(), |ui, range| {
            for row in rows.drain(range) {
                match row {
                    Row::Set(set) => self.set_row(ui, set),
                    Row::Brush(b) => self.brush_row(ui, &b, &mut fresh),
                }
            }
        });
        if fresh < 0 {
            ui.ctx().request_repaint();
        }
        ui.separator();
        let chosen = self.picker.library.chosen().clone();
        ui.horizontal(|ui| {
            if button(ui, icons::PLUS, "Import…").on_hover_text(crate::help::about(crate::actions::Action::ImportBrushes)).clicked() {
                ui.close();
                self.ask(crate::ask::Ask::Brushes);
            }
            if !chosen.is_starter() {
                let label = ui.label("Name").id;
                if let Some(name) = text_field(ui, ("brush name", &chosen.id), &chosen.name, 92.0, label).filter(|n| !n.trim().is_empty()) {
                    let done = self.picker.library.change(&chosen.id, |b| b.name = name.trim().to_owned());
                    self.said(done);
                }
                if icon_button(ui, icons::TRASH, "Delete Brush", true, false).on_hover_text("Delete this brush").clicked() {
                    ui.close();
                    self.dialog = Some(Dialog::DeleteBrushes { what: chosen.name.clone(), ids: vec![chosen.id.clone()] });
                }
            }
        });
    }

    fn set_row(&mut self, ui: &mut Ui, set: String) {
        let folded = self.picker.folded.contains(&set);
        let ids: Vec<String> = self.picker.library.all().filter(|b| b.set == set && !b.is_starter()).map(|b| b.id.clone()).collect();
        ui.allocate_ui(vec2(ui.available_width(), ROW), |ui| {
            ui.horizontal_centered(|ui| {
                let arrow = if folded { icons::CARET_RIGHT } else { icons::CARET_DOWN };
                let r = ui.add(egui::Button::new((RichText::new(arrow).size(12.0), strong(&set))).frame(false).truncate());
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, !folded, &set));
                if r.clicked() && !self.picker.folded.remove(&set) {
                    self.picker.folded.insert(set.clone());
                }
                if !ids.is_empty() && set != MINE {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(10.0);
                        if icon_button(ui, icons::TRASH, &format!("Delete {set}"), true, false).on_hover_text("Delete all of these brushes").clicked() {
                            ui.close();
                            let what = if ids.len() == 1 { set.clone() } else { format!("all {} brushes of {set}", ids.len()) };
                            self.dialog = Some(Dialog::DeleteBrushes { what, ids });
                        }
                    });
                }
            });
        });
    }

    fn brush_row(&mut self, ui: &mut Ui, b: &Brush, fresh: &mut i32) {
        let c = colors(ui);
        let chosen = self.picker.library.chosen().id == b.id;
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, ROW), Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, &b.name));
        let v = &ui.visuals().widgets;
        if chosen || r.hovered() {
            ui.painter().rect_filled(rect, 4, if chosen { v.inactive.weak_bg_fill } else { v.hovered.weak_bg_fill });
        }
        if chosen {
            ui.painter().rect_stroke(rect, 4, Stroke::new(1.0, c.accent), StrokeKind::Inside);
        }
        if !self.picker.strokes.contains_key(&b.id) {
            *fresh -= 1;
            if *fresh >= 0 {
                let tip = self.picker.library.tip(&b.id, &b.how);
                self.picker.strokes.insert(b.id.clone(), drawn(ui, tip));
            }
        }
        if let Some(stroke) = self.picker.strokes.get(&b.id) {
            paint_stroke(ui, stroke, rect.left_center() + vec2(6.0, 0.0), c.text);
        }
        name_in(ui, rect.with_min_x(rect.left() + STROKE.x + 14.0).with_max_x(rect.right() - 4.0), &b.name, c.text);
        if r.clicked() {
            self.choose_brush(&b.id);
            ui.close();
        }
    }
}

fn paint_stroke(ui: &Ui, stroke: &TextureHandle, left: egui::Pos2, color: Color32) {
    let place = Rect::from_min_size(left - vec2(0.0, STROKE.y / 2.0), STROKE);
    ui.painter().image(stroke.id(), place, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), color);
}

/// A name in the middle of a place, cut short if it has to be.
fn name_in(ui: &Ui, place: Rect, name: &str, color: Color32) {
    let text = egui::WidgetText::from(name).into_galley(ui, Some(egui::TextWrapMode::Truncate), place.width(), egui::TextStyle::Body);
    ui.painter().galley(pos2(place.left(), place.center().y - text.size().y / 2.0), text, color);
}
