//! Holding cels for longer: one frame at a time, up to the playhead, and many at once.

mod kit;

use eframe::egui::{Key, Modifiers, vec2};
use kit::*;
use live_animator::Edit;

/// Three cels of a frame each on the first layer.
fn three(w: &mut Window) {
    w.state_mut().go_to(0);
    for _ in 0..3 {
        plain(w, Key::N);
    }
    assert_eq!(spans(w, 0), [(0, 1), (1, 1), (2, 1)]);
}

#[test]
fn l_holds_what_is_under_the_playhead_for_longer() {
    for (held, k) in [(Modifiers::SHIFT, Key::L), (Modifiers::NONE, Key::F5)] {
        let dir = folder();
        let mut w = window(&dir, "dark");
        three(&mut w);
        // Adding a cel selects it, but that isn't what the playhead is on any more.
        w.state_mut().go_to(1);
        key(&mut w, held, k);
        assert_eq!(spans(&w, 0), [(0, 1), (1, 2), (3, 1)]);
        assert_eq!(w.state().frame(), 1);
        key(&mut w, held, k);
        assert_eq!(spans(&w, 0), [(0, 1), (1, 3), (4, 1)]);
        // With nothing there, the last one reaches up to the playhead.
        w.state_mut().go_to(9);
        key(&mut w, held, k);
        assert_eq!(spans(&w, 0), [(0, 1), (1, 3), (4, 6)]);
        key(&mut w, CMD, Key::Z);
        assert_eq!(spans(&w, 0), [(0, 1), (1, 3), (4, 1)]);
    }
}

#[test]
fn selected_cels_are_extended_wherever_the_playhead_is() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    three(&mut w);
    w.state_mut().go_to(2);
    w.run_steps(2);
    let (a, b) = (track(&w, 0, 0), track(&w, 0, 1));
    click(&mut w, a);
    key(&mut w, Modifiers::SHIFT, Key::L);
    assert_eq!(spans(&w, 0), [(0, 2), (2, 1), (3, 1)]);
    key(&mut w, CMD, Key::Z);
    press(&mut w, b, b, Modifiers::SHIFT);
    button(&mut w, b, false, Modifiers::SHIFT);
    w.run_steps(3);
    assert_eq!(w.state().selection.len(), 2);
    key(&mut w, Modifiers::SHIFT, Key::L);
    assert_eq!(spans(&w, 0), [(0, 2), (2, 2), (4, 1)]);
}

#[test]
fn several_layers_can_be_extended_at_once() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    three(&mut w);
    for _ in 0..2 {
        key(&mut w, CMD, Key::L);
        w.state_mut().go_to(0);
        plain(&mut w, Key::N);
    }
    let named = |w: &Window, n: usize| find(w, &w.state().timeline().layers[n].name.clone()).center();
    let (top, bottom) = (named(&w, 0), named(&w, 2));
    click(&mut w, top);
    assert_eq!(w.state().layers().len(), 1);
    press(&mut w, bottom, bottom, Modifiers::SHIFT);
    button(&mut w, bottom, false, Modifiers::SHIFT);
    w.run_steps(3);
    assert_eq!(w.state().layers().len(), 3);
    picture(&mut w, "several-layers");
    w.state_mut().go_to(7);
    key(&mut w, Modifiers::SHIFT, Key::N);
    assert_eq!([0, 1, 2].map(|n| spans(&w, n).last().copied().unwrap()), [(0, 8), (0, 8), (2, 6)]);
    key(&mut w, Modifiers::SHIFT, Key::L);
    assert_eq!([0, 1, 2].map(|n| spans(&w, n).last().copied().unwrap()), [(0, 9), (0, 9), (2, 7)]);
    // Command takes one out, and a plain click goes back to a single layer.
    let middle = named(&w, 1);
    press(&mut w, middle, middle, CMD);
    button(&mut w, middle, false, CMD);
    w.run_steps(3);
    assert_eq!(w.state().layers().len(), 2);
    key(&mut w, Modifiers::SHIFT, Key::L);
    assert_eq!([0, 1, 2].map(|n| spans(&w, n).last().copied().unwrap()), [(0, 10), (0, 9), (2, 8)]);
    click(&mut w, middle);
    assert_eq!(w.state().layers(), [w.state().timeline().layers[1].id]);
}

#[test]
fn stretching_a_selection_changes_every_cel_and_pushes_the_next() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    three(&mut w);
    let ids: Vec<_> = w.state().timeline().layers[0].items.iter().map(|i| i.id).collect();
    w.state_mut().selection = ids[..2].to_vec();
    key(&mut w, Modifiers::SHIFT, Key::T);
    assert_eq!(w.state().edit, Edit::Stretch);
    // By the end of the second one.
    let from = track(&w, 0, 1) + vec2(FRAME / 2.0 - 1.0, 0.0);
    drag(&mut w, from, from + vec2(FRAME * 4.0, 0.0), Modifiers::NONE);
    assert_eq!(spans(&w, 0), [(0, 3), (3, 3), (6, 1)]);
    assert_eq!(w.state().selection, ids[..2]);
    key(&mut w, CMD, Key::Z);
    assert_eq!(spans(&w, 0), [(0, 1), (1, 1), (2, 1)]);
}

#[test]
fn alt_stretches_without_the_tool() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    three(&mut w);
    w.state_mut().selection = w.state().timeline().layers[0].items.iter().map(|i| i.id).collect();
    w.run_steps(2);
    let from = track(&w, 0, 2) + vec2(FRAME / 2.0 - 1.0, 0.0);
    drag(&mut w, from, from + vec2(FRAME * 3.0, 0.0), Modifiers::ALT);
    assert_eq!(spans(&w, 0), [(0, 2), (2, 2), (4, 2)]);
}

#[test]
fn j_takes_frames_away_and_closes_up() {
    for (modifiers, k) in [(Modifiers::NONE, Key::J), (Modifiers::SHIFT, Key::F5)] {
        let dir = folder();
        let mut w = window(&dir, "dark");
        three(&mut w);
        w.state_mut().go_to(1);
        key(&mut w, Modifiers::SHIFT, Key::L);
        assert_eq!(spans(&w, 0), [(0, 1), (1, 2), (3, 1)]);
        key(&mut w, modifiers, k);
        assert_eq!(spans(&w, 0), [(0, 1), (1, 1), (2, 1)]);
        key(&mut w, modifiers, k);
        assert_eq!(spans(&w, 0), [(0, 1), (1, 1)]);
        key(&mut w, CMD, Key::Z);
        assert_eq!(spans(&w, 0), [(0, 1), (1, 1), (2, 1)]);
    }
}

#[test]
fn the_flash_keys_make_cels_too() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    drag_stage(&mut w, (400.0, 400.0), (800.0, 600.0), Modifiers::NONE);
    let empty = |w: &Window| w.state().timeline().layers[0].items.iter().map(|i| i.cels()[0].drawing.is_empty()).collect::<Vec<_>>();
    plain(&mut w, Key::F6);
    plain(&mut w, Key::F7);
    assert_eq!(empty(&w), [false, false, true]);
}

#[test]
fn deleting_everything_in_a_frame_keeps_the_frame() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    drag_stage(&mut w, (400.0, 400.0), (800.0, 600.0), Modifiers::NONE);
    plain(&mut w, Key::D);
    key(&mut w, Modifiers::SHIFT, Key::L);
    let empty = |w: &Window| w.state().timeline().layers[0].items.iter().map(|i| i.cels()[0].drawing.is_empty()).collect::<Vec<_>>();
    assert_eq!((spans(&w, 0), empty(&w)), (vec![(0, 1), (1, 2)], vec![false, false]));
    // By its frame on the timeline, and by the artwork on the stage.
    let first = track(&w, 0, 0);
    click(&mut w, first);
    plain(&mut w, Key::Backspace);
    assert_eq!((spans(&w, 0), empty(&w)), (vec![(0, 1), (1, 2)], vec![true, false]));
    w.state_mut().go_to(1);
    plain(&mut w, Key::V);
    click_stage(&mut w, 600.0, 500.0);
    plain(&mut w, Key::Backspace);
    assert_eq!((spans(&w, 0), empty(&w)), (vec![(0, 1), (1, 2)], vec![true, true]));
    // Again does nothing. Taking the frame itself off is another command.
    let undo = w.state().editor.can_undo().map(str::to_owned);
    click(&mut w, first);
    plain(&mut w, Key::Backspace);
    assert_eq!((spans(&w, 0), w.state().editor.can_undo().map(str::to_owned)), (vec![(0, 1), (1, 2)], undo));
    key(&mut w, Modifiers::SHIFT, Key::Backspace);
    assert_eq!(spans(&w, 0), [(1, 2)]);
}

#[test]
fn stretching_has_its_own_cursor() {
    use eframe::egui::{CursorIcon, Event};
    let dir = folder();
    let mut w = window(&dir, "dark");
    three(&mut w);
    w.state_mut().go_to(2);
    for _ in 0..4 {
        key(&mut w, Modifiers::SHIFT, Key::L);
    }
    let edge = track(&w, 0, 6) + vec2(FRAME / 2.0 - 1.0, 0.0);
    w.input_mut().events.push(Event::PointerMoved(edge));
    w.run_steps(3);
    let cursor = |w: &Window| w.output().platform_output.cursor_icon;
    assert_eq!(cursor(&w), CursorIcon::ResizeHorizontal);
    w.input_mut().events.push(Event::ModifiersChanged(Modifiers::ALT));
    w.run_steps(3);
    assert_eq!(cursor(&w), CursorIcon::None);
    picture(&mut w, "stretch-cursor");
}

#[test]
fn recent_projects_open_from_the_menu() {
    let dir = folder();
    let (one, two) = (dir.path().join("One.live"), dir.path().join("Two.live"));
    {
        let mut w = window(&dir, "dark");
        three(&mut w);
        assert!(w.state_mut().save_to(&one));
        plain(&mut w, Key::N);
        assert!(w.state_mut().save_to(&two));
    }
    // They're still there the next time.
    let mut w = window(&dir, "dark");
    let open = |w: &mut Window| {
        let file = find(w, "File").center();
        click(w, file);
        let recent = find(w, "Open Recent").center();
        click(w, recent);
    };
    open(&mut w);
    let names: Vec<String> = offered(&w).into_iter().map(|(n, _)| n).filter(|n| n.ends_with(".live")).collect();
    assert_eq!(names, ["Two.live", "One.live"]);
    picture(&mut w, "open-recent");
    choose(&mut w, "One.live");
    assert_eq!(spans(&w, 0).len(), 3);
    // One that's gone leaves the list.
    std::fs::remove_file(&two).unwrap();
    open(&mut w);
    choose(&mut w, "Two.live");
    assert_eq!(spans(&w, 0).len(), 3);
    open(&mut w);
    assert!(!offered(&w).iter().any(|(n, _)| n == "Two.live"));
    choose(&mut w, "Clear List");
}
