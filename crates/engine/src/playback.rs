//! Works out where the playhead is while playing. It goes by elapsed time, not by how often the
//! window redraws, so a slow or covered window skips pictures instead of falling behind.

use crate::time::Tick;
use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub struct Playback {
    began: Instant,
    from: Tick,
}

impl Playback {
    pub fn start(now: Instant, from: Tick) -> Playback {
        Playback { began: now, from }
    }
    /// Where the playhead is, or `None` once it has passed `end` without looping.
    pub fn at(&self, now: Instant, end: Tick, looping: bool) -> Option<Tick> {
        let nanos = now.saturating_duration_since(self.began).as_nanos();
        let t = Tick(self.from.0 + (nanos * Tick::PER_SECOND as u128 / 1_000_000_000) as i64);
        if t < end {
            Some(t)
        } else if looping && end > Tick::ZERO {
            Some(Tick(t.0 % end.0))
        } else {
            None
        }
    }
}
