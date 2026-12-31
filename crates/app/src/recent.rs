//! The projects opened and saved lately, for opening again.

use crate::app::App;
use crate::dialogs::Then;
use eframe::egui::{self, Ui};
use std::path::{Path, PathBuf};

const MOST: usize = 10;

/// The newest first. They're in a file of their own, because they aren't settings.
pub(crate) fn load(file: &Path) -> Vec<PathBuf> {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

impl App {
    /// Puts a project at the top of the list.
    pub(crate) fn remember(&mut self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path);
        self.recent.truncate(MOST);
        self.save_recent();
    }

    /// Losing this list isn't worth interrupting anyone for.
    fn save_recent(&self) {
        let file = &self.folders.recent;
        let saved = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, serde_json::to_vec_pretty(&self.recent)?));
        if let Err(why) = saved {
            crate::log::add(&format!("The recent projects couldn't be saved. {why}"));
        }
    }

    pub(crate) fn recent_menu(&mut self, ui: &mut Ui) {
        let any = !self.recent.is_empty();
        crate::parts::submenu(ui, crate::icons::RECENT, "Open Recent", any, |ui| {
            let mut chosen = None;
            for path in &self.recent {
                let name = name_of(path);
                // Two with the same name are told apart by their folders.
                let twin = self.recent.iter().any(|p| p != path && name_of(p) == name);
                let folder = path.parent().and_then(Path::file_name).filter(|_| twin).map(|f| format!(" ({})", f.to_string_lossy()));
                let name = format!("{name}{}", folder.unwrap_or_default());
                if ui.button(name).on_hover_text(path.to_string_lossy()).clicked() {
                    chosen = Some(path.clone());
                }
            }
            ui.separator();
            if ui.button("Clear List").clicked() {
                ui.close();
                self.recent.clear();
                self.save_recent();
            }
            if let Some(path) = chosen {
                ui.close();
                self.open_recent(&path, &ui.ctx().clone());
            }
        });
    }

    fn open_recent(&mut self, path: &Path, ctx: &egui::Context) {
        if path.exists() {
            return self.unless_unsaved(Then::OpenThis(path.to_owned()), ctx);
        }
        // With its folder missing too, it could be on a drive that isn't plugged in.
        if path.parent().is_some_and(Path::exists) {
            self.recent.retain(|p| p != path);
            self.save_recent();
        }
        self.say(format!("{} isn't there any more. It may have been moved, renamed or deleted.", name_of(path)));
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
