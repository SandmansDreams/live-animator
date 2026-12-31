//! Mask layers, with the mouse and the keyboard.

mod kit;

use eframe::egui::{Key, Modifiers, vec2};
use engine::Masking::{self, Mask, Masked, None as Plain};
use engine::{Color, Command, Paint};
use kit::*;

const ORANGE: [u8; 3] = [242, 100, 48];
const WHITE: [u8; 3] = [255, 255, 255];

fn layers(w: &Window) -> Vec<(String, Masking)> {
    w.state().timeline().layers.iter().map(|l| (l.name.clone(), l.masking)).collect()
}
fn kinds(w: &Window) -> Vec<Masking> {
    layers(w).into_iter().map(|l| l.1).collect()
}
fn on_layer(w: &mut Window, name: &str, action: &str) {
    let at = find(w, name).center();
    right_click(w, at);
    choose(w, action);
}
fn pick_layer(w: &mut Window, name: &str) {
    let at = find(w, name).center();
    click(w, at);
}
fn rectangle(w: &mut Window, from: (f32, f32), to: (f32, f32), color: [u8; 3]) {
    let [r, g, b] = color;
    w.state_mut().fill = Paint::Color(Color([r, g, b, 255]));
    drag_stage(w, from, to, Modifiers::NONE);
}
/// An orange square, 600 to 1000 across and 300 to 700 down, with a blue mask over its left half and
/// the space beside it.
fn masked(w: &mut Window) {
    plain(w, Key::R);
    push(w, "Outline it");
    rectangle(w, (600.0, 300.0), (1000.0, 700.0), ORANGE);
    on_layer(w, "Layer 1", "New Mask Layer");
    assert_eq!(layers(w), [("Mask 1".into(), Mask), ("Layer 1".into(), Masked)]);
    assert_eq!(w.state().layer, w.state().timeline().layers[0].id, "the mask is ready to be drawn");
    rectangle(w, (400.0, 200.0), (800.0, 800.0), [30, 90, 220]);
}
fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3)
}

#[test]
fn a_mask_can_be_seen_while_its_layer_is_the_current_one() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    masked(&mut w);
    // Half of the mask, over all of the square.
    assert_eq!(pixel(&mut w, 900.0, 500.0), ORANGE);
    assert!(near(pixel(&mut w, 700.0, 500.0), [136, 95, 134]), "{:?}", pixel(&mut w, 700.0, 500.0));
    assert!(near(pixel(&mut w, 500.0, 500.0), [142, 172, 237]), "{:?}", pixel(&mut w, 500.0, 500.0));
    picture(&mut w, "mask-open");
    // On the other layer, it does what it will do in the finished film.
    pick_layer(&mut w, "Layer 1");
    assert_eq!([500.0, 700.0, 900.0].map(|x| pixel(&mut w, x, 500.0)), [WHITE, ORANGE, WHITE]);
    picture(&mut w, "mask-closed");
    // And while playing, whichever layer it is.
    pick_layer(&mut w, "Mask 1");
    assert_ne!(pixel(&mut w, 500.0, 500.0), WHITE);
    plain(&mut w, Key::Space);
    assert!(w.state().playing.is_some());
    assert_eq!([500.0, 700.0, 900.0].map(|x| pixel(&mut w, x, 500.0)), [WHITE, ORANGE, WHITE]);
}

#[test]
fn only_what_shows_can_be_clicked() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    masked(&mut w);
    pick_layer(&mut w, "Layer 1");
    plain(&mut w, Key::V);
    click_stage(&mut w, 900.0, 500.0);
    assert!(w.state().picked.is_none(), "that part of it is hidden");
    click_stage(&mut w, 500.0, 500.0);
    assert!(w.state().picked.is_none(), "the mask can't be seen either");
    click_stage(&mut w, 700.0, 500.0);
    assert!(w.state().picked.is_some());
    // With its layer chosen, the mask is what's on top.
    plain(&mut w, Key::Escape);
    pick_layer(&mut w, "Mask 1");
    click_stage(&mut w, 700.0, 500.0);
    assert_eq!(w.state().picked.as_ref().unwrap().layer, w.state().timeline().layers[0].id);
}

#[test]
fn drawing_on_a_masked_layer_stays_inside_the_mask() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    masked(&mut w);
    pick_layer(&mut w, "Layer 1");
    plain(&mut w, Key::R);
    w.state_mut().fill = Paint::Color(Color([20, 160, 60, 255]));
    let (from, to) = (on_stage(&w, 500.0, 350.0), on_stage(&w, 900.0, 450.0));
    press(&mut w, from, to, Modifiers::NONE);
    // Still holding the button down.
    assert_eq!([450.0, 700.0, 850.0].map(|x| pixel(&mut w, x, 400.0)), [WHITE, [20, 160, 60], WHITE]);
    button(&mut w, to, false, Modifiers::NONE);
    w.run_steps(2);
    assert_eq!([450.0, 700.0, 850.0].map(|x| pixel(&mut w, x, 400.0)), [WHITE, [20, 160, 60], WHITE]);
}

#[test]
fn layers_are_dragged_into_masks_and_out() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    for _ in 0..3 {
        w.state_mut().run(&Command::AddLayer { beside: None, below: false, guide: false });
    }
    w.run_steps(2);
    // 4, 3, 2 and 1 from the top.
    on_layer(&mut w, "Layer 3", "Turn into Mask Layer");
    assert_eq!(kinds(&w), [Plain, Mask, Masked, Plain]);
    on_layer(&mut w, "Layer 1", "Put in Mask Above");
    assert_eq!(kinds(&w), [Plain, Mask, Masked, Masked]);
    // The mask takes them all to the top.
    let (from, top) = (find(&w, "Layer 3").center(), find(&w, "Layer 4").center());
    drag(&mut w, from, top - vec2(0.0, 4.0), Modifiers::NONE);
    assert_eq!(layers(&w).iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["Layer 3", "Layer 2", "Layer 1", "Layer 4"]);
    // Layer 4 goes in between.
    let (from, between) = (find(&w, "Layer 4").center(), find(&w, "Layer 1").center());
    drag(&mut w, from, between, Modifiers::NONE);
    assert_eq!(kinds(&w), [Mask, Masked, Masked, Masked]);
    picture(&mut w, "mask-layers");
    on_layer(&mut w, "Layer 2", "Take out of Mask");
    assert_eq!(layers(&w)[3], ("Layer 2".into(), Plain));
    on_layer(&mut w, "Layer 3", "Turn into Normal Layer");
    assert_eq!(kinds(&w), [Plain; 4]);
    // With nothing over it, there's no mask to put it in.
    let at = find(&w, "Layer 3").center();
    right_click(&mut w, at);
    assert!(!offered(&w).iter().any(|(n, _)| n == "Put in Mask Above"));
}
