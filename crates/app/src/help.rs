//! What the app says about itself: what each action is for, what to do next, and the list of every
//! shortcut.

use crate::actions::{ALL, Action, MENUS};
use crate::app::{App, Tool};
use crate::icons;
use crate::parts::{all_keys_of, strong};
use crate::timeline::Edit;
use eframe::egui::{self, RichText, Ui};

/// What an action is for, in a sentence or two. Nothing if its name already says it.
pub fn about(action: Action) -> &'static str {
    match action {
        Action::Import => "Add videos, audio and images. You can also drop files on the window.",
        Action::ImportBrushes => "Add brushes from Photoshop (.abr), Procreate (.brushset, .brush) or Clip Studio Paint (.sut), or use a picture as a brush. Its dark parts paint, or if some of it is see-through, everything that isn't.",
        Action::Export => "Make a video, picture or SWF file from the project.",
        Action::MakeScene => "Turn this into a scene you can reuse. Changing the scene changes it everywhere.",
        Action::LinesToFills => "Turn lines into shapes of the same size, so their edges can be pulled and reshaped.",
        Action::SelectColor => "Select everything on this frame that's the same color.",
        Action::TieColor => "Everything in the project that's exactly this color will change along with one locked swatch. Colors in gradients, effects and pixels stay as they are.",
        Action::OpenScene => "Go inside the scene to change it. You can also double-click it on the stage.",
        Action::LeaveScene => "Go back to the timeline this scene is on.",
        Action::Tween => "Move it from one place to another over time.",
        Action::TweenWhole => "Move everything in this cel together.",
        Action::RemoveTween => "Stop it moving, and leave it where it is now.",
        Action::EditShapes => "Change the artwork itself. You can also double-click it on the stage.",
        Action::AddKey => "Set where it is at this moment.",
        Action::DeleteKey => "Forget where it was at this moment.",
        Action::OnionSkin => "Show faint views of the cels before and after this one.",
        Action::ScenesPanel => "The list of every scene in the project.",
        Action::FitStage => "Show the whole stage in the window.",
        Action::NewCel => "Start a new drawing at the playhead, on the current layer.",
        Action::DuplicateCel => "Start a new cel at the playhead with a copy of the current drawing.",
        Action::Extend => "Hold what's selected, or what's under the playhead, for one more frame. Everything after it moves along.",
        Action::ExtendTo => "Hold the closest cel before the playhead until it gets there.",
        Action::RemoveFrame => "Take a frame away from what's selected, or from what's under the playhead. Everything after it moves back.",
        Action::RemoveItems => "Take what's selected off the timeline, frames and all.",
        Action::Delete => "Delete what's selected. Frames with drawings in them stay on the timeline, empty.",
        Action::Group => "Keep these together, so they move as one. Grouped artwork never merges with what it's on.",
        Action::Ungroup => "Take the group apart again.",
        Action::SplitHere => "Cut the item in two where the playhead is.",
        Action::BreakApart => "Turn it into drawings you can change like any other.",
        Action::Crossfade => "Turn one item into the next one gradually.",
        Action::Link => "Keep these together, so moving one moves them all.",
        Action::Unlink => "Let each part move by itself.",
        Action::MoveTool => "Move items on the timeline. Drag their edges to make them shorter or longer, or hold Alt to stretch them.",
        Action::SplitTool => "Click an item on the timeline to cut it in two.",
        Action::StretchTool => "Drag an item's edge to make it slower or faster. Select several to stretch them all. Whatever is in the way gets pushed along.",
        Action::NewLayer => "Things on a higher layer cover what's on the ones below.",
        Action::NewGuide => "A layer to work from. It's never in an export.",
        Action::GuideLayer => "Guide layers are only here to work from. They're never in an export.",
        Action::NewMask => "Adds a layer over this one that decides which parts of it show.",
        Action::MaskLayer => "The layers under a mask only show where the mask has artwork.",
        Action::MaskedLayer => "A masked layer only shows where the mask over it has artwork.",
        Action::HideLayer => "Hide the current layer, picture and sound.",
        Action::LockLayer => "Nothing on a locked layer can be changed by accident. Clicks on the stage go to what's under it.",
        Action::Preview => "Make a quick video of this timeline and play it, to see it at full speed. Play shows the artwork itself.",
        Action::Record => "Record your voice from the playhead.",
        Action::Shortcuts => "Everything you can do from the keyboard.",
        Action::ShowLog => "What went wrong, for sending to whoever can fix it.",
        Action::Tool(tool) => match tool {
            Tool::Select => "Select, move, resize and turn things.",
            Tool::Lasso => "Draw a loop to select what's inside it. Shapes that cross it are cut.",
            Tool::Points => "Move the points of shapes and lines, or group points to move them together.",
            Tool::Brush => "Draw with the fill color.",
            Tool::PixelBrush => "Paint with pixels, with a soft or a hard edge. A drawing is made of either shapes or pixels.",
            Tool::Eraser => "Rub out parts of a drawing.",
            Tool::Line => "Draw a straight line.",
            Tool::Rectangle => "Draw a rectangle or a square.",
            Tool::Oval => "Draw an oval or a circle.",
            Tool::Bucket => "Fill a closed area with the fill color.",
            Tool::Gradient => "Lay a gradient on a shape, or move the one it has.",
            Tool::Dropper => "Pick up a color from the stage.",
            Tool::Text => "Add a title.",
        },
        _ => "",
    }
}

impl App {
    /// What can be done next, for the bar along the bottom.
    pub(crate) fn hint(&self) -> String {
        let command = if cfg!(target_os = "macos") { "Command" } else { "Ctrl" };
        if self.recording.is_some() {
            return "Recording. Click Stop Recording when you're done.".into();
        }
        if self.playing.is_some() {
            return "Press Space to pause.".into();
        }
        match self.edit {
            Edit::Split => return format!("Click an item on the timeline to split it. Hold {command} to split between frames. Press Esc when you're done."),
            Edit::Stretch => return "Drag an item's edge on the timeline to stretch it, or select several to stretch them all. Press Esc when you're done.".into(),
            Edit::Move => {}
        }
        let words = match self.tool {
            Tool::Select | Tool::Lasso if self.picked_groups() == (1, 0) => "Double-click the group to change what's inside. Drag to move it, or drag a handle to resize or turn it.",
            Tool::Select | Tool::Lasso if self.picked_several() => "Drag to move them all. Shift-click takes one out or adds another.",
            Tool::Select | Tool::Lasso if self.picked.is_some() => "Drag to move it, a handle to resize or turn it, or the small circle to turn it around another point. M makes it move over time, and F8 makes it a scene.",
            Tool::Lasso if self.selection.is_empty() => "Draw around something to select it. Then drag it to move it, or draw another loop.",
            Tool::Select | Tool::Lasso => match self.selection.as_slice() {
                [] if !self.opened().is_empty() => "You're inside a group. Press Esc, or double-click an empty place, to go back out.",
                [] if !self.inside.is_empty() => "You're inside a scene. Press Esc to go back out.",
                [] => "Click something to select it, or double-click a line or fill for everything of its color that it's joined to.",
                [id] if self.timeline().item(*id).and_then(|(_, i)| i.motion()).is_some_and(|m| m.keys.len() > 1) => {
                    "Drag the line it moves along to bend it, or double-click the line to make it straight. If something is in the way, hold Alt."
                }
                [_] if self.selected_instance().is_some() => "Double-click the scene to go inside it. Right-click for everything you can do with it.",
                [_] => "Right-click it for everything you can do with it.",
                _ => "Drag to move them all. Shift+L holds each one for a frame longer. Shift-click takes one out or adds another.",
            },
            Tool::Points if self.points.is_some() && self.can_group() => return format!("Drag to move these points together. {command}+G keeps them together from now on."),
            Tool::Points if self.points.is_some() => "Drag to move it. Shift-click more points, or drag a box around them, to select them together.",
            Tool::Points => "Click a point to select it, or drag a box around several. A ring means it's in a group.",
            Tool::Brush => "Drag on the stage to draw. [ and ] change the size, N starts a new cel, and Shift+L holds it longer.",
            Tool::PixelBrush => "Drag on the stage to paint. [ and ] change the size, and N starts a new cel.",
            Tool::Eraser => "Drag over a drawing to erase it. [ and ] change the size.",
            Tool::Line => "Drag to draw a line. [ and ] change the width. Hold Alt to snap to other lines, or Shift to keep it level, upright or diagonal.",
            Tool::Rectangle => "Drag to draw a rectangle. Hold Shift for a square.",
            Tool::Oval => "Drag to draw an oval. Hold Shift for a circle.",
            Tool::Bucket => "Click inside a closed area to fill it.",
            Tool::Gradient if self.picked.is_some() => "Drag across the shape to lay the gradient, or drag its ends. Shift keeps it straight.",
            Tool::Gradient => "Drag across a shape to lay a gradient on it, or click one to adjust the gradient it has.",
            Tool::Dropper => "Click artwork to use its color.",
            Tool::Text => "Click the stage to add a title, or click a title to change it.",
        };
        words.into()
    }

    /// Every action that has keys, by menu. Built from the same list as the menus.
    pub(crate) fn shortcuts_ui(&self, ui: &mut Ui, search: &mut String) {
        ui.set_width(660.0);
        ui.heading("Keyboard shortcuts");
        ui.add_space(4.0);
        let label = ui.label("Find a shortcut").id;
        let field = ui.add(egui::TextEdit::singleline(search).desired_width(f32::INFINITY)).labelled_by(label);
        // Ready to type in as soon as it opens.
        if ui.memory(|m| m.focused().is_none()) {
            field.request_focus();
        }
        ui.add_space(6.0);
        let wanted = search.trim().to_lowercase();
        let height = (ui.ctx().content_rect().height() - 260.0).max(120.0);
        egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).auto_shrink(false).show(ui, |ui| {
            let mut any = false;
            ui.columns(2, |columns| {
                let mut rows = [0, 0];
                for menu in MENUS {
                    let found: Vec<_> = ALL.iter().filter(|e| e.menu == menu && !e.keys.is_empty() && e.name.to_lowercase().contains(&wanted)).collect();
                    if found.is_empty() {
                        continue;
                    }
                    any = true;
                    // Whichever side has more room left.
                    let side = usize::from(rows[1] < rows[0]);
                    rows[side] += found.len() + 2;
                    let ui = &mut columns[side];
                    ui.label(strong(menu));
                    for e in found {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icons::of(e.action)).size(15.0).weak());
                            ui.label(e.name.trim_end_matches('…'));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_space(8.0);
                                ui.label(RichText::new(all_keys_of(ui, e)).weak());
                            });
                        });
                    }
                    ui.add_space(10.0);
                }
            });
            if !any {
                ui.label(RichText::new("No shortcut has that in its name.").weak());
            }
        });
        ui.add_space(8.0);
    }
}
