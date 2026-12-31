//! Dragging the corners of a vector drawing: what the curves on a corner do, and what it snaps to.

use crate::art::{meet, turns};
use crate::project::Shape;
use geom::planar::SNAP;
use geom::raw::{self, Seg, Sub};
use geom::walk::cubic_point;
use geom::{Affine, Path, Rect, Vec2};

/// What the curves on a corner do when it's dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curves {
    /// They keep their shape next to the corner, and the rest of each one stretches.
    Stiff,
    /// All of each curve shifts along. Two that come within `unify` of being one curve become one.
    Flow { unify: f32 },
}

/// A shape with a corner at the place being dragged, as separate curves.
#[derive(Clone)]
struct Open {
    shape: Shape,
    subs: Vec<Sub>,
}

fn same(a: Vec2, b: Vec2) -> bool {
    a.distance(b) <= SNAP
}

fn hull(c: &raw::Cubic) -> Rect {
    let mut r = Rect::from_points(c[0], c[1]);
    r.include(c[2]);
    r.include(c[3]);
    r
}

fn edges_at(open: &[Open], p: Vec2) -> Vec<Seg> {
    raw::distinct_edges(open.iter().flat_map(|o| raw::edges_at(&o.subs, p, SNAP)), SNAP)
}

/// Whether curves meet at `p`. One that passes through it is cut in two there.
fn corner_at(subs: &mut [Sub], p: Vec2) -> bool {
    if subs.iter().flat_map(|s| &s.segs).any(|g| same(g.c[0], p) || same(g.c[3], p)) {
        return true;
    }
    for sub in subs {
        for n in 0..sub.segs.len() {
            let g = sub.segs[n];
            if hull(&g.c).inflate(SNAP).contains(p)
                && let (t, d) = raw::nearest(&g.c, p)
                && d <= SNAP
            {
                sub.segs[n].c = raw::sub(&g.c, 0.0, t);
                sub.segs.insert(n + 1, Seg { c: raw::sub(&g.c, t, 1.0), ..g });
                return true;
            }
        }
    }
    false
}

/// The shapes joined at `p`, and the rest. A curve from `p` ends at the first point any other
/// shape has on it, so shapes that share only part of an edge stay together.
fn joined_at(shapes: &[Shape], p: Vec2) -> (Vec<Shape>, Vec<Open>) {
    let mut rest = Vec::new();
    let mut open = Vec::new();
    for s in shapes {
        if s.path.bounds().inflate(SNAP).contains(p) {
            let mut subs = raw::subpaths(&s.path);
            if corner_at(&mut subs, p) {
                open.push(Open { shape: s.clone(), subs });
                continue;
            }
        }
        rest.push(s.clone());
    }
    let Some(reach) = edges_at(&open, p).iter().map(|e| hull(&e.c)).reduce(|a, b| a.union(&b)) else {
        return (rest, open);
    };
    let near = rest.iter().chain(open.iter().map(|o| &o.shape)).filter(|s| meet(&s.path.bounds(), &reach));
    let points: Vec<Vec2> = near.flat_map(|s| s.path.anchors()).map(|(_, q)| q).filter(|q| reach.inflate(SNAP).contains(*q)).collect();
    let stop = |e: &Seg| {
        let between = |q: &&Vec2| !same(**q, e.c[0]) && !same(**q, e.c[3]) && hull(&e.c).inflate(SNAP).contains(**q);
        let on = points.iter().filter(between).map(|q| raw::nearest(&e.c, *q));
        on.filter(|(t, d)| *d <= SNAP && *t > 1e-3 && *t < 0.999).map(|(t, _)| t).reduce(f32::min)
    };
    for sub in open.iter_mut().flat_map(|o| &mut o.subs) {
        let old = std::mem::take(&mut sub.segs);
        for g in old {
            let backwards = !same(g.c[0], p);
            let e = if backwards { g.reversed() } else { g };
            let Some(t) = same(e.c[0], p).then(|| stop(&e)).flatten() else {
                sub.segs.push(g);
                continue;
            };
            let (a, b) = (Seg { c: raw::sub(&e.c, 0.0, t), ..e }, Seg { c: raw::sub(&e.c, t, 1.0), ..e });
            sub.segs.extend(if backwards { [b.reversed(), a.reversed()] } else { [a, b] });
        }
    }
    (rest, open)
}

/// The curve `e`, leaving a corner that moves by `by`. Its far end stays, and so does the
/// direction it arrives there in if it runs smoothly into another curve.
fn shifted(e: &Seg, by: Vec2, smooth: bool) -> Seg {
    let [a, b, c, d] = e.c;
    if e.line {
        return Seg::line(a + by, d);
    }
    let mut far = c + by * (1.0 / 3.0);
    if smooth {
        let along = (c - d).normalized();
        far = d + along * (far - d).dot(along).max(c.distance(d) * 0.1);
    }
    Seg { c: [a + by, b + by * (2.0 / 3.0), far, d], line: false }
}

/// `e` with its ends put exactly where the shape it's going into has them.
fn ending(e: &Seg, a: Vec2, b: Vec2) -> Seg {
    if e.line { Seg::line(a, b) } else { Seg { c: [a, e.c[1] + (a - e.c[0]), e.c[2] + (b - e.c[3]), b], line: false } }
}

/// The farthest the curves `a` and `b` get from `one`.
fn apart(one: &Seg, a: &Seg, b: &Seg) -> f32 {
    let of = |e: &Seg| (0..=8).map(|k| raw::nearest(&one.c, cubic_point(&e.c, k as f32 / 8.0)).1).fold(0.0, f32::max);
    of(a).max(of(b))
}

fn length(e: &Seg) -> f32 {
    (0..8).map(|k| cubic_point(&e.c, k as f32 / 8.0).distance(cubic_point(&e.c, (k + 1) as f32 / 8.0))).sum()
}

fn area(path: &Path) -> f32 {
    let one = |p: &[Vec2]| (0..p.len()).map(|n| p[n].cross(p[(n + 1) % p.len()])).sum::<f32>() / 2.0;
    path.flatten(&Affine::IDENTITY, 0.1).iter().map(|l| one(&l.points)).sum::<f32>().abs()
}

/// Moves the corner at `p`, and the curves on it. Returns the shapes that stay as they were and
/// those that changed. `None` if nothing is there, or if a shape would be squashed to nothing.
pub(crate) fn flow(shapes: &[Shape], p: Vec2, by: Vec2, unify: f32) -> Option<(Vec<Shape>, Vec<Shape>)> {
    let (rest, open) = joined_at(shapes, p);
    let edges = edges_at(&open, p);
    if edges.is_empty() || !by.is_finite() {
        return None;
    }
    let to = p + by;
    let smooth = |e: &Seg| {
        let (far, back) = (e.c[3], (e.c[2] - e.c[3]).normalized());
        let around = shapes.iter().filter(|s| s.path.bounds().inflate(SNAP).contains(far));
        !e.line && around.flat_map(|s| raw::edges_at(&raw::subpaths(&s.path), far, SNAP)).any(|o| (o.c[1] - o.c[0]).normalized().dot(back) < -0.97)
    };
    let after = |e: &Seg| {
        // Dragged onto the next corner, so there's nothing left between them.
        if edges.len() > 1 && same(e.c[3], to) { Seg::line(to, e.c[3]) } else { shifted(e, by, smooth(e)) }
    };
    let after: Vec<Seg> = edges.iter().map(after).collect();
    let which = |e: &Seg| edges.iter().position(|x| raw::same_edge(x, e, SNAP));
    let mut moved = open;
    for g in moved.iter_mut().flat_map(|o| &mut o.subs).flat_map(|s| &mut s.segs) {
        *g = match (same(g.c[0], p), same(g.c[3], p)) {
            (true, true) => Seg { c: g.c.map(|q| q + by), ..*g },
            (true, false) => which(g).map_or(*g, |n| ending(&after[n], to, g.c[3])),
            (false, true) => which(&g.reversed()).map_or(*g, |n| ending(&after[n], to, g.c[0]).reversed()),
            (false, false) => *g,
        };
    }
    let one = match after.as_slice() {
        [a, b] if unify > 0.0 && !same(a.c[3], b.c[3]) => {
            // Curves that already run on into each other pull together from further away.
            let onward = (a.c[1] - a.c[0]).normalized().dot((b.c[1] - b.c[0]).normalized()) < -0.965;
            let reach = if onward && !(a.line && b.line) { unify * 2.5 } else { unify };
            raw::join(a, b).filter(|one| apart(one, a, b) <= reach.min(0.08 * (length(a) + length(b))))
        }
        _ => None,
    };
    let unified = one.and_then(|one| unified(&moved, to, &one)).and_then(finished);
    Some((rest, unified.or_else(|| finished(moved))?))
}

/// Moves points, and the curves on them. Curves between two of them move along as they are. Returns the
/// shapes that stay as they were and those that changed.
pub(crate) fn moved(shapes: &[Shape], points: &[Vec2], by: Vec2, curves: Curves) -> Option<(Vec<Shape>, Vec<Shape>)> {
    match (curves, points) {
        (Curves::Flow { unify }, [one]) if !smooth_at(shapes, *one) => flow(shapes, *one, by, unify),
        (Curves::Flow { .. }, _) => flow_together(shapes, points, by),
        (Curves::Stiff, _) => stiffly(shapes, points, by),
    }
}

/// Whether some curve leaves a place exactly opposite to `along`, so the two run on into each other.
fn onward(shapes: &[Shape], at: Vec2, along: Vec2) -> bool {
    let around = shapes.iter().filter(|s| s.path.bounds().inflate(SNAP).contains(at));
    around.flat_map(|s| raw::edges_at(&raw::subpaths(&s.path), at, SNAP)).any(|o| leaves(&o).dot(along) < -0.97)
}

/// The direction a curve starts in.
fn leaves(e: &Seg) -> Vec2 {
    let next = e.c[1..].iter().find(|c| c.distance(e.c[0]) > 1e-4);
    next.map_or(Vec2::ZERO, |c| (*c - e.c[0]).normalized())
}

/// Whether a line or outline goes through a point without a corner.
fn smooth_at(shapes: &[Shape], at: Vec2) -> bool {
    let around = shapes.iter().filter(|s| s.path.bounds().inflate(SNAP).contains(at));
    let edges = raw::distinct_edges(around.flat_map(|s| raw::edges_at(&raw::subpaths(&s.path), at, SNAP)), SNAP);
    matches!(edges.as_slice(), [a, b] if !(a.line && b.line) && !crate::art::turns(&a.reversed().c, &b.c))
}

fn flow_together(shapes: &[Shape], points: &[Vec2], by: Vec2) -> Option<(Vec<Shape>, Vec<Shape>)> {
    if !by.is_finite() {
        return None;
    }
    let moves = |q: Vec2| points.iter().any(|p| same(*p, q));
    // Every curve on one of them has to end at the next point, whichever shape that's on.
    let mut all = shapes.to_vec();
    for p in points {
        let (mut rest, open) = joined_at(&all, *p);
        rest.extend(open.into_iter().map(|o| Shape { path: raw::from_subpaths(&o.subs), ..o.shape }));
        all = rest;
    }
    let (mut rest, mut open) = (Vec::new(), Vec::new());
    for shape in all {
        let subs = raw::subpaths(&shape.path);
        if subs.iter().flat_map(|s| &s.segs).any(|g| moves(g.c[0]) || moves(g.c[3])) {
            open.push(Open { shape, subs });
        } else {
            rest.push(shape);
        }
    }
    if open.is_empty() {
        return None;
    }
    // Shapes that share a curve have to go on sharing it, so each one is worked out once.
    let mut done: Vec<(Seg, Seg)> = Vec::new();
    let mut pulled = |e: &Seg| {
        let known = done.iter().find(|(was, _)| same(was.c[0], e.c[0]) && raw::same_edge(was, e, SNAP)).map(|(_, is)| *is);
        let new = known.unwrap_or_else(|| {
            let to = e.c[0] + by;
            let new = if same(e.c[3], to) {
                Seg::line(to, e.c[3])
            } else {
                let mut new = shifted(e, by, !e.line && onward(shapes, e.c[3], leaves(&e.reversed())));
                if !e.line && onward(shapes, e.c[0], leaves(e)) {
                    // It stays smooth where it was.
                    new.c[1] = e.c[1] + by;
                }
                new
            };
            done.push((*e, new));
            new
        });
        ending(&new, e.c[0] + by, e.c[3])
    };
    for g in open.iter_mut().flat_map(|o| &mut o.subs).flat_map(|s| &mut s.segs) {
        *g = match (moves(g.c[0]), moves(g.c[3])) {
            (true, true) => Seg { c: g.c.map(|q| q + by), ..*g },
            (true, false) => pulled(g),
            (false, true) => pulled(&g.reversed()).reversed(),
            (false, false) => *g,
        };
    }
    Some((rest, finished(open)?))
}

fn stiffly(shapes: &[Shape], points: &[Vec2], by: Vec2) -> Option<(Vec<Shape>, Vec<Shape>)> {
    let (mut rest, mut changed) = (Vec::new(), Vec::new());
    for s in shapes {
        let mut path = s.path.clone();
        path.close_explicitly();
        for p in points {
            // This can add a point, so all of them come before any move.
            raw::anchors_at(&mut path, *p, SNAP);
        }
        let there = path.editable_anchors().into_iter().filter(|(_, q)| points.iter().any(|p| same(*p, *q)));
        // Not `any`, which would stop at the first one that moves.
        #[allow(clippy::unnecessary_fold)]
        let moved = there.fold(false, |moved, (n, _)| path.move_anchor(n, by) || moved);
        if moved { changed.push(Shape { path, ..s.clone() }) } else { rest.push(s.clone()) }
    }
    (!changed.is_empty()).then_some((rest, changed))
}

/// Puts `one` in place of the two curves that meet at `p`, in every shape. `None` if they
/// belong to lines that look different.
fn unified(open: &[Open], p: Vec2, one: &Seg) -> Option<Vec<Open>> {
    let mut out = Vec::new();
    // Two lines can end here, and become one line.
    let mut ends: Vec<(Shape, Sub)> = Vec::new();
    let starts = |s: &Sub| s.segs.first().is_some_and(|g| same(g.c[0], p));
    let stops = |s: &Sub| s.segs.last().is_some_and(|g| same(g.c[3], p));
    for o in open {
        let mut subs = o.subs.clone();
        let cut = subs.extract_if(.., |s| !s.closed && (starts(s) || stops(s)));
        ends.extend(cut.map(|s| (o.shape.clone(), s)));
        if !subs.is_empty() {
            out.push(Open { shape: o.shape.clone(), subs });
        }
    }
    let backwards = |s: Sub| Sub { segs: s.segs.iter().rev().map(Seg::reversed).collect(), ..s };
    match (ends.pop(), ends.pop(), ends.pop()) {
        (None, ..) => {}
        (Some((shape, sub)), None, _) => {
            if !(starts(&sub) && stops(&sub)) {
                return None;
            }
            out.push(Open { shape, subs: vec![Sub { closed: true, ..sub }] });
        }
        (Some((shape, a)), Some((other, b)), None) => {
            if (&shape.paint, shape.width) != (&other.paint, other.width) || shape.width.is_none() {
                return None;
            }
            let mut segs = if stops(&a) { a } else { backwards(a) }.segs;
            segs.extend(if starts(&b) { b } else { backwards(b) }.segs);
            out.push(Open { shape, subs: vec![Sub { segs, closed: false }] });
        }
        _ => return None,
    }
    for sub in out.iter_mut().flat_map(|o| &mut o.subs) {
        if sub.closed && sub.segs.len() > 1 && starts(sub) {
            sub.segs.rotate_left(1);
        }
        let mut n = 0;
        while n + 1 < sub.segs.len() {
            if same(sub.segs[n].c[3], p) && same(sub.segs[n + 1].c[0], p) {
                let (a, b) = (sub.segs[n].c[0], sub.segs[n + 1].c[3]);
                let forward = a.distance(one.c[0]) + b.distance(one.c[3]) <= a.distance(one.c[3]) + b.distance(one.c[0]);
                sub.segs[n] = ending(&if forward { *one } else { one.reversed() }, a, b);
                sub.segs.remove(n + 1);
            }
            n += 1;
        }
    }
    Some(out)
}

/// The changed shapes, or `None` if one of them has been squashed to nothing.
fn finished(open: Vec<Open>) -> Option<Vec<Shape>> {
    let mut out = Vec::new();
    for mut o in open {
        for sub in &mut o.subs {
            sub.segs.retain(|g| !(same(g.c[0], g.c[3]) && length(g) <= SNAP));
        }
        o.subs.retain(|s| !s.segs.is_empty());
        let path = raw::from_subpaths(&o.subs);
        if o.subs.is_empty() || (o.shape.width.is_none() && area(&path) < 0.5 && area(&o.shape.path) >= 0.5) {
            return None;
        }
        out.push(Shape { path, ..o.shape });
    }
    Some(out)
}

/// What a dragged corner lands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Snap {
    Point(Vec2),
    Line(Vec2),
}

impl Snap {
    pub fn at(self) -> Vec2 {
        match self {
            Snap::Point(p) | Snap::Line(p) => p,
        }
    }
}

/// What a corner dragged from `from` to `to` snaps to: the nearest corner within `reach`, or else
/// the nearest place on a line. Something that was close to begin with only pulls once the corner
/// is most of the way there, so small moves are still possible. `with` are the points that move along
/// with it, itself included.
pub fn snap(shapes: &[Shape], from: Vec2, with: &[Vec2], to: Vec2, reach: f32) -> Option<Snap> {
    let pulls = |q: Vec2| q.distance(to) <= reach.min(0.4 * q.distance(from)) && !with.iter().any(|p| same(q, *p));
    // The curves being dragged don't count, and neither does a place that would squash a shape to
    // nothing.
    let still = |g: &[Vec2; 4]| with.iter().all(|p| raw::nearest(g, *p).1 > SNAP);
    near(shapes, to, reach, pulls, still).find(|s| moved(shapes, with, s.at() - from, Curves::Flow { unify: 0.0 }).is_some())
}

/// What the end of a new line at `to` snaps to: the nearest corner within `reach`, or else the
/// nearest place on a line.
pub fn land(shapes: &[Shape], to: Vec2, reach: f32) -> Option<Snap> {
    near(shapes, to, reach, |q| q.distance(to) <= reach, |_| true).next()
}

/// The closest few corners, and then the closest few places on lines, out of those that count.
fn near(shapes: &[Shape], to: Vec2, reach: f32, pulls: impl Fn(Vec2) -> bool, counts: impl Fn(&[Vec2; 4]) -> bool) -> impl Iterator<Item = Snap> {
    let (mut points, mut lines) = (Vec::new(), Vec::new());
    for s in shapes.iter().filter(|s| s.path.bounds().inflate(reach).contains(to)) {
        let subs = raw::subpaths(&s.path);
        for sub in &subs {
            let last = if sub.closed { sub.segs.last() } else { None };
            for (n, g) in sub.segs.iter().enumerate() {
                let before = n.checked_sub(1).map_or(last, |n| sub.segs.get(n));
                if pulls(g.c[0]) && before.is_none_or(|b| turns(&b.c, &g.c)) {
                    points.push(Snap::Point(g.c[0]));
                }
            }
            points.extend(sub.segs.last().map(|g| g.c[3]).filter(|q| !sub.closed && pulls(*q)).map(Snap::Point));
        }
        for g in subs.iter().flat_map(|s| &s.segs) {
            if hull(&g.c).inflate(reach).contains(to) && counts(&g.c) {
                let q = cubic_point(&g.c, raw::nearest(&g.c, to).0);
                if pulls(q) {
                    lines.push(Snap::Line(q));
                }
            }
        }
    }
    let nearest = |a: &Snap, b: &Snap| a.at().distance(to).total_cmp(&b.at().distance(to));
    points.sort_by(nearest);
    lines.sort_by(nearest);
    points.into_iter().take(4).chain(lines.into_iter().take(4))
}
