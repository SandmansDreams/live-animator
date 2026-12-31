//! Merges new strokes in the background, one after another, so the pen never waits. Until a
//! stroke is merged it's shown lying on top, which looks the same.

use crate::app::App;
use eframe::egui;
use engine::{Command, Done, Id, Project, Refused};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

#[derive(Default)]
pub struct Merging {
    /// Each with the cel it made, if it made one. The first one is being worked on.
    waiting: VecDeque<(Command, Option<Id>)>,
    working: Option<Receiver<Result<Done, Refused>>>,
    /// The project with everything waiting already drawn on it.
    pub shown: Option<Arc<Project>>,
}

impl App {
    pub(crate) fn draw_later(&mut self, command: Command, ctx: &egui::Context) {
        match command.draw_loosely(self.project()) {
            Ok(done) => {
                self.merging.waiting.push_back((command, done.items.first().copied()));
                self.merging.shown = Some(Arc::new(done.project));
                self.start_merging(ctx);
            }
            Err(why) => self.say(why.0),
        }
    }

    fn start_merging(&mut self, ctx: &egui::Context) {
        let Some((command, cel)) = self.merging.waiting.front().cloned().filter(|_| self.merging.working.is_none()) else { return };
        let (send, receive) = channel();
        let (project, ctx) = (self.editor.project().clone(), ctx.clone());
        let work = move || {
            let _ = send.send(command.apply_as(&project, cel));
            ctx.request_repaint();
        };
        self.merging.working = Some(receive);
        if std::thread::Builder::new().name("merging".into()).spawn(work).is_err() {
            self.finish_merging();
        }
    }

    /// Takes a merge that's done, if there is one. Call every frame.
    pub(crate) fn poll_merging(&mut self, ctx: &egui::Context) {
        let Some(working) = &self.merging.working else { return };
        match working.try_recv() {
            Ok(result) => self.merged(Some(result)),
            Err(TryRecvError::Disconnected) => self.merged(None),
            Err(TryRecvError::Empty) => return,
        }
        self.start_merging(ctx);
    }

    /// Waits for every stroke. Anything else that changes the project has to come after them.
    pub fn finish_merging(&mut self) {
        while !self.merging.waiting.is_empty() {
            let result = self.merging.working.as_ref().and_then(|w| w.recv().ok());
            self.merged(result);
        }
    }

    fn merged(&mut self, result: Option<Result<Done, Refused>>) {
        self.merging.working = None;
        let Some((command, cel)) = self.merging.waiting.pop_front() else { return };
        // If the thread never got to it, do it here.
        match result.unwrap_or_else(|| command.apply_as(self.editor.project(), cel)) {
            Ok(done) => {
                self.editor.accept(&command, done);
            }
            Err(why) => self.say(why.0),
        }
        if self.merging.waiting.is_empty() {
            self.merging.shown = None;
        }
        self.changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Folders, Tool};
    use egui::{Event, Modifiers, PointerButton, Pos2, vec2};
    use egui_kittest::{Harness, kittest::Queryable};
    use geom::Vec2;

    fn button(w: &mut Harness<'_, App>, pos: Pos2, pressed: bool) {
        w.input_mut().events.push(Event::PointerMoved(pos));
        w.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        w.run_steps(2);
    }

    /// However long merging takes, what was drawn can be used straight away.
    #[test]
    fn a_new_cel_can_be_clicked_while_its_stroke_is_still_merging() {
        let dir = tempfile::tempdir().unwrap();
        let folders = Folders::inside(dir.path());
        let mut w = Harness::builder().with_size(vec2(1280.0, 800.0)).with_step_dt(1.0 / 60.0).wgpu().build_eframe(|cc| App::new(cc, folders, None));
        w.run_steps(4);
        // Stands in for the thread that merges, so the test says when it's done.
        let (merge, working) = channel();
        w.state_mut().merging.working = Some(working);
        w.state_mut().tool = Tool::Rectangle;
        let (from, to) = (w.state().on_screen(Vec2::new(300.0, 300.0)), w.state().on_screen(Vec2::new(600.0, 600.0)));
        button(&mut w, from, true);
        button(&mut w, to, true);
        button(&mut w, to, false);
        assert_eq!(w.state().editor.project().drawings().count(), 0, "it has already merged");

        // Merging ends between pressing the button and letting go.
        let cel = w.get_by_label("Cel on Layer 1, frame 1, 1 long").rect().center();
        button(&mut w, cel, true);
        let (command, id) = w.state().merging.waiting[0].clone();
        merge.send(command.apply_as(w.state().editor.project(), id)).unwrap();
        w.run_steps(2);
        assert!(w.state().merging.waiting.is_empty() && w.state().editor.project().drawings().count() == 1);
        button(&mut w, cel, false);
        assert_eq!(w.state().selection, [id.unwrap()]);

        // A second one on the next frame, clicked and shown in full before merging ends.
        let (merge, working) = channel();
        w.state_mut().merging.working = Some(working);
        w.state_mut().selection.clear();
        w.state_mut().go_to(1);
        w.run_steps(40);
        button(&mut w, from, true);
        button(&mut w, to, true);
        button(&mut w, to, false);
        let cel = w.get_by_label("Cel on Layer 1, frame 2, 1 long").rect().center();
        button(&mut w, cel, true);
        button(&mut w, cel, false);
        assert!(w.query_by_label("Hold").is_some(), "its properties aren't showing");
        let (command, id) = w.state().merging.waiting[0].clone();
        assert_eq!(w.state().selection, [id.unwrap()]);
        merge.send(command.apply_as(w.state().editor.project(), id)).unwrap();
        w.run_steps(2);
        assert_eq!(w.state().selection, [id.unwrap()]);
        assert!(w.state().editor.project().main.item(id.unwrap()).is_some());
    }
}
