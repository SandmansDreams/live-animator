//! Painting with pixels, with the mouse and the keyboard.

mod kit;

use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use engine::settings::{self, Value};
use engine::{Color, Drawing, Paint};
use kit::*;
use std::sync::Arc;

const WHITE: [u8; 3] = [255, 255, 255];
const RED: [u8; 3] = [210, 40, 30];
const BLUE: [u8; 3] = [30, 70, 210];

fn color(w: &mut Window, [r, g, b]: [u8; 3]) {
    w.state_mut().fill = Paint::Color(Color([r, g, b, 255]));
}
fn set(w: &mut Window, key: &str, value: i64) {
    w.state_mut().set(key, Value::Number(value));
}
/// The pixel brush, hard at the edge and doing just what the hand does.
fn brush(w: &mut Window, size: i64) {
    plain(w, Key::P);
    assert_eq!(w.state().tool, live_animator::Tool::PixelBrush);
    set(w, settings::PIXEL_SIZE, size);
    set(w, settings::PIXEL_SOFT, 0);
    set(w, settings::SMOOTH, 0);
}
fn drawing(w: &Window) -> Arc<Drawing> {
    w.state().project().drawings().next().unwrap().clone()
}
fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3)
}
/// A red box, 600 to 1200 across and 300 to 800 down.
fn outline(w: &mut Window) {
    brush(w, 20);
    color(w, RED);
    for line in [[(600.0, 300.0), (1200.0, 300.0)], [(1200.0, 300.0), (1200.0, 800.0)], [(1200.0, 800.0), (600.0, 800.0)], [(600.0, 800.0), (600.0, 300.0)]] {
        stroke(w, &line);
    }
}

#[test]
fn painting_filling_and_erasing_pixels() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    outline(&mut w);
    assert!(drawing(&w).pixels().is_some() && spans(&w, 0) == [(0, 1)]);
    assert_eq!([(900.0, 300.0), (900.0, 550.0), (600.0, 500.0)].map(|(x, y)| pixel(&mut w, x, y)), [RED, WHITE, RED]);
    plain(&mut w, Key::G);
    color(&mut w, BLUE);
    click_stage(&mut w, 900.0, 550.0);
    assert_eq!([(900.0, 550.0), (300.0, 550.0), (600.0, 500.0)].map(|(x, y)| pixel(&mut w, x, y)), [BLUE, WHITE, RED]);
    plain(&mut w, Key::E);
    set(&mut w, settings::ERASER, 100);
    stroke(&mut w, &[(500.0, 550.0), (1000.0, 550.0)]);
    assert_eq!([(800.0, 550.0), (600.0, 550.0), (1150.0, 550.0)].map(|(x, y)| pixel(&mut w, x, y)), [WHITE, WHITE, BLUE]);
    picture(&mut w, "pixels");
    // The eyedropper picks up what's painted.
    plain(&mut w, Key::I);
    click_stage(&mut w, 900.0, 300.0);
    assert_eq!(w.state().fill, Paint::Color(Color([RED[0], RED[1], RED[2], 255])));
    // One step each: four lines, a fill and an eraser stroke.
    for name in ["Erase", "Fill", "Paint", "Paint", "Paint", "Paint"] {
        assert_eq!(w.state().editor.can_undo(), Some(name));
        key(&mut w, Modifiers::COMMAND, Key::Z);
    }
    assert_eq!(w.state().editor.can_undo(), None);
}

#[test]
fn a_stroke_shows_as_it_is_painted() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    outline(&mut w);
    color(&mut w, BLUE);
    set(&mut w, settings::PIXEL_OPACITY, 50);
    let (from, to) = (on_stage(&w, 700.0, 550.0), on_stage(&w, 1100.0, 550.0));
    press(&mut w, from, to, Modifiers::NONE);
    let live = [(900.0, 550.0), (900.0, 300.0)].map(|(x, y)| pixel(&mut w, x, y));
    assert!(near(live[0], [143, 163, 233]) && live[1] == RED, "{live:?}");
    let before = drawing(&w).id;
    // Esc takes it back.
    plain(&mut w, Key::Escape);
    assert!(pixel(&mut w, 900.0, 550.0) == WHITE && drawing(&w).id == before);
    button(&mut w, to, false, Modifiers::NONE);
    assert_eq!(drawing(&w).id, before);
    stroke(&mut w, &[(700.0, 550.0), (1100.0, 550.0)]);
    assert!(near(pixel(&mut w, 900.0, 550.0), live[0]) && drawing(&w).id != before);
}

#[test]
fn shapes_and_pixels_take_different_brushes_and_it_says_so() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    outline(&mut w);
    let painted = drawing(&w).id;
    plain(&mut w, Key::B);
    stroke(&mut w, &[(700.0, 550.0), (1100.0, 550.0)]);
    assert!(find(&w, "This drawing is made of pixels. Use the Pixel Brush on it, or start a new cel for shapes.").is_positive());
    assert_eq!(drawing(&w).id, painted);
    // A new cel can have shapes, on the same layer.
    plain(&mut w, Key::N);
    stroke(&mut w, &[(700.0, 550.0), (1100.0, 550.0)]);
    assert_eq!(w.state().project().drawings().map(|d| d.shapes().len()).collect::<Vec<_>>(), [0, 1]);
    plain(&mut w, Key::P);
    stroke(&mut w, &[(700.0, 700.0), (1100.0, 700.0)]);
    assert!(find(&w, "This drawing is made of shapes. Use the Brush on it, or start a new cel for pixels.").is_positive());
    // The settings go with the tool, and on pixels the bucket has one more.
    assert!(w.query_all_by_label("Softness").count() > 0 && w.query_all_by_label("Hard pixels").count() > 0);
}

#[test]
fn a_painted_drawing_can_be_selected_and_moved() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    outline(&mut w);
    plain(&mut w, Key::V);
    // There's nothing to click in the middle of it.
    click_stage(&mut w, 900.0, 550.0);
    assert!(w.state().selection.is_empty());
    click_stage(&mut w, 900.0, 300.0);
    assert_eq!(w.state().selection.len(), 1);
    drag_stage(&mut w, (900.0, 300.0), (1000.0, 360.0), Modifiers::NONE);
    assert_eq!([(700.0, 600.0), (1300.0, 600.0), (600.0, 600.0)].map(|(x, y)| pixel(&mut w, x, y)), [RED, RED, WHITE]);
    let at = drawing(&w).pixels().unwrap().place.translation();
    assert!(at.x.fract() == 0.0 && at.y.fract() == 0.0 && (at.x - 100.0).abs() < 2.0, "{at:?}");
    assert_eq!(w.state().editor.can_undo(), Some("Move"));
    picture(&mut w, "pixels-selected");
    // Painting goes on where the pointer is, wherever it's been moved to.
    brush(&mut w, 40);
    color(&mut w, BLUE);
    stroke(&mut w, &[(900.0, 600.0), (1100.0, 600.0)]);
    assert_eq!([(1000.0, 600.0), (700.0, 600.0)].map(|(x, y)| pixel(&mut w, x, y)), [BLUE, RED]);
    // It moves over time like anything else.
    plain(&mut w, Key::V);
    click_stage(&mut w, 1000.0, 600.0);
    plain(&mut w, Key::M);
    assert!(w.state().timeline().layers[0].items[0].tween.is_some());
}

#[test]
fn onion_skin_shows_painted_cels_in_one_color() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    outline(&mut w);
    plain(&mut w, Key::N);
    w.state_mut().set(settings::ONION, Value::Toggle(true));
    let [r, g, b] = pixel(&mut w, 900.0, 300.0);
    assert!(r > 220 && (150..235).contains(&g) && (150..235).contains(&b), "{r} {g} {b}");
    assert_eq!(pixel(&mut w, 900.0, 550.0), WHITE);
}

#[test]
fn painting_inside_a_turned_scene_and_zoomed_in() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    brush(&mut w, 60);
    color(&mut w, RED);
    stroke(&mut w, &[(800.0, 500.0), (1000.0, 500.0)]);
    plain(&mut w, Key::V);
    click_stage(&mut w, 900.0, 500.0);
    plain(&mut w, Key::F8);
    let id = w.state().selection[0];
    let was = w.state().timeline().item(id).unwrap().1.motion().unwrap().keys[0].place;
    let place = engine::Place { turn: 90.0, scale: geom::Vec2::new(2.0, 2.0), ..was };
    w.state_mut().run(&engine::Command::SetPlaces { places: vec![(id, place)], frame: 0 });
    w.run_steps(2);
    plain(&mut w, Key::Enter);
    brush(&mut w, 30);
    color(&mut w, BLUE);
    // These are places in the scene, which is lying on its side.
    stroke(&mut w, &[(900.0, 380.0), (900.0, 620.0)]);
    assert_eq!([(900.0, 400.0), (912.0, 400.0), (920.0, 400.0), (820.0, 500.0)].map(|(x, y)| pixel(&mut w, x, y)), [BLUE, BLUE, WHITE, RED]);
    plain(&mut w, Key::Escape);
    assert!(w.state().inside.is_empty());
    // From outside it's twice as big, and goes across.
    assert_eq!([(700.0, 500.0), (700.0, 525.0), (700.0, 540.0), (900.0, 700.0)].map(|(x, y)| pixel(&mut w, x, y)), [BLUE, BLUE, WHITE, RED]);
}

#[test]
fn hard_pixels_look_like_pixels() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    w.state_mut().run(&engine::Command::SetStage(64, 36));
    w.run_steps(2);
    brush(&mut w, 1);
    w.state_mut().set(settings::PIXEL_CRISP, Value::Toggle(true));
    color(&mut w, [20, 20, 20]);
    stroke(&mut w, &[(10.0, 10.0), (30.0, 24.0), (50.0, 8.0)]);
    let p = drawing(&w);
    assert!(p.pixels().unwrap().crisp);
    picture(&mut w, "pixels-hard");
    // A soft stroke in the same drawing doesn't change how the hard one looks.
    let edge = |w: &mut Window| (0..40).map(|n| pixel(w, 20.5, 12.0 + n as f32 * 0.25)).collect::<Vec<_>>();
    let before = edge(&mut w);
    w.state_mut().set(settings::PIXEL_CRISP, Value::Toggle(false));
    set(&mut w, settings::PIXEL_SOFT, 100);
    set(&mut w, settings::PIXEL_SIZE, 8);
    stroke(&mut w, &[(10.0, 30.0), (50.0, 30.0)]);
    assert!(!drawing(&w).pixels().unwrap().crisp);
    assert!(before.iter().any(|c| *c != WHITE) && edge(&mut w) == before);
    picture(&mut w, "pixels-hard-and-soft");
}
