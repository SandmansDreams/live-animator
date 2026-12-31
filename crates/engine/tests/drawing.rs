//! Drawing the way Flash does it: shapes merge, cut and fill each other.

use engine::art::{self, Grab};
use engine::corners::Curves;
use engine::*;
use geom::brush::{self, Sample, Tip};
use geom::{Affine, Path, Vec2};
use std::time::Instant;

const RED: Paint = Paint::Color(Color([255, 0, 0, 255]));
const BLUE: Paint = Paint::Color(Color([0, 0, 255, 255]));

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}
fn rect(x: f32, y: f32, w: f32, h: f32, p: Paint) -> Shape {
    Shape::fill(Path::rect(x, y, w, h), p)
}
fn line(a: Vec2, b: Vec2) -> Shape {
    Shape::line(Path::line(a, b), BLUE, 4.0)
}
fn draw(all: &[Shape]) -> Vec<Shape> {
    all.iter().fold(Vec::new(), |d, s| art::add(&d, std::slice::from_ref(s)).0)
}
/// The color showing at a point.
fn at(shapes: &[Shape], x: f32, y: f32) -> Option<Paint> {
    art::hit(shapes, v(x, y), 0.0).map(|n| shapes[n].paint.clone())
}
fn area(shapes: &[Shape]) -> f32 {
    let of = |s: &Shape| {
        let loops = s.path.flatten(&Affine::IDENTITY, 0.05);
        loops.iter().map(|l| (0..l.points.len()).map(|i| l.points[i].cross(l.points[(i + 1) % l.points.len()])).sum::<f32>() / 2.0).sum::<f32>().abs()
    };
    shapes.iter().filter(|s| s.width.is_none()).map(of).sum()
}

#[test]
fn same_colors_join_and_other_colors_cut() {
    let joined = draw(&[rect(0.0, 0.0, 100.0, 100.0, RED), rect(50.0, 0.0, 100.0, 100.0, RED)]);
    assert_eq!(joined.len(), 1);
    assert!((area(&joined) - 15_000.0).abs() < 20.0);
    let cut = draw(&[rect(0.0, 0.0, 100.0, 100.0, RED), rect(25.0, 25.0, 50.0, 50.0, BLUE)]);
    assert_eq!(cut.len(), 2);
    assert_eq!((at(&cut, 10.0, 10.0), at(&cut, 50.0, 50.0)), (Some(RED), Some(BLUE)));
    assert!((area(&cut) - 10_000.0).abs() < 20.0, "the red shape kept what the blue one covers");
}

#[test]
fn moving_a_shape_away_leaves_the_hole_it_cut() {
    let d = draw(&[rect(0.0, 0.0, 100.0, 100.0, RED), rect(25.0, 25.0, 50.0, 50.0, BLUE)]);
    let mut e = Editor::new(Project::new(Rate::whole(24).unwrap(), (640, 360)));
    let layer = e.project().main.layers[0].id;
    e.run(&Command::Draw { layer, frame: 0, hold: 1, shapes: d }).unwrap();
    let from = e.project().drawings().next().unwrap().clone();
    let blue = art::hit(from.shapes(), v(50.0, 50.0), 0.0).unwrap();
    let go = |by: f32| Command::ChangeShapes { layer, frame: 0, from: from.clone(), shapes: vec![blue], change: Change::Move(Affine::translate(by, 0.0)) };
    // Dropped on the red, then carried on past it. Working from where it was picked up means
    // the stop along the way does no damage.
    e.run(&go(20.0)).unwrap();
    let done = e.run(&go(200.0)).unwrap();
    let now = e.project().drawings().next().unwrap().shapes().to_vec();
    assert_eq!(at(&now, 50.0, 50.0), None);
    assert_eq!((at(&now, 90.0, 50.0), at(&now, 250.0, 50.0)), (Some(RED), Some(BLUE)));
    assert_eq!(done.shapes.iter().map(|n| now[*n].paint.clone()).collect::<Vec<_>>(), [BLUE]);
    assert!((area(&now) - 10_000.0).abs() < 20.0);
}

#[test]
fn erasing_splits_fills_and_lines() {
    let d = draw(&[rect(0.0, 0.0, 100.0, 40.0, RED), line(v(-20.0, 20.0), v(120.0, 20.0))]);
    let left = art::erase(&d, &Path::rect(40.0, -10.0, 20.0, 60.0), &[]).unwrap();
    assert_eq!(at(&left, 50.0, 10.0), None);
    assert_eq!(at(&left, 50.0, 20.0), None);
    assert_eq!((at(&left, 20.0, 10.0), at(&left, 80.0, 10.0), at(&left, 20.0, 20.0)), (Some(RED), Some(RED), Some(BLUE)));
    assert_eq!(art::erase(&left, &Path::rect(-100.0, -100.0, 400.0, 400.0), &[]).unwrap(), []);
}

#[test]
fn the_bucket_fills_closed_areas_only() {
    let (a, b, c, d) = (v(0.0, 0.0), v(100.0, 0.0), v(100.0, 100.0), v(0.0, 100.0));
    let closed = draw(&[line(a, b), line(b, c), line(c, d), line(d, a)]);
    let filled = art::fill(&closed, v(50.0, 50.0), &RED, 0.0, &[]).unwrap();
    assert_eq!(at(&filled, 50.0, 50.0), Some(RED));
    assert_eq!(at(&filled, 0.0, 50.0), Some(BLUE), "the fill covered the line");
    assert!((area(&filled) - 10_000.0).abs() < 20.0);
    assert!(art::fill(&closed, v(150.0, 50.0), &RED, 48.0, &[]).is_err(), "filled the outside");
    // Recoloring joins it to its neighbors of the same color.
    let blue = art::fill(&filled, v(50.0, 50.0), &BLUE, 0.0, &[]).unwrap();
    assert_eq!(at(&blue, 50.0, 50.0), Some(BLUE));

    let open = draw(&[line(a, b), line(b, c), line(c, d), line(d, v(0.0, 8.0))]);
    assert!(art::fill(&open, v(50.0, 50.0), &RED, 0.0, &[]).is_err());
    let filled = art::fill(&open, v(50.0, 50.0), &RED, 12.0, &[]).unwrap();
    assert!((area(&filled) - 10_000.0).abs() < 120.0, "area {}", area(&filled));
    assert_eq!((at(&filled, 96.0, 96.0), at(&filled, -10.0, 5.0)), (Some(RED), None));
}

/// A wobbly brush stroke along some points.
fn stroke(points: &[Vec2], size: f32) -> Path {
    let samples: Vec<Sample> = points.iter().enumerate().map(|(n, p)| Sample::new(*p, 0.6 + 0.4 * (n as f32).sin())).collect();
    brush::outline(&samples, &Tip::round(size), 1.0, 0.25)
}

#[test]
fn the_bucket_fills_a_circle_drawn_with_the_brush() {
    let ring = |from: f32, to: f32| -> Vec<Vec2> {
        (0..=60).map(|k| (from + (to - from) * k as f32 / 60.0).to_radians()).map(|a| v(300.0 + 100.0 * a.cos(), 300.0 + 100.0 * a.sin())).collect()
    };
    let closed = draw(&[Shape::fill(stroke(&ring(0.0, 370.0), 8.0), BLUE)]);
    let filled = art::fill(&closed, v(300.0, 300.0), &RED, 0.0, &[]).unwrap();
    assert_eq!((at(&filled, 300.0, 300.0), at(&filled, 385.0, 300.0)), (Some(RED), Some(RED)));
    // A gap of about 9 px.
    let open = draw(&[Shape::fill(stroke(&ring(0.0, 351.0), 8.0), BLUE)]);
    assert!(art::fill(&open, v(300.0, 300.0), &RED, 0.0, &[]).is_err());
    let filled = art::fill(&open, v(300.0, 300.0), &RED, 24.0, &[]).unwrap();
    assert_eq!((at(&filled, 300.0, 300.0), at(&filled, 220.0, 300.0), at(&filled, 420.0, 300.0)), (Some(RED), Some(RED), None));
}

#[test]
fn pulling_an_edge_bends_both_shapes_along_it() {
    let d = draw(&[rect(0.0, 0.0, 100.0, 100.0, RED), rect(100.0, 0.0, 100.0, 100.0, BLUE)]);
    let grab = art::grab(&d, v(101.0, 50.0), 4.0, &[]).unwrap();
    assert!(matches!(grab, Grab::Edge(..)));
    let bent = art::reshape(&d, grab, v(30.0, 0.0), Curves::Stiff, &[]).unwrap();
    assert_eq!((at(&bent, 120.0, 50.0), at(&bent, 104.0, 3.0), at(&bent, 140.0, 50.0)), (Some(RED), Some(BLUE), Some(BLUE)));
    assert!((area(&bent) - 20_000.0).abs() < 40.0, "a crack or an overlap opened between them");
    // A corner takes both edges with it.
    let grab = art::grab(&d, v(1.0, 1.0), 4.0, &[]).unwrap();
    assert!(matches!(grab, Grab::Corner(_)));
    for curves in [Curves::Stiff, Curves::Flow { unify: 5.0 }] {
        let pulled = art::reshape(&d, grab, v(-50.0, -50.0), curves, &[]).unwrap();
        assert_eq!(at(&pulled, -30.0, -30.0), Some(RED));
    }
}

#[test]
fn a_marquee_cuts_what_it_crosses() {
    let d = draw(&[rect(0.0, 0.0, 100.0, 100.0, RED)]);
    let (cut, inside) = art::cut(&d, &Path::rect(50.0, -10.0, 100.0, 200.0), &[]).unwrap();
    assert_eq!((cut.len(), inside.len()), (2, 1));
    let half = &cut[inside[0]];
    assert!((area(std::slice::from_ref(half)) - 5000.0).abs() < 20.0);
}

#[test]
fn a_marquee_cuts_every_shape_in_its_way() {
    let d = draw(&[rect(600.0, 300.0, 400.0, 400.0, RED), rect(700.0, 400.0, 100.0, 100.0, BLUE)]);
    let (cut, inside) = art::cut(&d, &Path::rect(500.0, 200.0, 250.0, 600.0), &[]).unwrap();
    let picked: Vec<Shape> = inside.iter().map(|n| cut[*n].clone()).collect();
    let rest = art::without(&cut, &inside);
    for (x, y, p) in [(650.0, 350.0, Some(RED)), (720.0, 450.0, Some(BLUE)), (780.0, 450.0, None), (900.0, 650.0, None)] {
        assert_eq!(at(&picked, x, y), p, "picked at {x} {y}");
    }
    assert_eq!((at(&rest, 720.0, 450.0), at(&rest, 780.0, 450.0), at(&rest, 900.0, 650.0)), (None, Some(BLUE), Some(RED)));
}

#[test]
fn locked_swatches_change_everything_tied_to_them() {
    let mut e = Editor::new(Project::new(Rate::whole(24).unwrap(), (640, 360)));
    let layer = e.project().main.layers[0].id;
    let mut s = Swatch { locked: true, ..Swatch::new("Shirt", Color([1, 2, 3, 255])) };
    e.run(&Command::AddSwatch(s.clone())).unwrap();
    e.run(&Command::Draw { layer, frame: 0, hold: 1, shapes: vec![rect(0.0, 0.0, 9.0, 9.0, s.paint())] }).unwrap();
    s.color = Color([9, 9, 9, 255]);
    e.run(&Command::ChangeSwatch(s.clone())).unwrap();
    let paint = |e: &Editor| e.project().drawings().next().unwrap().shapes()[0].paint.clone();
    assert_eq!(palette::color_of(&e.project().palette, &paint(&e)), s.color);
    // Without the swatch, the artwork keeps its color.
    e.run(&Command::DeleteSwatch(s.id)).unwrap();
    assert_eq!(paint(&e), Paint::Color(s.color));
    e.undo();
    s.locked = false;
    e.run(&Command::ChangeSwatch(s.clone())).unwrap();
    s.color = Color([200, 0, 0, 255]);
    e.run(&Command::ChangeSwatch(s)).unwrap();
    assert_eq!(paint(&e), Paint::Color(Color([9, 9, 9, 255])));
}

#[test]
fn a_color_can_be_tied_to_a_swatch_everywhere() {
    let mut e = Editor::new(Project::new(Rate::whole(24).unwrap(), (1920, 1080)));
    let layer = e.project().main.layers[0].id;
    let green = Paint::Color(Color([0, 200, 0, 255]));
    let line = Shape::line(geom::Path::line(v(0.0, 90.0), v(50.0, 90.0)), green.clone(), 3.0);
    e.run(&Command::Draw { layer, frame: 0, hold: 1, shapes: vec![rect(0.0, 0.0, 9.0, 9.0, green.clone()), rect(20.0, 0.0, 9.0, 9.0, RED), line] }).unwrap();
    // Inside a scene that's used twice, too.
    let first = e.project().main.layers[0].items[0].id;
    e.run(&Command::MakeScene(vec![first])).unwrap();
    let scene = e.project().scenes[0].id;
    e.run(&Command::PlaceScene { scene, layer, frame: 40, at: Vec2::ZERO }).unwrap();
    e.run(&Command::Draw { layer, frame: 30, hold: 1, shapes: vec![rect(0.0, 0.0, 9.0, 9.0, green.clone())] }).unwrap();
    assert_eq!(palette::count(e.project(), &[green.clone()]), 3);
    assert_eq!(palette::count(e.project(), &[green.clone(), RED]), 4);

    let s = Swatch::new("Leaf", Color([0, 200, 0, 255]));
    let before = e.project().clone();
    e.run(&Command::TieColor { color: s.color, to: s.clone() }).unwrap();
    let tied = Paint::Swatch(s.id);
    assert_eq!((palette::count(e.project(), &[green.clone()]), palette::count(e.project(), &[tied.clone()]), palette::count(e.project(), &[RED])), (0, 3, 1));
    assert!(e.project().palette.iter().any(|p| p.id == s.id && p.locked));
    assert!(e.run(&Command::TieColor { color: s.color, to: s.clone() }).is_err(), "there's nothing left to tie");
    // More of the same color can go to the same swatch later.
    e.run(&Command::Draw { layer, frame: 31, hold: 1, shapes: vec![rect(0.0, 0.0, 9.0, 9.0, green)] }).unwrap();
    e.run(&Command::TieColor { color: s.color, to: s.clone() }).unwrap();
    assert_eq!(palette::count(e.project(), &[tied]), 4);
    assert_eq!(e.project().palette.iter().filter(|p| p.id == s.id).count(), 1);
    (0..3).for_each(|_| assert!(e.undo()));
    assert_eq!(*e.project(), before);
}

/// A messy drawing session. Nothing may crash, and what's drawn must be what shows.
#[test]
fn a_long_messy_drawing_stays_right() {
    let mut rng = fastrand::Rng::with_seed(7);
    let paints = [RED, BLUE, Paint::Color(Color([0, 200, 0, 255])), Paint::Swatch(Id(5))];
    let mut d: Vec<Shape> = Vec::new();
    let (mut wrong, mut worst, mut checked, mut unfillable) = (0, 0.0_f64, 0, 0);
    let mut times = Vec::new();
    for n in 0..400 {
        let mut p = v(rng.f32() * 1800.0, rng.f32() * 1000.0);
        let mut heading = rng.f32() * std::f32::consts::TAU;
        let points: Vec<Vec2> = (0..20)
            .map(|_| {
                heading += rng.f32() - 0.5;
                p = p + v(heading.cos(), heading.sin()) * 9.0;
                p
            })
            .collect();
        let path = stroke(&points, 6.0 + rng.f32() * 18.0);
        let paint = paints[rng.usize(..4)].clone();
        let began = Instant::now();
        if n % 7 == 6 {
            if let Ok(left) = art::erase(&d, &path, &[]) {
                d = left;
                for q in &points[2..18] {
                    checked += 1;
                    wrong += usize::from(art::hit(&d, *q, 0.0).is_some_and(|n| d[n].width.is_none()));
                }
            }
        } else if n % 7 == 5 {
            d = art::add(&d, &[Shape::line(Path::line(points[0], points[19]), paint, 3.0)]).0;
        } else if n % 7 == 4 {
            match art::fill(&d, points[10], &paint, 12.0, &[]) {
                Ok(new) => {
                    d = new;
                    checked += 1;
                    wrong += usize::from(!d.iter().any(|s| s.width.is_none() && s.paint == paint && s.path.contains(points[10], &Affine::IDENTITY, art::RULE)));
                }
                Err(_) => unfillable += 1,
            }
        } else {
            d = art::add(&d, &[Shape::fill(path, paint.clone())]).0;
            for q in &points[2..18] {
                checked += 1;
                let shows = d.iter().rev().find(|s| s.width.is_none() && s.path.contains(*q, &Affine::IDENTITY, art::RULE));
                wrong += usize::from(shows.map(|s| &s.paint) != Some(&paint));
            }
        }
        let ms = began.elapsed().as_secs_f64() * 1e3;
        times.push(ms);
        worst = worst.max(ms);
    }
    times.sort_by(f64::total_cmp);
    println!("{} shapes. {wrong} of {checked} points wrong. {unfillable} clicks found nothing closed. Median {:.1} ms, worst {worst:.0} ms", d.len(), times[200]);
    assert!(wrong * 500 <= checked, "{wrong} of {checked} points show the wrong thing");
}

/// Rings drawn by hand, with openings of different sizes.
#[test]
fn the_bucket_crosses_gaps_reliably() {
    let mut rng = fastrand::Rng::with_seed(3);
    let (mut filled, mut leaked, mut slowest) = (0, 0, 0.0_f64);
    for _ in 0..60 {
        let (r, size) = (40.0 + rng.f32() * 150.0, 4.0 + rng.f32() * 10.0);
        let gap = 2.0 + rng.f32() * 14.0;
        let sweep = 360.0 - ((gap + size) / r).to_degrees();
        let wobble = rng.f32() * 6.0;
        let ring: Vec<Vec2> = (0..=80)
            .map(|k| (sweep * k as f32 / 80.0).to_radians())
            .map(|a| (a, r + wobble * (a * 5.0).sin()))
            .map(|(a, r)| v(400.0 + r * a.cos(), 400.0 + r * a.sin()))
            .collect();
        let d = draw(&[Shape::fill(stroke(&ring, size), BLUE)]);
        let began = Instant::now();
        if let Ok(d) = art::fill(&d, v(400.0, 400.0), &RED, 24.0, &[]) {
            filled += 1;
            let outside = (0..36).map(|k| (k as f32 * 10.0).to_radians()).map(|a| at(&d, 400.0 + (r + 40.0) * a.cos(), 400.0 + (r + 40.0) * a.sin()));
            leaked += usize::from(outside.flatten().count() > 0 || at(&d, 400.0, 400.0) != Some(RED));
        }
        slowest = slowest.max(began.elapsed().as_secs_f64() * 1e3);
    }
    println!("filled {filled} of 60, {leaked} leaked, slowest {slowest:.0} ms");
    assert!(filled >= 57 && leaked == 0, "filled {filled} of 60, {leaked} leaked");
}

/// A straight line can be stored as a curve whose handles aren't spread evenly. It used to be cut in
/// the wrong place, and lose everything past the shape it crossed.
#[test]
fn a_straight_curve_keeps_both_ends_when_something_covers_its_middle() {
    let ink = Paint::Color(Color([1, 2, 3, 255]));
    let dot = Paint::Color(Color([200, 2, 3, 255]));
    let v = Vec2::new;
    for turn in 0..48 {
        for uneven in [0.1, 0.3, 0.62, 0.9] {
            let a = turn as f32 * std::f32::consts::TAU / 48.0 + 0.01;
            let way = v(a.cos(), a.sin());
            let mut line = Path::new();
            line.move_to(way * -50.0).quad_to(way * (-50.0 + 300.0 * uneven), way * 250.0);
            let shapes = [Shape::line(line, ink.clone(), 8.0), Shape::fill(Path::ellipse(0.0, 0.0, 14.0, 14.0), dot.clone())];
            let merged = engine::art::add(&[], &shapes).0;
            let mut ends: Vec<f32> = Vec::new();
            for s in merged.iter().filter(|s| s.width.is_some()) {
                let points = s.path.flatten(&geom::Affine::IDENTITY, 0.05);
                let points: Vec<Vec2> = points.iter().flat_map(|p| p.points.clone()).collect();
                ends.extend([points[0].dot(way), points[points.len() - 1].dot(way)]);
            }
            ends.sort_by(f32::total_cmp);
            let near = ends.len() == 4 && ends.iter().zip([-50.0, -14.0, 14.0, 250.0]).all(|(a, b)| (a - b).abs() < 0.5);
            assert!(near, "turned {turn}, handle at {uneven}: {ends:?}");
        }
    }
}

#[test]
fn joined_lines_of_one_color_are_found_together() {
    let colored = |a: Vec2, b: Vec2, p: Paint, w: f32| Shape::line(Path::line(a, b), p, w);
    let d = [
        // A chain, the last one thinner, and a branch off the middle of the first.
        colored(v(0.0, 0.0), v(100.0, 0.0), BLUE, 4.0),
        colored(v(100.0, 0.0), v(100.0, 80.0), BLUE, 4.0),
        colored(v(100.0, 80.0), v(160.0, 80.0), BLUE, 1.0),
        colored(v(50.0, 0.0), v(50.0, 60.0), BLUE, 4.0),
        // Red ones on the way don't count, and don't lead on to others.
        colored(v(0.0, 0.0), v(0.0, 90.0), RED, 4.0),
        colored(v(0.0, 90.0), v(-50.0, 90.0), BLUE, 4.0),
        // Near, but not touching.
        colored(v(0.0, 8.0), v(40.0, 8.0), BLUE, 4.0),
        // Crossing the end of the chain.
        colored(v(140.0, 60.0), v(140.0, 100.0), BLUE, 4.0),
        rect(90.0, -10.0, 20.0, 20.0, BLUE),
    ];
    assert_eq!(art::joined(&d, 0), [0, 1, 2, 3, 7]);
    assert_eq!(art::joined(&d, 7), [0, 1, 2, 3, 7]);
    assert_eq!(art::joined(&d, 4), [4]);
    assert_eq!(art::joined(&d, 6), [6]);
    // As drawing leaves them, cut where they cross.
    let drawn = draw(&d[..4]);
    let one = art::hit(&drawn, v(50.0, 40.0), 1.0).unwrap();
    assert_eq!(art::joined(&drawn, one).len(), drawn.len());
}

#[test]
fn joined_fills_of_one_color_come_with_their_outlines() {
    // Two red halves with a blue line down the middle, one blue corner, and a red one far off.
    let d = draw(&[
        rect(0.0, 0.0, 100.0, 100.0, RED),
        Shape::line(Path::line(v(50.0, 0.0), v(50.0, 100.0)), BLUE, 2.0),
        rect(100.0, 0.0, 30.0, 30.0, BLUE),
        rect(300.0, 0.0, 30.0, 30.0, RED),
    ]);
    let here = |x: f32, y: f32| art::hit(&d, v(x, y), 0.0).unwrap();
    let found = art::joined(&d, here(20.0, 50.0));
    assert!(found.contains(&here(20.0, 50.0)) && found.contains(&here(80.0, 50.0)));
    assert!(!found.contains(&here(110.0, 10.0)) && !found.contains(&here(310.0, 10.0)));
    let all = art::with_outlines(&d, &found);
    assert!(all.contains(&here(50.0, 50.0)) && !all.contains(&here(310.0, 10.0)), "{all:?}");
}

#[test]
fn gradients_count_as_one_color_wherever_they_lie() {
    let g = Paint::Gradient(std::sync::Arc::new(Gradient::from_color(Color([9, 9, 9, 255]), false)));
    let other = Paint::Gradient(std::sync::Arc::new(Gradient::from_color(Color([200, 9, 9, 255]), false)));
    let on = |a, b, p: &Paint| line(a, b).painted(p);
    let d = [on(v(0.0, 0.0), v(90.0, 0.0), &g), on(v(90.0, 0.0), v(90.0, 40.0), &g), on(v(90.0, 40.0), v(10.0, 40.0), &other)];
    assert_eq!(art::joined(&d, 0), [0, 1]);
}

#[test]
fn lines_become_fills_that_look_the_same() {
    let mut e = Editor::new(Project::new(Rate::whole(24).unwrap(), (640, 360)));
    let layer = e.project().main.layers[0].id;
    let curve = Path { cmds: vec![geom::PathCmd::MoveTo(v(20.0, 200.0)), geom::PathCmd::CubicTo(v(120.0, 60.0), v(180.0, 340.0), v(300.0, 200.0))] };
    let shaded = Paint::Gradient(std::sync::Arc::new(Gradient::from_color(Color([200, 0, 0, 255]), false)));
    let shapes = vec![rect(400.0, 100.0, 80.0, 80.0, RED), Shape::line(curve, BLUE, 20.0), line(v(350.0, 20.0), v(550.0, 20.0)).painted(&shaded)];
    e.run(&Command::Draw { layer, frame: 0, hold: 1, shapes }).unwrap();
    let from = e.project().drawings().next().unwrap().clone();
    let was = from.shapes().to_vec();
    let every = (0..was.len()).collect::<Vec<_>>();
    let done = e.run(&Command::ChangeShapes { layer, frame: 0, from: from.clone(), shapes: every, change: Change::Fill }).unwrap();
    let now = e.project().drawings().next().unwrap().shapes().to_vec();
    assert!(now.len() == 3 && done.shapes.len() == 3 && now.iter().all(|s| s.width.is_none()));
    assert_eq!(e.can_undo(), Some("Convert Lines to Fills"));
    // The gradient hasn't moved.
    let of = |all: &[Shape]| all.iter().find_map(|s| s.paint.gradient().cloned()).unwrap();
    assert_eq!(of(&was), of(&now));
    let mut off = 0;
    for k in 0..6400 {
        let (x, y) = ((k % 80) as f32 * 7.3 + 1.0, (k / 80) as f32 * 4.1 + 1.0);
        off += i32::from(at(&was, x, y).is_some() != at(&now, x, y).is_some());
    }
    assert!(off <= 2, "{off} places differ");
}
