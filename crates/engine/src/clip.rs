//! Media files, and the clips that play them.

use crate::effects::{Effect, What, reach};
use std::hash::{Hash, Hasher};
use crate::project::{Id, Item, Kind, Project, Timeline};
use crate::scene::Motion;
use crate::time::{Rate, Tick};
use geom::{Affine, Rect, Vec2};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A video, audio or image file. The project refers to it and never copies it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Media {
    pub id: Id,
    pub name: String,
    pub path: PathBuf,
    pub kind: MediaKind,
    /// How long it plays. Images have no length.
    #[serde(default)]
    pub len: Tick,
    /// Width and height in pixels. Zero for audio.
    #[serde(default)]
    pub size: (u32, u32),
    /// Only videos have one.
    #[serde(default)]
    pub rate: Option<Rate>,
    /// How many separate pieces of audio it holds.
    #[serde(default)]
    pub sounds: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Video,
    Audio,
    Image,
}

/// A video, sound or image placed on a layer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub media: Id,
    /// The moment in the media where the clip starts.
    #[serde(default)]
    pub from: Tick,
    /// 2 plays twice as fast.
    pub speed: f64,
    pub part: Part,
}

/// Which part of the media a clip plays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Picture(Motion),
    Sound(Sound),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    /// Which of the media's pieces of audio, counting from 0.
    pub stream: usize,
    /// The volume curve, in order. Empty leaves the volume as it is in the media.
    #[serde(default)]
    pub levels: Vec<Level>,
}

/// A point on a volume curve.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Level {
    /// Counted from the start of the clip.
    pub at: Tick,
    /// In decibels. 0 leaves it as it is, and [`Level::SILENT`] or less can't be heard.
    pub db: f32,
}

impl Level {
    pub const SILENT: f32 = -60.0;
    pub const LOUDEST: f32 = 12.0;
}

/// How loud a volume curve is at a moment, in decibels.
pub fn level_at(levels: &[Level], t: Tick) -> f32 {
    let after = levels.partition_point(|l| l.at <= t);
    match (after.checked_sub(1).and_then(|n| levels.get(n)), levels.get(after)) {
        (Some(a), Some(b)) => {
            let passed = (t - a.at).0 as f64 / (b.at - a.at).0.max(1) as f64;
            a.db + (b.db - a.db) * passed as f32
        }
        (Some(l), None) | (None, Some(l)) => l.db,
        (None, None) => 0.0,
    }
}

/// What to multiply audio by for a level in decibels.
pub fn gain(db: f32) -> f32 {
    if db <= Level::SILENT { 0.0 } else { 10f32.powf(db / 20.0) }
}

/// One picture from a video, or an image.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Still {
    pub media: Id,
    /// The moment in the media.
    pub at: Tick,
    /// The media's width and height.
    pub size: (u32, u32),
    /// Turns places in the media's picture into places in the drawing.
    pub place: Affine,
}

impl Still {
    pub fn bounds(&self) -> Rect {
        self.area().transformed(&self.place)
    }
    fn area(&self) -> Rect {
        Rect::new(0.0, 0.0, self.size.0 as f32, self.size.1 as f32)
    }
    /// Where a place in the drawing is on the picture, from 0 to 1 each way. `None` if it's off it.
    pub fn within(&self, p: Vec2) -> Option<Vec2> {
        let p = self.place.inverse()?.apply(p);
        self.area().contains(p).then(|| Vec2::new(p.x / self.size.0.max(1) as f32, p.y / self.size.1.max(1) as f32))
    }
}

impl Media {
    /// A moment safely inside the picture that starts around `t`. Files store times rounded, some
    /// by most of a millisecond, so asking for a picture's exact start could get the one before.
    pub fn inside_picture(&self, t: Tick) -> Tick {
        match (self.kind, self.rate) {
            (MediaKind::Video, Some(rate)) => {
                // Past either end, the first or last picture stays.
                let last = self.len - Tick(rate.frame().0 / 2);
                Tick(t.0 + (rate.frame().0 / 4).min(Tick::PER_SECOND / 1000)).min(last).max(Tick::ZERO)
            }
            _ => Tick::ZERO,
        }
    }
}

impl Clip {
    /// Slowest and fastest it can be stretched to.
    pub const SPEEDS: std::ops::RangeInclusive<f64> = 0.1..=10.0;
    /// Clips can't be trimmed shorter than this, a thousandth of a second.
    pub const SHORTEST: Tick = Tick(Tick::PER_SECOND / 1000);

    /// How much of the media plays in `t` of the clip.
    pub fn covers(&self, t: Tick) -> Tick {
        if self.speed == 1.0 { t } else { Tick((t.0 as f64 * self.speed).round() as i64) }
    }
    /// How long the clip takes to play `t` of the media.
    pub(crate) fn takes(&self, t: Tick) -> Tick {
        if self.speed == 1.0 { t } else { Tick((t.0 as f64 / self.speed).floor() as i64) }
    }
    /// The moment in the media at `t`, counted from the start of the clip.
    pub fn media_time(&self, t: Tick) -> Tick {
        self.from + self.covers(t)
    }
    pub fn sound(&self) -> Option<&Sound> {
        if let Part::Sound(s) = &self.part { Some(s) } else { None }
    }

    /// Moves its start later by `by`, with everything left staying where and when it was.
    pub(crate) fn start_later(&mut self, by: Tick) {
        self.from = self.media_time(by).max(Tick::ZERO);
        match &mut self.part {
            Part::Picture(m) => m.start_later(by),
            Part::Sound(s) => {
                for l in &mut s.levels {
                    l.at = l.at - by;
                }
            }
        }
    }

    /// Makes it `now` long instead of `was`, playing the same stretch of the media.
    pub(crate) fn stretch(&mut self, was: Tick, now: Tick) {
        let by = now.0 as f64 / was.0.max(1) as f64;
        self.speed = tidy(self.speed / by);
        let scale = |t: &mut Tick| *t = Tick((t.0 as f64 * by).round() as i64);
        match &mut self.part {
            Part::Picture(m) => m.keys.iter_mut().for_each(|k| scale(&mut k.at)),
            Part::Sound(s) => s.levels.iter_mut().for_each(|l| scale(&mut l.at)),
        }
    }
}

/// Stretching something back to its normal length should make it exactly normal again.
pub(crate) fn tidy(speed: f64) -> f64 {
    let round = (speed * 1000.0).round() / 1000.0;
    if (speed - round).abs() < 1e-9 { round } else { speed }
}

impl Item {
    pub fn clip(&self) -> Option<&Clip> {
        if let Kind::Clip(c) = &self.kind { Some(c) } else { None }
    }
    pub fn sound(&self) -> Option<&Sound> {
        self.clip()?.sound()
    }
}

impl Project {
    pub fn media(&self, id: Id) -> Option<&Media> {
        self.media.iter().find(|m| m.id == id).map(|m| &**m)
    }
    /// How many clips and drawings use a media file.
    pub fn media_uses(&self, id: Id) -> usize {
        let clips = self.items().filter_map(Item::clip).filter(|c| c.media == id).count();
        clips + self.drawings().filter_map(|d| d.still()).filter(|s| s.media == id).count()
    }

    /// Where a picture goes when it's first placed: in the middle, as big as fits on the stage.
    /// Pictures smaller than the stage keep their size.
    pub(crate) fn fitted(&self, media: &Media) -> Motion {
        let (w, h) = (media.size.0.max(1) as f32, media.size.1.max(1) as f32);
        let (sw, sh) = (self.stage.0 as f32, self.stage.1 as f32);
        let fit = (sw / w).min(sh / h);
        // Videos fill the stage even when they're smaller.
        let scale = if media.kind == MediaKind::Image { fit.min(1.0) } else { fit };
        let mut motion = Motion::new(Vec2::new(w / 2.0, h / 2.0), Vec2::new(sw / 2.0, sh / 2.0));
        motion.keys[0].place.scale = Vec2::new(scale, scale);
        motion
    }
}

/// A sound that plays during some stretch of a timeline, inside a scene or not.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub item: Id,
    pub media: Id,
    pub stream: usize,
    pub start: Tick,
    pub end: Tick,
    /// The moment in the media at `start`.
    pub from: Tick,
    pub speed: f64,
    pub levels: Vec<Level>,
    /// The moment the levels count from. Can be before `start`.
    pub zero: Tick,
    /// Where it goes first. Straight out if there's none.
    pub bus: Option<usize>,
}

impl Heard {
    /// How loud it is at a moment on the timeline, as something to multiply by.
    pub fn gain_at(&self, t: Tick) -> f32 {
        if self.levels.is_empty() { 1.0 } else { gain(level_at(&self.levels, t - self.zero)) }
    }
}

/// The sounds playing in some stretch of a timeline, and what they go through on the way out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hearing {
    pub sounds: Vec<Heard>,
    /// Outer ones come before the ones that go into them.
    pub buses: Vec<Bus>,
}

/// Something with effects or a crossfade that sounds go through: an item, a layer or a timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Bus {
    /// The same for as long as it's the same thing.
    pub key: u64,
    /// The bus it goes into, if it isn't one of the outermost.
    pub into: Option<usize>,
    /// The ones that change how it sounds, in order.
    pub effects: Vec<Effect>,
    /// Nothing comes out of it outside of this.
    pub start: Tick,
    pub end: Tick,
    /// The moment its keyframes count from, and how long it lasts.
    pub zero: Tick,
    pub len: Tick,
    /// When it arrives and leaves, if that's by a crossfade.
    pub arrives: Option<(Tick, Tick)>,
    pub leaves: Option<(Tick, Tick)>,
}

impl Bus {
    /// What one of its effects multiplies left and right by. `None` for the ones that do more.
    pub fn gain(&self, effect: &Effect, t: Tick) -> Option<[f32; 2]> {
        let t = t - self.zero;
        match effect.what {
            What::Volume => Some([gain(effect.get("level", t)); 2]),
            What::Fade => Some([effect.faded(t, self.len); 2]),
            What::Pan => {
                let to = effect.get("place", t) / 100.0;
                Some([(1.0 - to).min(1.0), (1.0 + to).min(1.0)])
            }
            _ => None,
        }
    }
    /// The same for its crossfades. The two sides stay equally loud together.
    pub fn crossfade(&self, t: Tick) -> f32 {
        let along = |(a, b): (Tick, Tick)| ((t - a).0 as f32 / (b - a).0.max(1) as f32).clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
        self.arrives.map_or(1.0, |x| along(x).sin()) * self.leaves.map_or(1.0, |x| along(x).cos())
    }
}

/// The other half of [`crate::evaluate`]: what does a timeline sound like between two moments?
/// Playback and every export use this answer.
pub fn heard(project: &Project, which: Option<Id>, from: Tick, to: Tick) -> Hearing {
    let mut out = Hearing::default();
    if let Some(t) = project.timeline(which) {
        let inside = Inside { shift: Tick::ZERO, speed: 1.0, span: (Tick(i64::MIN / 4), Tick(i64::MAX / 4)), bus: None, key: 0, depth: 0 };
        listen(project, t, (from, to), inside, &mut out);
    }
    out
}

/// Where a timeline is within the one being listened to.
#[derive(Clone, Copy)]
struct Inside {
    /// When the timeline's own time starts, in the time everything is reported in.
    shift: Tick,
    /// How fast its own time goes by.
    speed: f64,
    /// Only what's in here can be heard, in the reported time.
    span: (Tick, Tick),
    bus: Option<usize>,
    /// Says which timeline it is, among all the uses of a scene.
    key: u64,
    depth: usize,
}

impl Inside {
    /// How long some of the timeline's own time takes.
    fn lasts(&self, t: Tick) -> Tick {
        if self.speed == 1.0 { t } else { Tick((t.0 as f64 / self.speed).round() as i64) }
    }
    /// A moment of the timeline's own, in the reported time.
    fn when(&self, t: Tick) -> Tick {
        self.shift + self.lasts(t)
    }

    /// Goes into a bus, if there's anything for one to do.
    fn enter(self, id: Id, effects: &[Effect], time: (Tick, Tick), fades: [Option<(Tick, Tick)>; 2], out: &mut Hearing) -> Inside {
        let mut hash = std::hash::DefaultHasher::new();
        (self.key, id).hash(&mut hash);
        let key = hash.finish();
        let inside = Inside { key, ..self };
        let mut effects: Vec<Effect> = effects.iter().filter(|e| e.is_heard()).cloned().collect();
        if self.speed != 1.0 {
            effects.iter_mut().for_each(|e| e.slow_down(1.0 / self.speed));
        }
        if effects.is_empty() && fades == [None, None] {
            return inside;
        }
        // Where a looping scene starts over, both ends of it go through the same one.
        let n = out.buses.iter().position(|b| b.key == key).unwrap_or_else(|| {
            let [arrives, leaves] = fades;
            out.buses.push(Bus { key, into: self.bus, effects, start: self.span.0, end: self.span.1, zero: time.0, len: time.1, arrives, leaves });
            out.buses.len() - 1
        });
        let b = &mut out.buses[n];
        (b.start, b.end) = (b.start.min(self.span.0), b.end.max(self.span.1));
        Inside { bus: Some(n), ..inside }
    }
}

/// `window` is in the timeline's own time.
fn listen(project: &Project, t: &Timeline, window: (Tick, Tick), inside: Inside, out: &mut Hearing) {
    if inside.depth > crate::picture::DEEPEST {
        return;
    }
    // Its own id doesn't matter, because a scene's instance or nothing at all is around it.
    let inside = inside.enter(Id(0), &t.effects, (inside.shift, inside.lasts(t.end())), [None, None], out);
    for layer in t.layers.iter().filter(|l| !l.hidden && (inside.depth == 0 || !l.guide)) {
        let inside = inside.enter(layer.id, &layer.effects, (inside.shift, inside.lasts(layer.end())), [None, None], out);
        // One that has just ended can still be turning into the next.
        let first = layer.items.partition_point(|i| i.end() <= window.0).saturating_sub(1);
        for (n, item) in layer.items.iter().enumerate().skip(first) {
            let half = |n: usize| layer.items.get(n).map_or(Tick::ZERO, |i| reach(n.checked_sub(1).map(|b| &layer.items[b]), i));
            let (lead, tail) = (half(n), half(n + 1));
            if item.start - lead >= window.1 {
                break;
            }
            // They only carry on for as long as there's something to hear.
            let (early, late) = match &item.kind {
                Kind::Clip(c) => {
                    let left = project.media(c.media).map_or(Tick::ZERO, |m| m.len - c.media_time(item.len));
                    (lead.min(c.takes(c.from)), tail.min(c.takes(left)))
                }
                Kind::Instance(i) => (lead.min(i.takes(i.offset)), tail),
                Kind::Cel(_) | Kind::Group(_) | Kind::Title(_) => continue,
            };
            let own = (item.start - early.max(Tick::ZERO), item.end() + late.max(Tick::ZERO));
            let span = (inside.when(own.0).max(inside.span.0), inside.when(own.1).min(inside.span.1));
            if own.1 <= window.0 || own.0 >= window.1 || span.0 >= span.1 {
                continue;
            }
            if matches!(&item.kind, Kind::Clip(c) if c.sound().is_none()) {
                continue;
            }
            let around = |t: Tick, half: Tick| (half > Tick::ZERO).then(|| (inside.when(t - half), inside.when(t + half)));
            let fades = [around(item.start, lead), around(item.end(), tail)];
            let zero = inside.when(item.start);
            let inside = Inside { span, ..inside }.enter(item.id, &item.effects, (zero, inside.lasts(item.len)), fades, out);
            match &item.kind {
                Kind::Clip(c) => {
                    let Some(s) = c.sound() else { continue };
                    let speed = c.speed * inside.speed;
                    let from = c.from + Tick(((span.0 - zero).0 as f64 * speed).round() as i64);
                    let levels = s.levels.iter().map(|l| Level { at: inside.lasts(l.at), ..*l }).collect();
                    out.sounds.push(Heard { item: item.id, media: c.media, stream: s.stream, start: span.0, end: span.1, from, speed, levels, zero, bus: inside.bus });
                }
                Kind::Instance(i) => {
                    let Some(scene) = project.scene(i.scene) else { continue };
                    let len = project.scene_len(i.scene);
                    let within = |t: Tick| i.offset + i.covers(t - item.start);
                    let (a, b) = (within(window.0.max(own.0)), within(window.1.min(own.1)));
                    let laps = if i.looping { a.0.div_euclid(len.0)..=(b.0 - 1).div_euclid(len.0) } else { 0..=0 };
                    for lap in laps {
                        let from = Tick(lap * len.0);
                        let shift = inside.when(item.start + i.takes(from - i.offset));
                        let speed = inside.speed * i.speed;
                        let inner = ((a - from).max(Tick::ZERO), (b - from).min(len));
                        if inner.0 < inner.1 {
                            let there = Inside { shift, speed, ..inside };
                            let span = (span.0.max(shift), span.1.min(there.when(len)));
                            listen(project, &scene.timeline, inner, Inside { span, depth: inside.depth + 1, ..there }, out);
                        }
                    }
                }
                Kind::Cel(_) | Kind::Group(_) | Kind::Title(_) => {}
            }
        }
    }
}
