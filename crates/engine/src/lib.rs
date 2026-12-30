//! The project itself. Knows nothing about windows or the GPU.
//!
//! Every change goes through a [`Command`], and every picture comes from [`evaluate`].

pub mod art;
pub mod command;
pub mod corners;
pub mod editor;
pub mod file;
pub mod palette;
pub mod playback;
pub mod project;
pub mod recovery;
pub mod scene;
pub mod settings;
pub mod time;

pub use command::{Change, Command, Done, Edge, Refused};
pub use editor::Editor;
pub use project::{Cel, Color, Drawing, Id, Item, Kind, Layer, Paint, Picture, Placed, Project, Shape, Timeline, evaluate, evaluate_in};
pub use scene::{Ease, Instance, Key, Place, Scene};
pub use palette::Swatch;
pub use time::{Rate, Tick};
