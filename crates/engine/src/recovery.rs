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
/// The most work a crash can lose, on top of the time one write takes.
const EVERY: Duration = Duration::from_millis(500);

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
    loop {
        // Sleep until there's a message or, with something waiting, until it's time to write.
        let message = match &waiting {
            Some(_) => receive.recv_timeout(next_write.saturating_duration_since(Instant::now())),
            None => receive.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match message {
            // Only the newest matters.
            Ok(Message::Changed(snapshot)) => {
                waiting = Some(snapshot);
                continue;
            }
            Ok(Message::Saved) => {
                (store, waiting) = (None, None);
                remove(&path);
                continue;
            }
            Ok(Message::Settle(done)) => {
                let result = waiting.as_ref().map_or(Ok(()), |snapshot| write(&mut store, dir, &path, snapshot));
                if result.is_ok() {
                    waiting = None;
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
        let Some(snapshot) = &waiting else { continue };
        match write(&mut store, dir, &path, snapshot) {
            Ok(()) => {
                waiting = None;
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
}

fn write(store: &mut Option<Store>, dir: &Path, path: &Path, (project, saved_at): &Snapshot) -> Result<(), Error> {
    if store.is_none() {
        std::fs::create_dir_all(dir)?;
        let s = Store::create(path)?;
        // The lock tells other windows that this project is open, not left over from a crash.
        // The system drops it when the app dies, however that happens.
        s.db.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        s.db.pragma_update(None, "synchronous", "FULL")?;
        s.db.execute_batch("CREATE TABLE IF NOT EXISTS origin (id INTEGER PRIMARY KEY CHECK (id = 1), path TEXT);")?;
        *store = Some(s);
    }
    let Some(s) = store else { return Ok(()) };
    let saved_at = saved_at.as_ref().map(|p| p.to_string_lossy().into_owned());
    s.db.execute("INSERT OR REPLACE INTO origin (id, path) VALUES (1, ?1)", params![saved_at])?;
    s.write(project)
}

fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(format!("{}-journal", path.display()));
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

/// Everything left behind by crashes, newest first. Projects open in another window are skipped.
pub fn find(dir: &Path) -> Vec<Found> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<Found> = entries
        .filter_map(|e| {
            let file = e.ok()?.path();
            if file.extension()? != EXTENSION {
                return None;
            }
            let path: Option<String> = connect(&file).ok()?.query_row("SELECT path FROM origin WHERE id = 1", [], |r| r.get(0)).ok()?;
            let when = file.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            Some(Found { file, path: path.map(PathBuf::from), when })
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.when));
    found
}
