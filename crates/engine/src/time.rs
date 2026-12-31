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

    pub const FASTEST: u32 = 240;

    /// `None` outside 1 to [`Rate::FASTEST`] frames per second.
    pub fn new(num: u32, den: u32) -> Option<Rate> {
        let (n, d) = (u64::from(num), u64::from(den));
        (d > 0 && n >= d && n <= d * u64::from(Self::FASTEST) && num <= 1_000_000).then_some(Rate { num, den })
    }
    pub fn whole(fps: u32) -> Option<Rate> {
        Rate::new(fps, 1)
    }
    /// Frames, and how many seconds they take.
    pub fn parts(self) -> (u32, u32) {
        (self.num, self.den)
    }
    pub fn fps(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }
    /// The normal rate to use for something recorded at this one. Phones keep uneven time, so their
    /// videos come out at rates like 29.6.
    pub fn usual(self) -> Rate {
        let fps = self.fps();
        if (fps - fps.round()).abs() < 0.001 {
            return self;
        }
        let near = Self::COMMON.into_iter().find(|r| (r.fps() / fps - 1.0).abs() < 0.0008);
        // One that's a bit faster, so no pictures are lost.
        near.or_else(|| Self::COMMON.into_iter().filter(|r| r.num % r.den == 0).find(|r| r.fps() > fps * 0.99)).unwrap_or(self)
    }
    /// How long one frame lasts. Exact for every common rate. For the few that don't divide
    /// evenly, such as 11, it's the nearest tick, which is out by less than 0.1 ms a day.
    pub fn frame(self) -> Tick {
        let num = i64::from(self.num);
        Tick((Tick::PER_SECOND * i64::from(self.den) + num / 2) / num)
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
    /// The start of the frame that's closest to `t`.
    pub fn snap(self, t: Tick) -> Tick {
        self.frames(self.nearest(t))
    }
    /// The first frame start at or after `t`.
    pub fn round_up(self, t: Tick) -> Tick {
        self.frames(self.frame_at(Tick(t.0 + self.frame().0 - 1)))
    }
    /// How many frames `t` reaches into.
    pub fn count(self, t: Tick) -> i64 {
        self.frame_at(self.round_up(t))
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

/// Reads what someone types: `24`, `12.5`, `29.97`, `24000/1001`, with or without `fps`.
impl std::str::FromStr for Rate {
    type Err = ();
    fn from_str(s: &str) -> Result<Rate, ()> {
        let s = s.trim().to_lowercase();
        let s = s.strip_suffix("fps").unwrap_or(&s).trim().replace(',', ".");
        if let Some((n, d)) = s.split_once('/') {
            return Rate::new(n.trim().parse().map_err(drop)?, d.trim().parse().map_err(drop)?).ok_or(());
        }
        let fps: f64 = s.parse().map_err(drop)?;
        if !(1.0..=f64::from(Self::FASTEST)).contains(&fps) {
            return Err(());
        }
        // 23.98 and 29.97 are short for rates that never come out even.
        for whole in [24u32, 30, 48, 60, 120] {
            let exact = f64::from(whole) * 1000.0 / 1001.0;
            if (fps - exact).abs() < 0.006 {
                return Rate::new(whole * 1000, 1001).ok_or(());
            }
        }
        let (num, den) = ((fps * 1000.0).round() as u32, 1000);
        let (mut a, mut b) = (num, den);
        while b > 0 {
            (a, b) = (b, a % b);
        }
        Rate::new(num / a, den / a).ok_or(())
    }
}

impl std::fmt::Display for Rate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = format!("{:.3}", self.fps());
        f.write_str(s.trim_end_matches('0').trim_end_matches('.'))
    }
}
