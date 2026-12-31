//! Arranging items on layers: moving, trimming, stretching, splitting and linking them.

use crate::command::{Edge, GONE, Refused};
use crate::clip::{Clip, Media, MediaKind, tidy};
use crate::effects::Effect;
use crate::project::{Cel, Id, Item, Kind, Layer, Project, Timeline};
use crate::time::{Rate, Tick};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What arranging needs to know about the rest of the project.
pub(crate) struct Around {
    pub rate: Rate,
    pub media: Vec<Arc<Media>>,
}

fn is_clip(item: &Item) -> bool {
    matches!(item.kind, Kind::Clip(_))
}

// ----- links --------------------------------------------------------------------------------------

/// These items and everything linked to them.
pub(crate) fn linked(t: &Timeline, ids: &[Id]) -> Vec<Id> {
    let all = || t.layers.iter().flat_map(|l| &l.items);
    let picked: HashSet<Id> = ids.iter().copied().collect();
    let links: HashSet<Id> = all().filter(|i| picked.contains(&i.id)).filter_map(|i| i.link).collect();
    if links.is_empty() {
        return ids.to_vec();
    }
    all().filter(|i| picked.contains(&i.id) || i.link.is_some_and(|l| links.contains(&l))).map(|i| i.id).collect()
}

/// Links items to each other. Cels on the same layer become a frame group.
pub(crate) fn link(t: &mut Timeline, ids: &[Id]) -> Result<Vec<Id>, Refused> {
    let ids = linked(t, ids);
    let (ids, grouped) = group_loose(t, ids)?;
    let new = (ids.len() > 1).then(Id::new);
    if new.is_none() && !grouped {
        return Err(Refused("Select two or more items to link them."));
    }
    each(t, &ids, |i| i.link = new);
    Ok(ids)
}

/// Groups any of these cels that are on the same layer as each other. Returns what to use in place
/// of the list, and whether it changed.
pub(crate) fn group_loose(t: &mut Timeline, mut ids: Vec<Id>) -> Result<(Vec<Id>, bool), Refused> {
    let loose = |i: &&Item| ids.contains(&i.id) && !i.cels().is_empty();
    if !t.layers.iter().any(|l| l.items.iter().filter(loose).count() > 1) {
        return Ok((ids, false));
    }
    let cels: Vec<Id> = t.layers.iter().flat_map(|l| &l.items).filter(loose).map(|i| i.id).collect();
    let made = group(t, &cels)?;
    ids.retain(|id| t.item(*id).is_some());
    ids.extend(made);
    Ok((ids, true))
}

/// Unlinks these items from everything.
pub(crate) fn unlink(t: &mut Timeline, ids: &[Id]) -> Result<Vec<Id>, Refused> {
    let all = linked(t, ids);
    if !t.find_all(&all).iter().any(|(_, i)| i.link.is_some()) {
        return Err(Refused("Select something that's linked to unlink it."));
    }
    each(t, &all, |i| i.link = None);
    Ok(ids.to_vec())
}

fn each(t: &mut Timeline, ids: &[Id], mut change: impl FnMut(&mut Item)) {
    let ids: HashSet<Id> = ids.iter().copied().collect();
    for layer in t.layers.iter_mut().filter(|l| l.items.iter().any(|i| ids.contains(&i.id))) {
        Arc::make_mut(layer).items.iter_mut().filter(|i| ids.contains(&i.id)).for_each(&mut change);
    }
}

/// An item left on its own isn't linked to anything.
pub(crate) fn tidy_links(p: &mut Project) {
    let mut count: HashMap<Id, usize> = HashMap::new();
    for link in p.items().filter_map(|i| i.link) {
        *count.entry(link).or_default() += 1;
    }
    let alone = |i: &Item| i.link.is_some_and(|l| count.get(&l) == Some(&1));
    if p.items().any(alone) {
        for layer in p.timelines_mut().flat_map(|t| &mut t.layers).filter(|l| l.items.iter().any(alone)) {
            Arc::make_mut(layer).items.iter_mut().filter(|i| alone(i)).for_each(|i| i.link = None);
        }
    }
}

/// Removes transitions between items that don't touch any more.
pub(crate) fn tidy_transitions(p: &mut Project) {
    let lost = |items: &[Item], n: usize| items[n].into.is_some() && n.checked_sub(1).is_none_or(|b| items[b].end() != items[n].start);
    for layer in p.timelines_mut().flat_map(|t| &mut t.layers) {
        let gone: Vec<usize> = (0..layer.items.len()).filter(|n| lost(&layer.items, *n)).collect();
        for n in gone {
            Arc::make_mut(layer).items[n].into = None;
        }
    }
}

// ----- taking out and putting in ------------------------------------------------------------------

/// Removes items, and whatever they're linked to, and returns them with the layer each was on.
pub(crate) fn take(t: &mut Timeline, ids: &[Id]) -> Result<Vec<(usize, Item)>, Refused> {
    let ids: HashSet<Id> = linked(t, ids).into_iter().collect();
    let mut taken = Vec::new();
    for (n, layer) in t.layers.iter_mut().enumerate() {
        if layer.items.iter().any(|i| ids.contains(&i.id)) {
            taken.extend(Arc::make_mut(layer).items.extract_if(.., |i| ids.contains(&i.id)).map(|i| (n, i)));
        }
    }
    if taken.is_empty() { Err(GONE) } else { Ok(taken) }
}

/// Empties a stretch of a layer. An item sticking out of both sides becomes two.
fn clear(layer: &mut Layer, from: Tick, to: Tick, rate: Rate) {
    let mut kept = Vec::with_capacity(layer.items.len() + 1);
    for item in layer.items.drain(..) {
        if item.end() <= from || item.start >= to {
            kept.push(item);
            continue;
        }
        let before = item.part(item.start, from, rate);
        let after = item.part(to, item.end(), rate);
        let split = before.is_some() && after.is_some();
        kept.extend(before);
        kept.extend(after.map(|i| if split { Item { id: Id::new(), ..i } } else { i }));
    }
    layer.items = kept;
}

pub(crate) fn put(layer: &mut Layer, item: Item, rate: Rate) {
    clear(layer, item.start, item.end(), rate);
    let n = layer.items.partition_point(|i| i.start < item.start);
    layer.items.insert(n, item);
}

/// The same as putting these in one after another, for items that don't overlap each other.
fn put_all(layer: &mut Layer, mut items: Vec<Item>, rate: Rate) {
    items.sort_by_key(|i| i.start);
    let mut kept = Vec::with_capacity(layer.items.len() + items.len() + 1);
    for item in layer.items.drain(..) {
        let mut rest = Some(item);
        // Only what lands on it. Everything before that ends too soon to matter.
        for new in &items[items.partition_point(|n| rest.as_ref().is_some_and(|r| n.end() <= r.start))..] {
            let Some(old) = rest.take() else { break };
            if new.start >= old.end() {
                rest = Some(old);
                break;
            }
            let before = old.part(old.start, new.start, rate);
            let after = old.part(new.end(), old.end(), rate);
            // One sticking out of both sides becomes two.
            rest = if before.is_some() { after.map(|i| Item { id: Id::new(), ..i }) } else { after };
            kept.extend(before);
        }
        kept.extend(rest);
    }
    kept.append(&mut items);
    kept.sort_by_key(|i| i.start);
    layer.items = kept;
}

/// Makes room on some layers by moving everything from `at` onwards later. Anything linked to what
/// moves goes with it, along with everything after that on its own layer. Items across `at` are
/// split, with whatever they're linked to.
pub(crate) fn open_gap(t: &mut Timeline, rate: Rate, layers: &[usize], at: Tick, len: Tick) {
    let across: Vec<Id> = layers.iter().filter_map(|n| t.layers[*n].item_at(at)).filter(|i| i.start < at).map(|i| i.id).collect();
    split(t, rate, &across, at, false);
    let mut from: HashMap<usize, Tick> = layers.iter().map(|n| (*n, at)).collect();
    loop {
        let moving = |n: usize, i: &Item| from.get(&n).is_some_and(|f| i.start >= *f);
        let links: HashSet<Id> =
            t.layers.iter().enumerate().flat_map(|(n, l)| l.items.iter().filter(move |i| moving(n, i))).filter_map(|i| i.link).collect();
        let mut more = Vec::new();
        for (n, l) in t.layers.iter().enumerate().filter(|(n, _)| !layers.contains(n)) {
            let first = l.items.iter().find(|i| i.link.is_some_and(|k| links.contains(&k))).map(|i| i.start);
            more.extend(first.filter(|s| from.get(&n).is_none_or(|f| s < f)).map(|s| (n, s)));
        }
        if more.is_empty() {
            break;
        }
        from.extend(more);
    }
    let moving = |n: usize, i: &Item| from.get(&n).is_some_and(|f| i.start >= *f);
    let drawings = t.layers.iter().enumerate().any(|(n, l)| l.items.iter().any(|i| moving(n, i) && !is_clip(i)));
    let len = if drawings { rate.round_up(len) } else { len };
    for (n, layer) in t.layers.iter_mut().enumerate() {
        if layer.items.iter().any(|i| moving(n, i)) {
            Arc::make_mut(layer).items.iter_mut().filter(|i| moving(n, i)).for_each(|i| i.start = i.start + len);
        }
    }
}

// ----- moving -------------------------------------------------------------------------------------

/// Only the items named change layer. Whatever they're linked to keeps its layer and moves in time
/// with them.
pub(crate) fn move_items(t: &mut Timeline, rate: Rate, ids: &[Id], by: Tick, layers: isize, insert: bool) -> Result<Vec<Id>, Refused> {
    let mut moved = take(t, ids)?;
    // The whole selection stops together at the start of the timeline and at the outer layers.
    let earliest = moved.iter().map(|(_, i)| i.start).min().unwrap_or_default();
    let by = if moved.iter().all(|(_, i)| is_clip(i)) {
        by.max(Tick::ZERO - earliest)
    } else {
        rate.frames(rate.nearest(by).max(-rate.frame_at(earliest)))
    };
    for (_, i) in &mut moved {
        i.start = i.start + by;
    }
    let picked: HashSet<Id> = ids.iter().copied().collect();
    let named = |i: &Item| picked.contains(&i.id);
    let rows = || moved.iter().filter(|(_, i)| named(i)).map(|(n, _)| *n as isize);
    let (top, bottom) = (rows().min().unwrap_or(0), rows().max().unwrap_or(0));
    let down = layers.clamp(-top, t.layers.len() as isize - 1 - bottom);
    let landing = |n: usize, i: &Item| if named(i) { (n as isize + down) as usize } else { n };
    // Linked items can't land on each other.
    let mut places: Vec<(usize, Tick, Tick)> = moved.iter().map(|(n, i)| (landing(*n, i), i.start, i.end())).collect();
    places.sort_unstable();
    let clash = places.windows(2).any(|w| w[0].0 == w[1].0 && w[1].1 < w[0].2);
    if !clash {
        let rows: Vec<usize> = moved.iter().map(|(n, i)| landing(*n, i)).collect();
        moved.iter_mut().zip(rows).for_each(|((n, _), row)| *n = row);
    }
    if insert {
        make_room(t, rate, &moved);
    }
    let done = moved.iter().map(|(_, i)| i.id).filter(|id| picked.contains(id)).collect();
    let mut rows: HashMap<usize, Vec<Item>> = HashMap::new();
    for (n, i) in moved {
        rows.entry(n).or_default().push(i);
    }
    for (n, items) in rows {
        put_all(Arc::make_mut(&mut t.layers[n]), items, rate);
    }
    Ok(done)
}

pub(crate) fn make_room(t: &mut Timeline, rate: Rate, items: &[(usize, Item)]) {
    let from = items.iter().map(|(_, i)| i.start).min().unwrap_or_default();
    let to = items.iter().map(|(_, i)| i.end()).max().unwrap_or_default();
    let mut layers: Vec<usize> = items.iter().map(|(n, _)| *n).collect();
    layers.sort_unstable();
    layers.dedup();
    open_gap(t, rate, &layers, from, to - from);
}

// ----- trimming and stretching --------------------------------------------------------------------

fn edge_of(item: &Item, edge: Edge) -> Tick {
    if edge == Edge::Start { item.start } else { item.end() }
}

/// Takes out an item and the linked ones that share the edge being dragged. The item itself comes
/// first.
fn take_edge(t: &mut Timeline, id: Id, edges: &[Edge], fits: impl Fn(&Item) -> bool) -> Result<Vec<(usize, Item)>, Refused> {
    let main = t.item(id).ok_or(GONE)?.1.clone();
    let same = |i: &Item| i.id == id || (i.link.is_some() && i.link == main.link && fits(i) && edges.iter().all(|e| edge_of(i, *e) == edge_of(&main, *e)));
    let mut taken = Vec::new();
    for (n, layer) in t.layers.iter_mut().enumerate() {
        if layer.items.iter().any(same) {
            taken.extend(Arc::make_mut(layer).items.extract_if(.., |i| same(i)).map(|i| (n, i)));
        }
    }
    taken.sort_by_key(|(_, i)| i.id != id);
    Ok(taken)
}

/// How fast an item plays. Drawings, titles and images have no speed, so they just last longer.
fn speed_of(item: &Item, around: &Around) -> Option<f64> {
    match &item.kind {
        Kind::Clip(c) if !around.media.iter().any(|m| m.id == c.media && m.kind == MediaKind::Image) => Some(c.speed),
        Kind::Instance(i) => Some(i.speed),
        _ => None,
    }
}

/// How much longer an item can get before it, or anything linked to it, runs into something.
pub(crate) fn room_after(t: &Timeline, id: Id) -> Tick {
    let ids = linked(t, &[id]);
    let after = |l: &Arc<Layer>| {
        let end = l.items.iter().filter(|i| ids.contains(&i.id)).map(Item::end).max()?;
        l.items.iter().find(|i| i.start >= end).map(|i| i.start - end)
    };
    t.layers.iter().filter_map(after).min().unwrap_or(Tick(i64::MAX))
}

/// Moves an edge. A cel is held longer or shorter, and a clip is trimmed.
pub(crate) fn resize(t: &mut Timeline, around: &Around, id: Id, edge: Edge, by: Tick) -> Result<(), Refused> {
    let rate = around.rate;
    let mut items = take_edge(t, id, &[edge], |_| true)?;
    let mut by = by;
    // Drawings only change by whole frames, and so does anything trimmed with them.
    if let Some((_, i)) = items.iter().find(|(_, i)| !is_clip(i)) {
        let at = edge_of(i, edge);
        by = rate.snap(at + by) - at;
    }
    for (_, i) in &items {
        by = within(i, edge, by, around);
    }
    // Those limits can fall between frames, where a drawing can end but not start.
    if edge == Edge::Start && items.iter().any(|(_, i)| !is_clip(i)) {
        by = Tick(by.0 / rate.frame().0 * rate.frame().0);
    }
    for (n, mut item) in items.drain(..) {
        move_edge(&mut item, edge, by);
        put(Arc::make_mut(&mut t.layers[n]), item, rate);
    }
    Ok(())
}

/// How far an edge can really go.
fn within(item: &Item, edge: Edge, by: Tick, around: &Around) -> Tick {
    let one = around.rate.frame();
    // In a group, only the cel at that edge changes. It keeps at least one frame.
    let room = match &item.kind {
        Kind::Clip(_) => item.len - Clip::SHORTEST.min(item.len),
        Kind::Group(cels) => {
            let cel = if edge == Edge::Start { cels.first() } else { cels.last() };
            cel.map_or(item.len, |c| c.len) - one
        }
        Kind::Cel(_) | Kind::Instance(_) | Kind::Title(_) => item.len - one,
    };
    // One that was cut short can have less than a frame left.
    let room = room.max(Tick::ZERO);
    let by = if edge == Edge::End { by.max(Tick::ZERO - room) } else { by.min(room).max(Tick::ZERO - item.start) };
    let Kind::Clip(c) = &item.kind else { return by };
    // A clip can't play more than its media has. Images last as long as you like.
    let Some(media) = around.media.iter().find(|m| m.id == c.media && m.kind != MediaKind::Image) else { return by };
    match edge {
        Edge::Start => by.max(Tick::ZERO - c.takes(c.from)),
        Edge::End => by.min((c.takes(media.len - c.from) - item.len).max(Tick::ZERO)),
    }
}

fn move_edge(item: &mut Item, edge: Edge, by: Tick) {
    match edge {
        Edge::End => {
            item.len = item.len + by;
            if let Kind::Group(cels) = &mut item.kind
                && let Some(last) = cels.last_mut()
            {
                last.len = last.len + by;
            }
        }
        Edge::Start => {
            item.start = item.start + by;
            item.len = item.len - by;
            match &mut item.kind {
                Kind::Cel(_) => {}
                Kind::Instance(i) => i.start_later(by),
                Kind::Title(t) => t.motion.start_later(by),
                Kind::Clip(c) => c.start_later(by),
                Kind::Group(cels) => {
                    for (k, c) in cels.iter_mut().enumerate() {
                        if k == 0 {
                            c.len = c.len - by;
                        } else {
                            c.at = c.at - by;
                        }
                    }
                }
            }
            if let Some(m) = &mut item.tween {
                m.start_later(by);
            }
            item.effects.iter_mut().for_each(|e| e.times(|at| at - by));
        }
    }
}

/// Makes everything about an item happen faster or slower by dragging one of its edges.
pub(crate) fn stretch(t: &mut Timeline, around: &Around, id: Id, edge: Edge, by: Tick) -> Result<(), Refused> {
    let item = t.item(id).ok_or(GONE)?.1;
    let len = if edge == Edge::End { item.len + by } else { item.len - by };
    set_len(t, around, id, edge, len)
}

/// Sets how fast something plays, keeping where it starts.
pub(crate) fn set_speed(t: &mut Timeline, around: &Around, ids: &[Id], speed: f64) -> Result<(), Refused> {
    if !Clip::SPEEDS.contains(&speed) {
        return Err(Refused("Clips and scenes can play between 10% and 1000% of their normal speed."));
    }
    let mut done = HashSet::new();
    for id in ids {
        let Some((_, item)) = t.item(*id) else { continue };
        let Some(now) = speed_of(item, around) else { continue };
        if done.insert(item.link.unwrap_or(item.id)) {
            let len = Tick((item.len.0 as f64 * now / speed).round() as i64);
            set_len(t, around, *id, Edge::End, len)?;
        }
    }
    if done.is_empty() { Err(Refused("Only videos, sounds and scenes have a speed.")) } else { Ok(()) }
}

/// Gives an item another length by moving one edge, with everything in it spread out to fit. The
/// ones linked to it that start and end with it do the same.
fn set_len(t: &mut Timeline, around: &Around, id: Id, edge: Edge, len: Tick) -> Result<(), Refused> {
    let rate = around.rate;
    let items = take_edge(t, id, &[Edge::Start, Edge::End], |_| true)?;
    let Some((_, first)) = items.first() else { return Err(GONE) };
    let (start, end) = (first.start, first.end());
    // Everything but clips stays on whole frames.
    let whole = items.iter().any(|(_, i)| !is_clip(i));
    let (mut least, mut most) = (if whole { rate.frame() } else { Clip::SHORTEST }, Tick(i64::MAX / 4));
    for (_, i) in &items {
        if let Kind::Group(cels) = &i.kind {
            least = least.max(rate.frames(cels.len() as i64));
        }
        if let Some(speed) = speed_of(i, around) {
            let span = i.len.0 as f64 * speed;
            least = least.max(Tick((span / Clip::SPEEDS.end()).ceil() as i64));
            most = most.min(Tick((span / Clip::SPEEDS.start()) as i64));
        }
    }
    if edge == Edge::Start {
        most = most.min(end);
    }
    let mut len = len.min(most).max(least);
    if whole {
        len = if edge == Edge::End { rate.snap(start + len) - start } else { end - rate.snap(end - len) };
        while len < least {
            len = len + rate.frame();
        }
        while len > most && len - rate.frame() >= least {
            len = len - rate.frame();
        }
    }
    let start = if edge == Edge::End { start } else { end - len };
    if start < Tick::ZERO {
        return Err(Refused("There's no room to make it shorter or longer here."));
    }
    for (n, mut item) in items {
        let has_speed = speed_of(&item, around).is_some();
        spread(&mut item, len, rate, has_speed);
        item.start = start;
        put(Arc::make_mut(&mut t.layers[n]), item, rate);
    }
    Ok(())
}

/// Makes an item `len` long, with everything in it happening at the same part of the way through.
fn spread(item: &mut Item, len: Tick, rate: Rate, has_speed: bool) {
    let by = len.0 as f64 / item.len.0.max(1) as f64;
    let clip = is_clip(item);
    let scaled = |at: Tick| {
        let t = Tick((at.0 as f64 * by).round() as i64);
        if clip { t } else { rate.snap(t) }
    };
    // What happens on the last frame stays on the last frame.
    let last = |len: Tick| rate.round_up(len) - rate.frame();
    let (was_last, now_last) = (last(item.len), last(len));
    item.move_times(|at| if !clip && at == was_last && at > Tick::ZERO { now_last } else { scaled(at) });
    match &mut item.kind {
        Kind::Clip(c) if has_speed => c.speed = tidy(c.speed / by),
        Kind::Instance(i) => i.slow_down(by),
        Kind::Group(cels) => {
            let count = cels.len();
            let whole = rate.count(len);
            let mut free = 0;
            let starts: Vec<i64> = (cels.iter().enumerate())
                .map(|(k, c)| {
                    // Each cel keeps at least a frame, and leaves one for each after it.
                    let at = rate.nearest(scaled(c.at)).min(whole - (count - k) as i64).max(free);
                    free = at + 1;
                    at
                })
                .collect();
            let ends: Vec<i64> = cels.iter().map(|c| rate.nearest(scaled(c.at + c.len))).collect();
            for (k, c) in cels.iter_mut().enumerate() {
                let next = starts.get(k + 1).map_or(len, |n| rate.frames(*n));
                c.at = rate.frames(starts[k]);
                // A gap after it stays a gap, if there's room for one.
                let end = if k + 1 == count { len } else { rate.frames(ends[k].max(starts[k] + 1)).min(next) };
                c.len = end - c.at;
            }
        }
        Kind::Clip(_) | Kind::Cel(_) | Kind::Title(_) => {}
    }
    item.len = len;
}

// ----- splitting ----------------------------------------------------------------------------------

/// Splits items, and whatever they're linked to, at a moment. Returns the later halves. With
/// `nearest`, drawings split at the closest frame, and otherwise at the next one.
pub(crate) fn split(t: &mut Timeline, rate: Rate, ids: &[Id], at: Tick, nearest: bool) -> Vec<Id> {
    let ids: HashSet<Id> = linked(t, ids).into_iter().collect();
    let mut made = Vec::new();
    // What the later halves of each link are linked by.
    let mut later: HashMap<Id, Id> = HashMap::new();
    for layer in &mut t.layers {
        let Some(n) = layer.items.iter().position(|i| ids.contains(&i.id) && i.start < at && at < i.end()) else { continue };
        let item = &layer.items[n];
        let at = if nearest && !is_clip(item) { rate.snap(at) } else { at };
        let (Some(a), Some(b)) = (item.part(item.start, at, rate), item.part(at, item.end(), rate)) else { continue };
        let b = Item { id: Id::new(), link: item.link.map(|l| *later.entry(l).or_insert_with(Id::new)), ..b };
        made.push(b.id);
        Arc::make_mut(layer).items.splice(n..=n, [a, b]);
    }
    // Linked items that were already wholly after the split go with the later halves.
    let after = |i: &Item| i.start >= at && ids.contains(&i.id) && i.link.is_some_and(|l| later.contains_key(&l));
    for layer in t.layers.iter_mut().filter(|l| l.items.iter().any(after)) {
        for i in Arc::make_mut(layer).items.iter_mut().filter(|i| after(i)) {
            i.link = i.link.and_then(|l| later.get(&l).copied());
        }
    }
    made
}

// ----- frame groups -------------------------------------------------------------------------------

pub(crate) fn group(t: &mut Timeline, ids: &[Id]) -> Result<Vec<Id>, Refused> {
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
        if layer.items[first..=last].iter().any(|i| i.cels().is_empty()) {
            return Err(Refused("Frame groups can only hold cels. Make a scene from these instead."));
        }
        if layer.items[first..=last].iter().any(|i| i.tween.is_some()) {
            return Err(Refused("One of those cels already moves by itself. Remove its tween to group it."));
        }
        if layer.items[first..=last].iter().any(|i| !i.effects.is_empty()) {
            return Err(Refused("One of those cels has effects of its own. Remove them to group it."));
        }
        let layer = Arc::make_mut(layer);
        let parts: Vec<Item> = layer.items.drain(first..=last).collect();
        let start = parts[0].start;
        let len = parts[parts.len() - 1].end() - start;
        let link = parts.iter().find_map(|i| i.link);
        let cels = parts.iter().flat_map(|i| i.cels().into_iter().map(move |c| Cel { at: i.start - start + c.at, ..c })).collect();
        // Adding to a group that has a name keeps it.
        let name = parts.iter().map(|i| &i.name).find(|n| !n.is_empty()).cloned().unwrap_or_default();
        let item = Item { name, link, into: parts[0].into, ..Item::new(start, len, Kind::Group(cels)) };
        made.push(item.id);
        layer.items.insert(first, item);
    }
    if made.is_empty() { Err(Refused("Select two or more cels on the same layer to group them.")) } else { Ok(made) }
}

pub(crate) fn ungroup(t: &mut Timeline, ids: &[Id]) -> Result<Vec<Id>, Refused> {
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
                // Each keeps the part of the movement it had.
                let mut tween = item.tween.clone();
                if let Some(m) = &mut tween {
                    m.start_later(c.at);
                }
                let effects = item.effects.iter().map(|e| e.part(c.at, c.at + c.len, item.len)).collect();
                let into = item.into.filter(|_| c.at == Tick::ZERO);
                let cel = Item { tween, effects, into, ..Item::new(item.start + c.at, c.len, Kind::Cel(c.drawing)) };
                made.push(cel.id);
                layer.items.push(cel);
            }
        }
    }
    if made.is_empty() { Err(Refused("Select a frame group to ungroup it.")) } else { Ok(made) }
}

// ----- frame rate ---------------------------------------------------------------------------------

/// Everything keeps its moment in time. Drawings move to the nearest new frame and are never
/// dropped: where there are more cels than frames, each keeps one frame and pushes the next.
/// Clips stay exactly where they are, and only give way where a drawing now overlaps them.
pub(crate) fn set_rate(p: &mut Project, rate: Rate) {
    p.rate = rate;
    for t in p.timelines_mut() {
        t.effects.iter_mut().for_each(|e| e.times(|t| rate.snap(t)));
    }
    for layer in p.timelines_mut().flat_map(|t| &mut t.layers) {
        let mut free = Tick::ZERO;
        Arc::make_mut(layer).effects.iter_mut().for_each(|e| e.times(|t| rate.snap(t)));
        for item in &mut Arc::make_mut(layer).items {
            keep_moment(item, rate, &mut free);
        }
        clips_give_way(&mut Arc::make_mut(layer).items, rate);
    }
}

/// Trims clips where something else now overlaps them.
fn clips_give_way(items: &mut Vec<Item>, rate: Rate) {
    if !items.iter().any(is_clip) {
        return;
    }
    let old = std::mem::take(items);
    for (n, item) in old.iter().enumerate() {
        if is_clip(item) {
            let before = items.last().map_or(Tick::ZERO, Item::end);
            let after = old[n..].iter().find(|i| !is_clip(i)).map_or(Tick(i64::MAX), |i| i.start);
            items.extend(item.part(before, after, rate));
        } else {
            items.push(item.clone());
        }
    }
}

/// Puts an item on the nearest frames of a new rate. Anything but a clip starts at `free` or
/// later, and moves that along.
fn keep_moment(item: &mut Item, rate: Rate, free: &mut Tick) {
    let fit = |start: Tick, end: Tick, free: Tick| {
        let start = rate.snap(start).max(rate.round_up(free));
        (start, rate.snap(end).max(start + rate.frame()))
    };
    let was = item.start;
    item.move_keys(|at| rate.snap(was + at) - was);
    if is_clip(item) {
        return;
    }
    let (start, mut end) = fit(item.start, item.end(), *free);
    if let Kind::Group(cels) = &mut item.kind {
        let mut free = start;
        for c in cels.iter_mut() {
            let (s, e) = fit(was + c.at, was + c.at + c.len, free);
            (c.at, c.len, free) = (s - start, e - s, e);
        }
        end = end.max(free);
    }
    if let Kind::Instance(i) = &mut item.kind {
        i.offset = rate.snap(i.offset);
    }
    item.move_keys(|at| at - (start - was));
    (item.start, item.len, *free) = (start, end - start, end);
}

/// Everything keeps its frame, so it all plays faster or slower. Without `clips`, videos and sounds
/// stay where they are at the speed they had, and so do scenes with nothing else in them.
pub(crate) fn set_rate_keeping_frames(p: &mut Project, rate: Rate, clips: bool) -> Result<(), Refused> {
    let (old, new) = (p.rate.frame().0, rate.frame().0);
    let by = new as f64 / old as f64;
    // Exact for anything that's on a frame.
    let scale = |t: Tick| Tick(((i128::from(t.0) * i128::from(new) * 2 + i128::from(old)).div_euclid(i128::from(old) * 2)) as i64);
    if clips && p.items().filter(|i| p.is_footage(i)).filter_map(Item::clip).any(|c| !Clip::SPEEDS.contains(&tidy(c.speed / by))) {
        return Err(Refused("That would make a clip play too fast or too slowly. Leave the clips as they are instead."));
    }
    let footage: HashSet<Id> = p.items().filter(|i| p.is_footage(i)).map(|i| i.id).collect();
    let footage_scenes = p.footage_scenes();
    let stays = |i: &Item| !clips && (footage.contains(&i.id) || i.instance().is_some_and(|x| footage_scenes.contains(&x.scene)));
    // Effects on a layer or timeline go along with what's on it, unless all of that stays.
    let keep_up = |effects: &mut Vec<Effect>, all_stays: bool| {
        effects.iter_mut().for_each(|e| if all_stays { e.times(|t| rate.snap(t)) } else { e.pace(by, scale) });
    };
    p.rate = rate;
    for t in p.timelines_mut() {
        let mut items = t.layers.iter().flat_map(|l| &l.items).peekable();
        let all_stays = items.peek().is_some() && items.all(stays);
        keep_up(&mut t.effects, all_stays);
        for layer in std::mem::take(&mut t.layers) {
            let mut layer = Arc::unwrap_or_clone(layer);
            let (mut still, mut paced): (Vec<Item>, Vec<Item>) = std::mem::take(&mut layer.items).into_iter().partition(|i| stays(i));
            let mut free = Tick::ZERO;
            still.iter_mut().for_each(|i| keep_moment(i, rate, &mut free));
            clips_give_way(&mut still, rate);
            paced.iter_mut().for_each(|i| pace(i, by, scale, footage.contains(&i.id)));
            let mut effects = layer.effects.clone();
            keep_up(&mut effects, true);
            keep_up(&mut layer.effects, paced.is_empty() && !still.is_empty());
            let mut both: Vec<&Item> = still.iter().chain(&paced).collect();
            both.sort_by_key(|i| i.start);
            // Where they'd land on each other, the clips get a layer of their own, so nothing is cut.
            let apart = both.windows(2).any(|w| w[0].end() > w[1].start).then(|| Layer {
                items: std::mem::take(&mut still),
                hidden: layer.hidden,
                guide: layer.guide,
                effects,
                ..Layer::new(format!("{} clips", layer.name))
            });
            layer.items = still.into_iter().chain(paced).collect();
            layer.items.sort_by_key(|i| i.start);
            t.layers.push(Arc::new(layer));
            t.layers.extend(apart.map(Arc::new));
        }
    }
    Ok(())
}

/// Makes everything about an item take `by` times as long. `scale` does the same to a moment, but
/// exactly.
fn pace(item: &mut Item, by: f64, scale: impl Fn(Tick) -> Tick, has_speed: bool) {
    let (was, start, end) = (item.start, scale(item.start), scale(item.end()));
    let inside = |at: Tick| scale(was + at) - start;
    item.move_times(inside);
    item.effects.iter_mut().for_each(|e| e.fade_over(by));
    match &mut item.kind {
        Kind::Group(cels) => {
            for c in cels {
                let (s, e) = (inside(c.at), inside(c.at + c.len));
                (c.at, c.len) = (s, e - s);
            }
        }
        Kind::Instance(i) => i.offset = scale(i.offset),
        Kind::Clip(c) if has_speed => c.speed = tidy(c.speed / by),
        Kind::Clip(_) | Kind::Cel(_) | Kind::Title(_) => {}
    }
    if let Some(x) = &mut item.into {
        x.len = scale(x.len);
    }
    (item.start, item.len) = (start, (end - start).max(Tick(1)));
}

impl Project {
    /// Whether an item is a video or a sound. Images are clips too, but they have no speed.
    pub fn is_footage(&self, item: &Item) -> bool {
        item.clip().is_some_and(|c| self.media(c.media).is_none_or(|m| m.kind != MediaKind::Image))
    }

    /// The scenes that hold videos and sounds, and nothing else.
    fn footage_scenes(&self) -> HashSet<Id> {
        let mut found = HashSet::new();
        loop {
            let more: Vec<Id> = self.scenes.iter().filter(|s| !found.contains(&s.id)).filter(|s| {
                let mut items = s.timeline.layers.iter().flat_map(|l| &l.items).peekable();
                items.peek().is_some() && items.all(|i| self.is_footage(i) || i.instance().is_some_and(|x| found.contains(&x.scene)))
            }).map(|s| s.id).collect();
            if more.is_empty() {
                return found;
            }
            found.extend(more);
        }
    }

    /// Whether any video or sound is linked to something else, or is in a scene with it. If only one
    /// of them changes speed, they don't line up any more.
    pub fn has_tied_footage(&self) -> bool {
        let links = |footage: bool| -> HashSet<Id> { self.items().filter(|i| self.is_footage(i) == footage).filter_map(|i| i.link).collect() };
        let alone = self.footage_scenes();
        let mixed = |s: &Arc<crate::scene::Scene>| !alone.contains(&s.id) && s.timeline.layers.iter().flat_map(|l| &l.items).any(|i| self.is_footage(i));
        !links(true).is_disjoint(&links(false)) || self.scenes.iter().any(mixed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::{Part, Sound};

    /// What a layer holds, without the ids, which are new for the later half of anything cut in two.
    fn holds(l: &Layer) -> Vec<(Tick, Tick, Tick)> {
        l.items.iter().map(|i| (i.start, i.len, i.clip().unwrap().from)).collect()
    }

    #[test]
    fn putting_many_in_at_once_is_the_same_as_one_by_one() {
        let rate = Rate::whole(24).unwrap();
        let mut chance = fastrand::Rng::with_seed(7);
        let mut row = |most: i64, gap: i64, media: Id| -> Vec<Item> {
            let mut at = 0;
            (0..chance.i64(1..most))
                .map(|_| {
                    let (start, len) = (at + chance.i64(0..gap), chance.i64(1..9));
                    at = start + len;
                    Item::new(rate.frames(start), rate.frames(len), Kind::Clip(Clip { media, from: Tick::ZERO, speed: 1.0, part: Part::Sound(Sound::default()) }))
                })
                .collect()
        };
        for _ in 0..2000 {
            let old = Layer { items: row(12, 4, Id::new()), ..Layer::new("Old") };
            let new = row(8, 12, Id::new());
            let (mut a, mut b) = (old.clone(), old);
            for i in &new {
                put(&mut a, i.clone(), rate);
            }
            put_all(&mut b, new, rate);
            assert_eq!(holds(&a), holds(&b));
            let ids: HashSet<Id> = b.items.iter().map(|i| i.id).collect();
            assert_eq!(ids.len(), b.items.len(), "two items share an id");
        }
    }
}
