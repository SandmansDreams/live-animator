//! Gradients: where they lie, how shapes with them merge, and changing them.

use engine::art;
use engine::*;
use geom::{Affine, Path, Rect, Vec2};
use std::sync::Arc;

const RED: Color = Color([255, 0, 0, 255]);
const BLUE: Color = Color([0, 0, 255, 255]);

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}
fn gradient(round: bool) -> Gradient {
    let stops = vec![Stop { at: 0.0, color: RED }, Stop { at: 1.0, color: BLUE }];
    Gradient { stops, ..Gradient::from_color(RED, round) }
}
fn paint(g: Gradient) -> Paint {
    Paint::Gradient(Arc::new(g))
}
fn rect(x: f32, y: f32, w: f32, h: f32, p: &Paint) -> Shape {
    Shape::fill(Path::rect(x, y, w, h), p.clone()).painted(p)
}
fn grip(g: &Gradient, grip: Grip) -> Vec2 {
    g.grips().into_iter().find(|g| g.0 == grip).unwrap().1
}
fn close(a: Vec2, b: Vec2) -> bool {
    a.distance(b) < 0.01
}

#[test]
fn a_gradient_is_laid_over_what_it_paints_and_moves_with_it() {
    let s = rect(100.0, 50.0, 200.0, 80.0, &paint(gradient(false)));
    let g = s.paint.gradient().unwrap();
    assert!(close(grip(g, Grip::Start), v(100.0, 90.0)) && close(grip(g, Grip::End), v(300.0, 90.0)));
    let turned = Affine::translate(10.0, 20.0).mul(&Affine::rotate(1.0)).mul(&Affine::scale(2.0, 0.5));
    let moved = s.transformed(&turned);
    assert!(close(grip(moved.paint.gradient().unwrap(), Grip::End), turned.apply(v(300.0, 90.0))));
    // Taken off one shape, it goes over another the same way.
    let other = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(close(grip(s.paint.off(&s.bounds()).over(&other).gradient().unwrap(), Grip::End), v(10.0, 5.0)));
}

#[test]
fn only_the_same_gradient_in_the_same_place_joins() {
    let p = paint(gradient(false));
    let (a, b) = (rect(0.0, 0.0, 100.0, 100.0, &p), rect(50.0, 0.0, 100.0, 100.0, &p));
    // Each has its own, so the second cuts the first.
    let apart = art::add(std::slice::from_ref(&a), &[b]).0;
    assert_eq!(apart.len(), 2);
    let same = Shape { path: Path::rect(50.0, 0.0, 100.0, 100.0), ..a.clone() };
    assert_eq!(art::add(&[a], &[same]).0.len(), 1);
}

#[test]
fn the_bucket_lays_a_gradient_over_the_area_it_fills() {
    let ink = Paint::Color(Color([0, 0, 0, 255]));
    let mut outline = Path::rect(100.0, 100.0, 200.0, 100.0);
    outline.close_explicitly();
    let filled = art::fill(&[Shape::line(outline, ink, 4.0)], v(150.0, 150.0), &paint(gradient(false)), 0.0, &[]).unwrap();
    let g = filled.iter().find_map(|s| s.paint.gradient()).unwrap();
    assert!(grip(g, Grip::Start).distance(v(100.0, 150.0)) < 3.0 && grip(g, Grip::End).distance(v(300.0, 150.0)) < 3.0, "{g:?}");
}

#[test]
fn changing_the_colors_leaves_a_gradient_where_it_was() {
    let mut e = Editor::new(Project::new(Rate::whole(24).unwrap(), (640, 360)));
    let layer = e.project().main.layers[0].id;
    let plain = Paint::Color(RED);
    e.run(&Command::Draw { layer, frame: 0, hold: 1, shapes: vec![rect(0.0, 0.0, 100.0, 100.0, &plain)] }).unwrap();
    let now = |e: &Editor| e.project().drawings().next().unwrap().clone();
    let change = |e: &mut Editor, change: Change| {
        let from = now(e);
        e.run(&Command::ChangeShapes { layer, frame: 0, from, shapes: vec![0], change }).unwrap();
        now(e).shapes()[0].paint.clone()
    };
    let first = change(&mut e, Change::Paint { paint: paint(gradient(false)), lines: false });
    assert!(close(grip(first.gradient().unwrap(), Grip::End), v(100.0, 50.0)));
    let to = Arc::new(first.gradient().unwrap().along(v(20.0, 20.0), v(20.0, 80.0)));
    let laid = change(&mut e, Change::Regrade { from: first, to: to.clone(), lines: false });
    assert_eq!(laid, Paint::Gradient(to.clone()));
    let other = Gradient { stops: vec![Stop { at: 0.2, color: BLUE }, Stop { at: 1.0, color: RED }], ..gradient(false) };
    let recolored = change(&mut e, Change::Paint { paint: paint(other.clone()), lines: false });
    assert_eq!(recolored, paint(other.placed(to.place)));
    // Lines have their own color, and this shape isn't one.
    assert_eq!(change(&mut e, Change::Paint { paint: plain.clone(), lines: true }), recolored);
    assert_eq!(change(&mut e, Change::Paint { paint: plain.clone(), lines: false }), plain);
    e.undo();
    assert_eq!(now(&e).shapes()[0].paint, recolored);
}

#[test]
fn grips_put_the_gradient_where_they_are_dragged() {
    let g = gradient(false).over(&Rect::new(0.0, 0.0, 100.0, 40.0));
    let pulled = g.pulled(Grip::Start, v(30.0, -10.0)).unwrap();
    assert!(close(grip(&pulled, Grip::Start), v(30.0, -10.0)) && close(grip(&pulled, Grip::End), v(100.0, 20.0)));
    assert_eq!(g.pulled(Grip::Start, v(100.0, 20.0)), None, "nothing is left between the ends");
    let g = gradient(true).over(&Rect::new(0.0, 0.0, 100.0, 40.0));
    let turned = g.pulled(Grip::End, v(50.0, 120.0)).unwrap();
    assert!(close(grip(&turned, Grip::Middle), v(50.0, 20.0)) && close(grip(&turned, Grip::End), v(50.0, 120.0)));
    // Twice as long and a quarter turn, for the side of it too.
    assert!(close(grip(&turned, Grip::Side), v(10.0, 20.0)), "{:?}", grip(&turned, Grip::Side));
    let narrow = g.pulled(Grip::Side, v(70.0, 30.0)).unwrap();
    assert!(close(grip(&narrow, Grip::Side), v(50.0, 30.0)) && close(grip(&narrow, Grip::End), v(100.0, 20.0)));
}

#[test]
fn colors_run_into_each_other() {
    let g = gradient(false);
    assert_eq!([0.0, 0.5, 1.0].map(|t| g.color_at(t)), [RED, Color([128, 0, 128, 255]), BLUE]);
    assert_eq!(g.average(), Color([128, 0, 128, 255]));
    // A color that can't be seen doesn't count towards the average.
    let fades = Gradient { stops: vec![Stop { at: 0.0, color: RED }, Stop { at: 1.0, color: Color([0, 0, 255, 0]) }], ..g };
    let Color([r, _, b, a]) = fades.average();
    assert!(r > b && a.abs_diff(128) < 2);
    let mess = Gradient { stops: vec![Stop { at: 3.0, color: RED }, Stop { at: f32::NAN, color: BLUE }], focus: 5.0, round: true, ..fades };
    let tidy = mess.tidy();
    assert_eq!(tidy.stops.iter().map(|s| (s.at, s.color)).collect::<Vec<_>>(), [(0.0, BLUE), (1.0, RED)]);
    assert!(tidy.focus < 1.0);
}

#[test]
fn a_title_has_one_gradient_over_all_of_its_letters() {
    let mut words = title::Words::new("Wide words", 100.0);
    words.paint = paint(gradient(false));
    let t = Title::new(&words, Vec2::ZERO);
    let shapes = t.drawing().shapes();
    assert!(shapes.len() > 3 && shapes.iter().all(|s| s.paint == shapes[0].paint));
    let g = shapes[0].paint.gradient().unwrap();
    let area = shapes.iter().fold(Rect::EMPTY, |r, s| r.union(&s.bounds()));
    assert!((grip(g, Grip::End).x - area.max.x).abs() < 0.1 && (grip(g, Grip::Start).x - area.min.x).abs() < 0.1);
}
