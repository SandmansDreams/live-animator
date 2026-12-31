//! Grouping artwork and points on the stage, with the mouse and the keyboard.

mod kit;

use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use engine::{Color, Paint, Shape, art, groups};
use kit::*;
use live_animator::Tool;

const ORANGE: [u8; 3] = [242, 100, 48];
const BLUE: Color = Color([30, 90, 220, 255]);
const BLUE_PIXEL: [u8; 3] = [30, 90, 220];

fn shapes(w: &Window) -> Vec<Shape> {
    let now = w.state().playhead;
    let layer = w.state().timeline().layer(w.state().layer).unwrap().clone();
    layer.item_at(now).and_then(|i| i.drawing_at(now)).map(|d| d.shapes().to_vec()).unwrap_or_default()
}
fn at(w: &Window, x: f32, y: f32) -> Option<Paint> {
    let all = shapes(w);
    art::hit(&all, point(x, y), 0.0).map(|n| all[n].paint.clone())
}
fn has(w: &Window, x: f32, y: f32) -> bool {
    groups::points(&shapes(w)).iter().any(|p| p.distance(point(x, y)) < 1.5)
}
fn picked(w: &Window) -> usize {
    w.state().picked.as_ref().map_or(0, |p| p.shapes.len())
}
/// How many groups are open.
fn open(w: &Window) -> usize {
    w.state().opened.1.len()
}
fn command(w: &mut Window, k: Key) {
    key(w, Modifiers::COMMAND, k);
}
fn ungroup(w: &mut Window) {
    key(w, Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::G);
}
fn rectangle(w: &mut Window, from: (f32, f32), to: (f32, f32), color: Option<Color>) {
    if let Some(c) = color {
        w.state_mut().fill = Paint::Color(c);
    }
    drag_stage(w, from, to, Modifiers::NONE);
}
/// An orange square, 600 to 1000 across and 300 to 700 down, and two blue ones to its right.
fn squares(w: &mut Window) {
    plain(w, Key::R);
    push(w, "Outline it");
    rectangle(w, (600.0, 300.0), (1000.0, 700.0), None);
    rectangle(w, (1200.0, 300.0), (1300.0, 400.0), Some(BLUE));
    rectangle(w, (1200.0, 500.0), (1300.0, 600.0), None);
    plain(w, Key::V);
}
/// The two blue ones as a group, which is left selected.
fn grouped(w: &mut Window) {
    squares(w);
    drag_stage(w, (1150.0, 250.0), (1350.0, 650.0), Modifiers::NONE);
    assert_eq!(picked(w), 2);
    command(w, Key::G);
}

#[test]
fn a_group_moves_as_one_and_leaves_what_it_is_on_alone() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    grouped(&mut w);
    assert_eq!(w.state().editor.can_undo(), Some("Group"));
    assert_eq!(picked(&w), 2);
    // Dropped on the orange one, and then taken off it again another time.
    drag_stage(&mut w, (1250.0, 350.0), (850.0, 400.0), Modifiers::NONE);
    picture(&mut w, "group-on-top");
    plain(&mut w, Key::Escape);
    assert_eq!(picked(&w), 0);
    // One click takes both.
    click_stage(&mut w, 850.0, 400.0);
    assert_eq!(picked(&w), 2);
    drag_stage(&mut w, (850.0, 550.0), (850.0, 950.0), Modifiers::NONE);
    let blue = Some(Paint::Color(BLUE));
    assert_eq!((at(&w, 850.0, 800.0), at(&w, 850.0, 1000.0)), (blue.clone(), blue));
    assert_eq!(pixel(&mut w, 850.0, 400.0), ORANGE, "it left a hole");
    assert_eq!(shapes(&w).len(), 3);
    // Apart again, one can be moved without the other.
    ungroup(&mut w);
    plain(&mut w, Key::Escape);
    click_stage(&mut w, 850.0, 800.0);
    assert_eq!(picked(&w), 1);
}

#[test]
fn double_clicking_a_group_goes_inside_it() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    grouped(&mut w);
    drag_stage(&mut w, (1250.0, 350.0), (850.0, 400.0), Modifiers::NONE);
    double_click_stage(&mut w, 850.0, 400.0);
    assert_eq!((open(&w), picked(&w)), (1, 0));
    // Everything else is faded, and it says where you are.
    assert_eq!(pixel(&mut w, 850.0, 400.0), BLUE_PIXEL);
    let faded = pixel(&mut w, 650.0, 650.0);
    assert!(faded[2] > 150, "{faded:?}");
    picture(&mut w, "inside-a-group");
    assert!(w.query_all_by_label("Group").count() > 0);
    // One of them, by itself.
    click_stage(&mut w, 850.0, 400.0);
    assert_eq!(picked(&w), 1);
    plain(&mut w, Key::Escape);
    // What's drawn here is part of the group.
    plain(&mut w, Key::R);
    rectangle(&mut w, (850.0, 400.0), (950.0, 560.0), None);
    plain(&mut w, Key::V);
    assert_eq!(shapes(&w).iter().filter(|s| !s.groups.is_empty()).count(), 1, "the same color joins");
    // Erasing only touches the group.
    plain(&mut w, Key::E);
    stroke(&mut w, &[(620.0, 400.0), (720.0, 400.0), (980.0, 400.0)]);
    assert_eq!(at(&w, 700.0, 400.0), Some(Paint::Color(Color([242, 100, 48, 255]))));
    plain(&mut w, Key::V);
    // Out again by double-clicking an empty place.
    double_click_stage(&mut w, 300.0, 900.0);
    assert_eq!(open(&w), 0);
    assert_eq!(pixel(&mut w, 650.0, 650.0), ORANGE);
    // Or with Escape, or by clicking something outside.
    double_click_stage(&mut w, 850.0, 540.0);
    assert_eq!(open(&w), 1);
    plain(&mut w, Key::Escape);
    assert_eq!(open(&w), 0);
    double_click_stage(&mut w, 850.0, 540.0);
    click_stage(&mut w, 650.0, 650.0);
    assert_eq!((open(&w), picked(&w)), (0, 1));
}

#[test]
fn drawing_and_erasing_go_under_a_group() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    grouped(&mut w);
    plain(&mut w, Key::B);
    w.state_mut().fill = Paint::Color(Color([20, 160, 60, 255]));
    let green = [20, 160, 60];
    let line = [(1100.0, 350.0), (1180.0, 350.0), (1250.0, 350.0), (1390.0, 350.0), (1400.0, 350.0)];
    // While it's still being drawn too.
    let from = on_stage(&w, line[0].0, line[0].1);
    button(&mut w, from, true, Modifiers::NONE);
    for p in &line[1..] {
        let p = on_stage(&w, p.0, p.1);
        w.input_mut().events.push(eframe::egui::Event::PointerMoved(p));
        w.step();
    }
    assert_eq!((pixel(&mut w, 1250.0, 350.0), pixel(&mut w, 1150.0, 350.0)), (BLUE_PIXEL, green));
    plain(&mut w, Key::Escape);
    let from = on_stage(&w, 1400.0, 350.0);
    button(&mut w, from, false, Modifiers::NONE);
    stroke(&mut w, &line);
    assert_eq!((pixel(&mut w, 1250.0, 350.0), pixel(&mut w, 1150.0, 350.0)), (BLUE_PIXEL, green));
    plain(&mut w, Key::E);
    stroke(&mut w, &line);
    assert_eq!((pixel(&mut w, 1250.0, 350.0), pixel(&mut w, 1150.0, 350.0)), (BLUE_PIXEL, [255, 255, 255]));
    // Nothing but the group: it says why nothing happened.
    let before = shapes(&w);
    stroke(&mut w, &[(1220.0, 550.0), (1280.0, 550.0)]);
    assert_eq!(shapes(&w), before);
    assert!(w.query_by_label_contains("That's in a group").is_some());
}

#[test]
fn copies_of_a_group_are_separate_and_the_menu_offers_grouping() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    squares(&mut w);
    drag_stage(&mut w, (1150.0, 250.0), (1350.0, 650.0), Modifiers::NONE);
    right_click_stage(&mut w, 1250.0, 350.0);
    picture(&mut w, "group-menu");
    choose(&mut w, "Group");
    w.input_mut().events.push(eframe::egui::Event::Copy);
    w.run_steps(3);
    w.input_mut().events.push(eframe::egui::Event::Paste("Artwork from Live Animator".into()));
    w.run_steps(3);
    drag_stage(&mut w, (1250.0, 350.0), (1450.0, 350.0), Modifiers::NONE);
    plain(&mut w, Key::Escape);
    click_stage(&mut w, 1250.0, 350.0);
    assert_eq!(picked(&w), 2);
    right_click_stage(&mut w, 1450.0, 350.0);
    assert_eq!(picked(&w), 2);
    choose(&mut w, "Ungroup");
    assert_eq!(shapes(&w).iter().filter(|s| s.groups.is_empty()).count(), 3);
}

#[test]
fn points_are_grouped_and_dragged_together() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    squares(&mut w);
    plain(&mut w, Key::Q);
    assert_eq!(w.state().tool, Tool::Points);
    // The right side of the orange one, and the nearest corner of a blue one.
    drag_stage(&mut w, (950.0, 250.0), (1050.0, 750.0), Modifiers::NONE);
    let last = on_stage(&w, 1200.0, 300.0);
    press(&mut w, last, last, Modifiers::SHIFT);
    button(&mut w, last, false, Modifiers::SHIFT);
    assert!(w.query_by_label("3 points selected").is_some());
    push(&mut w, "Group Points");
    assert_eq!(w.state().editor.can_undo(), Some("Group Points"));
    picture(&mut w, "grouped-points");
    // From the Select tool, one corner brings the rest along.
    plain(&mut w, Key::V);
    drag_stage(&mut w, (1000.0, 700.0), (1050.0, 760.0), Modifiers::COMMAND);
    for (x, y) in [(1050.0, 760.0), (1050.0, 360.0), (1250.0, 360.0), (600.0, 300.0), (1300.0, 400.0)] {
        assert!(has(&w, x, y), "nothing at {x}, {y}: {:?}", groups::points(&shapes(&w)));
    }
    picture(&mut w, "points-moved");
    // A click on one takes them all, and they come apart again.
    plain(&mut w, Key::Q);
    click_stage(&mut w, 1050.0, 360.0);
    assert!(w.query_by_label("3 points selected").is_some());
    drag_stage(&mut w, (1050.0, 360.0), (1050.0, 260.0), Modifiers::COMMAND);
    assert!(has(&w, 1250.0, 260.0) && has(&w, 1050.0, 660.0));
    // They're still selected where they are now.
    assert!(w.query_by_label("3 points selected").is_some());
    ungroup(&mut w);
    assert_eq!(w.state().editor.can_undo(), Some("Ungroup Points"));
    plain(&mut w, Key::Escape);
    drag_stage(&mut w, (1050.0, 260.0), (1100.0, 200.0), Modifiers::COMMAND);
    assert!(has(&w, 1100.0, 200.0) && has(&w, 1050.0, 660.0) && has(&w, 1250.0, 260.0));
}

#[test]
fn the_points_tool_says_how_to_get_inside_a_group() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    grouped(&mut w);
    plain(&mut w, Key::Q);
    click_stage(&mut w, 1200.0, 300.0);
    assert!(w.query_by_label_contains("Double-click it to get at its points").is_some());
    double_click_stage(&mut w, 1250.0, 350.0);
    assert_eq!(open(&w), 1);
    drag_stage(&mut w, (1200.0, 300.0), (1150.0, 250.0), Modifiers::COMMAND);
    assert!(has(&w, 1150.0, 250.0));
    assert_eq!(shapes(&w).iter().filter(|s| s.groups.is_empty()).count(), 1);
}

#[test]
fn groups_in_groups_open_one_at_a_time_and_undo_closes_what_is_gone() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    grouped(&mut w);
    command(&mut w, Key::A);
    assert_eq!(picked(&w), 3);
    command(&mut w, Key::G);
    assert!(shapes(&w).iter().any(|s| s.groups.len() == 2));
    double_click_stage(&mut w, 1250.0, 350.0);
    assert_eq!(open(&w), 1);
    // In here, the pair is still one thing.
    click_stage(&mut w, 1250.0, 350.0);
    assert_eq!(picked(&w), 2);
    double_click_stage(&mut w, 1250.0, 350.0);
    assert_eq!(open(&w), 2);
    picture(&mut w, "group-in-a-group");
    // The way back is along the top, and this goes one out.
    let crumb = w.query_all_by_label("Group").filter(|n| n.rect().top() < 60.0 && n.rect().left() < 700.0).map(|n| n.rect().center()).min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    click(&mut w, crumb);
    assert_eq!(open(&w), 1);
    double_click_stage(&mut w, 1250.0, 350.0);
    assert_eq!(open(&w), 2);
    command(&mut w, Key::Z);
    w.run_steps(3);
    assert_eq!(open(&w), 0, "the outer group is gone");
    // A new cel starts outside any group.
    double_click_stage(&mut w, 1250.0, 350.0);
    assert_eq!(open(&w), 1);
    plain(&mut w, Key::N);
    w.run_steps(3);
    assert_eq!(open(&w), 0);
    plain(&mut w, Key::R);
    rectangle(&mut w, (300.0, 300.0), (400.0, 400.0), None);
    assert!(shapes(&w).iter().all(|s| s.groups.is_empty()));
}

#[test]
fn a_group_in_a_tweened_drawing_opens_and_takes_its_points_along() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    grouped(&mut w);
    plain(&mut w, Key::Escape);
    plain(&mut w, Key::M);
    w.run_steps(3);
    // Into the drawing, and then into the group.
    double_click_stage(&mut w, 1250.0, 350.0);
    double_click_stage(&mut w, 1250.0, 350.0);
    assert_eq!(open(&w), 1);
    plain(&mut w, Key::Q);
    drag_stage(&mut w, (1180.0, 280.0), (1320.0, 420.0), Modifiers::NONE);
    assert!(w.query_by_label("4 points selected").is_some());
    command(&mut w, Key::G);
    drag_stage(&mut w, (1300.0, 400.0), (1400.0, 400.0), Modifiers::COMMAND);
    assert!(has(&w, 1300.0, 300.0) && has(&w, 1400.0, 300.0) && has(&w, 1400.0, 400.0) && !has(&w, 1200.0, 300.0));
    // One undo puts them all back.
    command(&mut w, Key::Z);
    assert!(has(&w, 1200.0, 300.0) && !has(&w, 1400.0, 400.0));
}
