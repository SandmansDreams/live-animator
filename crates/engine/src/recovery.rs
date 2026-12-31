//! Autosave and crash recovery.
//!
//! While a project is open, a thread of its own copies every change into a recovery file. It
//! doesn't wait for the window, so work is safe even if the interface freezes. The file is
//! deleted when the project is closed properly, so any left behind came from a crash.

use crate::file::{self, Error, Store};
use crate::project::Project;
use rusqlite::{Connection, OpenFlags, params};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

const EXTENSION: &str = "recovery";
/// The most work a crash or a force quit can lose, on top of the time one write takes. What's
/// written is safe from those at once, because the system has it, however slow the disk is.
const EVERY: Duration = Duration::from_millis(500);
/// The same for a power cut, which only what has reached the disk survives. Waiting for that can
/// take a slow disk so long that the next writes would be late, so it's done less often.
const FLUSH_EVERY: Duration = Duration::from_secs(5);
/// How often a window with unsaved work shows that it's still alive, in a file next to it.
const ALIVE_EVERY: Duration = Duration::from_secs(2);
/// Work whose window has been quiet for this long is offered, even if it's locked. An app that was
/// force quit while the graphics driver was stuck can hold on to its files until a restart.
pub const QUIET: Duration = Duration::from_secs(8);

/// A project, and where it was last saved.
pub type Snapshot = (Arc<Project>, Option<PathBuf>);

enum Message {
    Changed(Snapshot),
    Saved,
    /// Answer once everything before this has been written.
    Settle(Sender<()>),
    Finish,
}

/// Keeps a recovery file up to date for one open project.
pub struct Autosave {
    send: Option<Sender<Message>>,
    thread: Option<JoinHandle<()>>,
    problem: Arc<Mutex<Option<String>>>,
}

impl Autosave {
    pub fn start(dir: &Path) -> Autosave {
        let (send, receive) = channel();
        let problem = Arc::new(Mutex::new(None));
        let (dir, shared) = (dir.to_owned(), problem.clone());
        let thread = std::thread::Builder::new().name("autosave".into()).spawn(move || run(&dir, &receive, &shared));
        let thread = match thread {
            Ok(t) => Some(t),
            Err(e) => {
                set(&problem, Some(e.to_string()));
                None
            }
        };
        Autosave { send: Some(send), thread, problem }
    }

    /// Call after every change. Returns at once.
    pub fn changed(&self, project: Arc<Project>, path: Option<PathBuf>) {
        self.tell(Message::Changed((project, path)));
    }

    /// The project is safe in its own file, so there's nothing to recover until it changes.
    pub fn saved(&self) {
        self.tell(Message::Saved);
    }

    /// Waits until the last change is written. `false` if that didn't happen in time.
    pub fn settle(&self, most: Duration) -> bool {
        let (send, done) = channel();
        self.tell(Message::Settle(send));
        done.recv_timeout(most).is_ok()
    }

    fn tell(&self, message: Message) {
        if let Some(send) = &self.send {
            let _ = send.send(message);
        }
    }

    /// Why autosave isn't working, if it isn't.
    pub fn problem(&self) -> Option<String> {
        self.problem.lock().ok()?.clone()
    }

    /// The project was closed on purpose, so its recovery file can go.
    pub fn finish(self) {
        self.tell(Message::Finish);
    }
}

/// Without [`Autosave::finish`], the last change is written and the file is kept: the app is
/// going down some other way, such as an error of our own or the computer shutting down.
impl Drop for Autosave {
    fn drop(&mut self) {
        self.send = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn set(problem: &Mutex<Option<String>>, to: Option<String>) {
    if let Ok(mut p) = problem.lock() {
        *p = to;
    }
}

fn run(dir: &Path, receive: &Receiver<Message>, problem: &Mutex<Option<String>>) {
    let path = dir.join(format!("{:016x}.{EXTENSION}", fastrand::u64(..)));
    let mut store: Option<Store> = None;
    let mut waiting: Option<Snapshot> = None;
    let mut next_write = Instant::now();
    // When what's written has to be on the disk, if it isn't yet.
    let mut flush: Option<Instant> = None;
    let mut alive = Instant::now();
    // What's in the file, in case that has to be made again.
    let mut written: Option<Snapshot> = None;
    loop {
        if store.is_some() && Instant::now() >= alive {
            if !path.exists() {
                // Another window took it for left over, which can happen when the computer wakes up.
                store = None;
                waiting = waiting.or(written.take());
                continue;
            }
            // Not in the recovery file itself: opening and closing that would drop its lock.
            let _ = std::fs::write(beside(&path, ALIVE), []);
            alive = Instant::now() + ALIVE_EVERY;
        }
        // Sleep until there's a message, or it's time to write what's waiting, to flush, or to show
        // that it's alive.
        let next = store.as_ref().map(|_| alive);
        let message = match waiting.as_ref().map(|_| next_write).into_iter().chain(flush).chain(next).min() {
            Some(when) => receive.recv_timeout(when.saturating_duration_since(Instant::now())),
            None => receive.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match message {
            // Only the newest matters.
            Ok(Message::Changed(snapshot)) => {
                waiting = Some(snapshot);
                continue;
            }
            Ok(Message::Saved) => {
                (store, waiting, written, flush) = (None, None, None, None);
                remove(&path);
                continue;
            }
            Ok(Message::Settle(done)) => {
                let result = waiting.as_ref().map_or(Ok(()), |snapshot| write(&mut store, dir, &path, snapshot));
                if result.is_ok() {
                    if waiting.is_some() {
                        written = waiting.take();
                        flush.get_or_insert(Instant::now() + FLUSH_EVERY);
                    }
                    let _ = done.send(());
                }
                continue;
            }
            Ok(Message::Finish) => {
                drop(store);
                remove(&path);
                return;
            }
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(snapshot) = &waiting {
                    let _ = write(&mut store, dir, &path, snapshot);
                }
                return;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        if let Some(snapshot) = waiting.as_ref().filter(|_| now >= next_write) {
            match write(&mut store, dir, &path, snapshot) {
                Ok(()) => {
                    written = waiting.take();
                    flush.get_or_insert(now + FLUSH_EVERY);
                    set(problem, None);
                }
                // It's still waiting, so this tries again shortly.
                Err(e) => {
                    store = None;
                    set(problem, Some(e.to_string()));
                }
            }
            next_write = Instant::now() + EVERY;
        }
        if flush.is_some_and(|when| now >= when) {
            // If it doesn't work, the next one gets another go at the same things.
            let done = store.as_ref().map_or(Ok(()), |s| flush_log(&s.db));
            flush = done.is_err().then(|| Instant::now() + FLUSH_EVERY);
        }
    }
}

/// Puts everything written so far on the disk, and moves it from the log into the file.
fn flush_log(db: &Connection) -> rusqlite::Result<()> {
    // In the order that leaves the file whole if the power goes partway.
    db.pragma_update(None, "synchronous", "NORMAL")?;
    db.query_row("PRAGMA wal_checkpoint", [], |_| Ok(()))
}

fn write(store: &mut Option<Store>, dir: &Path, path: &Path, (project, saved_at): &Snapshot) -> Result<(), Error> {
    if store.is_none() {
        std::fs::create_dir_all(dir)?;
        let s = Store::create(path)?;
        // The lock tells other windows that this project is open, not left over from a crash.
        // The system drops it when the app dies, however that happens.
        s.db.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        // Changes go on the end of a log beside the file, which only has to wait for the disk when
        // `flush_log` moves it into the file.
        s.db.pragma_update(None, "synchronous", "OFF")?;
        s.db.pragma_update(None, "journal_mode", "WAL")?;
        s.db.pragma_update(None, "wal_autocheckpoint", 0)?;
        *store = Some(s);
    }
    let Some(s) = store else { return Ok(()) };
    let saved_at = saved_at.as_ref().map(|p| p.to_string_lossy().into_owned());
    s.write(project, |tx| {
        tx.execute_batch("CREATE TABLE IF NOT EXISTS origin (id INTEGER PRIMARY KEY CHECK (id = 1), path TEXT);")?;
        tx.execute("INSERT OR REPLACE INTO origin (id, path) VALUES (1, ?1)", params![saved_at]).map(|_| ())
    })
}

const ALIVE: &str = "-alive";

fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

fn remove(path: &Path) {
    // The log goes first. Without its file it would be left behind for good.
    for end in ["-wal", "-shm", "-journal", ALIVE, ""] {
        let _ = std::fs::remove_file(beside(path, end));
    }
}

/// When a recovery file was last touched by its window.
fn touched(file: &Path) -> SystemTime {
    let when = |end| beside(file, end).metadata().and_then(|m| m.modified()).ok();
    ["", "-wal", ALIVE].into_iter().filter_map(when).max().unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Copies work out of a locked file that nobody has touched for a while, and returns the copy. The
/// original only goes once the copy is known to be good.
fn take_over(file: &Path) -> Option<PathBuf> {
    // A time in the future means the clock has changed, and says nothing.
    if touched(file).elapsed().ok()? < QUIET {
        return None;
    }
    let copy = file.with_file_name(format!("{:016x}.{EXTENSION}", fastrand::u64(..)));
    let copied = ["", "-wal"].into_iter().filter(|end| beside(file, end).exists()).try_for_each(|end| std::fs::copy(beside(file, end), beside(&copy, end)).map(|_| ()));
    let good = copied.is_ok() && connect(&copy).and_then(|db| file::read(&db)).is_ok();
    remove(if good { file } else { &copy });
    good.then_some(copy)
}

/// Work left behind by a crash.
#[derive(Clone, Debug)]
pub struct Found {
    file: PathBuf,
    /// Where the project was last saved, if it ever was.
    pub path: Option<PathBuf>,
    pub when: SystemTime,
}

impl Found {
    pub fn name(&self) -> String {
        let stem = self.path.as_ref().and_then(|p| p.file_stem());
        stem.map_or_else(|| "Untitled".into(), |n| n.to_string_lossy().into_owned())
    }
    pub fn open(&self) -> Result<Project, Error> {
        file::read(&connect(&self.file)?)
    }
    pub fn discard(self) {
        remove(&self.file);
    }
}

fn connect(file: &Path) -> Result<Connection, Error> {
    // Not read-only: SQLite may first need to undo a write the crash cut short.
    let db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    db.busy_timeout(Duration::ZERO)?;
    Ok(db)
}

fn is_locked(e: &rusqlite::Error) -> bool {
    matches!(e.sqlite_error_code(), Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked))
}

/// Everything left behind by crashes, newest first. Projects open in another window are skipped.
pub fn find(dir: &Path) -> Vec<Found> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<Found> = entries
        .filter_map(|e| {
            let mut file = e.ok()?.path();
            if file.extension()? != EXTENSION {
                return None;
            }
            let when = touched(&file);
            let origin = |file: &Path| connect(file).ok().map(|db| db.query_row("SELECT path FROM origin WHERE id = 1", [], |r| r.get::<_, Option<String>>(0)));
            let path = match origin(&file)? {
                Err(why) if is_locked(&why) => {
                    file = take_over(&file)?;
                    origin(&file)?.ok()?
                }
                other => other.ok()?,
            };
            Some(Found { file, path: path.map(PathBuf::from), when })
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.when));
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Color, Paint, Shape};
    use crate::{Command, Editor, Rate};

    /// After a power cut there may be nothing left of the log, only what was flushed.
    #[test]
    fn what_was_flushed_does_not_need_the_log() {
        let dir = std::env::temp_dir().join(format!("live-animator-flush-{:016x}", fastrand::u64(..)));
        let path = dir.join("a.recovery");
        let project = Arc::new(Project::new(Rate::whole(24).unwrap(), (640, 480)));
        let (mut store, copy) = (None, dir.join("copy.recovery"));
        for _ in 0..2 {
            write(&mut store, &dir, &path, &(project.clone(), None)).unwrap();
            flush_log(&store.as_ref().unwrap().db).unwrap();
            std::fs::copy(&path, &copy).unwrap();
            assert!(file::read(&connect(&copy).unwrap()).unwrap() == *project);
        }
        drop(store);
        remove(&path);
        std::fs::remove_file(&copy).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "something was left behind");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A crash partway through is the same: either all of a change is in the file, or none of it.
    /// Half a first write used to leave a recovery file with nothing in it.
    #[test]
    fn a_write_that_stops_partway_leaves_nothing_behind() {
        let dir = std::env::temp_dir().join(format!("live-animator-test-{:x}", fastrand::u64(..)));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("half.recovery");
        // No room for artwork, so writing a drawing fails.
        Connection::open(&path).unwrap().execute_batch("CREATE TABLE drawing (id INTEGER PRIMARY KEY)").unwrap();
        let mut e = Editor::new(Project::new(Rate::whole(24).unwrap(), (100, 100)));
        let layer = e.project().main.layers[0].id;
        let shape = Shape::fill(geom::Path::rect(0.0, 0.0, 9.0, 9.0), Paint::Color(Color::WHITE));
        e.run(&Command::Draw { layer, frame: 0, hold: 1, shapes: vec![shape] }).unwrap();
        let snapshot = (e.project().clone(), Some("/somewhere/My Cartoon.live".into()));
        assert!(write(&mut None, &dir, &path, &snapshot).is_err());
        assert!(find(&dir).is_empty(), "offered a project that was never written");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
