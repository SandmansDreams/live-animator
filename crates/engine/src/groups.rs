//! Shape groups and point groups.
//!
//! A drawing is always one flat list of shapes, from the bottom to the top. A shape group is only a
//! name that some of them share, so nothing that draws or exports has to know about it. The shapes of
//! a group are next to each other in the list, and any that are loose come before the groups with
//! them.

use crate::command::Refused;
use crate::project::{Id, Shape, Tie};
use geom::planar::SNAP;
use geom::Vec2;
use std::collections::HashMap;
use std::ops::Range;

/// The loose shapes of one group taken out of a drawing, or the ones that aren't in any. These are
/// the only ones that merge with each other.
pub(crate) struct Level {
    pub(crate) loose: Vec<Shape>,
    rest: Vec<Shape>,
    /// Where in the rest they go back.
    at: usize,
}

impl Level {
    pub(crate) fn of(shapes: &[Shape], inside: &[Id]) -> Level {
        // One that's new goes on top of everything in the group it's in.
        let on_top = || (0..inside.len()).rev().find_map(|n| shapes.iter().rposition(|s| s.groups.starts_with(&inside[..n]))).map_or(0, |n| n + 1);
        let at = shapes.iter().position(|s| s.groups.starts_with(inside)).unwrap_or_else(on_top);
        let (loose, rest) = shapes.iter().cloned().partition(|s| s.groups == inside);
        Level { loose, rest, at }
    }
    pub(crate) fn put(mut self, loose: Vec<Shape>) -> Vec<Shape> {
        self.rest.splice(self.at..self.at, loose);
        self.rest
    }
}

/// A drawing being changed one group at a time, and which of its shapes are the new ones.
pub(crate) struct Changing {
    pub(crate) shapes: Vec<Shape>,
    pub(crate) marked: Vec<usize>,
}

impl Changing {
    pub(crate) fn new(shapes: &[Shape]) -> Changing {
        Changing { shapes: shapes.to_vec(), marked: Vec::new() }
    }
    /// Puts other shapes in place of the loose ones of a group. `change` says which are new.
    pub(crate) fn level(&mut self, inside: &[Id], change: impl FnOnce(&[Shape]) -> (Vec<Shape>, Vec<usize>)) {
        let level = Level::of(&self.shapes, inside);
        let (new, marked) = change(&level.loose);
        let (at, more) = (level.at, new.len());
        let was = std::mem::take(&mut self.marked);
        let moved = was.into_iter().map(|n| {
            let n = self.shapes[..n].iter().filter(|s| s.groups != inside).count();
            if n < at { n } else { n + more }
        });
        self.marked = moved.chain(marked.into_iter().map(|n| at + n)).collect();
        self.shapes = level.put(new);
    }
    pub(crate) fn done(mut self) -> (Vec<Shape>, Vec<usize>) {
        self.marked.sort_unstable();
        (self.shapes, self.marked)
    }
}

/// The groups that some shapes are loose in, in order.
pub(crate) fn levels<'a>(shapes: impl IntoIterator<Item = &'a Shape>) -> Vec<Vec<Id>> {
    let mut all: Vec<Vec<Id>> = Vec::new();
    for s in shapes {
        if !all.contains(&s.groups) {
            all.push(s.groups.clone());
        }
    }
    all
}

// ----- shape groups -------------------------------------------------------------------------------

/// Copies of the shapes that are loose in a group, or in none.
pub fn loose(shapes: &[Shape], inside: &[Id]) -> Vec<Shape> {
    shapes.iter().filter(|s| s.groups == inside).cloned().collect()
}

/// How much of the way into some groups a shape is too.
pub fn shared<'a>(inside: &'a [Id], shape: &Shape) -> &'a [Id] {
    let same = inside.iter().zip(&shape.groups).take_while(|(a, b)| a == b).count();
    &inside[..same]
}

/// What a click on a shape takes from inside a group: the whole group it's in there, or only the
/// shape if it's loose.
pub fn unit(shapes: &[Shape], shape: usize, inside: &[Id]) -> Vec<usize> {
    match shapes.get(shape).and_then(|s| s.groups.get(..=inside.len())) {
        Some(group) if group.starts_with(inside) => (0..shapes.len()).filter(|n| shapes[*n].groups.starts_with(group)).collect(),
        _ => vec![shape],
    }
}

/// The shape that a click at a place is on, topmost first, from inside a group. Being near a group
/// isn't being on it if there's something right there.
pub fn hit(shapes: &[Shape], at: Vec2, reach: f32, inside: &[Id]) -> Option<usize> {
    let near = crate::art::hit(shapes, at, reach)?;
    if shapes[near].groups == inside {
        return Some(near);
    }
    crate::art::hit(shapes, at, 0.0).or(Some(near))
}

/// How a drawing divides around a group: what's outside it and underneath, what's loose in it, the
/// groups in it, and what's outside it and on top.
pub fn around(shapes: &[Shape], inside: &[Id]) -> [Range<usize>; 4] {
    let within = |s: &Shape| s.groups.starts_with(inside);
    let from = shapes.iter().position(within).unwrap_or(shapes.len());
    let to = shapes.iter().rposition(within).map_or(from, |n| n + 1);
    let loose = from + shapes[from..to].iter().take_while(|s| s.groups == inside).count();
    [0..from, from..loose, loose..to, to..shapes.len()]
}

/// The groups that some shapes make up there, and how many of the shapes are loose.
pub fn count(shapes: &[Shape], picked: &[usize], inside: &[Id]) -> (Vec<Id>, usize) {
    let (mut groups, mut loose) = (Vec::new(), 0);
    for s in picked.iter().filter_map(|n| shapes.get(*n)) {
        match s.groups.get(inside.len()) {
            Some(g) if !groups.contains(g) => groups.push(*g),
            Some(_) => {}
            None => loose += 1,
        }
    }
    (groups, loose)
}

/// Groups shapes. They're all inside the first `depth` groups of the first one, and stay in them.
pub(crate) fn group(old: &[Shape], picked: &[usize], depth: usize) -> Result<(Vec<Shape>, Vec<usize>), Refused> {
    let inside = inside_of(old, picked, depth)?;
    if let (groups, 0) = count(old, picked, &inside)
        && groups.len() == 1
    {
        return Err(Refused("That's a group already."));
    }
    let id = Id::new();
    let with = |s: &Shape| {
        let mut s = s.clone();
        s.groups.insert(depth, id);
        s
    };
    let rest = crate::art::without(old, picked);
    if !rest.iter().any(|s| s.groups.starts_with(&inside)) {
        // Everything there was, so it's where it was.
        return Ok((old.iter().enumerate().map(|(n, s)| if picked.contains(&n) { with(s) } else { s.clone() }).collect(), sorted(picked)));
    }
    let new: Vec<Shape> = sorted(picked).into_iter().map(|n| with(&old[n])).collect();
    Ok(crate::art::add(&rest, &new))
}

/// Takes groups apart. What was loose in them merges with whatever it's on.
pub(crate) fn ungroup(old: &[Shape], picked: &[usize], depth: usize) -> Result<(Vec<Shape>, Vec<usize>), Refused> {
    inside_of(old, picked, depth)?;
    let mut any = false;
    let without = |s: &Shape| {
        let mut s = s.clone();
        if s.groups.len() > depth {
            s.groups.remove(depth);
            any = true;
        }
        s
    };
    let new: Vec<Shape> = sorted(picked).into_iter().map(|n| &old[n]).map(without).collect();
    if !any {
        return Err(Refused("That isn't a group."));
    }
    Ok(crate::art::add(&crate::art::without(old, picked), &new))
}

/// Takes shapes out of the groups that aren't coming along whole.
pub(crate) fn out_of(rest: &[Shape], mut shapes: Vec<Shape>) -> Vec<Shape> {
    let stays = |g: &Id| rest.iter().any(|s| s.groups.contains(g));
    shapes.iter_mut().for_each(|s| s.groups.retain(|g| !stays(g)));
    shapes
}

fn inside_of(old: &[Shape], picked: &[usize], depth: usize) -> Result<Vec<Id>, Refused> {
    const NOTHING: Refused = Refused("Select some artwork first.");
    let inside = picked.first().and_then(|n| old.get(*n)?.groups.get(..depth)).ok_or(NOTHING)?.to_vec();
    if picked.iter().any(|n| old.get(*n).is_none_or(|s| !s.groups.starts_with(&inside))) {
        return Err(Refused("Those are in different groups."));
    }
    Ok(inside)
}

fn sorted(picked: &[usize]) -> Vec<usize> {
    let mut all = picked.to_vec();
    all.sort_unstable();
    all.dedup();
    all
}

/// Copies of shapes to put somewhere else, inside other groups. Their own groups are new ones, or
/// they'd join the ones they were copied from.
pub fn copies(shapes: &[Shape], inside: &[Id]) -> Vec<Shape> {
    let mut new: HashMap<Id, Id> = HashMap::new();
    let mut fresh = |id: Id| *new.entry(id).or_insert_with(Id::new);
    let copy = |s: &Shape| Shape {
        groups: inside.iter().copied().chain(s.groups.iter().map(|g| fresh(*g)).collect::<Vec<_>>()).collect(),
        ties: s.ties.iter().map(|t| Tie { group: fresh(t.group), ..*t }).collect(),
        ..s.clone()
    };
    shapes.iter().map(copy).collect()
}

// ----- point groups -------------------------------------------------------------------------------

fn same(a: Vec2, b: Vec2) -> bool {
    a.distance(b) <= SNAP
}

/// Every point of some shapes that can be dragged, once for each place.
pub fn points(shapes: &[Shape]) -> Vec<Vec2> {
    // By which square of a grid they're in, so there are only a few to compare with.
    let mut seen: HashMap<(i32, i32), Vec<Vec2>> = HashMap::new();
    let mut all = Vec::new();
    for s in shapes {
        let mut path = s.path.clone();
        path.close_explicitly();
        for (_, p) in path.editable_anchors() {
            let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
            let near = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (x.saturating_add(dx), y.saturating_add(dy))));
            if near.filter_map(|k| seen.get(&k)).flatten().any(|q| same(*q, p)) {
                continue;
            }
            seen.entry((x, y)).or_default().push(p);
            all.push(p);
        }
    }
    all
}

/// Some points, and the ones that are grouped with them.
pub fn together(shapes: &[Shape], points: &[Vec2]) -> Vec<Vec2> {
    let ties: Vec<Tie> = shapes.iter().flat_map(|s| s.ties.iter().copied()).collect();
    let mut all = points.to_vec();
    let mut n = 0;
    while n < all.len() {
        let here = all[n];
        for group in ties.iter().filter(|t| same(t.at, here)).map(|t| t.group) {
            for t in ties.iter().filter(|t| t.group == group) {
                if !all.iter().any(|p| same(*p, t.at)) {
                    all.push(t.at);
                }
            }
        }
        n += 1;
    }
    all
}

/// Groups points of what's loose in a group, or takes them out of their groups.
pub(crate) fn tie(shapes: &[Shape], points: &[Vec2], tie: bool, inside: &[Id]) -> Result<Vec<Shape>, Refused> {
    let level = Level::of(shapes, inside);
    let new = tie_points(&level.loose, points, tie)?;
    Ok(level.put(new))
}

/// Groups points, taking them out of any group they were in. Without `tie`, that's all it does.
fn tie_points(shapes: &[Shape], points: &[Vec2], tie: bool) -> Result<Vec<Shape>, Refused> {
    if tie && points.len() < 2 {
        return Err(Refused("Select two or more points to group them."));
    }
    let id = Id::new();
    let mut found = 0;
    let changed = shapes.iter().map(|s| {
        let mut s = s.clone();
        let had = s.ties.len();
        s.ties.retain(|t| !points.iter().any(|p| same(*p, t.at)));
        found += had - s.ties.len();
        if tie {
            let own = self::points(std::slice::from_ref(&s));
            s.ties.extend(own.into_iter().filter(|q| points.iter().any(|p| same(*p, *q))).map(|at| Tie { at, group: id }));
            found += s.ties.len();
        }
        s
    });
    let changed = changed.collect();
    if found == 0 { Err(Refused(if tie { "Those points aren't there any more." } else { "Those points aren't grouped." })) } else { Ok(changed) }
}

/// Finds the points of groups again on shapes that came out of a merge.
pub(crate) fn carry_ties(ties: &[Tie], onto: &mut Shape) {
    /// A merge can move a point a little.
    const NEAR: f32 = 0.6;
    let area = onto.path.bounds().inflate(NEAR);
    let near: Vec<Tie> = ties.iter().filter(|t| area.contains(t.at)).copied().collect();
    if near.is_empty() {
        return;
    }
    let own = points(std::slice::from_ref(onto));
    for t in near {
        let closest = own.iter().min_by(|a, b| a.distance(t.at).total_cmp(&b.distance(t.at)));
        if let Some(at) = closest.copied().filter(|p| p.distance(t.at) <= NEAR)
            && !onto.ties.iter().any(|o| o.group == t.group && same(o.at, at))
        {
            onto.ties.push(Tie { at, group: t.group });
        }
    }
}
