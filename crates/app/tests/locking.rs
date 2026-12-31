//! Locked layers.

mod kit;

use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use engine::{Color, Command, Id, Paint, Shape};
use kit::*;
use live_animator::Action;

const GREEN: Color = Color([40, 160, 70, 255]);

/// A big green square, and a small one over the middle of it on a layer of its own. The layers of both.
fn drawn(w: &mut Window) -> (Id, Id) {
    let square = |at: f32, side: f32| Shape::fill(geom::Path::rect(at, at - 300.0, side, side), Paint::Color(GREEN));
    let app = w.state_mut();
    let under = app.layer;
    app.run(&Command::Draw { layer: under, frame: 0, hold: 1, shapes: vec![square(500.0, 600.0)] });
    app.run(&Command::AddLayer { beside: None, below: false, guide: false });
    let over = app.layer;
    app.run(&Command::Draw { layer: over, frame: 0, hold: 1, shapes: vec![square(700.0, 200.0)] });
    app.go_to(0);
    w.run_steps(2);
    plain(w, Key::V);
    (under, over)
}

#[test]
fn clicks_go_past_a_locked_layer_to_what_is_under_it() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let (under, over) = drawn(&mut w);
    let picked = |w: &Window| w.state().picked.as_ref().map(|p| (p.layer, p.others.len()));
    click_stage(&mut w, 800.0, 500.0);
    assert_eq!(picked(&w), Some((over, 0)));

    let name = w.state().timeline().layer(over).unwrap().name.clone();
    push(&mut w, &format!("Lock {name}"));
    assert_eq!(w.state().editor.can_undo(), Some("Lock Layer"));
    assert_eq!(picked(&w), None, "it's still selected");
    picture(&mut w, "locked layer");

    // The one underneath can be moved by the same spot.
    let before = w.state().timeline().layer(over).unwrap().clone();
    drag_stage(&mut w, (800.0, 500.0), (900.0, 500.0), Modifiers::NONE);
    assert_eq!(picked(&w), Some((under, 0)));
    assert_eq!(w.state().editor.can_undo(), Some("Move"));

    // A box around both, and the color they share, only find that one too.
    key(&mut w, Modifiers::NONE, Key::Escape);
    drag_stage(&mut w, (300.0, 100.0), (1700.0, 1000.0), Modifiers::NONE);
    assert_eq!(picked(&w), Some((under, 0)));
    let ctx = w.ctx.clone();
    w.state_mut().act(Action::SelectColor, &ctx);
    w.run_steps(2);
    assert_eq!(picked(&w), Some((under, 0)));

    // Drawing on it says why it can't.
    w.state_mut().layer = over;
    plain(&mut w, Key::B);
    let steps = w.state().editor.can_undo();
    stroke(&mut w, &[(200.0, 200.0), (400.0, 300.0)]);
    assert!(w.query_by_label_contains("locked layer").is_some());
    assert_eq!(w.state().editor.can_undo(), steps);
    plain(&mut w, Key::P);
    stroke(&mut w, &[(200.0, 200.0), (400.0, 300.0)]);
    assert_eq!(**w.state().timeline().layer(over).unwrap(), *before);

    push(&mut w, &format!("Unlock {name}"));
    plain(&mut w, Key::V);
    click_stage(&mut w, 800.0, 500.0);
    assert_eq!(picked(&w), Some((over, 0)));
}

#[test]
fn selecting_everything_leaves_locked_layers_out() {
    let dir = folder();
    let mut w = window(&dir, "light");
    let (under, over) = drawn(&mut w);
    w.state_mut().run(&Command::LockLayer { layer: over, locked: true });
    // The timeline was used last.
    let name = w.state().timeline().layer(under).unwrap().name.clone();
    push(&mut w, &format!("Cel on {name}, frame 1, 1 long"));
    let ctx = w.ctx.clone();
    w.state_mut().act(Action::SelectAll, &ctx);
    w.run_steps(2);
    let only = w.state().timeline().layer(under).unwrap().items[0].id;
    assert_eq!(w.state().selection, [only]);
    key(&mut w, Modifiers::NONE, Key::Delete);
    assert!(!w.state().timeline().layer(over).unwrap().items.is_empty());
    assert!(!w.state().can(Action::DeleteLayer) || w.state().layer != over);
    picture(&mut w, "locked light");
}
