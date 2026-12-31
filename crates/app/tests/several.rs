//! Selecting several things on the stage, wherever they are, and moving around the timeline.

mod kit;

use eframe::egui::{Key, Modifiers};
use engine::settings::{self, Value};
use engine::{Color, Command, Paint, Shape};
use kit::*;

const WHITE: [u8; 3] = [255, 255, 255];
const RED: [u8; 3] = [210, 40, 30];
const GREEN: [u8; 3] = [40, 160, 70];
const BLUE: [u8; 3] = [30, 70, 210];

fn paint([r, g, b]: [u8; 3]) -> Paint {
    Paint::Color(Color([r, g, b, 255]))
}
/// A red and a blue square on the bottom layer, a green one on the next, and a scene on top.
/// They're 200 pixels wide, in a row from 200, 600, 1000 and 1400 across.
fn row(w: &mut Window) {
    let square = |x: f32, color| Shape::fill(geom::Path::rect(x, 400.0, 200.0, 200.0), paint(color));
    let bottom = w.state().layer;
    w.state_mut().run(&Command::Draw { layer: bottom, frame: 0, hold: 1, shapes: vec![square(200.0, RED), square(600.0, BLUE)] });
    for (x, color) in [(1000.0, GREEN), (1400.0, BLUE)] {
        w.state_mut().run(&Command::AddLayer { beside: None, below: false, guide: false });
        let layer = w.state().layer;
        w.state_mut().run(&Command::Draw { layer, frame: 0, hold: 1, shapes: vec![square(x, color)] });
    }
    w.run_steps(2);
    plain(w, Key::V);
    click_stage(w, 1500.0, 500.0);
    plain(w, Key::F8);
    click_stage(w, 960.0, 900.0);
    assert!(w.state().selection.is_empty() && w.state().picked.is_none());
}
fn shift(w: &mut Window, x: f32, y: f32) {
    let at = on_stage(w, x, y);
    button(w, at, true, Modifiers::SHIFT);
    button(w, at, false, Modifiers::SHIFT);
    // So the next one isn't a double-click.
    w.run_steps(30);
}
fn looks(w: &mut Window, places: [(f32, f32); 4]) -> [[u8; 3]; 4] {
    places.map(|(x, y)| pixel(w, x, y))
}
/// How many shapes are picked, and how many whole items.
fn count(w: &Window) -> (usize, usize) {
    let s = w.state();
    s.picked.as_ref().map_or((0, s.selection.len()), |p| (p.shapes.len() + p.others.iter().map(|p| p.shapes.len()).sum::<usize>(), p.items.len()))
}

const HERE: [(f32, f32); 4] = [(300.0, 500.0), (700.0, 500.0), (1100.0, 500.0), (1500.0, 500.0)];
const MOVED: [(f32, f32); 4] = [(300.0, 750.0), (700.0, 750.0), (1100.0, 750.0), (1500.0, 750.0)];

#[test]
fn shift_click_selects_things_on_several_layers() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    row(&mut w);
    // In any order: a scene, then shapes on two layers.
    click_stage(&mut w, 1500.0, 500.0);
    shift(&mut w, 1100.0, 500.0);
    assert_eq!(count(&w), (1, 1));
    shift(&mut w, 300.0, 500.0);
    assert_eq!(count(&w), (2, 1));
    picture(&mut w, "several");
    // They move as one step, dragged by any of them. The one that isn't selected stays.
    drag_stage(&mut w, (1100.0, 500.0), (1100.0, 750.0), Modifiers::NONE);
    assert_eq!((looks(&mut w, HERE), looks(&mut w, MOVED)), ([WHITE, BLUE, WHITE, WHITE], [RED, WHITE, GREEN, BLUE]));
    assert_eq!(count(&w), (2, 1));
    // More can be added after that, and taken out.
    shift(&mut w, 700.0, 500.0);
    assert_eq!(count(&w), (3, 1));
    for (x, left) in [(1100.0, (2, 1)), (1500.0, (2, 0)), (300.0, (1, 0))] {
        shift(&mut w, x, 750.0);
        assert_eq!(count(&w), left);
    }
    // Going on dragging starts from where they are now.
    for x in [300.0, 1100.0, 1500.0] {
        shift(&mut w, x, 750.0);
    }
    assert_eq!(count(&w), (3, 1));
    drag_stage(&mut w, (1500.0, 750.0), (1500.0, 500.0), Modifiers::NONE);
    assert_eq!(looks(&mut w, HERE), [RED, WHITE, GREEN, BLUE]);
    assert_eq!(pixel(&mut w, 700.0, 250.0), BLUE);
    for _ in 0..2 {
        assert_eq!(w.state().editor.can_undo(), Some("Move"));
        key(&mut w, Modifiers::COMMAND, Key::Z);
    }
    assert_eq!((looks(&mut w, HERE), w.state().editor.can_undo()), ([RED, BLUE, GREEN, BLUE], Some("Make Scene")));
}

#[test]
fn several_things_can_be_recolored_and_deleted_together() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    row(&mut w);
    click_stage(&mut w, 300.0, 500.0);
    shift(&mut w, 1100.0, 500.0);
    w.state_mut().paint_with(paint(BLUE), false);
    w.run_steps(2);
    assert_eq!((looks(&mut w, HERE), count(&w)), ([BLUE; 4], (2, 0)));
    key(&mut w, Modifiers::COMMAND, Key::Z);
    assert_eq!(looks(&mut w, HERE), [RED, BLUE, GREEN, BLUE]);
    click_stage(&mut w, 300.0, 500.0);
    shift(&mut w, 1100.0, 500.0);
    shift(&mut w, 1500.0, 500.0);
    // What needs one layer says so, and changes nothing.
    plain(&mut w, Key::F8);
    assert_eq!((count(&w), w.state().project().scenes.len()), ((2, 1), 1));
    plain(&mut w, Key::Delete);
    assert_eq!((looks(&mut w, HERE), count(&w)), ([WHITE, BLUE, WHITE, WHITE], (0, 0)));
    key(&mut w, Modifiers::COMMAND, Key::Z);
    assert_eq!(looks(&mut w, HERE), [RED, BLUE, GREEN, BLUE]);
}

#[test]
fn painted_drawings_can_be_selected_along_with_the_rest() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    row(&mut w);
    w.state_mut().run(&Command::AddLayer { beside: None, below: false, guide: false });
    w.run_steps(2);
    plain(&mut w, Key::P);
    w.state_mut().fill = paint(RED);
    w.state_mut().set(settings::PIXEL_SIZE, Value::Number(80));
    w.state_mut().set(settings::PIXEL_SOFT, Value::Number(0));
    stroke(&mut w, &[(300.0, 200.0), (700.0, 200.0)]);
    plain(&mut w, Key::V);
    click_stage(&mut w, 500.0, 200.0);
    shift(&mut w, 1500.0, 500.0);
    shift(&mut w, 1100.0, 500.0);
    assert_eq!(count(&w), (1, 2));
    drag_stage(&mut w, (1500.0, 500.0), (1500.0, 750.0), Modifiers::NONE);
    assert_eq!(looks(&mut w, [(500.0, 200.0), (500.0, 450.0), (1100.0, 750.0), (1500.0, 750.0)]), [WHITE, RED, GREEN, BLUE]);
}

#[test]
fn comma_and_period_go_from_cel_to_cel() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let layer = w.state().layer;
    for frame in [0, 4, 9] {
        w.state_mut().run(&Command::NewCel { layer, frame, hold: 3, copy: false });
    }
    // Another layer's cels don't matter.
    w.state_mut().run(&Command::AddLayer { beside: None, below: false, guide: false });
    let other = w.state().layer;
    w.state_mut().run(&Command::NewCel { layer: other, frame: 2, hold: 1, copy: false });
    w.state_mut().layer = layer;
    w.state_mut().go_to(0);
    let mut go = |held, k| {
        key(&mut w, held, k);
        w.state().frame()
    };
    assert_eq!([Key::Period, Key::Period, Key::Period, Key::Comma, Key::Comma].map(|k| go(Modifiers::NONE, k)), [4, 9, 9, 4, 0]);
    assert_eq!([Key::Period, Key::Period, Key::Comma].map(|k| go(Modifiers::SHIFT, k)), [1, 2, 1]);
}

/// Draws a loop with the mouse held down.
fn lasso(w: &mut Window, points: &[(f32, f32)]) {
    stroke(w, points);
    w.run_steps(30);
}

#[test]
fn a_lasso_selects_what_is_inside_and_cuts_what_crosses_it() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    row(&mut w);
    plain(&mut w, Key::W);
    assert_eq!(w.state().tool, live_animator::Tool::Lasso);
    // Around the red square and the left half of the blue one. The end goes over the beginning, and
    // that part counts as inside too.
    let from = on_stage(&w, 150.0, 350.0);
    let to = on_stage(&w, 700.0, 350.0);
    press(&mut w, from, to, Modifiers::NONE);
    for (x, y) in [(700.0, 650.0), (150.0, 650.0), (150.0, 300.0), (380.0, 560.0)] {
        let at = on_stage(&w, x, y);
        w.input_mut().events.push(eframe::egui::Event::PointerMoved(at));
        w.step();
    }
    picture(&mut w, "lasso");
    let at = on_stage(&w, 380.0, 560.0);
    button(&mut w, at, false, Modifiers::NONE);
    assert_eq!(count(&w), (2, 0));
    picture(&mut w, "lasso-picked");
    // Dragging what's selected moves it, without another tool.
    drag_stage(&mut w, (300.0, 500.0), (300.0, 750.0), Modifiers::NONE);
    let halves = [(240.0, 800.0), (300.0, 728.0), (650.0, 750.0), (650.0, 500.0), (750.0, 500.0), (750.0, 750.0)].map(|(x, y)| pixel(&mut w, x, y));
    assert_eq!(halves, [RED, RED, BLUE, WHITE, BLUE, WHITE]);
    assert_eq!(w.state().tool, live_animator::Tool::Lasso);
    // A click works as with the Select tool, and so does one with Shift.
    click_stage(&mut w, 1100.0, 500.0);
    assert_eq!(count(&w), (1, 0));
    shift(&mut w, 1500.0, 500.0);
    assert_eq!(count(&w), (1, 1));
    click_stage(&mut w, 960.0, 150.0);
    assert_eq!(count(&w), (0, 0));
    // Around a scene, with nothing on the current layer inside.
    lasso(&mut w, &[(1350.0, 350.0), (1650.0, 380.0), (1640.0, 660.0), (1330.0, 640.0), (1340.0, 360.0)]);
    assert_eq!(count(&w), (0, 1));
}
