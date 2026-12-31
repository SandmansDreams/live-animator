//! A stroke of a pixel brush while it's being painted.
//!
//! The brush leaves a mask of how much paint each pixel gets, and the whole stroke is laid over what
//! there was before in one go. So going over the same place twice in one stroke never makes it more
//! solid than the brush's opacity.
//!
//! A plain round brush is dragged along the stroke. Any other is stamped again and again, a little
//! further on each time.

use crate::pixels::{Area, Block, COUNT, Pixels, SIDE, Spot, Tile, blank, corner};
use crate::project::Color;
use crate::tips::Grain;
use geom::brush::{MIN_PRESSURE_SIZE, Sample};
use geom::{Rect, Vec2};
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct PixelTip {
    pub size: f32,
    /// From 0, where only the very edge is smooth, to 1, where it fades all the way from the middle.
    pub softness: f32,
    /// 1 is solid.
    pub opacity: f32,
    /// Whole pixels only, with no smooth edges at all.
    pub crisp: bool,
    /// What pressing harder with a pen changes.
    pub press_size: bool,
    pub press_opacity: bool,
    /// How much it evens out a shaky hand, from 0 to 1.
    pub smoothing: f32,
    /// What it stamps. `None` is a circle.
    pub picture: Option<Arc<Grain>>,
    /// How far it goes between two stamps, where 1 is as far as it's wide. At 0 a circle leaves no
    /// gaps at all, and a picture gets as close as makes sense.
    pub spacing: f32,
    /// How much paint each stamp leaves, from 0 to 1. More stamps in one place add up.
    pub flow: f32,
    /// How far stamps are thrown off the line, where 1 is as far as the brush is wide.
    pub scatter: f32,
    /// How many stamps there are in each place.
    pub count: u32,
    /// How far it's turned, in degrees, clockwise.
    pub angle: f32,
    /// How high it is for its width, from 0 to 1.
    pub roundness: f32,
    /// Turns it with the stroke.
    pub follow: bool,
    /// How much stamps are different from each other, from 0 to 1.
    pub random_turn: f32,
    pub random_size: f32,
    pub random_opacity: f32,
    pub paper: Option<Paper>,
    /// Decides everything that's random, so the same stroke can be painted twice.
    pub seed: u64,
}

/// The grain a brush brings out. It stays in place, as if the drawing was on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Paper {
    pub picture: Arc<Grain>,
    /// How big it is next to its own size.
    pub scale: f32,
    /// How much paint stays out of its dips, from 0 to 1.
    pub depth: f32,
}

impl Default for PixelTip {
    /// A plain round brush with a hard edge.
    fn default() -> PixelTip {
        PixelTip {
            size: 20.0,
            softness: 0.0,
            opacity: 1.0,
            crisp: false,
            press_size: false,
            press_opacity: false,
            smoothing: 0.0,
            picture: None,
            spacing: 0.0,
            flow: 1.0,
            scatter: 0.0,
            count: 1,
            angle: 0.0,
            roundness: 1.0,
            follow: false,
            random_turn: 0.0,
            random_size: 0.0,
            random_opacity: 0.0,
            paper: None,
            seed: 0,
        }
    }
}

impl PixelTip {
    /// Whether it's a circle that's dragged along, with nothing that needs separate stamps.
    fn drags(&self) -> bool {
        let same = [self.scatter, self.random_size, self.random_opacity, self.spacing].iter().all(|v| *v <= 0.0);
        self.picture.is_none() && same && self.count <= 1 && self.flow >= 1.0 && self.roundness >= 1.0
    }
    /// The part of its width it goes between two stamps.
    fn step(&self) -> f32 {
        let least = if self.picture.is_some() { 0.02 } else { 0.05 };
        // Without any of its own, close enough together to look like one stroke.
        if self.spacing > 0.0 { self.spacing.max(least) } else { 0.08 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    Color(Color),
    Eraser,
}

/// The brush in one place.
#[derive(Clone, Copy)]
struct Dab {
    at: Vec2,
    radius: f32,
    /// How much paint it leaves, from 0 to 1.
    strength: f32,
}

impl Dab {
    fn lerp(&self, o: &Dab, t: f32) -> Dab {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Dab { at: self.at.lerp(o.at, t), radius: mix(self.radius, o.radius), strength: mix(self.strength, o.strength) }
    }
}

/// One thing the brush did, kept until the next time the drawing is shown. Then they're all painted
/// together, so every tile is only gone through once and the processor's cores can share them out.
enum Mark {
    /// Dragged from one place to another.
    Sweep(Dab, Dab),
    /// Pressed down once, turned this far.
    Stamp(Dab, f32),
}

/// A tile that's being painted on.
struct Work {
    under: Box<Block>,
    mask: Box<[f32; COUNT]>,
    /// How much paint the dips of the paper keep out. It never changes, so it's only worked out once.
    dips: Option<Box<[f32; COUNT]>>,
    /// There's no room for more paint anywhere on it.
    full: bool,
}

/// More paint than this can't be told from all of it.
const FULL: f32 = 0.998;

pub struct Painting {
    base: Pixels,
    now: Pixels,
    tip: PixelTip,
    ink: Ink,
    work: HashMap<Spot, Work>,
    /// What's been done since `now` was last brought up to date.
    marks: Vec<Mark>,
    /// The last place the pointer was, with the hand evened out, and how far the stroke has got. It
    /// goes from the middle of one movement to the middle of the next, so it curves.
    hand: Option<(Dab, Dab)>,
    last: Option<Dab>,
    /// The stroke is done, but its tiles haven't been packed yet.
    ended: bool,
    random: fastrand::Rng,
    /// How far the stroke still goes before the next stamp. Nothing before the first one.
    until: Option<f32>,
}

/// Nothing is painted further out than this, so a slip of the hand can't fill up the memory.
const FURTHEST: f32 = 30_000.0;
/// The widest brush with hard edges that's stamped one pixel at a time.
const STAMPED: f32 = 16.0;
/// The closest two stamps can be, in pixels.
const CLOSEST: f32 = 0.5;

impl Painting {
    pub fn new(base: Pixels, tip: PixelTip, ink: Ink) -> Painting {
        let mut now = base.clone();
        now.crisp = tip.crisp && (base.crisp || base.is_empty());
        let random = fastrand::Rng::with_seed(tip.seed);
        Painting { base, now, tip, ink, work: HashMap::new(), marks: Vec::new(), hand: None, last: None, ended: false, random, until: None }
    }

    fn dab(&self, s: &Sample) -> Dab {
        let press = if s.pressure.is_finite() { s.pressure.clamp(0.0, 1.0) } else { 1.0 };
        let size = if self.tip.press_size { MIN_PRESSURE_SIZE + (1.0 - MIN_PRESSURE_SIZE) * press } else { 1.0 };
        let at = Vec2::new(s.at.x.clamp(-FURTHEST, FURTHEST), s.at.y.clamp(-FURTHEST, FURTHEST));
        Dab { at, radius: (self.tip.size * size / 2.0).max(0.05), strength: if self.tip.press_opacity { press } else { 1.0 } }
    }

    /// Paints on to where the pointer is now. Places are counted in pixels of the drawing.
    pub fn go(&mut self, s: &Sample) {
        if !s.at.is_finite() {
            return;
        }
        let to = self.dab(s);
        let Some((hand, reached)) = self.hand else {
            self.hand = Some((to, to));
            self.line(&to, &to);
            return;
        };
        let keep = self.tip.smoothing.clamp(0.0, 1.0) * 0.9;
        let to = to.lerp(&hand, keep);
        let middle = hand.lerp(&to, 0.5);
        self.curve(&reached, &hand, &middle);
        self.hand = Some((to, middle));
    }

    /// Paints the last bit, up to where the pointer was let go.
    pub fn end(&mut self, s: Option<&Sample>) {
        let Some((hand, reached)) = self.hand.take() else { return };
        self.ended = true;
        let to = s.map_or(hand, |s| self.dab(s));
        self.curve(&reached, &hand, &to);
        // It never went far enough to know which way to turn.
        if !self.tip.drags() && self.until.is_none() {
            self.stamp(&to, Vec2::new(1.0, 0.0));
        }
    }

    /// What the drawing looks like so far.
    pub fn shown(&mut self) -> &Pixels {
        let whole = match self.ink {
            Ink::Color(Color(c)) => self.tip.opacity * f32::from(c[3]) / 255.0,
            Ink::Eraser => self.tip.opacity,
        };
        self.paint(whole.clamp(0.0, 1.0));
        if std::mem::take(&mut self.ended) {
            self.pack();
        }
        &self.now
    }

    /// Makes the tiles as small as they get, which takes too long to do while painting. The ones that
    /// ended up as they were before are the old ones again.
    fn pack(&mut self) {
        let (base, now) = (&self.base, &self.now);
        let same = |spot: Spot, t: Tile| match base.tile(spot) {
            Some(was) if was.bytes == t.bytes => was.clone(),
            _ => Arc::new(t),
        };
        let spots: Vec<Spot> = self.work.keys().copied().collect();
        let packed: Vec<(Spot, Arc<Tile>)> = spots.into_par_iter().filter_map(|spot| Some((spot, same(spot, now.tile(spot)?.packed())))).collect();
        self.now.tiles.extend(packed);
    }

    /// Paints everything that's waiting. `whole` is how much the most paint covers.
    fn paint(&mut self, whole: f32) {
        let marks = std::mem::take(&mut self.marks);
        let mut reached: HashMap<Spot, Vec<u32>> = HashMap::new();
        for (n, mark) in marks.iter().enumerate() {
            let (part, round) = self.tip.reach(mark);
            for spot in Area::around(&part).spots().filter(|s| round.is_none_or(|(middle, r)| is_near(*s, middle, r))) {
                let nothing_to_erase = self.ink == Ink::Eraser && self.base.tile(spot).is_none();
                if !nothing_to_erase && !self.work.get(&spot).is_some_and(|w| w.full) {
                    reached.entry(spot).or_default().push(n as u32);
                }
            }
        }
        let tiles: Vec<(Spot, Option<Work>, Vec<u32>)> = reached.into_iter().map(|(spot, on)| (spot, self.work.remove(&spot), on)).collect();
        let (tip, base, ink) = (&self.tip, &self.base, self.ink);
        let done: Vec<(Spot, Work, Option<Tile>)> = tiles
            .into_par_iter()
            .map(|(spot, work, on)| {
                let mut work = work.unwrap_or_else(|| Work {
                    under: base.tile(spot).map_or_else(blank, |t| t.block()),
                    mask: Box::new([0.0; COUNT]),
                    dips: tip.paper.as_ref().map(|p| dips(spot, p)),
                    full: false,
                });
                let (x, y) = corner(spot);
                on.iter().for_each(|n| tip.mark(&mut work.mask, Vec2::new(x as f32, y as f32), &marks[*n as usize]));
                work.full = work.mask.iter().all(|m| *m > FULL);
                let grained = work.dips.as_ref().map(|d| grained(&work.mask, d, tip.crisp));
                let tile = Tile::loose(&mixed(&work.under, grained.as_ref().unwrap_or(&work.mask), ink, whole));
                (spot, work, tile)
            })
            .collect();
        for (spot, work, tile) in done {
            self.work.insert(spot, work);
            self.now.put_tile(spot, tile);
        }
    }

    fn curve(&mut self, a: &Dab, by: &Dab, b: &Dab) {
        let bow = (a.at.lerp(b.at, 0.5) - by.at).length() / 2.0;
        // Close enough together that the corners can't be seen.
        let pieces = (bow / 0.1).sqrt().ceil().clamp(1.0, 64.0) as usize;
        let mut from = *a;
        for n in 1..=pieces {
            let t = n as f32 / pieces as f32;
            let to = a.lerp(by, t).lerp(&by.lerp(b, t), t);
            self.line(&from, &to);
            from = to;
        }
    }

    fn line(&mut self, a: &Dab, b: &Dab) {
        if !self.tip.drags() {
            return self.stamp_along(a, b);
        }
        if self.tip.crisp && self.tip.size <= STAMPED {
            return self.stamps(a, b);
        }
        self.marks.push(Mark::Sweep(*a, *b));
    }

    /// A thin line with hard edges, one whole step of a pixel at a time so it's never doubled up.
    fn stamps(&mut self, a: &Dab, b: &Dab) {
        let snap = |d: &Dab| {
            let size = (d.radius * 2.0).round().max(1.0);
            let on = |v: f32| if size % 2.0 == 1.0 { v.floor() + 0.5 } else { v.round() };
            // A little less than half, or small circles come out as squares.
            Dab { at: Vec2::new(on(d.at.x), on(d.at.y)), radius: size / 2.0 - 0.1, ..*d }
        };
        // Carries on from the pixel the last piece ended on.
        let from = self.last.unwrap_or_else(|| snap(a));
        let to = snap(b);
        let way = to.at - from.at;
        let steps = way.x.abs().max(way.y.abs()).round().max(1.0) as usize;
        for n in 0..=steps {
            let d = snap(&Dab { radius: to.radius + 0.1, ..from.lerp(&to, n as f32 / steps as f32) });
            self.marks.push(Mark::Sweep(d, d));
        }
        self.last = Some(to);
    }

    /// Stamps the brush along a line, carrying on from the last stamp.
    fn stamp_along(&mut self, a: &Dab, b: &Dab) {
        let way = b.at - a.at;
        let long = way.length();
        if self.until.is_none() && long < 0.01 && self.tip.follow {
            return;
        }
        let mut done = 0.0;
        loop {
            let until = self.until.unwrap_or(0.0);
            if done + until > long {
                self.until = Some(until - (long - done));
                return;
            }
            done += until;
            let d = a.lerp(b, if long > 0.0 { done / long } else { 0.0 });
            self.stamp(&d, way);
            self.until = Some((d.radius * 2.0 * self.tip.step()).max(CLOSEST));
        }
    }

    /// The brush pressed down in one place, going one way.
    fn stamp(&mut self, d: &Dab, way: Vec2) {
        self.until = Some(0.0);
        for _ in 0..self.tip.count.clamp(1, 64) {
            // All the numbers are always used up, so one setting never changes what another does.
            let [far, around, turn, size, solid] = std::array::from_fn(|_| self.random.f32());
            let off = self.tip.scatter.clamp(0.0, 20.0) * d.radius * 2.0 * far.sqrt();
            let around = around * std::f32::consts::TAU;
            let radius = (d.radius * (1.0 - self.tip.random_size.clamp(0.0, 1.0) * size)).max(0.05);
            let strength = d.strength * self.tip.flow.clamp(0.0, 1.0) * (1.0 - self.tip.random_opacity.clamp(0.0, 1.0) * solid);
            let follow = if self.tip.follow { way.y.atan2(way.x) } else { 0.0 };
            let turn = follow + self.tip.angle.to_radians() + (turn - 0.5) * std::f32::consts::TAU * self.tip.random_turn;
            let at = d.at + Vec2::new(around.cos(), around.sin()) * off;
            self.marks.push(Mark::Stamp(Dab { at, radius, strength }, turn));
        }
    }
}

/// Whether any of a tile is this close to a place.
fn is_near(spot: Spot, middle: Vec2, r: f32) -> bool {
    let (x, y) = corner(spot);
    let gap = |at: f32, from: i32| (from as f32 - at).max(at - (from + SIDE as i32) as f32).max(0.0);
    gap(middle.x, x).hypot(gap(middle.y, y)) <= r
}

impl PixelTip {
    /// How far a picture goes from its middle to its sides, before it's turned.
    fn half(&self, picture: &Grain, radius: f32) -> Vec2 {
        let (w, h) = (picture.size().0 as f32, picture.size().1 as f32);
        // Its longest side is as long as the brush is wide.
        Vec2::new(w, h * self.roundness.clamp(0.01, 1.0)) * (radius / w.max(h))
    }

    /// The box a mark is in. A stamp is also inside a circle, which misses the corners.
    fn reach(&self, mark: &Mark) -> (Rect, Option<(Vec2, f32)>) {
        match mark {
            Mark::Sweep(a, b) => (Rect::from_points(a.at, b.at).inflate(a.radius.max(b.radius) + 1.0), None),
            Mark::Stamp(d, turn) => {
                let (reach, round) = match &self.picture {
                    Some(p) => {
                        let (half, (sin, cos)) = (self.half(p, d.radius), turn.sin_cos());
                        (Vec2::new((half.x * cos).abs() + (half.y * sin).abs(), (half.x * sin).abs() + (half.y * cos).abs()), half.length())
                    }
                    None => (Vec2::new(d.radius, d.radius), d.radius),
                };
                let reach = reach + Vec2::new(1.0, 1.0);
                (Rect::from_points(d.at - reach, d.at + reach), Some((d.at, round + 1.5)))
            }
        }
    }

    /// Adds one mark to the paint on a tile. `shift` is the tile's corner.
    fn mark(&self, mask: &mut [f32; COUNT], shift: Vec2, mark: &Mark) {
        let local = |d: &Dab| Dab { at: d.at - shift, ..*d };
        let soft = self.softness.clamp(0.0, 1.0);
        let (d, turn) = match mark {
            Mark::Sweep(a, b) => return sweep(mask, &local(a), &local(b), if self.crisp { 0.0 } else { soft }, self.crisp),
            Mark::Stamp(d, turn) => (local(d), *turn),
        };
        let roundness = self.roundness.clamp(0.01, 1.0);
        let (sin, cos) = turn.sin_cos();
        if let Some(picture) = &self.picture {
            let (w, h) = (picture.size().0 as f32, picture.size().1 as f32);
            let covers = w.max(h) / (d.radius * 2.0);
            let half = self.half(picture, d.radius);
            let read = picture.as_tip(covers);
            // Thinner than a pixel, it gets fainter instead.
            let faint = (half.x * 2.0).min(1.0) * (half.y * 2.0).min(1.0);
            let sides = half + Vec2::new(1.0, 1.0);
            let row = |y: f32| within(cos, y * sin, sides.x).and(within(-sin, y * cos, sides.y));
            press(mask, &d, self.crisp, row, |x, y| read((x * cos + y * sin) * covers + w / 2.0, (y * cos - x * sin) * covers / roundness + h / 2.0) * faint);
        } else {
            let r = d.radius;
            let narrow = r * roundness;
            let faint = (r * 2.0).min(1.0) * (narrow * 2.0).min(1.0);
            let row = |y: f32| {
                let far = ((r + 1.0) * (r + 1.0) - y * y).max(0.0).sqrt();
                Span { from: -far, to: far }.and(within(-sin, y * cos, narrow + 1.0))
            };
            press(mask, &d, self.crisp, row, |x, y| {
                let (along, across) = (x * cos + y * sin, (y * cos - x * sin) / roundness);
                let off = (along * along + across * across).sqrt();
                // Where it's flat, a pixel is a bigger part of the way out.
                let steep = if off > 0.0 { ((along * along + across * across / (roundness * roundness)).sqrt() / off).max(1.0) } else { 1.0 };
                edge(off, r, soft, steep) * faint
            });
        }
    }
}

/// Part of a row of pixels, counted from the middle of a stamp.
#[derive(Clone, Copy)]
struct Span {
    from: f32,
    to: f32,
}

impl Span {
    fn and(self, o: Span) -> Span {
        Span { from: self.from.max(o.from), to: self.to.min(o.to) }
    }
}

/// Where along a row `x * slope + start` is no further than `most` from 0.
fn within(slope: f32, start: f32, most: f32) -> Span {
    if slope.abs() < 1e-6 {
        let far = if start.abs() <= most { f32::INFINITY } else { f32::NEG_INFINITY };
        return Span { from: -far, to: far };
    }
    let (a, b) = ((-most - start) / slope, (most - start) / slope);
    Span { from: a.min(b), to: a.max(b) }
}

/// Lays one stamp on what's painted so far. `row` says which part of a row it can reach, and `paint`
/// how much there is at a place. Both are counted from the middle of the stamp.
fn press(mask: &mut [f32; COUNT], d: &Dab, crisp: bool, row: impl Fn(f32) -> Span, paint: impl Fn(f32, f32) -> f32) {
    // One pixel more than it needs, so rounding never leaves any out.
    let first = |v: f32| (v.floor() - 1.0).clamp(0.0, SIDE as f32) as usize;
    let last = |v: f32| (v.ceil() + 1.0).clamp(0.0, SIDE as f32) as usize;
    for y in 0..SIDE {
        let down = y as f32 + 0.5 - d.at.y;
        let span = row(down);
        if span.from > span.to {
            continue;
        }
        let (left, right) = (first(d.at.x + span.from), last(d.at.x + span.to));
        if left >= right {
            continue;
        }
        for (n, m) in mask[y * SIDE + left..y * SIDE + right].iter_mut().enumerate() {
            let mut p = paint((left as u32 + n as u32) as f32 + 0.5 - d.at.x, down);
            if crisp {
                p = if p >= 0.5 { 1.0 } else { 0.0 };
            }
            *m += (1.0 - *m) * p * d.strength;
        }
    }
}

/// How much paint a round brush leaves this far from its middle. `pixel` is how far across a pixel is.
#[inline]
fn edge(off: f32, radius: f32, soft: f32, pixel: f32) -> f32 {
    let edge = radius + 0.5 * pixel;
    let solid = (radius * (1.0 - soft)).min(radius - 0.5 * pixel);
    let x = ((edge - off) / (edge - solid)).clamp(0.0, 1.0);
    let eased = x * x * (3.0 - 2.0 * x);
    x + soft * (eased - x)
}

/// How much paint the paper keeps out of each pixel of a tile.
fn dips(spot: Spot, paper: &Paper) -> Box<[f32; COUNT]> {
    let covers = 1.0 / paper.scale.clamp(0.01, 100.0);
    let read = paper.picture.as_paper(covers);
    let depth = paper.depth.clamp(0.0, 1.0);
    let (left, top) = corner(spot);
    let mut out = Box::new([0.0; COUNT]);
    for (n, o) in out.iter_mut().enumerate() {
        let (x, y) = ((left + (n % SIDE) as i32) as f32 + 0.5, (top + (n / SIDE) as i32) as f32 + 0.5);
        *o = depth * (1.0 - read(x * covers, y * covers));
    }
    out
}

/// The paint that's left on the bumps of the paper.
fn grained(mask: &[f32; COUNT], dips: &[f32; COUNT], crisp: bool) -> Box<[f32; COUNT]> {
    let mut out = Box::new([0.0; COUNT]);
    for ((o, m), dip) in out.iter_mut().zip(mask).zip(dips) {
        // Where there's less paint it only gets to the highest parts, like chalk.
        *o = if crisp { if *dip < 0.5 { *m } else { 0.0 } } else { (m - dip).max(0.0) };
    }
    out
}

/// The brush dragged from one place to another, over one tile. Measuring how far each pixel is from
/// the line is quicker than stamping, and there's no spacing to see.
fn sweep(mask: &mut [f32; COUNT], a: &Dab, b: &Dab, soft: f32, crisp: bool) {
    let far = a.radius.max(b.radius) + 1.0;
    let first = |v: f32| (v - far).floor().clamp(0.0, SIDE as f32) as usize;
    let last = |v: f32| (v + far).ceil().clamp(0.0, SIDE as f32) as usize;
    let (left, right) = (first(a.at.x.min(b.at.x)), last(a.at.x.max(b.at.x)));
    let (top, bottom) = (first(a.at.y.min(b.at.y)), last(a.at.y.max(b.at.y)));
    if left >= right {
        return;
    }
    let way = b.at - a.at;
    let long = way.dot(way);
    let share = if long > 0.0 { 1.0 / long } else { 0.0 };
    let (wider, stronger) = (b.radius - a.radius, b.strength - a.strength);
    for y in top..bottom {
        let dy = y as f32 + 0.5 - a.at.y;
        let row = &mut mask[y * SIDE + left..y * SIDE + right];
        for (n, m) in row.iter_mut().enumerate() {
            let dx = (left as u32 + n as u32) as f32 + 0.5 - a.at.x;
            let t = ((dx * way.x + dy * way.y) * share).clamp(0.0, 1.0);
            let (ex, ey) = (dx - t * way.x, dy - t * way.y);
            let off = (ex * ex + ey * ey).sqrt();
            let radius = a.radius + t * wider;
            let paint = if crisp {
                if off <= radius { 1.0 } else { 0.0 }
            } else {
                // Thinner than a pixel, it gets fainter instead.
                edge(off, radius, soft, 1.0) * (radius * 2.0).min(1.0)
            };
            *m = m.max(paint * (a.strength + t * stronger));
        }
    }
}

/// A stroke laid over what was there, or rubbed out of it.
fn mixed(under: &Block, mask: &[f32; COUNT], ink: Ink, whole: f32) -> Box<Block> {
    let mut out = blank();
    match ink {
        Ink::Color(Color([r, g, b, _])) => {
            let color = [r, g, b].map(f32::from);
            for ((o, u), m) in out.iter_mut().zip(under).zip(mask) {
                *o = over(color, m * whole, *u);
            }
        }
        Ink::Eraser => {
            for ((o, u), m) in out.iter_mut().zip(under).zip(mask) {
                let a = (f32::from(u[3]) * (1.0 - m * whole) + 0.5) as u8;
                *o = if a == 0 { [0; 4] } else { [u[0], u[1], u[2], a] };
            }
        }
    }
    out
}

/// Some paint over a pixel. `alpha` is how much of it there is, from 0 to 1.
#[inline]
fn over(color: [f32; 3], alpha: f32, under: [u8; 4]) -> [u8; 4] {
    let below = f32::from(under[3]) / 255.0 * (1.0 - alpha);
    let all = alpha + below;
    let a = (all * 255.0 + 0.5) as u8;
    if a == 0 {
        return [0; 4];
    }
    let mix = |n: usize| ((color[n] * alpha + f32::from(under[n]) * below) / all + 0.5) as u8;
    [mix(0), mix(1), mix(2), a]
}
