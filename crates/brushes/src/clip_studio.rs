//! Clip Studio Paint's brushes, which it calls sub tools. A file is a database. Nobody has published
//! what's in it, so this is careful: the pictures are found by looking for PNGs, and a setting is only
//! used if it's there and is a number that makes sense. Whatever isn't clear is left as it is for any
//! brush here.

use crate::reading::{How, dark_paints};
use crate::{Found, New};
use engine::Grain;
use engine::settings::*;
use rusqlite::types::Value as Cell;
use rusqlite::{Connection, MAIN_DB};
use std::collections::HashMap;
use std::sync::Arc;

type Row = HashMap<String, Cell>;

/// Settings whose names say what they are, and the most each can sensibly be. All but the size and the
/// angle are percentages.
const SETTINGS: [(&str, &str, f64); 7] = [
    ("BrushSize", PIXEL_SIZE, 5000.0),
    ("Opacity", PIXEL_OPACITY, 100.0),
    ("BrushFlow", PIXEL_FLOW, 100.0),
    ("BrushInterval", PIXEL_SPACING, 1000.0),
    ("BrushThickness", PIXEL_ROUND, 100.0),
    ("BrushRotation", PIXEL_ANGLE, 360.0),
    ("TextureScale2", PIXEL_PAPER_SIZE, 1000.0),
];

/// A picture in the file, and everything that the rest of it could call it.
struct Material {
    called: Vec<String>,
    picture: Arc<Grain>,
}

impl Material {
    /// Without its empty edges, which only paper needs.
    fn as_tip(&self) -> Option<Arc<Grain>> {
        Grain::of(self.picture.size(), self.picture.paint().to_vec())?.trimmed().map(Arc::new)
    }
}

pub fn read(bytes: Vec<u8>, name: &str) -> Result<Found, String> {
    let db = open(bytes).map_err(|why| format!("It isn't a Clip Studio Paint brush, or it's damaged. {why}"))?;
    let mut lost = 0;
    let mut materials = Vec::new();
    for row in rows(&db, "MaterialFile") {
        match row.values().filter_map(blob).filter_map(picture_in).max_by_key(|g| g.size().0 * g.size().1) {
            Some(g) => materials.push(Material { called: row.iter().filter(|(k, _)| *k != "_PW_ID").filter_map(|(_, v)| title(v)).collect(), picture: Arc::new(g) }),
            None => lost += 1,
        }
    }

    // A tool that can be painted with has a name in one list, and its settings in another.
    let nodes = rows(&db, "Node");
    let mut tools: Vec<(String, Row)> = Vec::new();
    for v in rows(&db, "Variant") {
        let id = v.get("VariantID").and_then(whole);
        let node = nodes.iter().find(|n| id.is_some() && n.get("NodeVariantID").and_then(whole) == id);
        if let Some(node) = node {
            let called = node.get("NodeName").and_then(words).filter(|t| !t.trim().is_empty());
            tools.push((called.unwrap_or_else(|| name.to_owned()), v));
        }
    }

    let mut found = Found::default();
    for (title, row) in &tools {
        let mut how = How::default();
        for (column, key, most) in SETTINGS {
            if let Some(v) = row.get(column).and_then(number).filter(|v| (0.0..=most).contains(v) && (*v > 0.0 || matches!(key, PIXEL_SPACING | PIXEL_ANGLE))) {
                // Turning goes half way around in either direction.
                how.number(key, if key == PIXEL_ANGLE && v > 180.0 { v - 360.0 } else { v });
            }
        }
        if let Some(hard) = row.get("BrushHardness").and_then(number).filter(|v| (0.0..=100.0).contains(v)) {
            how.number(PIXEL_SOFT, 100.0 - hard);
        }
        let used = |part: &str| {
            let columns = row.iter().filter(|(k, _)| k.contains(part));
            let all: Vec<&Cell> = columns.map(|(_, v)| v).collect();
            materials.iter().filter(move |m| all.iter().any(|v| m.called.iter().any(|name| mentions(v, name)))).collect::<Vec<_>>()
        };
        let paper = used("TextureImage").first().map(|m| m.picture.clone());
        let mut tips = used("PatternImage");
        // With nothing that says which is which, every picture that isn't the paper could be the tip.
        if tips.is_empty() && tools.len() == 1 {
            tips = materials.iter().filter(|m| paper.as_ref().is_none_or(|p| !Arc::ptr_eq(p, &m.picture))).collect();
        }
        if paper.is_some() {
            how.number(PIXEL_PAPER, 60.0);
        }
        if tips.is_empty() {
            found.brushes.push(New { name: title.clone(), set: name.into(), how: how.0, tip: None, paper });
            continue;
        }
        if !how.0.contains_key(PIXEL_SPACING) {
            how.number(PIXEL_SPACING, 10.0);
        }
        if tips.len() > 1 {
            found.notes.push(format!("“{title}” has {} pictures. There's a brush for each, so you can keep the ones you want.", tips.len()));
        }
        for (n, tip) in tips.iter().enumerate() {
            let title = if n == 0 { title.clone() } else { format!("{title} {}", n + 1) };
            found.brushes.push(New { name: title, set: name.into(), how: how.0.clone(), tip: tip.as_tip(), paper: paper.clone() });
        }
    }
    // Only pictures, with nothing around them that could be understood.
    if tools.is_empty() {
        for (n, m) in materials.iter().enumerate() {
            let mut how = How::default();
            how.number(PIXEL_SIZE, 50.0);
            how.number(PIXEL_SPACING, 10.0);
            let title = if n == 0 { name.to_owned() } else { format!("{name} {}", n + 1) };
            found.brushes.push(New { name: title, set: name.into(), how: how.0, tip: m.as_tip(), paper: None });
        }
    }
    if found.brushes.is_empty() {
        return Err("No brushes were found in it.".into());
    }
    found.notes.push("Clip Studio Paint brushes come over with their pictures and basic settings. What the pen changes, sprays and color mixing don't, so set those yourself.".into());
    if lost > 0 {
        found.notes.push(format!("{lost} of the pictures in it couldn't be read."));
    }
    Ok(found)
}

/// Opens it in memory, so the file itself is never touched.
fn open(mut bytes: Vec<u8>) -> Result<Connection, String> {
    // These two say how it was last written. In memory only the older way can be opened, and what's
    // stored is the same.
    if let Some([write, read]) = bytes.get_mut(18..20).and_then(|b| <&mut [u8; 2]>::try_from(b).ok()) {
        (*write, *read) = (1, 1);
    }
    let mut db = Connection::open_in_memory().map_err(|why| why.to_string())?;
    db.deserialize_read_exact(MAIN_DB, bytes.as_slice(), bytes.len(), true).map_err(|why| why.to_string())?;
    db.query_row("select count(*) from sqlite_master", [], |_| Ok(())).map_err(|why| why.to_string())?;
    Ok(db)
}

/// Everything in a table, or nothing if it isn't there. Rows that are damaged are left out.
fn rows(db: &Connection, table: &str) -> Vec<Row> {
    let read = || {
        // The names are read as if they were stored text, because damaged ones would crash `column_names`.
        let mut columns = db.prepare("select name from pragma_table_info(?1)")?;
        let names = columns.query_map([table], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        let mut all = db.prepare(&format!("select * from {table}"))?;
        if all.column_count() != names.len() {
            return Ok(Vec::new());
        }
        let rows = all.query_map([], |r| names.iter().enumerate().map(|(n, name)| Ok((name.clone(), r.get(n)?))).collect::<rusqlite::Result<Row>>())?;
        Ok::<_, rusqlite::Error>(rows.filter_map(Result::ok).collect())
    };
    read().unwrap_or_default()
}

fn blob(v: &Cell) -> Option<&[u8]> {
    if let Cell::Blob(b) = v { Some(b) } else { None }
}
fn words(v: &Cell) -> Option<String> {
    if let Cell::Text(t) = v { Some(t.clone()) } else { None }
}
fn whole(v: &Cell) -> Option<i64> {
    if let Cell::Integer(n) = v { Some(*n).filter(|n| *n != 0) } else { None }
}
fn number(v: &Cell) -> Option<f64> {
    match v {
        Cell::Integer(n) => Some(*n as f64),
        Cell::Real(n) => Some(*n).filter(|n| n.is_finite()),
        _ => None,
    }
}

/// What a material is called, without the folders before it. Short ones could be found by accident.
fn title(v: &Cell) -> Option<String> {
    let all = words(v)?;
    let last = all.rsplit(['/', '\\', ':']).find(|t| !t.is_empty())?;
    (last.chars().count() >= 8).then(|| last.to_owned())
}

/// Whether a setting has a material's name somewhere in it, in any of the ways text is stored.
fn mentions(v: &Cell, name: &str) -> bool {
    let held = match v {
        Cell::Text(t) => t.as_bytes(),
        Cell::Blob(b) => b,
        _ => return false,
    };
    let little: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let big: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    [name.as_bytes(), &little, &big].iter().any(|n| held.windows(n.len()).any(|w| w == *n))
}

/// The biggest PNG inside something else. The smaller ones are previews.
fn picture_in(held: &[u8]) -> Option<Grain> {
    const START: &[u8] = b"\x89PNG\r\n\x1a\n";
    let starts = held.windows(START.len()).enumerate().filter(|(_, w)| *w == START).map(|(n, _)| n);
    let size = |n: &usize| {
        let side = |at: usize| held.get(n + at..n + at + 4).map_or(0, |b| u64::from(u32::from_be_bytes([b[0], b[1], b[2], b[3]])));
        side(16) * side(20)
    };
    let mut all: Vec<usize> = starts.collect();
    all.sort_by_key(size);
    // Reading stops at a PNG's own end, so what comes after it doesn't matter.
    all.into_iter().rev().find_map(|n| dark_paints(&held[n..]).ok().flatten())
}
