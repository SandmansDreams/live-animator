//! Works out where the playhead is while playing. It goes by how much time has passed, not by how
//! often the window redraws, so a slow or covered window skips pictures instead of falling behind.

use crate::time::Tick;

#[derive(Clone, Copy, Debug)]
pub struct Playback {
    pub from: Tick,
}

impl Playback {
    /// Where the playhead is once `passed` has gone by, or `None` if it's past `end` without
    /// looping. The time comes from the sound when there is some, or else from the clock.
    pub fn at(&self, passed: Tick, end: Tick, looping: bool) -> Option<Tick> {
        let t = self.from + passed;
        if t < end {
            Some(t)
        } else if looping && end > Tick::ZERO {
            Some(Tick(t.0 % end.0))
        } else {
            None
        }
    }
}
