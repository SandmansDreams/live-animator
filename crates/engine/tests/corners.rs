//! Dragging corners: curves that flow along, become one, and join what they're dragged to.

use engine::art::{self, Grab};
use engine::corners::{self, Curves, Snap};
use engine::{Color, Paint, Shape};
use geom::{Affine, Path, PathCmd, Vec2, raw};

const RED: Paint = Paint::Color(Color([255, 0, 0, 255]));
const BLUE: Paint = Paint::Color(Color([0, 0, 255, 255]));
const FLOW: Curves = Curves::Flow { unify: 5.0 };

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}
fn line(a: Vec2, b: Vec2, p: Paint) -> Shape {
    Shape::line(Path::line(a, b), p, 4.0)
}
fn curve(c: [Vec2; 4]) -> Shape {
    let mut p = Path::new();
    p.move_to(c[0]).cubic_to(c[1], c[2], c[3]);
    Shape::line(p, BLUE, 4.0)
}
fn draw(all: &[Shape]) -> Vec<Shape> {
    all.iter().fold(Vec::new(), |d, s| art::add(&d, std::slice::from_ref(s)).0)
}
fn drag(d: &[Shape], from: Vec2, to: Vec2, curves: Curves) -> Vec<Shape> {
    art::reshape(d, Grab::Corner(from), to - from, curves, &[]).unwrap()
}
fn snap(d: &[Shape], from: Vec2, to: Vec2, reach: f32) -> Option<Snap> {
    corners::snap(d, from, &[from], to, reach)
}
fn segments(s: &Shape) -> usize {
    raw::subpaths(&s.path).iter().map(|s| s.segs.len()).sum()
}
fn off(shapes: &[Shape], p: Vec2) -> f32 {
    shapes.iter().flat_map(|s| raw::subpaths(&s.path)).flat_map(|s| s.segs).map(|g| raw::nearest(&g.c, p).1).fold(f32::INFINITY, f32::min)
}
fn area(shapes: &[Shape]) -> f32 {
    let one = |p: &[Vec2]| (0..p.len()).map(|i| p[i].cross(p[(i + 1) % p.len()])).sum::<f32>() / 2.0;
    shapes.iter().filter(|s| s.width.is_none()).map(|s| s.path.flatten(&Affine::IDENTITY, 0.02).iter().map(|l| one(&l.points)).sum::<f32>().abs()).sum()
}

/// Two arcs that meet in a point at (200, 100).
fn arcs() -> Vec<Shape> {
    draw(&[curve([v(0.0, 100.0), v(50.0, 20.0), v(150.0, 20.0), v(200.0, 100.0)]), curve([v(200.0, 100.0), v(250.0, 20.0), v(350.0, 20.0), v(400.0, 100.0)])])
}

#[test]
fn curves_flow_with_a_dragged_corner_and_stay_stiff_with_shift() {
    let d = arcs();
    assert_eq!(d.len(), 2);
    let (from, to) = (v(200.0, 100.0), v(200.0, 160.0));
    let middle = v(100.0, 40.0);
    assert!(off(&d, middle) < 0.1);
    // Halfway along, a flowing curve has moved half as far as the corner did.
    assert!(off(&drag(&d, from, to, FLOW), middle + v(0.0, 30.0)) < 0.5);
    // Shift is what dragging always did: the handle by the corner moves the whole way with it.
    let stiff = drag(&d, from, to, Curves::Stiff);
    let end = |s: &Shape| s.path.cmds.iter().find_map(|c| if let PathCmd::CubicTo(_, h, p) = c { (p.distance(to) < 0.1).then_some(*h) } else { None });
    assert!(stiff.iter().filter_map(end).any(|h| h.distance(v(150.0, 80.0)) < 0.1), "{stiff:?}");
}

#[test]
fn two_curves_become_one_when_they_nearly_line_up() {
    // One curve cut in two, with the middle pulled out of place.
    let whole = [v(0.0, 100.0), v(100.0, 0.0), v(300.0, 0.0), v(400.0, 100.0)];
    let bent = |by: Vec2| {
        let (mut a, mut b) = (raw::sub(&whole, 0.0, 0.5), raw::sub(&whole, 0.5, 1.0));
        (a[3], a[2], a[1]) = (a[3] + by, a[2] + by * (2.0 / 3.0), a[1] + by * (1.0 / 3.0));
        (b[0], b[1], b[2]) = (b[0] + by, b[1] + by * (2.0 / 3.0), b[2] + by * (1.0 / 3.0));
        draw(&[curve(a), curve(b)])
    };
    let middle = v(200.0, 25.0);
    let d = bent(v(0.0, 80.0));
    assert_eq!(d.len(), 2);
    let near = drag(&d, middle + v(0.0, 80.0), middle + v(2.0, 3.0), FLOW);
    assert_eq!((near.len(), segments(&near[0])), (1, 1), "they should have become one curve");
    for t in [0.2, 0.5, 0.8] {
        assert!(off(&near, geom::walk::cubic_point(&whole, t)) < 6.0);
    }
    let far = drag(&d, middle + v(0.0, 80.0), middle + v(0.0, 40.0), FLOW);
    assert_eq!(far.iter().map(segments).sum::<usize>(), 2);
}

#[test]
fn two_straight_lines_become_one_but_different_lines_dont() {
    let (a, p, b) = (v(0.0, 0.0), v(100.0, 60.0), v(200.0, 0.0));
    let one = drag(&draw(&[line(a, p, BLUE), line(p, b, BLUE)]), p, v(100.0, 3.0), FLOW);
    assert_eq!((one.len(), segments(&one[0])), (1, 1));
    assert!(off(&one, v(100.0, 0.0)) < 0.01);
    let two = drag(&draw(&[line(a, p, BLUE), line(p, b, RED)]), p, v(100.0, 3.0), FLOW);
    assert_eq!(two.len(), 2);
    assert!(off(&two, v(100.0, 3.0)) < 0.01);
}

#[test]
fn a_corner_dragged_flat_leaves_the_shape_with_fewer_corners() {
    let mut p = Path::new();
    p.move_to(v(0.0, 0.0)).line_to(v(200.0, 0.0)).line_to(v(200.0, 200.0)).line_to(v(100.0, 300.0)).line_to(v(0.0, 200.0)).close();
    let mut q = Path::new();
    q.move_to(v(0.0, 200.0)).line_to(v(100.0, 300.0)).line_to(v(200.0, 200.0)).line_to(v(200.0, 400.0)).line_to(v(0.0, 400.0)).close();
    let d = draw(&[Shape::fill(p, RED), Shape::fill(q, BLUE)]);
    let flat = drag(&d, v(100.0, 300.0), v(100.0, 203.0), FLOW);
    assert_eq!(flat.iter().map(segments).collect::<Vec<_>>(), [4, 4]);
    assert!((area(&flat) - 80_000.0).abs() < 1.0);
}

#[test]
fn points_snap_to_points_and_lines_and_stay_joined() {
    let d = draw(&[line(v(0.0, 0.0), v(100.0, 0.0), BLUE), line(v(200.0, -100.0), v(200.0, 100.0), BLUE)]);
    let from = v(100.0, 0.0);
    let point = snap(&d, from, v(195.0, 96.0), 9.0).unwrap();
    assert_eq!(point, Snap::Point(v(200.0, 100.0)));
    let on = snap(&d, from, v(196.0, 20.0), 9.0).unwrap();
    assert!(matches!(on, Snap::Line(p) if p.distance(v(200.0, 20.0)) < 0.1), "{on:?}");
    assert_eq!(snap(&d, from, v(150.0, 20.0), 9.0), None);
    for s in [point, on] {
        let joined = drag(&d, from, s.at(), Curves::Flow { unify: 0.0 });
        let away = s.at() + v(40.0, 10.0);
        let moved = drag(&joined, s.at(), away, Curves::Flow { unify: 0.0 });
        let ends = moved.iter().flat_map(|s| raw::subpaths(&s.path)).flat_map(|s| s.segs).filter(|g| g.c[0].distance(away) < 0.1 || g.c[3].distance(away) < 0.1).count();
        // The end of one line, or the middle of one, which counts twice.
        assert_eq!(ends, if s == point { 2 } else { 3 }, "{s:?}");
        assert!(off(&moved, s.at()) > 1.0);
    }
}

#[test]
fn small_moves_near_other_points_are_still_possible() {
    let d = draw(&[line(v(0.0, 0.0), v(100.0, 0.0), BLUE), line(v(106.0, 0.0), v(200.0, 50.0), BLUE)]);
    assert_eq!(snap(&d, v(100.0, 0.0), v(102.0, 0.0), 9.0), None);
    assert_eq!(snap(&d, v(100.0, 0.0), v(104.5, 0.0), 9.0), Some(Snap::Point(v(106.0, 0.0))));
}

#[test]
fn a_line_can_close_on_itself_but_nothing_is_squashed_away() {
    let d = draw(&[curve([v(0.0, 0.0), v(0.0, 100.0), v(100.0, 100.0), v(100.0, 0.0)])]);
    let ring = snap(&d, v(100.0, 0.0), v(4.0, 2.0), 9.0).unwrap();
    assert_eq!(ring, Snap::Point(v(0.0, 0.0)));
    let closed = drag(&d, v(100.0, 0.0), ring.at(), FLOW);
    assert!(art::fill(&closed, v(0.0, 55.0), &RED, 0.0, &[]).is_ok(), "{closed:?}");
    // A straight line's ends can't land on each other, nor a triangle's corner on its far side.
    assert_eq!(snap(&draw(&[line(v(0.0, 0.0), v(100.0, 0.0), BLUE)]), v(100.0, 0.0), v(3.0, 0.0), 9.0), None);
    let mut p = Path::new();
    p.move_to(v(0.0, 0.0)).line_to(v(200.0, 0.0)).line_to(v(100.0, 100.0)).close();
    let d = [Shape::fill(p, RED)];
    assert_eq!(snap(&d, v(100.0, 100.0), v(100.0, 3.0), 9.0), None);
    assert!(!art::reshape(&d, Grab::Corner(v(100.0, 100.0)), v(0.0, -97.0), FLOW, &[]).unwrap().is_empty());
}

/// A patchwork with no gaps. Dragging the points inside it must never open one, which would
/// change how much is covered.
#[test]
fn dragging_corners_never_opens_a_crack() {
    let (mut drags, mut fewer, mut snaps, mut worst) = (0, 0, 0, 0.0f32);
    for seed in 0..150 {
        let mut r = fastrand::Rng::with_seed(seed);
        let paint = |n: usize| Paint::Color(Color([n as u8 * 12, 90, 200, 255]));
        // Wide bricks over narrow ones, so some corners sit on the middle of another edge.
        let mut d = Vec::new();
        for row in 0..4 {
            let wide = if row % 2 == 0 { 100.0 } else { 133.333_33 };
            let count = if row % 2 == 0 { 4 } else { 3 };
            for n in 0..count {
                d.push(Shape::fill(Path::rect(n as f32 * wide, row as f32 * 100.0, wide, 100.0), paint(row * 4 + n)));
            }
        }
        let mut d = draw(&d);
        assert!((area(&d) - 160_000.0).abs() < 1.0);
        let mut made = None;
        for _ in 0..12 {
            let inside = |p: Vec2| p.x > 1.0 && p.y > 1.0 && p.x < 399.0 && p.y < 399.0;
            // Bend an edge now and then, so there are curves too.
            if r.f32() < 0.4 {
                let at = v(r.f32() * 360.0 + 20.0, r.f32() * 360.0 + 20.0);
                if let Some(g @ Grab::Edge(c, t)) = art::grab(&d, at, 20.0, &[])
                    && (0.2..0.8).contains(&t)
                    && inside(geom::walk::cubic_point(&c, 0.5))
                {
                    d = art::reshape(&d, g, v(r.f32() * 16.0 - 8.0, r.f32() * 16.0 - 8.0), FLOW, &[]).unwrap();
                    let out = (area(&d) - 160_000.0).abs();
                    assert!(out < 25.0, "seed {seed}: {out} px of crack or overlap after bending {c:?}");
                }
            }
            let corners: Vec<Vec2> = d.iter().flat_map(|s| s.path.anchors()).map(|(_, p)| p).filter(|p| inside(*p)).collect();
            let mut from = corners[r.usize(..corners.len())];
            let mut to = from + v(r.f32() * 36.0 - 18.0, r.f32() * 36.0 - 18.0);
            if let Some((p, back)) = made.take().filter(|_| r.f32() < 0.6) {
                // Put a new corner nearly back where it came from, so its curves can join again.
                (from, to) = (p, back + v(r.f32() * 6.0 - 3.0, r.f32() * 6.0 - 3.0));
            } else if r.f32() < 0.5 {
                // Pull a new corner out of the middle of an edge.
                let all: Vec<_> = d.iter().flat_map(|s| raw::subpaths(&s.path)).flat_map(|s| s.segs).map(|g| geom::walk::cubic_point(&g.c, 0.5)).filter(|p| inside(*p)).collect();
                from = all[r.usize(..all.len())];
                to = from + v(r.f32() * 24.0 - 12.0, r.f32() * 24.0 - 12.0);
                made = Some((to, from));
            }
            if !(15.0..385.0).contains(&to.x) || !(15.0..385.0).contains(&to.y) {
                continue;
            }
            if let Some(s) = snap(&d, from, to, 6.0) {
                to = s.at();
                snaps += 1;
            }
            let before = d.iter().map(segments).sum::<usize>();
            let Some(next) = art::reshape(&d, Grab::Corner(from), to - from, FLOW, &[]) else { continue };
            drags += 1;
            fewer += usize::from(next.iter().map(segments).sum::<usize>() < before);
            let out = (area(&next) - 160_000.0).abs();
            assert!(out < 25.0, "seed {seed}: {out} px of crack or overlap, dragging {from:?} to {to:?}");
            worst = worst.max(out);
            d = next;
        }
    }
    println!("{drags} drags, {fewer} joined curves, {snaps} snapped, at most {worst} px out");
    assert!(drags > 400 && fewer > 100);
}
