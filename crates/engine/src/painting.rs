//! A stroke of a pixel brush while it's being painted.
//!
//! The brush leaves a mask of how much paint each pixel gets, and the whole stroke is laid over what
//! was there before in one go. So going over the same place twice in one stroke doesn't make it any
//! darker, however see-through the paint is.

use crate::pixels::{Area, Block, COUNT, Pixels, SIDE, Spot, blank, corner};
use crate::project::Color;
use geom::Vec2;
use geom::brush::{MIN_PRESSURE_SIZE, Sample};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq)]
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

struct Work {
    under: Box<Block>,
    mask: Box<[f32; COUNT]>,
}

pub struct Painting {
    base: Pixels,
    now: Pixels,
    tip: PixelTip,
    ink: Ink,
    work: HashMap<Spot, Work>,
    /// Tiles whose masks have changed since they were last put into `now`.
    fresh: HashSet<Spot>,
    /// The last place the pointer was, with the hand evened out, and how far the stroke has got. It
    /// goes from the middle of one movement to the middle of the next, so it curves.
    hand: Option<(Dab, Dab)>,
    last: Option<Dab>,
}

/// Nothing is painted further out than this, so a slip of the hand can't fill up the memory.
const FURTHEST: f32 = 30_000.0;
/// The widest brush with hard edges that's stamped one pixel at a time.
const STAMPED: f32 = 16.0;

impl Painting {
    pub fn new(base: Pixels, tip: PixelTip, ink: Ink) -> Painting {
        let mut now = base.clone();
        now.crisp = tip.crisp && (base.crisp || base.is_empty());
        Painting { base, now, tip, ink, work: HashMap::new(), fresh: HashSet::new(), hand: None, last: None }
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
        let to = s.map_or(hand, |s| self.dab(s));
        self.curve(&reached, &hand, &to);
    }

    /// What the drawing looks like so far.
    pub fn shown(&mut self) -> &Pixels {
        let whole = match self.ink {
            Ink::Color(Color(c)) => self.tip.opacity * f32::from(c[3]) / 255.0,
            Ink::Eraser => self.tip.opacity,
        };
        for spot in std::mem::take(&mut self.fresh) {
            if let Some(w) = self.work.get(&spot) {
                self.now.put(spot, &mixed(&w.under, &w.mask, self.ink, whole.clamp(0.0, 1.0)));
            }
        }
        &self.now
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
        if self.tip.crisp && self.tip.size <= STAMPED {
            return self.stamps(a, b);
        }
        let (crisp, soft) = (self.tip.crisp, if self.tip.crisp { 0.0 } else { self.tip.softness.clamp(0.0, 1.0) });
        self.press(a, b, |mask, from, to| sweep(mask, from, to, soft, crisp));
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
            self.press(&d, &d, |mask, from, to| sweep(mask, from, to, 0.0, true));
        }
        self.last = Some(to);
    }

    /// Adds to the masks of every tile between two dabs. Those are given from the tile's own corner.
    fn press(&mut self, a: &Dab, b: &Dab, add: impl Fn(&mut [f32; COUNT], &Dab, &Dab)) {
        let far = a.radius.max(b.radius) + 1.0;
        let area = Area::around(&geom::Rect::from_points(a.at, b.at).inflate(far));
        for spot in area.spots() {
            let under = self.base.tile(spot);
            if under.is_none() && self.ink == Ink::Eraser {
                continue;
            }
            let work = self.work.entry(spot).or_insert_with(|| Work { under: under.map_or_else(blank, |t| t.block()), mask: Box::new([0.0; COUNT]) });
            let (x, y) = corner(spot);
            let shift = Vec2::new(x as f32, y as f32);
            let local = |d: &Dab| Dab { at: d.at - shift, ..*d };
            add(&mut work.mask, &local(a), &local(b));
            self.fresh.insert(spot);
        }
    }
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
                let edge = radius + 0.5;
                let solid = (radius * (1.0 - soft)).min(radius - 0.5);
                let x = ((edge - off) / (edge - solid)).clamp(0.0, 1.0);
                let eased = x * x * (3.0 - 2.0 * x);
                // Thinner than a pixel, it gets fainter instead.
                (x + soft * (eased - x)) * (radius * 2.0).min(1.0)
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
