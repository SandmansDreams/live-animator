//! What drawing does to the shapes in a cel. Shapes in one drawing merge with and cut into each
//! other, as in Flash, unless they're in different groups. The loose shapes of a group, or of none,
//! are its fills first and its lines after them. See [`groups`].

use crate::command::Refused;
use crate::corners::{self, Curves};
use crate::groups::{self, Changing, Level};
use crate::project::{Id, Paint, Shape, Tie};
use geom::planar::{self, Item, SNAP};
use geom::{Affine, FillRule, Path, Rect, Vec2, polygons, raw};

pub const RULE: FillRule = FillRule::EvenOdd;
/// Merging declines when two edges leave a crossing almost on top of each other. Moving the new
/// shape by a fraction of a pixel nearly always gets past it.
const TRIES: usize = 12;

struct Piece {
    shape: Shape,
    /// Which of the shapes going in it came from.
    from: usize,
    /// Inside the cutter.
    inside: bool,
}

pub(crate) fn meet(a: &Rect, b: &Rect) -> bool {
    a.min.x <= b.max.x + 1.0 && b.min.x <= a.max.x + 1.0 && a.min.y <= b.max.y + 1.0 && b.min.y <= a.max.y + 1.0
}

/// Merges shapes that are all in the same group.
fn planar(shapes: &[Shape], cutter: Option<&Path>) -> Option<Vec<Piece>> {
    let ties: Vec<Tie> = shapes.iter().flat_map(|s| s.ties.iter().copied()).collect();
    let mut styles: Vec<(&Paint, Option<f32>)> = Vec::new();
    let numbers: Vec<u32> = shapes
        .iter()
        .map(|s| {
            let style = (&s.paint, s.width);
            let n = styles.iter().position(|k| *k == style).unwrap_or_else(|| {
                styles.push(style);
                styles.len() - 1
            });
            n as u32
        })
        .collect();
    let items: Vec<Item> = shapes
        .iter()
        .zip(&numbers)
        .map(|(s, n)| {
            let line = s.width.is_some();
            Item { path: &s.path, fill: (!line).then_some(*n), fill_rule: RULE, stroke: line.then_some(*n) }
        })
        .collect();
    let merged = match cutter {
        Some(c) => planar::merge_cut(&items, c)?,
        None => planar::merge(&items)?,
    };
    let pieces = merged.fills.into_iter().chain(merged.strokes);
    Some(
        pieces
            .filter(|p| !p.path.is_empty())
            .filter_map(|p| {
                let (paint, width) = *styles.get(p.style as usize)?;
                let mut shape = Shape { width, groups: shapes.get(p.item)?.groups.clone(), ..Shape::fill(p.path, paint.clone()) };
                groups::carry_ties(&ties, &mut shape);
                Some(Piece { shape, from: p.item, inside: p.inside })
            })
            .collect(),
    )
}

/// Tries a merge, then again with the new part moved by up to a third of a pixel.
fn nudged<T>(mut merge: impl FnMut(&Affine) -> Option<T>) -> Option<T> {
    (0..TRIES).find_map(|k| {
        let (angle, far) = (k as f32 * 2.4, 0.03 * k as f32);
        merge(&Affine::translate(angle.cos() * far, angle.sin() * far))
    })
}

/// Splits a drawing into the shapes an edit at `near` can affect, and the rest. Lines are the
/// borders of fills, so any line around an affected fill counts too.
fn touched(old: &[Shape], near: &[Rect]) -> (Vec<Shape>, Vec<Shape>) {
    let bounds: Vec<Rect> = old.iter().map(Shape::bounds).collect();
    let mut hit: Vec<bool> = bounds.iter().map(|b| near.iter().any(|n| meet(b, n))).collect();
    let fills: Vec<Rect> = (0..old.len()).filter(|&n| hit[n] && old[n].width.is_none()).map(|n| bounds[n]).collect();
    for n in 0..old.len() {
        hit[n] |= old[n].width.is_some() && fills.iter().any(|f| meet(f, &bounds[n]));
    }
    let (mut near, mut rest) = (Vec::new(), Vec::new());
    for (s, hit) in old.iter().zip(hit) {
        if hit { near.push(s.clone()) } else { rest.push(s.clone()) }
    }
    (near, rest)
}

/// Fills first, then lines. Returns where the marked ones ended up.
fn assemble(rest: Vec<Shape>, pieces: Vec<(Shape, bool)>) -> (Vec<Shape>, Vec<usize>) {
    let all = rest.into_iter().map(|s| (s, false)).chain(pieces);
    let (lines, fills): (Vec<_>, Vec<_>) = all.partition(|(s, _)| s.width.is_some());
    let mut marked = Vec::new();
    let shapes = fills.into_iter().chain(lines).enumerate().map(|(n, (s, mark))| {
        if mark {
            marked.push(n);
        }
        s
    });
    (shapes.collect(), marked)
}

/// Draws `new` on top, each in the groups it says it's in. Returns the drawing, and where the new
/// shapes are in it.
pub fn add(old: &[Shape], new: &[Shape]) -> (Vec<Shape>, Vec<usize>) {
    let mut all = Changing::new(old);
    for inside in groups::levels(new) {
        let some = groups::loose(new, &inside);
        // A group that wasn't there comes as it is.
        all.level(&inside, |loose| if loose.is_empty() && !inside.is_empty() { every(some) } else { merge(loose, &some) });
    }
    all.done()
}

/// The same without merging. It looks the same for now, and it's quick.
pub(crate) fn lay(old: &[Shape], new: &[Shape]) -> Vec<Shape> {
    let mut all = Changing::new(old);
    for inside in groups::levels(new) {
        all.level(&inside, |loose| (loose.iter().cloned().chain(groups::loose(new, &inside)).collect(), Vec::new()));
    }
    all.shapes
}

fn every(shapes: Vec<Shape>) -> (Vec<Shape>, Vec<usize>) {
    let marked = (0..shapes.len()).collect();
    (shapes, marked)
}

/// Puts new shapes in place of some, one for each, on top of what was loose with them. Nothing merges.
pub fn put_down(old: &[Shape], picked: &[usize], new: &[Shape]) -> (Vec<Shape>, Vec<usize>) {
    let mut all = Changing::new(old);
    for inside in groups::levels(picked.iter().filter_map(|n| old.get(*n))) {
        let mut kept = groups::loose(&without(old, picked), &inside);
        let first = kept.len();
        kept.extend(groups::loose(new, &inside));
        let marked = (first..kept.len()).collect();
        all.level(&inside, |_| (kept, marked));
    }
    all.done()
}

/// Puts new shapes in place of some, one for each or none at all. A whole group that's only been
/// `moved` stays exactly as it is, and stays where it was among the others.
pub(crate) fn replace(old: &[Shape], picked: &[usize], new: &[Shape], moved: bool) -> (Vec<Shape>, Vec<usize>) {
    let mut all = Changing::new(old);
    for inside in groups::levels(picked.iter().filter_map(|n| old.get(*n))) {
        let some = groups::loose(new, &inside);
        let kept = groups::loose(&without(old, picked), &inside);
        all.level(&inside, |_| if kept.is_empty() && !inside.is_empty() && moved { every(some) } else { merge(&kept, &some) });
    }
    all.done()
}

/// Draws `new` on top of shapes that are all in the same group with it.
fn merge(old: &[Shape], new: &[Shape]) -> (Vec<Shape>, Vec<usize>) {
    let new: Vec<Shape> = new.iter().filter(|s| !s.path.is_empty()).cloned().collect();
    if new.is_empty() {
        return (old.to_vec(), Vec::new());
    }
    let bounds: Vec<Rect> = new.iter().map(Shape::bounds).collect();
    let (near, rest) = touched(old, &bounds);
    let first = near.len();
    let merged = nudged(|by| {
        let moved = new.iter().map(|s| Shape { path: s.path.transformed(by), ..s.clone() });
        planar(&near.iter().cloned().chain(moved).collect::<Vec<_>>(), None)
    });
    // Something thinner than merging can tell apart comes out as nothing. It's kept as it is.
    if let Some(pieces) = merged.filter(|m| m.iter().any(|p| p.from >= first)) {
        return assemble(rest, pieces.into_iter().map(|p| (p.shape, p.from >= first)).collect());
    }
    if new.len() > 1 {
        // Too much at once, so one at a time. Each lands on top of the ones before it.
        let mut shapes = old.to_vec();
        for s in &new {
            shapes = merge(&shapes, std::slice::from_ref(s)).0;
        }
        let of_new = |s: &Shape| new.iter().zip(&bounds).any(|(n, b)| (&n.paint, n.width) == (&s.paint, s.width) && meet(b, &s.bounds()));
        let marked = (0..shapes.len()).filter(|&n| of_new(&shapes[n])).collect();
        return (shapes, marked);
    }
    // It couldn't be merged, so it stays a shape of its own on top.
    let mut shapes = old.to_vec();
    let at = shapes.len();
    shapes.extend(new);
    (shapes, vec![at])
}

/// Draws a fill underneath everything else.
fn add_under(old: &[Shape], new: Shape) -> Vec<Shape> {
    let (near, rest) = touched(old, &[new.bounds()]);
    let merged = nudged(|by| {
        let under = Shape { path: new.path.transformed(by), ..new.clone() };
        planar(&std::iter::once(under).chain(near.iter().cloned()).collect::<Vec<_>>(), None)
    });
    match merged {
        Some(pieces) => assemble(rest, pieces.into_iter().map(|p| (p.shape, false)).collect()).0,
        None => std::iter::once(new).chain(old.iter().cloned()).collect(),
    }
}

/// Cuts everything loose in a group along a closed outline. Returns the drawing, and which shapes are
/// inside the outline. Groups in there aren't cut, and only count if all of them is.
pub fn cut(old: &[Shape], along: &Path, inside: &[Id]) -> Option<(Vec<Shape>, Vec<usize>)> {
    let cut = cut_loose(&Level::of(old, inside).loose, along)?;
    let mut all = Changing::new(old);
    all.level(inside, |_| cut);
    let within = |s: &Shape| {
        let b = s.bounds();
        [b.min, Vec2::new(b.max.x, b.min.y), b.max, Vec2::new(b.min.x, b.max.y)].iter().all(|p| along.contains(*p, &Affine::IDENTITY, RULE))
    };
    let grouped = groups::count(&all.shapes, &(0..all.shapes.len()).filter(|n| all.shapes[*n].groups.starts_with(inside)).collect::<Vec<_>>(), inside).0;
    for g in grouped {
        let its: Vec<usize> = (0..all.shapes.len()).filter(|n| all.shapes[*n].groups.starts_with(inside) && all.shapes[*n].groups.get(inside.len()) == Some(&g)).collect();
        if its.iter().all(|n| within(&all.shapes[*n])) {
            all.marked.extend(its);
        }
    }
    Some(all.done())
}

fn cut_loose(old: &[Shape], along: &Path) -> Option<(Vec<Shape>, Vec<usize>)> {
    let (near, rest) = touched(old, &[along.bounds()]);
    if near.is_empty() {
        return Some((old.to_vec(), Vec::new()));
    }
    let pieces = nudged(|by| planar(&near, Some(&along.transformed(by))))?;
    Some(assemble(rest, pieces.into_iter().map(|p| (p.shape, p.inside)).collect()))
}

/// Rubs out what's loose in a group.
pub fn erase(old: &[Shape], along: &Path, inside: &[Id]) -> Result<Vec<Shape>, Refused> {
    let level = Level::of(old, inside);
    let (shapes, gone) = cut_loose(&level.loose, along).ok_or(Refused("That couldn't be erased. Try a slightly different stroke."))?;
    let left = without(&shapes, &gone);
    if left == level.loose && crosses_group(old, along, inside) {
        return Err(Refused("That's in a group. Double-click it with the Select tool to erase inside it."));
    }
    Ok(level.put(left))
}

/// Whether an outline goes over a group that's inside another, or inside none.
fn crosses_group(shapes: &[Shape], along: &Path, inside: &[Id]) -> bool {
    let points: Vec<Vec2> = along.flatten(&Affine::IDENTITY, 0.5).into_iter().flat_map(|l| l.points).collect();
    let grouped = shapes.iter().filter(|s| s.groups.len() > inside.len() && s.groups.starts_with(inside) && meet(&s.bounds(), &along.bounds()));
    grouped.into_iter().any(|s| points.iter().any(|p| hit(std::slice::from_ref(s), *p, 0.0).is_some()) || s.path.anchors().iter().any(|(_, p)| along.contains(*p, &Affine::IDENTITY, FillRule::NonZero)))
}

pub fn without(shapes: &[Shape], gone: &[usize]) -> Vec<Shape> {
    shapes.iter().enumerate().filter(|(n, _)| !gone.contains(n)).map(|(_, s)| s.clone()).collect()
}

/// The topmost shape at a point. `reach` makes thin lines easier to hit.
pub fn hit(shapes: &[Shape], at: Vec2, reach: f32) -> Option<usize> {
    (0..shapes.len()).rev().find(|&n| {
        let s = &shapes[n];
        if !s.bounds().inflate(reach).contains(at) {
            return false;
        }
        match s.width {
            Some(w) => s.path.distance_to_edge(at, &Affine::IDENTITY) <= w / 2.0 + reach,
            None => s.path.contains(at, &Affine::IDENTITY, RULE),
        }
    })
}

/// How far apart two edges can be and still count as touching.
const TOUCHING: f32 = 0.5;

/// A shape's edge as short straight pieces, and the ends of it if it's a line.
struct Edges {
    pieces: Vec<(Vec2, Vec2)>,
    ends: Vec<Vec2>,
    bounds: Rect,
    /// Half its width, for a line.
    half: f32,
}

impl Edges {
    fn of(s: &Shape) -> Edges {
        let (mut pieces, mut ends) = (Vec::new(), Vec::new());
        for l in s.path.flatten(&Affine::IDENTITY, 0.25) {
            pieces.extend(l.points.windows(2).map(|p| (p[0], p[1])));
            if let (Some(first), Some(last)) = (l.points.first(), l.points.last()) {
                if l.closed || s.width.is_none() {
                    pieces.push((*last, *first));
                } else {
                    ends.extend([*first, *last]);
                }
            }
        }
        Edges { pieces, ends, bounds: s.path.bounds(), half: s.width.unwrap_or(0.0) / 2.0 }
    }

    /// Whether the two meet: they cross, or an end of one is on the other.
    fn touches(&self, o: &Edges) -> bool {
        let far = TOUCHING.max(self.half).max(o.half);
        let near = |p: &&(Vec2, Vec2), b: &Rect| !Rect::from_points(p.0, p.1).inflate(far).intersect(b).is_empty();
        let (ours, theirs) = (self.bounds.inflate(far), o.bounds.inflate(far));
        if ours.intersect(&theirs).is_empty() {
            return false;
        }
        let a: Vec<_> = self.pieces.iter().filter(|p| near(p, &theirs)).collect();
        let b: Vec<_> = o.pieces.iter().filter(|p| near(p, &ours)).collect();
        let on = |p: Vec2, all: &[&(Vec2, Vec2)], half: f32| all.iter().any(|(a, b)| geom::segment_distance(p, *a, *b) <= half.max(TOUCHING));
        if self.ends.iter().any(|p| on(*p, &b, o.half)) || o.ends.iter().any(|p| on(*p, &a, self.half)) {
            return true;
        }
        a.iter().any(|(p, q)| b.iter().any(|(r, s)| crosses(*p, *q, *r, *s) || [(*p, r, s), (*q, r, s), (*r, p, q), (*s, p, q)].iter().any(|(at, a, b)| geom::segment_distance(*at, **a, **b) <= TOUCHING)))
    }
}

fn crosses(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let side = |p: Vec2, q: Vec2, r: Vec2| (q - p).cross(r - p);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// A shape, and every other of its kind and color that's joined to it, straight or through others.
pub fn joined(shapes: &[Shape], to: usize) -> Vec<usize> {
    let Some(first) = shapes.get(to) else { return Vec::new() };
    let alike = |s: &Shape| s.groups == first.groups && s.width.is_some() == first.width.is_some() && s.paint.alike(&first.paint);
    let mut left: Vec<(usize, Edges)> = shapes.iter().enumerate().filter(|(n, s)| *n != to && alike(s)).map(|(n, s)| (n, Edges::of(s))).collect();
    let mut found = vec![to];
    let mut new = vec![Edges::of(first)];
    while let Some(now) = new.pop() {
        for (n, e) in left.extract_if(.., |(_, e)| e.touches(&now)) {
            found.push(n);
            new.push(e);
        }
    }
    found.sort_unstable();
    found
}

/// Fills, and the lines along their edges.
pub fn with_outlines(shapes: &[Shape], fills: &[usize]) -> Vec<usize> {
    let borders = |s: &Shape| {
        let points: Vec<Vec2> = s.path.flatten(&Affine::IDENTITY, 0.5).into_iter().flat_map(|l| l.points).collect();
        let Some(middle) = points.get(points.len() / 2).filter(|_| s.width.is_some()) else { return false };
        fills.iter().filter_map(|n| shapes.get(*n)).any(|f| f.width.is_none() && f.groups == s.groups && f.path.distance_to_edge(*middle, &Affine::IDENTITY) < 1.5)
    };
    (0..shapes.len()).filter(|n| fills.contains(n) || borders(&shapes[*n])).collect()
}

// ----- paint bucket -------------------------------------------------------------------------------

/// Recolors the fill at a point, or fills the closed area around it. Openings up to `gap` wide
/// count as closed. A fill can be in any group inside this one, but an area is closed by what's loose.
pub fn fill(shapes: &[Shape], at: Vec2, paint: &Paint, gap: f32, inside: &[Id]) -> Result<Vec<Shape>, Refused> {
    let under = (0..shapes.len()).rev().find(|&n| shapes[n].width.is_none() && shapes[n].groups.starts_with(inside) && shapes[n].path.contains(at, &Affine::IDENTITY, RULE));
    if let Some(n) = under {
        let changed = shapes[n].clone().painted(paint);
        return Ok(replace(shapes, &[n], &[changed], false).0);
    }
    let level = Level::of(shapes, inside);
    let area = enclosed(&level.loose, at, gap)?;
    let new = Shape { groups: inside.to_vec(), ..Shape::fill(area, paint.clone()).painted(paint) };
    let filled = add_under(&level.loose, new);
    Ok(level.put(filled))
}

const OPEN: Refused = Refused("That area isn't closed. Close the opening, or let the bucket cross bigger gaps.");

/// The empty area around a point, if something surrounds it.
///
/// First it's found roughly, by flooding a grid from the point. Small gaps close because the
/// walls are thickened. Then the area grows until its edge is hidden under whatever surrounds
/// it, and an exact merge cuts it to fit.
fn enclosed(shapes: &[Shape], at: Vec2, gap: f32) -> Result<Path, Refused> {
    let room = shapes.iter().fold(Rect::EMPTY, |r, s| r.union(&s.bounds()));
    if !room.contains(at) {
        return Err(OPEN);
    }
    let room = room.inflate(gap + 8.0);
    let mut grid = Grid::new(room);
    let edges: Vec<(Vec2, Vec2, f32)> = shapes
        .iter()
        .flat_map(|s| {
            let half = s.width.unwrap_or(0.0) / 2.0;
            s.path.flatten(&Affine::IDENTITY, 0.3).into_iter().flat_map(move |l| {
                let around = if l.closed || s.width.is_none() { l.points.len() } else { l.points.len() - 1 };
                (0..around).map(move |n| (l.points[n], l.points[(n + 1) % l.points.len()], half)).collect::<Vec<_>>()
            })
        })
        .collect();
    let mut found = None;
    for size in [0.0, 3.0, 6.0, 12.0, 24.0, 48.0].into_iter().filter(|g| *g <= gap) {
        let by = (size / 2.0).max(grid.cell * 0.75);
        for (a, b, half) in &edges {
            grid.wall(*a, *b, half + by);
        }
        if let Some(area) = grid.flood(at) {
            found = Some((area, by, size));
            break;
        }
    }
    let (area, by, size) = found.ok_or(OPEN)?;

    // With no gap to spill through, growing further than needed does no harm, and it reaches
    // right into sharp corners.
    let middle = shapes.iter().filter_map(|s| s.width).fold(0.0, f32::max).min(40.0) / 2.0;
    let far = by + middle + if size == 0.0 { 5.0 } else { 1.0 };
    let floor = Paint::Swatch(crate::Id(0));
    (0..TRIES)
        .find_map(|k| {
            let far = far * (1.0 + 0.013 * k as f32);
            let around = area.iter().flat_map(|l| (0..l.len()).map(|n| capsule(l[n], l[(n + 1) % l.len()], far)));
            let mut grown = Path::new();
            for l in polygons::union_sets(vec![area.clone(), around.collect()]) {
                grown.cmds.extend(geom::edit::polyline_path(&geom::edit::simplify(&l, 0.2), true).cmds);
            }
            let floor = Shape::fill(grown, floor.clone());
            let (near, _) = touched(shapes, &[floor.bounds()]);
            let pieces = planar(&std::iter::once(floor).chain(near).collect::<Vec<_>>(), None)?;
            pieces.into_iter().find(|p| p.from == 0 && p.shape.path.contains(at, &Affine::IDENTITY, RULE))
        })
        .map(|p| p.shape.path)
        .ok_or(Refused("That area couldn't be filled. Try clicking somewhere else in it."))
}

/// A coarse picture of where the walls are.
struct Grid {
    corner: Vec2,
    cell: f32,
    size: (usize, usize),
    walls: Vec<bool>,
}

impl Grid {
    fn new(room: Rect) -> Grid {
        let cell = (room.width().max(room.height()) / 1400.0).max(0.5);
        let size = ((room.width() / cell) as usize + 2, (room.height() / cell) as usize + 2);
        Grid { corner: room.min, cell, size, walls: vec![false; size.0 * size.1] }
    }
    /// Marks everything within `half` of a line.
    fn wall(&mut self, a: Vec2, b: Vec2, half: f32) {
        let to = |p: Vec2| (p - self.corner) * (1.0 / self.cell);
        let (a, b, r) = (to(a), to(b), half / self.cell);
        let clamp = |v: f32, most: usize| v.clamp(0.0, most as f32 - 1.0) as usize;
        for y in clamp(a.y.min(b.y) - r, self.size.1)..=clamp(a.y.max(b.y) + r + 1.0, self.size.1) {
            // Only the stretch of the line near this row matters.
            let up = b.y - a.y;
            let t = |edge: f32| if up.abs() > 1e-3 { ((edge - a.y) / up).clamp(0.0, 1.0) } else { f32::from(u8::from(edge > y as f32)) };
            let (x0, x1) = (a.x + (b.x - a.x) * t(y as f32 - r), a.x + (b.x - a.x) * t(y as f32 + r));
            for x in clamp(x0.min(x1) - r, self.size.0)..=clamp(x0.max(x1) + r + 1.0, self.size.0) {
                if geom::segment_distance(Vec2::new(x as f32, y as f32), a, b) <= r {
                    self.walls[y * self.size.0 + x] = true;
                }
            }
        }
    }
    /// The outlines of the space around a point, unless it's in a wall or runs off the edge.
    fn flood(&self, at: Vec2) -> Option<Vec<Vec<Vec2>>> {
        let (w, h) = self.size;
        let p = (at - self.corner) * (1.0 / self.cell);
        let start = p.y.round() as usize * w + p.x.round() as usize;
        if *self.walls.get(start)? {
            return None;
        }
        let mut wet = vec![0u8; w * h];
        wet[start] = 1;
        let mut open = vec![start];
        while let Some(n) = open.pop() {
            let (x, y) = (n % w, n / w);
            if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                return None;
            }
            for m in [n - 1, n + 1, n - w, n + w] {
                if wet[m] == 0 && !self.walls[m] {
                    wet[m] = 1;
                    open.push(m);
                }
            }
        }
        // Outlines run around the outsides of cells, and a cell's place is its middle.
        let back = |p: &Vec2| self.corner + (*p + Vec2::new(-0.5, -0.5)) * self.cell;
        let loops = geom::trace::mask_outlines(&wet, w, h);
        Some(loops.iter().map(|l| geom::trace::simplify_loop(l, 0.75).iter().map(back).collect()).collect())
    }
}

/// A line with round ends, as a polygon.
fn capsule(a: Vec2, b: Vec2, half: f32) -> Vec<Vec2> {
    const ARC: usize = 6;
    let along = if a.distance(b) > 1e-6 { (b - a).normalized() } else { Vec2::new(1.0, 0.0) };
    let half = half * 1.02; // corners cut inside the circle
    let end = |c: Vec2, from: Vec2| {
        (0..=ARC).map(move |k| {
            let (s, cos) = (std::f32::consts::PI * k as f32 / ARC as f32).sin_cos();
            c + (from * cos + from.perp() * s) * half
        })
    };
    end(a, along.perp()).chain(end(b, -along.perp())).collect()
}

// ----- pulling edges and corners ------------------------------------------------------------------

/// A part of an outline picked up with the Select tool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grab {
    /// A stretch of edge, and how far along it was grabbed.
    Edge([Vec2; 4], f32),
    Corner(Vec2),
}

/// The corner or edge nearest a point, corners first.
pub fn grab(shapes: &[Shape], at: Vec2, reach: f32, inside: &[Id]) -> Option<Grab> {
    let mut corner: Option<(f32, Vec2)> = None;
    let mut edge: Option<(f32, Grab)> = None;
    for s in shapes.iter().rev().filter(|s| s.groups == inside) {
        let reach = reach + s.width.unwrap_or(0.0) / 2.0;
        if !s.bounds().inflate(reach).contains(at) {
            continue;
        }
        let mut path = s.path.clone();
        path.close_explicitly();
        for (cmd, p) in path.editable_anchors() {
            let d = p.distance(at);
            if d <= reach && corner.is_none_or(|(b, _)| d < b) && is_corner(&path, cmd) {
                corner = Some((d, p));
            }
        }
        if let Some((cmd, t, d)) = path.nearest_segment(at, &Affine::IDENTITY)
            && d <= reach
            && edge.is_none_or(|(b, _)| d < b)
            && let Some(c) = raw::segment_cubic(&path, cmd)
        {
            edge = Some((d, Grab::Edge(c, t)));
        }
    }
    corner.map(|(_, p)| Grab::Corner(p)).or(edge.map(|(_, g)| between_joins(shapes, g, inside)))
}

/// Shortens a grabbed edge to the stretch between the nearest points other shapes have on it.
/// Bending more than that would tear them apart.
fn between_joins(shapes: &[Shape], grab: Grab, inside: &[Id]) -> Grab {
    let Grab::Edge(c, t) = grab else { return grab };
    let mut around = Rect::from_points(c[0], c[1]);
    around.include(c[2]);
    around.include(c[3]);
    let near = shapes.iter().filter(|s| s.groups == inside && meet(&s.path.bounds(), &around));
    let points = near.flat_map(|s| s.path.anchors()).map(|(_, p)| p);
    let inner = points.filter(|p| around.inflate(SNAP).contains(*p) && p.distance(c[0]) > SNAP && p.distance(c[3]) > SNAP);
    let (mut from, mut to) = (0.0f32, 1.0f32);
    for (at, _) in inner.map(|p| raw::nearest(&c, p)).filter(|(_, d)| *d <= SNAP) {
        if at <= t { from = from.max(at) } else { to = to.min(at) }
    }
    Grab::Edge(raw::sub(&c, from, to), ((t - from) / (to - from)).clamp(0.0, 1.0))
}

fn is_corner(path: &Path, cmd: usize) -> bool {
    let (into, out) = path.anchor_segments(cmd);
    let (Some(a), Some(b)) = (into.and_then(|c| raw::segment_cubic(path, c)), out.and_then(|c| raw::segment_cubic(path, c))) else {
        return true; // the end of a line
    };
    turns(&a, &b)
}

/// Whether there's a corner where the curve `a` ends and `b` starts.
pub(crate) fn turns(a: &raw::Cubic, b: &raw::Cubic) -> bool {
    let (a, b) = (raw::sub(a, 0.9, 1.0), raw::sub(b, 0.0, 0.1));
    (a[3] - a[0]).normalized().dot((b[3] - b[0]).normalized()) < 0.985
}

/// Pulls on an edge or corner of what's loose in a group.
pub fn reshape(shapes: &[Shape], grab: Grab, by: Vec2, curves: Curves, inside: &[Id]) -> Option<Vec<Shape>> {
    let level = Level::of(shapes, inside);
    let new = match grab {
        Grab::Corner(p) => move_loose_points(&level.loose, &[p], by, curves)?,
        Grab::Edge(edge, t) => bend(&level.loose, &edge, t, by)?,
    };
    Some(level.put(new))
}

/// Moves points of what's loose in a group, along with the points they're grouped with.
pub fn move_points(shapes: &[Shape], points: &[Vec2], by: Vec2, curves: Curves, inside: &[Id]) -> Option<Vec<Shape>> {
    let level = Level::of(shapes, inside);
    let new = move_loose_points(&level.loose, points, by, curves)?;
    Some(level.put(new))
}

fn move_loose_points(shapes: &[Shape], points: &[Vec2], by: Vec2, curves: Curves) -> Option<Vec<Shape>> {
    let moves = groups::together(shapes, points);
    let (rest, mut changed) = corners::moved(shapes, &moves, by, curves)?;
    for t in changed.iter_mut().flat_map(|s| &mut s.ties) {
        if moves.iter().any(|p| p.distance(t.at) <= SNAP) {
            t.at = t.at + by;
        }
    }
    Some(merge(&rest, &changed).0)
}

fn bend(shapes: &[Shape], edge: &raw::Cubic, t: f32, by: Vec2) -> Option<Vec<Shape>> {
    let bent = raw::bend(edge, t, by)?;
    let mut rest = Vec::new();
    let mut changed = Vec::new();
    for s in shapes {
        let mut path = s.path.clone();
        path.close_explicitly();
        if raw::follow(&mut path, edge, &bent, SNAP) > 0 { changed.push(Shape { path, ..s.clone() }) } else { rest.push(s.clone()) }
    }
    (!changed.is_empty()).then(|| merge(&rest, &changed).0)
}
