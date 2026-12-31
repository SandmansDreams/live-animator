//! Tweening drawings by right-clicking them, and the windows for choosing files.

mod kit;

use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use engine::evaluate;
use kit::*;
use live_animator::{Action, Tool};

/// Where each drawing showing on a frame has its middle.
fn seen(w: &Window, frame: i64) -> Vec<(i32, i32)> {
    let p = w.state().project();
    let shown = evaluate(p, p.rate.frames(frame)).drawings;
    shown.iter().map(|d| d.drawing.bounds().map(|b| b.transformed(&d.at)).fold(geom::Rect::EMPTY, |a, b| a.union(&b)).center()).map(|c| (c.x.round() as i32, c.y.round() as i32)).collect()
}
fn near(a: (i32, i32), b: (i32, i32)) -> bool {
    (a.0 - b.0).abs() <= 4 && (a.1 - b.1).abs() <= 4
}

#[test]
fn right_clicking_a_drawing_tweens_it_without_making_a_scene() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, -500.0, 0.0);
    // Whatever tool is in use.
    right_click_stage(&mut w, 460.0, 540.0);
    picture(&mut w, "tween-menu");
    choose(&mut w, "Create Motion Tween");
    let state = w.state();
    assert_eq!((state.project().scenes.len(), state.tool, state.frame()), (0, Tool::Select, 23));
    assert_eq!(spans(&w, 0), [(0, 24)]);

    drag_stage(&mut w, (460.0, 540.0), (1380.0, 540.0), Modifiers::NONE);
    assert!(near(seen(&w, 0)[0], (460, 540)) && near(seen(&w, 23)[0], (1380, 540)), "{:?} {:?}", seen(&w, 0), seen(&w, 23));
    // Dragging it on a frame in between adds a keyframe there.
    w.state_mut().go_to(12);
    w.run_steps(3);
    let at = seen(&w, 12)[0];
    drag_stage(&mut w, (at.0 as f32, at.1 as f32), (at.0 as f32, 240.0), Modifiers::NONE);
    assert!(near(seen(&w, 12)[0], (at.0, 240)));
    assert!(near(seen(&w, 23)[0], (1380, 540)));
    find(&w, "Keyframe on Layer 1, frame 13");
    picture(&mut w, "tween");

    // On the timeline, it's the same menu.
    let cel = find(&w, "Cel on Layer 1, frame 1, 24 long");
    right_click(&mut w, cel.left_center() + eframe::egui::vec2(FRAME * 5.5, -6.0));
    let names: Vec<String> = offered(&w).into_iter().map(|o| o.0).collect();
    assert!(names.iter().any(|n| n.starts_with("Delete Keyframe")) && names.iter().any(|n| n.starts_with("Easing")), "{names:?}");
    assert!(!names.iter().any(|n| n.starts_with("Create Motion Tween")), "it can be tweened twice: {names:?}");
    picture(&mut w, "tween-timeline-menu");
    choose(&mut w, "Remove Tween");
    assert!([0, 12, 23].iter().all(|f| near(seen(&w, *f)[0], (at.0, 240))), "it didn't stay where it was");
    key(&mut w, CMD, Key::Z);
    assert!(near(seen(&w, 0)[0], (460, 540)));
}

#[test]
fn a_tweened_drawing_can_still_be_drawn_on_and_changed() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, -500.0, 0.0);
    plain(&mut w, Key::M);
    drag_stage(&mut w, (460.0, 540.0), (1380.0, 540.0), Modifiers::NONE);
    // Turned a quarter, so its own space points another way.
    let p = w.state().project().clone();
    let id = p.main.layers[0].items[0].id;
    let place = p.main.layers[0].items[0].motion().unwrap().place_at(p.rate.frames(23));
    w.state_mut().run(&engine::Command::SetPlaces { places: vec![(id, engine::Place { turn: 90.0, ..place })], frame: 23 });

    // The brush draws where the pointer is, not where that was before it moved.
    plain(&mut w, Key::B);
    push(&mut w, "Red");
    stroke(&mut w, &[(1380.0, 700.0), (1380.0, 760.0)]);
    let [r, g, _] = pixel(&mut w, 1380.0, 730.0);
    assert!(r > 150 && g < 100, "the stroke isn't under the pen");
    assert_eq!(w.state().project().main.layers[0].items.len(), 1);
    // The eraser too.
    plain(&mut w, Key::E);
    stroke(&mut w, &[(1330.0, 730.0), (1430.0, 730.0)]);
    assert_eq!(pixel(&mut w, 1380.0, 730.0), [255; 3]);
    key(&mut w, CMD, Key::Z);

    // Double-clicking it gets at the shapes inside.
    plain(&mut w, Key::V);
    double_click_stage(&mut w, 1380.0, 540.0);
    drag_stage(&mut w, (1380.0, 540.0), (1380.0, 340.0), Modifiers::NONE);
    let [r, g, b] = pixel(&mut w, 1380.0, 340.0);
    assert!((r, g, b) != (255, 255, 255), "the shape didn't follow the pointer");
    assert_eq!(pixel(&mut w, 1380.0, 540.0), [255; 3]);
    picture(&mut w, "tween-shapes");
    // Its keyframes are as they were.
    let now = w.state().project().main.layers[0].items[0].motion().unwrap().clone();
    assert_eq!((now.keys.len(), now.keys[1].place.at), (2, place.at));
    // Esc twice: once for the shape, once to go back to moving it whole.
    plain(&mut w, Key::Escape);
    plain(&mut w, Key::Escape);
    drag_stage(&mut w, (1380.0, 340.0), (1280.0, 340.0), Modifiers::NONE);
    let now = w.state().project().main.layers[0].items[0].motion().unwrap().keys[1].place.at;
    assert!((now.x - place.at.x + 100.0).abs() < 4.0, "it moved to {now:?}");
}

#[test]
fn part_of_a_drawing_can_be_tweened_by_itself() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, -500.0, 0.0);
    draw_square(&mut w, 0.0, 300.0);
    right_click_stage(&mut w, 460.0, 540.0);
    choose(&mut w, "Tween Selected Shapes");
    drag_stage(&mut w, (460.0, 540.0), (1380.0, 540.0), Modifiers::NONE);
    assert_eq!((w.state().project().scenes.len(), w.state().timeline().layers.len()), (0, 2));
    let (first, last) = (seen(&w, 0), seen(&w, 23));
    assert!(near(first[0], (960, 840)) && near(last[0], (960, 840)), "the other square moved: {first:?} {last:?}");
    assert!(near(first[1], (460, 540)) && near(last[1], (1380, 540)), "{first:?} {last:?}");
    while w.state().timeline().layers.len() > 1 {
        key(&mut w, CMD, Key::Z);
    }
    w.state_mut().go_to(0);
    w.run_steps(3);
    // Or all of it together.
    right_click_stage(&mut w, 460.0, 540.0);
    choose(&mut w, "Tween Whole Drawing");
    assert_eq!((spans(&w, 0), w.state().timeline().layers.len()), (vec![(0, 24)], 1));
}

#[test]
fn a_menu_closes_without_drawing_on_the_stage() {
    let dir = folder();
    let mut w = window(&dir, "light");
    plain(&mut w, Key::B);
    // Far enough from the panels that none of their buttons are under the menu.
    right_click_stage(&mut w, 1200.0, 200.0);
    assert!(offered(&w).iter().any(|o| o.0.starts_with("Fit Stage")));
    click_stage(&mut w, 300.0, 900.0);
    assert!(offered(&w).is_empty(), "the menu is still open");
    assert_eq!(w.state().timeline().layers[0].items.len(), 0, "closing the menu drew something");
    click_stage(&mut w, 300.0, 900.0);
    assert_eq!(w.state().timeline().layers[0].items.len(), 1);
}

#[test]
fn choosing_files_never_holds_up_the_app() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let ctx = w.ctx.clone();
    draw_square(&mut w, 0.0, 0.0);
    // Saving on the way to a new project asks where first.
    w.state_mut().act(Action::New, &ctx);
    w.run_steps(3);
    push(&mut w, "Save");
    assert!(w.state().is_asking());
    // Shortcuts wait until it's answered.
    plain(&mut w, Key::N);
    assert_eq!(w.state().timeline().layers[0].items.len(), 1);
    // Changing your mind leaves everything as it was.
    w.state_mut().answer(Vec::new(), &ctx);
    w.run_steps(3);
    assert!(!w.state().is_asking() && w.state().editor.unsaved());
    assert_eq!(w.state().timeline().layers[0].items.len(), 1);

    w.state_mut().act(Action::New, &ctx);
    w.run_steps(3);
    push(&mut w, "Save");
    w.state_mut().answer(vec![dir.path().join("Square")], &ctx);
    w.run_steps(3);
    // Saved with the right ending, and then on to the new project.
    let saved = dir.path().join("Square.live");
    assert!(saved.exists());
    assert_eq!(w.state().timeline().layers[0].items.len(), 0);
    w.state_mut().act(Action::Open, &ctx);
    w.state_mut().answer(vec![saved], &ctx);
    w.run_steps(3);
    assert_eq!(w.state().timeline().layers[0].items.len(), 1);
    assert_eq!(w.get_all_by_label("Main timeline").count(), 2);
}

#[test]
fn the_path_of_a_tween_bends_and_straightens() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, -500.0, 0.0);
    plain(&mut w, Key::M);
    drag_stage(&mut w, (460.0, 540.0), (1380.0, 540.0), Modifiers::NONE);
    let (from, to) = (on_stage(&w, 920.0, 540.0), on_stage(&w, 920.0, 240.0));
    press(&mut w, from, to, Modifiers::NONE);
    picture(&mut w, "bent-path");
    button(&mut w, to, false, Modifiers::NONE);
    w.run_steps(40);
    assert_eq!(w.state().editor.can_undo(), Some("Bend Path"));
    assert!(near(seen(&w, 0)[0], (460, 540)) && near(seen(&w, 23)[0], (1380, 540)));
    let highest = |w: &Window| (0..24).map(|f| seen(w, f)[0].1).min().unwrap();
    assert!((236..=260).contains(&highest(&w)), "{}", highest(&w));
    // Close to straight again is straight.
    drag_stage(&mut w, (920.0, 240.0), (920.0, 536.0), Modifiers::NONE);
    assert_eq!(highest(&w), 540);
    key(&mut w, CMD, Key::Z);
    // So is double-clicking it.
    double_click_stage(&mut w, 920.0, 240.0);
    assert_eq!((highest(&w), w.state().editor.can_undo()), (540, Some("Straighten Path")));
    // The drawing itself is still what moves when it's on top, unless Alt is held.
    drag_stage(&mut w, (1380.0, 540.0), (1380.0, 640.0), Modifiers::NONE);
    assert!(near(seen(&w, 23)[0], (1380, 640)));
    let (from, to) = (on_stage(&w, 1350.0, 637.0), on_stage(&w, 1350.0, 500.0));
    drag(&mut w, from, to, Modifiers::ALT);
    assert!(near(seen(&w, 23)[0], (1380, 640)));
    assert_eq!(w.state().editor.can_undo(), Some("Bend Path"));
}

#[test]
fn the_pivot_can_be_dragged_and_things_turn_and_scale_around_it() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::R);
    push(&mut w, "Outline it");
    drag_stage(&mut w, (760.0, 340.0), (1160.0, 740.0), Modifiers::NONE);
    plain(&mut w, Key::V);
    click_stage(&mut w, 900.0, 500.0);
    plain(&mut w, Key::F8);
    let motion = |w: &Window| w.state().project().main.layers[0].items[0].motion().unwrap().clone();
    let middle = motion(&w).pivot;
    // Close to the corner, it snaps to it.
    drag_stage(&mut w, (960.0, 540.0), (764.0, 734.0), Modifiers::NONE);
    assert_eq!(w.state().editor.can_undo(), Some("Move Pivot"));
    let corner = motion(&w).pivot;
    assert!((corner - middle).distance(geom::Vec2::new(-200.0, 200.0)) < 0.5, "{corner:?} from {middle:?}");
    assert!(near(seen(&w, 0)[0], (960, 540)), "moving the pivot moved the scene");
    picture(&mut w, "pivot");
    // A quarter turn goes around that corner.
    let top = on_stage(&w, 960.0, 340.0) - eframe::egui::vec2(0.0, 22.0);
    let c = on_stage(&w, 760.0, 740.0);
    let to = c + (top - c).rot90();
    drag(&mut w, top, to, Modifiers::SHIFT);
    let at = seen(&w, 0)[0];
    assert!(near(at, (560, 540)), "{at:?}");
    key(&mut w, CMD, Key::Z);
    // So does scaling with Alt.
    drag_stage(&mut w, (1160.0, 340.0), (1260.0, 240.0), Modifiers::ALT);
    assert!(near(seen(&w, 0)[0], (1010, 490)), "{:?}", seen(&w, 0));
    key(&mut w, CMD, Key::Z);
    push(&mut w, "Center Pivot");
    assert!(motion(&w).pivot.distance(middle) < 0.5);
    assert!(w.query_by_label("Center Pivot").is_none());
}

#[test]
fn shapes_have_a_pivot_while_they_are_selected() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::R);
    push(&mut w, "Outline it");
    drag_stage(&mut w, (760.0, 340.0), (1160.0, 740.0), Modifiers::NONE);
    plain(&mut w, Key::V);
    click_stage(&mut w, 940.0, 520.0);
    let project = w.state().project().clone();
    drag_stage(&mut w, (960.0, 540.0), (1100.0, 540.0), Modifiers::NONE);
    assert_eq!(*w.state().project(), project, "a pivot of shapes isn't kept in the project");
    let half = |w: &mut Window| {
        let top = on_stage(w, 960.0, 340.0) - eframe::egui::vec2(0.0, 22.0);
        let c = on_stage(w, 1100.0, 540.0);
        drag(w, top, c + (c - top), Modifiers::SHIFT);
    };
    half(&mut w);
    assert!(near(seen(&w, 0)[0], (1240, 540)), "{:?}", seen(&w, 0));
    // It stays where it was put when they've moved, and goes along with them when they're dragged.
    let f = w.state().picked.as_ref().unwrap();
    let pivot = f.by.apply(f.pivot.unwrap());
    assert!(pivot.distance(geom::Vec2::new(1100.0, 540.0)) < 1.0, "{pivot:?}");
}
