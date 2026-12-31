//! The project itself. Knows nothing about windows or the GPU.
//!
//! Every change goes through a [`Command`], and every picture comes from [`evaluate`].

mod arrange;
pub mod art;
pub mod clip;
pub mod command;
pub mod corners;
pub mod editor;
pub mod effects;
pub mod file;
pub mod gradient;
pub mod groups;
pub mod masks;
pub mod palette;
pub mod picture;
pub mod playback;
pub mod project;
pub mod recovery;
pub mod scene;
pub mod settings;
pub mod time;
pub mod title;
pub mod tone;

pub use command::{Change, Command, CopiedItem, Done, Edge, Onto, Refused};
pub use editor::Editor;
pub use project::{Cel, Color, Drawing, Id, Item, Kind, Layer, Paint, Project, Shape, Tie, Timeline};
pub use masks::Masking;
pub use picture::{Group, Look, Picture, Placed, evaluate, evaluate_in, evaluate_layer, evaluate_open};
pub use gradient::{Gradient, Grip, Past, Stop};
pub use effects::{Effect, Target, Transition, What};
pub use title::Title;
pub use tone::Tone;
pub use scene::{Bend, Ease, Instance, Key, Motion, Place, Scene};
pub use clip::{Bus, Clip, Heard, Hearing, Level, Media, MediaKind, Part, Sound, Still, heard};
pub use palette::Swatch;
pub use time::{Rate, Tick};
