//! Everything the user can do from a menu or the keyboard, in one list.

use crate::app::{App, Tool};
use crate::select::Picked;
use crate::dialogs::{Dialog, Then};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use engine::settings::{BRUSH, ERASER, HOLD, ONION, Value};
use engine::{Command, Id, Kind};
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
    Cut,
    Copy,
    Paste,
    Delete,
    SelectAll,
    MakeScene,
    OpenScene,
    LeaveScene,
    AddKey,
    DeleteKey,
    OnionSkin,
    FitStage,
    Smaller,
    Bigger,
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
    Tool(Tool),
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
const fn shift(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::SHIFT, k)
}
const fn alt(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::ALT, k)
}
const fn entry(action: Action, menu: &'static str, name: &'static str, keys: &'static [KeyboardShortcut], gap: bool) -> Entry {
    Entry { action, menu, name, keys, gap }
}

pub const MENUS: [&str; 7] = ["File", "Edit", "Tools", "Timeline", "Scene", "Playback", "View"];

pub const ALL: &[Entry] = &[
    entry(Action::New, "File", "New", &[cmd(Key::N)], false),
    entry(Action::Open, "File", "Open…", &[cmd(Key::O)], false),
    entry(Action::Save, "File", "Save", &[cmd(Key::S)], true),
    entry(Action::SaveAs, "File", "Save As…", &[cmd_shift(Key::S)], false),
    entry(Action::Settings, "File", "Settings…", &[cmd(Key::Comma)], true),
    entry(Action::Quit, "File", "Quit", &[cmd(Key::Q)], true),
    entry(Action::Undo, "Edit", "Undo", &[cmd(Key::Z)], false),
    entry(Action::Redo, "Edit", "Redo", &[cmd_shift(Key::Z)], false),
    entry(Action::Cut, "Edit", "Cut", &[cmd(Key::X)], true),
    entry(Action::Copy, "Edit", "Copy", &[cmd(Key::C)], false),
    entry(Action::Paste, "Edit", "Paste", &[cmd(Key::V)], false),
    entry(Action::Delete, "Edit", "Delete", &[key(Key::Backspace), key(Key::Delete)], false),
    entry(Action::SelectAll, "Edit", "Select All", &[cmd(Key::A)], false),
    entry(Action::Tool(Tool::Select), "Tools", "Select", &[key(Key::V)], false),
    entry(Action::Tool(Tool::Brush), "Tools", "Brush", &[key(Key::B)], true),
    entry(Action::Tool(Tool::Eraser), "Tools", "Eraser", &[key(Key::E)], false),
    entry(Action::Tool(Tool::Line), "Tools", "Line", &[key(Key::L)], false),
    entry(Action::Tool(Tool::Rectangle), "Tools", "Rectangle", &[key(Key::R)], false),
    entry(Action::Tool(Tool::Oval), "Tools", "Oval", &[key(Key::O)], false),
    entry(Action::Tool(Tool::Bucket), "Tools", "Bucket", &[key(Key::G)], false),
    entry(Action::Tool(Tool::Dropper), "Tools", "Eyedropper", &[key(Key::I)], false),
    entry(Action::Smaller, "Tools", "Smaller Brush", &[key(Key::OpenBracket)], true),
    entry(Action::Bigger, "Tools", "Bigger Brush", &[key(Key::CloseBracket)], false),
    entry(Action::MakeScene, "Scene", "Make Scene", &[key(Key::F8)], false),
    entry(Action::OpenScene, "Scene", "Edit Scene in Place", &[key(Key::Enter)], false),
    entry(Action::LeaveScene, "Scene", "Go Back Out", &[], false),
    entry(Action::AddKey, "Scene", "Add Keyframe", &[key(Key::K)], true),
    entry(Action::DeleteKey, "Scene", "Delete Keyframe", &[shift(Key::K)], false),
    entry(Action::NewCel, "Timeline", "New Cel", &[key(Key::N)], false),
    entry(Action::DuplicateCel, "Timeline", "Duplicate Cel", &[key(Key::D)], false),
    entry(Action::Group, "Timeline", "Group", &[cmd(Key::G)], true),
    entry(Action::Ungroup, "Timeline", "Ungroup", &[cmd_shift(Key::G)], false),
    entry(Action::NewLayer, "Timeline", "New Layer", &[cmd(Key::L)], true),
    entry(Action::HideLayer, "Timeline", "Hide or Show Layer", &[key(Key::H)], false),
    entry(Action::DeleteLayer, "Timeline", "Delete Layer", &[], false),
    entry(Action::Play, "Playback", "Play or Pause", &[key(Key::Space)], false),
    entry(Action::PreviousFrame, "Playback", "Previous Frame", &[key(Key::ArrowLeft), key(Key::Comma)], true),
    entry(Action::NextFrame, "Playback", "Next Frame", &[key(Key::ArrowRight), key(Key::Period)], false),
    entry(Action::PreviousItem, "Playback", "Previous Cel", &[alt(Key::ArrowLeft)], false),
    entry(Action::NextItem, "Playback", "Next Cel", &[alt(Key::ArrowRight)], false),
    entry(Action::Start, "Playback", "Go to Start", &[key(Key::Home)], true),
    entry(Action::End, "Playback", "Go to End", &[key(Key::End)], false),
    entry(Action::FullScreen, "View", "Full Screen", &[key(Key::F)], false),
    entry(Action::OnionSkin, "View", "Onion Skin", &[shift(Key::O)], true),
    entry(Action::FitStage, "View", "Fit Stage", &[cmd(Key::Num1)], false),
    entry(Action::ZoomIn, "View", "Zoom Timeline In", &[cmd(Key::Equals), cmd(Key::Plus)], true),
    entry(Action::ZoomOut, "View", "Zoom Timeline Out", &[cmd(Key::Minus)], false),
    entry(Action::Fit, "View", "Fit Timeline", &[cmd(Key::Num0)], false),
];

impl App {
    /// Runs any action whose keys were pressed. Not while typing or with a dialog open.
    pub(crate) fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.text_edit_focused() || self.dialog.is_some() || self.drawing_now() {
            return;
        }
        self.clipboard_events(ctx);
        // Shift+O also counts as O, so whatever needs the most keys gets the first look.
        let mut keys: Vec<(&KeyboardShortcut, &Entry)> = ALL.iter().flat_map(|e| e.keys.iter().map(move |k| (k, e))).collect();
        keys.sort_by_key(|(KeyboardShortcut { modifiers: m, .. }, _)| std::cmp::Reverse([m.alt, m.shift, m.command].into_iter().filter(|b| *b).count()));
        let pressed = ctx.input_mut(|i| keys.iter().find(|(k, _)| i.consume_shortcut(k)).map(|(_, e)| *e));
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
        let timeline = self.timeline();
        match action {
            Action::Undo => self.editor.can_undo().is_some(),
            Action::Redo => self.editor.can_redo().is_some(),
            Action::Delete | Action::Cut | Action::Copy | Action::MakeScene => !self.selection.is_empty() || self.picked.is_some(),
            Action::Paste => self.clip.is_some(),
            Action::OpenScene => self.selected_instance().is_some(),
            Action::LeaveScene => !self.inside.is_empty(),
            Action::AddKey => self.key_item().is_some(),
            Action::DeleteKey => self.selected_instance().is_some(),
            Action::Group => self.selection.len() > 1,
            Action::Ungroup => {
                self.selection.iter().any(|id| timeline.item(*id).is_some_and(|(_, i)| matches!(i.kind, Kind::Group(_))))
            }
            Action::DeleteLayer => timeline.layers.len() > 1,
            _ => true,
        }
    }

    pub fn act(&mut self, action: Action, ctx: &egui::Context) {
        // Whatever is being dragged is dropped where it is.
        self.commit();
        self.finish_merging();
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
            Action::Cut => self.cut(ctx),
            Action::Copy => self.copy(ctx),
            Action::Paste => self.paste(),
            Action::Delete => self.delete_selected(),
            Action::SelectAll => self.select_all(),
            Action::MakeScene => self.make_scene(),
            Action::OpenScene => {
                if let Some(id) = self.selected_instance() {
                    self.enter_in_place(id);
                }
            }
            Action::LeaveScene => self.leave_scene(),
            Action::AddKey => {
                if let Some(item) = self.key_item() {
                    self.stop();
                    self.run(&Command::AddKey { item, frame: self.frame() });
                }
            }
            Action::DeleteKey => {
                if let Some(item) = self.selected_instance() {
                    self.run(&Command::DeleteKey { item, frame: self.frame() });
                }
            }
            Action::OnionSkin => self.set(ONION, Value::Toggle(!self.is_on(ONION))),
            Action::FitStage => self.fit_stage(),
            Action::Smaller | Action::Bigger => {
                let key = if self.tool == Tool::Eraser { ERASER } else { BRUSH };
                let size = self.setting(key);
                // Small brushes change by a pixel, big ones by about a tenth.
                let step = (size / 10).max(1);
                let new = if action == Action::Bigger { size + step } else { size - step };
                self.set(key, Value::Number(new.clamp(1, 500)));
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
                let layers = &self.timeline().layers;
                if let Some(n) = layers.iter().position(|l| l.id == self.layer)
                    && let Some(new) = n.checked_sub(1).and_then(|n| layers.get(n))
                {
                    self.layer = new.id;
                }
            }
            Action::DeleteLayer => self.run(&Command::DeleteLayer(self.layer)),
            Action::HideLayer => {
                if let Some(hidden) = self.timeline().layer(self.layer).map(|l| l.hidden) {
                    self.run(&Command::HideLayer { layer: self.layer, hidden: !hidden });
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
            Action::Tool(tool) => self.tool = tool,
        }
    }

    /// The selected item, if it's one instance.
    pub(crate) fn selected_instance(&self) -> Option<Id> {
        let [one] = self.selection.as_slice() else { return None };
        self.timeline().item(*one)?.1.instance().map(|_| *one)
    }

    /// The item a new keyframe goes on: the selected one, or else the one showing on the current
    /// layer, or the last one before the playhead.
    fn key_item(&self) -> Option<Id> {
        if let [one] = self.selection.as_slice() {
            return Some(*one);
        }
        let layer = self.timeline().layer(self.layer)?;
        layer.items.iter().rfind(|i| i.start <= self.playhead).map(|i| i.id)
    }

    fn select_all(&mut self) {
        if !self.on_stage {
            self.picked = None;
            self.selection = self.timeline().layers.iter().flat_map(|l| l.items.iter().map(|i| i.id)).collect();
            return;
        }
        self.tool = Tool::Select;
        if let Some(d) = self.drawing_on(self.layer).filter(|d| !d.is_empty()) {
            let all = (0..d.shapes().len()).collect();
            self.pick(self.layer, d, all);
        } else {
            self.picked = None;
            let shown = self.timeline().layers.iter().filter(|l| !l.hidden).filter_map(|l| l.item_at(self.playhead));
            self.selection = shown.filter(|i| i.instance().is_some()).map(|i| i.id).collect();
        }
    }

    fn make_scene(&mut self) {
        let command = match self.picked.take() {
            Some(p) => {
                let Picked { layer, frame, from, shapes, .. } = p.put_down();
                Command::MakeSceneOf { layer, frame, from, shapes }
            }
            None => Command::MakeScene(self.selection.clone()),
        };
        if self.run_for(&command).is_some() {
            self.tool = Tool::Select;
            self.chosen = self.project().scenes.last().map(|s| s.id);
            // It may have needed a layer of its own.
            if let [one] = self.selection.as_slice()
                && let Some((n, _)) = self.timeline().item(*one)
            {
                self.layer = self.timeline().layers[n].id;
            }
        }
    }
}
