//! Everything the user can do from a menu or the keyboard, in one list.

use crate::app::{App, Tool};
use crate::select::Picked;
use crate::menus::{can_start, tweened};
use crate::dialogs::{Dialog, Then};
use crate::timeline::Edit;
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use engine::settings::{BRUSH, ERASER, HOLD, LINE, ONION, PIXEL_SIZE, SCENES, Value};
use engine::{Change, Command, Id, Item, Layer, Masking};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    New,
    Open,
    Save,
    SaveAs,
    Import,
    ImportBrushes,
    Export,
    Settings,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    SelectAll,
    Rename,
    MakeScene,
    LinesToFills,
    SelectColor,
    TieColor,
    OpenScene,
    LeaveScene,
    Tween,
    TweenWhole,
    RemoveTween,
    EditShapes,
    AddKey,
    DeleteKey,
    OnionSkin,
    ScenesPanel,
    FitStage,
    Smaller,
    Bigger,
    NewCel,
    DuplicateCel,
    Extend,
    ExtendTo,
    RemoveFrame,
    RemoveItems,
    Group,
    Ungroup,
    MoveTool,
    SplitTool,
    StretchTool,
    SplitHere,
    Link,
    Unlink,
    BreakApart,
    Crossfade,
    NewLayer,
    NewGuide,
    NewMask,
    DeleteLayer,
    HideLayer,
    LockLayer,
    GuideLayer,
    MaskLayer,
    MaskedLayer,
    Play,
    Preview,
    Record,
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
    Shortcuts,
    ShowLog,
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

pub const MENUS: [&str; 9] = ["File", "Edit", "Tools", "Timeline", "Animate", "Scene", "Playback", "View", "Help"];

pub const ALL: &[Entry] = &[
    entry(Action::New, "File", "New", &[cmd(Key::N)], false),
    entry(Action::Open, "File", "Open…", &[cmd(Key::O)], false),
    entry(Action::Save, "File", "Save", &[cmd(Key::S)], true),
    entry(Action::SaveAs, "File", "Save As…", &[cmd_shift(Key::S)], false),
    entry(Action::Import, "File", "Import…", &[cmd(Key::I)], true),
    entry(Action::ImportBrushes, "File", "Import Brushes…", &[], false),
    entry(Action::Export, "File", "Export…", &[cmd(Key::E)], false),
    entry(Action::Settings, "File", "Settings…", &[cmd(Key::Comma)], true),
    entry(Action::Quit, "File", "Quit", &[cmd(Key::Q)], true),
    entry(Action::Undo, "Edit", "Undo", &[cmd(Key::Z)], false),
    entry(Action::Redo, "Edit", "Redo", &[cmd_shift(Key::Z)], false),
    entry(Action::Cut, "Edit", "Cut", &[cmd(Key::X)], true),
    entry(Action::Copy, "Edit", "Copy", &[cmd(Key::C)], false),
    entry(Action::Paste, "Edit", "Paste", &[cmd(Key::V)], false),
    entry(Action::Delete, "Edit", "Delete", &[key(Key::Backspace), key(Key::Delete)], false),
    entry(Action::RemoveItems, "Edit", "Remove from Timeline", &[shift(Key::Backspace)], false),
    entry(Action::SelectAll, "Edit", "Select All", &[cmd(Key::A)], false),
    entry(Action::Group, "Edit", "Group", &[cmd(Key::G)], true),
    entry(Action::Ungroup, "Edit", "Ungroup", &[cmd_shift(Key::G)], false),
    entry(Action::SelectColor, "Edit", "Select Same Color", &[], true),
    entry(Action::TieColor, "Edit", "Tie Color to Swatch", &[], false),
    entry(Action::LinesToFills, "Edit", "Convert Lines to Fills", &[], false),
    entry(Action::Rename, "Edit", "Rename", &[key(Key::F2)], true),
    entry(Action::Tool(Tool::Select), "Tools", "Select", &[key(Key::V)], false),
    entry(Action::Tool(Tool::Lasso), "Tools", "Lasso", &[key(Key::W)], false),
    entry(Action::Tool(Tool::Points), "Tools", "Points", &[key(Key::Q)], false),
    entry(Action::Tool(Tool::Brush), "Tools", "Brush", &[key(Key::B)], true),
    entry(Action::Tool(Tool::PixelBrush), "Tools", "Pixel Brush", &[key(Key::P)], false),
    entry(Action::Tool(Tool::Eraser), "Tools", "Eraser", &[key(Key::E)], false),
    entry(Action::Tool(Tool::Line), "Tools", "Line", &[key(Key::L)], false),
    entry(Action::Tool(Tool::Rectangle), "Tools", "Rectangle", &[key(Key::R)], false),
    entry(Action::Tool(Tool::Oval), "Tools", "Oval", &[key(Key::O)], false),
    entry(Action::Tool(Tool::Bucket), "Tools", "Bucket", &[key(Key::G)], false),
    entry(Action::Tool(Tool::Gradient), "Tools", "Gradient", &[key(Key::U)], false),
    entry(Action::Tool(Tool::Dropper), "Tools", "Eyedropper", &[key(Key::I)], false),
    entry(Action::Tool(Tool::Text), "Tools", "Text", &[key(Key::T)], false),
    entry(Action::Smaller, "Tools", "Smaller Brush", &[key(Key::OpenBracket)], true),
    entry(Action::Bigger, "Tools", "Bigger Brush", &[key(Key::CloseBracket)], false),
    entry(Action::MakeScene, "Scene", "Make Scene", &[key(Key::F8)], false),
    entry(Action::OpenScene, "Scene", "Edit Scene in Place", &[key(Key::Enter)], false),
    entry(Action::LeaveScene, "Scene", "Go Back Out", &[], false),
    entry(Action::Tween, "Animate", "Create Motion Tween", &[key(Key::M)], false),
    entry(Action::TweenWhole, "Animate", "Tween Whole Drawing", &[], false),
    entry(Action::RemoveTween, "Animate", "Remove Tween", &[shift(Key::M)], false),
    entry(Action::AddKey, "Animate", "Add Keyframe", &[key(Key::K)], true),
    entry(Action::DeleteKey, "Animate", "Delete Keyframe", &[shift(Key::K)], false),
    entry(Action::EditShapes, "Animate", "Edit Shapes", &[], true),
    // The F keys are for hands that know Flash.
    entry(Action::NewCel, "Timeline", "New Cel", &[key(Key::N), key(Key::F7)], false),
    entry(Action::DuplicateCel, "Timeline", "Duplicate Cel", &[key(Key::D), key(Key::F6)], false),
    entry(Action::Extend, "Timeline", "Extend by One Frame", &[shift(Key::L), key(Key::F5)], true),
    entry(Action::ExtendTo, "Timeline", "Extend to Playhead", &[shift(Key::N)], false),
    entry(Action::RemoveFrame, "Timeline", "Remove Frame", &[key(Key::J), shift(Key::F5)], false),
    entry(Action::SplitHere, "Timeline", "Split at Playhead", &[key(Key::S)], true),
    entry(Action::BreakApart, "Timeline", "Break into Frames", &[cmd(Key::B)], false),
    entry(Action::Crossfade, "Timeline", "Add Crossfade", &[cmd(Key::T)], false),
    entry(Action::Link, "Timeline", "Link", &[cmd(Key::J)], false),
    entry(Action::Unlink, "Timeline", "Unlink", &[cmd_shift(Key::J)], false),
    entry(Action::MoveTool, "Timeline", "Move Items", &[key(Key::A)], true),
    entry(Action::SplitTool, "Timeline", "Split Items", &[key(Key::C)], false),
    entry(Action::StretchTool, "Timeline", "Stretch", &[shift(Key::T)], false),
    entry(Action::NewLayer, "Timeline", "New Layer", &[cmd(Key::L)], true),
    entry(Action::NewGuide, "Timeline", "New Guide Layer", &[cmd_shift(Key::L)], false),
    entry(Action::NewMask, "Timeline", "New Mask Layer", &[], false),
    entry(Action::HideLayer, "Timeline", "Hide or Show Layer", &[key(Key::H)], false),
    entry(Action::LockLayer, "Timeline", "Lock Layer", &[], false),
    entry(Action::GuideLayer, "Timeline", "Turn into Guide Layer", &[], false),
    entry(Action::MaskLayer, "Timeline", "Turn into Mask Layer", &[], false),
    entry(Action::MaskedLayer, "Timeline", "Put in Mask Above", &[], false),
    entry(Action::DeleteLayer, "Timeline", "Delete Layer", &[], false),
    entry(Action::Play, "Playback", "Play or Pause", &[key(Key::Space)], false),
    entry(Action::Preview, "Playback", "Quick Preview", &[cmd(Key::Enter)], false),
    entry(Action::Record, "Playback", "Record Voice", &[shift(Key::R)], false),
    entry(Action::PreviousFrame, "Playback", "Previous Frame", &[key(Key::ArrowLeft), shift(Key::Comma)], true),
    entry(Action::NextFrame, "Playback", "Next Frame", &[key(Key::ArrowRight), shift(Key::Period)], false),
    entry(Action::PreviousItem, "Playback", "Previous Cel", &[key(Key::Comma), alt(Key::ArrowLeft)], false),
    entry(Action::NextItem, "Playback", "Next Cel", &[key(Key::Period), alt(Key::ArrowRight)], false),
    entry(Action::Start, "Playback", "Go to Start", &[key(Key::Home)], true),
    entry(Action::End, "Playback", "Go to End", &[key(Key::End)], false),
    entry(Action::FullScreen, "View", "Full Screen", &[key(Key::F)], false),
    entry(Action::OnionSkin, "View", "Onion Skin", &[shift(Key::O)], true),
    entry(Action::ScenesPanel, "View", "Scenes Panel", &[shift(Key::F2)], false),
    entry(Action::FitStage, "View", "Fit Stage", &[cmd(Key::Num1)], false),
    entry(Action::ZoomIn, "View", "Zoom Timeline In", &[cmd(Key::Equals), cmd(Key::Plus)], true),
    entry(Action::ZoomOut, "View", "Zoom Timeline Out", &[cmd(Key::Minus)], false),
    entry(Action::Fit, "View", "Fit Timeline", &[cmd(Key::Num0)], false),
    entry(Action::Shortcuts, "Help", "Keyboard Shortcuts…", &[cmd(Key::Slash)], false),
    entry(Action::ShowLog, "Help", "Show Log File", &[], true),
];

/// Whether an item is a picture or title that can be turned into drawings.
fn can_break(item: &Item) -> bool {
    item.title().is_some() || (item.clip().is_some() && item.motion().is_some())
}

impl App {
    /// Runs any action whose keys were pressed. Not while typing or with a dialog open.
    pub(crate) fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.text_edit_focused() || self.dialog.is_some() || self.asking.is_some() || self.drawing_now() {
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
            Action::Group if self.points.is_some() => return "Group Points".to_owned(),
            Action::Ungroup if self.points.is_some() => return "Ungroup Points".to_owned(),
            Action::Tween if self.picked_some() => return "Tween Selected Shapes".to_owned(),
            Action::Crossfade if self.crossfaded() => return "Remove Crossfade".to_owned(),
            Action::BreakApart if self.selected().any(|i| i.title().is_some()) => return "Break into Shapes".to_owned(),
            Action::Rename => {
                let what = self.to_rename().and_then(|id| self.named(id)).map_or("Layer", |(what, _)| what.word());
                return format!("Rename {what}");
            }
            Action::LockLayer if self.is_locked(self.layer) => return "Unlock Layer".to_owned(),
            Action::GuideLayer if self.timeline().layer(self.layer).is_some_and(|l| l.guide) => return "Turn into Normal Layer".to_owned(),
            Action::MaskLayer if self.masking() == Masking::Mask => return "Turn into Normal Layer".to_owned(),
            Action::MaskedLayer if self.masking() == Masking::Masked => return "Take out of Mask".to_owned(),
            Action::Record if self.recording.is_some() => return "Stop Recording".to_owned(),
            Action::Play => return if self.playing.is_some() { "Pause" } else { "Play" }.to_owned(),
            Action::ScenesPanel => return if self.is_on(SCENES) { "Hide Scenes Panel" } else { "Show Scenes Panel" }.to_owned(),
            _ => None,
        };
        more.map_or_else(|| e.name.to_owned(), |m| format!("{} {m}", e.name))
    }

    pub(crate) fn is_locked(&self, layer: Id) -> bool {
        self.timeline().layer(layer).is_some_and(|l| l.locked)
    }
    /// Locks a layer, or unlocks it. Nothing on it stays selected once it's locked.
    pub(crate) fn lock_layer(&mut self, layer: Id) {
        let locked = !self.is_locked(layer);
        self.run(&Command::LockLayer { layer, locked });
        if locked {
            let timeline = self.timeline().clone();
            self.selection.retain(|id| timeline.item(*id).is_some_and(|(n, _)| timeline.layers[n].id != layer));
            self.points = None;
        }
    }

    /// What the current layer has to do with masks.
    pub(crate) fn masking(&self) -> Masking {
        self.timeline().layer(self.layer).map_or(Masking::None, |l| l.masking)
    }

    pub fn can(&self, action: Action) -> bool {
        let timeline = self.timeline();
        match action {
            Action::Undo => self.editor.can_undo().is_some(),
            Action::Redo => self.editor.can_redo().is_some(),
            Action::RemoveItems => !self.selection.is_empty(),
            Action::Delete | Action::Cut | Action::Copy | Action::MakeScene => !self.selection.is_empty() || self.picked.is_some(),
            Action::LinesToFills => self.picks().any(|p| p.moved().any(|s| s.width.is_some())),
            Action::SelectColor => self.picked.is_some() || self.selected_title().is_some(),
            Action::TieColor => self.painting(self.coloring_lines).gradient().is_none(),
            Action::Paste => self.copied.is_some(),
            Action::Link => self.selection.len() > 1,
            Action::Unlink => self.selected().any(|i| i.link.is_some()),
            Action::BreakApart => self.selected().any(can_break),
            Action::Crossfade => !self.crossfade_into().is_empty(),
            Action::OpenScene => self.selected_instance().is_some(),
            Action::LeaveScene => !self.inside.is_empty(),
            Action::Tween => self.picked_some() || self.tween_items().into_iter().any(can_start),
            Action::TweenWhole => self.picked_some() && self.tween_items().into_iter().any(can_start),
            Action::RemoveTween => self.tween_items().iter().any(|i| tweened(i).is_some()),
            Action::EditShapes => self.selected_mover().is_some_and(|id| timeline.item(id).is_some_and(|(_, i)| i.tween.is_some())),
            Action::AddKey => self.key_item().is_some(),
            Action::DeleteKey => self.selected_mover().is_some(),
            Action::Group => self.can_group(),
            Action::Ungroup => self.can_ungroup(),
            Action::NewMask => self.masking() == Masking::None,
            Action::MaskLayer => {
                let under = timeline.layers.iter().skip_while(|l| l.id != self.layer).nth(1);
                self.masking() == Masking::Mask || under.is_some_and(|l| l.masking != Masking::Mask)
            }
            Action::MaskedLayer => {
                let over = timeline.layers.iter().take_while(|l| l.id != self.layer).last();
                self.masking() == Masking::Masked || (self.masking() == Masking::None && over.is_some_and(|l| l.masking != Masking::None))
            }
            Action::DeleteLayer => timeline.layers.len() > 1 && !self.is_locked(self.layer),
            Action::Rename => self.to_rename().is_some(),
            _ => true,
        }
    }

    pub fn act(&mut self, action: Action, ctx: &egui::Context) {
        // Whatever is being dragged is dropped where it is.
        self.commit();
        self.finish_merging();
        let one_layer = matches!(action, Action::Cut | Action::Copy | Action::MakeScene | Action::Tween | Action::TweenWhole | Action::Group | Action::Ungroup);
        if one_layer && self.on_several_layers() {
            return;
        }
        match action {
            Action::New => self.unless_unsaved(Then::New, ctx),
            Action::Open => self.unless_unsaved(Then::Open, ctx),
            Action::Quit => self.unless_unsaved(Then::Quit, ctx),
            Action::Save => self.save(false, None, ctx),
            Action::SaveAs => self.save(true, None, ctx),
            Action::Import => self.choose_files(crate::import::To::Library),
            Action::ImportBrushes => self.ask(crate::ask::Ask::Brushes),
            Action::Export => self.open_export(),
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
            Action::RemoveItems => self.run(&Command::DeleteItems(self.selection.clone())),
            Action::SelectAll => self.select_all(),
            Action::MakeScene => self.make_scene(),
            Action::SelectColor => self.select_color(),
            Action::TieColor => self.tie_color(None),
            Action::LinesToFills => {
                self.change_picked(Change::Fill);
                self.coloring_lines = false;
            }
            Action::OpenScene => {
                if let Some(id) = self.selected_instance() {
                    self.enter_in_place(id);
                }
            }
            Action::LeaveScene => self.leave_scene(),
            Action::Tween => self.create_tween(false),
            Action::TweenWhole => self.create_tween(true),
            Action::RemoveTween => self.remove_tween(),
            Action::EditShapes => {
                if let Some(id) = self.selected_mover() {
                    self.edit_shapes(id);
                }
            }
            Action::AddKey => {
                if let Some(item) = self.key_item() {
                    self.stop();
                    self.run(&Command::AddKey { item, frame: self.frame() });
                }
            }
            Action::DeleteKey => {
                if let Some(item) = self.selected_mover() {
                    self.run(&Command::DeleteKey { item, frame: self.frame() });
                }
            }
            Action::OnionSkin => self.set(ONION, Value::Toggle(!self.is_on(ONION))),
            Action::ScenesPanel => self.set(SCENES, Value::Toggle(!self.is_on(SCENES))),
            Action::FitStage => self.fit_stage(),
            Action::Smaller | Action::Bigger => {
                let (key, most) = match self.tool {
                    Tool::Eraser => (ERASER, 500),
                    Tool::PixelBrush => (PIXEL_SIZE, 1000),
                    Tool::Line | Tool::Rectangle | Tool::Oval => (LINE, 200),
                    _ => (BRUSH, 500),
                };
                let size = self.setting(key);
                // Small brushes change by a pixel, big ones by about a tenth.
                let step = (size / 10).max(1);
                let new = if action == Action::Bigger { size + step } else { size - step };
                self.set(key, Value::Number(new.clamp(1, most)));
            }
            Action::NewCel | Action::DuplicateCel => {
                let (layer, frame, hold) = (self.layer, self.frame(), self.setting(HOLD));
                self.stop();
                self.run(&Command::NewCel { layer, frame, hold, copy: action == Action::DuplicateCel });
            }
            Action::Extend => self.extend(),
            Action::ExtendTo => self.extend_to_playhead(),
            Action::RemoveFrame => self.remove_frame(),
            Action::Group | Action::Ungroup => self.group(action),
            Action::SplitHere => self.split_here(),
            Action::Link => self.run(&Command::Link(self.selection.clone())),
            Action::Unlink => self.run(&Command::Unlink(self.selection.clone())),
            Action::BreakApart => {
                self.stop();
                let clips = self.selected().filter(|i| can_break(i)).map(|i| i.id).collect();
                self.run(&Command::BreakIntoFrames(clips));
            }
            Action::Crossfade => self.toggle_crossfade(),
            Action::MoveTool => self.edit = Edit::Move,
            Action::SplitTool => self.edit = Edit::Split,
            Action::StretchTool => self.edit = Edit::Stretch,
            Action::NewLayer | Action::NewGuide => {
                self.run(&Command::AddLayer { beside: Some(self.layer), below: false, guide: action == Action::NewGuide });
            }
            Action::GuideLayer => {
                if let Some(guide) = self.timeline().layer(self.layer).map(|l| l.guide) {
                    self.run(&Command::SetGuide { layer: self.layer, guide: !guide });
                }
            }
            Action::NewMask => self.run(&Command::AddMask { over: self.layer }),
            Action::MaskLayer | Action::MaskedLayer => {
                let new = if action == Action::MaskLayer { Masking::Mask } else { Masking::Masked };
                let masking = if self.masking() == new { Masking::None } else { new };
                self.run(&Command::SetMasking { layer: self.layer, masking });
            }
            Action::Rename => {
                if let Some(id) = self.to_rename() {
                    self.start_renaming(id);
                }
            }
            Action::DeleteLayer => self.run(&Command::DeleteLayer(self.layer)),
            Action::HideLayer => {
                if let Some(hidden) = self.timeline().layer(self.layer).map(|l| l.hidden) {
                    self.run(&Command::HideLayer { layer: self.layer, hidden: !hidden });
                }
            }
            Action::LockLayer => self.lock_layer(self.layer),
            Action::Play => {
                if self.playing.is_some() {
                    self.stop();
                } else {
                    self.play();
                }
            }
            Action::Preview => self.preview(),
            Action::Record => self.record(),
            Action::PreviousFrame => self.scrub_to(self.frame() - 1),
            Action::NextFrame => self.scrub_to(self.frame() + 1),
            Action::PreviousItem => self.go_to(self.neighbor(false)),
            Action::NextItem => self.go_to(self.neighbor(true)),
            Action::Start => self.go_to(0),
            Action::End => self.go_to(self.last_frame()),
            Action::FullScreen => self.set_full_screen(!self.full_screen, ctx),
            Action::ZoomIn => self.view.zoom(1.4, None),
            Action::ZoomOut => self.view.zoom(1.0 / 1.4, None),
            Action::Fit => self.view.fit = true,
            Action::Shortcuts => self.dialog = Some(Dialog::Shortcuts(String::new())),
            Action::ShowLog => {
                if let Err(why) = crate::log::show(&self.folders.log) {
                    self.dialog = Some(Dialog::Problem(format!("The log is at {}, but its folder couldn't be opened. {why}", self.folders.log.display())));
                }
            }
            Action::Tool(tool) => {
                (self.tool, self.edit) = (tool, Edit::Move);
                if tool.selects() {
                    self.pick_whole_groups();
                }
            }
        }
    }

    /// The selected item, if it's one instance.
    pub(crate) fn selected_instance(&self) -> Option<Id> {
        let [one] = self.selection.as_slice() else { return None };
        self.timeline().item(*one)?.1.instance().map(|_| *one)
    }

    pub(crate) fn selected(&self) -> impl Iterator<Item = &Item> {
        self.timeline().find_all(&self.selection).into_iter().map(|(_, i)| i)
    }

    /// The selected item, if it's one that has a place on the stage.
    pub(crate) fn selected_mover(&self) -> Option<Id> {
        let [one] = self.selection.as_slice() else { return None };
        self.timeline().item(*one)?.1.motion().map(|_| *one)
    }

    /// Splits the selected items under the playhead, or else the one on the current layer.
    fn split_here(&mut self) {
        let at = self.project().rate.frames(self.frame());
        let mut items: Vec<Id> = self.selected().filter(|i| i.start < at && at < i.end()).map(|i| i.id).collect();
        if items.is_empty() {
            items.extend(self.timeline().layer(self.layer).and_then(|l| l.item_at(at)).map(|i| i.id));
        }
        if items.is_empty() {
            return self.say("Move the playhead to where you want to split.");
        }
        self.run(&Command::Split { items, at });
    }

    /// What's selected, for changing how long it lasts. A cel that was only just added doesn't count
    /// once the playhead has left it.
    fn chosen_to_extend(&self) -> Vec<&Item> {
        let left_behind = |i: &Item| self.selection.len() == 1 && self.fresh == Some(i.id) && !i.contains(self.playhead);
        self.selected().filter(|i| !left_behind(i)).collect()
    }

    /// What changing lengths by a frame is for: what's selected, or else what's under the playhead on
    /// the selected layers.
    fn to_lengthen(&self) -> Vec<Id> {
        let chosen: Vec<Id> = self.chosen_to_extend().iter().map(|i| i.id).collect();
        if !chosen.is_empty() {
            return chosen;
        }
        self.layers().iter().filter_map(|l| self.timeline().layer(*l)?.item_at(self.playhead)).map(|i| i.id).collect()
    }

    /// Takes a frame away from those, and from any empty space under the playhead on the selected
    /// layers if nothing is selected.
    fn remove_frame(&mut self) {
        self.stop();
        let items = self.to_lengthen();
        let gaps = if self.chosen_to_extend().is_empty() { self.layers() } else { Vec::new() };
        self.run(&Command::RemoveFrame { items, gaps, frame: self.frame() });
    }

    /// Holds them for a frame longer. If there's nothing there either, the last cel reaches up to the playhead, like F5 in
    /// Flash.
    fn extend(&mut self) {
        self.stop();
        let items = self.to_lengthen();
        if items.is_empty() {
            return self.extend_to_playhead();
        }
        self.run(&Command::Extend { items, frame: self.frame() });
    }

    /// What ends before the playhead and can be held up to it, one for each layer: the closest
    /// selected item, or else the closest of any on the selected layers.
    pub(crate) fn to_reach_playhead(&self) -> Vec<Id> {
        let chosen: Vec<Id> = self.chosen_to_extend().iter().map(|i| i.id).collect();
        let layers = self.layers();
        let reach = self.project().rate.frames(self.frame() + 1);
        let last = |l: &Layer| {
            let counts = |i: &&Item| i.start < reach && if chosen.is_empty() { layers.contains(&l.id) } else { chosen.contains(&i.id) };
            l.items.iter().rfind(counts).filter(|i| i.end() < reach).map(|i| i.id)
        };
        self.timeline().layers.iter().filter_map(|l| last(l)).collect()
    }

    fn extend_to_playhead(&mut self) {
        self.stop();
        let items = self.to_reach_playhead();
        if items.is_empty() {
            return self.say("Move the playhead past the end of a cel to extend it up to there.");
        }
        self.run(&Command::ExtendTo { items, frame: self.frame() });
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
            self.selection = self.timeline().layers.iter().filter(|l| !l.locked).flat_map(|l| l.items.iter().map(|i| i.id)).collect();
            return;
        }
        if self.tool == Tool::Points {
            return self.pick_every_point();
        }
        self.tool = Tool::Select;
        let here = self.timeline().layer(self.layer).and_then(|l| l.item_at(self.playhead));
        if let Some(id) = here.filter(|i| self.is_loose_pixels(i) && !self.is_locked(self.layer)).map(|i| i.id) {
            self.picked = None;
            self.selection = vec![id];
        } else if let Some(d) = self.drawing_on(self.layer).filter(|d| !d.is_empty() && !self.moves_whole(self.layer) && !self.is_locked(self.layer)) {
            let all = (0..d.shapes().len()).filter(|n| d.shapes()[*n].groups.starts_with(self.opened())).collect();
            self.pick(self.layer, d, all);
        } else {
            self.picked = None;
            let shown = self.timeline().layers.iter().filter(|l| l.in_reach()).filter_map(|l| l.item_at(self.playhead));
            self.selection = shown.filter(|i| i.motion().is_some()).map(|i| i.id).collect();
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
            self.follow_selected_layer();
        }
    }
}
