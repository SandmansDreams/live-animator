//! Painting with pixels, without a window.

use engine::pixels::Area;
use engine::project::Paint;
use engine::settings::Values;
use engine::*;
use geom::brush::Sample;
use geom::{Affine, Rect, Vec2};

const RED: Color = Color([220, 40, 20, 255]);
const BLUE: Color = Color([30, 60, 220, 255]);
const STAGE: Rect = Rect { min: Vec2 { x: 0.0, y: 0.0 }, max: Vec2 { x: 640.0, y: 360.0 } };

fn tip(size: f32) -> PixelTip {
    PixelTip { size, softness: 0.0, opacity: 1.0, crisp: false, press_size: true, press_opacity: false, smoothing: 0.0, ..Default::default() }
}
fn paint(base: &Pixels, tip: PixelTip, ink: Ink, points: &[(f32, f32)]) -> Pixels {
    let mut p = Painting::new(base.clone(), tip, ink);
    for (x, y) in points {
        p.go(&Sample::new(Vec2::new(*x, *y), 1.0));
    }
    p.end(None);
    p.shown().clone()
}
fn line(points: &[(f32, f32)], size: f32) -> Pixels {
    paint(&Pixels::default(), tip(size), Ink::Color(RED), points)
}
fn at(p: &Pixels, x: f32, y: f32) -> [u8; 4] {
    p.color_at(Vec2::new(x, y)).map_or([0; 4], |c| c.0)
}
fn fill(p: &Pixels, x: f32, y: f32, color: Color, gap: f32) -> Pixels {
    p.filled(Vec2::new(x, y), color, &Reach { range: 0.1, gap }, &STAGE).unwrap()
}
fn editor() -> (Editor, Id) {
    let e = Editor::new(Project::new(Rate::whole(24).unwrap(), (640, 360)));
    let layer = e.project().main.layers[0].id;
    (e, layer)
}
fn put(layer: Id, pixels: &Pixels, how: Brushed) -> Command {
    Command::Paint { layer, frame: 0, hold: 2, pixels: pixels.clone(), how }
}

#[test]
fn a_stroke_is_as_wide_as_the_brush_and_solid_all_the_way() {
    let p = line(&[(100.0, 100.0), (150.0, 100.0), (300.0, 100.0)], 20.0);
    assert!((92..298).step_by(3).all(|x| at(&p, x as f32 + 0.5, 100.5) == RED.0));
    assert_eq!([89.0, 91.0, 109.0, 111.0].map(|y| at(&p, 200.0, y)[3] > 0), [false, true, true, false]);
    let b = p.bounds();
    assert!((b.min.x - 90.0).abs() <= 1.0 && (b.max.x - 310.0).abs() <= 1.0 && (b.height() - 20.0).abs() <= 2.0, "{b:?}");
    // An odd half pixel over the edge is half covered.
    let half = at(&line(&[(100.5, 100.5), (200.5, 100.5)], 20.0), 150.0, 90.5)[3];
    assert!((120..136).contains(&half), "{half}");
}

#[test]
fn a_soft_brush_fades_and_a_crisp_one_never_does() {
    let soft = paint(&Pixels::default(), PixelTip { softness: 1.0, ..tip(100.0) }, Ink::Color(RED), &[(200.0, 200.0)]);
    let out: Vec<u8> = [0.5, 12.5, 25.5, 37.5, 48.5].map(|x| at(&soft, 200.0 + x, 200.5)[3]).into();
    assert!(out.windows(2).all(|w| w[0] > w[1]) && out[0] > 250 && out[4] < 10 && (110..145).contains(&out[2]), "{out:?}");
    let crisp = PixelTip { crisp: true, softness: 1.0, ..tip(1.0) };
    for size in [1.0, 2.0, 3.0, 7.0, 40.0] {
        let p = paint(&Pixels::default(), PixelTip { size, ..crisp.clone() }, Ink::Color(RED), &[(20.2, 30.9), (90.7, 60.1), (120.0, 200.0)]);
        let all = p.copy(&p.area().unwrap());
        assert!(all.iter().all(|c| c[3] == 0 || c[3] == 255), "size {size} has in-between pixels");
        assert!(p.crisp && !soft.crisp);
    }
    // One pixel wide is really one pixel wide, with no gaps.
    let p = paint(&Pixels::default(), crisp, Ink::Color(RED), &[(10.5, 10.5), (110.5, 40.5)]);
    let area = p.area().unwrap();
    assert_eq!(area.size(), (101, 31));
    let columns: Vec<usize> = (0..101).map(|x| p.copy(&area).iter().skip(x).step_by(101).filter(|c| c[3] > 0).count()).collect();
    assert!(columns.iter().all(|n| *n == 1), "{columns:?}");
    // Painting anything smooth on it makes it smooth.
    assert!(!paint(&p, tip(9.0), Ink::Color(RED), &[(50.0, 50.0)]).crisp);
}

#[test]
fn going_over_the_same_place_in_one_stroke_does_not_make_it_darker() {
    let see_through = PixelTip { opacity: 0.5, ..tip(20.0) };
    let there_and_back = [(50.0, 50.0), (150.0, 50.0), (50.0, 50.0), (150.0, 50.0)];
    let once = paint(&Pixels::default(), see_through.clone(), Ink::Color(RED), &there_and_back);
    assert_eq!(at(&once, 100.0, 50.0), [220, 40, 20, 128]);
    // A second stroke does.
    let twice = paint(&once, see_through.clone(), Ink::Color(RED), &there_and_back);
    assert_eq!(at(&twice, 100.0, 50.0), [220, 40, 20, 192]);
    // And colors mix the way they do anywhere else.
    let over = paint(&line(&there_and_back, 20.0), see_through, Ink::Color(BLUE), &there_and_back);
    assert_eq!(at(&over, 100.0, 50.0), [125, 50, 120, 255]);
}

#[test]
fn pressing_harder_makes_it_wider_or_stronger() {
    let two = |tip: PixelTip| {
        let mut p = Painting::new(Pixels::default(), tip, Ink::Color(RED));
        (0..=20).for_each(|n| p.go(&Sample::new(Vec2::new(50.0 + n as f32 * 10.0, 100.0), n as f32 / 20.0)));
        p.end(None);
        p.shown().clone()
    };
    let wide = |p: &Pixels, x: f32| (0..80).filter(|y| at(p, x, 60.0 + *y as f32)[3] > 0).count();
    let p = two(tip(40.0));
    assert!(wide(&p, 80.0) < 14 && wide(&p, 240.0) > 34 && at(&p, 80.0, 100.0)[3] == 255);
    let p = two(PixelTip { press_size: false, press_opacity: true, ..tip(40.0) });
    assert!(wide(&p, 80.0) >= 39 && at(&p, 60.0, 100.0)[3] < 60 && at(&p, 245.0, 100.0)[3] > 230);
}

#[test]
fn erasing_takes_away_and_shares_what_it_did_not_reach() {
    let p = line(&[(20.0, 100.0), (600.0, 100.0)], 30.0);
    let rubbed = paint(&p, tip(60.0), Ink::Eraser, &[(300.0, 60.0), (300.0, 140.0)]);
    assert_eq!([200.0, 300.0, 400.0].map(|x| at(&rubbed, x, 100.0)[3]), [255, 0, 255]);
    let kept = p.tiles().filter(|(s, t)| rubbed.tile(*s) == Some(*t)).count();
    assert!(kept >= p.tiles().count() - 6, "{kept} of {} tiles are shared", p.tiles().count());
    // Where there's nothing left, there's no tile either.
    let none = paint(&p, tip(200.0), Ink::Eraser, &[(0.0, 100.0), (640.0, 100.0)]);
    assert!(none.is_empty() && none.bounds().is_empty());
    assert!(paint(&Pixels::default(), tip(50.0), Ink::Eraser, &[(100.0, 100.0)]).is_empty());
}

fn ring(gap: bool) -> Pixels {
    let mut points: Vec<(f32, f32)> = (0..=60).map(|n| f32::to_radians(n as f32 * 6.0)).map(|a| (300.0 + 100.0 * a.cos(), 180.0 + 100.0 * a.sin())).collect();
    if gap {
        points.truncate(58);
    }
    line(&points, 6.0)
}

#[test]
fn the_bucket_fills_up_to_a_line_and_leaves_no_seam() {
    let p = ring(false);
    let filled = fill(&p, 300.0, 180.0, BLUE, 0.0);
    assert_eq!((at(&filled, 300.0, 180.0), at(&filled, 380.0, 180.0)), (BLUE.0, BLUE.0));
    assert_eq!((at(&filled, 420.0, 180.0)[3], at(&filled, 5.0, 5.0)[3], at(&filled, 400.0, 180.0)), (0, 0, RED.0));
    // Everything from the middle to the line is solid, so nothing shows through along it.
    for a in 0..360 {
        let a = f32::to_radians(a as f32);
        for r in 0..99 {
            let c = at(&filled, 300.0 + r as f32 * a.cos(), 180.0 + r as f32 * a.sin());
            assert_eq!(c[3], 255, "see-through at {r} px out");
        }
    }
    // The outside of the line is as smooth as it was.
    let faint = |p: &Pixels| p.copy(&p.area().unwrap()).iter().filter(|c| (1..255).contains(&c[3])).count();
    assert!(faint(&filled) > 300 && faint(&filled) < faint(&p));
    // Changing the color again leaves none of the old one behind, and keeps the line.
    let again = fill(&filled, 300.0, 180.0, Color([240, 220, 40, 255]), 0.0);
    let bluish = again.copy(&again.area().unwrap()).iter().filter(|c| c[2] > 120 && c[3] > 0).count();
    assert_eq!((bluish, at(&again, 400.0, 180.0)), (0, RED.0));
}

#[test]
fn the_bucket_closes_gaps_but_still_reaches_into_corners() {
    let open = ring(true);
    let leaks = fill(&open, 300.0, 180.0, BLUE, 0.0);
    assert_eq!(at(&leaks, 5.0, 5.0), BLUE.0);
    let holds = fill(&open, 300.0, 180.0, BLUE, 40.0);
    assert_eq!((at(&holds, 5.0, 5.0)[3], at(&holds, 300.0, 180.0), at(&holds, 220.0, 180.0)), (0, BLUE.0, BLUE.0));
    // A thin wedge gets filled to its tip, though it's narrower than the gap there.
    let wedge = line(&[(100.0, 100.0), (400.0, 150.0), (100.0, 200.0), (100.0, 100.0)], 4.0);
    let wedge = paint(&wedge, tip(4.0), Ink::Color(RED), &[(100.0, 90.0), (100.0, 210.0)]);
    let filled = fill(&wedge, 150.0, 150.0, BLUE, 40.0);
    // The stroke turns before it gets to the corner itself.
    for x in (110..320).step_by(3) {
        assert_eq!(at(&filled, x as f32, 150.0), BLUE.0, "{x}");
    }
    assert_eq!(at(&filled, 5.0, 5.0)[3], 0);
    // Off the stage there's nothing to fill.
    assert!(open.filled(Vec2::new(-50.0, 900.0), BLUE, &Reach { range: 0.1, gap: 0.0 }, &STAGE).is_err());
}

#[test]
fn a_fill_goes_in_under_a_soft_edge() {
    let soft = PixelTip { softness: 1.0, ..tip(60.0) };
    let wall = paint(&Pixels::default(), soft, Ink::Color(RED), &[(300.0, -80.0), (300.0, 440.0)]);
    let filled = fill(&wall, 100.0, 100.0, BLUE, 0.0);
    assert!((0..299).all(|x| at(&filled, x as f32, 180.0)[3] == 255), "it can be seen through along the edge");
    assert_eq!(at(&filled, 500.0, 180.0)[3], 0);
    assert_eq!(at(&filled, 325.0, 180.0), at(&wall, 325.0, 180.0), "the far side changed");
}

#[test]
fn a_fill_can_go_off_the_stage_only_inside_a_line() {
    // Half of it is off the stage.
    let p = line(&[(600.0, 100.0), (700.0, 100.0), (700.0, 200.0), (600.0, 200.0), (600.0, 100.0)], 6.0);
    let filled = fill(&p, 620.0, 150.0, BLUE, 0.0);
    assert_eq!((at(&filled, 690.0, 150.0), at(&filled, 500.0, 150.0)[3]), (BLUE.0, 0));
    let around = fill(&p, 100.0, 150.0, BLUE, 0.0);
    assert_eq!((at(&around, 5.0, 5.0), at(&around, 650.0, 50.0)[3], at(&around, 650.0, 150.0)[3]), (BLUE.0, 0, 0));
}

#[test]
fn shapes_and_pixels_stay_in_drawings_of_their_own() {
    let (mut e, layer) = editor();
    let p = line(&[(100.0, 100.0), (200.0, 100.0)], 20.0);
    e.run(&put(layer, &p, Brushed::Painted)).unwrap();
    assert_eq!(e.can_undo(), Some("Paint"));
    let square = Shape::fill(geom::Path::rect(0.0, 0.0, 10.0, 10.0), Paint::Color(RED));
    let draw = |frame| Command::Draw { layer, frame, hold: 1, shapes: vec![square.clone()] };
    assert!(e.run(&draw(0)).unwrap_err().0.contains("made of pixels"));
    assert!(draw(0).draw_loosely(e.project()).is_err());
    e.run(&draw(5)).unwrap();
    let onto = Command::Paint { layer, frame: 5, hold: 1, pixels: p.clone(), how: Brushed::Painted };
    assert!(e.run(&onto).unwrap_err().0.contains("made of shapes"));
    // Once everything has been rubbed out, it's an empty cel that can have either.
    e.run(&put(layer, &Pixels::default(), Brushed::Erased)).unwrap();
    assert!(e.project().main.layers[0].items.len() == 2 && e.project().drawings().next().unwrap().is_empty());
    e.run(&draw(0)).unwrap();
    assert!(e.undo() && e.undo());
    assert_eq!(e.project().drawings().next().unwrap().pixels(), Some(&p));
}

#[test]
fn moving_and_turning_pixels_keeps_every_one() {
    let (mut e, layer) = editor();
    let p = line(&[(100.0, 100.0), (200.0, 100.0)], 20.0);
    e.run(&put(layer, &p, Brushed::Painted)).unwrap();
    let id = e.project().main.layers[0].items[0].id;
    e.run(&Command::Tween(vec![id])).unwrap();
    let moved = Place { at: Vec2::new(300.0, 200.0), turn: 90.0, ..e.project().main.item(id).unwrap().1.motion().unwrap().keys[0].place };
    e.run(&Command::SetPlaces { places: vec![(id, moved)], frame: 0 }).unwrap();
    e.run(&Command::RemoveTween { items: vec![id], frame: 0 }).unwrap();
    let d = e.project().drawings().next().unwrap();
    let new = d.pixels().unwrap();
    assert!(new.tiles().zip(p.tiles()).all(|(a, b)| a == b), "the pixels themselves were changed");
    assert_ne!(new.place, Affine::IDENTITY);
    assert_eq!((at(new, 300.0, 240.0), at(new, 340.0, 200.0)[3]), (RED.0, 0));
}

#[test]
fn pixels_survive_saving_and_shared_tiles_are_saved_once() {
    let dir = std::env::temp_dir().join(format!("live-animator-test-{:x}", fastrand::u64(..)));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Pixels.live");
    let (mut e, layer) = editor();
    let first = paint(&Pixels::default(), PixelTip { softness: 0.7, opacity: 0.6, ..tip(50.0) }, Ink::Color(RED), &[(50.0, 50.0), (500.0, 300.0)]);
    let second = paint(&first, tip(5.0), Ink::Color(BLUE), &[(400.0, 40.0), (420.0, 60.0)]);
    e.run(&put(layer, &first, Brushed::Painted)).unwrap();
    e.run(&Command::Paint { layer, frame: 2, hold: 1, pixels: second.clone(), how: Brushed::Painted }).unwrap();
    file::save(e.project(), &path).unwrap();
    let back = file::open(&path).unwrap();
    assert!(back == **e.project());
    let same = |a: &Pixels, b: &Pixels| a.area() == b.area() && a.copy(&a.area().unwrap()) == b.copy(&b.area().unwrap()) && a.place == b.place;
    assert!(back.drawings().zip([&first, &second]).all(|(d, p)| same(d.pixels().unwrap(), p)));
    let db = rusqlite::Connection::open(&path).unwrap();
    let count: i64 = db.query_row("SELECT count(*) FROM tile", [], |r| r.get(0)).unwrap();
    let all: std::collections::HashSet<Id> = first.tiles().chain(second.tiles()).map(|(_, t)| t.id).collect();
    assert_eq!(count as usize, all.len());
    // One that's gone missing is damage, and it says so.
    db.execute("DELETE FROM tile WHERE id = (SELECT min(id) FROM tile)", []).unwrap();
    drop(db);
    assert!(matches!(file::open(&path), Err(file::Error::Damaged(_))));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn autosave_keeps_only_the_tiles_in_use() {
    let dir = std::env::temp_dir().join(format!("live-animator-test-{:x}", fastrand::u64(..)));
    std::fs::create_dir_all(&dir).unwrap();
    let auto = recovery::Autosave::start(&dir);
    let (mut e, layer) = editor();
    let mut p = Pixels::default();
    for n in 0..5 {
        p = paint(&p, tip(30.0), Ink::Color(RED), &[(50.0 + n as f32 * 40.0, 50.0), (300.0, 60.0 * n as f32)]);
        e.run(&put(layer, &p, Brushed::Painted)).unwrap();
        auto.changed(e.project().clone(), None);
        assert!(auto.settle(std::time::Duration::from_secs(10)));
    }
    let file = std::fs::read_dir(&dir).unwrap().filter_map(|f| f.ok()).map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "recovery")).unwrap();
    // The file itself stays locked for as long as the app has it.
    let copy = dir.join("copy.live");
    std::fs::copy(&file, &copy).unwrap();
    // What was written last can still be in a file beside it.
    let beside = |p: &std::path::Path| std::path::PathBuf::from(format!("{}-wal", p.display()));
    if beside(&file).exists() {
        std::fs::copy(beside(&file), beside(&copy)).unwrap();
    }
    let db = rusqlite::Connection::open(copy).unwrap();
    let count: i64 = db.query_row("SELECT count(*) FROM tile", [], |r| r.get(0)).unwrap();
    assert_eq!(count as usize, p.tiles().count(), "tiles from earlier strokes were left in the file");
    drop(db);
    auto.finish();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn every_new_setting_has_a_sensible_default() {
    for key in [settings::PIXEL_SIZE, settings::PIXEL_SOFT, settings::PIXEL_OPACITY, settings::PIXEL_RANGE] {
        assert!(settings::number(key, &Values::new(), &Values::new()) > 0, "{key}");
    }
}

/// How solid the paint is at a place, from 0 to 255.
fn solid(p: &Pixels, x: f32, y: f32) -> u8 {
    p.color_at(geom::Vec2::new(x, y)).map_or(0, |c| c.0[3])
}

/// A tip whose left half paints, twice as wide as it's high.
fn half_tip() -> PixelTip {
    let paint = (0..40 * 20).map(|n| if n % 40 < 20 { 1.0 } else { 0.0 }).collect();
    PixelTip { picture: engine::Grain::new((40, 20), paint).map(std::sync::Arc::new), press_size: false, ..tip(80.0) }
}

#[test]
fn a_picture_is_stamped_at_its_own_shape() {
    let p = paint(&Pixels::default(), half_tip(), Ink::Color(RED), &[(100.0, 100.0)]);
    // 80 wide and 40 high, and only the left of it is painted.
    assert_eq!([solid(&p, 62.5, 100.5), solid(&p, 98.0, 82.5), solid(&p, 103.5, 100.5), solid(&p, 80.5, 78.0), solid(&p, 58.0, 100.5)], [255, 255, 0, 0, 0]);
    // Turned a quarter, left is up.
    let p = paint(&Pixels::default(), PixelTip { angle: 90.0, ..half_tip() }, Ink::Color(RED), &[(100.0, 100.0)]);
    assert_eq!([solid(&p, 100.5, 62.5), solid(&p, 100.5, 103.5), solid(&p, 78.0, 80.5)], [255, 0, 0]);
    // Half as high.
    let p = paint(&Pixels::default(), PixelTip { roundness: 0.5, ..half_tip() }, Ink::Color(RED), &[(100.0, 100.0)]);
    assert_eq!([solid(&p, 80.5, 107.5), solid(&p, 80.5, 112.5)], [255, 0]);
    // Just as smooth when it's much smaller than its picture.
    let p = paint(&Pixels::default(), PixelTip { size: 4.0, ..half_tip() }, Ink::Color(RED), &[(100.0, 100.0)]);
    assert!(solid(&p, 98.5, 100.5) > 200 && solid(&p, 102.5, 100.5) < 40, "{} {}", solid(&p, 98.5, 100.5), solid(&p, 102.5, 100.5));
}

#[test]
fn spacing_leaves_gaps_and_turning_follows_the_stroke() {
    let dots = PixelTip { spacing: 2.0, press_size: false, ..tip(20.0) };
    let line = [(50.0, 50.0), (120.0, 50.0), (250.0, 50.0)];
    let p = paint(&Pixels::default(), dots, Ink::Color(RED), &line);
    let row = [50.5, 70.5, 90.5, 110.5, 130.5, 150.5].map(|x| solid(&p, x, 50.5));
    assert_eq!(row, [255, 0, 255, 0, 255, 0]);
    // The front of the tip is empty, whichever way it goes.
    let leads = PixelTip { follow: true, spacing: 5.0, ..half_tip() };
    let down = paint(&Pixels::default(), leads.clone(), Ink::Color(RED), &[(100.0, 100.0), (100.0, 150.0)]);
    assert_eq!([solid(&down, 100.5, 70.5), solid(&down, 100.5, 130.5), solid(&down, 70.5, 100.5)], [255, 0, 0]);
    // A click still leaves one.
    let click = paint(&Pixels::default(), leads, Ink::Color(RED), &[(100.0, 100.0)]);
    assert_eq!(solid(&click, 70.5, 100.5), 255);
}

#[test]
fn flow_builds_up_to_the_opacity_and_no_further() {
    let slow = PixelTip { flow: 0.2, opacity: 0.6, spacing: 0.1, press_size: false, ..tip(40.0) };
    let once = paint(&Pixels::default(), slow.clone(), Ink::Color(RED), &[(100.0, 100.0)]);
    assert_eq!(solid(&once, 100.5, 100.5), 31);
    let back_and_forth: Vec<(f32, f32)> = (0..20).map(|n| (if n % 2 == 0 { 60.0 } else { 140.0 }, 100.0)).collect();
    let full = paint(&Pixels::default(), slow, Ink::Color(RED), &back_and_forth);
    assert_eq!(solid(&full, 100.5, 100.5), 153);
}

#[test]
fn random_brushes_repeat_themselves_only_with_the_same_seed() {
    let spray = |seed| PixelTip { scatter: 1.5, count: 3, random_size: 0.8, random_turn: 1.0, random_opacity: 0.5, spacing: 0.5, seed, press_size: false, ..tip(20.0) };
    let line = [(100.0, 100.0), (300.0, 100.0)];
    let p = paint(&Pixels::default(), spray(1), Ink::Color(RED), &line);
    let looks = |p: &Pixels| p.copy(&engine::pixels::Area::around(&Rect::new(0.0, 0.0, 400.0, 200.0)));
    assert!(looks(&p) == looks(&paint(&Pixels::default(), spray(1), Ink::Color(RED), &line)));
    assert!(looks(&p) != looks(&paint(&Pixels::default(), spray(2), Ink::Color(RED), &line)));
    // It lands well away from the line, but not further than it's thrown.
    let b = p.bounds();
    assert!(b.min.y < 90.0 && b.max.y > 110.0 && b.min.y > 58.0 && b.max.y < 142.0, "{b:?}");
}

#[test]
fn paper_stays_in_place_under_the_brush() {
    // Rows of bumps and dips, 4 pixels each.
    let rows = (0..8 * 8).map(|n| if n / 8 < 4 { 1.0 } else { 0.0 }).collect();
    let paper = Some(engine::Paper { picture: std::sync::Arc::new(engine::Grain::new((8, 8), rows).unwrap()), scale: 1.0, depth: 1.0 });
    for start in [100.0, 103.0] {
        let p = paint(&Pixels::default(), PixelTip { paper: paper.clone(), press_size: false, ..tip(60.0) }, Ink::Color(RED), &[(start, start), (200.0, start)]);
        assert_eq!([solid(&p, 120.5, 90.5), solid(&p, 120.5, 94.5), solid(&p, 120.5, 98.5)], [255, 0, 255], "{start}");
    }
    // Whole pixels or nothing, with hard pixels on.
    let hard = paint(&Pixels::default(), PixelTip { crisp: true, paper, press_size: false, ..tip(60.0) }, Ink::Color(RED), &[(100.0, 100.0)]);
    let area = hard.area().unwrap();
    assert!(hard.copy(&area).iter().all(|c| c[3] == 0 || c[3] == 255) && hard.crisp);
}

#[test]
fn odd_pictures_do_no_harm() {
    assert!(engine::Grain::new((0, 5), vec![]).is_none());
    assert!(engine::Grain::new((3, 3), vec![0.0; 8]).is_none());
    let one = std::sync::Arc::new(engine::Grain::new((1, 1), vec![f32::NAN]).unwrap());
    let odd = PixelTip { picture: Some(one), size: 0.0, roundness: 0.0, scatter: f32::MAX, spacing: f32::NAN, count: 0, ..tip(1.0) };
    paint(&Pixels::default(), odd, Ink::Color(RED), &[(0.0, 0.0), (50.0, 10.0)]);
    // Empty edges are cut off, and one with nothing in it isn't a tip at all.
    let mut dot = vec![0.0; 100];
    dot[34] = 1.0;
    assert_eq!(engine::Grain::new((10, 10), dot).unwrap().trimmed().unwrap().size(), (1, 1));
    assert!(engine::Grain::new((10, 10), vec![0.0; 100]).unwrap().trimmed().is_none());
}

/// How much paint there is in all, in whole pixels.
fn total(p: &Pixels) -> f32 {
    let Some(area) = p.area() else { return 0.0 };
    p.copy(&area).iter().map(|c| f32::from(c[3]) / 255.0).sum()
}

#[test]
fn a_stamp_leaves_the_same_paint_wherever_and_however_it_lands() {
    // Skipping what a stamp can't reach must never cut into it.
    let bar = std::sync::Arc::new(Grain::new((60, 20), vec![1.0; 1200]).unwrap());
    for n in 0..60 {
        let at = (200.0 + n as f32 * 1.37, 150.0 + n as f32 * 0.71);
        let angle = n as f32 * 7.3 - 180.0;
        let barred = PixelTip { picture: Some(bar.clone()), spacing: 0.5, angle, ..tip(90.0) };
        let ink = total(&paint(&Pixels::default(), barred, Ink::Color(RED), &[at]));
        assert!((ink - 90.0 * 30.0).abs() < 30.0, "{angle}: {ink}");
        let flat = PixelTip { roundness: 0.25, angle, ..tip(120.0) };
        let ink = total(&paint(&Pixels::default(), flat, Ink::Color(RED), &[at]));
        let expected = std::f32::consts::PI * 60.0 * 15.0;
        assert!((ink - expected).abs() < expected * 0.02, "{angle}: {ink}");
    }
}

#[test]
fn showing_a_stroke_more_often_does_not_change_it() {
    let speckled = std::sync::Arc::new(Grain::new((16, 16), (0..256).map(|n| (n * 7 % 11) as f32 / 10.0).collect()).unwrap());
    let paper = Paper { picture: speckled.clone(), scale: 2.0, depth: 0.5 };
    let base = line(&[(0.0, 150.0), (600.0, 150.0)], 90.0);
    let messy = PixelTip { picture: Some(speckled), spacing: 0.1, scatter: 0.8, count: 3, flow: 0.7, random_turn: 1.0, random_size: 0.5, paper: Some(paper), seed: 7, ..tip(130.0) };
    for (tip, ink) in [(messy.clone(), Ink::Color(BLUE)), (messy, Ink::Eraser), (PixelTip { softness: 0.6, ..tip(90.0) }, Ink::Color(BLUE))] {
        let path: Vec<Sample> = (0..60).map(|n| Sample::new(Vec2::new(60.0 + n as f32 * 8.0, 150.0 + (n as f32 * 0.4).sin() * 60.0), 1.0)).collect();
        let strokes = [1, 7, 1000].map(|every| {
            let mut p = Painting::new(base.clone(), tip.clone(), ink);
            for (n, s) in path.iter().enumerate() {
                p.go(s);
                if n % every == 0 {
                    p.shown();
                }
            }
            p.end(None);
            p.shown().clone()
        });
        let area = Area { left: -200, top: -100, right: 800, bottom: 500 };
        let first = strokes[0].copy(&area);
        for other in &strokes[1..] {
            let off = first.iter().zip(other.copy(&area)).map(|(a, b)| (0..4).map(|n| a[n].abs_diff(b[n])).max().unwrap()).max().unwrap();
            assert!(off <= 1, "{off}");
        }
        // Tiles that look as they did before are still the same ones, so they aren't saved again.
        let blank = Painting::new(strokes[0].clone(), PixelTip { opacity: 0.0, ..tip }, ink);
        let mut blank = blank;
        path.iter().for_each(|s| blank.go(s));
        blank.end(None);
        assert_eq!(*blank.shown(), strokes[0]);
    }
}
