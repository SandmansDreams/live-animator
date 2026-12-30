//! What a project is made of. The words are the ones in GLOSSARY.md.
//!
//! Unchanged parts are shared between copies through `Arc`, so keeping a whole project for each
//! undo step costs almost nothing.

use crate::clip::{Clip, Media, Part, Still};
use crate::palette::{Swatch, starters};
use crate::scene::{Instance, Motion, Scene};
use crate::settings::Values;
use crate::time::{Rate, Tick};
use geom::{Affine, Rect};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Names one thing for good. Random, so ids never clash after an undo or between projects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Id(pub i64);

impl Id {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Id {
        Id(fastrand::i64(1..i64::MAX))
    }
}

/// Straight (not premultiplied) sRGB with alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color(pub [u8; 4]);

impl Color {
    pub const WHITE: Color = Color([255; 4]);
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub rate: Rate,
    /// Stage width and height in pixels.
    pub stage: (u32, u32),
    pub background: Color,
    /// Settings this project overrides.
    #[serde(default)]
    pub settings: Values,
    #[serde(default)]
    pub palette: Arc<Vec<Swatch>>,
    /// The library's scenes.
    #[serde(default)]
    pub scenes: Vec<Arc<Scene>>,
    /// The library's media files.
    #[serde(default)]
    pub media: Vec<Arc<Media>>,
    pub main: Arc<Timeline>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    /// Top layer first, as they're listed on screen.
    pub layers: Vec<Arc<Layer>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: Id,
    pub name: String,
    /// Neither seen nor heard.
    #[serde(default)]
    pub hidden: bool,
    /// In order, and never overlapping.
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: Id,
    pub start: Tick,
    pub len: Tick,
    pub kind: Kind,
    /// Items with the same one are linked: they move, split and trim together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Id>,
    /// How a cel or frame group moves around the stage, once it has been tweened. The other kinds
    /// keep their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tween: Option<Motion>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Cel(#[serde(with = "by_id")] Arc<Drawing>),
    /// A frame group: cels that move together.
    Group(Vec<Cel>),
    Instance(Instance),
    /// The only kind that can start between frames. A drawing can still be cut short between
    /// frames, by a clip placed over its end.
    Clip(Clip),
}

/// One cel inside a frame group.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cel {
    /// When it starts, counted from the start of the group.
    pub at: Tick,
    pub len: Tick,
    #[serde(with = "by_id")]
    pub drawing: Arc<Drawing>,
}

/// The artwork in a cel. Never edited in place: a change makes a new drawing with a new id,
/// which is how saving knows which drawings are already in the file.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Drawing {
    pub id: Id,
    pub art: Art,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Art {
    Vector(Vec<Shape>),
    /// Shapes on top of a picture from a media file.
    Over { still: Still, shapes: Vec<Shape> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub path: geom::Path,
    pub paint: Paint,
    /// How wide a line is. A fill has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
}

impl Shape {
    pub fn fill(path: geom::Path, paint: Paint) -> Shape {
        Shape { path, paint, width: None }
    }
    pub fn line(path: geom::Path, paint: Paint, width: f32) -> Shape {
        Shape { path, paint, width: Some(width) }
    }
    pub fn bounds(&self) -> Rect {
        self.path.bounds().inflate(self.width.unwrap_or(0.0) / 2.0)
    }
    pub fn transformed(&self, by: &Affine) -> Shape {
        Shape { path: self.path.transformed(by), paint: self.paint, width: self.width.map(|w| w * by.mean_scale()) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paint {
    Color(Color),
    /// Tied to a locked swatch.
    Swatch(Id),
}

/// The same id always means the same artwork, so there's no need to compare every curve.
impl PartialEq for Drawing {
    fn eq(&self, o: &Drawing) -> bool {
        self.id == o.id
    }
}

impl Drawing {
    pub fn new(shapes: Vec<Shape>) -> Drawing {
        Drawing { id: Id::new(), art: Art::Vector(shapes) }
    }
    pub fn shapes(&self) -> &[Shape] {
        match &self.art {
            Art::Vector(shapes) | Art::Over { shapes, .. } => shapes,
        }
    }
    /// The picture under the shapes, if there is one.
    pub fn still(&self) -> Option<&Still> {
        if let Art::Over { still, .. } = &self.art { Some(still) } else { None }
    }
    /// The same drawing with other shapes in it.
    pub fn with(&self, shapes: Vec<Shape>) -> Drawing {
        match self.still() {
            Some(still) => Drawing { id: Id::new(), art: Art::Over { still: *still, shapes } },
            None => Drawing::new(shapes),
        }
    }
    pub fn of_still(still: Still) -> Drawing {
        Drawing { id: Id::new(), art: Art::Over { still, shapes: Vec::new() } }
    }
    pub fn is_empty(&self) -> bool {
        self.shapes().is_empty() && self.still().is_none()
    }
    /// The same artwork moved, scaled or turned.
    pub fn transformed(&self, by: &Affine) -> Drawing {
        let shapes = self.shapes().iter().map(|s| s.transformed(by)).collect();
        match self.still() {
            Some(s) => Drawing { id: Id::new(), art: Art::Over { still: Still { place: by.mul(&s.place), ..*s }, shapes } },
            None => Drawing::new(shapes),
        }
    }
    /// The area of each thing in it.
    pub fn bounds(&self) -> impl Iterator<Item = Rect> {
        self.still().map(Still::bounds).into_iter().chain(self.shapes().iter().map(Shape::bounds))
    }
}

impl Item {
    pub fn new(start: Tick, len: Tick, kind: Kind) -> Item {
        Item { id: Id::new(), start, len, kind, link: None, tween: None }
    }
    pub fn end(&self) -> Tick {
        self.start + self.len
    }
    pub fn contains(&self, t: Tick) -> bool {
        self.start <= t && t < self.end()
    }
    /// The drawing showing at `t`, a moment on the timeline.
    pub fn drawing_at(&self, t: Tick) -> Option<&Arc<Drawing>> {
        if !self.contains(t) {
            return None;
        }
        match &self.kind {
            Kind::Instance(_) | Kind::Clip(_) => None,
            Kind::Cel(d) => Some(d),
            Kind::Group(cels) => {
                let t = t - self.start;
                cels.iter().find(|c| c.at <= t && t < c.at + c.len).map(|c| &c.drawing)
            }
        }
    }
    pub fn instance(&self) -> Option<&Instance> {
        if let Kind::Instance(i) = &self.kind { Some(i) } else { None }
    }
    /// Where it is on the stage, for the kinds that can be moved around it.
    pub fn motion(&self) -> Option<&Motion> {
        match &self.kind {
            Kind::Instance(i) => Some(&i.motion),
            Kind::Clip(Clip { part: Part::Picture(m), .. }) => Some(m),
            Kind::Clip(_) => None,
            Kind::Cel(_) | Kind::Group(_) => self.tween.as_ref(),
        }
    }
    pub(crate) fn motion_mut(&mut self) -> Option<&mut Motion> {
        match &mut self.kind {
            Kind::Instance(i) => Some(&mut i.motion),
            Kind::Clip(Clip { part: Part::Picture(m), .. }) => Some(m),
            Kind::Clip(_) => None,
            Kind::Cel(_) | Kind::Group(_) => self.tween.as_mut(),
        }
    }
    /// Its cels, whether it is one or a group of them. Instances and clips have none.
    pub fn cels(&self) -> Vec<Cel> {
        match &self.kind {
            Kind::Instance(_) | Kind::Clip(_) => Vec::new(),
            Kind::Cel(d) => vec![Cel { at: Tick::ZERO, len: self.len, drawing: d.clone() }],
            Kind::Group(cels) => cels.clone(),
        }
    }
    /// The part between two moments on the timeline, or `None` if there is none. Apart from
    /// clips, everything left starts on a frame.
    pub fn part(&self, from: Tick, to: Tick, rate: Rate) -> Option<Item> {
        let is_clip = matches!(self.kind, Kind::Clip(_));
        let from = if from <= self.start { self.start } else if is_clip { from } else { rate.round_up(from) };
        let to = to.min(self.end());
        if from >= to {
            return None;
        }
        let mut new = Item { start: from, len: to - from, ..self.clone() };
        match &mut new.kind {
            Kind::Cel(_) => {}
            Kind::Instance(i) => i.start_later(from - self.start),
            Kind::Clip(c) => c.start_later(from - self.start),
            Kind::Group(cels) => {
                // A group can have gaps, so it shrinks to fit the cels that are left.
                let kept: Vec<(Tick, Tick, &Cel)> = cels
                    .iter()
                    .map(|c| ((self.start + c.at).max(from), (self.start + c.at + c.len).min(to), c))
                    .filter(|(s, e, _)| s < e)
                    .collect();
                let (start, end) = (kept.first()?.0, kept.last()?.1);
                let cels = kept.into_iter().map(|(s, e, c)| Cel { at: s - start, len: e - s, drawing: c.drawing.clone() }).collect();
                (new.start, new.len, new.kind) = (start, end - start, Kind::Group(cels));
            }
        }
        if let Some(m) = &mut new.tween {
            m.start_later(new.start - self.start);
        }
        Some(new)
    }
}

impl Layer {
    pub fn new(name: impl Into<String>) -> Layer {
        Layer { id: Id::new(), name: name.into(), hidden: false, items: Vec::new() }
    }
    pub fn item_at(&self, t: Tick) -> Option<&Item> {
        self.items.get(self.items.partition_point(|i| i.end() <= t)).filter(|i| i.contains(t))
    }
    pub fn end(&self) -> Tick {
        self.items.last().map_or(Tick::ZERO, Item::end)
    }
}

impl Timeline {
    pub fn end(&self) -> Tick {
        self.layers.iter().map(|l| l.end()).max().unwrap_or_default()
    }
    pub fn layer(&self, id: Id) -> Option<&Arc<Layer>> {
        self.layers.iter().find(|l| l.id == id)
    }
    /// Which layer an item is on, and the item.
    pub fn item(&self, id: Id) -> Option<(usize, &Item)> {
        self.layers.iter().enumerate().find_map(|(n, l)| Some((n, l.items.iter().find(|i| i.id == id)?)))
    }
}

impl Project {
    pub fn new(rate: Rate, stage: (u32, u32)) -> Project {
        let main = Timeline { layers: vec![Arc::new(Layer::new("Layer 1"))] };
        Project { rate, stage, background: Color::WHITE, settings: Values::default(), palette: Arc::new(starters()), scenes: Vec::new(), media: Vec::new(), main: Arc::new(main) }
    }

    /// The main timeline, or a scene's.
    pub fn timeline(&self, which: Option<Id>) -> Option<&Arc<Timeline>> {
        which.map_or(Some(&self.main), |id| self.scene(id).map(|s| &s.timeline))
    }
    pub(crate) fn timeline_mut(&mut self, which: Option<Id>) -> Option<&mut Timeline> {
        let Some(id) = which else { return Some(Arc::make_mut(&mut self.main)) };
        let scene = self.scenes.iter_mut().find(|s| s.id == id)?;
        Some(Arc::make_mut(&mut Arc::make_mut(scene).timeline))
    }
    fn timelines(&self) -> impl Iterator<Item = &Arc<Timeline>> {
        std::iter::once(&self.main).chain(self.scenes.iter().map(|s| &s.timeline))
    }
    pub(crate) fn timelines_mut(&mut self) -> impl Iterator<Item = &mut Timeline> {
        let scenes = self.scenes.iter_mut().map(|s| &mut Arc::make_mut(s).timeline);
        std::iter::once(&mut self.main).chain(scenes).map(Arc::make_mut)
    }
    /// Which timeline a layer or item is on: `Some(None)` is the main one.
    pub fn home(&self, id: Id) -> Option<Option<Id>> {
        let has = |t: &Timeline| t.layer(id).is_some() || t.item(id).is_some();
        if has(&self.main) {
            return Some(None);
        }
        self.scenes.iter().find(|s| has(&s.timeline)).map(|s| Some(s.id))
    }

    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.timelines().flat_map(|t| &t.layers).flat_map(|l| &l.items)
    }

    /// Every drawing in use, each possibly more than once.
    pub fn drawings(&self) -> impl Iterator<Item = &Arc<Drawing>> {
        self.items().flat_map(|i| -> Box<dyn Iterator<Item = &Arc<Drawing>>> {
            match &i.kind {
                Kind::Cel(d) => Box::new(std::iter::once(d)),
                Kind::Group(cels) => Box::new(cels.iter().map(|c| &c.drawing)),
                Kind::Instance(_) | Kind::Clip(_) => Box::new(std::iter::empty()),
            }
        })
    }

    pub fn drawings_mut(&mut self) -> impl Iterator<Item = &mut Arc<Drawing>> {
        self.timelines_mut().flat_map(|t| &mut t.layers).flat_map(|l| &mut Arc::make_mut(l).items).flat_map(
            |i| -> Box<dyn Iterator<Item = &mut Arc<Drawing>>> {
                match &mut i.kind {
                    Kind::Cel(d) => Box::new(std::iter::once(d)),
                    Kind::Group(cels) => Box::new(cels.iter_mut().map(|c| &mut c.drawing)),
                    Kind::Instance(_) | Kind::Clip(_) => Box::new(std::iter::empty()),
                }
            },
        )
    }
}

/// What the stage looks like at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub stage: (u32, u32),
    pub background: Color,
    pub palette: Arc<Vec<Swatch>>,
    /// Bottom first.
    pub drawings: Vec<Placed>,
}

/// A drawing, and how it appears on the stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub drawing: Arc<Drawing>,
    pub at: Affine,
    /// The item on the evaluated timeline that it came from.
    pub item: Id,
    /// 1 is solid.
    pub alpha: f32,
    /// Drawn all in one color, as onion skin is.
    pub tint: Option<Color>,
    /// Rubbed out so far by an eraser that's still down.
    pub cut: Option<Arc<geom::Path>>,
}

impl Placed {
    pub fn new(drawing: Arc<Drawing>, at: Affine, item: Id) -> Placed {
        Placed { drawing, at, item, alpha: 1.0, tint: None, cut: None }
    }
}

/// The one question everything else asks: what does the project look like at `t`?
/// The stage, playback and every export use this answer.
pub fn evaluate(project: &Project, t: Tick) -> Picture {
    evaluate_in(project, None, t)
}

/// The same for any timeline. `None` is the main one.
pub fn evaluate_in(project: &Project, which: Option<Id>, t: Tick) -> Picture {
    let mut drawings = Vec::new();
    // Pictures only change on whole frames, even while playing.
    let t = project.rate.frames(project.rate.frame_at(t));
    if let Some(timeline) = project.timeline(which) {
        for (item, layer_t) in showing(timeline, t) {
            place(project, item, layer_t, &Affine::IDENTITY, item.id, 0, &mut drawings);
        }
    }
    Picture { stage: project.stage, background: project.background, palette: project.palette.clone(), drawings }
}

/// The items showing at `t`, bottom first.
fn showing(timeline: &Timeline, t: Tick) -> impl Iterator<Item = (&Item, Tick)> {
    timeline.layers.iter().rev().filter(|l| !l.hidden).filter_map(move |l| Some((l.item_at(t)?, t)))
}

/// Scenes this deep only come from a damaged file.
pub(crate) const DEEPEST: usize = 64;

fn place(project: &Project, item: &Item, t: Tick, at: &Affine, top: Id, depth: usize, out: &mut Vec<Placed>) {
    if let Kind::Clip(c) = &item.kind {
        let Some(media) = project.media(c.media) else { return };
        let t = t - item.start;
        if let Some(motion) = item.motion() {
            let at = at.mul(&motion.matrix_at(t));
            let still = Still { media: c.media, at: media.inside_picture(c.media_time(t)), size: media.size, place: Affine::IDENTITY };
            // The same picture always gets the same id, and never one a drawing could have.
            let id = Id(-(c.media.0 ^ still.at.0).abs());
            out.push(Placed::new(Arc::new(Drawing { id, art: Art::Over { still, shapes: Vec::new() } }), at, top));
        }
        return;
    }
    let Some(i) = item.instance() else {
        let at = item.tween.as_ref().map_or(*at, |m| at.mul(&m.matrix_at(t - item.start)));
        out.extend(item.drawing_at(t).filter(|d| !d.is_empty()).map(|d| Placed::new(d.clone(), at, top)));
        return;
    };
    let Some(scene) = project.scene(i.scene).filter(|_| depth < DEEPEST) else { return };
    let t = t - item.start;
    let at = at.mul(&i.motion.matrix_at(t));
    let inner = i.scene_time(t, project.scene_len(i.scene), project.rate.frame());
    for (item, t) in showing(&scene.timeline, inner) {
        place(project, item, t, &at, top, depth + 1, out);
    }
}

/// In the project's own text, a drawing is only its id. The artwork is stored separately, so
/// saving a small change doesn't rewrite every drawing.
mod by_id {
    use super::{Art, Drawing, Id};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::sync::Arc;

    pub fn serialize<S: Serializer>(d: &Arc<Drawing>, s: S) -> Result<S::Ok, S::Error> {
        d.id.serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<Drawing>, D::Error> {
        Ok(Arc::new(Drawing { id: Id::deserialize(d)?, art: Art::Vector(Vec::new()) }))
    }
}
