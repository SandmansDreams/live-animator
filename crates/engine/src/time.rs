//! Time is a whole number of ticks, never decimal seconds, so nothing drifts.

use serde::{Deserialize, Serialize};
use std::ops::{Add, Sub};

/// A moment, or a length of time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Tick(pub i64);

impl Tick {
    /// Divides evenly into every common frame rate and audio rate.
    pub const PER_SECOND: i64 = 254_016_000_000;
    pub const ZERO: Tick = Tick(0);

    pub fn from_seconds(s: f64) -> Tick {
        Tick((s * Self::PER_SECOND as f64).round() as i64)
    }
    pub fn seconds(self) -> f64 {
        self.0 as f64 / Self::PER_SECOND as f64
    }
}

impl Add for Tick {
    type Output = Tick;
    fn add(self, o: Tick) -> Tick {
        Tick(self.0 + o.0)
    }
}

impl Sub for Tick {
    type Output = Tick;
    fn sub(self, o: Tick) -> Tick {
        Tick(self.0 - o.0)
    }
}

/// Frames per second, as a fraction so 29.97 is exact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "(u32, u32)", into = "(u32, u32)")]
pub struct Rate {
    num: u32,
    den: u32,
}

impl Rate {
    pub const COMMON: [Rate; 9] = [
        Rate { num: 12, den: 1 },
        Rate { num: 24_000, den: 1001 },
        Rate { num: 24, den: 1 },
        Rate { num: 25, den: 1 },
        Rate { num: 30_000, den: 1001 },
        Rate { num: 30, den: 1 },
        Rate { num: 50, den: 1 },
        Rate { num: 60_000, den: 1001 },
        Rate { num: 60, den: 1 },
    ];

    /// `None` unless a frame is a whole number of ticks.
    pub fn new(num: u32, den: u32) -> Option<Rate> {
        let ticks = Tick::PER_SECOND.checked_mul(i64::from(den))?;
        (num > 0 && den > 0 && ticks % i64::from(num) == 0).then_some(Rate { num, den })
    }
    pub fn whole(fps: u32) -> Option<Rate> {
        Rate::new(fps, 1)
    }
    pub fn fps(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }
    /// How long one frame lasts.
    pub fn frame(self) -> Tick {
        Tick(Tick::PER_SECOND * i64::from(self.den) / i64::from(self.num))
    }
    /// How long `n` frames last, which is also when frame `n` starts.
    pub fn frames(self, n: i64) -> Tick {
        Tick(self.frame().0 * n)
    }
    /// The frame showing at `t`.
    pub fn frame_at(self, t: Tick) -> i64 {
        t.0.div_euclid(self.frame().0)
    }
    /// The frame whose start is closest to `t`.
    pub fn nearest(self, t: Tick) -> i64 {
        self.frame_at(Tick(t.0 + self.frame().0 / 2))
    }
    pub fn on_grid(self, t: Tick) -> bool {
        t.0 % self.frame().0 == 0
    }
}

impl TryFrom<(u32, u32)> for Rate {
    type Error = String;
    fn try_from((num, den): (u32, u32)) -> Result<Rate, String> {
        Rate::new(num, den).ok_or_else(|| format!("{num}/{den} is not a frame rate we can use"))
    }
}

impl From<Rate> for (u32, u32) {
    fn from(r: Rate) -> (u32, u32) {
        (r.num, r.den)
    }
}

impl std::fmt::Display for Rate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.den == 1 { write!(f, "{}", self.num) } else { write!(f, "{:.2}", self.fps()) }
    }
}
