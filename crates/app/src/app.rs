//! What's open and what it's doing right now. The panels read this and call its methods.

use crate::dialogs::{Dialog, Then};
use crate::stage::Stage;
use crate::theme;
use crate::timeline::{Drag, View};
use eframe::egui::{self, ViewportCommand};
use engine::playback::Playback;
use engine::recovery::{self, Autosave, Found};
use engine::settings::{self, Values};
use engine::{Color, Command, Editor, Id, Kind, Project, Rate, Tick, file};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Where the app keeps its own files.
#[derive(Clone, Debug)]
pub struct Folders {
    pub settings: PathBuf,
    pub recovery: PathBuf,
}

impl Folders {
    pub fn standard() -> Folders {
        let base = directories::ProjectDirs::from("", "", "Live Animator").map_or_else(|| std::env::temp_dir().join("Live Animator"), |d| d.data_dir().to_owned());
        Folders::inside(&base)
    }
    pub fn inside(base: &Path) -> Folders {
        Folders { settings: base.join("settings.json"), recovery: base.join("recovery") }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    /// Places a square, until the real drawing tools arrive in M2.
    Square,
}

pub struct App {
    pub editor: Editor,
    pub(crate) autosave: Autosave,
    pub(crate) folders: Folders,
    pub(crate) user: Values,

    /// Selected items.
    pub selection: Vec<Id>,
    /// The layer that new cels and shapes go on.
    pub layer: Id,
    pub playhead: Tick,
    pub playing: Option<Playback>,
    pub(crate) tool: Tool,
    pub(crate) color: Color,
    pub full_screen: bool,
    /// Whether the window really is full screen yet, which takes a moment.
    is_full: bool,

    /// A change still being dragged: its command and what it would do.
    pub(crate) trying: Option<(Command, Arc<Project>)>,
    pub(crate) drag: Option<Drag>,
    /// A layer being renamed, and the text so far.
    pub(crate) renaming: Option<(Id, String)>,
    pub(crate) view: View,
    pub(crate) stage: Stage,
    pub(crate) dialog: Option<Dialog>,
    /// Something to tell the user, and when it was said.
    pub message: Option<(String, Instant)>,
    title: String,
    /// The user has already answered about unsaved work.
    pub(crate) may_close: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, folders: Folders, open: Option<PathBuf>) -> App {
        let user = settings::load(&folders.settings);
        theme::install(&cc.egui_ctx, &user);
        let editor = Editor::new(blank(&user));
        let left_behind = recovery::find(&folders.recovery);
        let mut app = App {
            layer: editor.project().main.layers[0].id,
            editor,
            autosave: Autosave::start(&folders.recovery),
            folders,
            user,
            selection: Vec::new(),
            playhead: Tick::ZERO,
            playing: None,
            tool: Tool::Select,
            color: Color([242, 100, 48, 255]),
            full_screen: false,
            is_full: false,
            trying: None,
            drag: None,
            renaming: None,
            view: View::default(),
            stage: Stage::default(),
            dialog: None,
            message: None,
            title: String::new(),
            may_close: false,
        };
        if let Some(path) = open {
            app.open(&path);
        }
        if !left_behind.is_empty() {
            app.dialog = Some(Dialog::Recover(left_behind));
        }
        app
    }

    // ----- the project ----------------------------------------------------------------------------

    /// The project as it looks now, including a change still being dragged.
    pub fn project(&self) -> &Arc<Project> {
        self.trying.as_ref().map_or(self.editor.project(), |(_, p)| p)
    }

    pub fn setting(&self, key: &str) -> i64 {
        settings::number(key, &self.editor.project().settings, &self.user)
    }
    pub fn is_on(&self, key: &str) -> bool {
        settings::is_on(key, &self.editor.project().settings, &self.user)
    }

    /// Makes a change as one undo step.
    pub fn run(&mut self, command: &Command) {
        self.trying = None;
        match self.editor.run(command) {
            Ok(done) => {
                if !done.items.is_empty() {
                    self.selection = done.items;
                }
                self.changed();
                if let Some(f) = done.frame {
                    self.go_to(f);
                }
            }
            Err(why) => self.say(why.0),
        }
    }

    /// Shows what a change would do, without making it yet.
    pub(crate) fn try_out(&mut self, command: Command) {
        match command.apply(self.editor.project()) {
            Ok(done) => self.trying = Some((command, Arc::new(done.project))),
            Err(why) => {
                self.trying = None;
                self.say(why.0);
            }
        }
    }

    /// Makes the change that was being shown.
    pub(crate) fn commit(&mut self) {
        self.drag = None;
        if let Some((command, _)) = self.trying.take() {
            self.run(&command);
        }
    }

    /// Call after anything alters the project, undo included.
    pub(crate) fn changed(&mut self) {
        let project = self.editor.project();
        self.autosave.changed(project.clone(), self.editor.path.clone());
        let main = &project.main;
        self.selection.retain(|id| main.item(*id).is_some());
        if main.layer(self.layer).is_none() {
            self.layer = main.layers[0].id;
        }
    }

    pub(crate) fn say(&mut self, what: impl Into<String>) {
        self.message = Some((what.into(), Instant::now()));
    }

    // ----- time -----------------------------------------------------------------------------------

    pub fn frame(&self) -> i64 {
        self.project().rate.frame_at(self.playhead)
    }
    pub fn go_to(&mut self, frame: i64) {
        self.playhead = self.project().rate.frames(frame.max(0));
        self.view.follow = true;
        if self.playing.is_some() {
            self.playing = Some(Playback::start(Instant::now(), self.playhead));
        }
    }
    pub(crate) fn last_frame(&self) -> i64 {
        let p = self.project();
        (p.rate.frame_at(p.main.end()) - 1).max(0)
    }
    /// The start of the next or previous cel on the current layer.
    pub(crate) fn neighbor(&self, forward: bool) -> i64 {
        let p = self.project();
        let Some(layer) = p.main.layer(self.layer) else { return self.frame() };
        let starts = layer.items.iter().flat_map(|i| i.cels().into_iter().map(move |c| p.rate.frame_at(i.start + c.at)));
        let now = self.frame();
        let found = if forward { starts.filter(|f| *f > now).min() } else { starts.filter(|f| *f < now).max() };
        found.unwrap_or(now)
    }

    pub fn play(&mut self, now: Instant) {
        let end = self.project().main.end();
        if end == Tick::ZERO {
            return self.say("There's nothing to play yet.");
        }
        if self.playhead >= end || self.frame() == self.last_frame() {
            self.playhead = Tick::ZERO;
        }
        self.playing = Some(Playback::start(now, self.playhead));
    }
    /// Pauses on the frame that's showing.
    pub fn stop(&mut self) {
        if self.playing.take().is_some() {
            let rate = self.project().rate;
            self.playhead = rate.frames(rate.frame_at(self.playhead));
        }
    }
    fn tick(&mut self, ctx: &egui::Context) {
        let Some(playing) = self.playing else { return };
        match playing.at(Instant::now(), self.project().main.end(), self.is_on(settings::LOOP)) {
            Some(t) => {
                self.playhead = t;
                self.view.follow = true;
                // Wake for the next frame, or sooner if something else asks.
                let rate = self.project().rate;
                let next = rate.frames(rate.frame_at(t) + 1) - t;
                ctx.request_repaint_after(Duration::from_secs_f64(next.seconds().max(0.001)));
            }
            None => {
                self.playing = None;
                self.go_to(self.last_frame());
            }
        }
    }

    pub(crate) fn set_full_screen(&mut self, on: bool, ctx: &egui::Context) {
        self.full_screen = on;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(on));
    }

    // ----- files ----------------------------------------------------------------------------------

    /// Swaps in another project and starts a fresh recovery file for it.
    fn show_project(&mut self, editor: Editor) {
        let old = std::mem::replace(&mut self.autosave, Autosave::start(&self.folders.recovery));
        old.finish();
        self.layer = editor.project().main.layers[0].id;
        self.editor = editor;
        self.selection.clear();
        (self.trying, self.drag, self.renaming, self.playing) = (None, None, None, None);
        self.playhead = Tick::ZERO;
        self.view = View::default();
    }

    /// Does something that would close this project, asking first if it has unsaved changes.
    pub(crate) fn unless_unsaved(&mut self, then: Then, ctx: &egui::Context) {
        if self.editor.unsaved() {
            self.dialog = Some(Dialog::Unsaved(then));
        } else {
            self.go_on(then, ctx);
        }
    }
    pub(crate) fn go_on(&mut self, then: Then, ctx: &egui::Context) {
        match then {
            Then::New => self.show_project(Editor::new(blank(&self.user))),
            Then::Open => {
                let picked = rfd::FileDialog::new().add_filter("Live Animator project", &[file::EXTENSION]).pick_file();
                if let Some(path) = picked {
                    self.open(&path);
                }
            }
            Then::Quit => {
                self.may_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    pub fn open(&mut self, path: &Path) {
        match file::open(path) {
            Ok(project) => self.show_project(Editor::opened(project, path.to_owned())),
            Err(why) => self.dialog = Some(Dialog::Problem(why.to_string())),
        }
    }

    /// `false` if it wasn't saved, whether by choice or not.
    pub(crate) fn save(&mut self, elsewhere: bool) -> bool {
        let path = match &self.editor.path {
            Some(p) if !elsewhere => p.clone(),
            _ => {
                let name = format!("{}.{}", self.editor.name(), file::EXTENSION);
                let picked = rfd::FileDialog::new().add_filter("Live Animator project", &[file::EXTENSION]).set_file_name(name).save_file();
                let Some(p) = picked else { return false };
                if p.extension().is_some_and(|e| e == file::EXTENSION) { p } else { p.with_added_extension(file::EXTENSION) }
            }
        };
        self.save_to(&path)
    }

    pub fn save_to(&mut self, path: &Path) -> bool {
        let project = self.editor.project().clone();
        match file::save(&project, path) {
            Ok(()) => {
                self.editor.mark_saved(project, path.to_owned());
                self.autosave.saved();
                self.say("Saved.");
                true
            }
            Err(why) => {
                self.dialog = Some(Dialog::Problem(format!("It couldn't be saved. {why}")));
                false
            }
        }
    }

    /// Opens work left by a crash. The old recovery file goes once the new one is written.
    pub(crate) fn recover(&mut self, found: Found) {
        match found.open() {
            Ok(project) => {
                self.show_project(Editor::recovered(project, found.path.clone()));
                self.changed();
                if self.autosave.settle(Duration::from_secs(5)) {
                    found.discard();
                }
                self.say("Your work is back. Save it to keep it.");
            }
            Err(why) => self.dialog = Some(Dialog::Problem(why.to_string())),
        }
    }

    pub(crate) fn save_settings(&mut self) {
        if let Err(why) = settings::save(&self.folders.settings, &self.user) {
            self.say(format!("Your settings couldn't be saved. {why}"));
        }
    }

    /// How many cels are in the selection, counting those inside groups.
    pub(crate) fn selected_cels(&self) -> usize {
        let main = &self.project().main;
        let count = |k: &Kind| if let Kind::Group(c) = k { c.len() } else { 1 };
        self.selection.iter().filter_map(|id| main.item(*id)).map(|(_, i)| count(&i.kind)).sum()
    }
}

fn blank(user: &Values) -> Project {
    let number = |key| settings::number(key, &Values::new(), user);
    let rate = u32::try_from(number(settings::NEW_RATE)).ok().and_then(Rate::whole).or(Rate::whole(24));
    let size = |key| u32::try_from(number(key)).unwrap_or(1080);
    Project::new(rate.unwrap_or(Rate::COMMON[2]), (size(settings::NEW_WIDTH), size(settings::NEW_HEIGHT)))
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.tick(&ctx);

        if ctx.input(|i| i.viewport().close_requested()) && !self.may_close && self.editor.unsaved() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::Unsaved(Then::Quit));
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.drag.take().is_some() {
                self.trying = None;
            } else if self.full_screen {
                self.set_full_screen(false, &ctx);
            } else if self.dialog.is_none() && self.renaming.is_none() {
                self.selection.clear();
            }
        }
        self.shortcuts(&ctx);
        // The system can end full screen too, such as with the window's green button.
        if let Some(is) = ctx.input(|i| i.viewport().fullscreen) {
            if self.is_full && !is {
                self.full_screen = false;
            }
            self.is_full = is;
        }

        if self.full_screen {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(egui::Color32::BLACK)).show(ui, |ui| self.stage_ui(ui, frame, 0.0));
        } else {
            self.panels(ui, frame);
        }
        self.dialogs(&ctx);

        let title = format!("{}{} – Live Animator", self.editor.name(), if self.editor.unsaved() { " (unsaved)" } else { "" });
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn on_exit(&mut self) {
        // If the user didn't choose to drop their changes, the recovery file stays, and the
        // next launch offers them back. This covers quitting from the Dock or shutting down.
        if self.may_close || !self.editor.unsaved() {
            self.autosave.saved();
        }
        // The app may end without cleaning up after this, so see it through now.
        self.autosave.settle(Duration::from_secs(5));
    }
}
