//! Every setting, declared once. The settings screen is built from this list, so adding a
//! setting here is all it takes. A project's value beats the user's, which beats the default.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Toggle(bool),
    Number(i64),
    /// One that isn't whole. It comes after `Number`, so whole ones are read as that.
    Decimal(f64),
    Text(String),
}

/// Values someone has changed, by key. Keys this version doesn't know are kept.
pub type Values = BTreeMap<String, Value>;

#[derive(Debug)]
pub enum Control {
    Toggle(bool),
    Number { default: i64, min: i64, max: i64, unit: &'static str },
    /// A size in pixels that doesn't have to be whole.
    Width { default: i64, min: f32, max: f32 },
    /// Pairs of stored value and label. The first is the default.
    Choice(&'static [(&'static str, &'static str)]),
}

#[derive(Debug)]
pub struct Setting {
    pub key: &'static str,
    pub group: &'static str,
    pub name: &'static str,
    pub help: &'static str,
    pub control: Control,
    /// Whether a project may override it.
    pub per_project: bool,
}

pub const THEME: &str = "look.theme";
pub const SCENES: &str = "look.scenes";
pub const SNAP: &str = "timeline.snap";
pub const HOLD: &str = "timeline.hold";
pub const LOOP: &str = "playback.loop";
pub const SCRUB: &str = "playback.scrub";
pub const BRUSH: &str = "draw.brush";
pub const ERASER: &str = "draw.eraser";
pub const LINE: &str = "draw.line";
pub const SMOOTH: &str = "draw.smooth";
pub const PRESSURE: &str = "draw.pressure";
pub const GAP: &str = "draw.gap";
pub const PIXEL_SIZE: &str = "pixels.size";
pub const PIXEL_SOFT: &str = "pixels.soft";
pub const PIXEL_OPACITY: &str = "pixels.opacity";
pub const PIXEL_CRISP: &str = "pixels.crisp";
pub const PIXEL_PRESS: &str = "pixels.press";
pub const PIXEL_RANGE: &str = "pixels.range";
pub const SNAP_POINTS: &str = "draw.snap";
pub const ONION: &str = "onion.show";
pub const ONION_BEFORE: &str = "onion.before";
pub const ONION_AFTER: &str = "onion.after";
pub const EXPORT_HIDDEN: &str = "export.hidden";
pub const NEW_RATE: &str = "new.rate";
pub const NEW_WIDTH: &str = "new.width";
pub const NEW_HEIGHT: &str = "new.height";

pub const ALL: &[Setting] = &[
    Setting {
        key: THEME,
        group: "Appearance",
        name: "Theme",
        help: "Dark, light, or whatever your computer uses.",
        control: Control::Choice(&[("system", "Match system"), ("dark", "Dark"), ("light", "Light")]),
        per_project: false,
    },
    Setting {
        key: SCENES,
        group: "Appearance",
        name: "Scenes panel",
        help: "Show the list of every scene in the project.",
        control: Control::Toggle(true),
        per_project: false,
    },
    Setting {
        key: SNAP,
        group: "Timeline",
        name: "Snapping",
        help: "Pull items to the playhead and to the edges of other items while dragging.",
        control: Control::Toggle(true),
        per_project: true,
    },
    Setting {
        key: HOLD,
        group: "Timeline",
        name: "New cel hold",
        help: "How many frames a new cel lasts.",
        control: Control::Number { default: 1, min: 1, max: 240, unit: "frames" },
        per_project: true,
    },
    Setting {
        key: LOOP,
        group: "Playback",
        name: "Loop playback",
        help: "Start again from the beginning at the end.",
        control: Control::Toggle(true),
        per_project: true,
    },
    Setting {
        key: SCRUB,
        group: "Playback",
        name: "Sound while scrubbing",
        help: "Hear what's under the playhead as you drag it.",
        control: Control::Toggle(true),
        per_project: false,
    },
    Setting {
        key: BRUSH,
        group: "Drawing",
        name: "Brush size",
        help: "How wide the brush is at full pressure.",
        control: Control::Number { default: 12, min: 1, max: 500, unit: "px" },
        per_project: false,
    },
    Setting {
        key: ERASER,
        group: "Drawing",
        name: "Eraser size",
        help: "How wide the eraser is at full pressure.",
        control: Control::Number { default: 30, min: 1, max: 500, unit: "px" },
        per_project: false,
    },
    Setting {
        key: LINE,
        group: "Drawing",
        name: "Line width",
        help: "How wide new lines and outlines are.",
        control: Control::Width { default: 4, min: 0.5, max: 200.0 },
        per_project: false,
    },
    Setting {
        key: SMOOTH,
        group: "Drawing",
        name: "Smoothing",
        help: "How much the brush evens out a shaky hand.",
        control: Control::Number { default: 20, min: 0, max: 100, unit: "%" },
        per_project: false,
    },
    Setting {
        key: PRESSURE,
        group: "Drawing",
        name: "Pen pressure",
        help: "Press harder with a pen for a thicker stroke.",
        control: Control::Toggle(true),
        per_project: false,
    },
    Setting {
        key: GAP,
        group: "Drawing",
        name: "Bucket gaps",
        help: "The widest opening the paint bucket treats as closed.",
        control: Control::Number { default: 12, min: 0, max: 48, unit: "px" },
        per_project: false,
    },
    Setting {
        key: PIXEL_SIZE,
        group: "Pixels",
        name: "Pixel brush size",
        help: "How wide the pixel brush is at full pressure.",
        control: Control::Number { default: 20, min: 1, max: 1000, unit: "px" },
        per_project: false,
    },
    Setting {
        key: PIXEL_SOFT,
        group: "Pixels",
        name: "Softness",
        help: "How far the edge of the pixel brush fades. The eraser has the same edge on pixels.",
        control: Control::Number { default: 20, min: 0, max: 100, unit: "%" },
        per_project: false,
    },
    Setting {
        key: PIXEL_OPACITY,
        group: "Pixels",
        name: "Opacity",
        help: "How solid the pixel brush's paint is.",
        control: Control::Number { default: 100, min: 1, max: 100, unit: "%" },
        per_project: false,
    },
    Setting {
        key: PIXEL_CRISP,
        group: "Pixels",
        name: "Hard pixels",
        help: "Paint only whole pixels, with no smooth edges, for pixel art. A drawing painted only this way stays sharp when it's enlarged.",
        control: Control::Toggle(false),
        per_project: true,
    },
    Setting {
        key: PIXEL_PRESS,
        group: "Pixels",
        name: "Pressure for opacity",
        help: "Press harder with a pen for more solid paint.",
        control: Control::Toggle(false),
        per_project: false,
    },
    Setting {
        key: PIXEL_RANGE,
        group: "Pixels",
        name: "Bucket color range",
        help: "How different a color can be and still get filled along with the one you click.",
        control: Control::Number { default: 10, min: 0, max: 100, unit: "%" },
        per_project: false,
    },
    Setting {
        key: SNAP_POINTS,
        group: "Drawing",
        name: "Snap points",
        help: "Join a point to other points and lines when it's dragged near them. Hold Command (Ctrl on Windows and Linux) to turn this off for a moment.",
        control: Control::Toggle(true),
        per_project: false,
    },
    Setting {
        key: ONION,
        group: "Onion skin",
        name: "Show onion skin",
        help: "Show faint views of the cels before and after this one.",
        control: Control::Toggle(false),
        per_project: false,
    },
    Setting {
        key: ONION_BEFORE,
        group: "Onion skin",
        name: "Cels before",
        help: "How many earlier cels to show.",
        control: Control::Number { default: 2, min: 0, max: 10, unit: "cels" },
        per_project: false,
    },
    Setting {
        key: ONION_AFTER,
        group: "Onion skin",
        name: "Cels after",
        help: "How many later cels to show.",
        control: Control::Number { default: 1, min: 0, max: 10, unit: "cels" },
        per_project: false,
    },
    Setting {
        key: EXPORT_HIDDEN,
        group: "Exporting",
        name: "Hidden layers",
        help: "Include hidden layers, with their sound. Otherwise they're left out. You can also change this each time you export.",
        control: Control::Toggle(false),
        per_project: true,
    },
    Setting {
        key: NEW_RATE,
        group: "New projects",
        name: "Frame rate",
        help: "Used when you make a new project.",
        control: Control::Number { default: 24, min: 1, max: 240, unit: "fps" },
        per_project: false,
    },
    Setting {
        key: NEW_WIDTH,
        group: "New projects",
        name: "Stage width",
        help: "Used when you make a new project.",
        control: Control::Number { default: 1920, min: 1, max: 16_384, unit: "px" },
        per_project: false,
    },
    Setting {
        key: NEW_HEIGHT,
        group: "New projects",
        name: "Stage height",
        help: "Used when you make a new project.",
        control: Control::Number { default: 1080, min: 1, max: 16_384, unit: "px" },
        per_project: false,
    },
];

pub fn find(key: &str) -> Option<&'static Setting> {
    ALL.iter().find(|s| s.key == key)
}

impl Setting {
    pub fn default(&self) -> Value {
        match &self.control {
            Control::Toggle(on) => Value::Toggle(*on),
            Control::Number { default, .. } | Control::Width { default, .. } => Value::Number(*default),
            Control::Choice(all) => Value::Text(all[0].0.to_owned()),
        }
    }
    pub fn accepts(&self, v: &Value) -> bool {
        match (&self.control, v) {
            (Control::Toggle(_), Value::Toggle(_)) => true,
            (Control::Number { min, max, .. }, Value::Number(n)) => (min..=max).contains(&n),
            (Control::Width { min, max, .. }, Value::Number(n)) => (*min..=*max).contains(&(*n as f32)),
            (Control::Width { min, max, .. }, Value::Decimal(v)) => (*min..=*max).contains(&(*v as f32)),
            (Control::Choice(all), Value::Text(t)) => all.iter().any(|(k, _)| k == t),
            _ => false,
        }
    }
}

/// The value in force. Anything missing, unknown or out of range falls through to the next level.
pub fn get(key: &str, project: &Values, user: &Values) -> Value {
    let Some(s) = find(key) else { return Value::Toggle(false) };
    let own = s.per_project.then(|| project.get(key)).flatten();
    own.into_iter().chain(user.get(key)).find(|v| s.accepts(v)).cloned().unwrap_or_else(|| s.default())
}

pub fn is_on(key: &str, project: &Values, user: &Values) -> bool {
    get(key, project, user) == Value::Toggle(true)
}

pub fn number(key: &str, project: &Values, user: &Values) -> i64 {
    amount(key, project, user).round() as i64
}
/// The same for one that doesn't have to be whole.
pub fn amount(key: &str, project: &Values, user: &Values) -> f64 {
    match get(key, project, user) {
        Value::Number(n) => n as f64,
        Value::Decimal(v) => v,
        _ => 0.0,
    }
}

/// The user's settings. A missing or unreadable file means the defaults.
pub fn load(path: &Path) -> Values {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(path: &Path, values: &Values) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("part");
    std::fs::write(&part, serde_json::to_vec_pretty(values)?)?;
    crate::file::swap(&part, path)
}
