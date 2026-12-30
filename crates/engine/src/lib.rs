//! The project itself. Knows nothing about windows or the GPU.
//!
//! Every change goes through a [`Command`], and every picture comes from [`evaluate`].

pub mod command;
pub mod editor;
pub mod file;
pub mod playback;
pub mod project;
pub mod recovery;
pub mod settings;
pub mod time;

pub use command::{Command, Edge, Refused};
pub use editor::Editor;
pub use project::{Cel, Color, Drawing, Id, Item, Kind, Layer, Picture, Project, Shape, Timeline, evaluate};
pub use time::{Rate, Tick};
