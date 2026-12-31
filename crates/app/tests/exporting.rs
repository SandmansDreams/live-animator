//! Exporting and quick previews, from the menus to the finished files.

mod kit;

use eframe::egui::{Key, ViewportEvent, ViewportId};
use egui_kittest::kittest::{NodeT, Queryable};
use engine::Tick;
use kit::*;
use live_animator::Tool;
use std::path::Path;

fn settle(w: &mut Window) {
    // Without a graphics card, getting ready to draw can take ten seconds on its own.
    let began = std::time::Instant::now();
    while began.elapsed() < std::time::Duration::from_secs(120) {
        w.step();
        if !w.state().is_exporting() {
            w.run_steps(3);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the export never finished");
}
/// Presses Export… in the window and says where the file goes.
fn send_to(w: &mut Window, path: &Path) {
    w.get_by_role_and_label(eframe::egui::accesskit::Role::Button, "Export…").click();
    w.run_steps(3);
    assert!(w.state().is_asking(), "it should ask where the file goes");
    let ctx = w.ctx.clone();
    w.state_mut().answer(vec![path.to_owned()], &ctx);
    settle(w);
}
fn message(w: &Window) -> String {
    w.state().message.as_ref().map(|m| m.0.clone()).unwrap_or_default()
}
/// The project's orange square in the middle, from frame 0 for a second.
fn with_square(dir: &tempfile::TempDir) -> Window {
    let mut w = window(dir, "dark");
    draw_square(&mut w, 0.0, 0.0);
    let item = w.state().timeline().layers[0].items[0].id;
    let by = w.state().project().rate.frames(23);
    w.state_mut().run(&engine::Command::ResizeItem { item, edge: engine::Edge::End, by });
    assert_eq!(spans(&w, 0), [(0, 24)]);
    w
}
fn is_orange(p: [u8; 4]) -> bool {
    p[0] > 220 && (80..120).contains(&p[1]) && p[2] < 80
}

#[test]
fn every_format_comes_out_of_the_export_window() {
    let dir = folder();
    let mut w = with_square(&dir);
    let before = w.state().project().clone();
    key(&mut w, CMD, Key::E);
    picture(&mut w, "export-mp4");
    // The right ending is added when it's missing.
    send_to(&mut w, &dir.path().join("Movie"));
    assert_eq!(message(&w), "Exported Movie.mp4.");
    let source = media::open(&dir.path().join("Movie.mp4")).unwrap();
    assert!((source.info().duration.0 - Tick::PER_SECOND).abs() < Tick::PER_SECOND / 50);

    key(&mut w, CMD, Key::E);
    push(&mut w, "PNG picture");
    // Not the one with the frame rates, which is always there.
    let size = |w: &Window| {
        let found = w.get_all_by_role(eframe::egui::accesskit::Role::ComboBox).filter_map(|n| Some((n.accesskit_node().value()?, n.rect().center())));
        found.filter(|(v, _)| v.contains('×')).collect::<Vec<_>>()
    };
    let list = size(&w)[0].1;
    click(&mut w, list);
    choose(&mut w, "960 × 540");
    send_to(&mut w, &dir.path().join("Frame.png"));
    let png = image::open(dir.path().join("Frame.png")).unwrap().to_rgba8();
    assert_eq!((png.width(), png.height()), (960, 540));
    assert!(is_orange(png.get_pixel(480, 270).0) && png.get_pixel(20, 20).0 == [255; 4]);

    // It remembers what was picked last.
    key(&mut w, CMD, Key::E);
    assert_eq!(size(&w)[0].0, "960 × 540");
    push(&mut w, "SWF");
    assert!(w.query_by_label("Turn video into pictures").is_none());
    send_to(&mut w, &dir.path().join("Movie.swf"));
    assert_eq!(&std::fs::read(dir.path().join("Movie.swf")).unwrap()[..3], b"CWS");
    assert_eq!(&before, w.state().project(), "exporting never changes the project");
}

#[test]
fn the_window_says_what_swf_cannot_do() {
    let dir = folder();
    let mut w = window(&dir, "light");
    w.state_mut().tool = Tool::Select;
    let start = find(&w, "Ruler").left_center() + eframe::egui::vec2(3.0, 30.0);
    drop_files(&mut w, start, &[&counting()]);
    push(&mut w, "Convert the Video to 24 fps");
    let item = w.state().timeline().layers[0].items[0].id;
    w.state_mut().run(&engine::Command::AddEffect { on: vec![engine::Target::Item(item)], what: engine::What::Glow });
    key(&mut w, CMD, Key::E);
    push(&mut w, "SWF");
    w.run_steps(3);
    picture(&mut w, "export-swf");
    w.get_by_label_contains("The timing may be a little off in counting.mp4");
    w.get_by_label_contains("These become pictures: glow");
    push(&mut w, "Turn video into pictures");
    assert!(w.query_by_label_contains("The timing may be").is_none());
    push(&mut w, "Cancel");
    assert!(w.query_by_label("Export…").is_none());
}

#[test]
fn hidden_layers_are_a_setting_that_the_window_shares() {
    let dir = folder();
    let mut w = with_square(&dir);
    let layer = w.state().layer;
    w.state_mut().run(&engine::Command::HideLayer { layer, hidden: true });
    for include in [false, true] {
        key(&mut w, CMD, Key::E);
        push(&mut w, "PNG picture");
        if include {
            push(&mut w, "Include hidden layers");
        }
        let path = dir.path().join("a.png");
        send_to(&mut w, &path);
        assert_eq!(is_orange(image::open(&path).unwrap().to_rgba8().get_pixel(960, 540).0), include);
        assert_eq!(w.state().is_on(engine::settings::EXPORT_HIDDEN), include);
    }
}

#[test]
fn an_export_can_be_stopped_and_holds_up_quitting() {
    let dir = folder();
    let mut w = with_square(&dir);
    let item = w.state().timeline().layers[0].items[0].id;
    let by = w.state().project().rate.frames(20_000);
    w.state_mut().run(&engine::Command::ResizeItem { item, edge: engine::Edge::End, by });
    let (path, ctx) = (dir.path().join("Long.mp4"), w.ctx.clone());
    let start = |w: &mut Window| {
        key(w, CMD, Key::E);
        w.get_by_role_and_label(eframe::egui::accesskit::Role::Button, "Export…").click();
        w.run_steps(3);
        w.state_mut().answer(vec![path.clone()], &ctx);
        w.run_steps(3);
        assert!(w.state().is_exporting());
    };
    start(&mut w);
    picture(&mut w, "export-progress");
    // Work can go on in the meantime.
    draw_square(&mut w, 200.0, 0.0);
    assert!(w.state().is_exporting());
    push(&mut w, "Stop");
    assert!(!w.state().is_exporting());
    start(&mut w);
    let close = |w: &mut Window| {
        w.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.push(ViewportEvent::Close);
        w.step();
        w.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.clear();
        w.run_steps(2);
    };
    close(&mut w);
    w.get_by_label("Long.mp4 isn't finished");
    push(&mut w, "Keep Going");
    assert!(w.state().is_exporting());
    close(&mut w);
    push(&mut w, "Stop and Quit");
    assert!(!w.state().is_exporting());
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|f| f.unwrap().file_name()).filter(|n| n.to_string_lossy().contains("Long")).collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_quick_preview_plays_until_something_changes() {
    let dir = folder();
    let mut w = with_square(&dir);
    w.state_mut().go_to(12);
    key(&mut w, CMD, Key::Enter);
    assert!(w.state().is_exporting());
    settle(&mut w);
    assert!(w.state().is_previewing(), "it plays as soon as it's ready");
    // The picture needs decoding first.
    for _ in 0..100 {
        w.step();
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    picture(&mut w, "preview");
    w.get_by_label("Stage");
    let [r, g, b] = pixel(&mut w, 960.0, 540.0);
    assert!(is_orange([r, g, b, 255]), "{:?}", [r, g, b]);
    let previews = || std::fs::read_dir(dir.path().join("previews")).unwrap().count();
    assert_eq!(previews(), 1);
    // Paused, the stage is the real thing again, and so it is when it's played.
    plain(&mut w, Key::Space);
    assert!(!w.state().is_previewing());
    plain(&mut w, Key::Space);
    assert!(w.state().playing.is_some() && !w.state().is_previewing());
    plain(&mut w, Key::Space);
    // The same one is used again.
    key(&mut w, CMD, Key::Enter);
    assert!(!w.state().is_exporting() && w.state().is_previewing());
    plain(&mut w, Key::Space);
    draw_square(&mut w, 200.0, 0.0);
    plain(&mut w, Key::Space);
    assert!(w.state().playing.is_some() && !w.state().is_previewing(), "it's out of date");
    plain(&mut w, Key::Space);
    // Undoing brings back exactly what it shows.
    key(&mut w, CMD, Key::Z);
    key(&mut w, CMD, Key::Enter);
    assert!(!w.state().is_exporting() && w.state().is_previewing());
}

#[test]
fn a_preview_stops_where_the_film_does() {
    let dir = folder();
    let off = (engine::settings::LOOP.to_owned(), engine::settings::Value::Toggle(false));
    engine::settings::save(&live_animator::Folders::inside(dir.path()).settings, &[off].into()).unwrap();
    let mut w = with_square(&dir);
    let end = w.state().project().rate.count(w.state().timeline().end());
    w.state_mut().run(&engine::Command::AddLayer { beside: None, below: false, guide: true });
    let guide = w.state().layer;
    assert!(w.state().timeline().layer(guide).unwrap().guide, "the new layer isn't the current one");
    w.state_mut().run(&engine::Command::NewCel { layer: guide, frame: 0, hold: end + 200, copy: false });
    key(&mut w, CMD, Key::Enter);
    settle(&mut w);
    assert!(w.state().is_previewing());
    let began = std::time::Instant::now();
    while w.state().playing.is_some() {
        assert!(began.elapsed().as_secs() < 20, "it never stopped");
        w.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(w.state().frame(), end - 1);
    // Previewing it again starts from the beginning.
    key(&mut w, CMD, Key::Enter);
    assert!(w.state().is_previewing() && w.state().frame() < end - 1);
}

#[test]
fn a_scene_previews_all_of_itself_where_it_is() {
    let dir = folder();
    let mut w = with_square(&dir);
    plain(&mut w, Key::V);
    click_stage(&mut w, 960.0, 540.0);
    plain(&mut w, Key::F8);
    let item = w.state().timeline().layers[0].items[0].clone();
    // Its own space reaches past the stage, but where it's placed it doesn't.
    let mut place = item.motion().unwrap().place_at(Tick::ZERO);
    place.at = point(400.0, 300.0);
    place.turn = 90.0;
    w.state_mut().run(&engine::Command::SetPlaces { places: vec![(item.id, place)], frame: 0 });
    double_click_stage(&mut w, 400.0, 300.0);
    assert!(w.state().which().is_some());
    key(&mut w, CMD, Key::Enter);
    settle(&mut w);
    assert!(w.state().is_previewing());
    for _ in 0..100 {
        w.step();
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    picture(&mut w, "preview-scene");
    let [r, g, b] = pixel(&mut w, 985.0, 520.0);
    assert!(is_orange([r, g, b, 255]), "{:?}", [r, g, b]);
}
