//! The parts of the window that explain themselves: icons, hints and the list of shortcuts.
//! Drawing a letter that no font has fails a test by itself, so opening something checks its icons.

mod kit;

use eframe::egui::{Event, Key, os::OperatingSystem, vec2};
use egui_kittest::kittest::Queryable;
use kit::*;

fn says(w: &Window, part: &str) -> bool {
    w.query_all_by(|n| n.label().is_some_and(|l| l.contains(part)) || n.value().is_some_and(|v| v.contains(part))).next().is_some()
}

#[test]
fn every_menu_opens_with_its_icons() {
    for (theme, os) in [("dark", OperatingSystem::Mac), ("light", OperatingSystem::Windows)] {
        let dir = folder();
        let mut w = window(&dir, theme);
        w.ctx.set_os(os);
        for menu in ["File", "Edit", "Tools", "Timeline", "Animate", "Scene", "Playback", "View", "Help"] {
            // The first of that name is in the menu bar.
            let at = w.get_all_by_label(menu).next().unwrap().rect().center();
            click(&mut w, at);
            w.run_steps(3);
            assert!(offered(&w).len() > 1, "{menu} is empty");
            picture(&mut w, &format!("menu-{theme}-{}", menu.to_lowercase()));
            plain(&mut w, Key::Escape);
        }
    }
}

#[test]
fn shortcuts_can_be_looked_up() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    w.ctx.set_os(OperatingSystem::Mac);
    key(&mut w, CMD, Key::Slash);
    w.run_steps(5);
    picture(&mut w, "shortcuts");
    assert!(says(&w, "Duplicate Cel") && says(&w, "L or F5"));
    // It can be typed in right away.
    w.input_mut().events.push(Event::Text("bucket".into()));
    w.run_steps(5);
    picture(&mut w, "shortcuts-found");
    assert!(says(&w, "Bucket") && !says(&w, "Duplicate Cel"));
    push(&mut w, "Done");
    assert!(!says(&w, "Find a shortcut"));
}

#[test]
fn resting_on_a_tool_says_what_it_does() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let at = find(&w, "Bucket").center();
    w.input_mut().events.push(Event::PointerMoved(at));
    w.run_steps(90);
    assert!(says(&w, "Fill a closed area with the fill color."));
    picture(&mut w, "tip");
}

#[test]
fn the_hint_follows_what_is_being_done() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    plain(&mut w, Key::B);
    assert!(says(&w, "Drag on the stage to draw."));
    plain(&mut w, Key::R);
    assert!(says(&w, "Hold Shift for a square."));
    plain(&mut w, Key::C);
    assert!(says(&w, "Click an item on the timeline to split it."));
    plain(&mut w, Key::A);
    assert!(says(&w, "Hold Shift for a square."));
}

#[test]
fn an_empty_stage_says_where_to_begin_until_something_is_drawn() {
    let dir = folder();
    let mut w = window(&dir, "light");
    w.run_steps(3);
    picture(&mut w, "empty");
    let marks = |w: &mut Window| {
        let image = shot(w);
        let (a, b) = (on_stage(w, 600.0, 700.0), on_stage(w, 1320.0, 900.0));
        (a.x as u32..b.x as u32).flat_map(|x| (a.y as u32..b.y as u32).map(move |y| (x, y))).filter(|(x, y)| image.get_pixel(*x, *y).0[..3] != [255; 3]).count()
    };
    assert!(marks(&mut w) > 100, "there's no hint");
    draw_square(&mut w, 0.0, 0.0);
    w.run_steps(3);
    let left = marks(&mut w);
    assert_eq!(left, 0, "the hint is still there");
}

#[test]
fn a_small_window_still_has_every_tool_and_button() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    w.set_size(vec2(900.0, 560.0));
    w.run_steps(5);
    picture(&mut w, "small");
    let stage = find(&w, "Stage");
    assert!(stage.width() > 200.0 && stage.height() > 100.0, "{stage:?}");
    for name in ["Select", "Oval", "Text", "New Cel", "New Layer", "Move Items", "Split Items", "Stretch", "Play", "Loop", "Record"] {
        assert!(find(&w, name).max.x < 900.0, "{name} doesn't fit");
    }
    push(&mut w, "New Layer");
    assert_eq!(w.state().timeline().layers.len(), 2);
}
