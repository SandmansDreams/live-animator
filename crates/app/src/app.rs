//! What's open and what it's doing right now. The panels read this and call its methods.

use crate::ask::{Ask, Asking};
use crate::dialogs::{Dialog, Then};
use crate::effects::Whose;
use crate::brush_picker::BrushPicker;
use crate::exporting::{Choice, Exporting, Preview};
use crate::clipboard::Copied;
use crate::import::Import;
use crate::merging::Merging;
use crate::pen::{Pen, Side, SideButton};
use crate::playing::{Playing, Recording, Sources};
use crate::scenes::Inside;
use crate::grouping::{Points, Spots};
use crate::select::Picked;
use crate::stage::Stage;
use crate::theme;
use crate::timeline::{Drag, Edit, View};
use eframe::egui::{self, Pos2, ViewportCommand};
use engine::recovery::{self, Autosave, Found};
use engine::editor::Changed;
use engine::settings::{self, Value, Values};
use engine::{Color, Command, Editor, Id, Paint, Project, Rate, Tick, Timeline, file};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Where the app keeps its own files.
#[derive(Clone, Debug)]
pub struct Folders {
    pub settings: PathBuf,
    pub recent: PathBuf,
    pub recovery: PathBuf,
    /// For recordings made before the project is saved. After that they go next to it.
    pub recordings: PathBuf,
    pub previews: PathBuf,
    pub brushes: PathBuf,
    /// What went wrong, for sending to whoever can fix it.
    pub log: PathBuf,
}

impl Folders {
    pub fn standard() -> Folders {
        let base = directories::ProjectDirs::from("", "", "Live Animator").map_or_else(|| std::env::temp_dir().join("Live Animator"), |d| d.data_dir().to_owned());
        Folders::inside(&base)
    }
    pub fn inside(base: &Path) -> Folders {
        Folders { settings: base.join("settings.json"), recent: base.join("recent.json"), recovery: base.join("recovery"), recordings: base.join("Recordings"), previews: base.join("previews"), brushes: base.join("Brushes"), log: base.join("Live Animator log.txt") }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    /// Selects whatever is inside a loop drawn by hand.
    Lasso,
    /// Picks and drags single points.
    Points,
    Brush,
    /// Paints pixels, where the brush draws shapes.
    PixelBrush,
    Eraser,
    Line,
    Rectangle,
    Oval,
    Bucket,
    /// Lays gradients on shapes.
    Gradient,
    /// Picks up a color from the stage.
    Dropper,
    Text,
}

pub struct App {
    pub editor: Editor,
    /// When to look for work left by a crash again.
    look_again: Option<Instant>,
    pub(crate) autosave: Autosave,
    pub(crate) folders: Folders,
    pub(crate) user: Values,
    /// The settings changed since they were last saved.
    unsaved_settings: bool,
    pub(crate) merging: Merging,
    pub(crate) pen: Pen,
    pub(crate) copied: Option<Copied>,
    pub sources: Sources,
    pub(crate) imports: Vec<Import>,
    pub(crate) picker: BrushPicker,
    pub(crate) exporting: Option<Exporting>,
    pub(crate) previewed: Option<Preview>,
    pub(crate) last_export: Choice,
    /// Where files are being held over the window.
    pub(crate) files_over: Option<Pos2>,
    /// Frame rates the user has said not to change to: the project's, and the video's.
    pub(crate) kept_rates: Vec<(Rate, Rate)>,
    /// Keeps away from the real speakers and mouse, for tests.
    pub silent: bool,

    /// The scenes that are open, each inside the one before. Empty on the main timeline.
    pub inside: Vec<Inside>,
    /// The scene or file chosen in the library.
    pub(crate) chosen: Option<Id>,
    /// What's typed to find a scene in the list.
    pub(crate) scene_search: String,
    /// Selected items.
    pub selection: Vec<Id>,
    /// Selected shapes on the stage. Never at the same time as items.
    pub picked: Option<Picked>,
    /// Selected points on the stage.
    pub(crate) points: Option<Points>,
    pub(crate) spots: Spots,
    /// The shape groups that are open for changing what's inside, and the layer they're on. They only
    /// count while it's the current one.
    pub opened: (Id, Vec<Id>),
    /// The tweened drawing whose shapes can be changed one by one. Others move as a whole.
    pub(crate) shaping: Option<Id>,
    /// Whether the stage was used last, not the timeline. Select All and Copy go by it.
    pub(crate) on_stage: bool,
    /// The layer that new cels and shapes go on.
    pub layer: Id,
    /// Projects to open again, the newest first.
    pub(crate) recent: Vec<PathBuf>,
    /// Other layers selected by their names, along with the layer that was current then. They only
    /// count while it still is.
    pub(crate) more_layers: (Id, Vec<Id>),
    /// The cel that was just added. It's selected, but nobody chose it.
    pub(crate) fresh: Option<Id>,
    pub playhead: Tick,
    pub playing: Option<Playing>,
    pub(crate) recording: Option<Recording>,
    pub tool: Tool,
    pub edit: Edit,
    pub fill: Paint,
    pub line: Paint,
    /// Whether rectangles and ovals get each of them.
    pub(crate) with_fill: bool,
    pub(crate) with_line: bool,
    /// Whether swatches set the line color, not the fill.
    pub(crate) coloring_lines: bool,
    /// Which of a gradient's colors is being changed.
    pub(crate) color_stop: usize,
    /// Whose effects the properties panel shows.
    pub(crate) whose: Whose,
    /// Put the cursor in the selected title's text next.
    pub(crate) type_title: bool,
    /// The swatch being edited.
    pub(crate) swatch: Option<Id>,
    pub full_screen: bool,
    /// Whether the window really is full screen yet, which takes a moment.
    is_full: bool,

    /// A change still being dragged: its command and what it would do.
    pub(crate) trying: Option<(Command, Arc<Project>)>,
    pub(crate) drag: Option<Drag>,
    /// The layer, group, instance or scene being renamed, and the text so far.
    pub(crate) renaming: Option<(Id, String)>,
    pub(crate) view: View,
    pub(crate) stage: Stage,
    pub(crate) dialog: Option<Dialog>,
    pub(crate) asking: Option<Asking>,
    /// Something to tell the user, and when it was said.
    pub message: Option<(String, Instant)>,
    title: String,
    /// A right-click made with Control is still being held down.
    control_click: bool,
    side_button: SideButton,
    /// The user has already answered about unsaved work.
    pub(crate) may_close: bool,
}

impl Tool {
    /// Whether it selects whole things, and moves and resizes them.
    pub fn selects(self) -> bool {
        matches!(self, Tool::Select | Tool::Lasso)
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, folders: Folders, open: Option<PathBuf>) -> App {
        if let Some(gpu) = &cc.wgpu_render_state {
            let card = gpu.adapter.get_info();
            crate::log::add(&format!("Graphics: {} ({:?}, {:?}) {} {}", card.name, card.device_type, card.backend, card.driver, card.driver_info));
        }
        let user = settings::load(&folders.settings);
        theme::install(&cc.egui_ctx, &user);
        let editor = Editor::new(blank(&user));
        let left_behind = recovery::find(&folders.recovery);
        let picker = BrushPicker::open(&folders.brushes);
        let mut app = App {
            layer: editor.project().main.layers[0].id,
            more_layers: (Id(0), Vec::new()),
            points: None,
            spots: Spots::default(),
            opened: (Id(0), Vec::new()),
            fresh: None,
            recent: crate::recent::load(&folders.recent),
            editor,
            autosave: Autosave::start(&folders.recovery),
            look_again: None,
            folders,
            user,
            unsaved_settings: false,
            merging: Merging::default(),
            pen: Pen::start(),
            copied: None,
            sources: Sources::new(&cc.egui_ctx),
            imports: Vec::new(),
            picker,
            exporting: None,
            previewed: None,
            last_export: Choice::default(),
            files_over: None,
            kept_rates: Vec::new(),
            silent: false,
            inside: Vec::new(),
            chosen: None,
            selection: Vec::new(),
            picked: None,
            shaping: None,
            on_stage: true,
            playhead: Tick::ZERO,
            playing: None,
            recording: None,
            tool: Tool::Brush,
            edit: Edit::Move,
            fill: Paint::Color(Color([242, 100, 48, 255])),
            line: Paint::Color(Color([0, 0, 0, 255])),
            with_fill: true,
            with_line: true,
            coloring_lines: false,
            color_stop: 0,
            whose: Whose::default(),
            type_title: false,
            swatch: None,
            full_screen: false,
            is_full: false,
            trying: None,
            drag: None,
            renaming: None,
            scene_search: String::new(),
            view: View::default(),
            stage: Stage::default(),
            dialog: None,
            asking: None,
            message: None,
            title: String::new(),
            control_click: false,
            side_button: SideButton::default(),
            may_close: false,
        };
        if let Some(path) = open {
            app.open(&path);
        }
        if left_behind.is_empty() {
            app.look_again = Some(Instant::now() + recovery::QUIET + Duration::from_secs(2));
        } else {
            app.dialog = Some(Dialog::Recover(left_behind));
        }
        app
    }

    // ----- the project ----------------------------------------------------------------------------

    /// The project as it looks now, including a change still being dragged and strokes still
    /// being merged.
    pub fn project(&self) -> &Arc<Project> {
        let settled = self.merging.shown.as_ref().unwrap_or(self.editor.project());
        self.trying.as_ref().map_or(settled, |(_, p)| p)
    }
    /// Which timeline is being edited. `None` is the main one.
    pub fn which(&self) -> Option<Id> {
        self.inside.last().map(|i| i.scene)
    }
    pub fn timeline(&self) -> &Arc<Timeline> {
        let p = self.project();
        p.timeline(self.which()).unwrap_or(&p.main)
    }
    /// The same without any change still being dragged.
    pub(crate) fn settled_timeline(&self) -> &Arc<Timeline> {
        let p = self.merging.shown.as_ref().unwrap_or(self.editor.project());
        p.timeline(self.which()).unwrap_or(&p.main)
    }

    pub fn setting(&self, key: &str) -> i64 {
        settings::number(key, &self.editor.project().settings, &self.user)
    }
    /// The same for one that doesn't have to be whole.
    pub fn amount(&self, key: &str) -> f32 {
        settings::amount(key, &self.editor.project().settings, &self.user) as f32
    }
    pub fn is_on(&self, key: &str) -> bool {
        settings::is_on(key, &self.editor.project().settings, &self.user)
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.user.insert(key.to_owned(), value);
        self.unsaved_settings = true;
    }
    /// Changes a setting where it counts, which is in the project if that has its own value.
    pub(crate) fn set_here(&mut self, key: &str, value: Value) {
        let own = settings::find(key).is_some_and(|s| s.per_project) && self.project().settings.contains_key(key);
        if own {
            self.run(&Command::SetSetting { key: key.to_owned(), value: Some(value) });
        } else {
            self.set(key, value);
        }
    }

    /// Makes a change as one undo step.
    pub fn run(&mut self, command: &Command) {
        self.run_for(command);
    }

    /// The same, for when what it did matters.
    pub(crate) fn run_for(&mut self, command: &Command) -> Option<Changed> {
        self.finish_merging();
        self.trying = None;
        match self.editor.run(command) {
            Ok(done) => {
                if !done.items.is_empty() {
                    self.selection.clone_from(&done.items);
                    self.picked = None;
                    self.fresh = matches!(command, Command::NewCel { .. }).then(|| done.items[0]);
                }
                self.changed();
                if let Some(f) = done.frame {
                    self.go_to(f);
                }
                if let Some(new) = done.layer {
                    self.layer = new;
                }
                if let Command::PlaceMedia { media, .. } = command {
                    self.offer_rate(media);
                }
                Some(done)
            }
            Err(why) => {
                self.say(why.0);
                None
            }
        }
    }

    /// Shows what a change would do, without making it yet.
    pub(crate) fn try_out(&mut self, command: Command) {
        self.finish_merging();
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
        match self.trying.take() {
            Some((Command::Together(all), _)) if self.picked.is_some() => self.change_together(all),
            Some((Command::ChangeShapes { change, .. }, _)) => self.change_picked(change),
            Some((command, _)) => self.run(&command),
            None => {}
        }
    }

    /// Call after anything alters the project, undo included.
    pub(crate) fn changed(&mut self) {
        let project = self.editor.project().clone();
        self.autosave.changed(project.clone(), self.editor.path.clone());
        self.sources.sync(&project.media, self.editor.path.as_deref());
        self.leave_missing_scenes();
        // Strokes still being merged count too: their cels can already be clicked.
        let timeline = self.settled_timeline().clone();
        self.selection = timeline.find_all(&self.selection).iter().map(|(_, i)| i.id).collect();
        if timeline.layer(self.layer).is_none() {
            self.layer = timeline.layers[0].id;
        }
        self.chosen = self.chosen.filter(|id| project.scene(*id).is_some() || project.media(*id).is_some());
        self.swatch = self.swatch.filter(|id| project.palette.iter().any(|s| s.id == *id));
        // A paint tied to a swatch that's gone falls back to a plain color.
        for paint in [&mut self.fill, &mut self.line] {
            if let Paint::Swatch(id) = paint
                && !project.palette.iter().any(|s| s.id == *id && s.locked)
            {
                *paint = Paint::Color(engine::palette::color_of(&project.palette, paint));
            }
        }
    }

    pub(crate) fn say(&mut self, what: impl Into<String>) {
        self.message = Some((what.into(), Instant::now()));
    }

    /// Every selected layer from the top down, which always includes the current one.
    pub fn layers(&self) -> Vec<Id> {
        let (with, more) = &self.more_layers;
        let chosen = |id: Id| id == self.layer || (*with == self.layer && more.contains(&id));
        self.timeline().layers.iter().map(|l| l.id).filter(|id| chosen(*id)).collect()
    }

    /// Selects a layer by its name. Shift takes in everything from the current one, and Command adds
    /// or takes out just that one.
    pub(crate) fn choose_layer(&mut self, id: Id, keys: egui::Modifiers) {
        let mut chosen = self.layers();
        if keys.shift {
            let all: Vec<Id> = self.timeline().layers.iter().map(|l| l.id).collect();
            let at = |id: Id| all.iter().position(|l| *l == id).unwrap_or(0);
            let (a, b) = (at(self.layer), at(id));
            chosen = all[a.min(b)..=a.max(b)].to_vec();
        } else if keys.command && !chosen.contains(&id) {
            chosen.push(id);
        } else if keys.command && chosen.len() > 1 {
            chosen.retain(|l| *l != id);
            if id == self.layer {
                self.layer = chosen[0];
            }
        } else {
            (self.layer, chosen) = (id, vec![id]);
        }
        self.more_layers = (self.layer, chosen);
        // From here on, it's about the layers.
        self.selection.clear();
    }

    // ----- time -----------------------------------------------------------------------------------

    pub fn frame(&self) -> i64 {
        self.project().rate.frame_at(self.playhead)
    }
    pub fn go_to(&mut self, frame: i64) {
        self.playhead = self.project().rate.frames(frame.max(0));
        self.follow_outside();
        self.view.follow = true;
        self.jumped();
    }
    pub(crate) fn last_frame(&self) -> i64 {
        let p = self.project();
        (p.rate.count(self.timeline().last_end()) - 1).max(0)
    }
    /// The start of the next or previous cel on the current layer.
    pub(crate) fn neighbor(&self, forward: bool) -> i64 {
        let p = self.project();
        let Some(layer) = self.timeline().layer(self.layer) else { return self.frame() };
        // Every cel in a group is one, and so are the keyframes of a tween.
        let within = |i: &engine::Item| {
            let cels = i.cels().into_iter().map(|c| c.at);
            let keys = i.motion().into_iter().flat_map(|m| m.keys.iter().map(|k| k.at));
            let all: Vec<Tick> = cels.chain(keys).chain([Tick::ZERO]).filter(|at| *at < i.len).map(|at| i.start + at).collect();
            all
        };
        let starts = layer.items.iter().flat_map(within).map(|t| p.rate.frame_at(t));
        let now = self.frame();
        let found = if forward { starts.filter(|f| *f > now).min() } else { starts.filter(|f| *f < now).max() };
        found.unwrap_or(now)
    }

    pub(crate) fn set_full_screen(&mut self, on: bool, ctx: &egui::Context) {
        self.full_screen = on;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(on));
    }

    // ----- files ----------------------------------------------------------------------------------

    /// Swaps in another project and starts a fresh recovery file for it.
    pub(crate) fn show_project(&mut self, editor: Editor) {
        self.stop();
        self.finish_merging();
        let old = std::mem::replace(&mut self.autosave, Autosave::start(&self.folders.recovery));
        old.finish();
        self.layer = editor.project().main.layers[0].id;
        self.editor = editor;
        self.selection.clear();
        self.inside.clear();
        self.drop_gesture();
        self.fit_stage();
        (self.picked, self.points, self.chosen, self.swatch) = (None, None, None, None);
        (self.trying, self.drag, self.renaming) = (None, None, None);
        self.kept_rates.clear();
        if self.exporting.is_some() && self.export_name().is_none() {
            self.cancel_export();
        }
        self.drop_preview();
        self.sources.clear();
        self.sources.sync(&self.editor.project().media, self.editor.path.as_deref());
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
            Then::Open => self.ask(Ask::Open),
            Then::OpenThis(path) => self.open(&path),
            Then::Quit => {
                self.may_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    pub fn open(&mut self, path: &Path) {
        if fla::is_fla(path) {
            return self.convert(path);
        }
        match file::open(path) {
            Ok(project) => {
                self.show_project(Editor::opened(project, path.to_owned()));
                self.remember(path);
            }
            Err(why) => self.dialog = Some(Dialog::Problem(why.to_string())),
        }
    }

    /// Saves, asking where if it has to, and then does `then`.
    pub(crate) fn save(&mut self, elsewhere: bool, then: Option<Then>, ctx: &egui::Context) {
        let Some(path) = self.editor.path.clone().filter(|_| !elsewhere) else { return self.ask(Ask::Save(then)) };
        if self.save_to(&path)
            && let Some(then) = then
        {
            self.go_on(then, ctx);
        }
    }

    /// `false` if it couldn't be saved.
    pub fn save_to(&mut self, path: &Path) -> bool {
        self.finish_merging();
        let project = self.editor.project().clone();
        match file::save(&project, path) {
            Ok(()) => {
                self.editor.mark_saved(project, path.to_owned());
                self.autosave.saved();
                self.remember(path);
                self.say("Saved.");
                true
            }
            Err(why) => {
                self.dialog = Some(Dialog::Problem(format!("It couldn't be saved. {why}")));
                false
            }
        }
    }

    /// Looks for work left by a crash once more, some time after starting. An app that was only just
    /// force quit can still seem to be open before that. Recovering replaces what's open, so it waits
    /// until none of that is unsaved.
    fn look_again(&mut self, ctx: &egui::Context) {
        let Some(when) = self.look_again else { return };
        let wait = when.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            ctx.request_repaint_after(wait);
        } else if self.dialog.is_none() && self.playing.is_none() && !self.editor.unsaved() {
            self.look_again = None;
            let found = recovery::find(&self.folders.recovery);
            if !found.is_empty() {
                self.dialog = Some(Dialog::Recover(found));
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

    fn save_settings(&mut self) {
        self.unsaved_settings = false;
        if let Err(why) = settings::save(&self.folders.settings, &self.user) {
            self.say(format!("Your settings couldn't be saved. {why}"));
        }
    }

    /// How many cels are in the selection, counting those inside groups.
    pub(crate) fn selected_cels(&self) -> usize {
        self.selected().map(|i| i.cels().len()).sum()
    }
}

fn blank(user: &Values) -> Project {
    let number = |key| settings::number(key, &Values::new(), user);
    let rate = u32::try_from(number(settings::NEW_RATE)).ok().and_then(Rate::whole).or(Rate::whole(24));
    let size = |key| u32::try_from(number(key)).unwrap_or(1080);
    Project::new(rate.unwrap_or(Rate::COMMON[2]), (size(settings::NEW_WIDTH), size(settings::NEW_HEIGHT)))
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.side_button.change(&mut input.events, Side::take(), ctx.input(|i| i.modifiers));
        // A pen can't be held as still as a mouse, or tapped twice as fast.
        let (still, quick) = if self.pen.is_near() { (12.0, 0.5) } else { (6.0, 0.3) };
        ctx.options_mut(|o| (o.input_options.max_click_dist, o.input_options.max_double_click_delay) = (still, quick));
        if cfg!(target_os = "macos") {
            crate::menus::control_clicks(&mut input.events, &mut self.control_click);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_merging(&ctx);
        self.poll_imports();
        self.poll_brushes();
        self.poll_export();
        self.dropped_files(&ctx);
        self.tick(&ctx);
        self.look_again(&ctx);
        self.drop_stale_picks();
        self.drop_stale_groups();

        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing {
            self.stop();
            self.finish_merging();
        }
        if closing && self.export_name().is_some() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.may_close = false;
            self.dialog = Some(Dialog::StillExporting);
        } else if closing && !self.may_close && self.editor.unsaved() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::Unsaved(Then::Quit));
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.drag.take().is_some() || self.drop_gesture() {
                self.trying = None;
            } else if self.full_screen {
                self.set_full_screen(false, &ctx);
            } else if self.dialog.is_none() && self.asking.is_none() && self.renaming.is_none() && !ctx.text_edit_focused() {
                if self.edit != Edit::Move {
                    self.edit = Edit::Move;
                } else if self.selection.is_empty() && self.picked.is_none() && self.points.is_none() {
                    // One step out at a time.
                    if !self.leave_group() && self.shaping.take().is_none() {
                        self.leave_scene();
                    }
                } else {
                    self.selection.clear();
                    (self.picked, self.points) = (None, None);
                }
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
        self.poll_asking(frame, &ctx);
        if self.unsaved_settings && !ctx.input(|i| i.pointer.any_down()) {
            self.save_settings();
        }

        let title = format!("{}{} – Live Animator", self.editor.name(), if self.editor.unsaved() { " (unsaved)" } else { "" });
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn on_exit(&mut self) {
        self.stop();
        self.cancel_export();
        self.drop_preview();
        self.finish_merging();
        if self.unsaved_settings {
            self.save_settings();
        }
        // If the user didn't choose to drop their changes, the recovery file stays, and the
        // next launch offers them back. This covers quitting from the Dock or shutting down.
        if self.may_close || !self.editor.unsaved() {
            self.autosave.saved();
        }
        // The app may end without cleaning up after this, so see it through now.
        self.autosave.settle(Duration::from_secs(5));
    }
}
