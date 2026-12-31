//! The open project, its undo history and whether it has unsaved changes.

use crate::command::{Command, Done, Refused};
use crate::project::{Id, Project};
use std::path::PathBuf;
use std::sync::Arc;

struct Step {
    name: &'static str,
    project: Arc<Project>,
}

pub struct Editor {
    project: Arc<Project>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The project as it was last saved.
    saved: Option<Arc<Project>>,
    /// Where it was last saved.
    pub path: Option<PathBuf>,
    /// What to call it until it's saved.
    called: Option<String>,
}

/// What the interface needs to know after a change.
#[derive(Debug, Default)]
pub struct Changed {
    pub items: Vec<Id>,
    pub frame: Option<i64>,
    pub shapes: Vec<usize>,
    pub layer: Option<Id>,
}

impl Editor {
    /// A project that has never been saved.
    pub fn new(project: Project) -> Editor {
        let project = Arc::new(project);
        Editor { saved: Some(project.clone()), project, undo: Vec::new(), redo: Vec::new(), path: None, called: None }
    }
    pub fn opened(project: Project, path: PathBuf) -> Editor {
        Editor { path: Some(path), ..Editor::new(project) }
    }
    /// Made from another program's file, so it hasn't been saved yet.
    pub fn converted(project: Project, name: String) -> Editor {
        Editor { called: Some(name), saved: None, ..Editor::new(project) }
    }
    /// Brought back after a crash, so it counts as unsaved.
    pub fn recovered(project: Project, path: Option<PathBuf>) -> Editor {
        Editor { path, saved: None, ..Editor::new(project) }
    }

    pub fn project(&self) -> &Arc<Project> {
        &self.project
    }

    /// Makes a change as one undo step. A change that alters nothing isn't a step.
    pub fn run(&mut self, command: &Command) -> Result<Changed, Refused> {
        Ok(self.accept(command, command.apply(&self.project)?))
    }

    /// Takes a change that was worked out elsewhere, from the project as it is now.
    pub fn accept(&mut self, command: &Command, done: Done) -> Changed {
        let Done { project, items, frame, shapes, layer } = done;
        if project != *self.project {
            let before = std::mem::replace(&mut self.project, Arc::new(project));
            self.undo.push(Step { name: command.name(), project: before });
            self.redo.clear();
        }
        Changed { items, frame, shapes, layer }
    }

    pub fn undo(&mut self) -> bool {
        Self::step(&mut self.undo, &mut self.redo, &mut self.project)
    }
    pub fn redo(&mut self) -> bool {
        Self::step(&mut self.redo, &mut self.undo, &mut self.project)
    }
    fn step(from: &mut Vec<Step>, to: &mut Vec<Step>, project: &mut Arc<Project>) -> bool {
        let Some(step) = from.pop() else { return false };
        to.push(Step { name: step.name, project: std::mem::replace(project, step.project) });
        true
    }
    pub fn can_undo(&self) -> Option<&'static str> {
        self.undo.last().map(|s| s.name)
    }
    pub fn can_redo(&self) -> Option<&'static str> {
        self.redo.last().map(|s| s.name)
    }

    pub fn mark_saved(&mut self, project: Arc<Project>, path: PathBuf) {
        self.saved = Some(project);
        self.path = Some(path);
    }
    pub fn unsaved(&self) -> bool {
        self.saved.as_ref().is_none_or(|s| !Arc::ptr_eq(s, &self.project))
    }
    pub fn name(&self) -> String {
        let saved = self.path.as_ref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned());
        saved.or_else(|| self.called.clone()).unwrap_or_else(|| "Untitled".into())
    }
}
