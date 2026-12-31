//! What a project is made of. The words are the ones in GLOSSARY.md.
//!
//! Unchanged parts are shared between copies through `Arc`, so keeping a whole project for each
//! undo step costs almost nothing.

use crate::clip::{Clip, Media, Part, Still};
use crate::effects::{Effect, Transition};
use crate::gradient::Gradient;
use crate::blend::Blend;
use crate::masks::Masking;
use crate::palette::{Swatch, starters};
use crate::pixels::Pixels;
use crate::scene::{Instance, Motion, Scene};
use crate::settings::Values;
use crate::time::{Rate, Tick};
use crate::title::Title;
use geom::{Affine, Rect, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: Id,
    pub name: String,
    /// Neither seen nor heard.
    #[serde(default)]
    pub hidden: bool,
    /// Nothing on it can be changed, or picked on the stage. It still shows, and it's still exported.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// Only here to work from. It's left out of every export, and of the scene's instances.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guide: bool,
    #[serde(default, skip_serializing_if = "Masking::is_none")]
    pub masking: Masking,
    /// How it mixes with what's under it. A mask has no use for it.
    #[serde(default, skip_serializing_if = "Blend::is_normal")]
    pub blend: Blend,
    /// In order, and never overlapping.
    pub items: Vec<Item>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: Id,
    /// What the user calls it. Only frame groups can be given one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    /// How the item before it on the layer turns into this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<Transition>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Cel(#[serde(with = "by_id")] Arc<Drawing>),
    /// A frame group: cels that move together.
    Group(Vec<Cel>),
    Instance(Instance),
    Title(Title),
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
    Pixels(Pixels),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub path: geom::Path,
    pub paint: Paint,
    /// How wide a line is. A fill has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    /// The shape groups it's in, the outermost first. Only shapes in the very same ones merge with
    /// and cut into each other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Id>,
    /// Its points that are in point groups.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ties: Vec<Tie>,
}

/// A point of a shape that moves along with every other point in its group.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tie {
    pub at: Vec2,
    pub group: Id,
}

impl Shape {
    pub fn fill(path: geom::Path, paint: Paint) -> Shape {
        Shape { path, paint, width: None, groups: Vec::new(), ties: Vec::new() }
    }
    pub fn line(path: geom::Path, paint: Paint, width: f32) -> Shape {
        Shape { path, paint, width: Some(width), groups: Vec::new(), ties: Vec::new() }
    }
    pub fn bounds(&self) -> Rect {
        self.path.bounds().inflate(self.width.unwrap_or(0.0) / 2.0)
    }
    pub fn transformed(&self, by: &Affine) -> Shape {
        let ties = self.ties.iter().map(|t| Tie { at: by.apply(t.at), ..*t }).collect();
        Shape { path: self.path.transformed(by), paint: self.paint.transformed(by), width: self.width.map(|w| w * by.mean_scale()), groups: self.groups.clone(), ties }
    }
    /// Moved, turned or resized by hand. A line stays as thick as it was, and only its points move.
    pub fn moved(&self, by: &Affine) -> Shape {
        Shape { width: self.width, ..self.transformed(by) }
    }
    /// The box that will be around it once it's been [`Shape::moved`], before that's been done to the
    /// box itself.
    pub fn bounds_before(&self, by: &Affine) -> Rect {
        let [a, b, c, d, ..] = by.m;
        let half = |scale: f32| self.width.unwrap_or(0.0) / 2.0 / scale.max(1e-3);
        let (r, x, y) = (self.path.bounds(), half(a.hypot(b)), half(c.hypot(d)));
        if r.is_empty() && self.path.is_empty() { r } else { Rect { min: r.min - Vec2::new(x, y), max: r.max + Vec2::new(x, y) } }
    }
    /// A line as a fill that covers the same place. Fills stay as they are. `None` if the line is too
    /// tangled.
    pub fn as_fill(&self) -> Option<Shape> {
        let Some(width) = self.width else { return Some(self.clone()) };
        let path = geom::outline::stroke_outline(&self.path, &geom::outline::StrokeShape::round(width / 2.0))?;
        // None of its points are on the new outline.
        Some(Shape { groups: self.groups.clone(), ..Shape::fill(path, self.paint.clone()) })
    }
    /// With a color that hasn't been used yet. A gradient is laid over the shape.
    pub fn painted(self, paint: &Paint) -> Shape {
        let paint = paint.over(&self.bounds());
        Shape { paint, ..self }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paint {
    Color(Color),
    /// Tied to a locked swatch.
    Swatch(Id),
    Gradient(Arc<Gradient>),
}

impl Paint {
    /// Whether nothing shows through it anywhere.
    pub fn is_solid(&self, palette: &[Swatch]) -> bool {
        match self {
            Paint::Gradient(g) => g.stops.iter().all(|s| s.color.0[3] == 255),
            p => crate::palette::color_of(palette, p).0[3] == 255,
        }
    }
    pub fn gradient(&self) -> Option<&Gradient> {
        if let Paint::Gradient(g) = self { Some(g) } else { None }
    }
    /// Whether two shapes painted with these look like the same color. Where a gradient lies doesn't
    /// matter.
    pub fn alike(&self, o: &Paint) -> bool {
        match (self, o) {
            (Paint::Gradient(a), Paint::Gradient(b)) => a.placed(b.place) == **b,
            _ => self == o,
        }
    }
    fn regraded(&self, by: impl FnOnce(&Gradient) -> Gradient) -> Paint {
        self.gradient().map_or_else(|| self.clone(), |g| Paint::Gradient(Arc::new(by(g))))
    }
    pub(crate) fn transformed(&self, by: &Affine) -> Paint {
        self.regraded(|g| g.placed(by.mul(&g.place)))
    }
    /// Laid over what it paints. See [`Gradient::over`].
    pub fn over(&self, area: &Rect) -> Paint {
        self.regraded(|g| g.over(area))
    }
    /// Taken off what it paints, to paint something else with.
    pub fn off(&self, area: &Rect) -> Paint {
        self.regraded(|g| g.off(area))
    }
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
            Art::Pixels(_) => &[],
        }
    }
    /// One made of pixels. With nothing painted on it, it's as empty as any other.
    pub fn of_pixels(pixels: Pixels) -> Drawing {
        if pixels.is_empty() { Drawing::new(Vec::new()) } else { Drawing { id: Id::new(), art: Art::Pixels(pixels) } }
    }
    pub fn pixels(&self) -> Option<&Pixels> {
        if let Art::Pixels(p) = &self.art { Some(p) } else { None }
    }
    /// The picture under the shapes, if there is one.
    pub fn still(&self) -> Option<&Still> {
        if let Art::Over { still, .. } = &self.art { Some(still) } else { None }
    }
    /// The same drawing with other shapes in it. One made of pixels can't have any.
    pub fn with(&self, shapes: Vec<Shape>) -> Drawing {
        match &self.art {
            Art::Over { still, .. } => Drawing { id: Id::new(), art: Art::Over { still: *still, shapes } },
            Art::Vector(_) => Drawing::new(shapes),
            Art::Pixels(_) => self.clone(),
        }
    }
    pub fn of_still(still: Still) -> Drawing {
        Drawing { id: Id::new(), art: Art::Over { still, shapes: Vec::new() } }
    }
    pub fn is_empty(&self) -> bool {
        self.shapes().is_empty() && self.still().is_none() && self.pixels().is_none()
    }
    /// The same artwork moved, scaled or turned.
    pub fn transformed(&self, by: &Affine) -> Drawing {
        let shapes = self.shapes().iter().map(|s| s.transformed(by)).collect();
        match &self.art {
            Art::Over { still: s, .. } => Drawing { id: Id::new(), art: Art::Over { still: Still { place: by.mul(&s.place), ..*s }, shapes } },
            Art::Vector(_) => Drawing::new(shapes),
            Art::Pixels(p) => Drawing::of_pixels(Pixels { place: by.mul(&p.place), ..p.clone() }),
        }
    }
    /// The area of each thing in it.
    pub fn bounds(&self) -> impl Iterator<Item = Rect> {
        self.still().map(Still::bounds).into_iter().chain(self.pixels().map(Pixels::bounds)).chain(self.shapes().iter().map(Shape::bounds))
    }
}

impl Item {
    pub fn new(start: Tick, len: Tick, kind: Kind) -> Item {
        Item { id: Id::new(), name: String::new(), start, len, kind, link: None, tween: None, effects: Vec::new(), into: None }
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
            Kind::Instance(_) | Kind::Clip(_) | Kind::Title(_) => None,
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
    pub fn title(&self) -> Option<&Title> {
        if let Kind::Title(t) = &self.kind { Some(t) } else { None }
    }
    /// Where it is on the stage, for the kinds that can be moved around it.
    pub fn motion(&self) -> Option<&Motion> {
        match &self.kind {
            Kind::Instance(i) => Some(&i.motion),
            Kind::Title(t) => Some(&t.motion),
            Kind::Clip(Clip { part: Part::Picture(m), .. }) => Some(m),
            Kind::Clip(_) => None,
            Kind::Cel(_) | Kind::Group(_) => self.tween.as_ref(),
        }
    }
    pub(crate) fn motion_mut(&mut self) -> Option<&mut Motion> {
        match &mut self.kind {
            Kind::Instance(i) => Some(&mut i.motion),
            Kind::Title(t) => Some(&mut t.motion),
            Kind::Clip(Clip { part: Part::Picture(m), .. }) => Some(m),
            Kind::Clip(_) => None,
            Kind::Cel(_) | Kind::Group(_) => self.tween.as_mut(),
        }
    }
    /// Changes the moment of each of its keyframes, its effects' included. They count from its start.
    pub(crate) fn move_keys(&mut self, mut change: impl FnMut(Tick) -> Tick) {
        if let Some(m) = self.motion_mut() {
            m.keys.iter_mut().for_each(|k| k.at = change(k.at));
            m.keys.dedup_by_key(|k| k.at);
        }
        self.effects.iter_mut().for_each(|e| e.times(&mut change));
    }
    /// The same for the volume curve as well, which doesn't have to be on frames. Anything new that
    /// happens at a moment inside an item belongs in one of these two.
    pub(crate) fn move_times(&mut self, mut change: impl FnMut(Tick) -> Tick) {
        self.move_keys(&mut change);
        if let Kind::Clip(Clip { part: Part::Sound(s), .. }) = &mut self.kind {
            s.levels.iter_mut().for_each(|l| l.at = change(l.at));
        }
    }
    /// Its cels, whether it is one or a group of them. Nothing else has any.
    pub fn cels(&self) -> Vec<Cel> {
        match &self.kind {
            Kind::Instance(_) | Kind::Clip(_) | Kind::Title(_) => Vec::new(),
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
            Kind::Title(t) => t.motion.start_later(from - self.start),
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
        let later = new.start - self.start;
        if let Some(m) = &mut new.tween {
            m.start_later(later);
        }
        new.effects = self.effects.iter().map(|e| e.part(later, later + new.len, self.len)).collect();
        if new.start > self.start {
            new.into = None;
        }
        Some(new)
    }
}

impl Layer {
    pub fn new(name: impl Into<String>) -> Layer {
        Layer { id: Id::new(), name: name.into(), hidden: false, locked: false, guide: false, masking: Masking::None, blend: Blend::Normal, items: Vec::new(), effects: Vec::new() }
    }
    /// Whether what's on it can be picked and changed on the stage.
    pub fn in_reach(&self) -> bool {
        !self.hidden && !self.locked
    }
    /// Whether everything that a lock looks after is the same: what's on it, and how that looks.
    pub(crate) fn is_as_locked(&self, was: &Layer) -> bool {
        self.items == was.items && self.effects == was.effects && (self.guide, self.masking, self.blend) == (was.guide, was.masking, was.blend)
    }
    /// Whether it's seen and heard. Guides only are on the timeline that's being worked on.
    pub fn shows(&self, guides: bool) -> bool {
        !self.hidden && (guides || !self.guide)
    }
    pub fn item_at(&self, t: Tick) -> Option<&Item> {
        self.items.get(self.items.partition_point(|i| i.end() <= t)).filter(|i| i.contains(t))
    }
    pub fn end(&self) -> Tick {
        self.items.last().map_or(Tick::ZERO, Item::end)
    }
}

impl Timeline {
    /// When it's over. Guide layers don't make it any longer.
    pub fn end(&self) -> Tick {
        self.layers.iter().filter(|l| !l.guide).map(|l| l.end()).max().unwrap_or_default()
    }
    /// The end of the last thing on it, guide layers included.
    pub fn last_end(&self) -> Tick {
        self.layers.iter().map(|l| l.end()).max().unwrap_or_default()
    }
    pub fn layer(&self, id: Id) -> Option<&Arc<Layer>> {
        self.layers.iter().find(|l| l.id == id)
    }
    /// Which layer an item is on, and the item.
    pub fn item(&self, id: Id) -> Option<(usize, &Item)> {
        self.layers.iter().enumerate().find_map(|(n, l)| Some((n, l.items.iter().find(|i| i.id == id)?)))
    }
    /// The same for many at once, in the order they're given. Any that aren't here are left out.
    /// It goes through the timeline once, where asking for each would go through it every time.
    pub fn find_all(&self, ids: &[Id]) -> Vec<(usize, &Item)> {
        if let [one] = ids {
            return self.item(*one).into_iter().collect();
        }
        let wanted: HashSet<Id> = ids.iter().copied().collect();
        let all = self.layers.iter().enumerate().flat_map(|(n, l)| l.items.iter().map(move |i| (n, i)));
        let found: HashMap<Id, (usize, &Item)> = all.filter(|(_, i)| wanted.contains(&i.id)).map(|(n, i)| (i.id, (n, i))).collect();
        ids.iter().filter_map(|id| found.get(id).copied()).collect()
    }
}

impl Project {
    pub fn new(rate: Rate, stage: (u32, u32)) -> Project {
        let main = Timeline { layers: vec![Arc::new(Layer::new("Layer 1"))], ..Timeline::default() };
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

    /// The project as an export sees it: without its guide layers, and with the hidden ones back if
    /// they're wanted.
    pub fn finished(&self, hidden: bool) -> Project {
        let mut p = self.clone();
        let hides = |l: &Layer| l.guide || (l.hidden && !hidden);
        let settle = |t: &mut Arc<Timeline>| {
            if t.layers.iter().all(|l| l.hidden == hides(l)) {
                return;
            }
            for l in &mut Arc::make_mut(t).layers {
                let hide = hides(l);
                if l.hidden != hide {
                    Arc::make_mut(l).hidden = hide;
                }
            }
        };
        settle(&mut p.main);
        for s in &mut p.scenes {
            if s.timeline.layers.iter().any(|l| l.hidden != hides(l)) {
                settle(&mut Arc::make_mut(s).timeline);
            }
        }
        p
    }

    /// Every drawing in use, each possibly more than once.
    pub fn drawings(&self) -> impl Iterator<Item = &Arc<Drawing>> {
        self.items().flat_map(|i| -> Box<dyn Iterator<Item = &Arc<Drawing>>> {
            match &i.kind {
                Kind::Cel(d) | Kind::Title(Title { drawing: d, .. }) => Box::new(std::iter::once(d)),
                Kind::Group(cels) => Box::new(cels.iter().map(|c| &c.drawing)),
                Kind::Instance(_) | Kind::Clip(_) => Box::new(std::iter::empty()),
            }
        })
    }

    pub fn drawings_mut(&mut self) -> impl Iterator<Item = &mut Arc<Drawing>> {
        self.timelines_mut().flat_map(|t| &mut t.layers).flat_map(|l| &mut Arc::make_mut(l).items).flat_map(
            |i| -> Box<dyn Iterator<Item = &mut Arc<Drawing>>> {
                match &mut i.kind {
                    Kind::Cel(d) | Kind::Title(Title { drawing: d, .. }) => Box::new(std::iter::once(d)),
                    Kind::Group(cels) => Box::new(cels.iter_mut().map(|c| &mut c.drawing)),
                    Kind::Instance(_) | Kind::Clip(_) => Box::new(std::iter::empty()),
                }
            },
        )
    }
}

/// In the project's own text, a drawing is only its id. The artwork is stored separately, so
/// saving a small change doesn't rewrite every drawing.
pub(crate) mod by_id {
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
