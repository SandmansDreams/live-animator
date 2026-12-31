//! Draws a stroke with every brush in a file, to see how they came over:
//! `cargo run --release -p brushes --example sheet -- "Some brushes.abr" sheet.png`

use brushes::{Library, read, sample_stroke, store};

fn main() -> Result<(), String> {
    let mut given = std::env::args().skip(1);
    let (Some(from), Some(to)) = (given.next(), given.next()) else { return Err("Which brushes, and which picture to make?".into()) };
    let found = read(from.as_ref())?;
    let dir = tempfile::tempdir().map_err(|why| why.to_string())?;
    let (mut library, _) = Library::open(dir.path());
    let brushes = store(dir.path(), found.brushes)?;
    library.add(brushes.clone())?;
    let size = (530, 162);
    let mut sheet = Vec::new();
    for b in &brushes {
        let set: Vec<String> = b.values().map(|(k, v)| format!("{}={}", k.trim_start_matches("pixels."), serde_json::json!(v))).collect();
        println!("{} / {}: {}", b.set, b.name, set.join(", "));
        let tip = library.tip(&b.id, &b.how);
        sheet.extend(sample_stroke(tip, size));
    }
    found.notes.iter().for_each(|n| println!("{n}"));
    image::save_buffer(to, &sheet, size.0, size.1 * brushes.len() as u32, image::ExtendedColorType::L8).map_err(|why| why.to_string())
}
