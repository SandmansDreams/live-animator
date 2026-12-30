//! Every change to a project. Menus, shortcuts, dragging and later scripting all use this list.
//!
//! A command never edits the project it is given. It returns a changed copy, so a drag can show
//! its result as it goes and only becomes an undo step when it ends.

use crate::project::{Cel, Color, Drawing, Id, Item, Kind, Layer, Project, Shape, Timeline};
use crate::settings::{self, Value};
use crate::time::{Rate, Tick};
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
    /// Adds to the drawing showing at `frame`, making a cel if there's none.
    AddShape { layer: Id, frame: i64, hold: i64, shape: Shape },
    SetRate(Rate),
    SetStage(u32, u32),
    SetBackground(Color),
    /// `None` goes back to the user's own setting.
    SetSetting { key: String, value: Option<Value> },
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
}

type Outcome = Result<Done, Refused>;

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
            Command::AddShape { .. } => "Add Shape",
            Command::SetRate(_) => "Change Frame Rate",
            Command::SetStage(..) => "Change Stage Size",
            Command::SetBackground(_) => "Change Background",
            Command::SetSetting { .. } => "Change Project Setting",
        }
    }

    pub fn apply(&self, project: &Project) -> Outcome {
        let mut p = project.clone();
        let rate = p.rate;
        let mut items = Vec::new();
        let mut frame = None;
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
            _ => {
                let main = Arc::make_mut(&mut p.main);
                match self {
                    Command::AddLayer { above } => add_layer(main, *above),
                    Command::DeleteLayer(id) => {
                        let n = place(main, *id)?;
                        if main.layers.len() == 1 {
                            return Err(Refused("A timeline needs at least one layer."));
                        }
                        main.layers.remove(n);
                    }
                    Command::RenameLayer { layer, name } => {
                        let name = name.trim();
                        if name.is_empty() {
                            return Err(Refused("A layer needs a name."));
                        }
                        layer_mut(main, *layer)?.name = name.to_owned();
                    }
                    Command::MoveLayer { layer, to } => {
                        let l = main.layers.remove(place(main, *layer)?);
                        main.layers.insert((*to).min(main.layers.len()), l);
                    }
                    Command::HideLayer { layer, hidden } => layer_mut(main, *layer)?.hidden = *hidden,
                    Command::NewCel { layer, frame: at, hold, copy } => {
                        let (id, to) = new_cel(layer_mut(main, *layer)?, rate, *at, *hold, *copy)?;
                        items.push(id);
                        frame = Some(to);
                    }
                    Command::DeleteItems(ids) => {
                        take(main, ids)?;
                    }
                    Command::MoveItems { items: ids, frames, layers, insert } => {
                        items = move_items(main, rate, ids, *frames, *layers, *insert)?;
                    }
                    Command::ResizeItem { item, edge, frames } => {
                        resize(main, rate, *item, *edge, *frames)?;
                        items.push(*item);
                    }
                    Command::Group(ids) => items = group(main, ids)?,
                    Command::Ungroup(ids) => items = ungroup(main, ids)?,
                    Command::AddShape { layer, frame, hold, shape } => {
                        items.push(add_shape(layer_mut(main, *layer)?, rate, *frame, *hold, shape)?);
                    }
                    Command::SetRate(_) | Command::SetStage(..) | Command::SetBackground(_) | Command::SetSetting { .. } => {}
                }
            }
        }
        Ok(Done { project: p, items, frame })
    }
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
                Kind::Cel(_) => item.len,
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
                Kind::Cel(_) => item.len,
                Kind::Group(cels) => end_cel(cels.first()),
            };
            let by = by.min(room - one).max(Tick::ZERO - item.start);
            item.start = item.start + by;
            item.len = item.len - by;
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

fn add_shape(layer: &mut Layer, rate: Rate, frame: i64, hold: i64, shape: &Shape) -> Result<Id, Refused> {
    if layer.hidden {
        return Err(Refused("That layer is hidden. Show it before drawing on it."));
    }
    let t = rate.frames(frame.max(0));
    if layer.items.iter().find_map(|i| i.drawing_at(t)).is_none() {
        new_cel(layer, rate, frame, hold, false)?;
    }
    let item = layer.items.iter_mut().find(|i| i.contains(t)).ok_or(GONE)?;
    let id = item.id;
    let local = t - item.start;
    let drawing = match &mut item.kind {
        Kind::Cel(d) => d,
        Kind::Group(cels) => cels.iter_mut().find(|c| c.at <= local && local < c.at + c.len).map(|c| &mut c.drawing).ok_or(GONE)?,
    };
    let mut shapes = drawing.shapes().to_vec();
    shapes.push(shape.clone());
    *drawing = Arc::new(Drawing::new(shapes));
    Ok(id)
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
    for layer in &mut Arc::make_mut(&mut p.main).layers {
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
            (item.start, item.len, free) = (start, end - start, end);
        }
    }
}
