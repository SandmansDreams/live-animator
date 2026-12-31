//! Shape groups, which keep artwork apart, and point groups, which keep points together.

use engine::art::{self, Grab};
use engine::corners::Curves;
use engine::*;
use geom::{Affine, Path, PathCmd, Vec2, raw};

const RED: Paint = Paint::Color(Color([255, 0, 0, 255]));
const BLUE: Paint = Paint::Color(Color([0, 0, 255, 255]));
const FLOW: Curves = Curves::Flow { unify: 5.0 };

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}
fn rect(x: f32, y: f32, w: f32, h: f32, p: &Paint) -> Shape {
    let mut path = Path::rect(x, y, w, h);
    path.close_explicitly();
    Shape::fill(path, p.clone())
}
fn line(a: Vec2, b: Vec2) -> Shape {
    Shape::line(Path::line(a, b), BLUE, 4.0)
}
fn area(s: &Shape) -> f32 {
    let one = |p: &[Vec2]| (0..p.len()).map(|i| p[i].cross(p[(i + 1) % p.len()])).sum::<f32>() / 2.0;
    s.path.flatten(&Affine::IDENTITY, 0.05).iter().map(|l| one(&l.points)).sum::<f32>().abs()
}
fn has(shapes: &[Shape], p: Vec2) -> bool {
    groups::points(shapes).iter().any(|q| q.distance(p) < 0.3)
}
/// The color showing at a point.
fn at(shapes: &[Shape], x: f32, y: f32) -> Option<Paint> {
    art::hit(shapes, v(x, y), 0.0).map(|n| shapes[n].paint.clone())
}

/// A drawing on a new project's only layer, and a way to change it.
struct Cel {
    e: Editor,
    layer: Id,
}

impl Cel {
    fn new(shapes: &[Shape]) -> Cel {
        let e = Editor::new(Project::new(Rate::whole(24).unwrap(), (640, 360)));
        let layer = e.project().main.layers[0].id;
        let mut c = Cel { e, layer };
        shapes.iter().for_each(|s| drop(c.draw(s.clone())));
        c
    }
    fn drawing(&self) -> std::sync::Arc<Drawing> {
        self.e.project().main.layers[0].items[0].drawing_at(Tick::ZERO).unwrap().clone()
    }
    fn shapes(&self) -> Vec<Shape> {
        self.drawing().shapes().to_vec()
    }
    fn draw(&mut self, s: Shape) -> Vec<usize> {
        self.e.run(&Command::Draw { layer: self.layer, frame: 0, hold: 1, shapes: vec![s] }).unwrap().shapes
    }
    fn change(&mut self, shapes: &[usize], change: Change) -> Result<Vec<usize>, Refused> {
        let from = self.drawing();
        self.e.run(&Command::ChangeShapes { layer: self.layer, frame: 0, from, shapes: shapes.to_vec(), change }).map(|d| d.shapes)
    }
    fn tie(&mut self, points: &[Vec2], tie: bool) -> Result<(), Refused> {
        self.e.run(&Command::TiePoints { layer: self.layer, frame: 0, points: points.to_vec(), tie, inside: vec![] }).map(drop)
    }
    fn drag(&mut self, from: Vec2, by: Vec2, curves: Curves) {
        self.e.run(&Command::Reshape { layer: self.layer, frame: 0, grab: Grab::Corner(from), by, curves, inside: vec![] }).unwrap();
    }
}

// ----- shape groups -------------------------------------------------------------------------------

#[test]
fn a_group_neither_cuts_nor_merges_with_what_it_is_on() {
    let mut c = Cel::new(&[rect(0.0, 0.0, 100.0, 100.0, &RED), rect(200.0, 0.0, 50.0, 50.0, &BLUE)]);
    let blue = c.shapes().iter().position(|s| s.paint == BLUE).unwrap();
    let group = c.change(&[blue], Change::Group(0)).unwrap();
    assert_eq!(c.e.can_undo(), Some("Group"));
    let group = c.change(&group, Change::Move(Affine::translate(-180.0, 10.0))).unwrap();
    let s = c.shapes();
    assert_eq!((s.len(), area(&s[0]).round(), area(&s[1]).round()), (2, 10_000.0, 2500.0));
    assert_eq!(at(&s, 40.0, 40.0), Some(BLUE));
    // What's drawn later goes under it and leaves it whole.
    c.draw(rect(30.0, 0.0, 20.0, 300.0, &BLUE));
    let s = c.shapes();
    assert_eq!(area(s.last().unwrap()).round(), 2500.0);
    assert_eq!(s.last().unwrap().groups.len(), 1);
    // Ungrouped, it's like any other shape: the same colors become one.
    let last = s.len() - 1;
    assert_eq!(group, [1]);
    c.change(&[last], Change::Ungroup(0)).unwrap();
    let s = c.shapes();
    assert!(s.iter().all(|s| s.groups.is_empty()));
    assert_eq!(s.iter().filter(|s| s.paint == BLUE).count(), 1, "{s:?}");
    assert_eq!(s.iter().filter(|s| s.paint == RED).map(area).sum::<f32>().round(), 10_000.0 - 2500.0 - 20.0 * 100.0 + 20.0 * 50.0);
}

#[test]
fn groups_hold_other_groups_and_come_apart_one_at_a_time() {
    let mut c = Cel::new(&[rect(0.0, 0.0, 50.0, 50.0, &RED), rect(100.0, 0.0, 50.0, 50.0, &BLUE), rect(200.0, 0.0, 50.0, 50.0, &RED)]);
    let find = |c: &Cel, x: f32| art::hit(&c.shapes(), v(x, 25.0), 0.0).unwrap();
    let pair = [find(&c, 25.0), find(&c, 125.0)];
    let inner = c.change(&pair, Change::Group(0)).unwrap();
    assert_eq!(c.change(&inner, Change::Group(0)), Err(Refused("That's a group already.")));
    let all = [inner, vec![find(&c, 225.0)]].concat();
    let all = c.change(&all, Change::Group(0)).unwrap();
    assert_eq!(all, [0, 1, 2]);
    let s = c.shapes();
    // The loose one is under the group.
    assert_eq!(s.iter().map(|s| s.groups.len()).collect::<Vec<_>>(), [1, 2, 2]);
    let (outer, n) = (s[0].groups.clone(), find(&c, 125.0));
    assert_eq!(groups::unit(&s, n, &[]), [0, 1, 2]);
    assert_eq!(groups::unit(&s, n, &outer), [1, 2]);
    assert_eq!(groups::unit(&s, n, &s[n].groups), [n]);
    assert_eq!(groups::unit(&s, 0, &outer), [0]);
    c.change(&all, Change::Ungroup(0)).unwrap();
    let s = c.shapes();
    assert_eq!(s.iter().map(|s| s.groups.len()).collect::<Vec<_>>(), [0, 1, 1]);
    assert_eq!(c.change(&[0], Change::Ungroup(0)), Err(Refused("That isn't a group.")));
}

#[test]
fn drawing_erasing_filling_and_pulling_stay_in_the_group_being_edited() {
    let mut c = Cel::new(&[rect(0.0, 0.0, 100.0, 100.0, &RED)]);
    c.change(&[0], Change::Group(0)).unwrap();
    c.draw(rect(-100.0, 40.0, 300.0, 20.0, &BLUE));
    let inside = c.shapes().last().unwrap().groups.clone();
    let (layer, frame) = (c.layer, 0);
    // Drawn inside it, the same color joins it and another cuts it.
    c.draw(Shape { groups: inside.clone(), ..rect(90.0, 0.0, 50.0, 100.0, &RED) });
    let s = c.shapes();
    assert_eq!((s.len(), area(&s[1]).round(), area(&s[0]).round()), (2, 14_000.0, 6000.0));
    // From outside, the eraser goes under it, and says so when that's all there was.
    let rub = |along: Path, inside: &[Id]| Command::Erase { layer, frame, along, inside: inside.to_vec() };
    c.e.run(&rub(Path::rect(-200.0, 45.0, 400.0, 10.0), &[])).unwrap();
    assert_eq!(area(c.shapes().last().unwrap()).round(), 14_000.0);
    let refused = c.e.run(&rub(Path::rect(60.0, 5.0, 10.0, 10.0), &[])).unwrap_err();
    assert!(refused.0.contains("in a group"), "{refused:?}");
    c.e.run(&rub(Path::rect(0.0, 0.0, 200.0, 50.0), &inside)).unwrap();
    assert_eq!(area(c.shapes().last().unwrap()).round(), 7000.0);
    // The bucket gets at any fill it can see.
    c.e.run(&Command::Fill { layer, frame, at: v(50.0, 80.0), paint: BLUE, gap: 0.0, inside: vec![] }).unwrap();
    let s = c.shapes();
    assert_eq!((&s.last().unwrap().paint, &s.last().unwrap().groups), (&BLUE, &inside));
    // Edges only bend in the group they're in.
    let grab = art::grab(&s, v(140.0, 75.0), 5.0, &inside).unwrap();
    c.e.run(&Command::Reshape { layer, frame, grab, by: v(40.0, 0.0), curves: FLOW, inside: inside.clone() }).unwrap();
    let now = c.shapes();
    assert_eq!(now[..now.len() - 1], s[..s.len() - 1]);
    assert!(area(now.last().unwrap()) > 7500.0);
}

#[test]
fn a_box_takes_whole_groups_and_cuts_only_what_is_loose() {
    let g = Id::new();
    let there = [rect(0.0, 0.0, 100.0, 100.0, &RED), Shape { groups: vec![g], ..rect(150.0, 0.0, 50.0, 50.0, &BLUE) }, Shape { groups: vec![g], ..rect(210.0, 0.0, 50.0, 50.0, &RED) }];
    let cut = |b: Path| art::cut(&there, &b, &[]).unwrap();
    // Half of the group isn't enough.
    let (s, inside) = cut(Path::rect(50.0, -10.0, 155.0, 200.0));
    assert_eq!((s.len(), inside.len()), (4, 1));
    let (s, inside) = cut(Path::rect(50.0, -10.0, 300.0, 200.0));
    assert_eq!((s.len(), inside.len()), (4, 3));
    assert!(s[inside[0]].groups.is_empty());
}

#[test]
fn copies_are_groups_of_their_own() {
    let g = Id::new();
    let one = [Shape { groups: vec![g], ..rect(0.0, 0.0, 10.0, 10.0, &RED) }, Shape { groups: vec![g], ..rect(20.0, 0.0, 10.0, 10.0, &RED) }];
    let two = groups::copies(&one, &[]);
    assert!(two[0].groups == two[1].groups && two[0].groups != one[0].groups);
    let (all, new) = art::add(&one, &two);
    assert_eq!((all.len(), new), (4, vec![2, 3]));
}

#[test]
fn a_shape_taken_out_of_a_group_leaves_it_and_a_whole_group_stays_one() {
    let mut c = Cel::new(&[rect(0.0, 0.0, 50.0, 50.0, &RED), rect(100.0, 0.0, 50.0, 50.0, &BLUE)]);
    c.change(&[0, 1], Change::Group(0)).unwrap();
    for (shapes, left) in [(vec![0], 0), (vec![0, 1], 1)] {
        let mut p = Editor::new(Project::clone(c.e.project()));
        p.run(&Command::MakeSceneOf { layer: c.layer, frame: 0, from: c.drawing(), shapes }).unwrap();
        let scene = p.project().scenes.last().unwrap();
        let drawing = scene.timeline.layers[0].items[0].drawing_at(Tick::ZERO).unwrap();
        assert_eq!(drawing.shapes()[0].groups.len(), left);
    }
}

// ----- point groups -------------------------------------------------------------------------------

#[test]
fn grouped_points_move_together_on_shapes_and_lines() {
    let mut c = Cel::new(&[rect(0.0, 0.0, 100.0, 100.0, &RED), line(v(200.0, 0.0), v(200.0, 100.0))]);
    assert_eq!(c.tie(&[v(100.0, 0.0)], true), Err(Refused("Select two or more points to group them.")));
    c.tie(&[v(100.0, 0.0), v(200.0, 100.0)], true).unwrap();
    assert_eq!(c.e.can_undo(), Some("Group Points"));
    for curves in [FLOW, Curves::Stiff] {
        let mut c = Cel { e: Editor::new(Project::clone(c.e.project())), layer: c.layer };
        c.drag(v(100.0, 0.0), v(20.0, -30.0), curves);
        let s = c.shapes();
        assert!(has(&s, v(120.0, -30.0)) && has(&s, v(220.0, 70.0)) && has(&s, v(200.0, 0.0)) && has(&s, v(100.0, 100.0)), "{s:?}");
        // Still grouped, wherever they are now, and from either end.
        c.drag(v(220.0, 70.0), v(-20.0, 30.0), curves);
        let s = c.shapes();
        assert!(has(&s, v(100.0, 0.0)) && has(&s, v(200.0, 100.0)), "{s:?}");
        c.tie(&[v(100.0, 0.0), v(200.0, 100.0)], false).unwrap();
        c.drag(v(100.0, 0.0), v(20.0, -30.0), curves);
        assert!(has(&c.shapes(), v(200.0, 100.0)));
        assert!(c.tie(&[v(200.0, 100.0)], false).is_err());
    }
}

#[test]
fn a_side_with_both_ends_grouped_moves_as_it_is() {
    let mut p = Path::new();
    p.move_to(v(0.0, 0.0)).cubic_to(v(30.0, -40.0), v(70.0, -40.0), v(100.0, 0.0)).line_to(v(100.0, 100.0)).line_to(v(0.0, 100.0)).line_to(v(0.0, 0.0)).close();
    let mut c = Cel::new(&[Shape::fill(p, RED)]);
    c.tie(&[v(0.0, 0.0), v(100.0, 0.0)], true).unwrap();
    c.drag(v(0.0, 0.0), v(10.0, -50.0), FLOW);
    let s = c.shapes();
    assert_eq!(s.len(), 1);
    let curve = s[0].path.cmds.iter().find_map(|c| if let PathCmd::CubicTo(a, b, _) = c { Some([*a, *b]) } else { None }).unwrap();
    let mut handles = curve;
    handles.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert!(handles[0].distance(v(40.0, -90.0)) < 0.2 && handles[1].distance(v(80.0, -90.0)) < 0.2, "{handles:?}");
}

#[test]
fn a_smooth_point_stays_smooth_when_it_moves() {
    let mut c = Cel::new(&[Shape::fill(Path::ellipse(100.0, 100.0, 50.0, 50.0), RED)]);
    let top = v(100.0, 50.0);
    assert!(has(&c.shapes(), top));
    c.e.run(&Command::MovePoints { layer: c.layer, frame: 0, points: vec![top], by: v(0.0, -30.0), curves: FLOW, inside: vec![] }).unwrap();
    let s = c.shapes();
    let now = v(100.0, 20.0);
    assert!(has(&s, now), "{s:?}");
    let edges = raw::edges_at(&raw::subpaths(&s[0].path), now, 0.2);
    assert_eq!(edges.len(), 2);
    let dir = |e: &raw::Seg| (e.c[1] - e.c[0]).normalized();
    assert!(dir(&edges[0]).dot(dir(&edges[1])) < -0.99, "{edges:?}");
}

#[test]
fn points_stay_grouped_when_shapes_move_merge_and_get_cut() {
    let mut c = Cel::new(&[rect(0.0, 0.0, 100.0, 100.0, &RED)]);
    c.tie(&[v(0.0, 0.0), v(100.0, 0.0)], true).unwrap();
    // Cut in two by a line, and with a lump on the side.
    c.draw(rect(40.0, -10.0, 10.0, 200.0, &BLUE));
    c.draw(rect(50.0, 90.0, 100.0, 20.0, &RED));
    let s = c.shapes();
    assert_eq!(s.iter().map(|s| s.ties.len()).sum::<usize>(), 2, "{s:?}");
    let all: Vec<usize> = (0..s.len()).collect();
    c.change(&all, Change::Move(Affine::translate(300.0, 0.0))).unwrap();
    assert_eq!(groups::together(&c.shapes(), &[v(300.0, 0.0)]).len(), 2);
    // And a shape that shares the corner knows it too.
    let mut c = Cel::new(&[rect(0.0, 0.0, 100.0, 100.0, &RED), rect(100.0, 0.0, 100.0, 100.0, &BLUE)]);
    c.tie(&[v(100.0, 0.0), v(200.0, 100.0)], true).unwrap();
    c.drag(v(100.0, 0.0), v(0.0, -20.0), FLOW);
    let s = c.shapes();
    assert_eq!(s.iter().map(area).sum::<f32>().round(), 20_000.0 + 1000.0, "{s:?}");
}

#[test]
fn nothing_goes_wrong_however_points_are_grouped_and_dragged() {
    let mut r = fastrand::Rng::with_seed(7);
    for round in 0..60 {
        let at = |r: &mut fastrand::Rng| v(r.f32() * 300.0, r.f32() * 300.0);
        let mut d: Vec<Shape> = Vec::new();
        for n in 0..5 {
            let p = at(&mut r);
            let s = match n % 3 {
                0 => rect(p.x, p.y, 80.0, 60.0, if n < 2 { &RED } else { &BLUE }),
                1 => Shape::fill(Path::ellipse(p.x, p.y, 50.0, 40.0), BLUE),
                _ => line(p, at(&mut r)),
            };
            d = art::add(&d, &[s]).0;
        }
        for _ in 0..6 {
            let all = groups::points(&d);
            let some: Vec<Vec2> = (0..r.usize(1..5)).map(|_| all[r.usize(..all.len())]).collect();
            let curves = if r.bool() { FLOW } else { Curves::Stiff };
            if let Some(new) = art::move_points(&d, &some, v(r.f32() * 60.0 - 30.0, r.f32() * 60.0 - 30.0), curves, &[]) {
                assert!(new.iter().all(|s| s.path.anchors().iter().all(|(_, p)| p.is_finite())), "round {round}");
                d = new;
            }
            if d.is_empty() || groups::points(&d).is_empty() {
                break;
            }
        }
    }
}
