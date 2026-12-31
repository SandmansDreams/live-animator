//! Effects, crossfades, fades and titles, with the mouse and keyboard.

mod kit;

use eframe::egui::{Event, Key, Modifiers, Pos2, Rect, vec2};
use egui_kittest::kittest::Queryable;
use engine::{Look, Picture, Target, Tick, What, evaluate};
use kit::*;
use live_animator::Tool;

/// A field in the properties panel, by the name next to it.
fn field(w: &Window, name: &str) -> Rect {
    w.get_all_by_label(name).map(|n| n.rect()).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap()
}
/// Types a new number into one.
fn enter(w: &mut Window, name: &str, value: &str) {
    let at = field(w, name).center();
    click(w, at);
    key(w, CMD, Key::A);
    w.input_mut().events.push(Event::Text(value.into()));
    w.step();
    plain(w, Key::Enter);
    w.run_steps(5);
}
fn add(w: &mut Window, effect: &str) {
    scroll_properties(w, 400.0);
    push(w, "Add Effect");
    choose(w, effect);
}
fn now(w: &Window) -> Picture {
    evaluate(w.state().project(), w.state().playhead)
}
fn middle(w: &Window) -> (f32, f32) {
    let p = &now(w).drawings[0];
    let c = p.drawing.bounds().fold(geom::Rect::EMPTY, |a, b| a.union(&b)).transformed(&p.at).center();
    (c.x.round(), c.y.round())
}

#[test]
fn an_effect_can_be_added_changed_animated_and_removed() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, 0.0, 0.0);
    push(&mut w, "Cel on Layer 1, frame 1, 1 long");
    enter(&mut w, "Hold", "48");
    assert_eq!(spans(&w, 0), [(0, 48)]);
    let id = w.state().selection[0];
    add(&mut w, "Blur");
    let effects = |w: &Window| w.state().project().effects(Target::Item(id)).unwrap().to_vec();
    assert_eq!(effects(&w).len(), 1);
    // The square's edge at the right has softened.
    let edge = pixel(&mut w, 1026.0, 540.0);
    assert!(edge[2] < 250 && edge[2] > 60, "{edge:?}");

    scroll_properties(&mut w, 400.0);
    // Keyframes: 0 at the start, 80 on frame 25.
    w.state_mut().go_to(0);
    w.run_steps(3);
    push(&mut w, "Size keyframe");
    enter(&mut w, "Size", "0");
    w.state_mut().go_to(24);
    w.run_steps(3);
    enter(&mut w, "Size", "80");
    let e = effects(&w).remove(0);
    let size = |t: f64| e.get("size", Tick::from_seconds(t));
    assert_eq!((size(0.0), size(0.5), size(1.0), e.marks("size").len()), (0.0, 40.0, 80.0, 2));
    picture(&mut w, "effects-panel");
    push(&mut w, "Size keyframe");
    assert_eq!(effects(&w)[0].marks("size").len(), 1);
    key(&mut w, CMD, Key::Z);

    // Turned off, it's kept but does nothing.
    push(&mut w, "Blur");
    assert!(effects(&w)[0].off && now(&w).groups.is_empty());
    push(&mut w, "Blur");
    assert!(!now(&w).groups.is_empty());
    add(&mut w, "Opacity");
    scroll_properties(&mut w, 400.0);
    push(&mut w, "Opacity options");
    choose(&mut w, "Move Up");
    assert_eq!(effects(&w).iter().map(|e| e.what).collect::<Vec<_>>(), [What::Opacity, What::Blur]);
    push(&mut w, "Blur options");
    choose(&mut w, "Remove");
    assert_eq!(effects(&w).len(), 1);
    for _ in 0..3 {
        key(&mut w, CMD, Key::Z);
    }
    assert_eq!(effects(&w).iter().map(|e| e.what).collect::<Vec<_>>(), [What::Blur]);
}

#[test]
fn effects_go_on_layers_and_on_everything() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, 0.0, 0.0);
    let layer = w.state().layer;
    // With nothing selected, it's the layer's.
    add(&mut w, "Position");
    scroll_properties(&mut w, 120.0);
    enter(&mut w, "Across", "300");
    enter(&mut w, "Size", "200");
    assert_eq!(w.state().project().effects(Target::Layer(layer)).unwrap().len(), 1);
    assert_eq!(middle(&w), (1260.0, 540.0));
    // What's drawn on a layer that has been moved still lands under the pointer.
    plain(&mut w, Key::B);
    stroke(&mut w, &[(500.0, 200.0), (560.0, 200.0)]);
    assert_eq!(pixel(&mut w, 530.0, 200.0), [242, 100, 48]);
    // So does picking and dragging it.
    plain(&mut w, Key::V);
    drag_stage(&mut w, (1260.0, 540.0), (1260.0, 740.0), Modifiers::NONE);
    assert_eq!(pixel(&mut w, 1260.0, 840.0), [242, 100, 48]);
    assert_eq!(pixel(&mut w, 1260.0, 440.0), [255, 255, 255]);

    click_stage(&mut w, 200.0, 900.0);
    push(&mut w, "Everything");
    add(&mut w, "Vignette");
    assert_eq!(w.state().project().effects(Target::Timeline(None)).unwrap().len(), 1);
    let (corner, center) = (pixel(&mut w, 8.0, 8.0), pixel(&mut w, 960.0, 540.0));
    assert!(corner[0] < 140 && center[0] > 250, "{corner:?} {center:?}");
    picture(&mut w, "effects-everything");
}

#[test]
fn a_tween_inside_a_moved_layer_still_follows_the_mouse() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, 0.0, 0.0);
    add(&mut w, "Position");
    scroll_properties(&mut w, 120.0);
    enter(&mut w, "Size", "50");
    enter(&mut w, "Rotation", "90");
    right_click_stage(&mut w, 960.0, 540.0);
    choose(&mut w, "Create Motion Tween");
    drag_stage(&mut w, (960.0, 540.0), (1200.0, 300.0), Modifiers::NONE);
    let (x, y) = middle(&w);
    assert!((x - 1200.0).abs() <= 4.0 && (y - 300.0).abs() <= 4.0, "{x} {y}");
    // Scaled by its corner, the opposite corner stays where it is: it's 60 across, so the far
    // corner starts at 1230, 330.
    drag_stage(&mut w, (1230.0, 330.0), (1290.0, 390.0), Modifiers::NONE);
    let p = &now(&w).drawings[0];
    let r = p.drawing.bounds().fold(geom::Rect::EMPTY, |a, b| a.union(&b)).transformed(&p.at);
    assert!((r.min.x - 1170.0).abs() < 5.0 && (r.max.x - 1290.0).abs() < 5.0, "{r:?}");
}

/// Two seconds of one color, then two of another, on one layer.
fn two_squares(w: &mut Window) {
    draw_square(w, 0.0, 0.0);
    push(w, "Cel on Layer 1, frame 1, 1 long");
    enter(w, "Hold", "48");
    w.state_mut().go_to(48);
    w.state_mut().fill = engine::Paint::Color(engine::Color([30, 90, 220, 255]));
    draw_square(w, 0.0, 0.0);
    push(w, "Cel on Layer 1, frame 49, 1 long");
    enter(w, "Hold", "48");
    assert_eq!(spans(w, 0), [(0, 48), (48, 48)]);
}

#[test]
fn a_crossfade_goes_between_neighbors() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    two_squares(&mut w);
    let first = w.state().timeline().layers[0].items[0].id;
    w.state_mut().selection = vec![first];
    let cel = find(&w, "Cel on Layer 1, frame 1, 48 long");
    right_click(&mut w, cel.center());
    choose(&mut w, "Add Crossfade");
    assert_eq!(w.state().selection, [first]);
    // Halfway, it's an even mix. A solid thing turning into a solid thing stays solid.
    w.state_mut().go_to(48);
    let mixed = pixel(&mut w, 960.0, 540.0);
    assert!((i32::from(mixed[0]) - 136).abs() < 12 && (i32::from(mixed[2]) - 134).abs() < 12, "{mixed:?}");
    assert!(now(&w).groups.iter().any(|g| matches!(g.look, Look::Arrive(_))));
    picture(&mut w, "crossfade");
    push(&mut w, "Cel on Layer 1, frame 49, 48 long");
    enter(&mut w, "Crossfade", "0.5");
    assert_eq!(w.state().timeline().layers[0].items[1].into.unwrap().len, Tick::from_seconds(0.5));
    key(&mut w, CMD, Key::T);
    assert!(w.state().timeline().layers[0].items[1].into.is_none());
    key(&mut w, CMD, Key::Z);
    assert!(w.state().timeline().layers[0].items[1].into.is_some());
}

#[test]
fn a_clips_corner_fades_it() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let sound = tone(&dir, "Tone.wav", 3.0);
    let onto = Pos2::new(find(&w, "Ruler").left() + 3.0, find(&w, "Layer 1").center().y);
    drop_files(&mut w, onto, &[&sound]);
    push(&mut w, "Tone.wav on Layer 1, frame 1, 72 long");
    let grip = find(&w, "Fade in of Tone.wav").center();
    drag(&mut w, grip, grip + vec2(FRAME * 24.0, 4.0), Modifiers::NONE);
    let grip = find(&w, "Fade out of Tone.wav").center();
    drag(&mut w, grip, grip - vec2(FRAME * 12.0, 0.0), Modifiers::NONE);
    let item = w.state().timeline().layers[0].items[0].clone();
    let fade = &item.effects[0];
    let (start, end) = (fade.get("start", Tick::ZERO), fade.get("end", Tick::ZERO));
    assert!(item.effects.len() == 1 && (start - 1.0).abs() < 0.02 && (end - 0.5).abs() < 0.02, "{start} {end}");
    // It wasn't moved or trimmed instead.
    assert_eq!(spans(&w, 0), [(0, 72)]);
    picture(&mut w, "fades");
    key(&mut w, CMD, Key::Z);
    key(&mut w, CMD, Key::Z);
    assert!(w.state().timeline().layers[0].items[0].effects.is_empty());
}

fn words(w: &Window) -> String {
    w.state().timeline().layers.iter().flat_map(|l| &l.items).find_map(|i| i.title()).unwrap().words.text.clone()
}
fn type_text(w: &mut Window, text: &str) {
    for c in text.chars() {
        w.input_mut().events.push(Event::Text(c.to_string()));
        w.step();
    }
    w.run_steps(3);
}

#[test]
fn a_title_is_clicked_into_place_and_typed() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::T);
    assert_eq!(w.state().tool, Tool::Text);
    click_stage(&mut w, 960.0, 400.0);
    // The text is ready to be typed over.
    type_text(&mut w, "Live Animator");
    assert_eq!(words(&w), "Live Animator");
    let (x, y) = middle(&w);
    assert!((x - 960.0).abs() < 10.0 && (y - 400.0).abs() < 30.0, "{x} {y}");
    push(&mut w, "Bold");
    enter(&mut w, "Text size", "200");
    // A swatch recolors it.
    let swatch = w.state().project().palette[4].clone();
    scroll_properties(&mut w, 400.0);
    push(&mut w, &swatch.name);
    scroll_properties(&mut w, -400.0);
    let title = w.state().timeline().layers[0].items[0].title().unwrap().clone();
    assert_eq!((title.words.bold, title.words.size, title.words.paint), (true, 200.0, swatch.paint()));
    picture(&mut w, "title");
    // All the typing was one step.
    for _ in 0..4 {
        key(&mut w, CMD, Key::Z);
    }
    assert_eq!(words(&w), "Title");
    for _ in 0..4 {
        key(&mut w, CMD | Modifiers::SHIFT, Key::Z);
    }
    assert_eq!(words(&w), "Live Animator");

    // It moves like anything else, and a double click goes back to the text.
    plain(&mut w, Key::V);
    let (x, y) = middle(&w);
    click_stage(&mut w, 100.0, 1000.0);
    drag_stage(&mut w, (x, y), (x, y + 300.0), Modifiers::NONE);
    assert!((middle(&w).1 - y - 300.0).abs() < 4.0);
    double_click_stage(&mut w, x, y + 300.0);
    type_text(&mut w, "Hi");
    assert_eq!(words(&w), "Hi");
    click_stage(&mut w, 100.0, 1000.0);
    let y = middle(&w).1;
    right_click_stage(&mut w, x, y);
    choose(&mut w, "Create Motion Tween");
    assert_eq!(w.state().timeline().layers[0].items[0].motion().unwrap().keys.len(), 2);
    let at = find(&w, "Title on Layer 1, frame 1, 120 long").center();
    right_click(&mut w, at);
    choose(&mut w, "Break into Shapes");
    assert!(w.state().timeline().layers[0].items[0].title().is_none());
    assert_eq!(now(&w).drawings[0].drawing.shapes().len(), 2, "one shape for each letter");
}

#[test]
fn a_tint_has_a_color_and_an_amount() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, 0.0, 0.0);
    push(&mut w, "Cel on Layer 1, frame 1, 1 long");
    enter(&mut w, "Hold", "48");
    let on = Target::Item(w.state().selection[0]);
    add(&mut w, "Tint");
    let before = pixel(&mut w, 960.0, 540.0);
    scroll_properties(&mut w, 400.0);
    enter(&mut w, "Amount", "100");
    let after = pixel(&mut w, 960.0, 540.0);
    assert!(before != after && after == [255, 128, 0], "{before:?} {after:?}");
    // The color is one row with one keyframe button, for all three of its parts.
    push(&mut w, "Color keyframe");
    let e = w.state().project().effects(on).unwrap()[0].clone();
    assert_eq!(["red", "green", "blue", "amount"].map(|k| e.marks(k).len()), [1, 1, 1, 0]);
    picture(&mut w, "tint");
    // Each can go back to how it started. The color never changed.
    assert!(w.query_by_label("Reset Color").is_none());
    push(&mut w, "Reset Amount");
    w.run_steps(3);
    assert_eq!(w.state().project().effects(on).unwrap()[0].get("amount", Tick::ZERO), 50.0);
    assert!(w.query_by_label("Reset Amount").is_none());
}

#[test]
fn a_layer_can_be_blended_and_drawn_on_like_that() {
    use engine::{Blend, Color, Command};
    let dir = folder();
    let mut w = window(&dir, "dark");
    w.state_mut().run(&Command::SetBackground(Color([200, 200, 100, 255])));
    draw_square(&mut w, 0.0, 0.0);
    let orange = pixel(&mut w, 960.0, 540.0);
    push(&mut w, "Layer");
    w.run_steps(3);
    assert!(w.query_by_label("Reset Blend mode").is_none());
    let list = field(&w, "Blend mode").center();
    click(&mut w, list);
    w.run_steps(4);
    picture(&mut w, "blend-list");
    choose(&mut w, "Multiply");
    w.run_steps(4);
    let layer = w.state().layer;
    assert_eq!(w.state().project().main.layer(layer).unwrap().blend, Blend::Multiply);
    let times = |a: [u8; 3]| [0, 1, 2].map(|n| (f32::from(a[n]) * [200.0, 200.0, 100.0][n] / 255.0).round() as u8);
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
    let now = pixel(&mut w, 960.0, 540.0);
    assert!(near(now, times(orange)), "{now:?}");
    picture(&mut w, "blend-multiply");

    // On a new layer with nothing on it yet, it's blended while the mouse is still down.
    w.state_mut().run(&Command::AddLayer { beside: Some(layer), below: false, guide: false });
    let other = w.state().project().main.layers[0].id;
    w.state_mut().layer = other;
    assert_ne!(other, layer);
    w.state_mut().run(&Command::SetBlend { layer: other, blend: Blend::Multiply });
    plain(&mut w, Key::B);
    let (from, to) = (on_stage(&w, 300.0, 300.0), on_stage(&w, 500.0, 300.0));
    button(&mut w, from, true, Modifiers::NONE);
    w.input_mut().events.push(Event::PointerMoved(to));
    w.run_steps(3);
    let during = pixel(&mut w, 400.0, 300.0);
    button(&mut w, to, false, Modifiers::NONE);
    w.run_steps(5);
    let after = pixel(&mut w, 400.0, 300.0);
    assert!(near(during, times(orange)) && near(after, during), "{during:?} {after:?}");

    push(&mut w, "Reset Blend mode");
    w.run_steps(3);
    assert_eq!(w.state().project().main.layer(other).unwrap().blend, Blend::Normal);
    assert!(near(pixel(&mut w, 400.0, 300.0), orange));
    // It's in the layer's own menu too.
    let name = find(&w, "Layer 1").center();
    right_click(&mut w, name);
    push(&mut w, "Blend Mode");
    w.run_steps(20);
    picture(&mut w, "blend-menu");
    push(&mut w, "Screen");
    assert_eq!(w.state().project().main.layer(layer).unwrap().blend, Blend::Screen);
}

#[test]
fn a_shadow_a_glow_and_a_bevel_from_the_panel() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, 0.0, 0.0);
    push(&mut w, "Cel on Layer 1, frame 1, 1 long");
    let id = w.state().selection[0];
    let looks = |w: &Window| now(w).groups.iter().map(|g| g.look).collect::<Vec<_>>();
    add(&mut w, "Drop Shadow");
    scroll_properties(&mut w, 400.0);
    enter(&mut w, "Distance", "60");
    assert!(matches!(looks(&w)[..], [Look::Shadow { by, .. }] if (by.length() - 60.0).abs() < 0.01), "{:?}", looks(&w));
    picture(&mut w, "drop shadow");
    push(&mut w, "Reset Distance");
    assert!(matches!(looks(&w)[..], [Look::Shadow { by, .. }] if (by.length() - 12.0).abs() < 0.01));
    w.get_by_label("Drop Shadow options").scroll_to_me();
    w.run_steps(5);
    push(&mut w, "Drop Shadow options");
    choose(&mut w, "Remove");
    add(&mut w, "Bevel");
    assert!(w.query_by_label("Light").is_some() && w.query_by_label("Shade").is_some());
    picture(&mut w, "bevel");
    w.get_by_label("Bevel options").scroll_to_me();
    w.run_steps(5);
    push(&mut w, "Bevel options");
    choose(&mut w, "Remove");
    add(&mut w, "Colored Glow");
    picture(&mut w, "colored glow");
    assert_eq!(w.state().project().effects(Target::Item(id)).unwrap().len(), 1);
    // The finished film has no edges.
    w.get_by_label("Everything").scroll_to_me();
    w.run_steps(5);
    push(&mut w, "Everything");
    push(&mut w, "Add Effect");
    assert!(w.query_by_label("Drop Shadow").is_none() && w.query_by_label("Vignette").is_some());
}
