//! Bringing files into the project: from the menu, dropped on the window, or dragged out of the
//! library.

use crate::app::App;
use crate::icons;
use crate::parts::{Mark, button, nothing, row};
use crate::ask::Ask;
use crate::dialogs::{Dialog, Then};
use crate::timeline::Drag;
use crate::theme::colors;
use eframe::egui::{self, Pos2, RichText};
use engine::{Command, Id, Media, MediaKind, Onto, Rate, Tick};
use media::{SharedSource, State, Wake};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Where files go once they've been read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    Library,
    /// At the playhead, where there's room.
    Playhead,
    Timeline { layer: Id, at: Tick, onto: Onto },
    /// Takes the place of a file that's missing or has moved.
    Replace(Id),
}

struct Loaded {
    media: Vec<(Media, Option<SharedSource>)>,
    /// Names, and why they can't be used.
    failed: Vec<(String, String)>,
}

pub struct Import {
    done: Receiver<Loaded>,
    to: To,
    count: usize,
}

impl App {
    pub(crate) fn choose_files(&mut self, to: To) {
        self.ask(Ask::Import(to));
    }

    /// Reads files in the background, then adds them.
    pub fn import(&mut self, paths: Vec<PathBuf>, to: To) {
        if paths.is_empty() {
            return;
        }
        let project = self.editor.project().clone();
        let (send, done) = channel();
        let (count, wake): (usize, Wake) = (paths.len(), self.sources.wake.clone());
        std::thread::spawn(move || {
            let mut loaded = Loaded { media: Vec::new(), failed: Vec::new() };
            for path in paths {
                // One that's in the library already is used again.
                let had = project.media.iter().find(|m| m.path == path).filter(|_| !matches!(to, To::Replace(_)));
                if let Some(m) = had {
                    loaded.media.push(((**m).clone(), None));
                    continue;
                }
                match media::open(&path).and_then(|s| Ok((media::describe(&path, &s)?, s))) {
                    Ok((m, source)) => loaded.media.push((m, Some(source))),
                    Err(why) => loaded.failed.push((path.file_name().unwrap_or_default().to_string_lossy().into_owned(), why)),
                }
            }
            let _ = send.send(loaded);
            wake();
        });
        self.imports.push(Import { done, to, count });
    }

    pub fn is_importing(&self) -> bool {
        !self.imports.is_empty()
    }

    /// What to say while files are being read.
    pub(crate) fn import_status(&self) -> Option<String> {
        if self.picker.is_reading() {
            return Some("Importing brushes…".into());
        }
        let n: usize = self.imports.iter().map(|i| i.count).sum();
        (n > 0).then(|| format!("Importing {n} {}…", if n == 1 { "file" } else { "files" }))
    }

    pub(crate) fn poll_imports(&mut self) {
        // Not in the middle of a drag, which this would end.
        if self.drawing_now() || self.drag.is_some() {
            return;
        }
        let mut n = 0;
        while n < self.imports.len() {
            match self.imports[n].done.try_recv() {
                Ok(loaded) => {
                    let to = self.imports.remove(n).to;
                    self.finish_import(loaded, to);
                }
                Err(TryRecvError::Empty) => n += 1,
                Err(TryRecvError::Disconnected) => drop(self.imports.remove(n)),
            }
        }
    }

    fn finish_import(&mut self, loaded: Loaded, to: To) {
        for (m, source) in &loaded.media {
            if let Some(s) = source {
                self.sources.pool.add(m, s.clone());
            }
        }
        let media: Vec<Media> = loaded.media.into_iter().map(|(m, _)| m).collect();
        if let Some(last) = media.last() {
            let count = media.len();
            self.chosen = Some(last.id);
            match to {
                To::Library => {
                    self.run(&Command::AddMedia(media));
                    self.say(if count == 1 { "It's under Media. Drag it to the timeline to use it." } else { "They're under Media. Drag them to the timeline to use them." });
                }
                To::Playhead => self.place(media, self.layer, self.playhead, Onto::FreeSpace),
                To::Timeline { layer, at, onto } => {
                    // The layer can have been deleted while the files were being read.
                    let layer = if self.timeline().layer(layer).is_some() { layer } else { self.layer };
                    self.place(media, layer, at, onto);
                }
                To::Replace(old) => {
                    if let Some(new) = media.into_iter().next() {
                        self.chosen = Some(old);
                        self.replace_media(old, new);
                    }
                }
            }
        }
        if !loaded.failed.is_empty() {
            let list: Vec<String> = loaded.failed.iter().map(|(name, why)| format!("{name}: {why}")).collect();
            self.dialog = Some(Dialog::Problem(format!("Some files couldn't be imported.\n\n{}", list.join("\n"))));
        }
    }

    fn replace_media(&mut self, old: Id, new: Media) {
        let project = self.editor.project();
        let Some(was) = project.media(old) else { return };
        if was.kind != new.kind || new.sounds < was.sounds {
            let kind = if was.kind == new.kind { "file with sound" } else { kind_name(was.kind) };
            return self.say(format!("That can't stand in for {}. Pick another {kind}.", was.name));
        }
        self.run(&Command::ChangeMedia(Media { id: old, ..new }));
    }

    pub(crate) fn place(&mut self, media: Vec<Media>, layer: Id, at: Tick, onto: Onto) {
        self.run(&Command::PlaceMedia { media, layer, at, skip: Tick::ZERO, onto });
        self.follow_selected();
    }

    /// Makes the layer of what was just placed the current one. Of a picture and its sounds, only
    /// the picture stays selected, because the rest go wherever it does.
    pub(crate) fn follow_selected(&mut self) {
        let links: Vec<Option<Id>> = self.selected().map(|i| i.link).collect();
        if links.first().is_some_and(|first| first.is_some() && links.iter().all(|l| l == first)) {
            self.selection.truncate(1);
        }
        if let Some(n) = self.selection.first().and_then(|id| self.timeline().item(*id)).map(|(n, _)| n) {
            self.layer = self.timeline().layers[n].id;
        }
    }

    /// Asks about a video whose frame rate isn't the project's. It's only asked once for each rate.
    pub(crate) fn offer_rate(&mut self, media: &[Media]) {
        let ours = self.project().rate;
        let differs = |r: Rate| (r.fps() - ours.fps()).abs() > 0.001 && !self.kept_rates.contains(&(ours, r));
        if let Some((name, rate)) = media.iter().find_map(|m| Some((m.name.clone(), m.rate.map(Rate::usual).filter(|r| differs(*r))?)))
            && self.dialog.is_none()
        {
            self.dialog = Some(Dialog::Rates { name, rate });
        }
    }

    // ----- dropping files on the window -----------------------------------------------------------

    /// Where files held over the window are.
    fn files_at(&self, ctx: &egui::Context) -> Option<Pos2> {
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        if self.silent {
            return pointer;
        }
        // The window isn't told where the mouse is during these drags, so ask the system.
        system_pointer(ctx).or(pointer)
    }

    pub(crate) fn dropped_files(&mut self, ctx: &egui::Context) {
        let (held, dropped, keys) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone(), i.modifiers));
        self.files_over = None;
        if held {
            self.files_over = self.files_at(ctx);
            ctx.request_repaint();
        }
        let paths: Vec<PathBuf> = dropped.iter().map(|f| f.path().to_owned()).filter(|p| p.is_absolute()).collect();
        if paths.is_empty() || self.dialog.is_some() {
            return;
        }
        let (brushes, paths): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| p.extension().is_some_and(|e| brushes::FILES.iter().any(|a| e.eq_ignore_ascii_case(a))));
        if !brushes.is_empty() {
            self.import_brushes(brushes);
        }
        if paths.is_empty() {
            return;
        }
        if let Some(project) = paths.iter().find(|p| p.extension().is_some_and(|e| e == engine::file::EXTENSION) || fla::is_fla(p)) {
            return self.unless_unsaved(Then::OpenThis(project.clone()), ctx);
        }
        let to = match self.files_at(ctx) {
            Some(p) => match self.timeline_place(p, keys) {
                Some((layer, at, onto)) => To::Timeline { layer, at, onto },
                None if self.stage_area().contains(p) => To::Playhead,
                None => To::Library,
            },
            None => To::Playhead,
        };
        self.import(paths, to);
    }

    // ----- the library ----------------------------------------------------------------------------

    pub(crate) fn media_library(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let project = self.project().clone();
        if project.media.is_empty() {
            nothing(ui, icons::media(MediaKind::Image), "Drop videos, sounds and pictures anywhere on the window.");
        }
        for m in &project.media {
            let missing = match self.sources.pool.state(m.id) {
                State::Missing(why) => Some(why),
                _ => None,
            };
            let mut name = RichText::new(&m.name);
            if missing.is_some() {
                name = name.color(c.playhead).strikethrough();
            }
            // The same color as its clips on the timeline.
            let color = match m.kind {
                _ if missing.is_some() => c.playhead,
                MediaKind::Video => c.video,
                MediaKind::Audio => c.sound,
                MediaKind::Image => c.image,
            };
            let mark = if self.chosen == Some(m.id) { Mark::Chosen } else { Mark::None };
            let r = row(ui, (icons::media(m.kind), color), name, mark, egui::Sense::click_and_drag());
            if r.clicked() || r.drag_started() {
                self.chosen = Some(m.id);
            }
            if r.drag_started() {
                self.stop();
                self.drag = Some(Drag::New { media: m.id });
            }
            r.context_menu(|ui| self.media_menu(ui, m));
            r.on_hover_text(missing.map_or_else(|| m.path.display().to_string(), |why| format!("{why}\n{}", m.path.display())));
        }
        let Some(m) = self.chosen.and_then(|id| project.media(id)) else { return };
        ui.add_space(4.0);
        if let State::Missing(why) = self.sources.pool.state(m.id) {
            ui.colored_label(c.playhead, why);
            if ui.button("Find File…").clicked() {
                self.choose_files(To::Replace(m.id));
            }
        } else if button(ui, icons::PLUS, "Place").on_hover_text("Add it at the playhead, or drag it to the timeline").clicked() {
            self.stop();
            self.place(vec![m.clone()], self.layer, self.playhead, Onto::FreeSpace);
        }
        ui.label(RichText::new(details(m)).weak());
    }

    fn media_menu(&mut self, ui: &mut egui::Ui, m: &Media) {
        if crate::parts::menu_item(ui, icons::FIND, "Find File…", true).on_hover_text("Use another file in its place").clicked() {
            ui.close();
            self.choose_files(To::Replace(m.id));
        }
        if crate::parts::menu_item(ui, icons::TRASH, "Remove from Library", true).clicked() {
            ui.close();
            self.run(&Command::DeleteMedia(m.id));
        }
    }
}

fn kind_name(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Video => "video",
        MediaKind::Audio => "sound",
        MediaKind::Image => "image",
    }
}

fn details(m: &Media) -> String {
    let size = format!("{} × {}", m.size.0, m.size.1);
    let s = m.len.seconds();
    let long = if s < 60.0 { format!("{s:.1} s") } else { format!("{}:{:02}", s as i64 / 60, s as i64 % 60) };
    match m.kind {
        MediaKind::Video => format!("{size}, {}{long}", m.rate.map_or_else(String::new, |r| format!("{r} fps, "))),
        MediaKind::Audio => long,
        MediaKind::Image => size,
    }
}

/// Where the mouse is in the window, straight from the system.
#[cfg(target_os = "macos")]
fn system_pointer(ctx: &egui::Context) -> Option<Pos2> {
    use objc2_core_graphics::CGEvent;
    let at = CGEvent::location(CGEvent::new(None).as_deref());
    let window = ctx.input(|i| i.viewport().inner_rect)?;
    let zoom = ctx.zoom_factor();
    Some(Pos2::new(at.x as f32 / zoom, at.y as f32 / zoom) - window.min.to_vec2())
}
#[cfg(windows)]
fn system_pointer(ctx: &egui::Context) -> Option<Pos2> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: it only writes to `at`, which outlives the call.
    if unsafe { GetCursorPos(&mut at) } == 0 {
        return None;
    }
    let window = ctx.input(|i| i.viewport().inner_rect)?;
    let each = ctx.pixels_per_point();
    Some(Pos2::new(at.x as f32 / each, at.y as f32 / each) - window.min.to_vec2())
}
#[cfg(not(any(target_os = "macos", windows)))]
fn system_pointer(_: &egui::Context) -> Option<Pos2> {
    None
}
