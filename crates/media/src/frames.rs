//! Pictures from videos and images, decoded before they're needed and kept while there's room.

use crate::{Pool, Wake, lock};
use engine::{Id, Tick};
pub use filmcraft_frame::VideoFrame;
use filmcraft_media::FrameRequest;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

/// A picture, by its file and the moment in it.
pub type Key = (Id, Tick);

struct Held {
    /// `None` if it couldn't be decoded.
    frame: Option<Arc<VideoFrame>>,
    used: u64,
}

#[derive(Default)]
struct Inner {
    /// Most urgent first.
    wanted: Vec<Key>,
    /// How many of those are needed right now. The rest are for soon.
    urgent: usize,
    /// Files being read. Each is read by one thread at a time, in order.
    busy: HashSet<Id>,
    held: HashMap<Key, Held>,
    bytes: usize,
    clock: u64,
    closing: bool,
}

pub struct Frames {
    shared: Arc<(Mutex<Inner>, Condvar)>,
    pool: Pool,
}

/// How many files can be decoded at once.
const THREADS: usize = 3;

impl Frames {
    /// `memory` is how many bytes of pictures to keep.
    pub fn new(pool: Pool, wake: Wake, memory: usize) -> Frames {
        let shared: Arc<(Mutex<Inner>, Condvar)> = Arc::default();
        for _ in 0..THREADS {
            let (shared, pool, wake) = (shared.clone(), pool.clone(), wake.clone());
            std::thread::spawn(move || work(&shared, &pool, &wake, memory));
        }
        Frames { shared, pool }
    }

    /// Says which pictures to have ready, replacing what was asked for before.
    pub fn want(&self, now: &[Key], soon: &[Key]) {
        let mut s = lock(&self.shared.0);
        let mut seen = HashSet::new();
        let ready = |k: &Key| self.pool.source(k.0).is_some();
        let list: Vec<Key> = now.iter().chain(soon).copied().filter(|k| seen.insert(*k)).filter(ready).collect();
        if s.wanted != list {
            s.wanted = list;
            self.shared.1.notify_all();
        }
        s.urgent = now.len();
    }

    /// A picture that's ready.
    pub fn get(&self, key: Key) -> Option<Arc<VideoFrame>> {
        let mut s = lock(&self.shared.0);
        s.clock += 1;
        let clock = s.clock;
        let held = s.held.get_mut(&key)?;
        held.used = clock;
        held.frame.clone()
    }

    /// The ready picture closest to the one asked for, to show until that one is.
    pub fn closest(&self, key: Key) -> Option<Arc<VideoFrame>> {
        if let Some(f) = self.get(key) {
            return Some(f);
        }
        let s = lock(&self.shared.0);
        let same = s.held.iter().filter(|(k, h)| k.0 == key.0 && h.frame.is_some());
        same.min_by_key(|(k, _)| (k.1.0 - key.1.0).abs()).and_then(|(_, h)| h.frame.clone())
    }

    /// Whether there's nothing more to wait for.
    pub fn is_settled(&self, keys: &[Key]) -> bool {
        let s = lock(&self.shared.0);
        keys.iter().all(|k| s.held.contains_key(k) || !matches!(self.pool.state(k.0), crate::State::Opening | crate::State::Ready(_)))
    }

    /// Waits until there's nothing more to wait for. They have to have been asked for.
    pub fn wait_for(&self, keys: &[Key]) {
        let mut s = lock(&self.shared.0);
        let missing = |s: &Inner, k: &Key| !s.held.contains_key(k) && self.pool.source(k.0).is_some();
        while keys.iter().any(|k| missing(&s, k)) {
            s = self.shared.1.wait(s).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Forgets a file's pictures, for when it has been replaced.
    pub fn forget(&self, media: Id) {
        let mut s = lock(&self.shared.0);
        let gone: usize = s.held.extract_if(|k, _| k.0 == media).map(|(_, h)| size(&h)).sum();
        s.bytes -= gone;
    }

    pub fn bytes(&self) -> usize {
        lock(&self.shared.0).bytes
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        lock(&self.shared.0).closing = true;
        self.shared.1.notify_all();
    }
}

fn size(h: &Held) -> usize {
    h.frame.as_ref().map_or(64, |f| f.byte_size())
}

fn work(shared: &(Mutex<Inner>, Condvar), pool: &Pool, wake: &Wake, memory: usize) {
    let mut s = lock(&shared.0);
    loop {
        if s.closing {
            return;
        }
        let next = s.wanted.iter().find(|k| !s.held.contains_key(k) && !s.busy.contains(&k.0)).copied();
        let Some(key) = next else {
            s = shared.1.wait(s).unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        s.busy.insert(key.0);
        drop(s);
        let frame = pool.source(key.0).and_then(|src| {
            let ask = FrameRequest::full(filmcraft_time::Tick(key.1.0));
            // A damaged file shouldn't take the app down with it.
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| src.video_frame(ask).ok())).ok().flatten()
        });
        s = lock(&shared.0);
        s.busy.remove(&key.0);
        s.clock += 1;
        let held = Held { frame, used: s.clock };
        s.bytes += size(&held);
        if let Some(old) = s.held.insert(key, held) {
            s.bytes -= size(&old);
        }
        make_room(&mut s, memory);
        if s.wanted.iter().take(s.urgent).any(|k| *k == key) {
            wake();
        }
        // Another thread may have been waiting for this file.
        shared.1.notify_all();
    }
}

/// Lets go of the pictures that were used longest ago, but never ones that are wanted.
fn make_room(s: &mut Inner, memory: usize) {
    if s.bytes <= memory {
        return;
    }
    let wanted: HashSet<Key> = s.wanted.iter().copied().collect();
    let mut old: Vec<(u64, Key)> = s.held.iter().filter(|(k, _)| !wanted.contains(k)).map(|(k, h)| (h.used, *k)).collect();
    old.sort_unstable();
    for (_, k) in old {
        if s.bytes <= memory {
            break;
        }
        if let Some(h) = s.held.remove(&k) {
            s.bytes -= size(&h);
        }
    }
}
