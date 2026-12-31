//! What every export needs: the project's pictures and sound, frame by frame, never skipping any.

use crate::{Job, Stopped, failed, media_in};
use engine::{Id, Picture, Placed, Project, Tick, evaluate_in};
use geom::{Affine, Rect};
use media::Pool;
use media::frames::{Frames, Key};
use media::mixer::{Mixer, Sample};
use render::studio::Studio;
use std::collections::VecDeque;
use std::sync::Arc;

/// How many bytes of decoded pictures to keep.
const MEMORY: usize = 512 << 20;
/// How many frames ahead videos are decoded.
const AHEAD: i64 = 10;

pub(crate) struct Reel {
    pub project: Arc<Project>,
    pub which: Option<Id>,
    area: Option<Rect>,
    pub studio: Studio,
    frames: Frames,
    pool: Pool,
}

impl Reel {
    /// Opens the media again for itself, so that playing in the app and exporting don't pull the
    /// same file back and forth.
    pub fn new(project: Arc<Project>, job: &Job, studio: Studio) -> Result<Reel, Stopped> {
        let used = media_in(&project, job.which);
        let needed: Vec<_> = project.media.iter().filter(|m| used.contains(&m.id)).cloned().collect();
        let quiet: media::Wake = Arc::new(|| {});
        let pool = Pool::new(quiet.clone());
        pool.sync(&needed, job.saved.as_deref());
        let missing: Vec<&str> = needed.iter().filter(|m| pool.wait_for(m.id).is_none()).map(|m| m.name.as_str()).collect();
        if !missing.is_empty() {
            return Err(failed(format!("Some files can't be found or read: {}. Replace them in the library, or hide the layers they're on.", missing.join(", "))));
        }
        let frames = Frames::new(pool.clone(), quiet, MEMORY);
        Ok(Reel { project, which: job.which, area: job.area, studio, frames, pool })
    }

    pub fn picture(&self, t: Tick) -> Picture {
        let mut picture = evaluate_in(&self.project, self.which, t);
        if let Some(area) = self.area {
            picture.stage = (area.width().max(1.0) as u32, area.height().max(1.0) as u32);
            let shift = Affine::translate(-area.min.x, -area.min.y);
            for p in &mut picture.drawings {
                p.at = shift.mul(&p.at);
            }
        }
        picture
    }

    /// Goes through the frames in order, decoding what's coming up in the meantime.
    pub fn play(&self, count: i64) -> Coming {
        Coming { next: 0, count, ready: VecDeque::new() }
    }

    /// Gets every picture that these drawings need.
    fn fetch(&self, now: &[Placed]) {
        let keys = stills(now);
        self.frames.want(&keys, &[]);
        self.frames.wait_for(&keys);
    }

    pub fn draw(&mut self, picture: &Picture, size: (u32, u32)) -> Result<Vec<u8>, Stopped> {
        self.send(picture, size)?;
        self.receive()
    }
    pub fn send(&mut self, picture: &Picture, size: (u32, u32)) -> Result<(), Stopped> {
        let keys = stills(&picture.drawings);
        if keys.iter().any(|k| self.frames.get(*k).is_none()) {
            self.fetch(&picture.drawings);
        }
        self.studio.send(picture, size, &|media, at| self.frames.get((media, at))).map_err(failed)
    }
    pub fn receive(&mut self) -> Result<Vec<u8>, Stopped> {
        self.studio.receive().map_err(failed)
    }

    /// The sound, or nothing if there isn't any.
    pub fn sound(&self, rate: u32) -> Option<Track> {
        let mut any = false;
        crate::for_each_timeline(&self.project, self.which, &mut |t| any |= crate::shown(t).any(|i| i.sound().is_some()));
        let mut mixer = Mixer::new(self.pool.clone(), rate);
        mixer.patient = true;
        any.then(|| Track { mixer, project: self.project.clone(), which: self.which, done: 0 })
    }
}

fn stills(drawings: &[Placed]) -> Vec<Key> {
    drawings.iter().filter_map(|p| p.drawing.still()).map(|s| (s.media, s.at)).collect()
}

pub(crate) struct Coming {
    next: i64,
    count: i64,
    ready: VecDeque<Picture>,
}

impl Coming {
    /// The next frame's picture, with everything in it ready to draw.
    pub fn next(&mut self, reel: &Reel) -> Option<Picture> {
        while self.next < self.count && self.ready.len() < AHEAD as usize {
            self.ready.push_back(reel.picture(reel.project.rate.frames(self.next)));
            self.next += 1;
        }
        let picture = self.ready.pop_front()?;
        let now = stills(&picture.drawings);
        let soon: Vec<Key> = self.ready.iter().flat_map(|p| stills(&p.drawings)).collect();
        reel.frames.want(&now, &soon);
        reel.frames.wait_for(&now);
        Some(picture)
    }
}

/// The mixed sound, from start to end.
pub(crate) struct Track {
    mixer: Mixer,
    project: Arc<Project>,
    which: Option<Id>,
    done: i64,
}

impl Track {
    /// The sound from where it left off up to a moment, as left and right.
    pub fn up_to(&mut self, t: Tick) -> [Vec<f32>; 2] {
        // In the same small steps as playback, so changes to effects land in the same places.
        const STEP: i64 = 512;
        let end = self.mixer.sample_at(t);
        let mut out = [Vec::new(), Vec::new()];
        while self.done < end {
            let mut block = vec![Sample::default(); (end - self.done).min(STEP) as usize];
            self.mixer.mix(&self.project, self.which, self.done, &mut block);
            self.done += block.len() as i64;
            for (c, side) in out.iter_mut().enumerate() {
                side.extend(block.iter().map(|s| s[c].clamp(-1.0, 1.0)));
            }
        }
        out
    }
}
