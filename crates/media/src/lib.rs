//! Media files: reading their pictures and sounds, mixing and playing audio, and recording.
//!
//! Everything slow happens on threads of its own. The interface asks for what it wants to show
//! and gets whatever is ready.

pub mod frames;
pub mod mic;
pub mod mixer;
pub mod speaker;
pub mod wave;

use engine::{Id, Media, MediaKind, Rate, Tick};
use filmcraft_media::reader::{FileReader, open_reader};
pub use filmcraft_media::SharedSource;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once, PoisonError};

/// Called from another thread when something that was asked for is ready.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// How much memory the decoder may use for pictures it's holding on to.
const DECODER_MEMORY: usize = 256 << 20;

pub const VIDEO: &[&str] = filmcraft_media::VIDEO_EXTENSIONS;
pub const AUDIO: &[&str] = filmcraft_media::AUDIO_EXTENSIONS;
pub const IMAGES: &[&str] = filmcraft_media::STILL_EXTENSIONS;

/// Whether a file looks like something that can be imported, going by its name.
pub fn is_media(path: &Path) -> bool {
    filmcraft_media::is_importable(path)
}

/// Takes a lock even if another thread crashed while holding it.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Opens a file. Can take a while: some kinds of audio are decoded whole.
pub fn open(path: &Path) -> Result<SharedSource, String> {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        filmcraft_platform::register();
        filmcraft_codecs::set_frame_budget(DECODER_MEMORY);
    });
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let reader = FileReader::open(path).map_err(|_| "It isn't there, or it can't be read.".to_owned())?;
    let opened = std::panic::catch_unwind(|| open_reader(&name, Arc::new(reader), &filmcraft_codecs::reader_openers(), &filmcraft_codecs::openers()));
    match opened {
        Ok(Ok(source)) => Ok(source),
        Ok(Err(filmcraft_media::MediaError::Unsupported(_))) => Err("It isn't a kind of file that can be used.".into()),
        Ok(Err(e)) => Err(format!("It can't be read. ({e})")),
        Err(_) => Err("It's damaged.".into()),
    }
}

/// What the project needs to know about a file.
pub fn describe(path: &Path, source: &SharedSource) -> Result<Media, String> {
    let info = source.info();
    let sounds = info.audio_streams.len();
    let kind = match (&info.video, info.kind) {
        (None, _) if sounds > 0 => MediaKind::Audio,
        (None, _) => return Err("There's nothing in it to see or hear.".into()),
        (Some(_), filmcraft_media::MediaKind::Still) => MediaKind::Image,
        (Some(_), _) => MediaKind::Video,
    };
    let mut size = (0, 0);
    let mut rate = None;
    if let Some(v) = &info.video {
        // Some videos have pixels that aren't square.
        let (num, den) = (u64::from(v.par.0.max(1)), u64::from(v.par.1.max(1)));
        size = ((u64::from(v.width) * num / den).clamp(1, 32_768) as u32, v.height.max(1));
        if kind == MediaKind::Video {
            rate = nearest_rate(v.frame_rate.as_f64());
        }
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let len = if kind == MediaKind::Image { Tick::ZERO } else { Tick(info.duration.0.max(0)) };
    Ok(Media { id: Id::new(), name, path: path.to_owned(), kind, len, size, rate, sounds })
}

/// Files often give a rate worked out from uneven timing, such as 29.98. This settles on the
/// usual rate it's closest to, if one is close.
fn nearest_rate(fps: f64) -> Option<Rate> {
    if !fps.is_finite() || fps <= 0.0 {
        return None;
    }
    let near = Rate::COMMON.into_iter().map(|r| (r, (r.fps() - fps).abs() / fps)).min_by(|a, b| a.1.total_cmp(&b.1));
    match near {
        Some((r, off)) if off < 0.0008 => Some(r),
        _ => Rate::new((fps.clamp(1.0, 240.0) * 1000.0).round() as u32, 1000),
    }
}

#[derive(Clone)]
pub enum State {
    Opening,
    Ready(SharedSource),
    /// Why it can't be used, in words for the user.
    Missing(String),
}

struct Entry {
    path: PathBuf,
    state: State,
}

/// How many files are opened at the same time. A long project can have thousands, and computers
/// only let a program have so many open at once: often 256 on a Mac.
const OPENERS: usize = 8;

/// A file that's waiting to be opened, and the project's folder.
struct Job {
    id: Id,
    path: PathBuf,
    folder: Option<PathBuf>,
}

#[derive(Default)]
struct Files {
    entries: HashMap<Id, Entry>,
    waiting: VecDeque<Job>,
    /// How many threads are opening files.
    openers: usize,
}

/// The files a project refers to, opened in the background.
#[derive(Clone)]
pub struct Pool {
    files: Arc<(Mutex<Files>, Condvar)>,
    wake: Wake,
}

/// Where a file is now. One that has moved along with the project's folder, maybe to another
/// computer, is looked for next to the project and in the folders beside it.
pub fn find(path: &Path, folder: Option<&Path>) -> PathBuf {
    if path.exists() {
        return path.to_owned();
    }
    let Some(folder) = folder else { return path.to_owned() };
    // The path may come from another kind of computer, so its parts are split up by hand.
    let text = path.to_string_lossy();
    let parts: Vec<&str> = text.split(['/', '\\']).filter(|p| !p.is_empty() && *p != "." && *p != ".." && !p.ends_with(':')).collect();
    // As many of its folders as still match, so the closest match wins.
    (0..parts.len()).map(|n| parts[n..].iter().fold(folder.to_owned(), |at, p| at.join(p))).find(|p| p.is_file()).unwrap_or_else(|| path.to_owned())
}

impl Pool {
    pub fn new(wake: Wake) -> Pool {
        Pool { files: Arc::default(), wake }
    }

    /// Opens whatever a project needs that isn't open yet, from wherever [`find`] says it is.
    pub fn sync(&self, media: &[Arc<Media>], project: Option<&Path>) {
        let mut files = lock(&self.files.0);
        for m in media {
            if files.entries.get(&m.id).is_some_and(|e| e.path == m.path) {
                continue;
            }
            files.entries.insert(m.id, Entry { path: m.path.clone(), state: State::Opening });
            files.waiting.push_back(Job { id: m.id, path: m.path.clone(), folder: project.and_then(Path::parent).map(Path::to_owned) });
            if files.openers < OPENERS {
                files.openers += 1;
                let me = self.clone();
                std::thread::spawn(move || me.open_waiting());
            }
        }
    }

    /// Opens files until none are waiting.
    fn open_waiting(&self) {
        loop {
            let mut files = lock(&self.files.0);
            let Some(job) = files.waiting.pop_front() else {
                files.openers -= 1;
                return;
            };
            // It may have been removed, or be somewhere else by now.
            let wanted = files.entries.get(&job.id).is_some_and(|e| e.path == job.path);
            drop(files);
            if wanted {
                let state = open(&find(&job.path, job.folder.as_deref())).map_or_else(State::Missing, State::Ready);
                self.settle(job.id, &job.path, state);
            }
        }
    }

    /// Closes everything, for when another project is opened.
    pub fn clear(&self) {
        let mut files = lock(&self.files.0);
        files.entries.clear();
        files.waiting.clear();
    }

    /// Adds a file that's already open.
    pub fn add(&self, media: &Media, source: SharedSource) {
        lock(&self.files.0).entries.insert(media.id, Entry { path: media.path.clone(), state: State::Ready(source) });
        self.files.1.notify_all();
    }

    pub fn forget(&self, id: Id) {
        lock(&self.files.0).entries.remove(&id);
    }

    fn settle(&self, id: Id, path: &Path, state: State) {
        if let Some(e) = lock(&self.files.0).entries.get_mut(&id).filter(|e| e.path == path) {
            e.state = state;
        }
        self.files.1.notify_all();
        (self.wake)();
    }

    pub fn state(&self, id: Id) -> State {
        lock(&self.files.0).entries.get(&id).map_or_else(|| State::Missing("It hasn't been opened.".into()), |e| e.state.clone())
    }
    pub fn source(&self, id: Id) -> Option<SharedSource> {
        match self.state(id) {
            State::Ready(s) => Some(s),
            _ => None,
        }
    }
    /// The same, but waits for a file that's still opening.
    pub fn wait_for(&self, id: Id) -> Option<SharedSource> {
        let mut files = lock(&self.files.0);
        loop {
            match files.entries.get(&id).map(|e| &e.state) {
                Some(State::Opening) => files = self.files.1.wait(files).unwrap_or_else(PoisonError::into_inner),
                Some(State::Ready(s)) => return Some(s.clone()),
                _ => return None,
            }
        }
    }
}
