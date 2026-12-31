//! What right-clicking offers, on the stage and on the timeline, and making tweens from there.

use crate::actions::{ALL, Action, Entry};
use crate::app::{App, Tool};
use eframe::egui::{self, Ui};
use crate::parts::keys_of;
use engine::{Command, Ease, Id, Item, Motion};

const TWEENS: &[Action] = &[Action::Tween, Action::TweenWhole, Action::RemoveTween];
const KEYS: &[Action] = &[Action::AddKey, Action::DeleteKey];
const INSIDE: &[Action] = &[Action::EditShapes, Action::OpenScene, Action::MakeScene, Action::LinesToFills];
const ARRANGE: &[Action] = &[Action::Extend, Action::ExtendTo, Action::RemoveFrame, Action::SplitHere, Action::Crossfade, Action::BreakApart, Action::Group, Action::Ungroup, Action::Rename, Action::Link, Action::Unlink];
/// Artwork and points. Frames have these with everything else about arranging them.
const GROUPS: &[Action] = &[Action::Group, Action::Ungroup];
const COLORS: &[Action] = &[Action::SelectColor, Action::TieColor];
const EDIT: &[Action] = &[Action::Cut, Action::Copy, Action::Paste, Action::Delete, Action::RemoveItems];
const NOTHING: &[Action] = &[Action::Paste, Action::SelectAll, Action::FitStage];

impl App {
    /// The menu for whatever is selected.
    pub(crate) fn right_click_menu(&mut self, ui: &mut Ui, on_timeline: bool) {
        ui.set_min_width(190.0);
        let groups: &[&[Action]] = match (self.selection.is_empty() && self.picked.is_none(), on_timeline) {
            (true, false) if self.points.is_some() => &[GROUPS, NOTHING],
            (true, _) => &[NOTHING],
            (false, true) => &[TWEENS, KEYS, INSIDE, ARRANGE, EDIT],
            (false, false) if self.picked.is_some() => &[TWEENS, INSIDE, GROUPS, COLORS, EDIT],
            (false, false) if self.selected_title().is_some() => &[TWEENS, KEYS, INSIDE, COLORS, EDIT],
            (false, false) => &[TWEENS, KEYS, INSIDE, EDIT],
        };
        let key_here = self.key_here();
        let ease = self.ease_here();
        let mut first = true;
        for group in groups {
            let offer = |a: &&Action| match a {
                // Only for something that's moving already. For the rest, there's Create Motion Tween.
                Action::AddKey => self.picked.is_none() && self.selected_mover().is_some() && !key_here,
                Action::DeleteKey => self.picked.is_none() && key_here,
                Action::ExtendTo => !self.to_reach_playhead().is_empty(),
                a => self.can(**a),
            };
            let usable: Vec<Action> = group.iter().filter(offer).copied().collect();
            let easing = ease.filter(|_| *group == KEYS && self.picked.is_none());
            if usable.is_empty() && easing.is_none() {
                continue;
            }
            if !std::mem::take(&mut first) {
                ui.separator();
            }
            self.menu_actions(ui, &usable);
            if let Some((item, now)) = easing {
                self.ease_menu(ui, item, self.frame(), now);
            }
        }
    }

    /// A line in a menu that runs an action, with its keys. It's grayed out when it can't be used.
    pub(crate) fn menu_action(&mut self, ui: &mut Ui, e: &Entry) {
        let (can, name, keys) = (self.can(e.action), self.action_name(e), keys_of(ui, e));
        let icon = egui::RichText::new(crate::icons::of(e.action)).size(15.0).weak();
        let r = ui.add_enabled(can, egui::Button::new((icon, name.as_str())).gap(8.0).shortcut_text(keys));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can, &name));
        if r.clicked() {
            ui.close();
            self.act(e.action, &ui.ctx().clone());
        }
    }
    pub(crate) fn menu_actions(&mut self, ui: &mut Ui, actions: &[Action]) {
        for e in actions.iter().filter_map(|a| ALL.iter().find(|e| e.action == *a)) {
            self.menu_action(ui, e);
        }
    }

    /// How something gets from the keyframe at or before `frame` to the next one.
    pub(crate) fn ease_menu(&mut self, ui: &mut Ui, item: Id, frame: i64, now: Ease) {
        crate::parts::submenu(ui, crate::icons::EASING, "Easing", true, |ui| {
            for (ease, name) in Ease::ALL {
                if ui.selectable_label(ease == now, name).clicked() {
                    ui.close();
                    self.run(&Command::SetEase { item, frame, ease });
                }
            }
        });
    }

    /// Whether the selected item has a keyframe at the playhead that can be deleted.
    fn key_here(&self) -> bool {
        let now = self.project().rate.frames(self.frame());
        let one = self.selected_mover().and_then(|id| self.timeline().item(id));
        one.is_some_and(|(_, i)| tweened(i).is_some_and(|m| m.keys.iter().any(|k| i.start + k.at == now)))
    }

    /// The selected item and its easing at the playhead, if it's between two keyframes.
    fn ease_here(&self) -> Option<(Id, Ease)> {
        let now = self.project().rate.frames(self.frame());
        let id = self.selected_mover()?;
        let (_, item) = self.timeline().item(id)?;
        let m = item.motion().filter(|m| m.keys.len() > 1 && item.contains(now))?;
        Some((id, m.keys.iter().rfind(|k| item.start + k.at <= now).or(m.keys.first())?.ease))
    }

    // ----- tweens ---------------------------------------------------------------------------------

    /// What a tween would go on: what's selected, or else what's showing on the current layer.
    pub(crate) fn tween_items(&self) -> Vec<&Item> {
        if !self.selection.is_empty() {
            return self.selected().collect();
        }
        self.timeline().layer(self.layer).and_then(|l| l.item_at(self.playhead)).into_iter().collect()
    }

    /// Whether only some of a drawing's shapes are picked.
    pub(crate) fn picked_some(&self) -> bool {
        self.picked.as_ref().is_some_and(|p| p.shapes.len() < p.from.shapes().len() || p.from.still().is_some())
    }

    /// With `whole`, the drawing the picked shapes are in goes with them.
    pub(crate) fn create_tween(&mut self, whole: bool) {
        self.stop();
        let command = match &self.picked {
            Some(p) if !whole && self.picked_some() => {
                let p = p.clone().put_down();
                Command::TweenShapes { layer: p.layer, frame: p.frame, from: p.from, shapes: p.shapes }
            }
            Some(p) => {
                let item = self.timeline().layer(p.layer).and_then(|l| l.item_at(self.playhead));
                Command::Tween(item.map(|i| i.id).into_iter().collect())
            }
            None => Command::Tween(self.tween_items().iter().map(|i| i.id).collect()),
        };
        if self.run_for(&command).is_some() {
            self.tool = Tool::Select;
            self.on_stage = true;
            self.shaping = None;
            self.follow_selected_layer();
            self.say("Now drag it to where it should be on this frame.");
        }
    }

    pub(crate) fn remove_tween(&mut self) {
        self.stop();
        let items = self.tween_items().iter().filter(|i| tweened(i).is_some()).map(|i| i.id).collect();
        self.shaping = None;
        self.run(&Command::RemoveTween { items, frame: self.frame() });
    }

    /// Makes the layer of the selected item the current one.
    pub(crate) fn follow_selected_layer(&mut self) {
        if let [one] = self.selection.as_slice()
            && let Some((n, _)) = self.timeline().item(*one)
        {
            self.layer = self.timeline().layers[n].id;
        }
    }
}

/// How an item moves, if it has a tween. Scenes and clips that only have a place don't count.
pub fn tweened(item: &Item) -> Option<&Motion> {
    item.motion().filter(|m| m.keys.len() > 1 || item.tween.is_some())
}

/// Whether an item could be given a tween.
pub fn can_start(item: &Item) -> bool {
    item.sound().is_none() && item.motion().is_none_or(|m| m.keys.len() < 2)
}

/// On a Mac, a click with Control held is a right-click.
pub fn control_clicks(events: &mut [egui::Event], held: &mut bool) {
    for e in events {
        if let egui::Event::PointerButton { button: button @ egui::PointerButton::Primary, pressed, modifiers, .. } = e {
            if *pressed {
                *held = modifiers.ctrl && !modifiers.command;
            }
            if *held {
                *button = egui::PointerButton::Secondary;
                *held = *pressed;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2};

    #[test]
    fn control_click_is_a_right_click_until_it_lets_go() {
        let click = |pressed, modifiers| Event::PointerButton { pos: Pos2::ZERO, button: PointerButton::Primary, pressed, modifiers };
        // Control can be let go of before the button.
        let mut events = [click(true, Modifiers::CTRL), click(false, Modifiers::NONE), click(true, Modifiers::NONE), click(false, Modifiers::NONE)];
        let mut held = false;
        control_clicks(&mut events, &mut held);
        let buttons = events.map(|e| if let Event::PointerButton { button, .. } = e { button } else { unreachable!() });
        assert_eq!(buttons, [PointerButton::Secondary, PointerButton::Secondary, PointerButton::Primary, PointerButton::Primary]);
    }
}
