//! Waveforms: how loud a sound is from moment to moment, worked out once for each file.

use crate::{Pool, Wake, lock, open};
use engine::{Id, Tick};
use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

/// The lowest and highest sample in each stretch of a sound.
type Peak = (i8, i8);

/// How many peaks there are for each second, at the finest.
const PER_SECOND: i64 = 1000;
/// Each coarser level has this many times fewer.
const STEP: usize = 8;

/// The waveform of one sound, as far as it has been worked out.
#[derive(Default)]
pub struct Wave {
    levels: [Vec<Peak>; 4],
}

impl Wave {
    /// The lowest and highest the sound goes between two moments, from -1 to 1. `None` where it
    /// hasn't been worked out yet, or there's nothing.
    pub fn between(&self, from: Tick, to: Tick) -> Option<(f32, f32)> {
        let place = |t: Tick| t.0.max(0) as f64 * PER_SECOND as f64 / Tick::PER_SECOND as f64;
        let (from, to) = (place(from), place(to));
        // The coarsest level that still has a few peaks in this stretch.
        let mut n = 0;
        while n + 1 < self.levels.len() && to - from > (4 * STEP.pow(n as u32 + 1)) as f64 {
            n += 1;
        }
        let by = STEP.pow(n as u32) as f64;
        let (a, b) = ((from / by) as usize, (to / by).ceil() as usize);
        let peaks = self.levels[n].get(a..b.max(a + 1).min(self.levels[n].len()))?;
        let (lo, hi) = peaks.iter().copied().reduce(|x, y| (x.0.min(y.0), x.1.max(y.1)))?;
        Some((f32::from(lo) / 127.0, f32::from(hi) / 127.0))
    }

    fn extend(&self, new: &[Peak]) -> Wave {
        let mut levels = self.levels.clone();
        levels[0].extend_from_slice(new);
        for n in 1..levels.len() {
            // The last one may have been made from only part of its stretch.
            let keep = levels[n].len().saturating_sub(1);
            levels[n].truncate(keep);
            let more: Vec<Peak> =
                levels[n - 1][keep * STEP..].chunks(STEP).filter_map(|c| c.iter().copied().reduce(|x, y| (x.0.min(y.0), x.1.max(y.1)))).collect();
            levels[n].extend(more);
        }
        Wave { levels }
    }
}

type Key = (Id, usize);

pub struct Waves {
    made: Arc<Mutex<HashMap<Key, Arc<Wave>>>>,
    ask: Sender<(Key, Option<std::path::PathBuf>, Tick)>,
}

impl Waves {
    pub fn new(pool: Pool, wake: Wake) -> Waves {
        let made: Arc<Mutex<HashMap<Key, Arc<Wave>>>> = Arc::default();
        let (ask, asked) = channel::<(Key, Option<std::path::PathBuf>, Tick)>();
        let out = made.clone();
        std::thread::spawn(move || {
            for (key, own, len) in asked {
                // Videos are opened again, so this doesn't keep moving the reader that's playing.
                let source = own.and_then(|p| open(&p).ok()).or_else(|| pool.wait_for(key.0));
                let Some(source) = source else {
                    lock(&out).remove(&key);
                    continue;
                };
                let rate = source.info().audio_streams.get(key.1).map_or(48_000, |a| a.sample_rate).max(PER_SECOND as u32);
                let mut wave = Wave::default();
                let mut second = 0;
                while second * Tick::PER_SECOND < len.0 {
                    let peaks = (second..second + 20).flat_map(|s| read_second(&source, key.1, s, rate)).collect::<Vec<_>>();
                    wave = wave.extend(&peaks);
                    second += 20;
                    lock(&out).insert(key, Arc::new(Wave { levels: wave.levels.clone() }));
                    wake();
                }
            }
        });
        Waves { made, ask }
    }

    /// A sound's waveform, or as much of it as there is so far. Asking starts the work.
    pub fn get(&self, media: &engine::Media, stream: usize) -> Arc<Wave> {
        let key = (media.id, stream);
        let mut made = lock(&self.made);
        if let Some(w) = made.get(&key) {
            return w.clone();
        }
        let empty = Arc::new(Wave::default());
        made.insert(key, empty.clone());
        let own = (media.kind == engine::MediaKind::Video && media.path.exists()).then(|| media.path.clone());
        let _ = self.ask.send((key, own, media.len));
        empty
    }

    /// Works it out again next time, for when a file has been replaced or found.
    pub fn forget(&self, media: Id) {
        lock(&self.made).retain(|k, _| k.0 != media);
    }
}

fn read_second(source: &crate::SharedSource, stream: usize, second: i64, rate: u32) -> Vec<Peak> {
    let none = vec![(0, 0); PER_SECOND as usize];
    let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| source.audio_stream(stream, second * i64::from(rate), rate as usize, rate).ok()));
    let Some(buffer) = read.ok().flatten() else { return none };
    let place = |n: i64| (n * i64::from(rate) / PER_SECOND) as usize;
    let small = |v: f32| (v.clamp(-1.0, 1.0) * 127.0).round() as i8;
    (0..PER_SECOND)
        .map(|n| {
            let (mut lo, mut hi) = (0.0f32, 0.0f32);
            for c in &buffer.channels {
                for v in c.get(place(n)..place(n + 1)).unwrap_or_default() {
                    (lo, hi) = (lo.min(*v), hi.max(*v));
                }
            }
            (small(lo), small(hi))
        })
        .collect()
}
