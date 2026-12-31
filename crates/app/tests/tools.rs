//! The drawing tools, the selection, colors, scenes and tweens, used as a person would.

mod kit;

use eframe::egui::{Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, Pos2, TouchPhase, vec2};
use egui_kittest::kittest::Queryable;
use engine::art;
use engine::{Color, Command, Ease, Paint, Shape, evaluate};
use kit::*;
use live_animator::Tool;

const WHITE: [u8; 3] = [255, 255, 255];
const ORANGE: [u8; 3] = [242, 100, 48];
const BLUE: Color = Color([30, 90, 220, 255]);

/// The shapes in the drawing showing on the current layer.
fn shapes(w: &Window) -> Vec<Shape> {
    let now = w.state().playhead;
    let layer = w.state().timeline().layer(w.state().layer).unwrap().clone();
    layer.item_at(now).and_then(|i| i.drawing_at(now)).map(|d| d.shapes().to_vec()).unwrap_or_default()
}
fn at(w: &Window, x: f32, y: f32) -> Option<Paint> {
    let all = shapes(w);
    art::hit(&all, point(x, y), 0.0).map(|n| all[n].paint.clone())
}
fn orange() -> Option<Paint> {
    Some(Paint::Color(Color([242, 100, 48, 255])))
}
fn blue() -> Option<Paint> {
    Some(Paint::Color(BLUE))
}
/// Orange, 600 to 1000 across and 300 to 700 down, with a blue square in the middle of it.
fn two_squares(w: &mut Window) {
    plain(w, Key::R);
    push(w, "Outline it");
    drag_stage(w, (600.0, 300.0), (1000.0, 700.0), Modifiers::NONE);
    w.state_mut().fill = Paint::Color(BLUE);
    drag_stage(w, (700.0, 400.0), (800.0, 500.0), Modifiers::NONE);
    plain(w, Key::V);
}

#[test]
fn the_brush_draws_and_the_eraser_rubs_out() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    assert!(w.state().tool == Tool::Brush);
    let wave: Vec<(f32, f32)> = (0..60).map(|k| (300.0 + 20.0 * k as f32, 540.0 + 200.0 * (k as f32 / 7.0).sin())).collect();
    // Partway through, the stroke already shows.
    let from = on_stage(&w, wave[0].0, wave[0].1);
    button(&mut w, from, true, Modifiers::NONE);
    for p in &wave[1..30] {
        let p = on_stage(&w, p.0, p.1);
        w.input_mut().events.push(Event::PointerMoved(p));
        w.step();
    }
    assert_eq!(pixel(&mut w, wave[15].0, wave[15].1), ORANGE);
    assert_eq!(spans(&w, 0), [], "the stroke was committed too early");
    // Escape drops it.
    plain(&mut w, Key::Escape);
    assert_eq!(pixel(&mut w, wave[15].0, wave[15].1), WHITE);
    let end = on_stage(&w, wave[29].0, wave[29].1);
    button(&mut w, end, false, Modifiers::NONE);
    assert_eq!(spans(&w, 0), []);

    stroke(&mut w, &wave);
    assert_eq!((spans(&w, 0), shapes(&w).len()), (vec![(0, 1)], 1));
    assert_eq!(pixel(&mut w, wave[40].0, wave[40].1), ORANGE);
    // A dot, by clicking.
    click_stage(&mut w, 200.0, 200.0);
    assert_eq!(at(&w, 200.0, 200.0), orange());

    plain(&mut w, Key::E);
    stroke(&mut w, &[(840.0, 200.0), (840.0, 900.0)]);
    assert_eq!(at(&w, wave[27].0, wave[27].1), None);
    assert_eq!(shapes(&w).len(), 3, "the wave should be in two pieces, beside the dot");
    key(&mut w, CMD, Key::Z);
    assert_eq!(at(&w, wave[27].0, wave[27].1), orange());
}

#[test]
fn shapes_can_be_selected_moved_and_deleted() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    two_squares(&mut w);
    click_stage(&mut w, 720.0, 430.0);
    w.run_steps(3);
    picture(&mut w, "select");
    // Dropped still on the orange, then carried on to the outside. The first stop does no harm.
    drag_stage(&mut w, (720.0, 430.0), (820.0, 530.0), Modifiers::NONE);
    assert_eq!((at(&w, 720.0, 430.0), at(&w, 850.0, 550.0)), (None, blue()));
    drag_stage(&mut w, (820.0, 530.0), (1220.0, 530.0), Modifiers::NONE);
    assert_eq!((at(&w, 850.0, 550.0), at(&w, 1250.0, 550.0)), (orange(), blue()));
    assert_eq!(w.state().editor.can_undo(), Some("Move"));
    plain(&mut w, Key::Backspace);
    assert_eq!((shapes(&w).len(), at(&w, 1250.0, 550.0)), (1, None));
    key(&mut w, CMD, Key::Z);
    assert_eq!(at(&w, 1250.0, 550.0), blue());

    // Shift adds to the selection and takes away from it, but with a drag it keeps things level.
    let shift = |w: &mut Window, x: f32, y: f32| {
        let p = on_stage(w, x, y);
        button(w, p, true, Modifiers::SHIFT);
        button(w, p, false, Modifiers::SHIFT);
        w.run_steps(30);
        w.state().picked.as_ref().map_or(0, |p| p.shapes.len())
    };
    click_stage(&mut w, 800.0, 600.0);
    assert_eq!((shift(&mut w, 1250.0, 550.0), shift(&mut w, 1250.0, 550.0), shift(&mut w, 1250.0, 550.0)), (2, 1, 2));
    drag_stage(&mut w, (800.0, 600.0), (900.0, 630.0), Modifiers::SHIFT);
    assert_eq!((at(&w, 1000.0, 310.0), at(&w, 650.0, 310.0), at(&w, 1350.0, 550.0)), (orange(), None, blue()));
    key(&mut w, CMD, Key::Z);

    // Clicking away selects nothing, and a click alone changes nothing.
    let before = w.state().editor.project().clone();
    click_stage(&mut w, 800.0, 600.0);
    assert!(w.state().picked.is_some());
    click_stage(&mut w, 200.0, 900.0);
    assert!(w.state().picked.is_none());
    assert_eq!(*w.state().editor.project(), before);
}

#[test]
fn a_resized_line_stays_as_thick_as_it_was() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::L);
    w.state_mut().set(engine::settings::LINE, engine::settings::Value::Number(20));
    drag_stage(&mut w, (500.0, 300.0), (700.0, 500.0), Modifiers::NONE);
    plain(&mut w, Key::V);
    click_stage(&mut w, 600.0, 400.0);
    // By its bottom right corner, which is half the line's thickness out from its end. Twice, as the
    // second time starts from where the first one left it.
    for (from, to) in [((710.0, 510.0), (1010.0, 810.0)), ((1010.0, 810.0), (810.0, 710.0))] {
        drag_stage(&mut w, from, to, Modifiers::NONE);
        let d = w.state().project().drawings().next().unwrap().clone();
        let [line] = d.shapes() else { panic!("there should be one line") };
        assert_eq!(line.width, Some(20.0));
        let b = line.bounds();
        assert!((b.min.x - 490.0).abs() < 3.0 && (b.min.y - 290.0).abs() < 3.0 && (b.max.x - to.0).abs() < 4.0 && (b.max.y - to.1).abs() < 4.0, "{b:?}");
    }
    picture(&mut w, "line-resized");
}

#[test]
fn the_selection_can_be_scaled_and_turned() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    two_squares(&mut w);
    click_stage(&mut w, 720.0, 430.0);
    // The right side, pulled to twice the width. The left side stays.
    drag_stage(&mut w, (800.0, 450.0), (900.0, 450.0), Modifiers::NONE);
    assert_eq!((at(&w, 710.0, 450.0), at(&w, 890.0, 450.0), at(&w, 910.0, 450.0)), (blue(), blue(), orange()));
    key(&mut w, CMD, Key::Z);
    // With Option held it grows both ways from its center, and letting go of Option changes that.
    click_stage(&mut w, 720.0, 430.0);
    let (from, to) = (on_stage(&w, 800.0, 450.0), on_stage(&w, 850.0, 450.0));
    let alt = |w: &mut Window, held: Modifiers| {
        w.input_mut().events.push(Event::ModifiersChanged(held));
        w.run_steps(2);
        let d = w.state().timeline().layers.iter().flat_map(|l| &l.items).find_map(|i| if let engine::Kind::Cel(d) = &i.kind { Some(d.clone()) } else { None }).unwrap();
        let color = |x: f32| engine::art::hit(d.shapes(), geom::Vec2::new(x, 450.0), 1.0).map(|n| d.shapes()[n].paint.clone());
        (color(660.0) == blue(), color(840.0) == blue())
    };
    press(&mut w, from, to, Modifiers::NONE);
    assert_eq!(alt(&mut w, Modifiers::NONE), (false, true));
    assert_eq!(alt(&mut w, Modifiers::ALT), (true, true));
    picture(&mut w, "scale-center");
    assert_eq!(alt(&mut w, Modifiers::NONE), (false, true));
    assert_eq!(alt(&mut w, Modifiers::ALT), (true, true));
    button(&mut w, to, false, Modifiers::ALT);
    w.state_mut().finish_merging();
    assert_eq!((at(&w, 660.0, 450.0), at(&w, 840.0, 450.0), at(&w, 640.0, 450.0), at(&w, 860.0, 450.0)), (blue(), blue(), orange(), orange()));
    key(&mut w, Modifiers::NONE, Key::Escape);
    key(&mut w, CMD, Key::Z);
    w.run_steps(30);
    click_stage(&mut w, 720.0, 430.0);
    drag_stage(&mut w, (800.0, 450.0), (900.0, 450.0), Modifiers::NONE);
    // A quarter turn, by the handle above it.
    let top = on_stage(&w, 800.0, 400.0) - vec2(0.0, 22.0);
    let right = on_stage(&w, 900.0, 450.0) + vec2(30.0, 0.0);
    drag(&mut w, top, right, Modifiers::SHIFT);
    assert_eq!((at(&w, 800.0, 540.0), at(&w, 890.0, 450.0)), (blue(), orange()));
}

#[test]
fn a_box_cuts_out_part_of_the_drawing() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    two_squares(&mut w);
    let before = w.state().editor.project().clone();
    drag_stage(&mut w, (500.0, 200.0), (750.0, 800.0), Modifiers::NONE);
    assert_eq!(*w.state().editor.project(), before, "drawing a box shouldn't change anything yet");
    drag_stage(&mut w, (650.0, 600.0), (250.0, 600.0), Modifiers::NONE);
    assert_eq!((at(&w, 650.0, 350.0), at(&w, 250.0, 350.0)), (None, orange()));
    assert_eq!((at(&w, 320.0, 450.0), at(&w, 780.0, 450.0)), (blue(), blue()));
}

#[test]
fn edges_and_corners_can_be_pulled() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    two_squares(&mut w);
    drag_stage(&mut w, (1000.0, 500.0), (1150.0, 500.0), Modifiers::NONE);
    assert_eq!(w.state().editor.can_undo(), Some("Reshape"));
    assert_eq!((at(&w, 1100.0, 500.0), at(&w, 1100.0, 320.0)), (orange(), None));
    drag_stage(&mut w, (600.0, 300.0), (450.0, 150.0), Modifiers::NONE);
    assert_eq!(at(&w, 480.0, 180.0), orange());
    picture(&mut w, "reshape");
}

#[test]
fn lines_ovals_the_bucket_and_the_eyedropper() {
    let dir = folder();
    let mut w = window(&dir, "light");
    plain(&mut w, Key::L);
    for (a, b) in [((600.0, 300.0), (900.0, 300.0)), ((900.0, 300.0), (900.0, 600.0)), ((900.0, 600.0), (600.0, 600.0)), ((600.0, 600.0), (600.0, 306.0))] {
        drag_stage(&mut w, a, b, Modifiers::NONE);
    }
    plain(&mut w, Key::G);
    // The gap in the corner is small enough to count as closed.
    click_stage(&mut w, 750.0, 450.0);
    assert_eq!((at(&w, 750.0, 450.0), at(&w, 610.0, 590.0), at(&w, 950.0, 450.0)), (orange(), orange(), None));
    click_stage(&mut w, 100.0, 100.0);
    w.get_by_label("That area isn't closed. Close the opening, or let the bucket cross bigger gaps.");

    w.state_mut().line = Paint::Color(BLUE);
    plain(&mut w, Key::O);
    drag_stage(&mut w, (1100.0, 300.0), (1500.0, 420.0), Modifiers::SHIFT);
    assert_eq!((at(&w, 1300.0, 500.0), at(&w, 1100.0, 500.0)), (orange(), blue()), "Shift should make it a circle");
    picture(&mut w, "shapes");
    plain(&mut w, Key::I);
    w.state_mut().fill = Paint::Color(BLUE);
    click_stage(&mut w, 1300.0, 500.0);
    assert_eq!(Some(w.state().fill.clone()), orange());
    click_stage(&mut w, 750.0, 300.0);
    assert_eq!(w.state().line, Paint::Color(Color([0, 0, 0, 255])));
}

#[test]
fn a_locked_swatch_recolors_everything_drawn_with_it() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    push(&mut w, "Blue");
    push(&mut w, "Locked");
    let swatch = w.state().project().palette.iter().find(|s| s.name == "Blue").unwrap().clone();
    assert!(swatch.locked);
    stroke(&mut w, &[(300.0, 300.0), (900.0, 500.0)]);
    assert_eq!(at(&w, 600.0, 400.0), Some(Paint::Swatch(swatch.id)));
    w.state_mut().run(&Command::ChangeSwatch(engine::Swatch { color: Color([20, 200, 40, 255]), ..swatch }));
    assert_eq!(pixel(&mut w, 600.0, 400.0), [20, 200, 40]);
    // Choosing a color recolors what's selected.
    plain(&mut w, Key::V);
    click_stage(&mut w, 600.0, 400.0);
    push(&mut w, "Red");
    assert_eq!(at(&w, 600.0, 400.0), Some(Paint::Color(Color([0xD9, 0x30, 0x25, 255]))));
    assert_eq!(w.state().editor.can_undo(), Some("Change Color"));
    picture(&mut w, "swatches");
}

#[test]
fn onion_skin_shows_the_cels_around_this_one() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    for k in 0..4 {
        if k > 0 {
            plain(&mut w, Key::N);
        }
        let x = 400.0 + 250.0 * k as f32;
        stroke(&mut w, &[(x, 300.0), (x + 40.0, 800.0)]);
    }
    plain(&mut w, Key::ArrowLeft);
    assert_eq!(pixel(&mut w, 670.0, 550.0), WHITE);
    key(&mut w, Modifiers::SHIFT, Key::O);
    assert!(w.state().tool == Tool::Brush, "Shift+O also picked the oval");
    picture(&mut w, "onion");
    let (before, now, after) = (pixel(&mut w, 670.0, 550.0), pixel(&mut w, 920.0, 550.0), pixel(&mut w, 1170.0, 550.0));
    assert!(before != WHITE && before[0] > before[1], "the cel before isn't red: {before:?}");
    assert!(after != WHITE && after[1] > after[0], "the cel after isn't green: {after:?}");
    assert_eq!(now, ORANGE);
    // It's only a guide.
    assert_eq!(evaluate(w.state().project(), w.state().playhead).drawings.len(), 1);
}

#[test]
fn zooming_and_panning_keep_the_place_under_the_pointer() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let here = on_stage(&w, 700.0, 400.0);
    let near = on_stage(&w, 800.0, 400.0).x - here.x;
    w.input_mut().events.push(Event::PointerMoved(here));
    w.step();
    w.input_mut().events.push(Event::Zoom(4.0));
    w.run_steps(20);
    let now = on_stage(&w, 700.0, 400.0);
    assert!(now.distance(here) < 1.5, "the place moved from {here:?} to {now:?}");
    let far = on_stage(&w, 800.0, 400.0);
    assert!((far.x - now.x) > near * 3.5, "it didn't zoom in");
    w.input_mut().events.push(Event::MouseWheel { source: MouseWheelSource::Trackpad, unit: MouseWheelUnit::Point, delta: vec2(-40.0, 30.0), phase: TouchPhase::Move, modifiers: Modifiers::NONE });
    w.run_steps(30);
    let moved = on_stage(&w, 700.0, 400.0) - now;
    assert!((moved - vec2(-40.0, 30.0)).length() < 2.0, "it scrolled by {moved:?}");
    // Drawing still lands under the pointer.
    stroke(&mut w, &[(690.0, 400.0), (720.0, 410.0)]);
    assert_eq!(at(&w, 705.0, 405.0), orange());
    key(&mut w, CMD, Key::Num1);
    assert!(on_stage(&w, 700.0, 400.0).distance(here) < 1.0);
}

#[test]
fn scenes_open_in_place_and_change_everywhere() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let stage = find(&w, "Stage");
    two_squares(&mut w);
    click_stage(&mut w, 720.0, 430.0);
    plain(&mut w, Key::F8);
    assert_eq!(find(&w, "Stage"), stage, "the stage moved when the panels changed");
    assert_eq!(w.state().project().scenes.len(), 1);
    // It went onto a layer of its own, looking just the same.
    assert_eq!(spans(&w, 0), [(0, 1)]);
    assert_eq!(w.state().timeline().layers.len(), 2);
    assert_eq!(pixel(&mut w, 750.0, 450.0), [30, 90, 220]);
    // A second instance, moved well away and turned.
    push(&mut w, "Place");
    drag_stage(&mut w, (960.0, 540.0), (1400.0, 540.0), Modifiers::NONE);
    picture(&mut w, "two-instances");
    assert_eq!(pixel(&mut w, 1400.0, 540.0), [30, 90, 220]);

    double_click_stage(&mut w, 1400.0, 540.0);
    assert_eq!(w.get_all_by_label("Main timeline").count(), 2, "there's no way back at the top of the stage");
    assert!(w.state().which().is_some());
    assert_eq!(find(&w, "Stage"), stage, "the stage moved when the scene opened");
    // Inside, places are the scene's own, so this is where it was first drawn.
    let inside = on_stage(&w, 750.0, 450.0);
    plain(&mut w, Key::B);
    w.state_mut().fill = Paint::Color(Color([250, 220, 0, 255]));
    click(&mut w, inside);
    w.state_mut().finish_merging();
    picture(&mut w, "in-place");
    // Undoing past the scene's creation puts us back outside.
    plain(&mut w, Key::Escape);
    assert!(w.state().which().is_none());
    for x in [750.0, 1400.0] {
        let y = if x < 1000.0 { 450.0 } else { 540.0 };
        assert_eq!(pixel(&mut w, x, y), [250, 220, 0], "the instance at {x} didn't change");
    }
    plain(&mut w, Key::V);
    double_click_stage(&mut w, 1400.0, 540.0);
    assert!(w.state().which().is_some());
    while w.state().editor.can_undo().is_some() {
        key(&mut w, CMD, Key::Z);
    }
    assert!(w.state().which().is_none());
    assert_eq!(w.state().timeline().layers.len(), 1);
}

#[test]
fn a_motion_tween_moves_eases_and_can_be_retimed() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::O);
    push(&mut w, "Outline it");
    drag_stage(&mut w, (200.0, 200.0), (400.0, 400.0), Modifiers::NONE);
    plain(&mut w, Key::V);
    // K makes the first keyframe. Then go to frame 25, and moving it there makes another.
    plain(&mut w, Key::K);
    w.state_mut().go_to(24);
    plain(&mut w, Key::K);
    assert_eq!(spans(&w, 0), [(0, 25)]);
    drag_stage(&mut w, (300.0, 300.0), (1500.0, 300.0), Modifiers::NONE);
    let x = |w: &Window, f: i64| {
        let p = w.state().project();
        evaluate(p, p.rate.frames(f)).drawings[0].at.apply(point(300.0, 300.0)).x.round() as i32
    };
    assert_eq!([0, 12, 24].map(|f| x(&w, f)), [300, 900, 1500]);
    w.state_mut().go_to(12);
    w.run_steps(3);
    drag_stage(&mut w, (900.0, 300.0), (900.0, 800.0), Modifiers::NONE);
    picture(&mut w, "tween");
    // Drag that new keyframe earlier.
    let k = find(&w, "Keyframe on Layer 1, frame 13").center();
    drag(&mut w, k, k - vec2(6.0 * FRAME, 0.0), Modifiers::NONE);
    assert_eq!(x(&w, 6), 900);
    find(&w, "Keyframe on Layer 1, frame 7");
    let item = w.state().selection[0];
    w.state_mut().run(&Command::SetEase { item, frame: 6, ease: Ease::SpeedUp });
    assert!(x(&w, 15) < 1200);
}

#[test]
fn copies_can_be_pasted_on_another_frame() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    two_squares(&mut w);
    click_stage(&mut w, 720.0, 430.0);
    w.input_mut().events.push(Event::Copy);
    w.step();
    w.state_mut().go_to(5);
    w.input_mut().events.push(Event::Paste("Artwork from Live Animator".into()));
    w.run_steps(3);
    assert_eq!((spans(&w, 0), at(&w, 750.0, 450.0)), (vec![(0, 1), (5, 1)], blue()));
    assert!(w.state().picked.is_some());
    // Items too, from the timeline.
    push(&mut w, "Cel on Layer 1, frame 1, 1 long");
    w.input_mut().events.push(Event::Copy);
    w.step();
    w.state_mut().go_to(9);
    w.input_mut().events.push(Event::Paste("Artwork from Live Animator".into()));
    w.run_steps(3);
    assert_eq!(spans(&w, 0), [(0, 1), (5, 1), (9, 1)]);
}

#[test]
fn alt_snaps_the_ends_of_a_line() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::L);
    drag_stage(&mut w, (300.0, 300.0), (900.0, 300.0), Modifiers::NONE);
    // On another layer, from near a corner to near the middle of the line.
    key(&mut w, CMD, Key::L);
    let ends = |w: &Window| {
        let d = w.state().timeline().layers[0].items[0].cels()[0].drawing.clone();
        let segs: Vec<_> = d.shapes().iter().flat_map(|s| geom::raw::subpaths(&s.path)).flat_map(|s| s.segs).collect();
        [segs[0].c[0], segs[segs.len() - 1].c[3]].map(|p| (p.x.round(), p.y.round()))
    };
    drag_stage(&mut w, (300.0, 700.0), (310.0, 312.0), Modifiers::NONE);
    assert_eq!(ends(&w), [(300.0, 700.0), (310.0, 312.0)]);
    key(&mut w, CMD, Key::Z);
    let (from, to) = (on_stage(&w, 310.0, 312.0), on_stage(&w, 300.0, 700.0));
    drag(&mut w, from, to, Modifiers::ALT);
    w.state_mut().finish_merging();
    assert_eq!(ends(&w), [(300.0, 300.0), (300.0, 700.0)]);
    key(&mut w, CMD, Key::Z);
    let (from, to) = (on_stage(&w, 600.0, 700.0), on_stage(&w, 600.0, 314.0));
    press(&mut w, from, to, Modifiers::ALT);
    picture(&mut w, "line-snapping");
    button(&mut w, to, false, Modifiers::ALT);
    w.state_mut().finish_merging();
    assert_eq!(ends(&w), [(600.0, 700.0), (600.0, 300.0)]);
}

#[test]
fn a_dragged_corner_joins_what_its_near() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::L);
    for (a, b) in [((300.0, 300.0), (600.0, 300.0)), ((900.0, 200.0), (900.0, 700.0)), ((300.0, 700.0), (600.0, 800.0))] {
        drag_stage(&mut w, a, b, Modifiers::NONE);
    }
    let ends = |w: &Window, x: f32, y: f32| {
        let p = w.state().project();
        let segs = p.drawings().flat_map(|d| d.shapes().to_vec()).flat_map(|s| geom::raw::subpaths(&s.path)).flat_map(|s| s.segs);
        segs.flat_map(|g| [g.c[0], g.c[3]]).filter(|q| q.distance(geom::Vec2::new(x, y)) < 0.6).count()
    };
    plain(&mut w, Key::V);
    // Onto the middle of a line, from a little way off, and then away with that line in tow.
    let (from, near) = (on_stage(&w, 600.0, 300.0), on_stage(&w, 888.0, 400.0));
    press(&mut w, from, near, Modifiers::NONE);
    picture(&mut w, "snapping");
    // The line has already reached the place it snapped to, not a step behind.
    let middle = on_stage(&w, 750.0, 375.0);
    assert!(shot(&mut w).get_pixel(middle.x as u32, middle.y as u32).0[0] < 160);
    button(&mut w, near, false, Modifiers::NONE);
    w.run_steps(40);
    assert!(ends(&w, 900.0, 400.0) >= 1);
    drag_stage(&mut w, (900.0, 400.0), (1000.0, 450.0), Modifiers::NONE);
    assert_eq!(ends(&w, 1000.0, 450.0), 3);
    // Onto the end of a line.
    drag_stage(&mut w, (600.0, 800.0), (890.0, 706.0), Modifiers::NONE);
    assert_eq!(ends(&w, 900.0, 700.0), 2);
    // Command turns it off.
    drag_stage(&mut w, (300.0, 300.0), (310.0, 692.0), Modifiers::COMMAND);
    assert_eq!((ends(&w, 300.0, 700.0), ends(&w, 310.0, 692.0)), (1, 1));
}

#[test]
fn shift_drags_a_corner_and_shift_clicks_still_select() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    two_squares(&mut w);
    let before = w.state().project().clone();
    let corner = on_stage(&w, 600.0, 300.0);
    button(&mut w, corner, true, Modifiers::SHIFT);
    button(&mut w, corner, false, Modifiers::SHIFT);
    w.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    w.run_steps(40);
    assert_eq!(*w.state().project(), before);
    assert!(w.state().picked.is_some());
    plain(&mut w, Key::Escape);
    drag_stage(&mut w, (600.0, 300.0), (450.0, 150.0), Modifiers::SHIFT);
    assert_eq!(at(&w, 480.0, 180.0), orange());
    assert!(!w.state().picked.is_some());
}

#[test]
fn the_frame_rate_can_be_typed() {
    let dir = folder();
    let mut w = window(&dir, "light");
    // With a drawing tool in hand, so only the one above the timeline is there.
    plain(&mut w, Key::B);
    let box_now = |w: &Window| {
        let b = w.get_all_by_role(eframe::egui::accesskit::Role::TextInput).find(|n| n.value().is_some_and(|v| v.parse::<engine::Rate>().is_ok())).unwrap();
        (b.rect().center(), b.value().unwrap())
    };
    let set = |w: &mut Window, text: &str| {
        let (at, _) = box_now(w);
        click(w, at);
        key(w, CMD, Key::A);
        w.input_mut().events.push(Event::Text(text.to_owned()));
        w.run_steps(2);
        plain(w, Key::Enter);
        w.run_steps(3);
        box_now(w).1
    };
    assert_eq!((set(&mut w, "15"), w.state().project().rate), ("15".to_owned(), engine::Rate::whole(15).unwrap()));
    assert_eq!((set(&mut w, "23.98"), w.state().project().rate), ("23.976".to_owned(), engine::Rate::COMMON[1]));
    // Nonsense leaves it alone, and says why.
    assert_eq!(set(&mut w, "0"), "23.976");
    picture(&mut w, "frame-rate");
}

#[test]
fn curves_flow_and_join_under_the_pointer() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::R);
    push(&mut w, "Outline it");
    drag_stage(&mut w, (500.0, 400.0), (1400.0, 800.0), Modifiers::NONE);
    plain(&mut w, Key::V);
    // Bend the two sides by a corner, then pull the corner out.
    drag_stage(&mut w, (950.0, 400.0), (950.0, 350.0), Modifiers::NONE);
    drag_stage(&mut w, (1400.0, 600.0), (1440.0, 600.0), Modifiers::NONE);
    picture(&mut w, "corner-before");
    let count = |w: &Window| shapes(w).iter().flat_map(|s| geom::raw::subpaths(&s.path)).map(|s| s.segs.len()).sum::<usize>();
    assert_eq!(count(&w), 4);
    drag_stage(&mut w, (1400.0, 400.0), (1500.0, 250.0), Modifiers::NONE);
    picture(&mut w, "corner-flow");
    w.state_mut().editor.undo();
    w.run_steps(3);
    drag_stage(&mut w, (1400.0, 400.0), (1500.0, 250.0), Modifiers::SHIFT);
    picture(&mut w, "corner-stiff");
    assert_eq!(count(&w), 4);
    w.state_mut().editor.undo();
    w.run_steps(3);
    // Near where one curve would run, the two become one.
    let (mut joined, mut tries) = (Vec::new(), 0);
    for x in (1220..1400).step_by(20) {
        for y in (420..600).step_by(20) {
            drag_stage(&mut w, (1400.0, 400.0), (x as f32, y as f32), Modifiers::NONE);
            if count(&w) == 3 {
                if joined.len() == 3 {
                    picture(&mut w, "corner-joined");
                }
                joined.push((x, y));
            }
            tries += 1;
            w.state_mut().editor.undo();
            w.run_steps(2);
        }
    }
    println!("joined at {} of {tries}: {joined:?}", joined.len());
    assert!((4..tries / 2).contains(&joined.len()), "{joined:?}");
}

#[test]
fn a_pen_on_windows_draws_separate_strokes_and_drags_cels() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::B);
    for y in [300.0, 700.0] {
        let points: Vec<Pos2> = (0..8).map(|n| on_stage(&w, 400.0 + n as f32 * 60.0, y)).collect();
        pen(&mut w, &points);
        w.state_mut().finish_merging();
        w.run_steps(5);
    }
    assert_eq!(shapes(&w).len(), 2, "each stroke is a shape of its own");
    key(&mut w, CMD, Key::Z);
    assert_eq!(shapes(&w).len(), 1, "and one step to undo");

    // A tap presses buttons, and a drag moves the end of the cel.
    let brush = find(&w, "Eraser").center();
    pen(&mut w, &[brush]);
    assert_eq!(w.state().tool, Tool::Eraser);
    let edge = find(&w, "Cel on Layer 1, frame 1, 1 long").right_center() - vec2(1.0, 0.0);
    pen(&mut w, &[edge, edge + vec2(FRAME * 2.0, 0.0), edge + vec2(FRAME * 5.0, 0.0)]);
    assert_eq!(spans(&w, 0), [(0, 6)]);
    // Nothing is still being dragged.
    let ruler = find(&w, "Ruler").left_center() + vec2(5.0, 0.0);
    pen(&mut w, &[ruler, ruler + vec2(FRAME * 3.0, 0.0)]);
    assert_eq!((w.state().frame(), spans(&w, 0)), (3, vec![(0, 6)]));
}

/// While it's being drawn a stroke is shown a quicker way, and lifting the pen mustn't change how it
/// looks. Half see-through, because then anything drawn twice would show.
#[test]
fn a_stroke_looks_the_same_when_it_is_finished() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    w.state_mut().fill = engine::Paint::Color(engine::Color([20, 60, 200, 128]));
    plain(&mut w, Key::B);
    let place = |k: i32| {
        let t = k as f32 / 60.0;
        (960.0 + 420.0 * (t * 0.37).sin() + 170.0 * (t * 6.1).cos(), 540.0 + 200.0 * (t * 0.23).cos() + 150.0 * (t * 6.1).sin())
    };
    let from = on_stage(&w, place(0).0, place(0).1);
    button(&mut w, from, true, Modifiers::NONE);
    for k in 1..360 {
        let p = on_stage(&w, place(k).0, place(k).1);
        w.input_mut().events.push(Event::PointerMoved(p));
        w.step();
    }
    let drawing = shot(&mut w);
    picture(&mut w, "stroke-drawing");
    let to = on_stage(&w, place(359).0, place(359).1);
    button(&mut w, to, false, Modifiers::NONE);
    w.state_mut().finish_merging();
    w.run_steps(3);
    assert_eq!(w.state().project().drawings().count(), 1);
    let done = shot(&mut w);
    picture(&mut w, "stroke-done");
    let (a, b) = (on_stage(&w, 0.0, 0.0), on_stage(&w, 1920.0, 1080.0));
    let (mut painted, mut changed, mut most) = (0, 0, 0);
    for y in a.y as u32 + 2..b.y as u32 - 2 {
        for x in a.x as u32 + 2..b.x as u32 - 2 {
            let (p, q) = (drawing.get_pixel(x, y).0, done.get_pixel(x, y).0);
            let by = p[0].abs_diff(q[0]);
            painted += i32::from(q[0] < 200);
            changed += i32::from(by > 30);
            most = most.max(by);
        }
    }
    // A finished edge can be a third of a pixel off, which shows a little. A gap would change a pixel
    // by 118, and a darker crossing would change a lot of them.
    assert!(painted > 8000 && changed * 25 < painted && most < 80, "{changed} of {painted} painted pixels changed, by up to {most}");
}

/// The gradient on the shape at a place.
fn gradient_at(w: &Window, x: f32, y: f32) -> engine::Gradient {
    at(w, x, y).expect("nothing's there").gradient().expect("it isn't a gradient").clone()
}
fn grip(g: &engine::Gradient, grip: engine::Grip) -> (i32, i32) {
    let p = g.grips().into_iter().find(|g| g.0 == grip).unwrap().1;
    (p.x.round() as i32, p.y.round() as i32)
}
fn close(a: (i32, i32), b: (i32, i32)) -> bool {
    (a.0 - b.0).abs() <= 3 && (a.1 - b.1).abs() <= 3
}

#[test]
fn gradients_are_chosen_drawn_with_and_adjusted() {
    use engine::Grip;
    let dir = folder();
    let mut w = window(&dir, "dark");
    push(&mut w, "Linear");
    plain(&mut w, Key::R);
    push(&mut w, "Outline it");
    drag_stage(&mut w, (600.0, 300.0), (1000.0, 700.0), Modifiers::NONE);
    let g = gradient_at(&w, 800.0, 500.0);
    assert!(!g.round && close(grip(&g, Grip::Start), (600, 500)) && close(grip(&g, Grip::End), (1000, 500)));
    let (left, right) = (pixel(&mut w, 610.0, 500.0), pixel(&mut w, 990.0, 500.0));
    assert!(left[2] < 70 && right[2] > 240, "{left:?} {right:?}");

    // The Gradient tool lays it along a drag.
    plain(&mut w, Key::U);
    assert_eq!(w.state().tool, Tool::Gradient);
    drag_stage(&mut w, (700.0, 400.0), (700.0, 600.0), Modifiers::NONE);
    let g = gradient_at(&w, 800.0, 500.0);
    assert!(close(grip(&g, Grip::Start), (700, 400)) && close(grip(&g, Grip::End), (700, 600)), "{g:?}");
    assert_eq!(w.state().editor.can_undo(), Some("Place Gradient"));
    // Its ends can be dragged, even off the shape, and Shift keeps it level or upright.
    drag_stage(&mut w, (700.0, 600.0), (1100.0, 800.0), Modifiers::NONE);
    assert!(close(grip(&gradient_at(&w, 800.0, 500.0), Grip::End), (1100, 800)));
    drag_stage(&mut w, (1100.0, 800.0), (1100.0, 440.0), Modifiers::SHIFT);
    let end = grip(&gradient_at(&w, 800.0, 500.0), Grip::End);
    assert!((end.1 - 400).abs() <= 2 && end.0 > 1090, "{end:?}");
    picture(&mut w, "gradient-linear");

    // Its colors change where it is.
    push(&mut w, "Radial");
    let g = gradient_at(&w, 800.0, 500.0);
    assert!(g.round && close(grip(&g, Grip::End), end));
    push(&mut w, "Color 2 of 2");
    push(&mut w, "Blue");
    let g = gradient_at(&w, 800.0, 500.0);
    assert_eq!(g.stops.iter().map(|s| s.color).collect::<Vec<_>>(), [Color([242, 100, 48, 255]), Color([0x2F, 0x6F, 0xDE, 255])]);
    let bar = find(&w, "Gradient colors");
    click(&mut w, Pos2::new(bar.center().x, bar.top() + 8.0));
    let g = gradient_at(&w, 800.0, 500.0);
    assert!(g.stops.len() == 3 && (g.stops[1].at - 0.5).abs() < 0.02, "{g:?}");
    let tab = find(&w, "Color 2 of 3").center();
    drag(&mut w, tab, tab + vec2(-60.0, 0.0), Modifiers::NONE);
    let moved = gradient_at(&w, 800.0, 500.0).stops[1].at;
    assert!((0.1..0.4).contains(&moved), "{moved}");
    push(&mut w, "Yellow");
    assert_eq!(gradient_at(&w, 800.0, 500.0).stops[1].color, Color([0xF9, 0xC8, 0x46, 255]));
    picture(&mut w, "gradient-radial");
    push(&mut w, "Delete Color");
    push(&mut w, "Reverse");
    let g = gradient_at(&w, 800.0, 500.0);
    assert_eq!((g.stops.len(), g.stops[0].color), (2, Color([0x2F, 0x6F, 0xDE, 255])));
    push(&mut w, "One Color");
    assert!(at(&w, 800.0, 500.0).unwrap().gradient().is_none());
    key(&mut w, CMD, Key::Z);
    assert_eq!(gradient_at(&w, 800.0, 500.0), g);
}

#[test]
fn the_gradient_tool_starts_one_on_a_plain_shape_and_the_eyedropper_takes_it() {
    use engine::Grip;
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::R);
    push(&mut w, "Outline it");
    drag_stage(&mut w, (600.0, 300.0), (1000.0, 700.0), Modifiers::NONE);
    plain(&mut w, Key::U);
    // A click by itself changes nothing.
    click_stage(&mut w, 800.0, 500.0);
    assert_eq!(at(&w, 800.0, 500.0), orange());
    drag_stage(&mut w, (650.0, 500.0), (950.0, 500.0), Modifiers::NONE);
    let g = gradient_at(&w, 800.0, 500.0);
    assert_eq!((g.stops[0].color, g.stops[1].color), (Color([242, 100, 48, 255]), Color::WHITE));

    // Picked up, it goes over the next shape the way it went over this one.
    plain(&mut w, Key::I);
    click_stage(&mut w, 800.0, 500.0);
    plain(&mut w, Key::R);
    drag_stage(&mut w, (1200.0, 100.0), (1400.0, 300.0), Modifiers::NONE);
    let g = gradient_at(&w, 1300.0, 200.0);
    assert!(close(grip(&g, Grip::Start), (1225, 200)) && close(grip(&g, Grip::End), (1375, 200)), "{g:?}");
    // A drag that's called off leaves it alone.
    plain(&mut w, Key::U);
    let (from, to) = (on_stage(&w, 1300.0, 120.0), on_stage(&w, 1300.0, 280.0));
    press(&mut w, from, to, Modifiers::NONE);
    plain(&mut w, Key::Escape);
    button(&mut w, to, false, Modifiers::NONE);
    w.run_steps(3);
    assert_eq!(gradient_at(&w, 1300.0, 200.0), g);
}

fn hover_stage(w: &mut Window, x: f32, y: f32) {
    let at = on_stage(w, x, y);
    w.input_mut().events.push(eframe::egui::Event::PointerMoved(at));
    w.run_steps(3);
}
/// The colors just inside and just outside a circle around a place, with the pointer left where it is.
fn around(w: &mut Window, x: f32, y: f32, across: f32) -> [[u8; 3]; 2] {
    let all = shot(w);
    // Up and to the left, clear of the pointer that the test window draws.
    let look = |r: f32| {
        let at = on_stage(w, x - r * 0.707, y - r * 0.707);
        let [r, g, b, _] = all.get_pixel(at.x as u32, at.y as u32).0;
        [r, g, b]
    };
    [look(across / 2.0 - 8.0), look(across / 2.0 + 10.0)]
}

#[test]
fn the_pointer_shows_how_big_whats_drawn_will_be() {
    use eframe::egui::CursorIcon;
    let dir = folder();
    let mut w = window(&dir, "dark");
    let cursor = |w: &Window| w.output().platform_output.cursor_icon;
    plain(&mut w, Key::B);
    for _ in 0..28 {
        plain(&mut w, Key::CloseBracket);
    }
    hover_stage(&mut w, 900.0, 500.0);
    assert_eq!(cursor(&w), CursorIcon::None);
    // It's in the fill color, and exactly as big as the stroke that comes out.
    let size = w.state().setting(engine::settings::BRUSH) as f32;
    assert!(size > 60.0, "{size}");
    let [inside, outside] = around(&mut w, 900.0, 500.0, size);
    assert!(inside[2] < 200 && inside[0] > 200 && outside == [255, 255, 255], "{inside:?} {outside:?}");
    picture(&mut w, "cursor-brush");
    stroke(&mut w, &[(900.0, 500.0), (901.0, 500.0)]);
    let b = shapes(&w)[0].bounds();
    assert!((b.height() - size).abs() < 2.0, "{} for {size}", b.height());

    // Lines have a size of their own, which the same keys change.
    w.key_press(Key::L);
    w.run_steps(3);
    assert_eq!(w.state().tool, Tool::Line);
    for _ in 0..30 {
        plain(&mut w, Key::CloseBracket);
    }
    assert_eq!(w.state().setting(engine::settings::BRUSH) as f32, size);
    let width = w.state().setting(engine::settings::LINE) as f32;
    assert!(width > 40.0, "{width}");
    hover_stage(&mut w, 1300.0, 300.0);
    assert_eq!(cursor(&w), CursorIcon::Crosshair);
    let [inside, outside] = around(&mut w, 1300.0, 300.0, width);
    assert!(inside[0] < 200 && outside == [255, 255, 255], "{inside:?} {outside:?}");
    picture(&mut w, "cursor-line");
}

#[test]
fn double_clicking_takes_everything_joined_and_lines_become_fills() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let line = |w: &mut Window, a: (f32, f32), b: (f32, f32)| {
        w.key_press(Key::L);
        w.run_steps(3);
        drag_stage(w, a, b, Modifiers::NONE);
    };
    // The one in the panel on the right, not the tool.
    let line_color = w.get_all_by_role_and_label(eframe::egui::Role::Button, "Line").map(|n| n.rect().center()).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    click(&mut w, line_color);
    for _ in 0..12 {
        plain(&mut w, Key::CloseBracket);
    }
    line(&mut w, (400.0, 300.0), (800.0, 300.0));
    line(&mut w, (800.0, 300.0), (800.0, 700.0));
    line(&mut w, (600.0, 300.0), (600.0, 600.0));
    line(&mut w, (1200.0, 300.0), (1200.0, 700.0));
    let count = shapes(&w).len();
    plain(&mut w, Key::V);
    click_stage(&mut w, 500.0, 300.0);
    let picked = |w: &Window| w.state().picked.as_ref().map_or(0, |p| p.shapes.len());
    let one = picked(&w);
    double_click_stage(&mut w, 500.0, 300.0);
    let all = picked(&w);
    assert!(one < all && all == count - 1, "{one} then {all} of {count}");
    picture(&mut w, "joined-lines");

    // A gradient goes on all of them.
    scroll_properties(&mut w, 300.0);
    push(&mut w, "Linear");
    let on_line = |w: &Window, x: f32, y: f32| at(w, x, y).is_some_and(|p| p.gradient().is_some());
    assert!(on_line(&w, 500.0, 300.0) && on_line(&w, 800.0, 500.0) && !on_line(&w, 1200.0, 500.0));
    scroll_properties(&mut w, -300.0);
    push(&mut w, "Convert Lines to Fills");
    assert_eq!(w.state().editor.can_undo(), Some("Convert Lines to Fills"));
    assert_eq!(shapes(&w).iter().filter(|s| s.width.is_some()).count(), 1);
    assert!(on_line(&w, 500.0, 300.0) && on_line(&w, 800.0, 500.0));
    picture(&mut w, "lines-to-fills");
    // There's nothing left to convert.
    assert!(w.query_by_label("Convert Lines to Fills").is_none());
}

#[test]
fn double_clicking_a_fill_takes_its_neighbors_and_outlines() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::R);
    drag_stage(&mut w, (600.0, 300.0), (1000.0, 700.0), Modifiers::NONE);
    w.key_press(Key::L);
    w.run_steps(3);
    drag_stage(&mut w, (800.0, 200.0), (800.0, 800.0), Modifiers::NONE);
    plain(&mut w, Key::V);
    double_click_stage(&mut w, 700.0, 500.0);
    drag_stage(&mut w, (700.0, 500.0), (900.0, 500.0), Modifiers::NONE);
    // Both halves went, and left nothing behind.
    assert_eq!((at(&w, 650.0, 500.0), at(&w, 700.0, 300.0)), (None, None));
    assert_eq!((at(&w, 900.0, 500.0), at(&w, 1150.0, 500.0)), (orange(), orange()));
}

/// Types into the box with this name one key at a time, and says what's in it after each. Where a
/// slider has the same name, the box is after it.
fn type_into(w: &mut Window, name: &str, text: &str) -> Vec<String> {
    use egui_kittest::kittest::NodeT;
    let at = w.query_all_by_label(name).map(|n| n.rect()).next_back().unwrap().center();
    click(w, at);
    text.chars()
        .map(|c| {
            w.input_mut().events.push(Event::Text(c.to_string()));
            w.run_steps(3);
            w.query_all_by_label(name).next_back().unwrap().accesskit_node().value().unwrap_or_default()
        })
        .collect()
}
fn line_width(w: &Window) -> f32 {
    w.state().project().drawings().next().unwrap().shapes()[0].width.unwrap()
}

#[test]
fn numbers_can_be_typed_without_being_overwritten() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::L);
    // For the next line.
    assert_eq!(type_into(&mut w, "Line width", "12.5"), ["1", "12", "12.", "12.5"]);
    plain(&mut w, Key::Enter);
    drag_stage(&mut w, (500.0, 300.0), (900.0, 300.0), Modifiers::NONE);
    assert_eq!(line_width(&w), 12.5);
    // For one that's selected.
    plain(&mut w, Key::V);
    click_stage(&mut w, 700.0, 300.0);
    picture(&mut w, "line-width");
    assert_eq!(type_into(&mut w, "Line width", "34.5"), ["3", "34", "34.", "34.5"]);
    plain(&mut w, Key::Enter);
    assert_eq!((line_width(&w), w.state().editor.can_undo()), (34.5, Some("Change Line Width")));
    // Clicking somewhere else keeps what was typed too.
    type_into(&mut w, "Line width", "50");
    click_stage(&mut w, 200.0, 900.0);
    assert_eq!(line_width(&w), 50.0);
    // And the ones that turn it into another unit.
    click_stage(&mut w, 700.0, 300.0);
    plain(&mut w, Key::F8);
    for (name, typed) in [("Width", "129.7"), ("Height", "57.3"), ("Turn", "33.3"), ("X", "701.9"), ("Speed", "114.7")] {
        let all: Vec<String> = (1..=typed.len()).map(|n| typed[..n].to_owned()).collect();
        assert_eq!(type_into(&mut w, name, typed), all, "{name}");
        plain(&mut w, Key::Enter);
    }
}

#[test]
fn the_line_width_slider_goes_by_whole_pixels_or_smoothly_with_option() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::L);
    drag_stage(&mut w, (500.0, 300.0), (900.0, 300.0), Modifiers::NONE);
    plain(&mut w, Key::V);
    click_stage(&mut w, 700.0, 300.0);
    let slider = w.query_all_by_label("Line width").map(|n| n.rect()).max_by(|a, b| a.width().total_cmp(&b.width())).unwrap();
    let mut widths = |held: Modifiers| {
        let mut all = Vec::new();
        for part in [0.3, 0.41, 0.47, 0.56] {
            let at = slider.left_center() + vec2(slider.width() * part, 0.0);
            press(&mut w, slider.left_center() + vec2(slider.width() * 0.2, 0.0), at, held);
            button(&mut w, at, false, held);
            w.run_steps(2);
            all.push(line_width(&w));
        }
        all
    };
    let (snapped, smooth) = (widths(Modifiers::NONE), widths(Modifiers::ALT));
    assert!(snapped.iter().all(|w| w.fract() == 0.0) && snapped.is_sorted() && snapped[3] > snapped[0], "{snapped:?}");
    assert!(smooth.iter().any(|w| w.fract() != 0.0) && smooth.iter().zip(&snapped).all(|(a, b)| (a - b).abs() <= 0.51), "{smooth:?} {snapped:?}");
}
