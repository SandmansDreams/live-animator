//! Adds a timeline's sounds together. Playback uses this, and so will every export.

use crate::{Pool, SharedSource};
use engine::{Heard, Id, Project, Tick};
use filmcraft_audio_dsp::stretch::Wsola;
use std::collections::HashMap;

/// Left and right.
pub type Sample = [f32; 2];

pub struct Mixer {
    pool: Pool,
    /// Samples per second.
    rate: u32,
    stretch: Wsola,
    /// Stretched sounds that are playing. Each piece depends on the one before it.
    playing: HashMap<(Id, Tick), Stretched>,
    /// Wait for files that are still opening, as an export should. Playback goes on without them.
    pub patient: bool,
}

impl Mixer {
    pub fn new(pool: Pool, rate: u32) -> Mixer {
        Mixer { pool, rate, stretch: Wsola::new(rate), playing: HashMap::new(), patient: false }
    }

    /// The first sample at or after a moment.
    pub fn sample_at(&self, t: Tick) -> i64 {
        (i128::from(t.0) * i128::from(self.rate)).div_euclid(i128::from(Tick::PER_SECOND)) as i64
    }
    fn moment(&self, sample: i64) -> Tick {
        Tick((i128::from(sample) * i128::from(Tick::PER_SECOND) / i128::from(self.rate)) as i64)
    }

    /// Fills `out` with what a timeline sounds like from sample number `at` onwards.
    pub fn mix(&mut self, project: &Project, which: Option<Id>, at: i64, out: &mut [Sample]) {
        out.fill([0.0; 2]);
        let end = at + out.len() as i64;
        let heard = engine::heard(project, which, self.moment(at), self.moment(end));
        self.playing.retain(|k, _| heard.iter().any(|h| (h.item, h.start) == *k));
        for h in heard {
            let source = if self.patient { self.pool.wait_for(h.media) } else { self.pool.source(h.media) };
            let Some(source) = source else { continue };
            // Which samples it covers, and how far into it they are.
            let first = self.sample_at(h.start);
            let (from, to) = (at.max(first), end.min(self.sample_at(h.end)));
            if from >= to {
                continue;
            }
            let count = (to - from) as usize;
            let sound = if h.speed == 1.0 {
                // Worked out the same way for both halves of a split, so nothing shifts at the cut.
                read(&source, h.stream, from + self.sample_at(h.from - h.start), count, self.rate)
            } else {
                let base = self.sample_at(h.from);
                let s = self.playing.entry((h.item, h.start)).or_default();
                s.read(&self.stretch, &source, &h, base, from - first, count, self.rate)
            };
            let into = &mut out[(from - at) as usize..(to - at) as usize];
            for (n, chunk) in into.chunks_mut(LEVEL_EVERY).enumerate() {
                let place = n * LEVEL_EVERY;
                let gain = |s: usize| h.gain_at(self.moment(from + s as i64));
                let (a, b) = if h.levels.is_empty() { (1.0, 1.0) } else { (gain(place), gain(place + chunk.len())) };
                for (k, o) in chunk.iter_mut().enumerate() {
                    let g = a + (b - a) * k as f32 / LEVEL_EVERY as f32;
                    let s = sound.get(place + k).copied().unwrap_or_default();
                    *o = [o[0] + s[0] * g, o[1] + s[1] * g];
                }
            }
        }
    }
}

/// How often the volume is looked up. It changes smoothly in between.
const LEVEL_EVERY: usize = 32;

/// Reads audio at its normal speed. Silence where there's none or it's damaged.
fn read(source: &SharedSource, stream: usize, start: i64, count: usize, rate: u32) -> Vec<Sample> {
    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| source.audio_stream(stream, start, count, rate).ok()));
    let Some(b) = got.ok().flatten() else { return vec![[0.0; 2]; count] };
    let at = |c: usize, n: usize| b.channels.get(c).and_then(|c| c.get(n)).copied().unwrap_or(0.0);
    // Surround sound: the middle and back speakers are shared between left and right.
    const SHARED: f32 = std::f32::consts::FRAC_1_SQRT_2;
    (0..count)
        .map(|n| match b.channels.len() {
            1 => [at(0, n); 2],
            6 | 8 => [at(0, n) + SHARED * (at(2, n) + at(4, n)), at(1, n) + SHARED * (at(2, n) + at(5, n))],
            _ => [at(0, n), at(1, n)],
        })
        .collect()
}

/// A sound playing faster or slower at its normal pitch.
#[derive(Default)]
struct Stretched {
    /// The next sample it can give without starting over.
    next: i64,
    /// Where in the media the last piece was taken from.
    last: i64,
    /// Samples already made but not asked for yet.
    left: Vec<Sample>,
}

impl Stretched {
    #[allow(clippy::too_many_arguments)]
    fn read(&mut self, w: &Wsola, source: &SharedSource, h: &Heard, base: i64, from: i64, count: usize, rate: u32) -> Vec<Sample> {
        let hop = w.hop() as i64;
        let nominal = |k: i64| (k as f64 * hop as f64 * h.speed).round() as i64;
        if self.next != from || (self.left.is_empty() && from % hop != 0) {
            // Starting, or jumping somewhere else.
            let k = from.div_euclid(hop);
            self.last = nominal(k - 1);
            self.left.clear();
            self.next = k * hop;
            let piece = self.piece(w, source, h, base, nominal(k), rate);
            self.left = piece[(from - self.next) as usize..].to_vec();
            self.next = from;
        }
        let mut out = std::mem::take(&mut self.left);
        while out.len() < count {
            let k = (from + out.len() as i64).div_euclid(hop);
            out.extend(self.piece(w, source, h, base, nominal(k), rate));
        }
        self.left = out.split_off(count);
        self.next = from + count as i64;
        out
    }

    /// Makes the next piece, from the place near `nominal` that carries on best from the last.
    fn piece(&mut self, w: &Wsola, source: &SharedSource, h: &Heard, base: i64, nominal: i64, rate: u32) -> Vec<Sample> {
        let (hop, reach) = (w.hop() as i64, w.tolerance() as i64);
        let goes_on = self.last + hop;
        let first = goes_on.min(nominal - reach);
        let end = (goes_on + hop).max(nominal + reach + hop) + 1;
        let input = read(source, h.stream, base + first, (end - first) as usize, rate);
        let mono: Vec<f32> = input.iter().map(|s| s[0] + s[1]).collect();
        let found = w.align(&mono, goes_on - first, nominal - first) + first;
        let at = |n: i64| usize::try_from(n - first).ok().and_then(|n| input.get(n)).copied().unwrap_or_default();
        self.last = found;
        (0..hop)
            .map(|t| {
                let (a, b, r) = (at(goes_on + t), at(found + t), w.rise(t as usize));
                [a[0] * (1.0 - r) + b[0] * r, a[1] * (1.0 - r) + b[1] * r]
            })
            .collect()
    }
}
