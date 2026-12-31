//! Works out what a timeline looks like at one moment.

use crate::clip::Still;
use crate::art;
use crate::blend::Blend;
use crate::effects::{Effect, What, reach};
use crate::masks::Masking;
use crate::palette::Swatch;
use crate::project::{Art, Color, Drawing, Id, Item, Kind, Layer, Project, Timeline};
use crate::time::Tick;
use crate::tone::Tone;
use geom::{Affine, Vec2};
use std::ops::Range;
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
    /// Sideways, and up and down.
    Blur { size: Vec2, edges: bool },
    /// Each from -1 to 1, and `hue` in degrees.
    Color { brightness: f32, contrast: f32, saturation: f32, warmth: f32, hue: f32 },
    /// Every color in it changes in the same way.
    Tone(Tone),
    Glow { size: f32, strength: f32, least: f32 },
    /// A shadow, shade or glow in the shape of what it's on: moved over by `by`, softened and made
    /// `strength` times as strong. It's under it, or on it and only along the edges.
    Shadow { color: Color, size: Vec2, by: Vec2, strength: f32, inside: bool, rest: Rest },
    /// Light on the edges facing away from `by`, and shade on the ones facing that way.
    Bevel { light: Color, dark: Color, size: Vec2, by: Vec2, strength: f32, inside: bool, outside: bool, rest: Rest },
    /// A different `seed` gives different specks.
    Grain { strength: f32, size: f32, seed: u32 },
    Vignette { strength: f32, size: f32, softness: f32 },
    /// The last `by` drawings are a mask. They aren't shown, and the others only are where those are.
    Masked { by: usize },
    /// Mixes with what's under it in some other way than covering it. What's under it is everything
    /// before it in the group that it's right inside of.
    Blend(Blend),
}

/// What becomes of the artwork that something has a shadow of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rest {
    #[default]
    Shown,
    /// There's a hole in its shape.
    Cut,
    /// Not there, so all of the shadow shows.
    Hidden,
}

impl Placed {
    pub fn new(drawing: Arc<Drawing>, at: Affine, item: Id) -> Placed {
        Placed { drawing, at, item, alpha: 1.0, tint: None, cut: None, live: false }
    }
    /// Whether there's any of it in a place on the stage.
    fn covers(&self, at: Vec2) -> bool {
        let Some(at) = self.at.inverse().map(|back| back.apply(at)) else { return false };
        self.drawing.still().is_some_and(|s| s.within(at).is_some()) || self.drawing.pixels().is_some_and(|p| p.color_at(at).is_some()) || art::hit(self.drawing.shapes(), at, 0.0).is_some()
    }
}

impl Group {
    /// The drawings at its end that are a mask for the rest.
    pub fn mask(&self) -> Range<usize> {
        let by = if let Look::Masked { by } = self.look { by } else { 0 };
        self.to - by..self.to
    }
}

/// The groups that aren't in any other of these, each with the ones inside it.
pub fn outermost(groups: &[Group]) -> impl Iterator<Item = (&Group, &[Group])> {
    let mut left = groups;
    std::iter::from_fn(move || {
        let (g, after) = left.split_first()?;
        let inside = after.iter().take_while(|h| h.from >= g.from && h.to <= g.to).count();
        let (inner, rest) = after.split_at(inside);
        left = rest;
        Some((g, inner))
    })
}

impl Picture {
    fn empty(project: &Project) -> Picture {
        Picture { stage: project.stage, background: project.background, palette: project.palette.clone(), drawings: Vec::new(), groups: Vec::new() }
    }

    /// Adds drawings before the one at `n`. With `join`, they become part of any groups that end
    /// there.
    pub fn insert(&mut self, n: usize, new: Vec<Placed>, join: bool) {
        for g in &mut self.groups {
            let mask = g.mask().start;
            if n <= g.from && !g.background {
                g.from += new.len();
                g.to += new.len();
            } else if n < g.to || (n == g.to && (join || g.background)) {
                g.to += new.len();
                if let Look::Masked { by } = &mut g.look
                    && n > mask
                {
                    *by += new.len();
                }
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
            let mask = g.mask();
            if let Look::Masked { by } = &mut g.look {
                *by = kept[mask.end] - kept[mask.start];
            }
            (g.from, g.to) = (kept[g.from], kept[g.to]);
        }
        self.groups.retain(|g| g.from < g.to || g.background);
    }

    /// Whether a mask hides the drawing at `n` in a place on the stage. It always does if it's in the
    /// mask itself.
    pub fn is_masked(&self, n: usize, at: Vec2) -> bool {
        let masks = self.groups.iter().filter(|g| g.from <= n && n < g.to && matches!(g.look, Look::Masked { .. }));
        masks.map(Group::mask).any(|mask| n >= mask.start || !self.drawings[mask].iter().any(|p| p.covers(at)))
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
    /// Adds some of another picture's drawings, and the groups around those.
    fn append(&mut self, other: &Picture, drawings: Range<usize>, groups: &[Group]) {
        let n = self.drawings.len();
        self.groups.extend(groups.iter().map(|g| Group { from: g.from - drawings.start + n, to: g.to - drawings.start + n, ..*g }));
        self.drawings.extend_from_slice(&other.drawings[drawings]);
    }

    /// Adds what a mask covers, with the mask. Whatever is blended is masked by itself, so that it
    /// still mixes with everything under the mask too, and not only with what's in it.
    fn append_masked(&mut self, shown: &Picture, mask: &Picture) {
        // Without a mask nothing gets through, and without anything under it nothing shows.
        if mask.drawings.is_empty() {
            return;
        }
        let mut add = |drawings: Range<usize>, groups: &[Group], blend: Option<Look>| {
            if drawings.is_empty() {
                return;
            }
            let count = self.groups.len();
            blend.into_iter().for_each(|look| self.open(look, false));
            self.open(Look::Masked { by: mask.drawings.len() }, false);
            self.append(shown, drawings, groups);
            self.append(mask, 0..mask.drawings.len(), &mask.groups);
            self.close(count);
        };
        let (mut from, mut at) = (0, 0);
        let mut k = 0;
        for (g, inner) in outermost(&shown.groups) {
            if let Look::Blend(_) = g.look {
                add(from..g.from, &shown.groups[at..k], None);
                add(g.from..g.to, inner, Some(g.look));
                (from, at) = (g.to, k + 1 + inner.len());
            }
            k += 1 + inner.len();
        }
        add(from..shown.drawings.len(), &shown.groups[at..], None);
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
                What::Blur => Some(e.softness(t) * scale).filter(|s| *s != Vec2::ZERO).map(|size| Look::Blur { size, edges: get("edges") > 0.5 }),
                What::Color => {
                    let look =
                        Look::Color { brightness: part("brightness"), contrast: part("contrast"), saturation: part("saturation"), warmth: part("warmth"), hue: get("hue") };
                    let nothing = Look::Color { brightness: 0.0, contrast: 0.0, saturation: 0.0, warmth: 0.0, hue: 0.0 };
                    Some(look).filter(|l| *l != nothing)
                }
                What::Tint | What::Channels => e.tone(t).filter(|t| *t != Tone::SAME).map(Look::Tone),
                What::Glow => (get("strength") > 0.0).then_some(Look::Glow { size: get("size") * scale, strength: part("strength"), least: part("least") }),
                What::Shadow | What::InnerShade | What::ColoredGlow | What::Bevel => edging(e, t, scale),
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

/// What an effect on the edges of something does at a moment.
fn edging(e: &Effect, t: Tick, scale: f32) -> Option<Look> {
    let get = |key: &str| e.get(key, t);
    let yes = |key: &str| get(key) > 0.5;
    let color = |keys: [&str; 3], opacity: &str| {
        let [r, g, b] = keys.map(|k| get(k).round() as u8);
        Color([r, g, b, (get(opacity) * 2.55).round() as u8])
    };
    let first = color(["red", "green", "blue"], "opacity");
    let (size, strength) = (e.softness(t) * scale, get("strength") / 100.0);
    // Light comes from the same side whichever way something is turned.
    let (down, across) = get("angle").to_radians().sin_cos();
    let by = Vec2::new(across, down) * (get("distance") * scale);
    let rest = if yes("cut") { Rest::Cut } else { Rest::Shown };
    let inside = e.what == What::InnerShade || yes("inside");
    let look = match e.what {
        What::Bevel => Look::Bevel { light: first, dark: color(["dark_red", "dark_green", "dark_blue"], "dark_opacity"), size, by, strength, inside, outside: yes("outside"), rest },
        What::Shadow if yes("alone") => Look::Shadow { color: first, size, by, strength, inside, rest: Rest::Hidden },
        _ => Look::Shadow { color: first, size, by, strength, inside, rest },
    };
    let nothing = match look {
        Look::Bevel { light, dark, inside, outside, .. } => (light.0[3] == 0 && dark.0[3] == 0) || by == Vec2::ZERO || !(inside || outside),
        _ => first.0[3] == 0,
    };
    // Without the artwork, nothing is something too.
    (rest != Rest::Shown || yes("alone") || !(nothing || strength <= 0.0)).then_some(look)
}

/// The one question everything else asks: what does the project look like at `t`?
/// The stage, playback and every export use this answer.
pub fn evaluate(project: &Project, t: Tick) -> Picture {
    evaluate_in(project, None, t)
}

/// The same for any timeline. `None` is the main one.
pub fn evaluate_in(project: &Project, which: Option<Id>, t: Tick) -> Picture {
    look(project, which, t, None, true, None)
}

/// The same while a mask layer is being worked on: it's half see-through, on top of all of what it
/// masks.
pub fn evaluate_open(project: &Project, which: Option<Id>, t: Tick, mask: Option<Id>) -> Picture {
    look(project, which, t, None, true, mask)
}

/// The same without its guide layers, as it looks wherever it's used.
pub(crate) fn evaluate_finished(project: &Project, which: Option<Id>, t: Tick) -> Picture {
    look(project, which, t, None, false, None)
}

/// What one layer of a timeline shows, bottom first, without what its effects do to the look of it.
pub fn evaluate_layer(project: &Project, which: Option<Id>, layer: Id, t: Tick) -> Vec<Placed> {
    look(project, which, t, Some(layer), true, None).drawings
}

fn look(project: &Project, which: Option<Id>, t: Tick, only: Option<Id>, guides: bool, open: Option<Id>) -> Picture {
    let mut picture = Picture::empty(project);
    // Pictures only change on whole frames, even while playing.
    let frame = project.rate.frame_at(t);
    if let Some(timeline) = project.timeline(which) {
        let look = Looking { project, seed: frame as u32, top: None, depth: 0, only, guides, open };
        // Effects on the main timeline change the background too.
        let background = which.is_none() && only.is_none();
        look.timeline(timeline, project.rate.frames(frame), &Affine::IDENTITY, background, &mut picture);
    }
    picture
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
    /// The mask layer that's being worked on.
    open: Option<Id>,
}

/// How solid a mask is while it's being worked on.
const OPEN_MASK: f32 = 0.5;

impl Looking<'_> {
    fn timeline(&self, timeline: &Timeline, t: Tick, at: &Affine, background: bool, out: &mut Picture) {
        let count = out.groups.len();
        let at = out.enter(&timeline.effects, t, timeline.end(), at, background, self.seed);
        let layers = &timeline.layers;
        let mut left = layers.len();
        while let Some(n) = left.checked_sub(1) {
            left = n;
            if self.only.is_some() {
                if self.only == Some(layers[n].id) {
                    self.layer(&layers[n], t, &at, out);
                }
                continue;
            }
            let Some(m) = (layers[n].masking == Masking::Mask).then_some(n).or_else(|| timeline.mask_of(n)) else {
                self.layer(&layers[n], t, &at, out);
                continue;
            };
            // A mask, and everything it masks.
            left = m;
            let mask = &layers[m];
            let masked = |out: &mut Picture| layers[m + 1..=n].iter().rev().for_each(|l| self.layer(l, t, &at, out));
            if !mask.shows(self.guides) {
                masked(out);
            } else if self.open == Some(mask.id) {
                masked(out);
                let count = out.groups.len();
                out.open(Look::Fade(OPEN_MASK), false);
                self.layer(mask, t, &at, out);
                out.close(count);
            } else {
                let (mut shown, mut by) = (Picture::empty(self.project), Picture::empty(self.project));
                masked(&mut shown);
                self.layer(mask, t, &at, &mut by);
                out.append_masked(&shown, &by);
            }
        }
        out.close(count);
    }

    fn layer(&self, layer: &Layer, t: Tick, at: &Affine, out: &mut Picture) {
        let Some(showing) = layer.showing(t, self.project.rate.frame()).filter(|_| layer.shows(self.guides)) else { return };
        let count = out.groups.len();
        if !layer.blend.is_normal() && layer.masking != Masking::Mask {
            out.open(Look::Blend(layer.blend), false);
        }
        let at = out.enter(&layer.effects, t, layer.end(), at, false, self.seed);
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
                let look = Looking { top: Some(top), depth: self.depth + 1, only: None, guides: false, open: None, ..*self };
                look.timeline(&scene.timeline, inner, &at.mul(&i.motion.matrix_at(t)), false, out);
            }
        }
    }
}
