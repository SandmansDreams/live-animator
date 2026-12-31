//! Placing titles with the Text tool, and changing what they say and how they look.

use crate::app::{App, Tool};
use crate::panels::color_button;
use crate::select::Under;
use crate::parts::number;
use eframe::egui::{self, Ui};
use engine::title::{Align, Words, font_names};
use engine::palette::color_of;
use engine::{Command, Id, Item, Paint, Title};
use geom::Vec2;
use std::sync::OnceLock;

/// A new title is this much of the stage's height.
const SIZE: f32 = 1.0 / 9.0;

impl App {
    /// A click with the Text tool changes the title there, or adds one.
    pub(crate) fn press_text(&mut self, at: Vec2, reach: f32) {
        if let Some(Under::Item(id)) = self.under(at, reach)
            && self.timeline().item(id).is_some_and(|(_, i)| i.title().is_some())
        {
            return self.edit_title(id);
        }
        let words = Words { paint: self.fill.clone(), ..Words::new("Title", (self.project().stage.1 as f32 * SIZE).round().max(8.0)) };
        let done = self.run_for(&Command::PlaceTitle { layer: self.layer, frame: self.frame(), at, words });
        if let Some(id) = done.and_then(|d| d.items.first().copied()) {
            self.edit_title(id);
        }
    }

    /// Selects a title and puts the cursor in its text.
    pub(crate) fn edit_title(&mut self, id: Id) {
        self.stop();
        self.picked = None;
        self.selection = vec![id];
        self.follow_selected_layer();
        self.tool = Tool::Select;
        self.type_title = true;
    }

    pub(crate) fn selected_title(&self) -> Option<(&Item, &Title)> {
        let [one] = self.selection.as_slice() else { return None };
        let (_, item) = self.timeline().item(*one)?;
        Some((item, item.title()?))
    }

    pub(crate) fn title_properties(&mut self, ui: &mut Ui, item: &Item, title: &Title) {
        static FONTS: OnceLock<Vec<String>> = OnceLock::new();
        let id = item.id;
        let words = &title.words;
        let mut text = words.text.clone();
        let name = ui.label("Text").id;
        let field = egui::TextEdit::multiline(&mut text).id_salt(("title", id)).desired_rows(2).desired_width(f32::INFINITY).char_limit(Words::LONGEST);
        let mut shown = field.show(ui);
        let r = shown.response.response.labelled_by(name);
        // Letting go of the mouse somewhere else would take the cursor away again.
        let clicking = ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        if !clicking && std::mem::take(&mut self.type_title) {
            r.request_focus();
            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
            shown.state.cursor.set_char_range(Some(all));
            shown.state.store(ui.ctx(), r.id);
        }
        self.settle(&r, || Command::SetTitle { item: id, words: Words { text, ..words.clone() } });
        crate::parts::grid("title").show(ui, |ui| {
            let name = ui.label("Font").id;
            let usual = "Usual";
            let shown = if words.font.is_empty() { usual } else { &words.font };
            let mut font = words.font.clone();
            egui::ComboBox::from_id_salt("font")
                .width(150.0)
                .truncate()
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut font, String::new(), usual);
                    for f in FONTS.get_or_init(font_names) {
                        ui.selectable_value(&mut font, f.clone(), f);
                    }
                })
                .response
                .labelled_by(name);
            if font != words.font {
                self.run(&Command::SetTitle { item: id, words: Words { font, ..words.clone() } });
            }
            ui.end_row();
            let name = ui.label("Text size").id;
            let mut size = words.size;
            let r = number(ui, &mut size, name, |d| d.range(Words::SIZES).speed(0.5).max_decimals(1).suffix(" px"));
            self.settle(&r, || Command::SetTitle { item: id, words: Words { size, ..words.clone() } });
            ui.end_row();
            let name = ui.label("Text color").on_hover_text("Or click a swatch").id;
            let mut color = color_of(&self.project().palette, &words.paint);
            if color_button(ui, &mut color).labelled_by(name).changed() {
                self.try_out(Command::SetTitle { item: id, words: Words { paint: Paint::Color(color), ..words.clone() } });
            }
            ui.end_row();
            let mut new = words.clone();
            ui.label("Style");
            ui.horizontal(|ui| {
                ui.toggle_value(&mut new.bold, "Bold");
                ui.toggle_value(&mut new.italic, "Italic");
            });
            ui.end_row();
            ui.label("Align").on_hover_text("Which side of the lines stays in place");
            ui.horizontal(|ui| {
                for (align, name) in Align::ALL {
                    ui.selectable_value(&mut new.align, align, name);
                }
            });
            ui.end_row();
            if new != *words {
                self.run(&Command::SetTitle { item: id, words: new });
            }
        });
    }
}
