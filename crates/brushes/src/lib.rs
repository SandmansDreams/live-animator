//! The pixel brushes someone can choose from. A brush is a handful of settings, and maybe a picture
//! for its tip and one for its paper. They belong to the person and not to a project, because what's
//! painted with them is only pixels.
//!
//! Saved ones are kept in a folder: a list of all of them, and a PNG for each picture. The ones that
//! come with the app are made by `starters` and never saved.

mod clip_studio;
mod photoshop;
mod procreate;
mod reading;
mod starters;
mod zip;

use engine::pixels::Area;
use engine::settings::{self, *};
use engine::{Color, Grain, Ink, Painting, Paper, PixelTip, Pixels};
use geom::brush::Sample;
use geom::{Rect, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The kinds of files that brushes can come from: other apps' brush files, and pictures.
pub const FILES: &[&str] = &["abr", "brushset", "brush", "sut"];
pub const PICTURES: &[&str] = &["png", "jpg", "jpeg"];

/// Where the brushes that come with the app are listed, and the ones someone saves.
pub const STARTERS: &str = "Starter brushes";
pub const MINE: &str = "My brushes";
/// The brush to begin with.
pub const FIRST: &str = "starter:Round";

const LIST: &str = "brushes.json";
/// Pictures kept ready. Big ones take 5 MB each, so not every one that's been used stays.
const READY: usize = 8;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Brush {
    pub id: String,
    pub name: String,
    /// What it's listed under.
    pub set: String,
    /// Its settings, for the keys in `settings::OF_A_BRUSH`. Any that are missing have their defaults.
    #[serde(default)]
    pub how: Values,
    /// The pictures of its tip and paper, by name. Without a tip it's round.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper: Option<String>,
}

impl Brush {
    /// Whether it came with the app, so it can't be changed or deleted.
    pub fn is_starter(&self) -> bool {
        self.id.starts_with(starters::PREFIX)
    }
    /// The value of each of its settings.
    pub fn values(&self) -> impl Iterator<Item = (&'static str, Value)> + '_ {
        OF_A_BRUSH.iter().map(|key| (*key, settings::get(key, &Values::new(), &self.how)))
    }
}

/// A brush that isn't in the library yet, with its pictures.
#[derive(Clone, Debug, PartialEq)]
pub struct New {
    pub name: String,
    pub set: String,
    pub how: Values,
    pub tip: Option<Arc<Grain>>,
    pub paper: Option<Arc<Grain>>,
}

/// The brushes from a file, and what about them doesn't come over.
#[derive(Debug, Default)]
pub struct Found {
    pub brushes: Vec<New>,
    pub notes: Vec<String>,
}

/// Reads the brushes in a file: one from Photoshop, Procreate or Clip Studio Paint, or a picture to use
/// as a tip.
pub fn read(path: &Path) -> Result<Found, String> {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let bytes = std::fs::read(path).map_err(|why| why.to_string())?;
    match path.extension().unwrap_or_default().to_string_lossy().to_lowercase().as_str() {
        "abr" => photoshop::read(&bytes, &name),
        "brushset" | "brush" => procreate::read(&bytes, &name),
        "sut" => clip_studio::read(bytes, &name),
        _ => from_picture(&bytes, &name),
    }
}

fn from_picture(bytes: &[u8], name: &str) -> Result<Found, String> {
    let tip = reading::dark_paints(bytes)?.and_then(Grain::trimmed).ok_or("It's empty. The dark parts of a picture are what paints.")?;
    let how = [(PIXEL_SIZE, 100), (PIXEL_SPACING, 20)].map(|(k, v)| (k.to_owned(), Value::Number(v)));
    Ok(Found { brushes: vec![New { name: name.into(), set: MINE.into(), how: how.into(), tip: Some(Arc::new(tip)), paper: None }], notes: Vec::new() })
}

/// How light a color looks.
fn light([r, g, b]: [f32; 3]) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct List {
    chosen: Option<String>,
    brushes: Vec<Brush>,
}

pub struct Library {
    folder: PathBuf,
    starters: Vec<Brush>,
    list: List,
    ready: Vec<(String, Arc<Grain>)>,
}

impl Library {
    /// Opens the brushes in a folder. The text says what's wrong if the list couldn't be read, and then
    /// it's kept next to the new one.
    pub fn open(folder: &Path) -> (Library, Option<String>) {
        let file = folder.join(LIST);
        let (list, problem) = match std::fs::read(&file).map(|b| serde_json::from_slice(&b)) {
            Ok(Ok(list)) => (list, None),
            Ok(Err(why)) => {
                let kept = folder.join("brushes that couldn't be read.json");
                let moved = std::fs::rename(&file, &kept);
                (List::default(), Some(format!("The list of brushes couldn't be read. {why}. It's kept as {} ({moved:?}).", kept.display())))
            }
            Err(_) => (List::default(), None),
        };
        (Library { folder: folder.to_owned(), starters: starters::all(), list, ready: Vec::new() }, problem)
    }

    /// Every brush, the ones that came with the app first. Each set is all together.
    pub fn all(&self) -> impl Iterator<Item = &Brush> {
        self.starters.iter().chain(&self.list.brushes)
    }
    pub fn find(&self, id: &str) -> Option<&Brush> {
        self.all().find(|b| b.id == id)
    }
    /// The one that was chosen last.
    pub fn chosen(&self) -> &Brush {
        self.list.chosen.as_deref().and_then(|id| self.find(id)).unwrap_or(&self.starters[0])
    }
    pub fn choose(&mut self, id: &str) -> Result<(), String> {
        self.list.chosen = Some(id.to_owned());
        self.save()
    }

    /// A picture of a tip or paper, or nothing if it's gone.
    pub fn picture(&mut self, name: &str) -> Option<Arc<Grain>> {
        if let Some(n) = self.ready.iter().position(|(k, _)| k == name) {
            let had = self.ready.remove(n);
            self.ready.push(had);
        } else {
            let grain = if name.starts_with(starters::PREFIX) { starters::picture(name) } else { open_picture(&self.file(name)) };
            self.ready.push((name.to_owned(), Arc::new(grain?)));
            if self.ready.len() > READY {
                self.ready.remove(0);
            }
        }
        self.ready.last().map(|(_, g)| g.clone())
    }

    /// A brush ready to paint with. `how` is its settings as they are now, which can be different from
    /// the ones that were saved. How it evens out a shaky hand isn't up to the brush.
    pub fn tip(&mut self, id: &str, how: &Values) -> PixelTip {
        let (tip, paper) = self.find(id).map(|b| (b.tip.clone(), b.paper.clone())).unwrap_or_default();
        let none = Values::new();
        let number = |key| settings::number(key, &none, how) as f32;
        let share = |key| number(key) / 100.0;
        let on = |key| settings::is_on(key, &none, how);
        let depth = share(PIXEL_PAPER);
        let paper = if depth > 0.0 { self.picture(paper.as_deref().unwrap_or(starters::PAPER)) } else { None };
        PixelTip {
            size: number(PIXEL_SIZE),
            softness: share(PIXEL_SOFT),
            opacity: share(PIXEL_OPACITY),
            crisp: on(PIXEL_CRISP),
            press_size: on(PIXEL_PRESS_SIZE),
            press_opacity: on(PIXEL_PRESS),
            smoothing: 0.0,
            picture: tip.and_then(|t| self.picture(&t)),
            spacing: share(PIXEL_SPACING),
            flow: share(PIXEL_FLOW),
            scatter: share(PIXEL_SCATTER),
            count: number(PIXEL_COUNT) as u32,
            angle: number(PIXEL_ANGLE),
            roundness: share(PIXEL_ROUND),
            follow: on(PIXEL_FOLLOW),
            random_turn: share(PIXEL_TURNS),
            random_size: share(PIXEL_SIZES),
            random_opacity: share(PIXEL_OPACITIES),
            paper: paper.map(|picture| Paper { picture, scale: share(PIXEL_PAPER_SIZE), depth }),
            seed: 0,
        }
    }

    /// Where the pictures go. See `store`.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Adds brushes from `store`, and chooses the first. A set with a name that's taken gets a number.
    pub fn add(&mut self, mut new: Vec<Brush>) -> Result<(), String> {
        let sets: HashSet<String> = new.iter().map(|b| b.set.clone()).filter(|s| s != MINE).collect();
        for set in sets.into_iter().filter(|s| self.all().any(|b| b.set == **s)).collect::<Vec<_>>() {
            let free = (2..).map(|n| format!("{set} {n}")).find(|name| !self.all().any(|b| b.set == *name)).unwrap_or_default();
            new.iter_mut().filter(|b| b.set == set).for_each(|b| b.set.clone_from(&free));
        }
        if let Some(first) = new.first() {
            self.list.chosen = Some(first.id.clone());
        }
        new.into_iter().for_each(|b| self.put(b));
        self.save()
    }

    /// Saves a brush under a new name, with the pictures of the one it was made from.
    pub fn save_as(&mut self, name: &str, from: &str, how: Values) -> Result<String, String> {
        let (tip, paper) = self.find(from).map(|b| (b.tip.clone(), b.paper.clone())).unwrap_or_default();
        let id = new_id();
        self.put(Brush { id: id.clone(), name: name.to_owned(), set: MINE.into(), how, tip, paper });
        self.list.chosen = Some(id.clone());
        self.save()?;
        Ok(id)
    }

    /// Changes one that isn't a starter.
    pub fn change(&mut self, id: &str, change: impl FnOnce(&mut Brush)) -> Result<(), String> {
        if let Some(b) = self.list.brushes.iter_mut().find(|b| b.id == id) {
            change(b);
            self.save()?;
        }
        Ok(())
    }

    /// Deletes brushes, and the pictures that no other brush uses.
    pub fn delete(&mut self, ids: &[String]) -> Result<(), String> {
        let (gone, left): (Vec<_>, Vec<_>) = std::mem::take(&mut self.list.brushes).into_iter().partition(|b| ids.contains(&b.id));
        self.list.brushes = left;
        self.save()?;
        for name in gone.into_iter().flat_map(|b| [b.tip, b.paper]).flatten() {
            let used = self.all().any(|b| b.tip.as_ref() == Some(&name) || b.paper.as_ref() == Some(&name));
            if !used && !name.starts_with(starters::PREFIX) {
                self.ready.retain(|(k, _)| *k != name);
                // One that's left behind does no harm.
                let _ = std::fs::remove_file(self.file(&name));
            }
        }
        Ok(())
    }

    /// Puts a brush at the end of its set.
    fn put(&mut self, b: Brush) {
        let at = self.list.brushes.iter().rposition(|o| o.set == b.set).map_or(self.list.brushes.len(), |n| n + 1);
        self.list.brushes.insert(at, b);
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.png"))
    }

    fn save(&self) -> Result<(), String> {
        let file = self.folder.join(LIST);
        let part = file.with_extension("part");
        let bytes = serde_json::to_vec_pretty(&self.list).map_err(|why| why.to_string())?;
        std::fs::create_dir_all(&self.folder)
            .and_then(|()| std::fs::write(&part, bytes))
            .and_then(|()| engine::file::swap(&part, &file))
            .map_err(|why| format!("The brushes couldn't be saved. {why}"))
    }
}

/// What a stroke of a brush looks like, as how much paint each pixel has. Big brushes are shown smaller,
/// so they fit.
pub fn sample_stroke(mut tip: PixelTip, (w, h): (u32, u32)) -> Vec<u8> {
    let (wide, high) = (w as f32, h as f32);
    // Brushes that throw their paint around need more room.
    let most = high * 0.62 / (1.0 + tip.scatter.min(2.0) * 0.8);
    if let Some(p) = &mut tip.paper {
        p.scale *= (most / tip.size).clamp(0.25, 1.0);
    }
    tip.size = tip.size.min(most).max(1.0);
    let mut stroke = Painting::new(Pixels::default(), tip, Ink::Color(Color([0, 0, 0, 255])));
    const STEPS: usize = 40;
    for n in 0..=STEPS {
        let t = n as f32 / STEPS as f32;
        let at = Vec2::new(high * 0.4 + t * (wide - high * 0.8), high * (0.5 - (t * std::f32::consts::TAU).sin() * 0.16));
        // Pressed lightly at both ends.
        stroke.go(&Sample::new(at, (t * std::f32::consts::PI).sin().powf(0.6).max(0.05)));
    }
    stroke.end(None);
    stroke.shown().copy(&Area::around(&Rect::new(0.0, 0.0, wide, high))).iter().map(|p| p[3]).collect()
}

/// Keeps the pictures of new brushes in a library's folder, and gives the brushes to add to it. Pictures
/// that several share are only kept once. A big pack takes a while, so this can run in the background.
pub fn store(folder: &Path, new: Vec<New>) -> Result<Vec<Brush>, String> {
    std::fs::create_dir_all(folder).map_err(|why| format!("The brushes couldn't be saved. {why}"))?;
    let mut kept: Vec<(Arc<Grain>, String)> = Vec::new();
    let mut keep = |g: Option<Arc<Grain>>| -> Result<Option<String>, String> {
        let Some(g) = g else { return Ok(None) };
        if let Some((_, name)) = kept.iter().find(|(k, _)| Arc::ptr_eq(k, &g)) {
            return Ok(Some(name.clone()));
        }
        let name = new_id();
        save_picture(&folder.join(format!("{name}.png")), &g)?;
        kept.push((g, name.clone()));
        Ok(Some(name))
    };
    new.into_iter().map(|n| Ok(Brush { id: new_id(), name: n.name, set: n.set, how: n.how, tip: keep(n.tip)?, paper: keep(n.paper)? })).collect()
}

fn new_id() -> String {
    engine::Id::new().0.to_string()
}

fn save_picture(file: &Path, g: &Grain) -> Result<(), String> {
    let (w, h) = g.size();
    image::save_buffer(file, g.paint(), w as u32, h as u32, image::ExtendedColorType::L8).map_err(|why| format!("The brushes couldn't be saved. {why}"))
}
fn open_picture(file: &Path) -> Option<Grain> {
    let picture = image::open(file).ok()?.into_luma8();
    Grain::of((picture.width() as usize, picture.height() as usize), picture.into_raw())
}
