//! The window, panels and tools. Holds no project data of its own: everything shown comes from
//! the engine, and every change goes through an engine command.

mod actions;
mod app;
mod dialogs;
mod panels;
mod stage;
mod theme;
mod timeline;

pub use actions::Action;
pub use app::{App, Folders, Tool};
