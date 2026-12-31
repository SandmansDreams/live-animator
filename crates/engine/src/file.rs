//! Project files. A project file is an SQLite database: the project's structure as text in one
//! row, and each drawing in a row of its own. The pixels of a painted drawing are in rows of their own
//! too, so drawings can share them.

use crate::pixels::{Pixels, Tile};
use crate::project::{Art, Drawing, Id, Project};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const EXTENSION: &str = "live";
/// Marks an SQLite file as ours ("Live").
const OURS: i32 = 0x4C69_7665;
/// Goes up whenever the format changes. [`upgrade`] brings older files up to date.
const VERSION: i32 = 15;

#[derive(Debug)]
pub enum Error {
    NotOurs,
    TooNew,
    Damaged(String),
    Disk(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotOurs => write!(f, "This isn't a Live Animator project."),
            Error::TooNew => write!(f, "This project was made with a newer version of Live Animator."),
            Error::Damaged(why) => write!(f, "This project is damaged and can't be opened. ({why})"),
            Error::Disk(why) => write!(f, "{why}"),
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Error {
        match e.sqlite_error_code() {
            Some(rusqlite::ErrorCode::NotADatabase) => Error::NotOurs,
            Some(rusqlite::ErrorCode::DatabaseCorrupt) => Error::Damaged(e.to_string()),
            _ => Error::Disk(e.to_string()),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Error {
        Error::Disk(e.to_string())
    }
}

/// A database holding one project, open for writing.
pub(crate) struct Store {
    pub(crate) db: Connection,
    /// Drawings already in the file, with the tiles they're made of. They never change, so they're
    /// only written once.
    written: HashMap<Id, Box<[Id]>>,
    /// How many of those drawings use each tile. The ones nobody uses anymore are taken out.
    tiles: HashMap<Id, usize>,
    /// Nothing is in the file yet, not even its tables.
    empty: bool,
}

impl Store {
    pub(crate) fn create(path: &Path) -> Result<Store, Error> {
        Ok(Store { db: Connection::open(path)?, written: HashMap::new(), tiles: HashMap::new(), empty: true })
    }

    /// Writes a project, and whatever `also` adds. All of it goes in at once: if anything stops it
    /// partway, a crash included, the file stays as it was. It's quicker too, because every
    /// separate step would wait for the disk.
    pub(crate) fn write(&mut self, project: &Project, also: impl FnOnce(&Transaction) -> rusqlite::Result<()>) -> Result<(), Error> {
        let tx = self.db.transaction()?;
        if self.empty {
            tx.pragma_update(None, "application_id", OURS)?;
            tx.pragma_update(None, "user_version", VERSION)?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS project (id INTEGER PRIMARY KEY CHECK (id = 1), body TEXT NOT NULL);
                 CREATE TABLE IF NOT EXISTS drawing (id INTEGER PRIMARY KEY, body TEXT NOT NULL);
                 CREATE TABLE IF NOT EXISTS tile (id INTEGER PRIMARY KEY, body BLOB NOT NULL);",
            )?;
        }
        also(&tx)?;
        let mut used = HashSet::new();
        let mut added: Vec<(Id, Box<[Id]>)> = Vec::new();
        // How many drawings use each tile, for the ones where that has changed.
        let mut counts: HashMap<Id, usize> = HashMap::new();
        for d in project.drawings() {
            if used.insert(d.id) && !self.written.contains_key(&d.id) {
                tx.execute("INSERT OR REPLACE INTO drawing (id, body) VALUES (?1, ?2)", params![d.id.0, text(&d.art)?])?;
                let mut tiles = Vec::new();
                for (_, t) in d.pixels().into_iter().flat_map(Pixels::tiles) {
                    let count = counts.entry(t.id).or_insert_with(|| self.tiles.get(&t.id).copied().unwrap_or(0));
                    if *count == 0 {
                        tx.prepare_cached("INSERT OR REPLACE INTO tile (id, body) VALUES (?1, ?2)")?.execute(params![t.id.0, t.bytes])?;
                    }
                    *count += 1;
                    tiles.push(t.id);
                }
                added.push((d.id, tiles.into()));
            }
        }
        let gone: Vec<Id> = self.written.keys().filter(|id| !used.contains(id)).copied().collect();
        for id in &gone {
            tx.execute("DELETE FROM drawing WHERE id = ?1", [id.0])?;
            for t in self.written.get(id).into_iter().flatten() {
                let count = counts.entry(*t).or_insert_with(|| self.tiles.get(t).copied().unwrap_or(0));
                *count = count.saturating_sub(1);
            }
        }
        for (id, _) in counts.iter().filter(|(_, n)| **n == 0) {
            tx.prepare_cached("DELETE FROM tile WHERE id = ?1")?.execute([id.0])?;
        }
        tx.execute("INSERT OR REPLACE INTO project (id, body) VALUES (1, ?1)", [text(project)?])?;
        tx.commit()?;
        self.empty = false;
        self.written.extend(added);
        for id in gone {
            self.written.remove(&id);
        }
        for (id, n) in counts {
            if n == 0 { self.tiles.remove(&id) } else { self.tiles.insert(id, n) };
        }
        Ok(())
    }
}

fn text(v: &impl serde::Serialize) -> Result<String, Error> {
    serde_json::to_string(v).map_err(|e| Error::Disk(e.to_string()))
}

pub(crate) fn read(db: &Connection) -> Result<Project, Error> {
    let ours: i32 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    let version: i32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if ours != OURS {
        return Err(Error::NotOurs);
    }
    if version > VERSION {
        return Err(Error::TooNew);
    }
    let damaged = |e: serde_json::Error| Error::Damaged(e.to_string());
    let body: Option<String> = db.query_row("SELECT body FROM project WHERE id = 1", [], |r| r.get(0)).optional()?;
    let body = body.ok_or_else(|| Error::Damaged("it's empty".into()))?;
    let body = upgrade(version, serde_json::from_str(&body).map_err(damaged)?);
    let mut project: Project = serde_json::from_value(body).map_err(damaged)?;

    let mut tiles: HashMap<Id, Arc<Tile>> = HashMap::new();
    // From before there were pixels, there's no table for them.
    if version >= 13 {
        let mut rows = db.prepare("SELECT id, body FROM tile")?;
        for row in rows.query_map([], |r| Ok((Id(r.get(0)?), r.get::<_, Vec<u8>>(1)?)))? {
            let (id, body) = row?;
            let tile = Tile::read(id, body).ok_or_else(|| Error::Damaged("some pixels can't be read".into()))?;
            tiles.insert(id, Arc::new(tile));
        }
    }
    let mut drawings: HashMap<Id, Arc<Drawing>> = HashMap::new();
    let mut rows = db.prepare("SELECT id, body FROM drawing")?;
    for row in rows.query_map([], |r| Ok((Id(r.get(0)?), r.get::<_, String>(1)?)))? {
        let (id, body) = row?;
        let mut art: Art = serde_json::from_str(&body).map_err(damaged)?;
        if let Art::Pixels(p) = &mut art {
            for t in p.tiles.values_mut() {
                *t = tiles.get(&t.id).cloned().ok_or_else(|| Error::Damaged("some pixels are missing".into()))?;
            }
        }
        drawings.insert(id, Arc::new(Drawing { id, art }));
    }
    for d in project.drawings_mut() {
        *d = drawings.get(&d.id).cloned().ok_or_else(|| Error::Damaged("a drawing is missing".into()))?;
    }
    // A scene inside itself would never finish drawing.
    for s in &project.scenes {
        let inside = s.timeline.layers.iter().flat_map(|l| &l.items).filter_map(|i| i.instance());
        for i in inside {
            if project.is_inside(s.id, i.scene) {
                return Err(Error::Damaged(format!("{} contains itself", s.name)));
            }
        }
    }
    Ok(project)
}

/// Brings an older project's structure up to date, one version at a time.
///
/// Version 2 added scenes, instances, the palette and lines. A version 1 project has none, so it
/// only needs a palette to start with. Version 3 added media, clips and links, which older
/// projects just don't have. Version 4 added effects and titles, version 5 skew,
/// version 6 the speed of scenes, version 7 guide layers and names for groups, version 8 bent paths,
/// version 9 gradients, version 10 tints, version 11 shape groups and point groups, version 12 masks,
/// version 13 pixels, version 14 blend modes, and version 15 shadows, colored glows,
/// bevels and locked layers: the same.
fn upgrade(from: i32, mut body: serde_json::Value) -> serde_json::Value {
    if from < 2
        && let (Some(project), Ok(palette)) = (body.as_object_mut(), serde_json::to_value(crate::palette::starters()))
    {
        project.insert("palette".into(), palette);
    }
    body
}

pub fn open(path: &Path) -> Result<Project, Error> {
    if !path.is_file() {
        return Err(Error::Disk(format!("{} isn't there any more.", path.display())));
    }
    read(&Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?)
}

/// Writes a complete new file next to the old one, then swaps them. If anything goes wrong
/// partway, the old file is untouched.
pub fn save(project: &Project, path: &Path) -> Result<(), Error> {
    let part = beside(path);
    let result = write_whole(project, &part).and_then(|()| Ok(swap(&part, path)?));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// Puts a finished file in place of another. On Windows a virus scanner often holds on to a new
/// file for a moment, so this tries a few times.
pub fn swap(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = if cfg!(windows) { 20 } else { 1 };
    loop {
        tries -= 1;
        match std::fs::rename(from, to) {
            Err(e) if tries > 0 && e.kind() == std::io::ErrorKind::PermissionDenied => std::thread::sleep(std::time::Duration::from_millis(50)),
            done => return done,
        }
    }
}

fn beside(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.{:08x}.part", fastrand::u32(..)))
}

fn write_whole(project: &Project, part: &Path) -> Result<(), Error> {
    let mut store = Store::create(part)?;
    store.write(project, |_| Ok(()))?;
    store.db.close().map_err(|(_, e)| Error::from(e))?;
    // Windows only lets go of what it's holding back for a file that's open for writing.
    std::fs::OpenOptions::new().write(true).open(part)?.sync_all()?;
    Ok(())
}
