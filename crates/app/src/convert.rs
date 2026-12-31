//! Opening files from other programs. They become projects of their own, and the files stay as they
//! were.

use crate::app::App;
use crate::dialogs::Dialog;
use eframe::egui;
use engine::Editor;
use fla::Opened;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

pub struct Converting {
    name: String,
    path: PathBuf,
    done: Receiver<Result<Opened, String>>,
}

impl App {
    /// Reads a file in the background. Its pictures and sounds go in a folder beside it.
    pub(crate) fn convert(&mut self, path: &Path) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let (send, done) = channel();
        let (from, wake) = (path.to_owned(), self.sources.wake.clone());
        std::thread::spawn(move || {
            let _ = send.send(fla::open(&from, &fla::folder_for(&from)));
            wake();
        });
        self.dialog = Some(Dialog::Converting(Converting { name, path: path.to_owned(), done }));
    }

    /// Nothing else can be done meanwhile, because this project is about to be replaced.
    pub(crate) fn converting_ui(&mut self, converting: Converting, ctx: &egui::Context) {
        let why = match converting.done.try_recv() {
            Ok(Ok(Opened { project, notes })) => {
                self.show_project(Editor::converted(project, converting.name.clone()));
                self.remember(&converting.path);
                self.changed();
                if notes.is_empty() {
                    self.say("It's open. Save it to keep it as a project.");
                } else {
                    self.dialog = Some(Dialog::Notes { heading: format!("{} is now a project", converting.name), about: "The original stays as it was. This is what's different here:".into(), notes });
                }
                return;
            }
            Ok(Err(why)) => why,
            Err(TryRecvError::Disconnected) => "This file is damaged and can't be opened.".into(),
            Err(TryRecvError::Empty) => {
                let r = crate::parts::modal(ctx, egui::Id::unique("dialog")).show(ctx, |ui| {
                    ui.set_width(320.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("Opening {}…", converting.name));
                    });
                    ui.add_space(8.0);
                    ui.button("Cancel").clicked()
                });
                if !r.inner {
                    self.dialog = Some(Dialog::Converting(converting));
                }
                return;
            }
        };
        self.dialog = Some(Dialog::Problem(format!("{} couldn't be opened. {why}", converting.name)));
    }
}
