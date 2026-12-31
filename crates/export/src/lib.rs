//! Turns a project into files that other programs can use. Reads the project and never changes it.

mod mp4;
mod reel;
mod swf_file;

use engine::{Id, Item, Layer, Project, Tick, Timeline};
use geom::Rect;
use reel::Reel;
use render::studio::Studio;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

pub use swf_file::{Limits, limits};

/// What to make.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    /// H.264 and AAC, ready for YouTube.
    Mp4 { size: (u32, u32), quality: Quality },
    /// `video` keeps videos in, as a picture for every frame.
    Swf { video: bool },
    /// One picture, as a PNG or JPG depending on the file's name.
    Picture { at: Tick, size: (u32, u32) },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Best,
    /// Quick to make, for a preview.
    Draft,
}

pub struct Job {
    pub project: Arc<Project>,
    /// Where the project is saved, to find media that moved along with it.
    pub saved: Option<PathBuf>,
    /// Which timeline. `None` is the main one.
    pub which: Option<Id>,
    /// The part of its space to show. `None` is the stage.
    pub area: Option<Rect>,
    /// Includes hidden layers, with their sound.
    pub hidden: bool,
    pub what: What,
    pub to: PathBuf,
}

/// How far along an export is. It can be read and stopped from another thread.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    stop: AtomicBool,
}

impl Progress {
    /// From 0 to 1.
    pub fn part(&self) -> f32 {
        let total = self.total.load(Relaxed);
        if total == 0 { 0.0 } else { (self.done.load(Relaxed) as f32 / total as f32).min(1.0) }
    }
    pub fn cancel(&self) {
        self.stop.store(true, Relaxed);
    }
    pub fn is_canceled(&self) -> bool {
        self.stop.load(Relaxed)
    }
    fn begin(&self, total: i64) {
        self.total.store(total.max(1) as u64, Relaxed);
    }
    /// One more frame is done.
    fn step(&self) -> Result<(), Stopped> {
        self.done.fetch_add(1, Relaxed);
        if self.is_canceled() { Err(Stopped::Canceled) } else { Ok(()) }
    }
}

/// Why there's no file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    Canceled,
    /// In words for the user.
    Failed(String),
}

fn failed(why: impl std::fmt::Display) -> Stopped {
    Stopped::Failed(why.to_string())
}
fn unwritten(why: impl std::fmt::Display) -> Stopped {
    Stopped::Failed(format!("The file couldn't be written. {why}"))
}

/// Makes the file. Takes a while, so call it from a thread of its own. If it's stopped, whatever
/// was at that place before is still there.
pub fn run(job: &Job, progress: &Progress) -> Result<(), Stopped> {
    let project = Arc::new(finished(&job.project, job.hidden));
    let timeline = project.timeline(job.which).ok_or_else(|| failed("That scene isn't in the project."))?;
    let count = project.rate.count(timeline.end());
    if count < 1 && !matches!(job.what, What::Picture { .. }) {
        return Err(failed("There's nothing on the timeline to export."));
    }
    let studio = Studio::new().map_err(|why| failed(format!("The graphics card couldn't be used. {why}")))?;
    if let What::Mp4 { size, .. } | What::Picture { size, .. } = job.what
        && size.0.max(size.1) > studio.largest()
    {
        return Err(failed(format!("Pictures can be up to {} pixels wide or tall.", studio.largest())));
    }
    let mut reel = Reel::new(project, job, studio)?;
    let part = Part::beside(&job.to);
    match job.what {
        What::Mp4 { size, quality } => mp4::write(&mut reel, size, quality, count, &part.0, progress)?,
        What::Swf { video } => swf_file::write(&mut reel, video, count, &part.0, progress)?,
        What::Picture { at, size } => picture(&mut reel, at, size, &job.to, &part.0)?,
    }
    engine::file::swap(&part.0, &job.to).map_err(unwritten)
}

fn picture(reel: &mut Reel, at: Tick, size: (u32, u32), to: &Path, part: &Path) -> Result<(), Stopped> {
    let pixels = reel.draw(&reel.picture(at), size)?;
    let jpg = to.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"));
    let bytes = if jpg { jpeg(&pixels, size, 95) } else { png(&pixels, size) }.map_err(failed)?;
    std::fs::write(part, bytes).map_err(unwritten)
}

fn png(rgba: &[u8], (w, h): (u32, u32)) -> image::ImageResult<Vec<u8>> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(rgba, w, h, image::ExtendedColorType::Rgba8)?;
    Ok(out)
}

/// Leaves out how see-through anything is.
fn jpeg(rgba: &[u8], (w, h): (u32, u32), quality: u8) -> image::ImageResult<Vec<u8>> {
    let rgb: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode(&rgb, w, h, image::ExtendedColorType::Rgb8)?;
    Ok(out)
}

/// The unfinished file, which is deleted unless it gets renamed.
struct Part(PathBuf);

impl Part {
    fn beside(to: &Path) -> Part {
        Part(to.with_added_extension("part"))
    }
}
impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The project as an export sees it: without its guide layers, and with the hidden ones back if
/// they're wanted.
pub fn finished(project: &Project, hidden: bool) -> Project {
    let mut p = project.clone();
    let hides = |l: &Layer| l.guide || (l.hidden && !hidden);
    let settle = |t: &mut Arc<Timeline>| {
        if t.layers.iter().all(|l| l.hidden == hides(l)) {
            return;
        }
        for l in &mut Arc::make_mut(t).layers {
            let hide = hides(l);
            if l.hidden != hide {
                Arc::make_mut(l).hidden = hide;
            }
        }
    };
    settle(&mut p.main);
    for s in &mut p.scenes {
        if s.timeline.layers.iter().any(|l| l.hidden != hides(l)) {
            settle(&mut Arc::make_mut(s).timeline);
        }
    }
    p
}

/// Every timeline that can be seen or heard from one of them, that one included. Each is looked at
/// once, however often it's used.
fn for_each_timeline(project: &Project, which: Option<Id>, f: &mut dyn FnMut(&Timeline)) {
    let (mut open, mut seen) = (vec![which], HashSet::new());
    while let Some(which) = open.pop() {
        let Some(timeline) = project.timeline(which).filter(|_| seen.insert(which)) else { continue };
        f(timeline);
        open.extend(shown(timeline).filter_map(Item::instance).map(|i| Some(i.scene)));
    }
}

/// What's on the layers that aren't hidden.
fn shown(timeline: &Timeline) -> impl Iterator<Item = &Item> {
    timeline.layers.iter().filter(|l| !l.hidden).flat_map(|l| &l.items)
}

/// The media those timelines use.
fn media_in(project: &Project, which: Option<Id>) -> HashSet<Id> {
    let mut all = HashSet::new();
    for_each_timeline(project, which, &mut |t| {
        for item in shown(t) {
            all.extend(item.clip().map(|c| c.media));
            all.extend(item.cels().iter().filter_map(|c| c.drawing.still()).map(|s| s.media));
        }
    });
    all
}
