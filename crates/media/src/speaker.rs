//! Plays a timeline's sound, and keeps the time while it does. The picture follows this clock.

use crate::mixer::{Mixer, Sample};
use crate::{Pool, lock};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use engine::{Id, Project, Tick};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What to play.
#[derive(Clone)]
pub struct Job {
    pub project: Arc<Project>,
    pub which: Option<Id>,
    pub from: Tick,
    pub end: Tick,
    pub looping: bool,
    /// Stop after this long, for the bits heard while scrubbing.
    pub only: Option<Tick>,
}

enum Order {
    Play(Job),
    /// The project changed while it was playing.
    Update(Arc<Project>, Tick),
    Stop,
}

struct Shared {
    playing: AtomicBool,
    /// Asks for everything waiting to be played to be dropped.
    flush: AtomicBool,
    /// Samples played since the job began.
    played: AtomicI64,
    /// When the last block is heard, which sample it starts with, and whether it was playing.
    mark: Mutex<(Instant, i64, bool)>,
    gaps: AtomicU64,
    broken: AtomicBool,
}

pub struct Speaker {
    _stream: cpal::Stream,
    shared: Arc<Shared>,
    orders: Sender<Order>,
    rate: u32,
}

/// Samples mixed at a time.
const BLOCK: usize = 512;
/// How far ahead of the speaker to mix.
const AHEAD: Duration = Duration::from_millis(120);
/// How long starting and stopping takes to fade, so it doesn't click.
const FADE: Duration = Duration::from_millis(4);

impl Speaker {
    /// Uses the computer's current output. `None` if it has none.
    pub fn open(pool: Pool) -> Option<Speaker> {
        let device = cpal::default_host().default_output_device()?;
        let config = device.default_output_config().ok()?;
        let (rate, channels) = (config.sample_rate(), usize::from(config.channels()).max(1));
        let room = (AHEAD.as_secs_f64() * f64::from(rate)) as usize;
        let (tx, mut rx) = rtrb::RingBuffer::<Sample>::new(room.max(BLOCK * 2));
        let shared = Arc::new(Shared {
            playing: false.into(),
            flush: false.into(),
            played: 0.into(),
            mark: Mutex::new((Instant::now(), 0, false)),
            gaps: 0.into(),
            broken: false.into(),
        });
        let (s, failed) = (shared.clone(), shared.clone());
        let play = move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
            let times = info.timestamp();
            let heard = Instant::now() + times.playback.duration_since(times.callback);
            if s.flush.load(SeqCst) {
                while rx.pop().is_ok() {}
                s.flush.store(false, SeqCst);
            }
            let (on, start) = (s.playing.load(SeqCst), s.played.load(SeqCst));
            let mut count = 0;
            for frame in out.chunks_exact_mut(channels) {
                let v = if on { rx.pop().ok() } else { None };
                count += i64::from(v.is_some());
                let v = v.unwrap_or_default();
                match frame {
                    [one] => *one = (v[0] + v[1]) / 2.0,
                    [l, r, rest @ ..] => {
                        (*l, *r) = (v[0], v[1]);
                        rest.fill(0.0);
                    }
                    [] => {}
                }
            }
            if on && (count as usize) < out.len() / channels {
                s.gaps.fetch_add(1, SeqCst);
            }
            // Never waits: this has to finish in time or there's a gap in the sound.
            if let Ok(mut m) = s.mark.try_lock() {
                *m = (heard, start, on && count > 0);
            }
            s.played.store(start + count, SeqCst);
        };
        let stream = device.build_output_stream(config.config(), play, move |_| failed.broken.store(true, SeqCst), None).ok()?;
        stream.play().ok()?;
        let (orders, inbox) = channel();
        let s = shared.clone();
        std::thread::spawn(move || fill(&s, &inbox, tx, Mixer::new(pool, rate), rate));
        Some(Speaker { _stream: stream, shared, orders, rate })
    }

    pub fn play(&self, job: Job) {
        // Until the first sound comes out, the time stands still at the start.
        self.shared.playing.store(false, SeqCst);
        *lock(&self.shared.mark) = (Instant::now(), 0, false);
        self.shared.played.store(0, SeqCst);
        let _ = self.orders.send(Order::Play(job));
    }
    /// Carries on with a changed project.
    pub fn update(&self, project: Arc<Project>, end: Tick) {
        let _ = self.orders.send(Order::Update(project, end));
    }
    pub fn stop(&self) {
        self.shared.playing.store(false, SeqCst);
        let _ = self.orders.send(Order::Stop);
    }

    /// How much has been heard since playing began. Counts past the end when looping.
    pub fn heard(&self, now: Instant) -> Tick {
        self.passed(now).max(Tick::ZERO)
    }
    /// The same, but less than zero for a moment before playing began.
    pub fn passed(&self, when: Instant) -> Tick {
        let (at, start, on) = *lock(&self.shared.mark);
        let done = start as f64 / f64::from(self.rate);
        Tick::from_seconds(if on { done + seconds_between(at, when) } else { done })
    }
    /// Times the sound broke up because it wasn't ready.
    pub fn gaps(&self) -> u64 {
        self.shared.gaps.load(SeqCst)
    }
    /// The device was unplugged or stopped working, so another one should be opened.
    pub fn is_broken(&self) -> bool {
        self.shared.broken.load(SeqCst)
    }
}

/// Less than zero if `to` comes first.
pub fn seconds_between(from: Instant, to: Instant) -> f64 {
    if to >= from { (to - from).as_secs_f64() } else { -(from - to).as_secs_f64() }
}

/// Keeps the speaker supplied. Ends when the [`Speaker`] is dropped.
fn fill(shared: &Shared, inbox: &Receiver<Order>, mut out: rtrb::Producer<Sample>, mut mixer: Mixer, rate: u32) {
    let mut job: Option<Job> = None;
    // Samples mixed since the job began.
    let mut done: i64 = 0;
    let mut block = [[0.0; 2]; BLOCK];
    let fade = (FADE.as_secs_f64() * f64::from(rate)) as i64;
    loop {
        // With nothing to do, wait to be told something.
        let order = if job.is_some() { inbox.try_recv().ok() } else { inbox.recv().map(Some).unwrap_or(None) };
        if job.is_none() && order.is_none() {
            return;
        }
        match order {
            Some(Order::Play(new)) => {
                empty(shared);
                shared.played.store(0, SeqCst);
                *lock(&shared.mark) = (Instant::now(), 0, false);
                (job, done) = (Some(new), 0);
            }
            Some(Order::Update(project, end)) => {
                if let Some(j) = &mut job {
                    (j.project, j.end) = (project, end);
                }
            }
            Some(Order::Stop) => {
                shared.playing.store(false, SeqCst);
                job = None;
                continue;
            }
            None => {}
        }
        let Some(j) = &job else { continue };
        if out.slots() < BLOCK {
            shared.playing.store(true, SeqCst);
            std::thread::sleep(Duration::from_millis(3));
            continue;
        }
        let limit = j.only.map(|t| mixer.sample_at(t));
        if limit.is_some_and(|l| done >= l) {
            // Let what's left play out.
            shared.playing.store(true, SeqCst);
            if out.slots() == out.buffer().capacity() {
                shared.playing.store(false, SeqCst);
                job = None;
            }
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        mix_block(&mut mixer, j, done, &mut block);
        for (n, s) in block.iter_mut().enumerate() {
            let at = done + n as i64;
            let edge = limit.map_or(at, |l| at.min(l - 1 - at));
            let g = (edge as f32 / fade as f32).clamp(0.0, 1.0);
            *s = s.map(|v| (v * g).clamp(-1.0, 1.0));
        }
        for s in &block {
            let _ = out.push(*s);
        }
        done += BLOCK as i64;
    }
}

/// Mixes the samples `done` after the job began, going around again if it loops.
fn mix_block(mixer: &mut Mixer, j: &Job, done: i64, block: &mut [Sample]) {
    let (from, end) = (mixer.sample_at(j.from), mixer.sample_at(j.end));
    let mut n = 0;
    while n < block.len() {
        let mut at = from + done + n as i64;
        if at >= end && j.looping && end > 0 {
            at %= end;
        }
        // Up to the end of the block, or to where it goes around.
        let count = if j.looping && at < end { block.len().min(n + (end - at) as usize) - n } else { block.len() - n };
        mixer.mix(&j.project, j.which, at, &mut block[n..n + count]);
        n += count.max(1);
    }
}

/// Has the speaker drop everything it hasn't played.
fn empty(shared: &Shared) {
    shared.playing.store(false, SeqCst);
    shared.flush.store(true, SeqCst);
    let began = Instant::now();
    // The speaker stops asking if it's unplugged, so don't wait for ever.
    while shared.flush.load(SeqCst) && began.elapsed() < Duration::from_millis(300) {
        std::thread::sleep(Duration::from_micros(300));
    }
}
