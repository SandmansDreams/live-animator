//! M2's pass mark: a bouncing ball and a simple walk cycle, made only through the interface.
//! Saves pictures of both, for a person to judge.

mod kit;

use eframe::egui::{Event, Key, Modifiers, vec2};
use egui_kittest::kittest::Queryable;
use engine::evaluate;
use engine::settings::{HOLD, Value};
use kit::*;
use std::time::Instant;

/// The stage at several frames, side by side.
fn sheet(w: &mut Window, frames: &[i64], name: &str) {
    let across = 4;
    plain(w, Key::F);
    let mut all = None;
    for (n, f) in frames.iter().enumerate() {
        w.state_mut().go_to(*f);
        w.input_mut().events.push(Event::PointerGone);
        w.run_steps(2);
        let shot = w.render().unwrap();
        // Half size, which is plenty to look at.
        let (sw, sh) = (shot.width() / 4, shot.height() / 4);
        let rows = frames.len().div_ceil(across) as u32;
        let out = all.get_or_insert_with(|| image::RgbaImage::new(sw * across as u32, sh * rows));
        let (left, top) = ((n % across) as u32 * sw, (n / across) as u32 * sh);
        for y in 0..sh {
            for x in 0..sw {
                out.put_pixel(left + x, top + y, *shot.get_pixel(x * 4, y * 4));
            }
        }
    }
    plain(w, Key::Escape);
    let to = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/pictures");
    std::fs::create_dir_all(to).unwrap();
    all.unwrap().save(format!("{to}/{name}.png")).unwrap();
}

#[test]
fn a_bouncing_ball() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    // The ground, on its own layer, held for the whole second.
    plain(&mut w, Key::L);
    drag_stage(&mut w, (100.0, 950.0), (1820.0, 950.0), Modifiers::SHIFT);
    let cel = find(&w, "Cel on Layer 1, frame 1, 1 long");
    let edge = cel.right_center() - vec2(1.0, 0.0);
    drag(&mut w, edge, edge + vec2(24.0 * FRAME, 0.0), Modifiers::NONE);
    key(&mut w, CMD, Key::L);
    w.state_mut().go_to(0);

    plain(&mut w, Key::O);
    drag_stage(&mut w, (200.0, 100.0), (400.0, 300.0), Modifiers::SHIFT);
    plain(&mut w, Key::V);
    click_stage(&mut w, 300.0, 200.0);
    double_click_stage(&mut w, 300.0, 200.0); // with its outline
    plain(&mut w, Key::F8);
    // Up, down, up and down again.
    let places = [(0, 300.0, 200.0), (8, 700.0, 850.0), (16, 1100.0, 420.0), (24, 1500.0, 850.0)];
    for n in 0..places.len() {
        let (f, x, y) = places[n];
        w.state_mut().go_to(f);
        w.run_steps(2);
        plain(&mut w, Key::K);
        if n > 0 {
            drag_stage(&mut w, (places[n - 1].1, places[n - 1].2), (x, y), Modifiers::NONE);
        }
    }
    // Falling speeds up and rising slows down.
    for (f, ease) in [(0, "Speed up"), (8, "Slow down"), (16, "Speed up")] {
        w.state_mut().go_to(f);
        w.run_steps(2);
        push(&mut w, "Easing");
        push(&mut w, ease);
    }
    // Squash it where it lands.
    w.state_mut().go_to(8);
    w.run_steps(2);
    drag_stage(&mut w, (700.0, 750.0), (700.0, 810.0), Modifiers::NONE);
    picture(&mut w, "ball");
    assert_eq!(spans(&w, 0), [(0, 25)]);
    let y = |f: i64| {
        let p = w.state().project();
        let d = evaluate(p, p.rate.frames(f)).drawings;
        d[1].at.apply(point(300.0, 200.0)).y
    };
    // More of the fall happens in its second half.
    assert!(y(4) - y(0) < (y(8) - y(4)) * 0.5, "it doesn't speed up as it falls: {} {} {}", y(0), y(4), y(8));
    sheet(&mut w, &[0, 3, 6, 8, 10, 13, 16, 18, 20, 22, 24, 12], "ball-frames");
    let ctx = w.ctx.clone();
    w.state_mut().act(live_animator::Action::Play, &ctx);
    assert!(w.state().playing.is_some());
}

/// The joints of a leg or arm, from where it hangs, given the angles of its two halves.
fn limb(from: (f32, f32), upper: f32, lower: f32, len: f32) -> Vec<(f32, f32)> {
    let end = |p: (f32, f32), deg: f32| (p.0 + len * deg.to_radians().sin(), p.1 + len * deg.to_radians().cos());
    let knee = end(from, upper);
    let foot = end(knee, lower);
    let along = |a: (f32, f32), b: (f32, f32)| (0..8).map(move |k| (a.0 + (b.0 - a.0) * k as f32 / 8.0, a.1 + (b.1 - a.1) * k as f32 / 8.0));
    along(from, knee).chain(along(knee, foot)).chain([foot]).collect()
}

#[test]
fn a_walk_cycle() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    // Eight drawings, each held for two frames, with the ones before showing through.
    w.state_mut().run(&engine::Command::SetSetting { key: HOLD.into(), value: Some(Value::Number(2)) });
    key(&mut w, Modifiers::SHIFT, Key::O);
    // Thigh and shin of the leg in front through a whole stride. The other leg is half a stride off.
    let stride: [(f32, f32); 8] = [(28.0, 8.0), (18.0, -12.0), (4.0, -4.0), (-12.0, -18.0), (-26.0, -40.0), (-8.0, -70.0), (20.0, -50.0), (34.0, -10.0)];
    let swatch = |w: &mut Window, name: &str| push(w, name);
    for n in 0..8 {
        if n > 0 {
            plain(&mut w, Key::N);
        }
        plain(&mut w, Key::B);
        let bob = [14.0, 20.0, 8.0, 0.0][n % 4];
        let hip = (400.0, 560.0 + bob);
        let shoulder = (408.0, 380.0 + bob);
        let (far, near) = (stride[(n + 4) % 8], stride[n]);
        swatch(&mut w, "Gray");
        stroke(&mut w, &limb(hip, far.0, far.1, 130.0));
        stroke(&mut w, &limb(shoulder, near.0 * 0.9, near.0 * 0.9 + 25.0, 85.0));
        swatch(&mut w, "Black");
        stroke(&mut w, &limb(shoulder, -4.0, -4.0, 90.0));
        stroke(&mut w, &limb(hip, near.0, near.1, 130.0));
        stroke(&mut w, &limb(shoulder, far.0 * 0.9, far.0 * 0.9 + 25.0, 85.0));
        swatch(&mut w, "Orange");
        plain(&mut w, Key::O);
        drag_stage(&mut w, (355.0, 240.0 + bob), (475.0, 360.0 + bob), Modifiers::NONE);
    }
    let hold: Vec<(i64, i64)> = (0..8).map(|n| (n * 2, 2)).collect();
    assert_eq!(spans(&w, 0), hold);
    w.state_mut().go_to(6);
    picture(&mut w, "walk-drawing");

    // All eight become a scene, which loops while it crosses the stage.
    push(&mut w, "Cel on Layer 1, frame 1, 2 long");
    key(&mut w, CMD, Key::A);
    plain(&mut w, Key::F8);
    assert_eq!(spans(&w, 0), [(0, 16)]);
    plain(&mut w, Key::V);
    w.state_mut().go_to(0);
    plain(&mut w, Key::K);
    w.state_mut().go_to(63);
    w.run_steps(2);
    plain(&mut w, Key::K);
    drag_stage(&mut w, (400.0, 460.0), (1500.0, 460.0), Modifiers::SHIFT);
    assert_eq!(spans(&w, 0), [(0, 64)]);
    let x = |w: &Window, f: i64| {
        let p = w.state().project();
        evaluate(p, p.rate.frames(f)).drawings[0].at.apply(point(400.0, 460.0)).x
    };
    assert!((x(&w, 0) - 400.0).abs() < 2.0 && (x(&w, 63) - 1500.0).abs() < 4.0, "it doesn't walk across: {} to {}", x(&w, 0), x(&w, 63));
    w.state_mut().go_to(30);
    picture(&mut w, "walk");
    sheet(&mut w, &[0, 2, 4, 6, 8, 10, 12, 14, 24, 34, 44, 54], "walk-frames");

    let path = dir.path().join("Walk.live");
    assert!(w.state_mut().save_to(&path));
    assert_eq!(engine::file::open(&path).unwrap(), **w.state().project());
}

/// How long each movement of the pen takes on a drawing that already has a lot in it. Run it
/// with `--release -- --nocapture` for figures that mean something.
#[test]
fn the_brush_stays_quick_on_a_busy_drawing() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let mut rng = fastrand::Rng::with_seed(4);
    let (layer, paints) = (w.state().layer, w.state().project().palette.clone());
    let mut drawing = Vec::new();
    for n in 0..500 {
        let (x, y, a) = (100.0 + rng.f32() * 1700.0, 100.0 + rng.f32() * 900.0, rng.f32() * std::f32::consts::TAU);
        let samples: Vec<_> = (0..25)
            .map(|k| k as f32)
            .map(|k| geom::brush::Sample::new(point(x + k * 7.0 * (a + k * 0.05).cos(), y + k * 7.0 * (a + k * 0.05).sin()), 0.5 + 0.5 * (k * 0.3).sin().abs()))
            .collect();
        let path = geom::brush::outline(&samples, &geom::brush::Tip::round(14.0), 0.7, 0.35);
        drawing = engine::art::add(&drawing, &[engine::Shape::fill(path, paints[n % 14].paint())]).0;
    }
    w.state_mut().run(&engine::Command::Draw { layer, frame: 0, hold: 1, shapes: drawing });
    w.run_steps(3);
    let mut moves = Vec::new();
    let mut lifts = Vec::new();
    for s in 0..8 {
        let place = |k: i32| (200.0 + 10.0 * k as f32, 540.0 + 60.0 * s as f32 - 200.0 + 80.0 * (k as f32 / 12.0).sin());
        let start = on_stage(&w, place(0).0, place(0).1);
        button(&mut w, start, true, Modifiers::NONE);
        for k in 1..140 {
            let p = on_stage(&w, place(k).0, place(k).1);
            w.input_mut().events.push(Event::PointerMoved(p));
            let t = Instant::now();
            w.step();
            moves.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let end = on_stage(&w, place(139).0, place(139).1);
        w.input_mut().events.push(Event::PointerButton { pos: end, button: eframe::egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        let t = Instant::now();
        w.step();
        lifts.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let t = Instant::now();
    w.state_mut().finish_merging();
    let merged = t.elapsed().as_secs_f64() * 1e3;
    moves.sort_by(f64::total_cmp);
    lifts.sort_by(f64::total_cmp);
    let shapes = w.state().project().drawings().next().unwrap().shapes().len();
    println!("{shapes} shapes. Pen movement: median {:.1} ms, 99% under {:.1} ms. Pen up: worst {:.1} ms. Merging 8 strokes left {merged:.0} ms", moves[moves.len() / 2], moves[moves.len() * 99 / 100], lifts[7]);
    assert!(moves[moves.len() / 2] < 100.0);
    w.get_by_label("Stage");
}
