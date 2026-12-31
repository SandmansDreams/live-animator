//! Scenes, their instances, and the keyframes that move them.

use crate::clip::{Clip, tidy};
use crate::picture::evaluate_finished;
use crate::project::{Id, Project, Timeline};
use crate::time::Tick;
use geom::raw::{self, Cubic};
use geom::walk::cubic_point;
use geom::{Affine, Rect, Vec2, lerp};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A reusable piece of the project with its own timeline, kept in the library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub id: Id,
    pub name: String,
    pub timeline: Arc<Timeline>,
}

/// One placement of a scene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Instance {
    pub scene: Id,
    /// How far into the scene it starts.
    #[serde(default)]
    pub offset: Tick,
    /// Starts the scene again when it runs out. Otherwise its last frame stays.
    pub looping: bool,
    /// How fast it plays. 1 is normal.
    #[serde(default = "normal", skip_serializing_if = "is_normal")]
    pub speed: f64,
    #[serde(flatten)]
    pub motion: Motion,
}

/// Where something is on the stage, and how that changes. Instances and pictures always have one, and drawings get one when they're tweened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    /// The point inside it that it turns and scales around.
    pub pivot: Vec2,
    /// In order. There's always at least one.
    pub keys: Vec<Key>,
}

/// A place set at a moment, counted from the start of the item.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub at: Tick,
    pub place: Place,
    /// How it moves on to the next keyframe.
    #[serde(default)]
    pub ease: Ease,
    /// Which way the path to the next keyframe bends. It's straight if there's none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bend: Option<Bend>,
}

/// The curve between two keyframes. It holds on to both, so it follows when either is moved.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bend {
    /// From where it leaves the first, towards where it's heading.
    pub leave: Vec2,
    /// From where it arrives at the next, back towards where it came from.
    pub arrive: Vec2,
}

impl Bend {
    /// The bend that makes a path follow `c`.
    pub fn of(c: &Cubic) -> Bend {
        Bend { leave: c[1] - c[0], arrive: c[2] - c[3] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// Where the pivot goes.
    pub at: Vec2,
    pub scale: Vec2,
    /// Degrees, clockwise. Can go past 360 for more than one turn.
    pub turn: f32,
    /// Degrees that its upright lines lean over by.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub skew: f32,
}

fn normal() -> f64 {
    1.0
}
fn is_normal(v: &f64) -> bool {
    *v == 1.0
}
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    #[default]
    Even,
    SpeedUp,
    SlowDown,
    Both,
    /// Stays put, then jumps.
    Jump,
}

impl Ease {
    pub const ALL: [(Ease, &'static str); 5] =
        [(Ease::Even, "Even"), (Ease::SpeedUp, "Speed up"), (Ease::SlowDown, "Slow down"), (Ease::Both, "Speed up, then slow down"), (Ease::Jump, "Jump")];

    /// How far along the movement is, given how much of the time has passed.
    pub fn apply(self, t: f32) -> f32 {
        match self {
            Ease::Even => t,
            Ease::SpeedUp => t * t,
            Ease::SlowDown => t * (2.0 - t),
            Ease::Both => t * t * (3.0 - 2.0 * t),
            Ease::Jump => 0.0,
        }
    }
}

impl Place {
    pub fn at(at: Vec2) -> Place {
        Place { at, scale: Vec2::new(1.0, 1.0), turn: 0.0, skew: 0.0 }
    }
    pub fn matrix(&self, pivot: Vec2) -> Affine {
        let turned = Affine::translate(self.at.x, self.at.y).mul(&Affine::rotate(self.turn.to_radians()));
        let lean = Affine { m: [1.0, 0.0, self.skew.to_radians().tan(), 1.0, 0.0, 0.0] };
        turned.mul(&lean).mul(&Affine::scale(self.scale.x, self.scale.y)).mul(&Affine::translate(-pivot.x, -pivot.y))
    }
    /// The place that puts things where `m` does, with the pivot at `pivot`.
    pub fn of(m: &Affine, pivot: Vec2) -> Place {
        let d = m.decompose();
        Place { at: m.apply(pivot), scale: Vec2::new(d.sx, d.sy), turn: d.rotation.to_degrees(), skew: d.skew.atan().to_degrees() }
    }
    fn lerp(&self, o: &Place, t: f32) -> Place {
        Place { at: self.at.lerp(o.at, t), scale: self.scale.lerp(o.scale, t), turn: lerp(self.turn, o.turn, t), skew: lerp(self.skew, o.skew, t) }
    }
    pub fn is_finite(&self) -> bool {
        self.at.is_finite() && self.scale.is_finite() && self.turn.is_finite() && self.skew.is_finite()
    }
}

impl Motion {
    /// Stays in one place, with the pivot at `at`.
    pub fn new(pivot: Vec2, at: Vec2) -> Motion {
        Motion { pivot, keys: vec![Key { at: Tick::ZERO, place: Place::at(at), ease: Ease::Even, bend: None }] }
    }

    /// Turns and scales around another point from now on. At every keyframe it's still where it was, but
    /// it can get from one to the next in another way.
    pub(crate) fn set_pivot(&mut self, pivot: Vec2) {
        for k in &mut self.keys {
            k.place.at = k.place.matrix(self.pivot).apply(pivot);
        }
        self.pivot = pivot;
    }

    /// Where it is at a moment counted from its start.
    pub fn place_at(&self, t: Tick) -> Place {
        let after = self.keys.partition_point(|k| k.at <= t);
        let Some(from) = after.checked_sub(1).and_then(|n| self.keys.get(n)) else {
            return self.keys.first().map_or(Place::at(Vec2::ZERO), |k| k.place);
        };
        let Some(to) = self.keys.get(after) else { return from.place };
        let passed = (t - from.at).0 as f64 / (to.at - from.at).0.max(1) as f64;
        let share = from.ease.apply(passed as f32);
        let place = from.place.lerp(&to.place, share);
        match from.bend.and_then(|_| self.path(after - 1)) {
            Some(c) => Place { at: cubic_point(&c, along(&c, share)), ..place },
            None => place,
        }
    }

    /// The way from a keyframe to the next one.
    pub fn path(&self, key: usize) -> Option<Cubic> {
        let (from, to) = (self.keys.get(key)?, self.keys.get(key + 1)?);
        let (a, b) = (from.place.at, to.place.at);
        Some(from.bend.map_or_else(|| raw::Seg::line(a, b).c, |k| [a, a + k.leave, b + k.arrive, b]))
    }
    /// Which keyframe's path it's on at a moment, and how far along that curve.
    pub fn on_path(&self, t: Tick) -> Option<(usize, f32)> {
        let key = self.keys.partition_point(|k| k.at <= t).checked_sub(1)?;
        let (from, to) = (self.keys.get(key)?, self.keys.get(key + 1)?);
        let passed = (t - from.at).0 as f64 / (to.at - from.at).0.max(1) as f64;
        Some((key, along(&self.path(key)?, from.ease.apply(passed as f32))))
    }

    /// Adds a keyframe that changes nothing, unless there's one already. Returns which it is.
    pub(crate) fn key_at(&mut self, at: Tick) -> usize {
        let n = self.keys.partition_point(|k| k.at < at);
        if self.keys.get(n).is_some_and(|k| k.at == at) {
            return n;
        }
        let before = n.checked_sub(1).map(|b| self.keys[b]);
        let mut new = Key { at, place: self.place_at(at), ease: before.map_or(Ease::Even, |b| b.ease), bend: None };
        // A curve is cut in two.
        if let (Some(b), Some((key, t))) = (before.filter(|b| b.bend.is_some()), self.on_path(at))
            && let Some(c) = self.path(key)
        {
            self.keys[key].bend = Some(Bend::of(&raw::sub(&c, 0.0, t)));
            new.bend = Some(Bend::of(&raw::sub(&c, t, 1.0)));
            new.ease = b.ease;
        }
        self.keys.insert(n, new);
        n
    }

    /// Takes a keyframe away. Curves on both sides of it become one.
    pub(crate) fn remove_key(&mut self, n: usize) -> Key {
        if let (Some(b), Some(before)) = (n.checked_sub(1), n.checked_sub(1).and_then(|b| self.path(b))) {
            let bent = self.keys[b].bend.is_some() || self.keys[n].bend.is_some();
            self.keys[b].bend = self.path(n).filter(|_| bent).map(|after| {
                // The opposite of cutting one in two. That leaves the handles on either side of the
                // cut as long as the shares of the curve they're on, and made the other two shorter.
                let (one, two) = (before[2].distance(before[3]), after[0].distance(after[1]));
                let cut = if one + two > 0.0 { (one / (one + two)).clamp(0.05, 0.95) } else { 0.5 };
                Bend { leave: (before[1] - before[0]) * (1.0 / cut), arrive: (after[2] - after[3]) * (1.0 / (1.0 - cut)) }
            });
        }
        self.keys.remove(n)
    }
    pub fn matrix_at(&self, t: Tick) -> Affine {
        self.place_at(t).matrix(self.pivot)
    }

    pub(crate) fn start_later(&mut self, by: Tick) {
        for k in &mut self.keys {
            k.at = k.at - by;
        }
    }
}

/// How many straight pieces a curve is measured in.
const PIECES: usize = 48;

fn length(c: &Cubic) -> f32 {
    (0..PIECES).map(|n| cubic_point(c, n as f32 / PIECES as f32).distance(cubic_point(c, (n + 1) as f32 / PIECES as f32))).sum()
}

/// Where on a curve a share of its length has gone by, so things move along it evenly.
fn along(c: &Cubic, share: f32) -> f32 {
    let mut left = length(c) * share;
    if share <= 0.0 || share >= 1.0 || left <= 0.0 {
        return share.clamp(0.0, 1.0);
    }
    let mut a = c[0];
    for n in 0..PIECES {
        let b = cubic_point(c, (n + 1) as f32 / PIECES as f32);
        let piece = a.distance(b);
        if left <= piece {
            return (n as f32 + left / piece.max(f32::MIN_POSITIVE)) / PIECES as f32;
        }
        (a, left) = (b, left - piece);
    }
    1.0
}

impl Instance {
    pub fn new(scene: Id, pivot: Vec2, at: Vec2) -> Instance {
        Instance { scene, offset: Tick::ZERO, looping: true, speed: 1.0, motion: Motion::new(pivot, at) }
    }

    /// The moment in its scene showing `t` after its start. `len` is how long the scene is.
    pub fn scene_time(&self, t: Tick, len: Tick, frame: Tick) -> Tick {
        let t = self.offset + self.covers(t);
        // A rounding error mustn't show the frame before.
        let near = Tick((t.0 as f64 / frame.0 as f64).round() as i64 * frame.0);
        let t = if self.speed != 1.0 && (near - t).0.abs() < 1000 { near } else { t };
        if len <= Tick::ZERO {
            Tick::ZERO
        } else if self.looping {
            Tick(t.0.rem_euclid(len.0))
        } else {
            t.min(len - frame).max(Tick::ZERO)
        }
    }

    /// How much of the scene plays in `t` of the instance.
    pub fn covers(&self, t: Tick) -> Tick {
        if self.speed == 1.0 { t } else { Tick((t.0 as f64 * self.speed).round() as i64) }
    }
    /// How long it takes to play `t` of the scene.
    pub fn takes(&self, t: Tick) -> Tick {
        if self.speed == 1.0 { t } else { Tick((t.0 as f64 / self.speed).round() as i64) }
    }
    /// Plays `by` times slower.
    pub(crate) fn slow_down(&mut self, by: f64) {
        self.speed = tidy(self.speed / by).clamp(*Clip::SPEEDS.start(), *Clip::SPEEDS.end());
    }

    /// Moves its start later by `by`, with everything on screen staying where and when it was.
    pub(crate) fn start_later(&mut self, by: Tick) {
        self.offset = self.offset + self.covers(by);
        self.motion.start_later(by);
    }
}

impl Project {
    pub fn scene(&self, id: Id) -> Option<&Arc<Scene>> {
        self.scenes.iter().find(|s| s.id == id)
    }
    /// How long a scene is, in whole frames and always at least one.
    pub fn scene_len(&self, id: Id) -> Tick {
        self.rate.round_up(self.scene(id).map_or(Tick::ZERO, |s| s.timeline.end())).max(self.rate.frame())
    }
    /// The scenes placed on a timeline, each possibly more than once.
    fn placed(&self, which: Option<Id>) -> Vec<Id> {
        let Some(t) = self.timeline(which) else { return Vec::new() };
        t.layers.iter().flat_map(|l| &l.items).filter_map(|i| i.instance()).map(|i| i.scene).collect()
    }
    /// How many instances a scene has.
    pub fn uses(&self, scene: Id) -> usize {
        let all = self.scenes.iter().map(|s| Some(s.id)).chain([None]);
        all.flat_map(|t| self.placed(t)).filter(|s| *s == scene).count()
    }
    /// Whether `inner` is `outer`, or is somewhere inside it.
    pub fn is_inside(&self, inner: Id, outer: Id) -> bool {
        let (mut open, mut seen) = (vec![outer], Vec::new());
        while let Some(s) = open.pop() {
            if s == inner {
                return true;
            }
            if !seen.contains(&s) {
                seen.push(s);
                open.extend(self.placed(Some(s)));
            }
        }
        false
    }
    /// The area a scene's picture covers at a moment.
    pub fn scene_bounds(&self, scene: Id, t: Tick) -> Rect {
        bounds_of(&evaluate_finished(self, Some(scene), t).drawings)
    }
}

pub fn bounds_of(drawings: &[crate::picture::Placed]) -> Rect {
    let each = drawings.iter().flat_map(|p| p.drawing.bounds().map(move |b| b.transformed(&p.at)));
    each.fold(Rect::EMPTY, |a, b| a.union(&b))
}
