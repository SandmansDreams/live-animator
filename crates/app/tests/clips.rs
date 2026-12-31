//! Cutting video and sound together with the mouse and keyboard.

mod kit;

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::kittest::Queryable;
use engine::{Command, Item, Kind, Level, Onto, Tick};
use kit::*;
use live_animator::{Edit, To, Tool};

/// Where a frame is on the timeline, on some layer.
fn at(w: &Window, layer: &str, frame: f32) -> Pos2 {
    let name = find(w, layer);
    Pos2::new(find(w, "Ruler").left() + frame * FRAME, name.center().y)
}
fn names(w: &Window) -> Vec<String> {
    w.state().timeline().layers.iter().map(|l| l.name.clone()).collect()
}
fn items(w: &Window, layer: usize) -> Vec<Item> {
    w.state().timeline().layers[layer].items.clone()
}
fn seconds(t: Tick) -> f64 {
    (t.seconds() * 1000.0).round() / 1000.0
}
/// A window with the counting video at the start, on a project at 24 fps.
fn with_video(dir: &tempfile::TempDir) -> Window {
    let mut w = window(dir, "dark");
    w.state_mut().tool = Tool::Select;
    let start = at(&w, "Layer 1", 0.2);
    drop_files(&mut w, start, &[&counting()]);
    push(&mut w, "Convert the Video to 24 fps");
    w
}

#[test]
fn a_dropped_video_plays_at_the_right_moments() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let onto = at(&w, "Layer 1", 12.1);
    drop_files(&mut w, onto, &[&counting()]);
    // The picture went where it was dropped, with its sound linked below it.
    assert_eq!(names(&w), ["Layer 1", "Sound 1"]);
    let (picture, sound) = (items(&w, 0).remove(0), items(&w, 1).remove(0));
    assert_eq!((seconds(picture.start), seconds(picture.len), seconds(sound.start)), (0.5, 3.0, 0.5));
    assert!(picture.link.is_some() && picture.link == sound.link);
    // 30 fps in a 24 fps project, so it asks.
    w.get_by_label("Which frame rate should this use?");
    crate::picture(&mut w, "clips-rates");
    push(&mut w, "Convert the Video to 24 fps");
    for frame in [12, 13, 36, 40, 83] {
        w.state_mut().go_to(frame);
        // The picture halfway through nothing: the one showing when this frame starts.
        expect_number(&mut w, (frame - 12) * 30 / 24);
    }
    // Undone in one step.
    key(&mut w, CMD, Key::Z);
    assert_eq!(names(&w), ["Layer 1"]);
    assert!(items(&w, 0).is_empty());
}

#[test]
fn the_project_can_take_the_videos_frame_rate() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let onto = at(&w, "Layer 1", 0.2);
    drop_files(&mut w, onto, &[&counting()]);
    push(&mut w, "Convert the Project to 30 fps");
    assert_eq!(w.state().project().rate.to_string(), "30");
    for frame in [0, 1, 44, 89] {
        w.state_mut().go_to(frame);
        expect_number(&mut w, frame);
    }
    assert_eq!(spans(&w, 0), [(0, 90)]);
}

#[test]
fn taking_a_videos_frame_rate_asks_what_happens_to_drawings() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    w.state_mut().run(&Command::AddLayer { beside: None, below: false, guide: false });
    let layer = w.state().layer;
    w.state_mut().run(&Command::NewCel { layer, frame: 4, hold: 10, copy: false });
    w.run_steps(2);
    let onto = at(&w, "Layer 1", 0.2);
    drop_files(&mut w, onto, &[&counting()]);
    push(&mut w, "Convert the Project to 30 fps");
    push(&mut w, "Keep the frames");
    push(&mut w, "Change Frame Rate");
    assert_eq!(w.state().project().rate.to_string(), "30");
    let cel = w.state().project().items().find(|i| !i.cels().is_empty()).unwrap().clone();
    let rate = w.state().project().rate;
    assert_eq!((rate.frame_at(cel.start), rate.count(cel.len)), (4, 10));
}

#[test]
fn splitting_trimming_and_moving_linked_clips() {
    let dir = folder();
    let mut w = with_video(&dir);
    // Split at the playhead, picture and sound together.
    w.state_mut().go_to(24);
    plain(&mut w, Key::S);
    assert_eq!((spans(&w, 0), spans(&w, 1)), (vec![(0, 24), (24, 48)], vec![(0, 24), (24, 48)]));
    let (a, b) = (items(&w, 0)[0].link, items(&w, 0)[1].link);
    assert!(a.is_some() && b.is_some() && a != b, "each half has its own link");

    // The first half goes. The second moves to the start, snapping there, and brings its sound.
    w.state_mut().selection = vec![items(&w, 0)[0].id];
    key(&mut w, Modifiers::NONE, Key::Backspace);
    let from = at(&w, "Layer 1", 50.0);
    drag(&mut w, from, from - vec2(24.0 * FRAME - 5.0, 0.0), Modifiers::NONE);
    assert_eq!((spans(&w, 0), spans(&w, 1)), (vec![(0, 48)], vec![(0, 48)]));
    w.state_mut().go_to(0);
    expect_number(&mut w, 30);

    // Trim the end by dragging it, and the start.
    let end = at(&w, "Layer 1", 48.0) - vec2(2.0, 0.0);
    drag(&mut w, end, end - vec2(12.0 * FRAME, 0.0), Modifiers::NONE);
    let start = at(&w, "Layer 1", 0.0) + vec2(2.0, 0.0);
    drag(&mut w, start, start + vec2(12.0 * FRAME, 0.0), Modifiers::NONE);
    assert_eq!((spans(&w, 0), spans(&w, 1)), (vec![(12, 24)], vec![(12, 24)]));
    w.state_mut().go_to(12);
    expect_number(&mut w, 45);
    // It can be pulled back out, but not past the beginning of the file.
    let start = at(&w, "Layer 1", 12.0) + vec2(2.0, 0.0);
    drag(&mut w, start, start - vec2(11.0 * FRAME, 0.0), Modifiers::NONE);
    assert_eq!(spans(&w, 0), [(1, 35)]);
}

#[test]
fn clips_go_between_frames_and_can_be_split_there() {
    let dir = folder();
    let mut w = window(&dir, "light");
    let onto = at(&w, "Layer 1", 2.1);
    drop_files(&mut w, onto, &[&tone(&dir, "Tone.wav", 2.0)]);
    let rate = w.state().project().rate;
    assert_eq!(items(&w, 0)[0].start, rate.frames(2));
    // Command turns off snapping.
    let from = at(&w, "Layer 1", 10.0) - vec2(0.0, 18.0);
    drag(&mut w, from, from + vec2(3.5 * FRAME, 0.0), CMD);
    let start = items(&w, 0)[0].start;
    assert!(!rate.on_grid(start) && (start.seconds() - 5.5 / 24.0).abs() < 0.001, "{start:?}");
    // Without it, the clip goes back onto a frame.
    drag(&mut w, from, from + vec2(1.0 * FRAME, 0.0), Modifiers::NONE);
    assert!(rate.on_grid(items(&w, 0)[0].start));

    plain(&mut w, Key::C);
    assert_eq!(w.state().edit, Edit::Split);
    let place = at(&w, "Layer 1", 20.3);
    button(&mut w, place, true, CMD);
    button(&mut w, place, false, CMD);
    w.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    w.run_steps(40);
    let place = at(&w, "Layer 1", 30.3);
    click(&mut w, place);
    let all = items(&w, 0);
    assert_eq!(all.len(), 3);
    assert!(!rate.on_grid(all[1].start) && (all[1].start.seconds() - 20.3 / 24.0).abs() < 0.001);
    assert_eq!(all[2].start, rate.frames(30));
    assert_eq!(all[1].clip().unwrap().from, all[1].start - all[0].start);
    std::thread::sleep(std::time::Duration::from_millis(200));
    w.run_steps(3);
    crate::picture(&mut w, "clips-light");
    key(&mut w, Modifiers::NONE, Key::Escape);
    assert_eq!(w.state().edit, Edit::Move);
}

#[test]
fn unlinked_clips_go_their_own_way_and_link_again() {
    let dir = folder();
    let mut w = with_video(&dir);
    w.state_mut().selection = vec![items(&w, 0)[0].id];
    key(&mut w, CMD.plus(Modifiers::SHIFT), Key::J);
    let from = at(&w, "Layer 1", 30.0);
    drag(&mut w, from, from + vec2(10.0 * FRAME, 0.0), Modifiers::NONE);
    assert_eq!((spans(&w, 0), spans(&w, 1)), (vec![(10, 72)], vec![(0, 72)]));
    w.state_mut().selection = vec![items(&w, 0)[0].id, items(&w, 1)[0].id];
    key(&mut w, CMD, Key::J);
    drag(&mut w, from, from + vec2(5.0 * FRAME, 0.0), Modifiers::NONE);
    assert_eq!((spans(&w, 0), spans(&w, 1)), (vec![(15, 72)], vec![(5, 72)]));
}

#[test]
fn stretching_changes_the_speed() {
    let dir = folder();
    let mut w = with_video(&dir);
    push(&mut w, "Stretch");
    let end = at(&w, "Layer 1", 72.0) - vec2(2.0, 0.0);
    drag(&mut w, end, end - vec2(36.0 * FRAME, 0.0), Modifiers::NONE);
    assert_eq!((spans(&w, 0), spans(&w, 1)), (vec![(0, 36)], vec![(0, 36)]));
    assert_eq!(items(&w, 1)[0].clip().unwrap().speed, 2.0);
    w.state_mut().go_to(12);
    expect_number(&mut w, 30);
    // Or typed.
    w.state_mut().selection = vec![items(&w, 0)[0].id];
    w.run_steps(2);
    let speed = w.get_all_by_label("Speed").map(|n| n.rect()).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap().center();
    click(&mut w, speed);
    key(&mut w, CMD, Key::A);
    w.input_mut().events.push(Event::Text("50".into()));
    w.step();
    plain(&mut w, Key::Enter);
    assert_eq!(items(&w, 0)[0].clip().unwrap().speed, 0.5);
    assert_eq!((spans(&w, 0), spans(&w, 1)), (vec![(0, 144)], vec![(0, 144)]));
}

#[test]
fn the_volume_line_can_be_dragged_and_bent() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let onto = at(&w, "Layer 1", 0.2);
    drop_files(&mut w, onto, &[&tone(&dir, "Tone.wav", 3.0)]);
    let levels = |w: &Window| items(w, 0)[0].sound().unwrap().levels.clone();
    let clip = find(&w, "Tone.wav on Layer 1, frame 1, 72 long");
    // The waveform goes under the name, and 0 dB is just under halfway up.
    let line = |db: f32| {
        let (top, bottom) = (clip.top() + 14.0, clip.bottom() - 1.0);
        bottom - ((db + 60.0) / 72.0).powi(2) * (bottom - top)
    };
    let from = Pos2::new(clip.left() + 20.0 * FRAME, line(0.0));
    drag(&mut w, from, from + vec2(0.0, line(-20.0) - line(0.0)), Modifiers::NONE);
    assert!(matches!(levels(&w)[..], [Level { at: Tick::ZERO, db }] if (db + 20.0).abs() < 2.0), "{:?}", levels(&w));
    let flat = levels(&w)[0].db;

    // Two points by double-clicking the line, then pull one down for a fade.
    for frame in [30.0, 60.0] {
        let p = Pos2::new(clip.left() + frame * FRAME, line(flat));
        for _ in 0..2 {
            button(&mut w, p, true, Modifiers::NONE);
            button(&mut w, p, false, Modifiers::NONE);
        }
        w.run_steps(40);
    }
    assert_eq!(levels(&w).len(), 2, "{:?}", levels(&w));
    let last = find(&w, "Volume point 2 on Layer 1").center();
    drag(&mut w, last, last + vec2(5.0 * FRAME, 60.0), Modifiers::NONE);
    let l = levels(&w);
    assert!((l[0].db - flat).abs() < 0.01 && l[1].db <= Level::SILENT + 0.1, "{l:?}");
    assert!((l[1].at.seconds() * 24.0 - 65.0).abs() < 0.5, "{l:?}");
    // Give the waveform time to appear, and look at it.
    std::thread::sleep(std::time::Duration::from_millis(200));
    w.run_steps(3);
    crate::picture(&mut w, "clips-volume");

    let first = find(&w, "Volume point 1 on Layer 1").center();
    for pressed in [true, false] {
        w.input_mut().events.push(Event::PointerMoved(first));
        w.input_mut().events.push(Event::PointerButton { pos: first, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        w.step();
    }
    w.run_steps(3);
    push(&mut w, "Delete Volume Point");
    assert_eq!(levels(&w).len(), 1);
}

#[test]
fn files_can_be_dragged_from_the_library() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    w.state_mut().import(vec![tone(&dir, "One.wav", 1.0), tone(&dir, "Two.wav", 1.0)], To::Library);
    finish_importing(&mut w);
    assert_eq!(w.state().project().media.len(), 2);
    assert!(items(&w, 0).is_empty());
    // The list moves when the properties above it change.
    let listed = |w: &Window, name: &str| w.get_all_by_label(name).map(|n| n.rect()).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap().center();
    let (one, to) = (listed(&w, "One.wav"), at(&w, "Layer 1", 24.2));
    drag(&mut w, one, to, Modifiers::NONE);
    assert_eq!(spans(&w, 0), [(24, 24)]);
    // On top of the first half of it: overwrites that part, or with Option moves it along.
    let to = at(&w, "Layer 1", 12.2);
    let two = listed(&w, "Two.wav");
    drag(&mut w, two, to, Modifiers::NONE);
    assert_eq!(spans(&w, 0), [(12, 24), (36, 12)]);
    key(&mut w, CMD, Key::Z);
    let two = listed(&w, "Two.wav");
    drag(&mut w, two, to, Modifiers::ALT);
    assert_eq!(spans(&w, 0), [(12, 24), (48, 24)]);
    // Onto the stage, it goes at the playhead, on a layer of its own if there's no room.
    w.state_mut().go_to(20);
    let stage = find(&w, "Stage").center();
    let one = listed(&w, "One.wav");
    drag(&mut w, one, stage, Modifiers::NONE);
    assert_eq!(names(&w), ["Sound 1", "Layer 1"]);
    assert_eq!(spans(&w, 0), [(20, 24)]);
    // Escape lets go of it.
    let one = listed(&w, "One.wav");
    press(&mut w, one, to, Modifiers::NONE);
    key(&mut w, Modifiers::NONE, Key::Escape);
    button(&mut w, to, false, Modifiers::NONE);
    assert_eq!(names(&w), ["Sound 1", "Layer 1"]);
}

#[test]
fn a_video_dropped_under_the_last_layer_gets_new_ones() {
    let dir = folder();
    let mut w = with_video(&dir);
    let both = ["Layer 1", "Sound 1", "Layer 2", "Sound 2"];
    let below = at(&w, "Sound 1", 75.2) + vec2(0.0, 45.0);
    drop_files(&mut w, below, &[&counting()]);
    assert_eq!(names(&w), both);
    assert_eq!((spans(&w, 2), spans(&w, 3)), (vec![(75, 72)], vec![(75, 72)]));
    assert_eq!(w.state().timeline().layer(w.state().layer).unwrap().name, "Layer 2");
    key(&mut w, CMD, Key::Z);
    assert_eq!(names(&w), both[..2]);
    // From the library it can be seen before letting go, and holds still under the mouse.
    let listed = w.get_all_by_label("counting.mp4").map(|n| n.rect()).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap().center();
    press(&mut w, listed, below, Modifiers::NONE);
    for _ in 0..10 {
        w.step();
        assert_eq!(names(&w), both);
        assert_eq!((spans(&w, 0), spans(&w, 2), spans(&w, 3)), (vec![(0, 72)], vec![(75, 72)], vec![(75, 72)]));
    }
    picture(&mut w, "clips-below");
    // Moving on over the layers shown there changes nothing either.
    for y in 0..12 {
        w.input_mut().events.push(Event::PointerMoved(below + vec2(0.0, 4.0 * y as f32)));
        w.step();
        assert_eq!(names(&w), both);
    }
    button(&mut w, below, false, Modifiers::NONE);
    w.run_steps(20);
    assert_eq!((names(&w).len(), w.state().project().media.len()), (4, 1));
}

#[test]
fn a_video_broken_into_frames_can_be_drawn_on() {
    let dir = folder();
    let mut w = with_video(&dir);
    w.state_mut().selection = vec![items(&w, 0)[0].id];
    key(&mut w, CMD, Key::B);
    let group = items(&w, 0).remove(0);
    let Kind::Group(cels) = &group.kind else { panic!("{:?}", group.kind) };
    assert_eq!(cels.len(), 72);
    w.state_mut().go_to(24);
    expect_number(&mut w, 30);
    draw_square(&mut w, 0.0, 0.0);
    assert!(pixel(&mut w, 960.0, 540.0)[0] > 230, "the square isn't on top");
    expect_number(&mut w, 30);
    w.state_mut().go_to(25);
    expect_number(&mut w, 31);
    let [r, g, _] = pixel(&mut w, 960.0, 540.0);
    assert!(r.abs_diff(242) > 20 || g.abs_diff(100) > 20, "the square is on the next frame too");
}

#[test]
fn a_video_on_the_stage_can_be_selected_moved_and_tweened() {
    let dir = folder();
    let mut w = with_video(&dir);
    w.state_mut().selection.clear();
    w.state_mut().go_to(0);
    // A video filling the stage doesn't move until it's been selected.
    drag_stage(&mut w, (900.0, 500.0), (1100.0, 500.0), Modifiers::NONE);
    let place = |w: &Window, f: i64| items(w, 0)[0].motion().unwrap().place_at(w.state().project().rate.frames(f));
    assert_eq!((w.state().selection.len(), place(&w, 0).at.x), (0, 960.0));
    click_stage(&mut w, 900.0, 500.0);
    assert_eq!(w.state().selection, [items(&w, 0)[0].id]);
    drag_stage(&mut w, (900.0, 500.0), (1100.0, 500.0), Modifiers::NONE);
    assert!((place(&w, 0).at.x - 1160.0).abs() < 1.0);
    // Two keyframes make it move by itself.
    w.state_mut().go_to(0);
    plain(&mut w, Key::K);
    w.state_mut().go_to(24);
    plain(&mut w, Key::K);
    drag_stage(&mut w, (1100.0, 500.0), (700.0, 500.0), Modifiers::NONE);
    assert!((place(&w, 0).at.x - 1160.0).abs() < 1.0 && (place(&w, 24).at.x - 760.0).abs() < 1.0);
    assert!((place(&w, 12).at.x - 960.0).abs() < 60.0);
    crate::picture(&mut w, "clips-tween");
}

#[test]
fn copies_keep_their_sound_and_their_place_between_frames() {
    let dir = folder();
    let mut w = with_video(&dir);
    let rate = w.state().project().rate;
    let id = items(&w, 0)[0].id;
    let half = Tick(rate.frame().0 / 2);
    w.state_mut().run(&Command::MoveItems { items: vec![id], by: half, layers: 0, insert: false });
    w.state_mut().selection = vec![id];
    w.input_mut().events.push(Event::Copy);
    w.run_steps(2);
    w.state_mut().go_to(100);
    let copied = "Artwork from Live Animator".to_owned();
    w.input_mut().events.push(Event::Paste(copied));
    w.run_steps(2);
    for layer in [0, 1] {
        let all = items(&w, layer);
        assert_eq!(all.len(), 2, "layer {layer}");
        assert_eq!(all[1].start, rate.frames(100) + half);
        assert_ne!(all[1].link, all[0].link);
    }
}

#[test]
fn missing_files_say_so_and_can_be_found() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let file = tone(&dir, "Here.wav", 1.0);
    let onto = at(&w, "Layer 1", 0.2);
    drop_files(&mut w, onto, &[&file]);
    let path = dir.path().join("Project.live");
    assert!(w.state_mut().save_to(&path));
    let moved = dir.path().canonicalize().unwrap().join("Moved.wav");
    std::fs::rename(&file, &moved).unwrap();

    w.state_mut().open(&path);
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        w.step();
    }
    w.state_mut().selection = vec![items(&w, 0)[0].id];
    w.run_steps(3);
    assert!(w.get_all_by_label("Find File…").count() > 0);
    crate::picture(&mut w, "clips-missing");
    let id = w.state().project().media[0].id;
    w.state_mut().import(vec![moved.clone()], To::Replace(id));
    finish_importing(&mut w);
    assert_eq!((w.state().project().media[0].id, &w.state().project().media[0].path), (id, &moved));
    w.run_steps(20);
    assert_eq!(w.query_all_by_label("Find File…").count(), 0);
    // Files that can't be used say why, and the rest still come in.
    let bad = dir.path().join("Notes.wav");
    std::fs::write(&bad, "just words").unwrap();
    w.state_mut().import(vec![bad, tone(&dir, "Good.wav", 1.0)], To::Library);
    finish_importing(&mut w);
    assert_eq!(w.state().project().media.len(), 2);
    push(&mut w, "OK");
}

#[test]
fn recordings_land_where_they_were_spoken() {
    let dir = folder();
    let mut w = with_video(&dir);
    w.state_mut().layer = w.state().timeline().layers[0].id;
    let from = Tick::from_seconds(1.0);
    // The microphone was ready a quarter of a second before the playhead moved.
    w.state_mut().place_recording(&tone(&dir, "Recording 1.wav", 2.0), from, Tick::from_seconds(-0.25));
    let voice = items(&w, 0).remove(0);
    assert_eq!(names(&w), ["Sound 2", "Layer 1", "Sound 1"]);
    assert_eq!((voice.start, seconds(voice.len), seconds(voice.clip().unwrap().from)), (from, 1.75, 0.25));
    // A second take goes on the same layer, after the first.
    w.state_mut().place_recording(&tone(&dir, "Recording 2.wav", 1.0), Tick::from_seconds(4.0), Tick::from_seconds(0.02));
    assert_eq!((names(&w).len(), items(&w, 0).len(), seconds(items(&w, 0)[1].start)), (3, 2, 4.02));
}

#[test]
fn onto_and_insert_from_a_file_manager() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let (one, two) = (tone(&dir, "One.wav", 1.0), tone(&dir, "Two.wav", 1.0));
    let start = at(&w, "Layer 1", 0.1);
    // Several files at once go one after another.
    drop_files(&mut w, start, &[&one, &two]);
    assert_eq!(spans(&w, 0), [(0, 24), (24, 24)]);
    let layer = w.state().layer;
    w.state_mut().import(vec![one.clone()], To::Timeline { layer, at: Tick::ZERO, onto: Onto::Insert });
    finish_importing(&mut w);
    assert_eq!(spans(&w, 0), [(0, 24), (24, 24), (48, 24)]);
    // The same file isn't added twice.
    assert_eq!(w.state().project().media.len(), 2);
    // Under the last layer, it gets a layer of its own.
    let below = at(&w, "Layer 1", 0.1) + vec2(0.0, 60.0);
    drop_files(&mut w, below, &[&two]);
    assert_eq!(names(&w).len(), 2);
}

#[test]
fn clips_too_narrow_to_trim_still_move() {
    let dir = folder();
    let mut w = with_video(&dir);
    let whole = items(&w, 0)[0].id;
    w.state_mut().run(&Command::Split { items: vec![whole], at: Tick::from_seconds(1.0) });
    let last = items(&w, 0)[1].id;
    w.state_mut().run(&Command::MoveItems { items: vec![last], by: Tick::from_seconds(3600.0), layers: 0, insert: false });
    // An hour across the window, so each clip is less than a point wide.
    key(&mut w, CMD, Key::Num0);
    crate::picture(&mut w, "clips-hour");
    let before = [items(&w, 0), items(&w, 1)];
    let on = at(&w, "Sound 1", 0.015);
    click(&mut w, on);
    key(&mut w, CMD, Key::A);
    drag(&mut w, on, on + vec2(60.0, 0.0), Modifiers::NONE);
    let by = items(&w, 0)[0].start - before[0][0].start;
    assert!(by > Tick::from_seconds(60.0), "moved by {}", by.seconds());
    for (layer, was) in before.iter().enumerate() {
        let moved: Vec<(Tick, Tick)> = was.iter().map(|i| (i.start + by, i.len)).collect();
        assert_eq!(items(&w, layer).iter().map(|i| (i.start, i.len)).collect::<Vec<_>>(), moved);
    }
}
