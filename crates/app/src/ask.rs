//! The system's own windows for choosing files. They never block: the app keeps running and picks
//! up the answer when it comes. On a Mac, events that arrive while the app waits inside one of its
//! own event handlers end the whole program.

use crate::app::App;
use crate::dialogs::Then;
use crate::exporting::Choice;
use crate::import::To;
use eframe::egui;
use engine::file;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// What the files are for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Open,
    /// Where to save, and what to do after that.
    Save(Option<Then>),
    Import(To),
    Brushes,
    /// Where an export should go.
    Export(Choice),
}

pub(crate) struct Asking {
    what: Ask,
    /// Nothing until the window has been opened.
    answer: Option<Receiver<Vec<PathBuf>>>,
}

impl App {
    /// Opens a window for choosing files, unless there's one already.
    pub(crate) fn ask(&mut self, what: Ask) {
        if self.asking.is_none() {
            self.stop();
            self.asking = Some(Asking { what, answer: None });
        }
    }

    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    /// Opens the window that was asked for, or sees if it's been answered. Call every frame.
    pub(crate) fn poll_asking(&mut self, frame: &eframe::Frame, ctx: &egui::Context) {
        let Some(asking) = &self.asking else { return };
        match &asking.answer {
            // Tests answer for themselves.
            None if self.silent => {}
            None => {
                let answer = self.open_window(&asking.what, frame, ctx);
                if let Some(a) = &mut self.asking {
                    a.answer = Some(answer);
                }
            }
            Some(answer) => match answer.try_recv() {
                Ok(paths) => self.answer(paths, ctx),
                Err(TryRecvError::Disconnected) => self.asking = None,
                Err(TryRecvError::Empty) => {}
            },
        }
    }

    fn open_window(&self, what: &Ask, frame: &eframe::Frame, ctx: &egui::Context) -> Receiver<Vec<PathBuf>> {
        let ask = rfd::AsyncFileDialog::new().set_parent(frame);
        let (send, answer) = channel();
        let ctx = ctx.clone();
        let done = move |paths: Vec<PathBuf>| {
            let _ = send.send(paths);
            ctx.request_repaint();
        };
        let project = |ask: rfd::AsyncFileDialog| ask.add_filter("Live Animator project", &[file::EXTENSION]);
        // The window has to be made here, on the main thread. Only the waiting is done on another.
        match what {
            Ask::Open => {
                let all = [&[file::EXTENSION], fla::EXTENSIONS].concat();
                let picked = project(ask.add_filter("Everything that opens", &all)).add_filter("FLA file", fla::EXTENSIONS).pick_file();
                std::thread::spawn(move || done(pollster::block_on(picked).map(|f| f.path().to_owned()).into_iter().collect()));
            }
            Ask::Save(_) => {
                let picked = project(ask).set_file_name(format!("{}.{}", self.editor.name(), file::EXTENSION)).save_file();
                std::thread::spawn(move || done(pollster::block_on(picked).map(|f| f.path().to_owned()).into_iter().collect()));
            }
            Ask::Export(choice) => {
                let kind = choice.format.extension();
                let picked = ask.add_filter(kind.to_uppercase(), &[kind]).set_file_name(format!("{}.{kind}", self.editor.name())).save_file();
                std::thread::spawn(move || done(pollster::block_on(picked).map(|f| f.path().to_owned()).into_iter().collect()));
            }
            Ask::Brushes => {
                let all = [brushes::FILES, brushes::PICTURES].concat();
                let picked = ask.add_filter("Brushes and pictures", &all).pick_files();
                std::thread::spawn(move || done(pollster::block_on(picked).unwrap_or_default().iter().map(|f| f.path().to_owned()).collect()));
            }
            Ask::Import(to) => {
                let all: Vec<&str> = [media::VIDEO, media::AUDIO, media::IMAGES].concat();
                let ask = ask
                    .add_filter("Video, audio and images", &all)
                    .add_filter("Video", media::VIDEO)
                    .add_filter("Audio", media::AUDIO)
                    .add_filter("Images", media::IMAGES);
                if matches!(to, To::Replace(_)) {
                    let picked = ask.pick_file();
                    std::thread::spawn(move || done(pollster::block_on(picked).map(|f| f.path().to_owned()).into_iter().collect()));
                } else {
                    let picked = ask.pick_files();
                    std::thread::spawn(move || done(pollster::block_on(picked).unwrap_or_default().iter().map(|f| f.path().to_owned()).collect()));
                }
            }
        }
        answer
    }

    /// Goes on with the files that were chosen. None means the user changed their mind.
    pub fn answer(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let Some(Asking { what, .. }) = self.asking.take() else { return };
        let Some(first) = paths.first().cloned() else { return };
        match what {
            Ask::Open => self.open(&first),
            Ask::Save(then) => {
                let right = first.extension().is_some_and(|e| e == file::EXTENSION);
                let path = if right { first } else { first.with_added_extension(file::EXTENSION) };
                if self.save_to(&path)
                    && let Some(then) = then
                {
                    self.go_on(then, ctx);
                }
            }
            Ask::Import(to) => self.import(paths, to),
            Ask::Brushes => self.import_brushes(paths),
            Ask::Export(choice) => {
                let kind = choice.format.extension();
                let right = first.extension().is_some_and(|e| e.eq_ignore_ascii_case(kind) || (kind == "jpg" && e.eq_ignore_ascii_case("jpeg")));
                self.export(choice, &if right { first } else { first.with_added_extension(kind) });
            }
        }
    }
}
