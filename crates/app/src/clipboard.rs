//! Cutting, copying and pasting shapes and items.

use crate::app::{App, Tool};
use eframe::egui;
use engine::{Change, Command, CopiedItem, Item, Shape};

pub enum Copied {
    Shapes(Vec<Shape>),
    Items(Vec<CopiedItem>),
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
        if self.on_several_layers() {
            return;
        }
        let copied = if let Some(p) = &self.picked {
            // Out of the group that's open, but still in their own.
            let depth = self.opened().len();
            let out = |s: Shape| Shape { groups: s.groups[depth.min(s.groups.len())..].to_vec(), ..s };
            Copied::Shapes(p.moved().map(|s| out(s.transformed(&self.drawing_lies(p.layer)))).collect())
        } else {
            let timeline = self.timeline();
            let picked: Vec<(usize, Item)> = timeline.find_all(&self.along_with(&self.selection)).into_iter().map(|(n, i)| (n, i.clone())).collect();
            let top = picked.iter().map(|(n, _)| *n).min();
            // From the start of a frame, so clips between frames keep their place.
            let rate = self.project().rate;
            let start = picked.iter().map(|(_, i)| rate.frames(rate.frame_at(i.start))).min();
            let (Some(top), Some(start)) = (top, start) else { return };
            let copy = |(n, i): (usize, Item)| CopiedItem { down: n - top, guide: timeline.layers[n].guide, item: Item { start: i.start - start, ..i } };
            Copied::Items(picked.into_iter().map(copy).collect())
        };
        self.copied = Some(copied);
        ctx.copy_text(MARK.to_owned());
    }

    pub(crate) fn cut(&mut self, ctx: &egui::Context) {
        if !self.on_several_layers() {
            self.copy(ctx);
            self.delete_selected();
        }
    }

    pub(crate) fn paste(&mut self) {
        let (layer, frame) = (self.layer, self.frame());
        match &self.copied {
            Some(Copied::Shapes(shapes)) => {
                let into = self.drawing_from(layer);
                let shapes: Vec<Shape> = shapes.iter().map(|s| s.transformed(&into)).collect();
                let shapes = engine::groups::copies(&shapes, self.opened());
                let command = Command::Draw { layer, frame, hold: self.setting(engine::settings::HOLD), shapes };
                self.picked = None;
                if let Some(done) = self.run_for(&command)
                    && let Some(now) = self.drawing_on(layer)
                {
                    self.tool = Tool::Select;
                    self.pick(layer, now, done.shapes);
                }
            }
            Some(Copied::Items(items)) => {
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
            // The frames stay, as in Flash. Taking them off the timeline is up to Remove from Timeline.
            if self.selected().all(|i| !i.cels().is_empty() && i.cels().iter().all(|c| c.drawing.is_empty())) {
                return self.say("That's empty already. Press J to take a frame away, or choose Remove from Timeline in the Edit menu.");
            }
            self.run(&Command::Empty(self.selection.clone()));
        }
    }
}
