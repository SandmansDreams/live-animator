//! The brushes that come with the app. Their pictures are drawn here instead of being kept as files.

use crate::{Brush, STARTERS};
use engine::Grain;
use engine::settings::*;

/// What the names of everything in here begin with.
pub const PREFIX: &str = "starter:";
pub const PAPER: &str = "starter:paper";

const SIDE: usize = 256;

pub fn all() -> Vec<Brush> {
    let brush = |name: &str, tip: Option<&str>, how: &[(&str, i64)], on: &[&str]| Brush {
        id: format!("{PREFIX}{name}"),
        name: name.into(),
        set: STARTERS.into(),
        how: how.iter().map(|(k, v)| ((*k).to_owned(), Value::Number(*v))).chain(on.iter().map(|k| ((*k).to_owned(), Value::Toggle(true)))).collect(),
        tip: tip.map(|t| format!("{PREFIX}{t}")),
        paper: None,
    };
    vec![
        brush("Round", None, &[], &[]),
        brush("Soft Round", None, &[(PIXEL_SIZE, 60), (PIXEL_SOFT, 100)], &[]),
        brush("Hard Pixels", None, &[(PIXEL_SIZE, 1), (PIXEL_SOFT, 0)], &[PIXEL_CRISP]),
        brush("Pencil", Some("speckled"), &[(PIXEL_SIZE, 9), (PIXEL_OPACITY, 90), (PIXEL_SPACING, 12), (PIXEL_FLOW, 75), (PIXEL_TURNS, 100), (PIXEL_PAPER, 55), (PIXEL_PAPER_SIZE, 60)], &[PIXEL_PRESS]),
        brush("Ink Pen", None, &[(PIXEL_SIZE, 22), (PIXEL_SOFT, 0), (PIXEL_SPACING, 5), (PIXEL_ANGLE, -40), (PIXEL_ROUND, 20)], &[]),
        brush("Chalk", Some("chalk"), &[(PIXEL_SIZE, 44), (PIXEL_SPACING, 10), (PIXEL_FLOW, 60), (PIXEL_TURNS, 100), (PIXEL_SIZES, 15), (PIXEL_PAPER, 75)], &[]),
        brush("Charcoal", Some("chalk"), &[(PIXEL_SIZE, 70), (PIXEL_OPACITY, 85), (PIXEL_SPACING, 6), (PIXEL_FLOW, 22), (PIXEL_ANGLE, -30), (PIXEL_ROUND, 45), (PIXEL_TURNS, 8), (PIXEL_PAPER, 60), (PIXEL_PAPER_SIZE, 140)], &[PIXEL_PRESS]),
        brush("Dry Brush", Some("bristles"), &[(PIXEL_SIZE, 70), (PIXEL_SPACING, 2), (PIXEL_FLOW, 45), (PIXEL_PAPER, 30), (PIXEL_PAPER_SIZE, 150)], &[PIXEL_FOLLOW]),
        brush("Airbrush", None, &[(PIXEL_SIZE, 120), (PIXEL_SOFT, 100), (PIXEL_SPACING, 8), (PIXEL_FLOW, 8)], &[PIXEL_PRESS]),
        brush("Spray", Some("speckles"), &[(PIXEL_SIZE, 110), (PIXEL_SPACING, 18), (PIXEL_FLOW, 70), (PIXEL_TURNS, 100), (PIXEL_SIZES, 20)], &[]),
        brush("Splatter", Some("blots"), &[(PIXEL_SIZE, 90), (PIXEL_SPACING, 55), (PIXEL_SCATTER, 60), (PIXEL_TURNS, 100), (PIXEL_SIZES, 70)], &[]),
    ]
}

pub fn picture(name: &str) -> Option<Grain> {
    let paint = match name.strip_prefix(PREFIX)? {
        "paper" => {
            let rough = rough(3, &[(24, 0.8), (48, 1.0), (96, 1.0), (128, 0.6)]);
            rough.into_iter().map(|v| smooth(0.22, 0.78, v)).collect()
        }
        "speckled" => {
            let rough = rough(7, &[(24, 1.0), (48, 1.0)]);
            each(|x, y, n| smooth(1.0, 0.55, (x * x + y * y).sqrt()) * smooth(0.25, 0.65, rough[n]))
        }
        "chalk" => {
            // Uneven around the edge, and full of small holes.
            let (outline, holes) = (rough(11, &[(5, 1.0), (12, 0.7), (32, 0.4)]), rough(12, &[(20, 1.0), (50, 1.0), (90, 0.8)]));
            each(|x, y, n| {
                let off = (x * x + y * y).sqrt() + (outline[n] - 0.5) * 0.7;
                smooth(0.86, 0.72, off) * smooth(0.32, 0.55, holes[n])
            })
        }
        "bristles" => {
            // Seen from the end: a flat row of hairs that goes across the stroke, as thin as it can be.
            let mut random = fastrand::Rng::with_seed(5);
            let hairs: Vec<[f32; 4]> = (0..70).map(|_| [(random.f32() - 0.5) * 0.26, (random.f32() - 0.5) * 1.9, 0.012 + random.f32() * 0.03, 0.25 + random.f32() * 0.75]).collect();
            each(|x, y, _| hairs.iter().map(|[hx, hy, r, ink]| smooth(*r + 0.012, *r, ((x - hx).powi(2) + (y - hy).powi(2)).sqrt()) * ink).fold(0.0, f32::max))
        }
        "speckles" => dots(9, 420, |random| {
            // Thicker in the middle.
            (random.f32().powf(0.75) * 0.95, 0.006 + random.f32().powi(3) * 0.022)
        }),
        "blots" => dots(21, 26, |random| {
            let far = random.f32() * 0.9;
            (far, (0.02 + random.f32().powi(2) * 0.2) * (1.05 - far))
        }),
        _ => return None,
    };
    Grain::new((SIDE, SIDE), paint)?.into()
}

/// Something for every pixel, with places from -1 to 1 and the pixel's number.
fn each(paint: impl Fn(f32, f32, usize) -> f32) -> Vec<f32> {
    let at = |n: usize| (n as f32 + 0.5) / (SIDE as f32 / 2.0) - 1.0;
    (0..SIDE * SIDE).map(|n| paint(at(n % SIDE), at(n / SIDE), n)).collect()
}

/// Round dots spread around the middle. `one` says how far out each is, and how big.
fn dots(seed: u64, count: usize, one: impl Fn(&mut fastrand::Rng) -> (f32, f32)) -> Vec<f32> {
    let mut random = fastrand::Rng::with_seed(seed);
    let all: Vec<[f32; 3]> = (0..count)
        .map(|_| {
            let (far, r) = one(&mut random);
            let (sin, cos) = (random.f32() * std::f32::consts::TAU).sin_cos();
            [cos * far, sin * far, r]
        })
        .collect();
    each(|x, y, _| all.iter().map(|[dx, dy, r]| smooth(*r + 0.008, *r - 0.004, ((x - dx).powi(2) + (y - dy).powi(2)).sqrt())).fold(0.0, f32::max))
}

/// From 0 at the first number to 1 at the second, easing in and out.
fn smooth(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Random bumps of several sizes on top of each other, from 0 to 1. It repeats without a seam. Each
/// size is how many bumps fit across, and how strong they are.
fn rough(seed: u64, sizes: &[(usize, f32)]) -> Vec<f32> {
    let mut random = fastrand::Rng::with_seed(seed);
    let mut out = vec![0.0; SIDE * SIDE];
    for (across, strength) in sizes {
        let bumps: Vec<f32> = (0..across * across).map(|_| random.f32()).collect();
        let at = |x: usize, y: usize| bumps[(y % across) * across + x % across];
        for (n, o) in out.iter_mut().enumerate() {
            let place = |v: usize| v as f32 / SIDE as f32 * *across as f32;
            let (x, y) = (place(n % SIDE), place(n / SIDE));
            let (left, top) = (x as usize, y as usize);
            let (tx, ty) = (smooth(0.0, 1.0, x.fract()), smooth(0.0, 1.0, y.fract()));
            let upper = at(left, top) * (1.0 - tx) + at(left + 1, top) * tx;
            let lower = at(left, top + 1) * (1.0 - tx) + at(left + 1, top + 1) * tx;
            *o += (upper * (1.0 - ty) + lower * ty) * strength;
        }
    }
    let (low, high) = out.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    out.iter().map(|v| (v - low) / (high - low)).collect()
}
