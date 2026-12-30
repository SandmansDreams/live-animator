//! Cutting, copying and pasting shapes and items.

use crate::app::{App, Tool};
use eframe::egui;
use engine::{Change, Command, Item, Shape};

pub enum Clip {
    Shapes(Vec<Shape>),
    /// Each with how many layers below the top one it was. Starts count from the first one.
    Items(Vec<(usize, Item)>),
}

/// Goes on the system's clipboard, which is how a paste is known to be meant for this.
const MARK: &str = "Artwork from Live Animator";

impl App {
    /// The system sends these instead of the keys that were pressed.
    pub(crate) fn clipboard_events(&mut self, ctx: &egui::Context) {
        for e in ctx.input(|i| i.events.clone()) {
            match e {
                egui::Event::Copy => self.copy(ctx),
                egui::Event::Cut => self.cut(ctx),
                egui::Event::Paste(text) if text == MARK => self.paste(),
                egui::Event::Paste(_) => self.say("Only artwork copied in Live Animator can be pasted for now."),
                _ => {}
            }
        }
    }

    pub(crate) fn copy(&mut self, ctx: &egui::Context) {
        self.finish_merging();
        let clip = if let Some(p) = &self.picked {
            Clip::Shapes(p.moved().collect())
        } else {
            let timeline = self.timeline();
            let picked: Vec<(usize, Item)> = self.selection.iter().filter_map(|id| timeline.item(*id)).map(|(n, i)| (n, i.clone())).collect();
            let top = picked.iter().map(|(n, _)| *n).min();
            let start = picked.iter().map(|(_, i)| i.start).min();
            let (Some(top), Some(start)) = (top, start) else { return };
            Clip::Items(picked.into_iter().map(|(n, i)| (n - top, Item { start: i.start - start, ..i })).collect())
        };
        self.clip = Some(clip);
        ctx.copy_text(MARK.to_owned());
    }

    pub(crate) fn cut(&mut self, ctx: &egui::Context) {
        self.copy(ctx);
        self.delete_selected();
    }

    pub(crate) fn paste(&mut self) {
        let (layer, frame) = (self.layer, self.frame());
        match &self.clip {
            Some(Clip::Shapes(shapes)) => {
                let command = Command::Draw { layer, frame, hold: self.setting(engine::settings::HOLD), shapes: shapes.clone() };
                self.picked = None;
                if let Some(done) = self.run_for(&command)
                    && let Some(now) = self.drawing_on(layer)
                {
                    self.tool = Tool::Select;
                    self.pick(layer, now, done.shapes);
                }
            }
            Some(Clip::Items(items)) => {
                let command = Command::Paste { layer, frame, items: items.clone() };
                self.run(&command);
            }
            None => self.say("There's nothing to paste yet."),
        }
    }

    pub(crate) fn delete_selected(&mut self) {
        if self.picked.is_some() {
            self.change_picked(Change::Delete);
        } else if !self.selection.is_empty() {
            let items = std::mem::take(&mut self.selection);
            self.run(&Command::DeleteItems(items));
        }
    }
}
