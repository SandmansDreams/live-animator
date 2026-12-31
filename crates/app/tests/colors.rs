//! Finding everything that has a color, and tying it to a swatch.

mod kit;

use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use engine::{Color, Command, Paint, Shape, Swatch};
use kit::*;
use live_animator::Action;

const GREEN: Color = Color([40, 160, 70, 255]);
const RED: Color = Color([210, 40, 30, 255]);

/// Green, red and green squares on one layer, a green line on the one above, and one more green square
/// on a later frame.
fn drawn(w: &mut Window) {
    let square = |x: f32, color| Shape::fill(geom::Path::rect(x, 400.0, 200.0, 200.0), Paint::Color(color));
    let layer = w.state().layer;
    let app = w.state_mut();
    app.run(&Command::Draw { layer, frame: 0, hold: 1, shapes: vec![square(200.0, GREEN), square(600.0, RED), square(1000.0, GREEN)] });
    app.run(&Command::Draw { layer, frame: 5, hold: 1, shapes: vec![square(200.0, GREEN)] });
    app.run(&Command::AddLayer { beside: None, below: false, guide: false });
    let layer = app.layer;
    let line = Shape::line(geom::Path::line(point(1400.0, 500.0), point(1600.0, 500.0)), Paint::Color(GREEN), 40.0);
    app.run(&Command::Draw { layer, frame: 0, hold: 1, shapes: vec![line] });
    app.go_to(0);
    w.run_steps(2);
    plain(w, Key::V);
}

#[test]
fn everything_with_a_color_is_selected_and_tied_to_a_swatch() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    drawn(&mut w);
    click_stage(&mut w, 300.0, 500.0);
    right_click_stage(&mut w, 300.0, 500.0);
    choose(&mut w, "Select Same Color");
    let picked = |w: &Window| {
        let p = w.state().picked.clone().unwrap();
        (p.shapes.len(), p.others.iter().map(|o| o.shapes.len()).sum::<usize>())
    };
    assert_eq!(picked(&w), (2, 1));
    assert!(w.query_by_label_contains("There is 1 more").is_some());
    picture(&mut w, "same color");

    let swatches = w.state().project().palette.len();
    let ctx = w.ctx.clone();
    w.state_mut().act(Action::TieColor, &ctx);
    w.run_steps(3);
    assert_eq!(w.state().editor.can_undo(), Some("Tie Color to Swatch"));
    assert_eq!(picked(&w), (2, 1), "they should still be selected");
    let new = w.state().project().palette.last().unwrap().clone();
    assert_eq!((w.state().project().palette.len(), new.locked, new.color), (swatches + 1, true, GREEN));
    picture(&mut w, "tied color");
    // The swatch changes all of them, on the other frame too.
    w.state_mut().run(&Command::ChangeSwatch(Swatch { color: Color([20, 60, 220, 255]), ..new }));
    key(&mut w, Modifiers::NONE, Key::Escape);
    let blue = |[r, _, b]: [u8; 3]| b > 180 && r < 80;
    for x in [300.0, 1100.0, 1500.0] {
        assert!(blue(pixel(&mut w, x, 480.0 + 20.0)), "at {x}");
    }
    assert!(!blue(pixel(&mut w, 700.0, 500.0)));
    w.state_mut().go_to(5);
    w.run_steps(3);
    assert!(blue(pixel(&mut w, 300.0, 500.0)));
}

#[test]
fn a_swatch_ties_what_was_painted_with_it_before() {
    let dir = folder();
    let mut w = window(&dir, "light");
    let red = w.state().project().palette.iter().find(|s| s.name == "Red").unwrap().clone();
    push(&mut w, "Red");
    draw_square(&mut w, 0.0, 0.0);
    push(&mut w, "Tie Color to Swatch");
    let project = w.state().project().clone();
    assert!(project.palette.iter().any(|s| s.id == red.id && s.locked));
    assert_eq!(project.drawings().next().unwrap().shapes()[0].paint, Paint::Swatch(red.id));
    assert_eq!(w.state().fill, Paint::Swatch(red.id), "what's drawn next is tied too");
    // There's nothing more to tie, and it says so.
    push(&mut w, "Tie Color to Swatch");
    assert_eq!(*w.state().project(), project);
}
