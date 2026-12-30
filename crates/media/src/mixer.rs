//! Adds a timeline's sounds together. Playback uses this, and so will every export.

use crate::{Pool, SharedSource};
use engine::{Bus, Effect, Heard, Id, Project, Tick, What};
use filmcraft_audio_dsp::{AudioEffect, create_effect};
use filmcraft_audio_dsp::stretch::Wsola;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

/// Left and right.
pub type Sample = [f32; 2];

pub struct Mixer {
    pool: Pool,
    /// Samples per second.
    rate: u32,
    stretch: Wsola,
    /// Stretched sounds that are playing. Each piece depends on the one before it.
    playing: HashMap<(Id, Tick), Stretched>,
    /// Effects that remember what came before, by the bus they're on.
    effects: HashMap<(u64, Id), Box<dyn AudioEffect>>,
    /// The sample after the last one made. Anything else means playback jumped.
    next: i64,
    /// Wait for files that are still opening, as an export should. Playback goes on without them.
    pub patient: bool,
}

impl Mixer {
    pub fn new(pool: Pool, rate: u32) -> Mixer {
        Mixer { pool, rate, stretch: Wsola::new(rate), playing: HashMap::new(), effects: HashMap::new(), next: 0, patient: false }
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
        self.playing.retain(|k, _| heard.sounds.iter().any(|h| (h.item, h.start) == *k));
        if self.next != at {
            self.effects.clear();
        }
        self.next = end;
        self.effects.retain(|(bus, id), _| heard.buses.iter().any(|b| b.key == *bus && b.effects.iter().any(|e| e.id == *id)));
        // Empty until something goes into it.
        let mut buses: Vec<Vec<Sample>> = vec![Vec::new(); heard.buses.len()];
        for h in &heard.sounds {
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
                s.read(&self.stretch, &source, h, base, from - first, count, self.rate)
            };
            let bus = match h.bus {
                Some(n) => filled(&mut buses[n], out.len()),
                None => &mut *out,
            };
            let into = &mut bus[(from - at) as usize..(to - at) as usize];
            let level = |s: i64| [h.gain_at(self.moment(s)); 2];
            self.add(into, &sound, from, if h.levels.is_empty() { None } else { Some(&level) });
        }
        // The innermost ones come last, and go into the ones before them.
        for (n, bus) in heard.buses.iter().enumerate().rev() {
            let mut sound = std::mem::take(&mut buses[n]);
            let carries_on = bus.effects.iter().any(|e| kind_of(e.what).is_some());
            if sound.is_empty() && !carries_on {
                continue;
            }
            filled(&mut sound, out.len());
            for e in &bus.effects {
                self.apply(bus, e, at, &mut sound);
            }
            let (from, to) = (at.max(self.sample_at(bus.start)), end.min(self.sample_at(bus.end)));
            if from >= to {
                continue;
            }
            let span = (from - at) as usize..(to - at) as usize;
            let fade = |s: i64| [bus.crossfade(self.moment(s)); 2];
            let into = match bus.into {
                Some(n) => filled(&mut buses[n], out.len()),
                None => &mut *out,
            };
            let fades = bus.arrives.is_some() || bus.leaves.is_some();
            self.add(&mut into[span.clone()], &sound[span], from, if fades { Some(&fade) } else { None });
        }
    }

    /// Adds a sound to another, from sample number `from`.
    fn add(&self, into: &mut [Sample], sound: &[Sample], from: i64, gain: Option<&dyn Fn(i64) -> [f32; 2]>) {
        for (n, chunk) in into.chunks_mut(LEVEL_EVERY).enumerate() {
            let place = n * LEVEL_EVERY;
            let at = |s: usize| gain.map_or([1.0; 2], |g| g(from + s as i64));
            let (a, b) = (at(place), at(place + LEVEL_EVERY));
            for (k, o) in chunk.iter_mut().enumerate() {
                let s = sound.get(place + k).copied().unwrap_or_default();
                let along = k as f32 / LEVEL_EVERY as f32;
                for c in 0..2 {
                    o[c] += s[c] * (a[c] + (b[c] - a[c]) * along);
                }
            }
        }
    }

    fn apply(&mut self, bus: &Bus, e: &Effect, at: i64, sound: &mut Vec<Sample>) {
        let Some((id, dials)) = kind_of(e.what) else {
            let gain = |s: i64| bus.gain(e, self.moment(s)).unwrap_or([1.0; 2]);
            let mut done = vec![[0.0; 2]; sound.len()];
            self.add(&mut done, sound, at, Some(&gain));
            *sound = done;
            return;
        };
        let t = self.moment(at) - bus.zero;
        let rate = self.rate as f32;
        let mut new = false;
        let effect = match self.effects.entry((bus.key, e.id)) {
            Entry::Occupied(o) => o.into_mut(),
            Entry::Vacant(v) => {
                let Some(made) = create_effect(id, rate, 2) else { return };
                new = true;
                v.insert(made)
            }
        };
        for (theirs, ours) in dials {
            effect.set_param(theirs, e.get(ours, t));
        }
        if new {
            // Starts out with these values, and doesn't slide to them.
            effect.reset();
        }
        let [mut left, mut right] = [0, 1].map(|c| sound.iter().map(|s| s[c]).collect::<Vec<f32>>());
        effect.process(&mut [&mut left, &mut right]);
        for (s, (l, r)) in sound.iter_mut().zip(left.into_iter().zip(right)) {
            *s = [l, r];
        }
    }
}

fn filled(bus: &mut Vec<Sample>, len: usize) -> &mut [Sample] {
    bus.resize(len, [0.0; 2]);
    bus
}

/// The effects from FilmCraft, with what they call each of our values.
type Dials = &'static [(&'static str, &'static str)];

fn kind_of(what: What) -> Option<(&'static str, Dials)> {
    match what {
        What::Equalizer => Some(("simple_eq", &[("low", "low"), ("mid", "mid"), ("high", "high")])),
        What::Compressor => {
            Some(("compressor", &[("threshold", "threshold"), ("ratio", "ratio"), ("attack", "attack"), ("release", "release"), ("makeup", "makeup")]))
        }
        What::Reverb => Some(("reverb", &[("decay", "length"), ("size", "room"), ("mix", "strength")])),
        _ => None,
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
