//! Merges new strokes in the background, one after another, so the pen never waits. Until a
//! stroke is merged it's shown lying on top, which looks the same.

use crate::app::App;
use eframe::egui;
use engine::{Command, Done, Project, Refused};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

#[derive(Default)]
pub struct Merging {
    /// The first one is being worked on.
    waiting: VecDeque<Command>,
    working: Option<Receiver<Result<Done, Refused>>>,
    /// The project with everything waiting already drawn on it.
    pub shown: Option<Arc<Project>>,
}

impl App {
    pub(crate) fn draw_later(&mut self, command: Command, ctx: &egui::Context) {
        match command.draw_loosely(self.project()) {
            Ok(done) => {
                self.merging.shown = Some(Arc::new(done.project));
                self.merging.waiting.push_back(command);
                self.start_merging(ctx);
            }
            Err(why) => self.say(why.0),
        }
    }

    fn start_merging(&mut self, ctx: &egui::Context) {
        let Some(command) = self.merging.waiting.front().cloned().filter(|_| self.merging.working.is_none()) else { return };
        let (send, receive) = channel();
        let (project, ctx) = (self.editor.project().clone(), ctx.clone());
        let work = move || {
            let _ = send.send(command.apply(&project));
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
        let Some(command) = self.merging.waiting.pop_front() else { return };
        // If the thread never got to it, do it here.
        match result.unwrap_or_else(|| command.apply(self.editor.project())) {
            Ok(done) => {
                self.editor.accept(&command, done);
                self.changed();
            }
            Err(why) => self.say(why.0),
        }
        if self.merging.waiting.is_empty() {
            self.merging.shown = None;
        }
    }
}
