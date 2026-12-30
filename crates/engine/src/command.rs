//! Every change to a project. Menus, shortcuts, dragging and later scripting all use this list.
//!
//! A command never edits the project it is given. It returns a changed copy, so a drag can show
//! its result as it goes and only becomes an undo step when it ends.

use crate::art::{self, Grab};
use crate::corners::Curves;
use crate::palette::{self, Swatch};
use crate::project::{Cel, Color, Drawing, Id, Item, Kind, Layer, Paint, Project, Shape, Timeline};
use crate::scene::{Ease, Instance, Key, Place, Scene};
use crate::settings::{self, Value};
use crate::time::{Rate, Tick};
use geom::{Affine, Path, Vec2};
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

#[derive(Clone, Debug)]
pub enum Command {
    /// Goes above `above`, or on top.
    AddLayer { above: Option<Id> },
    DeleteLayer(Id),
    RenameLayer { layer: Id, name: String },
    /// `to` is its place in the finished list, 0 being the top.
    MoveLayer { layer: Id, to: usize },
    HideLayer { layer: Id, hidden: bool },
    /// Adds the next cel at `frame`. In empty space it goes there. Partway through a held cel
    /// it takes over the rest of the hold. On a cel's first frame it goes straight after it.
    NewCel { layer: Id, frame: i64, hold: i64, copy: bool },
    DeleteItems(Vec<Id>),
    /// Overwrites whatever it lands on, or moves it later when `insert` is set.
    MoveItems { items: Vec<Id>, frames: i64, layers: isize, insert: bool },
    ResizeItem { item: Id, edge: Edge, frames: i64 },
    /// Makes frame groups, one on each layer.
    Group(Vec<Id>),
    Ungroup(Vec<Id>),
    /// Adds to the drawing showing at `frame`, making a cel if there's none. The shapes merge
    /// with what's there and cover it.
    Draw { layer: Id, frame: i64, hold: i64, shapes: Vec<Shape> },
    Erase { layer: Id, frame: i64, along: Path },
    /// The paint bucket. Crosses openings up to `gap` wide.
    Fill { layer: Id, frame: i64, at: Vec2, paint: Paint, gap: f32 },
    /// Changes some shapes of a drawing. `from` can be an earlier version of it, so shapes
    /// moved twice leave alone what they were only passing over.
    ChangeShapes { layer: Id, frame: i64, from: Arc<Drawing>, shapes: Vec<usize>, change: Change },
    /// Pulls on an edge or corner.
    Reshape { layer: Id, frame: i64, grab: Grab, by: Vec2, curves: Curves },
    /// Turns items into a scene, and puts an instance of it in their place.
    MakeScene(Vec<Id>),
    /// The same for some of a drawing's shapes.
    MakeSceneOf { layer: Id, frame: i64, from: Arc<Drawing>, shapes: Vec<usize> },
    PlaceScene { scene: Id, layer: Id, frame: i64, at: Vec2 },
    RenameScene { scene: Id, name: String },
    DeleteScene(Id),
    /// Moves instances. One with several keyframes gets another at `frame`.
    SetPlaces { places: Vec<(Id, Place)>, frame: i64 },
    /// A cel becomes a scene first. Past its end, the item is held or looped up to `frame`.
    AddKey { item: Id, frame: i64 },
    DeleteKey { item: Id, frame: i64 },
    MoveKey { item: Id, frame: i64, to: i64 },
    /// How the keyframe at or before `frame` moves on to the next one.
    SetEase { item: Id, frame: i64, ease: Ease },
    SetLooping { item: Id, looping: bool },
    /// Copies of items, each with how many layers down it goes. Their starts count from `frame`.
    Paste { layer: Id, frame: i64, items: Vec<(usize, Item)> },
    AddSwatch(Swatch),
    ChangeSwatch(Swatch),
    DeleteSwatch(Id),
    SetRate(Rate),
    SetStage(u32, u32),
    SetBackground(Color),
    /// `None` goes back to the user's own setting.
    SetSetting { key: String, value: Option<Value> },
}

#[derive(Clone, Debug)]
pub enum Change {
    Move(Affine),
    /// Recolors the lines, or else the fills.
    Paint { paint: Paint, lines: bool },
    Width(f32),
    Delete,
}

/// Why a command did nothing, in words for the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused(pub &'static str);

/// What a command did.
#[derive(Debug)]
pub struct Done {
    pub project: Project,
    /// The items it made or changed, for selecting.
    pub items: Vec<Id>,
    /// Where the playhead should go, if it should move.
    pub frame: Option<i64>,
    /// Where the shapes it drew or changed are in their drawing.
    pub shapes: Vec<usize>,
}

type Outcome = Result<Done, Refused>;

const EMPTY: Refused = Refused("There's no drawing here.");
const GONE: Refused = Refused("That isn't in the project any more.");

impl Command {
    /// For the Edit menu, as in "Undo Move".
    pub fn name(&self) -> &'static str {
        match self {
            Command::AddLayer { .. } => "Add Layer",
            Command::DeleteLayer(_) => "Delete Layer",
            Command::RenameLayer { .. } => "Rename Layer",
            Command::MoveLayer { .. } => "Reorder Layers",
            Command::HideLayer { hidden: true, .. } => "Hide Layer",
            Command::HideLayer { .. } => "Show Layer",
            Command::NewCel { copy: true, .. } => "Duplicate Cel",
            Command::NewCel { .. } => "New Cel",
            Command::DeleteItems(_) => "Delete",
            Command::MoveItems { .. } => "Move",
            Command::ResizeItem { .. } => "Change Hold",
            Command::Group(_) => "Group",
            Command::Ungroup(_) => "Ungroup",
            Command::Draw { .. } => "Draw",
            Command::Erase { .. } => "Erase",
            Command::Fill { .. } => "Fill",
            Command::ChangeShapes { change, .. } => match change {
                Change::Move(_) => "Move",
                Change::Paint { .. } => "Change Color",
                Change::Width(_) => "Change Line Width",
                Change::Delete => "Delete",
            },
            Command::Reshape { .. } => "Reshape",
            Command::MakeScene(_) | Command::MakeSceneOf { .. } => "Make Scene",
            Command::PlaceScene { .. } => "Place Scene",
            Command::RenameScene { .. } => "Rename Scene",
            Command::DeleteScene(_) => "Delete Scene",
            Command::SetPlaces { .. } => "Move",
            Command::AddKey { .. } => "Add Keyframe",
            Command::DeleteKey { .. } => "Delete Keyframe",
            Command::MoveKey { .. } => "Move Keyframe",
            Command::SetEase { .. } => "Change Easing",
            Command::SetLooping { .. } => "Change Looping",
            Command::Paste { .. } => "Paste",
            Command::AddSwatch(_) => "Add Swatch",
            Command::ChangeSwatch(_) => "Change Swatch",
            Command::DeleteSwatch(_) => "Delete Swatch",
            Command::SetRate(_) => "Change Frame Rate",
            Command::SetStage(..) => "Change Stage Size",
            Command::SetBackground(_) => "Change Background",
            Command::SetSetting { .. } => "Change Project Setting",
        }
    }

    /// What drawing will look like, without working out how the shapes merge. Looks the same but
    /// is quick enough to do on every movement of the pen.
    pub fn draw_loosely(&self, project: &Project) -> Outcome {
        let Command::Draw { layer, frame, hold, shapes } = self else { return self.apply(project) };
        let mut p = project.clone();
        let rate = p.rate;
        let home = p.home(*layer).ok_or(GONE)?;
        let layer = layer_mut(p.timeline_mut(home).ok_or(GONE)?, *layer)?;
        if can_draw(layer, rate, *frame)? {
            new_cel(layer, rate, *frame, *hold, false)?;
        }
        let d = drawing_mut(layer, rate, *frame)?;
        *d = Arc::new(Drawing::new(d.shapes().iter().chain(shapes).cloned().collect()));
        Ok(Done { project: p, items: Vec::new(), frame: None, shapes: Vec::new() })
    }

    /// The layer or item it changes, which says which timeline it's for.
    fn subject(&self) -> Option<Id> {
        match self {
            Command::AddLayer { above } => *above,
            Command::DeleteLayer(layer)
            | Command::RenameLayer { layer, .. }
            | Command::MoveLayer { layer, .. }
            | Command::HideLayer { layer, .. }
            | Command::NewCel { layer, .. }
            | Command::Draw { layer, .. }
            | Command::Erase { layer, .. }
            | Command::Fill { layer, .. }
            | Command::ChangeShapes { layer, .. }
            | Command::Reshape { layer, .. }
            | Command::MakeSceneOf { layer, .. }
            | Command::PlaceScene { layer, .. }
            | Command::Paste { layer, .. } => Some(*layer),
            Command::DeleteItems(items) | Command::MoveItems { items, .. } | Command::Group(items) | Command::Ungroup(items) | Command::MakeScene(items) => {
                items.first().copied()
            }
            Command::ResizeItem { item, .. }
            | Command::AddKey { item, .. }
            | Command::DeleteKey { item, .. }
            | Command::MoveKey { item, .. }
            | Command::SetEase { item, .. }
            | Command::SetLooping { item, .. } => Some(*item),
            Command::SetPlaces { places, .. } => places.first().map(|p| p.0),
            _ => None,
        }
    }

    pub fn apply(&self, project: &Project) -> Outcome {
        let mut p = project.clone();
        let rate = p.rate;
        let home = match self.subject() {
            Some(id) => p.home(id).ok_or(GONE)?,
            None => None,
        };
        let mut done = Changes::default();
        match self {
            Command::SetRate(rate) => set_rate(&mut p, *rate),
            Command::SetStage(w, h) => {
                if !(1..=16_384).contains(w) || !(1..=16_384).contains(h) {
                    return Err(Refused("The stage has to be between 1 and 16,384 pixels each way."));
                }
                p.stage = (*w, *h);
            }
            Command::SetBackground(c) => p.background = *c,
            Command::SetSetting { key, value } => {
                let known = settings::find(key).filter(|s| s.per_project).ok_or(Refused("Projects can't change that setting."))?;
                match value {
                    Some(v) if !known.accepts(v) => return Err(Refused("That value isn't allowed.")),
                    Some(v) => p.settings.insert(key.clone(), v.clone()),
                    None => p.settings.remove(key),
                };
            }
            Command::AddSwatch(s) => Arc::make_mut(&mut p.palette).push(s.clone()),
            Command::ChangeSwatch(new) => {
                let old = p.palette.iter().find(|s| s.id == new.id).cloned().ok_or(GONE)?;
                if old.locked && !new.locked {
                    palette::untie(&mut p, old.id, old.color);
                }
                for s in Arc::make_mut(&mut p.palette).iter_mut().filter(|s| s.id == new.id) {
                    s.clone_from(new);
                }
            }
            Command::DeleteSwatch(id) => {
                let old = p.palette.iter().find(|s| s.id == *id).cloned().ok_or(GONE)?;
                palette::untie(&mut p, *id, old.color);
                Arc::make_mut(&mut p.palette).retain(|s| s.id != *id);
            }
            Command::RenameScene { scene, name } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(Refused("A scene needs a name."));
                }
                let s = p.scenes.iter_mut().find(|s| s.id == *scene).ok_or(GONE)?;
                Arc::make_mut(s).name = name.to_owned();
            }
            Command::DeleteScene(id) => {
                if p.uses(*id) > 0 {
                    return Err(Refused("That scene is in use. Delete its instances first."));
                }
                p.scenes.retain(|s| s.id != *id);
            }
            Command::MakeScene(items) => done.items.push(make_scene(&mut p, home, items)?),
            Command::MakeSceneOf { layer, frame, from, shapes } => done.items.push(make_scene_of(&mut p, home, *layer, *frame, from, shapes)?),
            Command::PlaceScene { scene, layer, frame, at } => {
                fits(&p, home, *scene)?;
                let (start, len) = (rate.frames((*frame).max(0)), p.scene_len(*scene));
                let bounds = p.scene_bounds(*scene, Tick::ZERO);
                let pivot = if bounds.is_empty() { *at } else { bounds.center() };
                let kind = Kind::Instance(Instance::new(*scene, pivot, *at));
                let item = Item { id: Id::new(), start, len, kind };
                done.items.push(item.id);
                put_free(p.timeline_mut(home).ok_or(GONE)?, *layer, item)?;
            }
            Command::AddKey { item, frame } => {
                let mut id = *item;
                let is_cel = p.timeline(home).and_then(|t| t.item(id)).ok_or(GONE)?.1.instance().is_none();
                if is_cel {
                    // Only instances have keyframes, so drawings become a scene first.
                    id = make_scene(&mut p, home, &[id])?;
                }
                add_key(p.timeline_mut(home).ok_or(GONE)?, rate, id, *frame)?;
                done.items.push(id);
            }
            Command::Paste { layer, frame, items } => {
                for scene in items.iter().filter_map(|(_, i)| i.instance()).map(|i| i.scene) {
                    fits(&p, home, scene)?;
                }
                done.items = paste(p.timeline_mut(home).ok_or(GONE)?, rate, *layer, *frame, items)?;
            }
            _ => self.apply_to(p.timeline_mut(home).ok_or(GONE)?, rate, &mut done)?,
        }
        Ok(Done { project: p, items: done.items, frame: done.frame, shapes: done.shapes })
    }

    /// The commands that only change one timeline.
    fn apply_to(&self, t: &mut Timeline, rate: Rate, done: &mut Changes) -> Result<(), Refused> {
        match self {
            Command::AddLayer { above } => add_layer(t, *above),
            Command::DeleteLayer(id) => {
                let n = place(t, *id)?;
                if t.layers.len() == 1 {
                    return Err(Refused("A timeline needs at least one layer."));
                }
                t.layers.remove(n);
            }
            Command::RenameLayer { layer, name } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(Refused("A layer needs a name."));
                }
                layer_mut(t, *layer)?.name = name.to_owned();
            }
            Command::MoveLayer { layer, to } => {
                let l = t.layers.remove(place(t, *layer)?);
                t.layers.insert((*to).min(t.layers.len()), l);
            }
            Command::HideLayer { layer, hidden } => layer_mut(t, *layer)?.hidden = *hidden,
            Command::NewCel { layer, frame, hold, copy } => {
                let (id, to) = new_cel(layer_mut(t, *layer)?, rate, *frame, *hold, *copy)?;
                done.items.push(id);
                done.frame = Some(to);
            }
            Command::DeleteItems(ids) => {
                take(t, ids)?;
            }
            Command::MoveItems { items, frames, layers, insert } => done.items = move_items(t, rate, items, *frames, *layers, *insert)?,
            Command::ResizeItem { item, edge, frames } => {
                resize(t, rate, *item, *edge, *frames)?;
                done.items.push(*item);
            }
            Command::Group(ids) => done.items = group(t, ids)?,
            Command::Ungroup(ids) => done.items = ungroup(t, ids)?,
            Command::Draw { layer, frame, hold, shapes } => {
                let layer = layer_mut(t, *layer)?;
                if can_draw(layer, rate, *frame)? {
                    new_cel(layer, rate, *frame, *hold, false)?;
                }
                let d = drawing_mut(layer, rate, *frame)?;
                let (all, new) = art::add(d.shapes(), shapes);
                *d = Arc::new(Drawing::new(all));
                done.shapes = new;
            }
            Command::Erase { layer, frame, along } => {
                let layer = layer_mut(t, *layer)?;
                if !can_draw(layer, rate, *frame)? {
                    let d = drawing_mut(layer, rate, *frame)?;
                    let left = art::erase(d.shapes(), along).ok_or(Refused("That couldn't be erased. Try a slightly different stroke."))?;
                    if left != d.shapes() {
                        *d = Arc::new(Drawing::new(left));
                    }
                }
            }
            Command::Fill { layer, frame, at, paint, gap } => {
                let layer = layer_mut(t, *layer)?;
                if can_draw(layer, rate, *frame)? {
                    return Err(EMPTY);
                }
                let d = drawing_mut(layer, rate, *frame)?;
                *d = Arc::new(Drawing::new(art::fill(d.shapes(), *at, *paint, *gap)?));
            }
            Command::ChangeShapes { layer, frame, from, shapes, change } => {
                let layer = layer_mut(t, *layer)?;
                can_draw(layer, rate, *frame)?;
                let d = drawing_mut(layer, rate, *frame)?;
                let rest = art::without(from.shapes(), shapes);
                let picked = shapes.iter().filter_map(|n| from.shapes().get(*n)).cloned();
                let new: Vec<Shape> = match change {
                    Change::Delete => Vec::new(),
                    Change::Move(by) if !by.is_finite() || by.determinant().abs() < 1e-6 => return Err(Refused("That would leave nothing to see.")),
                    Change::Move(by) => picked.map(|s| s.transformed(by)).collect(),
                    Change::Paint { paint, lines } => {
                        picked.map(|s| if s.width.is_some() == *lines { Shape { paint: *paint, ..s } } else { s }).collect()
                    }
                    Change::Width(w) => picked.map(|s| Shape { width: s.width.map(|_| w.max(0.1)), ..s }).collect(),
                };
                let (all, new) = art::add(&rest, &new);
                *d = Arc::new(Drawing::new(all));
                done.shapes = new;
            }
            Command::Reshape { layer, frame, grab, by, curves } => {
                let layer = layer_mut(t, *layer)?;
                can_draw(layer, rate, *frame)?;
                let d = drawing_mut(layer, rate, *frame)?;
                *d = Arc::new(Drawing::new(art::reshape(d.shapes(), *grab, *by, *curves).ok_or(GONE)?));
            }
            Command::SetPlaces { places, frame } => {
                for (id, place) in places {
                    if !place.is_finite() {
                        return Err(Refused("That isn't a place on the stage."));
                    }
                    let (i, at) = instance_at(t, rate, *id, *frame)?;
                    let n = if i.keys.len() == 1 { 0 } else { key_at(i, at) };
                    i.keys[n].place = *place;
                    done.items.push(*id);
                }
            }
            Command::DeleteKey { item, frame } => {
                let (i, at) = instance_at(t, rate, *item, *frame)?;
                if i.keys.len() == 1 {
                    return Err(Refused("An instance needs at least one keyframe."));
                }
                let n = i.keys.iter().position(|k| k.at == at).ok_or(Refused("There's no keyframe here."))?;
                i.keys.remove(n);
            }
            Command::MoveKey { item, frame, to } => {
                let (i, at) = instance_at(t, rate, *item, *frame)?;
                let n = i.keys.iter().position(|k| k.at == at).ok_or(Refused("There's no keyframe here."))?;
                let key = i.keys.remove(n);
                let to = at + rate.frames(to - frame);
                i.keys.retain(|k| k.at != to);
                i.keys.insert(i.keys.partition_point(|k| k.at < to), Key { at: to, ..key });
            }
            Command::SetEase { item, frame, ease } => {
                let (i, at) = instance_at(t, rate, *item, *frame)?;
                let n = i.keys.partition_point(|k| k.at <= at).max(1) - 1;
                i.keys[n].ease = *ease;
            }
            Command::SetLooping { item, looping } => instance_mut(t, *item)?.1.looping = *looping,
            // Handled before this, because they change more than one timeline.
            _ => {}
        }
        Ok(())
    }
}

#[derive(Default)]
struct Changes {
    items: Vec<Id>,
    frame: Option<i64>,
    shapes: Vec<usize>,
}

// ----- layers -------------------------------------------------------------------------------------

fn place(t: &Timeline, layer: Id) -> Result<usize, Refused> {
    t.layers.iter().position(|l| l.id == layer).ok_or(GONE)
}

fn layer_mut(t: &mut Timeline, layer: Id) -> Result<&mut Layer, Refused> {
    let n = place(t, layer)?;
    Ok(Arc::make_mut(&mut t.layers[n]))
}

fn add_layer(t: &mut Timeline, above: Option<Id>) {
    let taken: HashSet<&str> = t.layers.iter().map(|l| l.name.as_str()).collect();
    let name = (1..).map(|n| format!("Layer {n}")).find(|n| !taken.contains(n.as_str())).unwrap_or_default();
    let at = above.and_then(|id| place(t, id).ok()).unwrap_or(0);
    t.layers.insert(at, Arc::new(Layer::new(name)));
}

// ----- items --------------------------------------------------------------------------------------

/// Removes items and returns them with the layer each was on.
fn take(t: &mut Timeline, ids: &[Id]) -> Result<Vec<(usize, Item)>, Refused> {
    let mut taken = Vec::new();
    for (n, layer) in t.layers.iter_mut().enumerate() {
        if layer.items.iter().any(|i| ids.contains(&i.id)) {
            taken.extend(Arc::make_mut(layer).items.extract_if(.., |i| ids.contains(&i.id)).map(|i| (n, i)));
        }
    }
    if taken.is_empty() { Err(GONE) } else { Ok(taken) }
}

/// Empties a stretch of a layer. An item sticking out of both sides becomes two.
fn clear(layer: &mut Layer, from: Tick, to: Tick) {
    let mut kept = Vec::with_capacity(layer.items.len() + 1);
    for item in layer.items.drain(..) {
        let before = item.part(Tick(i64::MIN / 2), from);
        let after = item.part(to, Tick(i64::MAX / 2));
        let split = before.is_some() && after.is_some();
        kept.extend(before);
        kept.extend(after.map(|i| if split { Item { id: Id::new(), ..i } } else { i }));
    }
    layer.items = kept;
}

/// Makes room at `at` by moving everything after it later. An item across `at` is split.
fn open_gap(layer: &mut Layer, at: Tick, len: Tick) {
    clear(layer, at, at);
    for i in layer.items.iter_mut().filter(|i| i.start >= at) {
        i.start = i.start + len;
    }
}

fn put(layer: &mut Layer, item: Item) {
    clear(layer, item.start, item.end());
    let n = layer.items.partition_point(|i| i.start < item.start);
    layer.items.insert(n, item);
}

fn move_items(t: &mut Timeline, rate: Rate, ids: &[Id], frames: i64, layers: isize, insert: bool) -> Result<Vec<Id>, Refused> {
    let mut moved = take(t, ids)?;
    // The whole selection stops together at the start of the timeline and at the outer layers.
    let earliest = moved.iter().map(|(_, i)| rate.frame_at(i.start)).min().unwrap_or(0);
    let by = rate.frames(frames.max(-earliest));
    let top = moved.iter().map(|(n, _)| *n).min().unwrap_or(0) as isize;
    let bottom = moved.iter().map(|(n, _)| *n).max().unwrap_or(0) as isize;
    let down = layers.clamp(-top, t.layers.len() as isize - 1 - bottom);
    for (n, i) in &mut moved {
        *n = (*n as isize + down) as usize;
        i.start = i.start + by;
    }
    for (n, layer) in t.layers.iter_mut().enumerate() {
        let here: Vec<&Item> = moved.iter().filter(|(m, _)| *m == n).map(|(_, i)| i).collect();
        let (Some(from), Some(to)) = (here.iter().map(|i| i.start).min(), here.iter().map(|i| i.end()).max()) else { continue };
        let layer = Arc::make_mut(layer);
        if insert {
            open_gap(layer, from, to - from);
        }
        for i in here {
            put(layer, i.clone());
        }
    }
    Ok(moved.into_iter().map(|(_, i)| i.id).collect())
}

fn resize(t: &mut Timeline, rate: Rate, id: Id, edge: Edge, frames: i64) -> Result<(), Refused> {
    let (n, mut item) = take(t, &[id])?.pop().ok_or(GONE)?;
    let one = rate.frame();
    let by = rate.frames(frames);
    // In a group, only the cel at that edge changes. It keeps at least one frame.
    let end_cel = |c: Option<&Cel>| c.map_or(item.len, |c| c.len);
    match edge {
        Edge::End => {
            let room = match &item.kind {
                Kind::Cel(_) | Kind::Instance(_) => item.len,
                Kind::Group(cels) => end_cel(cels.last()),
            };
            let by = by.max(one - room);
            item.len = item.len + by;
            if let Kind::Group(cels) = &mut item.kind
                && let Some(last) = cels.last_mut()
            {
                last.len = last.len + by;
            }
        }
        Edge::Start => {
            let room = match &item.kind {
                Kind::Cel(_) | Kind::Instance(_) => item.len,
                Kind::Group(cels) => end_cel(cels.first()),
            };
            let by = by.min(room - one).max(Tick::ZERO - item.start);
            item.start = item.start + by;
            item.len = item.len - by;
            if let Kind::Instance(i) = &mut item.kind {
                i.start_later(by);
            }
            if let Kind::Group(cels) = &mut item.kind {
                for (k, c) in cels.iter_mut().enumerate() {
                    if k == 0 {
                        c.len = c.len - by;
                    } else {
                        c.at = c.at - by;
                    }
                }
            }
        }
    }
    put(Arc::make_mut(&mut t.layers[n]), item);
    Ok(())
}

fn new_cel(layer: &mut Layer, rate: Rate, frame: i64, hold: i64, copy: bool) -> Result<(Id, i64), Refused> {
    let t = rate.frames(frame.max(0));
    let hold = rate.frames(hold.max(1));
    let blank = || Arc::new(Drawing::new(Vec::new()));
    let Some(n) = layer.items.iter().position(|i| i.contains(t)) else {
        // Empty space: up to the next item at most.
        let drawing = if copy {
            let before = layer.items.iter().rfind(|i| i.end() <= t).ok_or(Refused("There's no cel here to duplicate."))?;
            before.cels().last().map(|c| c.drawing.clone()).ok_or(GONE)?
        } else {
            blank()
        };
        let next = layer.items.iter().map(|i| i.start).find(|s| *s > t);
        let len = next.map_or(hold, |s| hold.min(s - t));
        let item = Item { id: Id::new(), start: t, len, kind: Kind::Cel(drawing) };
        let id = item.id;
        put(layer, item);
        return Ok((id, rate.frame_at(t)));
    };

    if layer.items[n].instance().is_some() {
        return Err(SCENE_HERE);
    }
    let start = layer.items[n].start;
    let showing = layer.items[n].drawing_at(t).cloned();
    let drawing = if copy { showing.clone().ok_or(Refused("There's no cel here to duplicate."))? } else { blank() };
    if let Kind::Group(cels) = &mut layer.items[n].kind {
        let at = t - start;
        let k = cels.iter().position(|c| c.at <= at && at < c.at + c.len);
        let id = layer.items[n].id;
        let Kind::Group(cels) = &mut layer.items[n].kind else { return Err(GONE) };
        let Some(k) = k else {
            // A gap in the group.
            let next = cels.iter().map(|c| c.at).find(|s| *s > at).unwrap_or(at + hold);
            let j = cels.partition_point(|c| c.at < at);
            cels.insert(j, Cel { at, len: hold.min(next - at), drawing });
            return Ok((id, rate.frame_at(t)));
        };
        if at > cels[k].at {
            let rest = cels[k].at + cels[k].len - at;
            cels[k].len = at - cels[k].at;
            cels.insert(k + 1, Cel { at, len: rest, drawing });
            return Ok((id, rate.frame_at(t)));
        }
        let at = cels[k].at + cels[k].len;
        for c in &mut cels[k + 1..] {
            c.at = c.at + hold;
        }
        cels.insert(k + 1, Cel { at, len: hold, drawing });
        let end = layer.items[n].end();
        layer.items[n].len = layer.items[n].len + hold;
        // Whatever follows the group makes way for it.
        if layer.items.get(n + 1).is_some_and(|i| i.start < end + hold) {
            for i in &mut layer.items[n + 1..] {
                i.start = i.start + hold;
            }
        }
        return Ok((id, rate.frame_at(start + at)));
    }

    let id = Id::new();
    let (at, len) = if t > start {
        (t, layer.items[n].end() - t)
    } else {
        let end = layer.items[n].end();
        // Straight after this cel, pushing the next one along if it's in the way.
        if layer.items.get(n + 1).is_some_and(|i| i.start < end + hold) {
            open_gap(layer, end, hold);
        }
        (end, hold)
    };
    put(layer, Item { id, start: at, len, kind: Kind::Cel(drawing) });
    Ok((id, rate.frame_at(at)))
}

fn group(t: &mut Timeline, ids: &[Id]) -> Result<Vec<Id>, Refused> {
    let mut made = Vec::new();
    for layer in &mut t.layers {
        let picked: Vec<usize> = (0..layer.items.len()).filter(|&n| ids.contains(&layer.items[n].id)).collect();
        let (Some(&first), Some(&last)) = (picked.first(), picked.last()) else { continue };
        if picked.len() < 2 {
            continue;
        }
        if last - first + 1 != picked.len() {
            return Err(Refused("There's something between those cels. Select it too, or move it away first."));
        }
        if layer.items[first..=last].iter().any(|i| i.instance().is_some()) {
            return Err(Refused("Frame groups can only hold cels. Make a scene from these instead."));
        }
        let layer = Arc::make_mut(layer);
        let parts: Vec<Item> = layer.items.drain(first..=last).collect();
        let start = parts[0].start;
        let len = parts[parts.len() - 1].end() - start;
        let cels = parts.iter().flat_map(|i| i.cels().into_iter().map(move |c| Cel { at: i.start - start + c.at, ..c })).collect();
        let item = Item { id: Id::new(), start, len, kind: Kind::Group(cels) };
        made.push(item.id);
        layer.items.insert(first, item);
    }
    if made.is_empty() { Err(Refused("Select two or more cels on the same layer to group them.")) } else { Ok(made) }
}

fn ungroup(t: &mut Timeline, ids: &[Id]) -> Result<Vec<Id>, Refused> {
    let mut made = Vec::new();
    for layer in &mut t.layers {
        let is_picked = |i: &Item| ids.contains(&i.id) && matches!(i.kind, Kind::Group(_));
        if !layer.items.iter().any(is_picked) {
            continue;
        }
        let layer = Arc::make_mut(layer);
        for item in std::mem::take(&mut layer.items) {
            if !is_picked(&item) {
                layer.items.push(item);
                continue;
            }
            for c in item.cels() {
                let cel = Item { id: Id::new(), start: item.start + c.at, len: c.len, kind: Kind::Cel(c.drawing) };
                made.push(cel.id);
                layer.items.push(cel);
            }
        }
    }
    if made.is_empty() { Err(Refused("Select a frame group to ungroup it.")) } else { Ok(made) }
}

// ----- drawings -----------------------------------------------------------------------------------

const SCENE_HERE: Refused = Refused("There's a scene here. Draw on another layer, or double-click the scene to draw inside it.");

/// Whether a cel is needed before drawing at a frame.
fn can_draw(layer: &Layer, rate: Rate, frame: i64) -> Result<bool, Refused> {
    if layer.hidden {
        return Err(Refused("That layer is hidden. Show it before drawing on it."));
    }
    let t = rate.frames(frame.max(0));
    match layer.item_at(t) {
        Some(i) if i.instance().is_some() => Err(SCENE_HERE),
        Some(i) => Ok(i.drawing_at(t).is_none()),
        None => Ok(true),
    }
}

fn drawing_mut(layer: &mut Layer, rate: Rate, frame: i64) -> Result<&mut Arc<Drawing>, Refused> {
    let t = rate.frames(frame.max(0));
    let item = layer.items.iter_mut().find(|i| i.contains(t)).ok_or(EMPTY)?;
    let local = t - item.start;
    match &mut item.kind {
        Kind::Cel(d) => Ok(d),
        Kind::Group(cels) => cels.iter_mut().find(|c| c.at <= local && local < c.at + c.len).map(|c| &mut c.drawing).ok_or(EMPTY),
        Kind::Instance(_) => Err(SCENE_HERE),
    }
}

// ----- scenes -------------------------------------------------------------------------------------

/// Whether a scene can go on a timeline.
fn fits(p: &Project, home: Option<Id>, scene: Id) -> Result<(), Refused> {
    if p.scene(scene).is_none() {
        return Err(GONE);
    }
    match home {
        Some(outer) if p.is_inside(outer, scene) => Err(Refused("A scene can't go inside itself.")),
        _ => Ok(()),
    }
}

/// Puts an item on a layer if there's room, or else on a new layer just above it.
fn put_free(t: &mut Timeline, layer: Id, item: Item) -> Result<(), Refused> {
    let n = place(t, layer)?;
    let taken = t.layers[n].items.iter().any(|i| i.start < item.end() && item.start < i.end());
    if taken || t.layers[n].hidden {
        add_layer(t, Some(layer));
    }
    put(Arc::make_mut(&mut t.layers[n]), item);
    Ok(())
}

fn new_scene(p: &mut Project, timeline: Timeline) -> Id {
    let name = (1..).map(|n| format!("Scene {n}")).find(|n| p.scenes.iter().all(|s| s.name != *n)).unwrap_or_default();
    let scene = Scene { id: Id::new(), name, timeline: Arc::new(timeline) };
    let id = scene.id;
    p.scenes.push(Arc::new(scene));
    id
}

/// An instance showing a new scene exactly where its contents already were.
fn in_place(p: &Project, scene: Id) -> Kind {
    let bounds = p.scene_bounds(scene, Tick::ZERO);
    let pivot = if bounds.is_empty() { Vec2::new(p.stage.0 as f32 / 2.0, p.stage.1 as f32 / 2.0) } else { bounds.center() };
    Kind::Instance(Instance::new(scene, pivot, pivot))
}

fn make_scene(p: &mut Project, home: Option<Id>, ids: &[Id]) -> Result<Id, Refused> {
    let t = p.timeline_mut(home).ok_or(GONE)?;
    let taken = take(t, ids)?;
    let start = taken.iter().map(|(_, i)| i.start).min().unwrap_or_default();
    let end = taken.iter().map(|(_, i)| i.end()).max().unwrap_or_default();
    let top = taken.iter().map(|(n, _)| *n).min().unwrap_or(0);
    let mut layers: Vec<(usize, Layer)> = Vec::new();
    for (n, item) in taken {
        if layers.last().is_none_or(|(m, _)| *m != n) {
            layers.push((n, Layer { hidden: t.layers[n].hidden, ..Layer::new(t.layers[n].name.clone()) }));
        }
        if let Some((_, l)) = layers.last_mut() {
            l.items.push(Item { start: item.start - start, ..item });
        }
    }
    let above = t.layers[top].id;
    let scene = new_scene(p, Timeline { layers: layers.into_iter().map(|(_, l)| Arc::new(l)).collect() });
    let item = Item { id: Id::new(), start, len: end - start, kind: in_place(p, scene) };
    let id = item.id;
    put_free(p.timeline_mut(home).ok_or(GONE)?, above, item)?;
    Ok(id)
}

fn make_scene_of(p: &mut Project, home: Option<Id>, layer: Id, frame: i64, from: &Arc<Drawing>, shapes: &[usize]) -> Result<Id, Refused> {
    let rate = p.rate;
    let picked: Vec<Shape> = shapes.iter().filter_map(|n| from.shapes().get(*n)).cloned().collect();
    if picked.is_empty() {
        return Err(Refused("Select something to make a scene from."));
    }
    let l = layer_mut(p.timeline_mut(home).ok_or(GONE)?, layer)?;
    let rest = art::without(from.shapes(), shapes);
    let t = rate.frames(frame.max(0));
    let item = l.item_at(t).ok_or(EMPTY)?;
    // The cel it came from, which can be one of a group.
    let cel = item.cels().into_iter().find(|c| item.start + c.at <= t && t < item.start + c.at + c.len).ok_or(EMPTY)?;
    let (start, len, whole) = (item.start + cel.at, cel.len, rest.is_empty() && matches!(item.kind, Kind::Cel(_)));
    let old = item.id;
    if whole {
        l.items.retain(|i| i.id != old);
    } else {
        *drawing_mut(l, rate, frame)? = Arc::new(Drawing::new(rest));
    }
    let mut inner = Layer::new("Layer 1");
    inner.items.push(Item { id: Id::new(), start: Tick::ZERO, len: rate.frame(), kind: Kind::Cel(Arc::new(Drawing::new(picked))) });
    let scene = new_scene(p, Timeline { layers: vec![Arc::new(inner)] });
    let item = Item { id: Id::new(), start, len, kind: in_place(p, scene) };
    let id = item.id;
    put_free(p.timeline_mut(home).ok_or(GONE)?, layer, item)?;
    Ok(id)
}

fn paste(t: &mut Timeline, rate: Rate, layer: Id, frame: i64, items: &[(usize, Item)]) -> Result<Vec<Id>, Refused> {
    let first = place(t, layer)?;
    let mut made = Vec::new();
    for (down, item) in items {
        while t.layers.len() <= first + down {
            add_layer(t, None);
            let new = t.layers.remove(0);
            t.layers.push(new);
        }
        let item = Item { id: Id::new(), start: item.start + rate.frames(frame.max(0)), ..item.clone() };
        made.push(item.id);
        put(Arc::make_mut(&mut t.layers[first + down]), item);
    }
    Ok(made)
}

// ----- keyframes ----------------------------------------------------------------------------------

/// An instance, and when it starts.
fn instance_mut(t: &mut Timeline, id: Id) -> Result<(Tick, &mut Instance), Refused> {
    let (n, _) = t.item(id).ok_or(GONE)?;
    let item = Arc::make_mut(&mut t.layers[n]).items.iter_mut().find(|i| i.id == id).ok_or(GONE)?;
    match &mut item.kind {
        Kind::Instance(i) if !i.keys.is_empty() => Ok((item.start, i)),
        _ => Err(Refused("Only scenes can have keyframes.")),
    }
}

/// An instance, and the moment of a frame counted from its start.
fn instance_at(t: &mut Timeline, rate: Rate, id: Id, frame: i64) -> Result<(&mut Instance, Tick), Refused> {
    let at = rate.frames(frame);
    if !t.item(id).ok_or(GONE)?.1.contains(at) {
        return Err(Refused("Move the playhead onto the scene first."));
    }
    let (start, i) = instance_mut(t, id)?;
    Ok((i, at - start))
}

/// Finds the keyframe at a moment, adding one that changes nothing if it isn't there.
fn key_at(i: &mut Instance, at: Tick) -> usize {
    let n = i.keys.partition_point(|k| k.at < at);
    if i.keys.get(n).is_none_or(|k| k.at != at) {
        let ease = n.checked_sub(1).map_or(Ease::Even, |b| i.keys[b].ease);
        i.keys.insert(n, Key { at, place: i.place_at(at), ease });
    }
    n
}

fn add_key(t: &mut Timeline, rate: Rate, id: Id, frame: i64) -> Result<(), Refused> {
    let (n, item) = t.item(id).ok_or(GONE)?;
    let (end, now) = (item.end(), rate.frames(frame));
    if now >= end {
        if t.layers[n].items.iter().any(|i| i.start >= end && i.start <= now) {
            return Err(Refused("Something else is in the way on this layer."));
        }
        resize(t, rate, id, Edge::End, frame + 1 - rate.frame_at(end))?;
    }
    let (i, at) = instance_at(t, rate, id, frame)?;
    if i.keys.iter().any(|k| k.at == at) && at > Tick::ZERO {
        return Err(Refused("There's already a keyframe here."));
    }
    key_at(i, at);
    Ok(())
}

/// Everything keeps its moment in time, moving to the nearest new frame. Drawings are never
/// dropped: where there are more cels than frames, each keeps one frame and pushes the next.
fn set_rate(p: &mut Project, rate: Rate) {
    p.rate = rate;
    let snap = |t: Tick| rate.frames(rate.nearest(t));
    let fit = |start: Tick, end: Tick, free: Tick| {
        let start = snap(start).max(free);
        (start, snap(end).max(start + rate.frame()))
    };
    for layer in p.timelines_mut().flat_map(|t| &mut t.layers) {
        let mut free = Tick::ZERO;
        for item in &mut Arc::make_mut(layer).items {
            let was = item.start;
            let (start, mut end) = fit(item.start, item.end(), free);
            if let Kind::Group(cels) = &mut item.kind {
                let mut free = start;
                for c in cels.iter_mut() {
                    let (s, e) = fit(was + c.at, was + c.at + c.len, free);
                    (c.at, c.len, free) = (s - start, e - s, e);
                }
                end = end.max(free);
            }
            if let Kind::Instance(i) = &mut item.kind {
                i.offset = snap(i.offset);
                for k in &mut i.keys {
                    k.at = snap(was + k.at) - start;
                }
                i.keys.dedup_by_key(|k| k.at);
            }
            (item.start, item.len, free) = (start, end - start, end);
        }
    }
}
