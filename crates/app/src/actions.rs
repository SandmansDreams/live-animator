//! Everything the user can do from a menu or the keyboard, in one list.

use crate::app::{App, Tool};
use crate::dialogs::{Dialog, Then};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use engine::settings::HOLD;
use engine::{Command, Kind};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    New,
    Open,
    Save,
    SaveAs,
    Settings,
    Quit,
    Undo,
    Redo,
    Delete,
    SelectAll,
    NewCel,
    DuplicateCel,
    Group,
    Ungroup,
    NewLayer,
    DeleteLayer,
    HideLayer,
    Play,
    PreviousFrame,
    NextFrame,
    PreviousItem,
    NextItem,
    Start,
    End,
    FullScreen,
    ZoomIn,
    ZoomOut,
    Fit,
    SelectTool,
    SquareTool,
}

pub struct Entry {
    pub action: Action,
    pub menu: &'static str,
    pub name: &'static str,
    pub keys: &'static [KeyboardShortcut],
    /// Draws a line above it in the menu.
    pub gap: bool,
}

const fn key(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::NONE, k)
}
const fn cmd(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND, k)
}
const fn cmd_shift(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), k)
}
const fn alt(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::ALT, k)
}
const fn entry(action: Action, menu: &'static str, name: &'static str, keys: &'static [KeyboardShortcut], gap: bool) -> Entry {
    Entry { action, menu, name, keys, gap }
}

pub const MENUS: [&str; 5] = ["File", "Edit", "Timeline", "Playback", "View"];

/// Where keys overlap, those with more modifiers come first.
pub const ALL: &[Entry] = &[
    entry(Action::New, "File", "New", &[cmd(Key::N)], false),
    entry(Action::Open, "File", "Open…", &[cmd(Key::O)], false),
    entry(Action::SaveAs, "File", "Save As…", &[cmd_shift(Key::S)], true),
    entry(Action::Save, "File", "Save", &[cmd(Key::S)], false),
    entry(Action::Settings, "File", "Settings…", &[cmd(Key::Comma)], true),
    entry(Action::Quit, "File", "Quit", &[cmd(Key::Q)], true),
    entry(Action::Redo, "Edit", "Redo", &[cmd_shift(Key::Z)], false),
    entry(Action::Undo, "Edit", "Undo", &[cmd(Key::Z)], false),
    entry(Action::Delete, "Edit", "Delete", &[key(Key::Backspace), key(Key::Delete)], true),
    entry(Action::SelectAll, "Edit", "Select All", &[cmd(Key::A)], false),
    entry(Action::NewCel, "Timeline", "New Cel", &[key(Key::N)], false),
    entry(Action::DuplicateCel, "Timeline", "Duplicate Cel", &[key(Key::D)], false),
    entry(Action::Ungroup, "Timeline", "Ungroup", &[cmd_shift(Key::G)], true),
    entry(Action::Group, "Timeline", "Group", &[cmd(Key::G)], false),
    entry(Action::NewLayer, "Timeline", "New Layer", &[cmd(Key::L)], true),
    entry(Action::HideLayer, "Timeline", "Hide or Show Layer", &[key(Key::H)], false),
    entry(Action::DeleteLayer, "Timeline", "Delete Layer", &[], false),
    entry(Action::Play, "Playback", "Play or Pause", &[key(Key::Space)], false),
    entry(Action::PreviousItem, "Playback", "Previous Cel", &[alt(Key::ArrowLeft)], true),
    entry(Action::NextItem, "Playback", "Next Cel", &[alt(Key::ArrowRight)], false),
    entry(Action::PreviousFrame, "Playback", "Previous Frame", &[key(Key::ArrowLeft), key(Key::Comma)], false),
    entry(Action::NextFrame, "Playback", "Next Frame", &[key(Key::ArrowRight), key(Key::Period)], false),
    entry(Action::Start, "Playback", "Go to Start", &[key(Key::Home)], true),
    entry(Action::End, "Playback", "Go to End", &[key(Key::End)], false),
    entry(Action::FullScreen, "View", "Full Screen", &[key(Key::F)], false),
    entry(Action::ZoomIn, "View", "Zoom Timeline In", &[cmd(Key::Equals), cmd(Key::Plus)], true),
    entry(Action::ZoomOut, "View", "Zoom Timeline Out", &[cmd(Key::Minus)], false),
    entry(Action::Fit, "View", "Fit Timeline", &[cmd(Key::Num0)], false),
    entry(Action::SelectTool, "", "Select", &[key(Key::V)], false),
    entry(Action::SquareTool, "", "Square", &[key(Key::P)], false),
];

impl App {
    /// Runs any action whose keys were pressed. Not while typing or with a dialog open.
    pub(crate) fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.text_edit_focused() || self.dialog.is_some() {
            return;
        }
        let pressed = ctx.input_mut(|i| ALL.iter().find(|e| e.keys.iter().any(|k| i.consume_shortcut(k))));
        if let Some(e) = pressed
            && self.can(e.action)
        {
            self.act(e.action, ctx);
        }
    }

    /// The name to show, which can say what it applies to.
    pub(crate) fn action_name(&self, e: &Entry) -> String {
        let more = match e.action {
            Action::Undo => self.editor.can_undo(),
            Action::Redo => self.editor.can_redo(),
            _ => None,
        };
        more.map_or_else(|| e.name.to_owned(), |m| format!("{} {m}", e.name))
    }

    pub fn can(&self, action: Action) -> bool {
        let layers = &self.editor.project().main.layers;
        match action {
            Action::Undo => self.editor.can_undo().is_some(),
            Action::Redo => self.editor.can_redo().is_some(),
            Action::Delete => !self.selection.is_empty(),
            Action::Group => self.selection.len() > 1,
            Action::Ungroup => {
                let main = &self.editor.project().main;
                self.selection.iter().any(|id| main.item(*id).is_some_and(|(_, i)| matches!(i.kind, Kind::Group(_))))
            }
            Action::DeleteLayer => layers.len() > 1,
            _ => true,
        }
    }

    pub fn act(&mut self, action: Action, ctx: &egui::Context) {
        // Whatever is being dragged is dropped where it is.
        self.commit();
        match action {
            Action::New => self.unless_unsaved(Then::New, ctx),
            Action::Open => self.unless_unsaved(Then::Open, ctx),
            Action::Quit => self.unless_unsaved(Then::Quit, ctx),
            Action::Save => {
                self.save(false);
            }
            Action::SaveAs => {
                self.save(true);
            }
            Action::Settings => self.dialog = Some(Dialog::Settings),
            Action::Undo => {
                if self.editor.undo() {
                    self.changed();
                }
            }
            Action::Redo => {
                if self.editor.redo() {
                    self.changed();
                }
            }
            Action::Delete => {
                let items = std::mem::take(&mut self.selection);
                self.run(&Command::DeleteItems(items));
            }
            Action::SelectAll => {
                self.selection = self.editor.project().main.layers.iter().flat_map(|l| l.items.iter().map(|i| i.id)).collect();
            }
            Action::NewCel | Action::DuplicateCel => {
                let (layer, frame, hold) = (self.layer, self.frame(), self.setting(HOLD));
                self.stop();
                self.run(&Command::NewCel { layer, frame, hold, copy: action == Action::DuplicateCel });
            }
            Action::Group => self.run(&Command::Group(self.selection.clone())),
            Action::Ungroup => self.run(&Command::Ungroup(self.selection.clone())),
            Action::NewLayer => {
                self.run(&Command::AddLayer { above: Some(self.layer) });
                // The new layer took the place of the one it went above.
                let layers = &self.editor.project().main.layers;
                if let Some(n) = layers.iter().position(|l| l.id == self.layer)
                    && let Some(new) = n.checked_sub(1).and_then(|n| layers.get(n))
                {
                    self.layer = new.id;
                }
            }
            Action::DeleteLayer => self.run(&Command::DeleteLayer(self.layer)),
            Action::HideLayer => {
                if let Some(l) = self.editor.project().main.layer(self.layer) {
                    self.run(&Command::HideLayer { layer: l.id, hidden: !l.hidden });
                }
            }
            Action::Play => {
                if self.playing.is_some() {
                    self.stop();
                } else {
                    self.play(Instant::now());
                }
            }
            Action::PreviousFrame => self.go_to(self.frame() - 1),
            Action::NextFrame => self.go_to(self.frame() + 1),
            Action::PreviousItem => self.go_to(self.neighbor(false)),
            Action::NextItem => self.go_to(self.neighbor(true)),
            Action::Start => self.go_to(0),
            Action::End => self.go_to(self.last_frame()),
            Action::FullScreen => self.set_full_screen(!self.full_screen, ctx),
            Action::ZoomIn => self.view.zoom(1.4, None),
            Action::ZoomOut => self.view.zoom(1.0 / 1.4, None),
            Action::Fit => self.view.fit = true,
            Action::SelectTool => self.tool = Tool::Select,
            Action::SquareTool => self.tool = Tool::Square,
        }
    }
}
