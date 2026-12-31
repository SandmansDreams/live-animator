//! Guide layers, the list of scenes, names, the timeline's right-click menu, and what a new frame
//! rate does.

mod kit;

use eframe::egui::{Event, Key, Modifiers, Pos2, vec2};
use egui_kittest::kittest::Queryable;
use engine::{Command, Id, Media, MediaKind, Onto, Rate, Tick};
use kit::*;

fn type_in(w: &mut Window, text: &str) {
    key(w, Modifiers::COMMAND, Key::A);
    w.event(Event::Text(text.into()));
    w.run_steps(2);
    plain(w, Key::Enter);
}
fn names(w: &Window) -> Vec<(String, bool)> {
    w.state().timeline().layers.iter().map(|l| (l.name.clone(), l.guide)).collect()
}
fn track(w: &Window, layer: usize, frame: i64) -> Pos2 {
    let name = w.state().timeline().layers[layer].name.clone();
    Pos2::new(find(w, "Ruler").left() + (frame as f32 + 0.5) * FRAME, find(w, &name).center().y)
}
/// Three cels in a row, as a frame group.
fn group(w: &mut Window) -> Id {
    let layer = w.state().timeline().layers[0].id;
    for frame in 0..3 {
        w.state_mut().run(&Command::NewCel { layer, frame: frame * 4, hold: 4, copy: false });
    }
    let all = w.state().timeline().layers[0].items.iter().map(|i| i.id).collect();
    w.state_mut().run(&Command::Group(all));
    w.run_steps(2);
    w.state().timeline().layers[0].items[0].id
}

#[test]
fn right_clicking_the_empty_timeline_makes_layers_there() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, 400.0, 300.0);
    // On the layer, past its art: the new one goes above.
    let at = track(&w, 0, 20);
    right_click(&mut w, at);
    picture(&mut w, "timeline-menu");
    assert_eq!(w.state().frame(), 20, "the playhead didn't come along");
    choose(&mut w, "New Guide Layer");
    assert_eq!(names(&w), [("Guide 1".into(), true), ("Layer 1".into(), false)]);
    assert_eq!(w.state().layer, w.state().timeline().layers[0].id);
    // Under them all, on the track and by the names: the new one goes to the bottom.
    let under = track(&w, 1, 10) + vec2(0.0, 40.0);
    right_click(&mut w, under);
    assert!(!offered(&w).iter().any(|(n, _)| n == "New Cel"));
    choose(&mut w, "New Layer");
    assert_eq!(names(&w)[2], ("Layer 2".into(), false));
    let under = find(&w, "Layer 2").center() + vec2(0.0, 34.0);
    right_click(&mut w, under);
    choose(&mut w, "New Layer");
    assert_eq!(names(&w)[3], ("Layer 3".into(), false));
    // A new cel lands where the click was.
    let at = track(&w, 3, 6);
    right_click(&mut w, at);
    choose(&mut w, "New Cel");
    assert_eq!(spans(&w, 3), [(6, 1)]);
}

#[test]
fn guide_layers_show_on_the_stage_and_say_so() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, 400.0, 300.0);
    let before = pixel(&mut w, 450.0, 350.0);
    let name = find(&w, "Layer 1").center();
    right_click(&mut w, name);
    push(&mut w, "Guide Layer");
    assert_eq!(names(&w), [("Layer 1".into(), true)]);
    assert_eq!(pixel(&mut w, 450.0, 350.0), before);
    picture(&mut w, "guide-layer");
    key(&mut w, Modifiers::COMMAND, Key::Z);
    assert!(!names(&w)[0].1);
}

#[test]
fn groups_are_named_on_the_timeline() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let id = group(&mut w);
    w.state_mut().selection = vec![id];
    w.run_steps(2);
    plain(&mut w, Key::F2);
    type_in(&mut w, "Walk");
    assert_eq!(w.state().timeline().layers[0].items[0].name, "Walk");
    picture(&mut w, "named-group");
    // Escape leaves it as it was.
    plain(&mut w, Key::F2);
    w.event(Event::Text("No".into()));
    w.run_steps(2);
    plain(&mut w, Key::Escape);
    assert_eq!(w.state().timeline().layers[0].items[0].name, "Walk");
    // With nothing selected, it's the layer.
    w.state_mut().selection.clear();
    plain(&mut w, Key::F2);
    type_in(&mut w, "Ink");
    assert_eq!(names(&w)[0].0, "Ink");
}

#[test]
fn every_scene_is_in_the_panel() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    for n in 0..3 {
        let id = group(&mut w);
        w.state_mut().run(&Command::MakeScene(vec![id]));
        w.state_mut().run(&Command::AddLayer { beside: None, below: false, guide: n == 1 });
    }
    w.run_steps(3);
    let first = w.state().project().scenes[0].clone();
    // Renamed from the panel.
    let row = find(&w, &first.name).center();
    right_click(&mut w, row);
    choose(&mut w, "Rename");
    type_in(&mut w, "Hero");
    assert_eq!(w.state().project().scenes[0].name, "Hero");
    picture(&mut w, "scenes-panel");
    // Opened with a double-click, and left by the row at the top.
    let row = find(&w, "Hero").center();
    for _ in 0..2 {
        button(&mut w, row, true, Modifiers::NONE);
        button(&mut w, row, false, Modifiers::NONE);
    }
    w.run_steps(40);
    assert_eq!(w.state().which(), Some(first.id));
    picture(&mut w, "scenes-panel-open");
    let main = w.get_all_by_label("Main timeline").map(|n| n.rect()).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap().center();
    click(&mut w, main);
    assert_eq!(w.state().which(), None);
    // It can be put away, and that's remembered.
    key(&mut w, Modifiers::SHIFT, Key::F2);
    assert!(w.query_by_label("Scenes").is_none());
    key(&mut w, Modifiers::SHIFT, Key::F2);
    assert!(w.query_by_label("Scenes").is_some());
}

#[test]
fn a_new_frame_rate_asks_what_to_keep() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let (old, new) = (w.state().project().rate, Rate::whole(12).unwrap());
    assert_eq!(old, Rate::whole(24).unwrap());
    // Nothing to ask about in an empty project.
    w.state_mut().ask_rate(new);
    w.run_steps(3);
    assert_eq!(w.state().project().rate, new);
    w.state_mut().ask_rate(old);
    group(&mut w);
    w.state_mut().go_to(8);
    let end = w.state().timeline().end();

    w.state_mut().ask_rate(new);
    w.run_steps(3);
    picture(&mut w, "new-rate");
    push(&mut w, "Change Frame Rate");
    assert_eq!((w.state().timeline().end(), w.state().frame()), (end, 4));
    key(&mut w, Modifiers::COMMAND, Key::Z);

    w.state_mut().go_to(8);
    w.state_mut().ask_rate(new);
    w.run_steps(3);
    push(&mut w, "Keep the frames");
    push(&mut w, "Change Frame Rate");
    assert_eq!((w.state().timeline().end(), w.state().frame()), (Tick(end.0 * 2), 8));
    // One step back undoes it all.
    key(&mut w, Modifiers::COMMAND, Key::Z);
    assert_eq!((w.state().project().rate, w.state().timeline().end()), (old, end));

    w.state_mut().ask_rate(new);
    w.run_steps(3);
    push(&mut w, "Cancel");
    assert_eq!(w.state().project().rate, old);
}

#[test]
fn a_new_frame_rate_warns_about_clips_that_belong_with_drawings() {
    const CHANGE: &str = "Change the speed of video and audio too";
    let warned = |w: &Window| w.query_all_by_label_contains("linked to drawings").next().is_some();
    let dir = folder();
    let mut w = window(&dir, "dark");
    let cel = group(&mut w);
    let layer = w.state().timeline().layers[0].id;
    let media = |kind, name: &str| Media { id: Id::new(), name: name.into(), path: name.into(), kind, len: Tick::from_seconds(1.0), size: (64, 36), rate: None, sounds: usize::from(kind == MediaKind::Audio) };
    let place = |w: &mut Window, m| {
        w.state_mut().run(&Command::PlaceMedia { media: vec![m], layer, at: Tick::ZERO, skip: Tick::ZERO, onto: Onto::NewLayer });
        w.run_steps(2);
        w.state().selection[0]
    };
    // An image has no speed to change.
    place(&mut w, media(MediaKind::Image, "photo.png"));
    let new = Rate::whole(48).unwrap();
    w.state_mut().ask_rate(new);
    w.run_steps(3);
    assert!(w.query_by_label(CHANGE).is_none());
    push(&mut w, "Cancel");

    let sound = place(&mut w, media(MediaKind::Audio, "voice.wav"));
    w.state_mut().ask_rate(new);
    w.run_steps(3);
    push(&mut w, "Keep the frames");
    assert!(w.query_by_label(CHANGE).is_some() && !warned(&w));
    push(&mut w, "Cancel");

    w.state_mut().run(&Command::Link(vec![cel, sound]));
    w.state_mut().ask_rate(new);
    w.run_steps(3);
    assert!(!warned(&w));
    push(&mut w, "Keep the frames");
    assert!(warned(&w));
    picture(&mut w, "new-rate-linked");
    push(&mut w, CHANGE);
    assert!(!warned(&w));
    push(&mut w, "Change Frame Rate");
    // Both twice as fast, so they still start and end together.
    let t = w.state().timeline();
    let ends = |id| t.item(id).map(|(_, i)| i.end().seconds()).unwrap();
    assert_eq!((ends(cel), ends(sound)), (0.25, 0.5));
}
