//! The project's swatches.

use crate::project::{Color, Drawing, Id, Kind, Paint, Project, Shape};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Swatch {
    pub id: Id,
    pub name: String,
    pub color: Color,
    /// Artwork colored with it stays tied to it, so changing it changes all of them.
    #[serde(default)]
    pub locked: bool,
}

impl Swatch {
    pub fn new(name: impl Into<String>, color: Color) -> Swatch {
        Swatch { id: Id::new(), name: name.into(), color, locked: false }
    }
    /// What choosing it paints with.
    pub fn paint(&self) -> Paint {
        if self.locked { Paint::Swatch(self.id) } else { Paint::Color(self.color) }
    }
}

const STARTERS: [(&str, u32); 14] = [
    ("Black", 0x00_0000),
    ("Dark gray", 0x4A_4A4A),
    ("Gray", 0x9B_9B9B),
    ("White", 0xFF_FFFF),
    ("Red", 0xD9_3025),
    ("Orange", 0xF2_6430),
    ("Yellow", 0xF9_C846),
    ("Green", 0x4C_AF50),
    ("Teal", 0x1F_9E9A),
    ("Blue", 0x2F_6FDE),
    ("Purple", 0x7E_57C2),
    ("Pink", 0xEC_6A9C),
    ("Brown", 0x7A_4B2A),
    ("Skin", 0xF1_C39B),
];

/// The swatches in a new project.
pub fn starters() -> Vec<Swatch> {
    STARTERS.iter().map(|(name, c)| Swatch::new(*name, Color([(c >> 16) as u8, (c >> 8) as u8, *c as u8, 255]))).collect()
}

/// The one color nearest to what a paint shows. Black if its swatch is missing, which only a damaged file causes.
pub fn color_of(palette: &[Swatch], paint: &Paint) -> Color {
    match paint {
        Paint::Color(c) => *c,
        Paint::Swatch(id) => palette.iter().find(|s| s.id == *id).map_or(Color([0, 0, 0, 255]), |s| s.color),
        Paint::Gradient(g) if g.has_room() => g.average(),
        Paint::Gradient(g) => g.color_at(1.0),
    }
}

/// Turns everything tied to a locked swatch into its plain color.
pub(crate) fn untie(project: &mut Project, swatch: Id, color: Color) {
    repaint(project, &Paint::Swatch(swatch), &Paint::Color(color));
}

/// How many shapes and titles in the project have one of these paints. Artwork used in several places
/// counts once.
pub fn count(project: &Project, paints: &[Paint]) -> usize {
    let has = |p: &Paint| paints.iter().any(|q| p.alike(q));
    let titles = project.items().filter_map(|i| i.title()).collect::<Vec<_>>();
    // The letters of a title aren't shapes to anyone.
    let mut seen: std::collections::HashSet<Id> = titles.iter().map(|t| t.drawing.id).collect();
    let shapes: usize = project.drawings().filter(|d| seen.insert(d.id)).map(|d| d.shapes().iter().filter(|s| has(&s.paint)).count()).sum();
    shapes + titles.iter().filter(|t| has(&t.words.paint)).count()
}

/// Gives everything in the project that has one paint another one.
pub(crate) fn repaint(project: &mut Project, from: &Paint, to: &Paint) {
    let mut done: std::collections::HashMap<Id, Arc<Drawing>> = std::collections::HashMap::new();
    let titles = project.timelines_mut().flat_map(|t| &mut t.layers).filter(|l| l.items.iter().any(|i| i.title().is_some_and(|t| t.words.paint == *from)));
    for item in titles.flat_map(|l| &mut Arc::make_mut(l).items) {
        if let Kind::Title(t) = &mut item.kind
            && t.words.paint == *from
        {
            t.words.paint = to.clone();
        }
    }
    for d in project.drawings_mut() {
        if let Some(new) = done.get(&d.id) {
            *d = new.clone();
        } else if d.shapes().iter().any(|s| s.paint == *from) {
            let painted = d.shapes().iter().map(|s| if s.paint == *from { Shape { paint: to.clone(), ..s.clone() } } else { s.clone() });
            let new = Arc::new(d.with(painted.collect()));
            done.insert(d.id, new.clone());
            *d = new;
        }
    }
}
