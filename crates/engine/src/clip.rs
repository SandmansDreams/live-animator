//! Media files, and the clips that play them.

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
    pub(crate) fn inside_picture(&self, t: Tick) -> Tick {
        match (self.kind, self.rate) {
            (MediaKind::Video, Some(rate)) => Tick(t.0 + (rate.frame().0 / 4).min(Tick::PER_SECOND / 1000)).min(self.len),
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
fn tidy(speed: f64) -> f64 {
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
}

impl Heard {
    /// How loud it is at a moment on the timeline, as something to multiply by.
    pub fn gain_at(&self, t: Tick) -> f32 {
        if self.levels.is_empty() { 1.0 } else { gain(level_at(&self.levels, t - self.zero)) }
    }
}

/// The other half of [`crate::evaluate`]: what does a timeline sound like between two moments?
/// Playback and every export use this answer.
pub fn heard(project: &Project, which: Option<Id>, from: Tick, to: Tick) -> Vec<Heard> {
    let mut out = Vec::new();
    if let Some(t) = project.timeline(which) {
        let all = (Tick(i64::MIN / 4), Tick(i64::MAX / 4));
        listen(project, t, (from, to), Tick::ZERO, all, 0, &mut out);
    }
    out
}

/// `window` is in the timeline's own time. Adding `shift` turns that into the time everything is
/// reported in, where only what's inside `span` can be heard.
fn listen(project: &Project, t: &Timeline, window: (Tick, Tick), shift: Tick, span: (Tick, Tick), depth: usize, out: &mut Vec<Heard>) {
    if depth > crate::project::DEEPEST {
        return;
    }
    for layer in t.layers.iter().filter(|l| !l.hidden) {
        let first = layer.items.partition_point(|i| i.end() <= window.0);
        for item in layer.items[first..].iter().take_while(|i| i.start < window.1) {
            let start = (item.start + shift).max(span.0);
            let end = (item.end() + shift).min(span.1);
            if start >= end {
                continue;
            }
            match &item.kind {
                Kind::Clip(c) => {
                    let Some(s) = c.sound() else { continue };
                    let zero = item.start + shift;
                    let from = c.media_time(start - zero);
                    out.push(Heard { item: item.id, media: c.media, stream: s.stream, start, end, from, speed: c.speed, levels: s.levels.clone(), zero });
                }
                Kind::Instance(i) => {
                    let Some(scene) = project.scene(i.scene) else { continue };
                    let len = project.scene_len(i.scene);
                    // When the scene's own start would be, in this timeline's time.
                    let began = item.start - i.offset;
                    let (a, b) = (window.0.max(item.start) - began, window.1.min(item.end()) - began);
                    let laps = if i.looping { a.0.div_euclid(len.0)..=(b.0 - 1).div_euclid(len.0) } else { 0..=0 };
                    for lap in laps {
                        let from = Tick(lap * len.0);
                        let shift = shift + began + from;
                        let inner = ((a - from).max(Tick::ZERO), (b - from).min(len));
                        if inner.0 < inner.1 {
                            listen(project, &scene.timeline, inner, shift, (start.max(shift), end.min(shift + len)), depth + 1, out);
                        }
                    }
                }
                Kind::Cel(_) | Kind::Group(_) => {}
            }
        }
    }
}
