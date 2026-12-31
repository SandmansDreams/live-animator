//! Scenes inside scenes: playing them, stretching them, and onion skin around them. Also what
//! double-clicking the timeline does.

mod kit;

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::kittest::Queryable;
use engine::{Color, Command, Edge, Id, Paint, Place, Shape};
use geom::{Path, Vec2};
use kit::*;
use std::time::{Duration, Instant};

const WHITE: [u8; 3] = [255, 255, 255];

fn square(x: f32, y: f32) -> Shape {
    Shape::fill(Path::rect(x - 40.0, y - 40.0, 80.0, 80.0), Paint::Color(Color([20, 20, 20, 255])))
}
/// A square on each frame of the first layer, further right each time.
fn squares(w: &mut Window, count: i64) -> Vec<Id> {
    let layer = w.state().timeline().layers[0].id;
    for f in 0..count {
        w.state_mut().run(&Command::Draw { layer, frame: f, hold: 1, shapes: vec![square(400.0 + 200.0 * f as f32, 300.0)] });
    }
    w.state().timeline().layers[0].items.iter().map(|i| i.id).collect()
}
/// Turns items into a scene, and shows it for `frames` frames.
fn scene(w: &mut Window, items: Vec<Id>, frames: i64) -> Id {
    let rate = w.state().project().rate;
    w.state_mut().run(&Command::MakeScene(items));
    let (id, len) = w.state().timeline().layers.iter().flat_map(|l| &l.items).filter(|i| i.instance().is_some()).map(|i| (i.id, i.len)).next().unwrap();
    w.state_mut().run(&Command::ResizeItem { item: id, edge: Edge::End, by: rate.frames(frames) - len });
    id
}
fn open(w: &mut Window) {
    let id = w.state().timeline().layers.iter().flat_map(|l| &l.items).find(|i| i.instance().is_some()).unwrap().id;
    w.state_mut().selection = vec![id];
    plain(w, Key::Enter);
}
fn outside(w: &Window) -> Vec<i64> {
    let s = w.state();
    s.inside.iter().map(|i| s.project().rate.frame_at(i.outer_playhead)).collect()
}
/// The middle of a frame, on a layer of the timeline.
fn on_track(w: &Window, layer: usize, frame: i64) -> Pos2 {
    let name = w.state().timeline().layers[layer].name.clone();
    Pos2::new(find(w, "Ruler").left() + (frame as f32 + 0.5) * FRAME, find(w, &name).center().y)
}
fn double_click(w: &mut Window, at: Pos2) {
    for _ in 0..2 {
        button(w, at, true, Modifiers::NONE);
        button(w, at, false, Modifiers::NONE);
    }
    w.run_steps(40);
}

#[test]
fn what_is_around_a_scene_keeps_going_while_it_plays() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let items = squares(&mut w, 3);
    let inner = scene(&mut w, items, 6);
    scene(&mut w, vec![inner], 24);
    // Something moving under it on the main timeline.
    w.state_mut().run(&Command::AddLayer { beside: None, below: false, guide: false });
    let home = |w: &Window| w.state().timeline().layers.iter().position(|l| l.items.is_empty()).unwrap();
    let layer = w.state().timeline().layers[home(&w)].id;
    w.state_mut().run(&Command::Draw { layer, frame: 0, hold: 24, shapes: vec![square(300.0, 900.0)] });
    let mover = w.state().timeline().layer(layer).unwrap().items[0].id;
    w.state_mut().run(&Command::Tween(vec![mover]));
    w.state_mut().run(&Command::SetPlaces { places: vec![(mover, Place::at(Vec2::new(1450.0, 900.0)))], frame: 23 });
    w.state_mut().go_to(8);
    open(&mut w);
    open(&mut w);
    assert_eq!((outside(&w), w.state().frame()), (vec![8, 2], 2));
    // Moving around inside moves everything outside.
    w.state_mut().go_to(0);
    assert_eq!(outside(&w), [6, 0]);
    // The mover is 50 to the right for each frame.
    assert_ne!(pixel(&mut w, 600.0, 900.0), WHITE);
    w.state_mut().go_to(2);
    assert_eq!(outside(&w), [8, 2]);
    assert_eq!(pixel(&mut w, 600.0, 900.0), WHITE);

    // Two times around the inner scene are one of the outer one, and four of those are everything.
    plain(&mut w, Key::Space);
    let began = Instant::now();
    let mut seen = vec![8];
    while began.elapsed() < Duration::from_millis(1600) {
        w.step();
        let now = outside(&w)[0];
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        assert_eq!(outside(&w)[1], now % 6, "the two scenes came apart");
        assert_eq!(w.state().frame(), now % 3);
        std::thread::sleep(Duration::from_millis(4));
    }
    let back = seen.windows(2).filter(|p| p[1] < p[0]).count();
    assert!(back <= 2 && seen.iter().any(|f| *f >= 20) && seen.len() > 12, "the main timeline went {seen:?}");
    plain(&mut w, Key::Space);
    let last = outside(&w);
    // One of these only clears the selection.
    for _ in 0..3 {
        plain(&mut w, Key::Escape);
    }
    assert_eq!((w.state().inside.len(), w.state().frame()), (0, last[0]));
}

#[test]
fn onion_skin_shows_the_frames_around_a_scene() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let items = squares(&mut w, 4);
    scene(&mut w, items, 4);
    w.state_mut().layer = w.state().timeline().layers[0].id;
    w.state_mut().go_to(1);
    assert_eq!((pixel(&mut w, 400.0, 300.0), pixel(&mut w, 800.0, 300.0)), (WHITE, WHITE));
    key(&mut w, Modifiers::SHIFT, Key::O);
    picture(&mut w, "onion-scene");
    let (before, now, after) = (pixel(&mut w, 400.0, 300.0), pixel(&mut w, 600.0, 300.0), pixel(&mut w, 800.0, 300.0));
    assert!(before != WHITE && before[0] > before[1], "the frame before isn't red: {before:?}");
    assert!(after != WHITE && after[1] > after[0], "the frame after isn't green: {after:?}");
    assert_eq!(now, [20, 20, 20]);
    // The same inside it, where they're cels.
    open(&mut w);
    let (before, after) = (pixel(&mut w, 400.0, 300.0), pixel(&mut w, 800.0, 300.0));
    assert!(before[0] > before[1] && after[1] > after[0], "inside: {before:?} {after:?}");
}

#[test]
fn onion_skin_shows_where_a_tween_was() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let layer = w.state().timeline().layers[0].id;
    w.state_mut().run(&Command::Draw { layer, frame: 0, hold: 5, shapes: vec![square(400.0, 300.0)] });
    let id = w.state().timeline().layers[0].items[0].id;
    w.state_mut().run(&Command::Tween(vec![id]));
    w.state_mut().run(&Command::SetPlaces { places: vec![(id, Place::at(Vec2::new(1200.0, 300.0)))], frame: 4 });
    w.state_mut().go_to(2);
    key(&mut w, Modifiers::SHIFT, Key::O);
    // Away from the middle, where the path it moves along is marked.
    let (before, after) = (pixel(&mut w, 600.0, 325.0), pixel(&mut w, 1000.0, 325.0));
    assert!(before[0] > before[1] && after[1] > after[0], "{before:?} {after:?}");
}

#[test]
fn a_scene_can_be_stretched() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let items = squares(&mut w, 4);
    scene(&mut w, items, 4);
    push(&mut w, "Stretch");
    let end = on_track(&w, 0, 3) + vec2(0.5 * FRAME - 2.0, 0.0);
    drag(&mut w, end, end + vec2(4.0 * FRAME, 0.0), Modifiers::NONE);
    assert_eq!(spans(&w, 0), [(0, 8)]);
    assert_eq!(w.state().timeline().layers[0].items[0].instance().unwrap().speed, 0.5);
    w.state_mut().go_to(3);
    assert_eq!(pixel(&mut w, 600.0, 300.0), [20, 20, 20]);
    picture(&mut w, "stretched-scene");
}

#[test]
fn double_clicking_the_timeline_makes_keyframes() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    // On nothing: a new cel.
    let at = on_track(&w, 0, 10);
    double_click(&mut w, at);
    assert_eq!((spans(&w, 0), w.state().frame()), (vec![(10, 1)], 10));
    key(&mut w, CMD, Key::Z);
    // Partway through a drawing: the same drawing again, to change from there on.
    let layer = w.state().timeline().layers[0].id;
    w.state_mut().run(&Command::Draw { layer, frame: 0, hold: 8, shapes: vec![square(400.0, 300.0)] });
    let at = on_track(&w, 0, 5);
    double_click(&mut w, at);
    assert_eq!(spans(&w, 0), [(0, 5), (5, 3)]);
    assert!(w.state().timeline().layers[0].items.iter().all(|i| i.cels()[0].drawing.shapes().len() == 1));
    double_click(&mut w, at);
    assert_eq!(spans(&w, 0), [(0, 5), (5, 3)], "it was a keyframe already");
    // On a tween: a keyframe.
    let id = w.state().timeline().layers[0].items[0].id;
    w.state_mut().run(&Command::Tween(vec![id]));
    let keys = |w: &Window| w.state().timeline().layers[0].items[0].motion().unwrap().keys.iter().map(|k| w.state().project().rate.frame_at(k.at)).collect::<Vec<_>>();
    assert_eq!(keys(&w), [0, 4]);
    let at = on_track(&w, 0, 2);
    double_click(&mut w, at);
    assert_eq!(keys(&w), [0, 2, 4]);
    key(&mut w, CMD, Key::Z);
    assert_eq!(keys(&w), [0, 4]);
    // A scene opens, unless it's moving and this is where its keyframes go.
    let made = scene(&mut w, vec![id], 5);
    w.state_mut().run(&Command::Tween(vec![made]));
    let at = on_track(&w, 0, 2);
    double_click(&mut w, at + vec2(0.0, 7.0));
    assert_eq!((w.state().inside.len(), keys(&w)), (0, vec![0, 2, 4]));
    let at = on_track(&w, 0, 3);
    double_click(&mut w, at - vec2(0.0, 7.0));
    assert_eq!(w.state().inside.len(), 1);
}

/// A pen's side button arrives as a press and a release at once.
#[test]
fn a_right_click_within_one_frame_opens_the_menu() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, 0.0, 0.0);
    let pos = on_stage(&w, 960.0, 540.0);
    w.input_mut().events.push(Event::PointerMoved(pos));
    w.step();
    w.input_mut().events.extend([true, false].map(|pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE }));
    w.run_steps(4);
    let menu = w.query_all_by_label_contains("Delete").count();
    picture(&mut w, "right-click");
    assert!(menu > 0, "there's no menu");
}
