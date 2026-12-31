//! Drives the whole app with a mouse and keyboard, without a window on screen.

mod kit;

use eframe::egui::{Key, Modifiers, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use engine::recovery::Autosave;
use engine::settings::{self, Value};
use engine::{Command, Id, Kind, Tick, evaluate};
use kit::*;
use live_animator::{Action, App, Folders};
use std::time::{Duration, Instant};

#[test]
fn drawing_undoing_and_redoing() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    draw_square(&mut w, 0.0, 0.0);
    assert_eq!(spans(&w, 0), [(0, 1)]);
    let shown = evaluate(w.state().project(), Tick::ZERO);
    let b = shown.drawings[0].drawing.shapes()[0].path.bounds();
    let middle = ((b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0);
    assert!((middle.0 - 960.0).abs() < 2.0 && (middle.1 - 540.0).abs() < 2.0, "the square landed at {middle:?}");
    // The color really reaches the screen.
    let image = shot(&mut w);
    let at = find(&w, "Stage").center();
    let px = image.get_pixel(at.x as u32, at.y as u32).0;
    assert!(px[0] > 230 && px[1] < 120 && px[2] < 70, "the stage shows {px:?} in the middle of the square");

    key(&mut w, CMD, Key::Z);
    assert_eq!(spans(&w, 0), []);
    let px = shot(&mut w).get_pixel(at.x as u32, at.y as u32).0;
    assert_eq!(&px[..3], &[255, 255, 255], "undo didn't clear the stage");
    key(&mut w, CMD.plus(Modifiers::SHIFT), Key::Z);
    assert_eq!(spans(&w, 0), [(0, 1)]);
}

#[test]
fn cels_can_be_added_moved_resized_and_deleted() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    for _ in 0..4 {
        key(&mut w, Modifiers::NONE, Key::N);
    }
    assert_eq!(spans(&w, 0), [(0, 1), (1, 1), (2, 1), (3, 1)]);
    assert_eq!(w.state().frame(), 3);

    // Move the last one six frames along: one step, undone in one go.
    let last = find(&w, "Cel on Layer 1, frame 4, 1 long");
    drag(&mut w, last.center(), last.center() + vec2(6.0 * FRAME, 0.0), Modifiers::NONE);
    assert_eq!(spans(&w, 0), [(0, 1), (1, 1), (2, 1), (9, 1)]);
    key(&mut w, CMD, Key::Z);
    assert_eq!(spans(&w, 0), [(0, 1), (1, 1), (2, 1), (3, 1)]);

    // Hold it longer by its right edge.
    let last = find(&w, "Cel on Layer 1, frame 4, 1 long");
    let edge = last.right_center() - vec2(1.0, 0.0);
    drag(&mut w, edge, edge + vec2(4.0 * FRAME, 0.0), Modifiers::NONE);
    assert_eq!(spans(&w, 0)[3], (3, 5));

    // Escape puts it back.
    let long = find(&w, "Cel on Layer 1, frame 4, 5 long");
    press(&mut w, long.center(), long.center() + vec2(9.0 * FRAME, 0.0), Modifiers::NONE);
    assert_eq!(spans(&w, 0)[3], (12, 5));
    key(&mut w, Modifiers::NONE, Key::Escape);
    assert_eq!(spans(&w, 0)[3], (3, 5));
    button(&mut w, long.center(), false, Modifiers::NONE);
    assert_eq!(spans(&w, 0)[3], (3, 5));

    // Dropping on another overwrites it. With Option held, it makes room instead.
    let first = find(&w, "Cel on Layer 1, frame 1, 1 long");
    let onto = first.center() + vec2(1.0 * FRAME, 0.0);
    drag(&mut w, first.center(), onto, Modifiers::NONE);
    assert_eq!(spans(&w, 0), [(1, 1), (2, 1), (3, 5)]);
    key(&mut w, CMD, Key::Z);
    drag(&mut w, first.center(), onto, Modifiers::ALT);
    assert_eq!(spans(&w, 0), [(1, 1), (2, 1), (3, 1), (4, 5)]);

    let id: Id = w.state().project().main.layers[0].items[1].id;
    w.state_mut().selection = vec![id];
    key(&mut w, Modifiers::SHIFT, Key::Backspace);
    assert_eq!(spans(&w, 0), [(1, 1), (3, 1), (4, 5)]);
}

#[test]
fn layers_can_be_added_moved_hidden_and_renamed() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    key(&mut w, CMD, Key::L);
    key(&mut w, CMD, Key::L);
    let names = |w: &Window| w.state().project().main.layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&w), ["Layer 3", "Layer 2", "Layer 1"]);
    let (top, bottom) = (find(&w, "Layer 3"), find(&w, "Layer 1"));
    drag(&mut w, top.left_center() + vec2(30.0, 0.0), bottom.left_center() + vec2(30.0, 0.0), Modifiers::NONE);
    assert_eq!(names(&w), ["Layer 2", "Layer 1", "Layer 3"]);
    let eye = find(&w, "Hide Layer 1").center();
    click(&mut w, eye);
    assert!(w.state().project().main.layers[1].hidden);

    // Double-click to rename. Letters must not set off shortcuts while typing.
    let name = find(&w, "Layer 2").left_center() + vec2(30.0, 0.0);
    for _ in 0..2 {
        button(&mut w, name, true, Modifiers::NONE);
        button(&mut w, name, false, Modifiers::NONE);
    }
    w.run_steps(3);
    key(&mut w, CMD, Key::A);
    w.input_mut().events.push(eframe::egui::Event::Text("Fun hand".into()));
    key(&mut w, Modifiers::NONE, Key::N);
    key(&mut w, Modifiers::NONE, Key::Enter);
    assert_eq!(names(&w)[0], "Fun hand");
    assert!(spans(&w, 0).is_empty(), "typing a name made a cel");

    // A cel dragged down lands on the layer below.
    let top = find(&w, "Fun hand").left_center() + vec2(30.0, 0.0);
    click(&mut w, top);
    key(&mut w, Modifiers::NONE, Key::N);
    let cel = find(&w, "Cel on Fun hand, frame 1, 1 long").center();
    drag(&mut w, cel, cel + vec2(0.0, 56.0), Modifiers::NONE);
    assert_eq!((spans(&w, 0).len(), spans(&w, 2).len()), (0, 1));
}

#[test]
fn groups_close_when_zoomed_out_and_cels_do_not() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    for k in 0..12 {
        if k > 0 {
            key(&mut w, Modifiers::NONE, Key::N);
        }
        draw_square(&mut w, -650.0 + 118.0 * k as f32, 0.0);
    }
    key(&mut w, CMD, Key::L);
    let ctx = w.ctx.clone();
    for f in [0, 3, 7] {
        w.state_mut().go_to(f);
        w.state_mut().act(Action::NewCel, &ctx);
    }
    let first: Vec<Id> = w.state().project().main.layers[1].items[..8].iter().map(|i| i.id).collect();
    w.state_mut().selection = first;
    key(&mut w, CMD, Key::G);
    assert_eq!(spans(&w, 1), [(0, 8), (8, 1), (9, 1), (10, 1), (11, 1)]);
    assert!(matches!(&w.state().project().main.layers[1].items[0].kind, Kind::Group(c) if c.len() == 8));
    w.state_mut().go_to(5);
    w.run_steps(3);
    picture(&mut w, "dark-close");
    for _ in 0..3 {
        key(&mut w, CMD, Key::Minus);
    }
    picture(&mut w, "dark-far");
    key(&mut w, CMD.plus(Modifiers::SHIFT), Key::G);
    assert_eq!(spans(&w, 1).len(), 12);

    // The same in light, with the settings open.
    let project = w.state().editor.project().clone();
    let light = folder();
    let mut l = window(&light, "light");
    l.state_mut().editor = engine::Editor::new((*project).clone());
    l.state_mut().layer = project.main.layers[1].id;
    key(&mut l, CMD, Key::Num0);
    picture(&mut l, "light");
    key(&mut l, CMD, Key::Comma);
    picture(&mut l, "light-settings");
}

#[test]
fn scrubbing_and_playing_follow_the_clock() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let layer = w.state().layer;
    w.state_mut().run(&Command::NewCel { layer, frame: 0, hold: 240, copy: false });
    w.run_steps(2);
    let ruler = find(&w, "Ruler").left_center();
    drag(&mut w, ruler + vec2(5.0, 0.0), ruler + vec2(20.0 * FRAME + 5.0, 0.0), Modifiers::NONE);
    assert_eq!(w.state().frame(), 20);

    key(&mut w, Modifiers::NONE, Key::Space);
    let began = Instant::now();
    // Redrawing only now and then mustn't slow time down.
    std::thread::sleep(Duration::from_millis(700));
    // The redraw itself can take a while without a graphics card.
    let should = || 20.0 + began.elapsed().as_secs_f64() * 24.0;
    let first = should();
    w.step();
    let (is, last) = (w.state().frame() as f64, should());
    assert!(is >= first - 2.0 && is <= last + 2.0, "on frame {is}, expected {first:.1} to {last:.1}");
    key(&mut w, Modifiers::NONE, Key::Space);
    assert!(w.state().playing.is_none());
    assert!(w.state().project().rate.on_grid(w.state().playhead));

    key(&mut w, Modifiers::NONE, Key::F);
    assert!(w.state().full_screen);
    picture(&mut w, "full-screen");
    key(&mut w, Modifiers::NONE, Key::Escape);
    assert!(!w.state().full_screen);
}

#[test]
fn work_left_by_a_crash_is_offered_back() {
    let dir = folder();
    let folders = Folders::inside(dir.path());
    let mut first = window(&dir, "dark");
    for _ in 0..3 {
        key(&mut first, Modifiers::NONE, Key::N);
    }
    let lost = first.state().editor.project().clone();
    drop(first); // the app goes away without closing properly
    assert_eq!(engine::recovery::find(&folders.recovery).len(), 1);

    let mut w = window(&dir, "dark");
    w.get_by_label("Live Animator didn't close properly");
    picture(&mut w, "recover");
    let at = find(&w, "Recover").center();
    click(&mut w, at);
    assert_eq!(*w.state().editor.project(), lost);
    assert!(w.state().editor.unsaved(), "recovered work should count as unsaved");
    // Saved for real, it leaves nothing to recover.
    let path = dir.path().join("Rescued.live");
    assert!(w.state_mut().save_to(&path));
    assert!(!w.state().editor.unsaved());
    w.run_steps(3);
    drop(w);
    assert!(engine::recovery::find(&folders.recovery).is_empty());
    assert_eq!(engine::file::open(&path).unwrap(), *lost);
}

/// An app that was only just force quit can still hold its work when the next one starts.
#[test]
fn work_that_turns_up_late_is_offered_too_but_never_over_unsaved_work() {
    let dir = folder();
    let folders = Folders::inside(dir.path());
    let mut lost = window(&dir, "dark");
    key(&mut lost, Modifiers::NONE, Key::N);
    let mut w = window(&dir, "dark");
    assert!(w.query_by_label("Live Animator didn't close properly").is_none(), "the other one is still open");
    drop(lost);
    key(&mut w, Modifiers::NONE, Key::N);
    std::thread::sleep(engine::recovery::QUIET + std::time::Duration::from_secs(3));
    w.run_steps(3);
    assert!(w.query_by_label("Live Animator didn't close properly").is_none(), "recovering would replace what's unsaved");
    assert!(w.state_mut().save_to(&dir.path().join("Mine.live")));
    w.run_steps(3);
    w.get_by_label("Live Animator didn't close properly");
    assert_eq!(engine::recovery::find(&folders.recovery).len(), 1, "only the other one's");
}

#[test]
fn unsaved_work_is_never_closed_without_asking() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    key(&mut w, Modifiers::NONE, Key::N);
    key(&mut w, CMD, Key::N);
    w.get_by_label("Save changes to Untitled?");
    let cancel = find(&w, "Cancel").center();
    click(&mut w, cancel);
    assert_eq!(spans(&w, 0).len(), 1);
    key(&mut w, CMD, Key::N);
    let drop_it = find(&w, "Don't Save").center();
    click(&mut w, drop_it);
    assert_eq!(spans(&w, 0).len(), 0);
}

#[test]
fn autosave_keeps_up_with_the_interface() {
    let dir = folder();
    let auto = Autosave::start(dir.path());
    let mut w = window(&dir, "dark");
    let began = Instant::now();
    for _ in 0..200 {
        let ctx = w.ctx.clone();
        w.state_mut().act(Action::NewCel, &ctx);
        auto.changed(w.state().editor.project().clone(), None);
    }
    assert!(began.elapsed() < Duration::from_secs(2), "adding 200 cels took {:?}", began.elapsed());
    assert!(auto.settle(Duration::from_secs(5)));
    auto.finish();
}

#[test]
fn settings_take_effect_and_are_remembered() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    key(&mut w, CMD, Key::Comma);
    let theme = w.get_all_by_label("Theme").map(|n| n.rect()).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
    click(&mut w, theme.center());
    let light = find(&w, "Light").center();
    click(&mut w, light);
    assert_eq!(w.ctx.theme(), eframe::egui::Theme::Light);
    let done = find(&w, "Done").center();
    click(&mut w, done);
    let saved = settings::load(&Folders::inside(dir.path()).settings);
    assert_eq!(saved.get(settings::THEME), Some(&Value::Text("light".into())));
    // A project's own value wins over the user's.
    w.state_mut().run(&Command::SetSetting { key: settings::HOLD.into(), value: Some(Value::Number(3)) });
    key(&mut w, Modifiers::NONE, Key::N);
    assert_eq!(spans(&w, 0), [(0, 3)]);
}

#[test]
fn a_big_project_stays_quick() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    let paint = engine::project::Paint::Color(engine::Color([90, 140, 220, 255]));
    let mut p = (**w.state().editor.project()).clone();
    let rate = p.rate;
    let main = std::sync::Arc::make_mut(&mut p.main);
    main.layers.clear();
    for l in 0..30 {
        let mut layer = engine::Layer::new(format!("Layer {}", l + 1));
        for f in 0..1000 {
            let path = geom::Path::ellipse((f % 90) as f32 * 20.0, l as f32 * 30.0, 40.0, 25.0);
            let drawing = engine::Drawing::new(vec![engine::Shape::fill(path, paint.clone())]);
            layer.items.push(engine::Item::new(rate.frames(f), rate.frame(), Kind::Cel(drawing.into())));
        }
        main.layers.push(layer.into());
    }
    w.state_mut().editor = engine::Editor::new(p);
    w.state_mut().layer = w.state().editor.project().main.layers[3].id;
    key(&mut w, CMD, Key::Num0);
    let time = |what: &str, most: f64, w: &mut Window, f: &mut dyn FnMut(&mut Window, i64)| {
        let mut ms: Vec<f64> = (0..15)
            .map(|k| {
                let t = Instant::now();
                f(w, k);
                w.step();
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        ms.sort_by(f64::total_cmp);
        println!("{what}: median {:.1} ms, worst {:.1} ms", ms[7], ms[14]);
        assert!(ms[7] < most, "{what} took {:.1} ms", ms[7]);
    };
    // Generous limits: this is an unoptimized build, sharing the machine with other tests.
    time("30,000 cels, redraw", 400.0, &mut w, &mut |_, _| {});
    time("30,000 cels, scrub", 400.0, &mut w, &mut |w, k| w.state_mut().go_to(k * 37));
    let id = w.state().layer;
    time("30,000 cels, edit", 400.0, &mut w, &mut |w, k| w.state_mut().run(&Command::NewCel { layer: id, frame: k * 50, hold: 1, copy: true }));
}

/// The other half of the test below: the whole app, drawn on until it's killed.
#[test]
fn child_draws_until_killed() {
    let Ok(dir) = std::env::var("LIVE_ANIMATOR_KILL_TEST") else { return };
    let mut w = Harness::builder().with_size(vec2(1280.0, 800.0)).wgpu().build_eframe(|cc| App::new(cc, Folders::inside(dir.as_ref()), None));
    w.run_steps(4);
    for k in 1..100_000 {
        if k > 1 {
            key(&mut w, Modifiers::NONE, Key::N);
        }
        let at = find(&w, "Stage").center();
        button(&mut w, at, true, Modifiers::NONE);
        button(&mut w, at, false, Modifiers::NONE);
        println!("\ndrew {k}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// M1's pass mark, on the whole app: force-quitting loses no more than a few seconds of work.
#[test]
fn a_force_quit_app_gets_its_work_back() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command as Process, Stdio};
    let dir = folder();
    let mut child = Process::new(std::env::current_exe().unwrap())
        .args(["child_draws_until_killed", "--exact", "--nocapture"])
        .env("LIVE_ANIMATOR_KILL_TEST", dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut drew: Vec<Instant> = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        if line.unwrap().starts_with("drew ") {
            drew.push(Instant::now());
        }
        if drew.len() > 12 && drew[0].elapsed() > Duration::from_secs(3) {
            break;
        }
    }
    child.kill().unwrap();
    let killed = Instant::now();
    child.wait().unwrap();

    let mut w = window(&dir, "dark");
    let at = find(&w, "Recover").center();
    click(&mut w, at);
    let project = w.state().editor.project();
    let kept = project.drawings().filter(|d| !d.is_empty()).count();
    let lost = drew.get(kept).map_or(0.0, |t| (killed - *t).as_secs_f64());
    println!("drew {} cels, got back {kept}, lost {lost:.2} s of work", drew.len());
    assert!(kept > 5 && lost < 2.0);
}

#[test]
fn quitting_from_outside_keeps_unsaved_work_and_forgets_saved_work() {
    use eframe::App as _;
    let dir = folder();
    let recovery = Folders::inside(dir.path()).recovery;
    let mut w = window(&dir, "dark");
    key(&mut w, Modifiers::NONE, Key::N);
    // What the Dock's Quit does. The app then ends without any more cleaning up.
    w.state_mut().on_exit();
    let copy = dir.path().join("copy");
    std::fs::create_dir(&copy).unwrap();
    for f in std::fs::read_dir(&recovery).unwrap() {
        let f = f.unwrap();
        std::fs::copy(f.path(), copy.join(f.file_name())).unwrap();
    }
    let found = engine::recovery::find(&copy);
    assert_eq!(found[0].open().unwrap(), **w.state().editor.project());

    assert!(w.state_mut().save_to(&dir.path().join("Done.live")));
    w.state_mut().on_exit();
    assert_eq!(std::fs::read_dir(&recovery).unwrap().count(), 0);
}

#[test]
fn the_system_can_end_full_screen() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    key(&mut w, Modifiers::NONE, Key::F);
    for (is, expected) in [(false, true), (true, true), (false, false)] {
        for v in w.input_mut().viewports.values_mut() {
            v.fullscreen = Some(is);
        }
        w.step();
        assert_eq!(w.state().full_screen, expected);
    }
}

#[test]
fn a_dropped_fla_file_becomes_a_project() {
    let dir = folder();
    let path = dir.path().join("Angry Face.fla");
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../fla/tests/files/flash8-tester.fla"), &path).unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut w = window(&dir, "dark");
    let stage = find(&w, "Stage").center();
    drop_files(&mut w, stage, &[&path]);
    let began = Instant::now();
    while w.query_by_label("Angry Face is now a project").is_none() {
        assert!(began.elapsed() < Duration::from_secs(20), "it never opened");
        std::thread::sleep(Duration::from_millis(10));
        w.step();
    }
    w.run_steps(3);
    picture(&mut w, "converted");
    push(&mut w, "OK");
    let (name, layers) = (w.state().editor.name(), w.state().project().main.layers.len());
    assert_eq!((name.as_str(), layers, w.state().editor.unsaved()), ("Angry Face", 7, true));
    assert!(w.state().editor.path.is_none(), "saving would write over the original");
    key(&mut w, Modifiers::NONE, Key::ArrowRight);
    picture(&mut w, "converted-open");

    // It's kept like any other work, and the original is left alone.
    let to = dir.path().join("Angry Face.live");
    assert!(w.state_mut().save_to(&to));
    assert_eq!(engine::file::open(&to).unwrap(), **w.state().editor.project());
    assert_eq!(std::fs::read(&path).unwrap(), before);

    // Something that only looks like one leaves this project open.
    let bad = dir.path().join("Bad.fla");
    std::fs::write(&bad, "not one at all").unwrap();
    w.state_mut().open(&bad);
    let began = Instant::now();
    while w.query_by_label_contains("Bad couldn't be opened").is_none() {
        assert!(began.elapsed() < Duration::from_secs(20), "it never said why");
        std::thread::sleep(Duration::from_millis(10));
        w.step();
    }
    assert_eq!(w.state().editor.name(), "Angry Face");
}

#[test]
fn a_changed_setting_can_be_put_back() {
    let dir = folder();
    let mut w = window(&dir, "dark");
    // In the panel, for the current tool.
    key(&mut w, Modifiers::NONE, Key::B);
    assert!(w.query_by_label("Reset Smoothing").is_none(), "it's as it always was");
    w.state_mut().set(settings::SMOOTH, Value::Number(83));
    w.run_steps(2);
    picture(&mut w, "reset-in-the-panel");
    push(&mut w, "Reset Smoothing");
    assert_eq!(Value::Number(w.state().setting(settings::SMOOTH)), settings::find(settings::SMOOTH).unwrap().default());
    assert!(w.query_by_label("Reset Smoothing").is_none());
    // In the window with all of them, also one that only this project has.
    w.state_mut().set(settings::SNAP, Value::Toggle(false));
    w.state_mut().run(&Command::SetSetting { key: settings::HOLD.into(), value: Some(Value::Number(3)) });
    key(&mut w, CMD, Key::Comma);
    w.run_steps(3);
    picture(&mut w, "reset-in-settings");
    assert!(w.query_by_label("Reset New cel hold").is_none(), "only the project's own is different");
    push(&mut w, "Reset Snapping");
    push(&mut w, "Reset New cel hold in this project");
    assert!(w.state().is_on(settings::SNAP));
    assert_eq!(w.state().project().settings.get(settings::HOLD), Some(&Value::Number(1)));
}
