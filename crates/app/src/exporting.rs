//! Exporting to files, and quick previews. Both run in the background, one at a time.

use crate::app::App;
use crate::ask::Ask;
use crate::dialogs::Dialog;
use crate::theme::colors;
use eframe::egui::{self, RichText};
use engine::settings::{EXPORT_HIDDEN, Value};
use engine::{Command, Drawing, Id, Media, Picture, Placed, Project, Still, Tick, evaluate_in};
use export::{Job, Limits, Progress, Quality, Stopped, What};
use geom::{Affine, Rect, Vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Mp4,
    Swf,
    Png,
    Jpg,
}

impl Format {
    const ALL: [(Format, &'static str, &'static str); 4] = [
        (Format::Mp4, "MP4 video", "For YouTube and nearly everything else."),
        (Format::Swf, "SWF", "For Flash and Ruffle. Drawings stay sharp at any size."),
        (Format::Png, "PNG picture", "The frame at the playhead, with exact colors."),
        (Format::Jpg, "JPG picture", "The frame at the playhead, as a smaller file."),
    ];
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Format::Mp4 => "mp4",
            Format::Swf => "swf",
            Format::Png => "png",
            Format::Jpg => "jpg",
        }
    }
}

/// What was picked in the export window. It's kept for the next time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub format: Format,
    /// How big, in percent of the stage.
    pub size: u32,
    /// Includes hidden layers.
    pub hidden: bool,
    /// Turns video into pictures in an SWF. Otherwise it's left out.
    pub video: bool,
}

impl Default for Choice {
    fn default() -> Choice {
        Choice { format: Format::Mp4, size: 100, hidden: false, video: true }
    }
}

/// The export window.
pub struct Sheet {
    pub choice: Choice,
    /// What an SWF would do differently, and which choice of hidden layers that's for.
    limits: Option<(bool, Limits)>,
}

/// Something being made in the background.
pub struct Exporting {
    progress: Arc<Progress>,
    done: Receiver<Result<(), Stopped>>,
    /// The preview being made, or nothing for a file.
    preview: Option<Preview>,
    to: PathBuf,
}

/// A quick video of a timeline that plays in its place.
pub struct Preview {
    /// Exactly what it shows. Any change to the project makes it out of date.
    project: Arc<Project>,
    which: Option<Id>,
    /// The part of the timeline's own space that it covers.
    area: Rect,
    path: PathBuf,
    /// Known once it's finished.
    media: Option<Media>,
}

/// The longest side of a preview, in pixels.
const PREVIEW_SIZE: f32 = 960.0;

impl Drop for Preview {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl App {
    pub(crate) fn open_export(&mut self) {
        self.stop();
        let choice = Choice { hidden: self.is_on(EXPORT_HIDDEN), ..self.last_export };
        self.dialog = Some(Dialog::Export(Sheet { choice, limits: None }));
    }

    /// Returns whether to export, or to close the window, or neither.
    pub(crate) fn export_ui(&self, ui: &mut egui::Ui, sheet: &mut Sheet) -> Option<bool> {
        ui.set_width(460.0);
        ui.heading("Export");
        ui.add_space(8.0);
        let choice = &mut sheet.choice;
        for (format, name, help) in Format::ALL {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(110.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(110.0);
                    ui.radio_value(&mut choice.format, format, name);
                });
                ui.label(RichText::new(help).weak());
            });
        }
        ui.add_space(10.0);
        let stage = self.project().stage;
        if choice.format != Format::Swf {
            ui.horizontal(|ui| {
                let label = ui.label("Size").id;
                let name = |percent: u32| {
                    let (w, h) = scaled(stage, percent);
                    format!("{w} × {h}{}", if percent == 100 { " (stage)" } else { "" })
                };
                let list = egui::ComboBox::from_id_salt("export size").selected_text(name(choice.size)).show_ui(ui, |ui| {
                    for percent in [200, 150, 100, 75, 50, 25] {
                        ui.selectable_value(&mut choice.size, percent, name(percent));
                    }
                });
                list.response.labelled_by(label);
            });
        }
        ui.checkbox(&mut choice.hidden, "Include hidden layers").on_hover_text("Their sound comes back too. Otherwise, hidden layers are left out.");
        let mut stops = false;
        if choice.format == Format::Swf {
            if sheet.limits.as_ref().is_none_or(|(hidden, _)| *hidden != choice.hidden) {
                sheet.limits = Some((choice.hidden, export::limits(self.editor.project(), choice.hidden)));
            }
            if let Some((_, l)) = &sheet.limits {
                stops = l.stops.is_some();
                swf_notes(ui, l, &mut choice.video);
            }
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let export = ui.add_enabled(!stops, egui::Button::new("Export…")).clicked();
            let cancel = ui.button("Cancel").clicked();
            if export { Some(true) } else { cancel.then_some(false) }
        })
        .inner
    }

    /// Goes on to ask where the file should go.
    pub(crate) fn choose_export(&mut self, choice: Choice) {
        self.last_export = choice;
        if choice.hidden != self.is_on(EXPORT_HIDDEN) {
            let value = Value::Toggle(choice.hidden);
            if self.editor.project().settings.contains_key(EXPORT_HIDDEN) {
                self.run(&Command::SetSetting { key: EXPORT_HIDDEN.into(), value: Some(value) });
            } else {
                self.set(EXPORT_HIDDEN, value);
            }
        }
        self.ask(Ask::Export(choice));
    }

    /// Starts making a file. What's in the project now is what gets exported, even if it changes
    /// in the meantime.
    pub fn export(&mut self, choice: Choice, to: &Path) {
        if self.exporting.as_ref().is_some_and(|e| e.preview.is_none()) {
            return self.say("Another export is still going.");
        }
        self.finish_merging();
        let size = scaled(self.project().stage, choice.size);
        let (which, at) = self.showing();
        let (which, what) = match choice.format {
            Format::Mp4 => (None, What::Mp4 { size, quality: Quality::Best }),
            Format::Swf => (None, What::Swf { video: choice.video }),
            Format::Png | Format::Jpg => (which, What::Picture { at, size }),
        };
        let job = Job { project: self.editor.project().clone(), saved: self.editor.path.clone(), which, area: None, hidden: choice.hidden, what, to: to.to_owned() };
        self.start_export(job, None);
    }

    fn start_export(&mut self, job: Job, preview: Option<Preview>) {
        self.cancel_export();
        let (send, done) = channel();
        let progress = Arc::new(Progress::default());
        let (theirs, wake, to) = (progress.clone(), self.sources.wake.clone(), job.to.clone());
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| export::run(&job, &theirs)));
            let _ = send.send(result.unwrap_or_else(|_| Err(Stopped::Failed("Something went wrong inside the export.".into()))));
            wake();
        });
        self.exporting = Some(Exporting { progress, done, preview, to });
    }

    /// Whether a file or a preview is being made.
    pub fn is_exporting(&self) -> bool {
        self.exporting.is_some()
    }
    /// The name of the file being made, if it isn't a preview.
    pub(crate) fn export_name(&self) -> Option<String> {
        self.exporting.as_ref().filter(|e| e.preview.is_none()).map(|e| e.to.file_name().unwrap_or_default().to_string_lossy().into_owned())
    }

    /// Stops what's being made and waits until its unfinished file is gone.
    pub(crate) fn cancel_export(&mut self) {
        if let Some(e) = self.exporting.take() {
            e.progress.cancel();
            let _ = e.done.recv_timeout(Duration::from_secs(5));
        }
    }

    pub(crate) fn poll_export(&mut self) {
        let Some(e) = &self.exporting else { return };
        let result = match e.done.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(Stopped::Failed("It stopped by itself.".into())),
        };
        let name = self.export_name();
        let Some(e) = self.exporting.take() else { return };
        match (result, e.preview, name) {
            (Ok(()), Some(p), _) => self.show_preview(p),
            (Ok(()), None, name) => self.say(format!("Exported {}.", name.unwrap_or_default())),
            (Err(Stopped::Canceled), ..) => {}
            (Err(Stopped::Failed(why)), Some(_), _) => self.dialog = Some(Dialog::Problem(format!("The preview couldn't be made. {why}"))),
            (Err(Stopped::Failed(why)), None, name) => self.dialog = Some(Dialog::Problem(format!("{} couldn't be exported. {why}", name.unwrap_or_default()))),
        }
    }

    /// How it's going, with a button to stop it.
    pub(crate) fn export_status(&mut self, ui: &mut egui::Ui) {
        let Some(e) = &self.exporting else { return };
        let what = self.export_name().map_or_else(|| "Making a preview".to_owned(), |n| format!("Exporting {n}"));
        let part = e.progress.part();
        ui.ctx().request_repaint_after(Duration::from_millis(100));
        if ui.button("Stop").on_hover_text("Stop making it. Nothing is saved.").clicked() {
            self.cancel_export();
            return;
        }
        ui.add(egui::ProgressBar::new(part).desired_width(90.0).desired_height(8.0));
        ui.label(format!("{what} {:.0}%", part * 100.0));
    }

    /// The timeline that the stage shows whole, and the moment on it. While a scene is open in
    /// place, that's the one it's placed on.
    fn showing(&self) -> (Option<Id>, Tick) {
        let n = self.first_in_place();
        let which = n.checked_sub(1).map(|n| self.inside[n].scene);
        (which, self.inside.get(n).map_or(self.playhead, |i| i.outer_playhead))
    }

    // ----- previews -------------------------------------------------------------------------------

    /// Makes a quick video of the timeline being edited and plays it, or plays the one there is.
    pub fn preview(&mut self) {
        if self.end() == Tick::ZERO {
            return self.say("There's nothing to preview yet.");
        }
        if self.export_name().is_some() {
            return self.say("The preview has to wait until the export is done.");
        }
        self.stop();
        self.finish_merging();
        if self.preview_now().is_some() {
            self.playhead = Tick::ZERO;
            return self.play();
        }
        self.drop_preview();
        let project = self.editor.project().clone();
        let which = self.which();
        let area = match which {
            None => Rect::new(0.0, 0.0, project.stage.0 as f32, project.stage.1 as f32),
            Some(_) => covered(&export::finished(&project, false), which),
        };
        let folder = &self.folders.previews;
        if let Err(why) = std::fs::create_dir_all(folder) {
            return self.say(format!("The preview can't be saved. {why}"));
        }
        clear_old(folder);
        let path = folder.join(format!("{} {}.mp4", std::process::id(), Id::new().0));
        let size = area.max - area.min;
        let scale = (PREVIEW_SIZE / size.x.max(size.y)).min(1.0);
        let small = ((size.x * scale).ceil() as u32, (size.y * scale).ceil() as u32);
        let what = What::Mp4 { size: small, quality: Quality::Draft };
        let job = Job { project: project.clone(), saved: self.editor.path.clone(), which, area: Some(area), hidden: false, what, to: path.clone() };
        self.start_export(job, Some(Preview { project, which, area, path, media: None }));
    }

    fn show_preview(&mut self, mut p: Preview) {
        let opened = media::open(&p.path).and_then(|s| Ok((media::describe(&p.path, &s)?, s)));
        let media = match opened {
            Ok((media, source)) => {
                self.sources.pool.add(&media, source);
                media
            }
            Err(why) => return self.say(format!("The preview can't be shown. {why}")),
        };
        p.media = Some(media);
        self.previewed = Some(p);
        if self.preview_now().is_none() {
            return self.say("The project changed while the preview was being made. Make another to see it.");
        }
        // Not in the middle of something else.
        if self.dialog.is_none() && !self.drawing_now() && self.recording.is_none() {
            self.stop();
            self.playhead = Tick::ZERO;
            self.play();
        }
    }

    pub(crate) fn drop_preview(&mut self) {
        if let Some(m) = self.previewed.take().and_then(|p| p.media.clone()) {
            self.sources.pool.forget(m.id);
            self.sources.frames.forget(m.id);
        }
    }

    /// The preview of what's open, if it's still right.
    pub fn preview_now(&self) -> Option<&Preview> {
        self.previewed.as_ref().filter(|p| p.which == self.which() && Arc::ptr_eq(&p.project, self.project()))
    }

    /// Whether the stage is showing a preview.
    pub fn is_previewing(&self) -> bool {
        self.playing.is_some() && self.recording.is_none() && self.preview_now().is_some()
    }

    /// The preview's picture for a moment.
    pub(crate) fn preview_picture(&self, t: Tick) -> Option<Picture> {
        let p = self.preview_now()?;
        let media = p.media.as_ref()?;
        let rate = p.project.rate;
        let at = media.inside_picture(rate.frames(rate.frame_at(t)));
        let size = p.area.max - p.area.min;
        let fit = Affine::scale(size.x / media.size.0.max(1) as f32, size.y / media.size.1.max(1) as f32);
        let place = Affine::translate(p.area.min.x, p.area.min.y).mul(&fit);
        // The same moment is the same drawing, so the stage isn't redrawn for nothing.
        let drawing = Drawing { id: Id(-(media.id.0 ^ at.0).abs()), art: engine::project::Art::Over { still: Still { media: media.id, at, size: media.size, place }, shapes: Vec::new() } };
        let id = drawing.id;
        Some(Picture {
            stage: p.project.stage,
            background: p.project.background,
            palette: p.project.palette.clone(),
            drawings: vec![Placed::new(Arc::new(drawing), self.within(), id)],
            groups: Vec::new(),
        })
    }
}

fn swf_notes(ui: &mut egui::Ui, l: &Limits, video: &mut bool) {
    let c = colors(ui);
    if l.video {
        ui.checkbox(video, "Turn video into pictures").on_hover_text("SWF can't hold modern video. This puts in a picture for every frame, so the file gets big. Otherwise, video is left out.");
    }
    ui.add_space(6.0);
    if let Some(why) = &l.stops {
        ui.colored_label(c.playhead, why);
    }
    if let Some(names) = l.uneven.as_ref().filter(|_| *video) {
        ui.label(format!("The timing may be a little off in {names}, because its frame rate or speed doesn't match the project."));
    }
    if let Some(names) = &l.baked {
        ui.label(format!("SWF doesn't have every effect. These become pictures: {names}."));
    }
    if l.video || l.baked.is_some() {
        ui.label(RichText::new("Only the SWF is different. Your project stays as it is.").weak());
    }
}

fn scaled(stage: (u32, u32), percent: u32) -> (u32, u32) {
    let side = |n: u32| (n * percent / 100).max(1);
    (side(stage.0), side(stage.1))
}

/// Everywhere a scene ever draws, with some room for blurs and glows. A scene can be anywhere, not
/// only where the stage is.
fn covered(project: &Project, which: Option<Id>) -> Rect {
    const ROOM: f32 = 40.0;
    const MOST: f32 = 4096.0;
    let end = project.timeline(which).map_or(Tick::ZERO, |t| t.end());
    let mut all = Rect::EMPTY;
    for n in 0..project.rate.count(end) {
        all = all.union(&engine::scene::bounds_of(&evaluate_in(project, which, project.rate.frames(n)).drawings));
    }
    if all.is_empty() {
        return Rect::new(0.0, 0.0, project.stage.0 as f32, project.stage.1 as f32);
    }
    let all = all.inflate(ROOM);
    let (min, max) = (Vec2::new(all.min.x.floor(), all.min.y.floor()), Vec2::new(all.max.x.ceil(), all.max.y.ceil()));
    let size = max - min;
    if size.x <= MOST && size.y <= MOST {
        return Rect { min, max };
    }
    // Far too big, so only the middle.
    let (middle, half) = (all.center(), Vec2::new(size.x.min(MOST), size.y.min(MOST)) * 0.5);
    Rect { min: middle - half, max: middle + half }
}

/// Deletes previews left behind by a crash. Another window may still be using new ones.
fn clear_old(folder: &Path) {
    const OLD: Duration = Duration::from_hours(24);
    for f in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let old = f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > OLD));
        if old && f.path().extension().is_some_and(|e| e == "mp4" || e == "part") {
            let _ = std::fs::remove_file(f.path());
        }
    }
}
