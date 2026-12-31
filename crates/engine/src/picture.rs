//! Works out what a timeline looks like at one moment.

use crate::clip::Still;
use crate::effects::{Effect, What, reach};
use crate::palette::Swatch;
use crate::project::{Art, Color, Drawing, Id, Item, Kind, Layer, Project, Timeline};
use crate::time::Tick;
use geom::Affine;
use std::sync::Arc;

/// What the stage looks like at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub stage: (u32, u32),
    pub background: Color,
    pub palette: Arc<Vec<Swatch>>,
    /// Bottom first.
    pub drawings: Vec<Placed>,
    /// Runs of drawings that are put together before something is done to them all. They're either
    /// inside each other or apart, and outer ones come first.
    pub groups: Vec<Group>,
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
    /// Rubbed out so far by an eraser that's still down: anywhere its path goes round.
    pub cut: Option<Arc<geom::Path>>,
    /// Still being drawn. Its shapes can be in pieces that overlap, so they cover anywhere one of
    /// them goes round, and it's a new drawing after every movement.
    pub live: bool,
}

/// The drawings from `from` up to `to`, and what's done to them together.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub from: usize,
    pub to: usize,
    pub look: Look,
    /// It changes the background too, as an effect on the whole main timeline does.
    pub background: bool,
}

/// Something done to a finished group of drawings. Sizes are in stage pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    /// 1 is solid.
    Fade(f32),
    /// The half of a crossfade that's arriving. It's added to what's leaving, so that two solid
    /// pictures stay solid all the way through.
    Arrive(f32),
    /// Holds a crossfade together.
    Whole,
    Blur { size: f32, edges: bool },
    /// Each from -1 to 1, and `hue` in degrees.
    Color { brightness: f32, contrast: f32, saturation: f32, warmth: f32, hue: f32 },
    Glow { size: f32, strength: f32, least: f32 },
    /// A different `seed` gives different specks.
    Grain { strength: f32, size: f32, seed: u32 },
    Vignette { strength: f32, size: f32, softness: f32 },
}

impl Placed {
    pub fn new(drawing: Arc<Drawing>, at: Affine, item: Id) -> Placed {
        Placed { drawing, at, item, alpha: 1.0, tint: None, cut: None, live: false }
    }
}

impl Picture {
    fn empty(project: &Project) -> Picture {
        Picture { stage: project.stage, background: project.background, palette: project.palette.clone(), drawings: Vec::new(), groups: Vec::new() }
    }

    /// Adds drawings before the one at `n`. With `join`, they become part of any groups that end
    /// there.
    pub fn insert(&mut self, n: usize, new: Vec<Placed>, join: bool) {
        for g in &mut self.groups {
            if n <= g.from && !g.background {
                g.from += new.len();
                g.to += new.len();
            } else if n < g.to || (n == g.to && (join || g.background)) {
                g.to += new.len();
            }
        }
        self.drawings.splice(n..n, new);
    }

    /// Takes out the drawings that don't pass.
    pub fn retain(&mut self, keep: impl Fn(&Placed) -> bool) {
        let mut kept = vec![0];
        for p in &self.drawings {
            kept.push(kept[kept.len() - 1] + usize::from(keep(p)));
        }
        self.drawings.retain(|p| keep(p));
        for g in &mut self.groups {
            (g.from, g.to) = (kept[g.from], kept[g.to]);
        }
        self.groups.retain(|g| g.from < g.to || g.background);
    }

    /// Puts another picture on top of this one.
    pub fn cover_with(&mut self, over: Picture) {
        let n = self.drawings.len();
        // The background is already there.
        self.groups.extend(over.groups.into_iter().filter(|g| !g.background).map(|g| Group { from: g.from + n, to: g.to + n, ..g }));
        self.drawings.extend(over.drawings);
    }

    fn open(&mut self, look: Look, background: bool) {
        let n = self.drawings.len();
        // Its end isn't known yet.
        self.groups.push(Group { from: n, to: usize::MAX, look, background });
    }
    /// Ends every group opened since there were `count`.
    fn close(&mut self, count: usize) {
        let n = self.drawings.len();
        for g in self.groups[count..].iter_mut().filter(|g| g.to == usize::MAX) {
            g.to = n;
        }
        let mut k = 0;
        self.groups.retain(|g| {
            k += 1;
            k <= count || g.from < g.to || g.background
        });
    }

    /// Opens a group for each effect, the last one outermost, and says where that puts what's
    /// inside them.
    fn enter(&mut self, effects: &[Effect], t: Tick, len: Tick, at: &Affine, background: bool, seed: u32) -> Affine {
        let mut at = *at;
        for e in effects.iter().rev().filter(|e| !e.off) {
            let get = |key: &str| e.get(key, t);
            let part = |key: &str| get(key) / 100.0;
            let scale = at.mean_scale();
            let look = match e.what {
                What::Position => {
                    at = at.mul(&e.matrix(t, self.stage));
                    continue;
                }
                What::Opacity => (part("amount") < 1.0).then_some(Look::Fade(part("amount"))),
                What::Fade => Some(e.faded(t, len)).filter(|f| *f < 1.0).map(Look::Fade),
                What::Blur => (get("size") > 0.0).then_some(Look::Blur { size: get("size") * scale, edges: get("edges") > 0.5 }),
                What::Color => {
                    let look =
                        Look::Color { brightness: part("brightness"), contrast: part("contrast"), saturation: part("saturation"), warmth: part("warmth"), hue: get("hue") };
                    let nothing = Look::Color { brightness: 0.0, contrast: 0.0, saturation: 0.0, warmth: 0.0, hue: 0.0 };
                    Some(look).filter(|l| *l != nothing)
                }
                What::Glow => (get("strength") > 0.0).then_some(Look::Glow { size: get("size") * scale, strength: part("strength"), least: part("least") }),
                What::Grain => (get("strength") > 0.0).then_some(Look::Grain { strength: part("strength"), size: get("size") * scale, seed }),
                What::Vignette => {
                    (get("strength") > 0.0).then_some(Look::Vignette { strength: part("strength"), size: part("size"), softness: part("softness") })
                }
                What::Volume | What::Pan | What::Equalizer | What::Compressor | What::Reverb => None,
            };
            if let Some(look) = look {
                self.open(look, background);
            }
        }
        at
    }
}

/// The one question everything else asks: what does the project look like at `t`?
/// The stage, playback and every export use this answer.
pub fn evaluate(project: &Project, t: Tick) -> Picture {
    evaluate_in(project, None, t)
}

/// The same for any timeline. `None` is the main one.
pub fn evaluate_in(project: &Project, which: Option<Id>, t: Tick) -> Picture {
    let mut picture = Picture::empty(project);
    // Pictures only change on whole frames, even while playing.
    let frame = project.rate.frame_at(t);
    if let Some(timeline) = project.timeline(which) {
        let look = Looking { project, seed: frame as u32, top: None, depth: 0, only: None, guides: true };
        look.timeline(timeline, project.rate.frames(frame), &Affine::IDENTITY, which.is_none(), &mut picture);
    }
    picture
}

/// The same without its guide layers, as it looks wherever it's used.
pub(crate) fn evaluate_finished(project: &Project, which: Option<Id>, t: Tick) -> Picture {
    let mut picture = Picture::empty(project);
    let frame = project.rate.frame_at(t);
    if let Some(timeline) = project.timeline(which) {
        let look = Looking { project, seed: frame as u32, top: None, depth: 0, only: None, guides: false };
        look.timeline(timeline, project.rate.frames(frame), &Affine::IDENTITY, false, &mut picture);
    }
    picture
}

/// What one layer of a timeline shows, bottom first, without what its effects do to the look of it.
pub fn evaluate_layer(project: &Project, which: Option<Id>, layer: Id, t: Tick) -> Vec<Placed> {
    let mut picture = Picture::empty(project);
    let frame = project.rate.frame_at(t);
    if let Some(timeline) = project.timeline(which) {
        let look = Looking { project, seed: frame as u32, top: None, depth: 0, only: Some(layer), guides: true };
        look.timeline(timeline, project.rate.frames(frame), &Affine::IDENTITY, false, &mut picture);
    }
    picture.drawings
}

/// Scenes this deep only come from a damaged file.
pub(crate) const DEEPEST: usize = 64;

/// What a layer shows at a moment.
pub(crate) enum Showing<'a> {
    One(&'a Item),
    /// Partway from one item to the next.
    Both { from: &'a Item, to: &'a Item, along: f32 },
}

impl Layer {
    pub(crate) fn showing(&self, t: Tick, frame: Tick) -> Option<Showing<'_>> {
        let n = self.items.partition_point(|i| i.end() <= t);
        let item = self.items.get(n);
        let pair = |a: usize, b: usize| {
            let (from, to) = (self.items.get(a)?, self.items.get(b)?);
            let half = reach(Some(from), to);
            // The change is spread over the frames it covers, with neither end at nothing.
            let passed = t + Tick(frame.0 / 2) - (to.start - half);
            (half > Tick::ZERO && t >= to.start - half && t < to.start + half)
                .then(|| Showing::Both { from, to, along: (passed.0 as f64 / (half.0 * 2) as f64).clamp(0.0, 1.0) as f32 })
        };
        let changing = n.checked_sub(1).and_then(|b| pair(b, n)).or_else(|| pair(n, n + 1));
        changing.or_else(|| item.filter(|i| i.contains(t)).map(Showing::One))
    }
}

struct Looking<'a> {
    project: &'a Project,
    seed: u32,
    /// The item on the outermost timeline that this is part of.
    top: Option<Id>,
    depth: usize,
    /// Leaves out the other layers.
    only: Option<Id>,
    /// Guide layers only show on the timeline that's being worked on, not in what's placed on it.
    guides: bool,
}

impl Looking<'_> {
    fn timeline(&self, timeline: &Timeline, t: Tick, at: &Affine, background: bool, out: &mut Picture) {
        let count = out.groups.len();
        let at = out.enter(&timeline.effects, t, timeline.end(), at, background, self.seed);
        for layer in timeline.layers.iter().rev().filter(|l| !l.hidden && (self.guides || !l.guide) && self.only.is_none_or(|o| o == l.id)) {
            let Some(showing) = layer.showing(t, self.project.rate.frame()) else { continue };
            let count = out.groups.len();
            let at = out.enter(&layer.effects, t, layer.end(), &at, false, self.seed);
            match showing {
                Showing::One(item) => self.item(item, t, &at, out),
                Showing::Both { from, to, along } => {
                    out.open(Look::Whole, false);
                    for (item, look) in [(from, Look::Fade(1.0 - along)), (to, Look::Arrive(along))] {
                        let count = out.groups.len();
                        out.open(look, false);
                        self.item(item, t, &at, out);
                        out.close(count);
                    }
                }
            }
            out.close(count);
        }
        out.close(count);
    }

    /// `t` can be outside the item, while it's turning into another. It carries on if it can, and
    /// otherwise holds still.
    fn item(&self, item: &Item, t: Tick, at: &Affine, out: &mut Picture) {
        let count = out.groups.len();
        let local = t - item.start;
        let at = out.enter(&item.effects, local, item.len, at, false, self.seed);
        self.inside(item, local, &at, out);
        out.close(count);
    }

    fn inside(&self, item: &Item, t: Tick, at: &Affine, out: &mut Picture) {
        let project = self.project;
        let top = self.top.unwrap_or(item.id);
        let place = |drawing: Arc<Drawing>, at: Affine| Placed::new(drawing, at, top);
        match &item.kind {
            Kind::Clip(c) => {
                let (Some(media), Some(motion)) = (project.media(c.media), item.motion()) else { return };
                let still = Still { media: c.media, at: media.inside_picture(c.media_time(t)), size: media.size, place: Affine::IDENTITY };
                // The same picture always gets the same id, and never one a drawing could have.
                let id = Id(-(c.media.0 ^ still.at.0).abs());
                out.drawings.push(place(Arc::new(Drawing { id, art: Art::Over { still, shapes: Vec::new() } }), at.mul(&motion.matrix_at(t))));
            }
            Kind::Title(title) => {
                if !title.drawing.is_empty() {
                    out.drawings.push(place(title.drawing.clone(), at.mul(&title.motion.matrix_at(t))));
                }
            }
            Kind::Cel(_) | Kind::Group(_) => {
                let now = (item.start + t).max(item.start).min(item.end() - Tick(1));
                let at = item.tween.as_ref().map_or(*at, |m| at.mul(&m.matrix_at(t)));
                out.drawings.extend(item.drawing_at(now).filter(|d| !d.is_empty()).map(|d| place(d.clone(), at)));
            }
            Kind::Instance(i) => {
                let Some(scene) = project.scene(i.scene).filter(|_| self.depth < DEEPEST) else { return };
                // Before its start, it holds still unless there's more of the scene to show.
                let t = if t < Tick::ZERO { t.max(Tick::ZERO - i.takes(i.offset.max(Tick::ZERO))) } else { t };
                let inner = i.scene_time(t, project.scene_len(i.scene), project.rate.frame());
                let look = Looking { top: Some(top), depth: self.depth + 1, only: None, guides: false, ..*self };
                look.timeline(&scene.timeline, inner, &at.mul(&i.motion.matrix_at(t)), false, out);
            }
        }
    }
}
