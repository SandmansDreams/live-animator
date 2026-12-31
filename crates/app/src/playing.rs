//! Playing, scrubbing and recording. When there's sound it keeps the time, and the picture
//! follows. Without any, the computer's clock does.

use crate::app::App;
use eframe::egui;
use engine::playback::Playback;
use engine::settings::{LOOP, SCRUB};
use engine::{Command, Id, Media, Onto, Project, Tick};
use media::frames::Frames;
use media::mic::Mic;
use media::speaker::{Job, Speaker, seconds_between};
use media::wave::Waves;
use media::{Pool, Wake};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many bytes of decoded pictures to keep.
const PICTURES: usize = 384 << 20;
/// How much is heard each time the playhead moves while scrubbing.
const SNIPPET: Duration = Duration::from_millis(70);
/// A speaker that hasn't made a sound for this long isn't going to.
const PATIENCE: Duration = Duration::from_millis(1500);
/// Holding on to the speaker for longer than this would keep the computer from sleeping.
const IDLE: Duration = Duration::from_secs(20);
/// Far later than anything on a timeline.
const NEVER: Tick = Tick(i64::MAX / 4);

/// The files the project uses, and everything read from them.
pub struct Sources {
    pub pool: Pool,
    pub frames: Frames,
    pub waves: Waves,
    pub wake: Wake,
    speaker: Option<Speaker>,
    /// When it was last needed.
    used: Instant,
    /// Where each file was the last time anyone looked.
    known: HashMap<Id, PathBuf>,
}

pub struct Playing {
    playback: Playback,
    began: Instant,
    /// Whether the speaker keeps the time.
    by_sound: bool,
    /// Whether the quick preview shows, and not the artwork itself.
    pub(crate) preview: bool,
    /// What the speaker was last given.
    project: Arc<Project>,
}

pub struct Recording {
    mic: Mic,
    from: Tick,
}

impl Sources {
    pub fn new(ctx: &egui::Context) -> Sources {
        let ctx = ctx.clone();
        let wake: Wake = Arc::new(move || ctx.request_repaint());
        let pool = Pool::new(wake.clone());
        Sources {
            frames: Frames::new(pool.clone(), wake.clone(), PICTURES),
            waves: Waves::new(pool.clone(), wake.clone()),
            pool,
            wake,
            speaker: None,
            used: Instant::now(),
            known: HashMap::new(),
        }
    }

    /// Opens files that are new or have moved, and forgets what was read from the old ones.
    pub fn sync(&mut self, media: &[Arc<Media>], project: Option<&Path>) {
        self.pool.sync(media, project);
        for m in media {
            if let Some(old) = self.known.insert(m.id, m.path.clone())
                && old != m.path
            {
                self.frames.forget(m.id);
                self.waves.forget(m.id);
            }
        }
    }

    /// Lets go of everything from the last project.
    pub fn clear(&mut self) {
        self.pool.clear();
        for (id, _) in self.known.drain() {
            self.frames.forget(id);
            self.waves.forget(id);
        }
    }

    /// Times the sound has broken up since the speaker was opened.
    pub fn gaps(&self) -> u64 {
        self.speaker.as_ref().map_or(0, Speaker::gaps)
    }

    fn speaker(&mut self) -> Option<&Speaker> {
        if self.speaker.as_ref().is_some_and(Speaker::is_broken) {
            self.speaker = None;
        }
        self.used = Instant::now();
        if self.speaker.is_none() {
            self.speaker = Speaker::open(self.pool.clone());
        }
        self.speaker.as_ref()
    }
}

impl App {
    /// The end of the timeline, at the end of its last frame. A preview stops where the export
    /// would, however long the guide layers are.
    pub(crate) fn end(&self) -> Tick {
        let t = self.timeline();
        self.project().rate.round_up(if self.is_previewing() { t.end() } else { t.last_end() })
    }

    /// The last frame that plays.
    fn end_frame(&self) -> i64 {
        (self.project().rate.count(self.end()) - 1).max(0)
    }

    fn has_sound(&self) -> bool {
        !self.silent && self.project().items().any(|i| i.sound().is_some())
    }

    /// Plays the artwork itself. The quick preview only plays when that's asked for.
    pub fn play(&mut self) {
        self.play_from_here(false);
    }

    /// Plays the quick preview from the beginning.
    pub(crate) fn play_preview(&mut self) {
        self.playhead = Tick::ZERO;
        self.play_from_here(true);
    }

    fn play_from_here(&mut self, preview: bool) {
        if self.end() == Tick::ZERO {
            return self.say("There's nothing to play yet.");
        }
        if self.frame() >= self.end_frame() {
            self.playhead = Tick::ZERO;
            self.follow_outside();
        }
        self.start_playing(preview);
    }

    /// Plays from the playhead.
    fn start_playing(&mut self, preview: bool) {
        let project = self.project().clone();
        let looping = self.is_on(LOOP) && self.recording.is_none();
        let speaker_ready = self.has_sound() && self.sources.speaker().is_some();
        self.playing = Some(Playing { playback: Playback { from: self.playhead }, began: Instant::now(), by_sound: speaker_ready, preview, project: project.clone() });
        let heard = if self.is_previewing() { Arc::new(project.finished(false)) } else { project.clone() };
        let job = Job { project: heard, which: self.which(), from: self.playhead, end: self.end(), looping, only: None };
        if speaker_ready && let Some(s) = self.sources.speaker() {
            s.play(job);
        }
    }

    /// Carries on from wherever the playhead has been put.
    pub(crate) fn jumped(&mut self) {
        if self.recording.is_some() {
            self.stop();
        } else if let Some(p) = &self.playing {
            self.start_playing(p.preview);
        }
    }

    /// Pauses on the frame that's showing. A recording is finished and placed.
    pub fn stop(&mut self) {
        let Some(playing) = self.playing.take() else { return };
        let recording = self.recording.take();
        let mut late = Tick::ZERO;
        if let Some(when) = recording.as_ref().and_then(|r| r.mic.began()) {
            late = match &self.sources.speaker {
                Some(s) if playing.by_sound => s.passed(when),
                _ => Tick::from_seconds(seconds_between(playing.began, when)),
            };
        }
        if let Some(s) = self.sources.speaker.as_ref().filter(|_| playing.by_sound) {
            s.stop();
        }
        let rate = self.project().rate;
        self.playhead = rate.frames(rate.frame_at(self.playhead));
        if let Some(r) = recording {
            match r.mic.stop() {
                Ok(Some(path)) => self.place_recording(&path, r.from, late),
                Ok(None) => self.say("The microphone didn't record anything."),
                Err(why) => self.say(why),
            }
        }
    }

    /// Moves the playhead along. Called before anything is drawn.
    pub(crate) fn tick(&mut self, ctx: &egui::Context) {
        self.rest_speaker(ctx);
        let Some(playing) = &self.playing else { return };
        let end = if self.recording.is_some() { NEVER } else { self.end() };
        // Anything that changes is heard straight away, even while it's still being dragged.
        if !Arc::ptr_eq(&playing.project, self.project()) {
            let project = self.project().clone();
            if playing.by_sound {
                if let Some(s) = &self.sources.speaker {
                    s.update(project.clone(), self.end());
                }
            } else if self.has_sound() && self.recording.is_none() {
                let preview = playing.preview;
                return self.start_playing(preview);
            }
            if let Some(p) = &mut self.playing {
                p.project = project;
            }
        }
        let Some(playing) = &mut self.playing else { return };
        let now = Instant::now();
        let mut passed = Tick::from_seconds(now.duration_since(playing.began).as_secs_f64());
        if playing.by_sound {
            match &self.sources.speaker {
                Some(s) if !s.is_broken() && (s.heard(now) > Tick::ZERO || now - playing.began < PATIENCE) => passed = s.heard(now),
                _ => {
                    // The speaker was unplugged or never started, so go on without it.
                    playing.by_sound = false;
                    playing.playback.from = self.playhead;
                    playing.began = now;
                    passed = Tick::ZERO;
                    self.sources.speaker = None;
                    self.say("The sound stopped working. Check your speakers or headphones.");
                }
            }
        }
        let looping = self.is_on(LOOP) && self.recording.is_none();
        let Some(t) = self.playing.as_ref().and_then(|p| p.playback.at(passed, end, looping)) else {
            // Before it stops, as a preview can end sooner than the timeline.
            let last = self.end_frame();
            self.stop();
            return self.go_to(last);
        };
        if t < self.playhead {
            self.next_lap();
        }
        self.playhead = t;
        self.follow_outside();
        self.view.follow = true;
        // Wake for the next frame, or sooner if something else asks.
        let rate = self.project().rate;
        let next = rate.frames(rate.frame_at(t) + 1) - t;
        ctx.request_repaint_after(Duration::from_secs_f64(next.seconds().max(0.001)));
    }

    fn rest_speaker(&mut self, ctx: &egui::Context) {
        if self.sources.speaker.is_none() {
            return;
        }
        if self.playing.is_some() {
            self.sources.used = Instant::now();
        }
        match IDLE.checked_sub(self.sources.used.elapsed()) {
            Some(left) => ctx.request_repaint_after(left + Duration::from_millis(50)),
            None => self.sources.speaker = None,
        }
    }

    /// Moves the playhead by hand, with a bit of the sound that's there.
    pub fn scrub_to(&mut self, frame: i64) {
        let before = self.frame();
        self.go_to(frame);
        if self.playing.is_some() || self.frame() == before || !self.is_on(SCRUB) || !self.has_sound() {
            return;
        }
        let only = Some(Tick::from_seconds(SNIPPET.as_secs_f64()));
        let job = Job { project: self.project().clone(), which: self.which(), from: self.playhead, end: self.end(), looping: false, only };
        if let Some(s) = self.sources.speaker() {
            s.play(job);
        }
    }

    // ----- recording ------------------------------------------------------------------------------

    pub(crate) fn record(&mut self) {
        if self.recording.is_some() {
            return self.stop();
        }
        self.stop();
        let folder = match self.editor.path.as_ref().and_then(|p| p.parent()) {
            Some(beside) => beside.join("Recordings"),
            None => self.folders.recordings.clone(),
        };
        if let Err(why) = std::fs::create_dir_all(&folder) {
            return self.say(format!("The recording can't be saved. {why}"));
        }
        let Some(path) = (1..).map(|n| folder.join(format!("Recording {n}.wav"))).find(|p| !p.exists()) else { return };
        match Mic::start(&path) {
            Ok(mic) => {
                self.recording = Some(Recording { mic, from: self.playhead });
                self.start_playing(false);
            }
            Err(why) => {
                let _ = std::fs::remove_file(&path);
                self.say(why);
            }
        }
    }

    /// How loud the microphone is, from 0 to 1, while recording.
    pub(crate) fn recording_level(&self) -> Option<f32> {
        self.recording.as_ref().map(|r| r.mic.level())
    }

    /// Puts a recording where it was made. `late` is how long after `from` it began, which is
    /// less than zero if the microphone was ready first.
    pub fn place_recording(&mut self, path: &Path, from: Tick, late: Tick) {
        let opened = media::open(path).and_then(|s| Ok((media::describe(path, &s)?, s)));
        let (m, source) = match opened {
            Ok(o) => o,
            Err(why) => return self.say(format!("The recording couldn't be opened. {why}")),
        };
        self.sources.pool.add(&m, source);
        // Later takes go on after earlier ones. Anything else gets a layer of its own.
        let ours = self.timeline().layer(self.layer).is_some_and(|l| !l.items.is_empty() && l.items.iter().all(|i| i.sound().is_some()));
        let onto = if ours { Onto::FreeSpace } else { Onto::NewLayer };
        let (at, skip) = (from + late.max(Tick::ZERO), (Tick::ZERO - late).max(Tick::ZERO));
        self.run(&Command::PlaceMedia { media: vec![m], layer: self.layer, at, skip, onto });
        self.follow_selected();
    }
}
