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
    Text(String),
}

/// Values someone has changed, by key. Keys this version doesn't know are kept.
pub type Values = BTreeMap<String, Value>;

#[derive(Debug)]
pub enum Control {
    Toggle(bool),
    Number { default: i64, min: i64, max: i64, unit: &'static str },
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
pub const SNAP: &str = "timeline.snap";
pub const HOLD: &str = "timeline.hold";
pub const LOOP: &str = "playback.loop";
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
        key: NEW_RATE,
        group: "New projects",
        name: "Frame rate",
        help: "Used when you make a new project.",
        control: Control::Number { default: 24, min: 1, max: 60, unit: "fps" },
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
            Control::Number { default, .. } => Value::Number(*default),
            Control::Choice(all) => Value::Text(all[0].0.to_owned()),
        }
    }
    pub fn accepts(&self, v: &Value) -> bool {
        match (&self.control, v) {
            (Control::Toggle(_), Value::Toggle(_)) => true,
            (Control::Number { min, max, .. }, Value::Number(n)) => (min..=max).contains(&n),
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
    if let Value::Number(n) = get(key, project, user) { n } else { 0 }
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
    std::fs::rename(part, path)
}
