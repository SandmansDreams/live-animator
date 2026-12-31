use engine::project::Paint;
use engine::recovery::{self, Autosave};
use engine::settings::{self, Value, Values};
use engine::*;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command as Process, Stdio};
use std::time::{Duration, Instant};

fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("live-animator-test-{:x}", fastrand::u64(..)));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn drawn(n: usize) -> Editor {
    let mut e = Editor::new(Project::new(Rate::new(30_000, 1001).unwrap(), (1280, 720)));
    for k in 0..n {
        add(&mut e, k);
    }
    e
}
fn add(e: &mut Editor, k: usize) {
    let layer = e.project().main.layers[0].id;
    let shape = Shape::fill(geom::Path::ellipse(k as f32 * 1.1, 2.7, 30.3, 8.1), Paint::Color(Color([k as u8, 2, 3, 200])));
    e.run(&Command::Draw { layer, frame: k as i64, hold: 1, shapes: vec![shape] }).unwrap();
}
/// Equal in every detail, artwork included.
fn same(a: &Project, b: &Project) -> bool {
    a == b && a.drawings().zip(b.drawings()).all(|(a, b)| a.art == b.art)
}
fn wait(what: &str, mut until: impl FnMut() -> bool) {
    let began = Instant::now();
    while !until() {
        assert!(began.elapsed() < Duration::from_secs(10), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn files(dir: &PathBuf) -> usize {
    std::fs::read_dir(dir).map_or(0, |d| d.count())
}

#[test]
fn a_saved_project_opens_the_same() {
    let dir = folder();
    let path = dir.join("Test.live");
    let mut e = drawn(20);
    let ids: Vec<Id> = e.project().main.layers[0].items[3..8].iter().map(|i| i.id).collect();
    e.run(&Command::Group(ids)).unwrap();
    e.run(&Command::SetSetting { key: settings::LOOP.into(), value: Some(Value::Toggle(false)) }).unwrap();
    file::save(e.project(), &path).unwrap();
    assert!(same(&file::open(&path).unwrap(), e.project()));
    // Again over the top, and nothing extra left lying around.
    e.undo();
    file::save(e.project(), &path).unwrap();
    assert!(same(&file::open(&path).unwrap(), e.project()));
    assert_eq!(files(&dir), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn other_files_are_turned_away() {
    let dir = folder();
    let path = dir.join("Test.live");
    assert!(matches!(file::open(&path), Err(file::Error::Disk(_))));
    std::fs::write(&path, b"not a project, just some text that is long enough to look like a file".repeat(20)).unwrap();
    assert!(matches!(file::open(&path), Err(file::Error::NotOurs)));
    file::save(drawn(1).project(), &path).unwrap();
    // The format version sits at byte 60 of an SQLite file.
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[60..64].copy_from_slice(&99u32.to_be_bytes());
    std::fs::write(&path, bytes).unwrap();
    assert!(matches!(file::open(&path), Err(file::Error::TooNew)));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_failed_save_leaves_the_old_file_alone() {
    let dir = folder();
    let path = dir.join("Test.live");
    let e = drawn(2);
    file::save(e.project(), &path).unwrap();
    assert!(file::save(drawn(5).project(), &dir.join("missing/Test.live")).is_err());
    assert!(same(&file::open(&path).unwrap(), e.project()));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn recovery_files_come_and_go() {
    let dir = folder();
    let mut e = drawn(3);
    let auto = Autosave::start(&dir);
    auto.changed(e.project().clone(), None);
    wait("the first autosave", || files(&dir) > 0);
    std::thread::sleep(Duration::from_millis(300));
    assert!(recovery::find(&dir).is_empty(), "an open project was offered for recovery");
    auto.saved();
    wait("the recovery file to go after saving", || files(&dir) == 0);
    add(&mut e, 3);
    auto.changed(e.project().clone(), None);
    wait("autosave to start again", || files(&dir) > 0);
    auto.finish();
    assert_eq!(files(&dir), 0, "closing properly left a recovery file");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn going_down_without_closing_keeps_the_last_change() {
    let dir = folder();
    let mut e = drawn(1);
    let auto = Autosave::start(&dir);
    for k in 1..30 {
        add(&mut e, k);
        auto.changed(e.project().clone(), None);
    }
    drop(auto);
    let found = recovery::find(&dir);
    assert!(same(&found[0].open().unwrap(), e.project()));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn autosave_reports_problems_and_keeps_trying() {
    let dir = folder();
    let inside = dir.join("blocked");
    std::fs::write(&inside, "a file where the folder should go").unwrap();
    let auto = Autosave::start(&inside);
    auto.changed(drawn(1).project().clone(), None);
    wait("the problem to be reported", || auto.problem().is_some());
    std::fs::remove_file(&inside).unwrap();
    wait("autosave to recover by itself", || auto.problem().is_none());
    auto.finish();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn every_older_version_still_opens() {
    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-1.live"))).unwrap();
    let spans: Vec<(i64, i64, usize)> =
        p.main.layers[1].items.iter().map(|i| (p.rate.frame_at(i.start), p.rate.frame_at(i.len), i.cels().len())).collect();
    assert_eq!(spans, [(0, 2, 2), (2, 1, 1), (3, 1, 1)]);
    assert_eq!(p.drawings().filter(|d| d.shapes().len() == 1).count(), 4);
    assert!(p.scenes.is_empty() && !p.palette.is_empty());

    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-2.live"))).unwrap();
    let i = p.main.layers[0].items[0].instance().unwrap();
    let keys: Vec<(i64, f32)> = i.motion.keys.iter().map(|k| (p.rate.frame_at(k.at), k.place.turn)).collect();
    assert_eq!(keys, [(0, 0.0), (5, 45.0)]);
    assert_eq!(p.drawings().map(|d| d.shapes().len()).collect::<Vec<_>>(), [2]);
    assert!(p.media.is_empty() && p.main.layers[0].items[0].link.is_none());

    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-3.live"))).unwrap();
    let [cel, video, sound] = [0, 1, 2].map(|n| &p.main.layers[n].items[0]);
    assert!(cel.motion().unwrap().keys.len() == 2 && video.link == sound.link && video.link.is_some());
    assert_eq!(sound.sound().unwrap().levels.iter().map(|l| l.db).collect::<Vec<_>>(), [-6.0, 0.0]);
    assert!(p.items().all(|i| i.effects.is_empty() && i.into.is_none()) && p.main.effects.is_empty());

    // From before things could be skewed.
    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-4.live"))).unwrap();
    assert!(p.items().any(|i| !i.effects.is_empty()) && p.items().any(|i| i.title().is_some()));
    let keys: Vec<_> = p.items().filter_map(|i| i.motion()).flat_map(|m| &m.keys).collect();
    assert!(!keys.is_empty() && keys.iter().all(|k| k.place.skew == 0.0));

    // From before scenes had a speed.
    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-5.live"))).unwrap();
    let speeds: Vec<f64> = p.items().filter_map(|i| i.instance()).map(|i| i.speed).collect();
    assert!(!speeds.is_empty() && speeds.iter().all(|s| *s == 1.0));

    // From before guide layers, and names for groups.
    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-6.live"))).unwrap();
    assert!(p.items().filter_map(|i| i.instance()).any(|i| i.speed == 0.5));
    assert!(p.items().any(|i| matches!(i.kind, Kind::Group(_))) && p.items().all(|i| i.name.is_empty()));
    assert_eq!(p.main.layers.iter().map(|l| (l.hidden, l.guide)).collect::<Vec<_>>(), [(true, false), (false, false)]);
    assert_eq!(p.main.end(), p.main.last_end());

    // From before the path of a tween could be bent.
    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-7.live"))).unwrap();
    assert_eq!((p.main.layers[0].guide, p.main.layers[1].items[1].name.as_str()), (true, "Walk"));
    let keys = &p.main.layers[1].items[0].motion().unwrap().keys;
    assert!(keys.len() == 2 && keys.iter().all(|k| k.bend.is_none()));
    // From before shadows.
    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-14.live"))).unwrap();
    assert!(p.main.layers.iter().any(|l| l.blend == engine::Blend::Multiply) && p.main.layers.iter().any(|l| l.effects.iter().any(|e| e.what == engine::What::Opacity)));
    // From before blend modes.
    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-13.live"))).unwrap();
    let pixels = p.drawings().next().unwrap().pixels().unwrap();
    assert_eq!((pixels.color_at(geom::Vec2::new(150.0, 100.0)), p.main.layers[0].blend), (Some(Color([220, 40, 20, 255])), engine::Blend::Normal));
    // From before pixels.
    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-12.live"))).unwrap();
    assert!(p.drawings().count() == 2 && p.drawings().all(|d| d.shapes().len() == 1 && d.pixels().is_none()));
    assert_eq!(p.main.layers.iter().map(|l| l.masking).collect::<Vec<_>>(), [engine::Masking::Mask, engine::Masking::Masked]);
    // From before masks.
    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-11.live"))).unwrap();
    let shapes = p.drawings().next().unwrap().shapes();
    assert_eq!((shapes.iter().filter(|s| !s.groups.is_empty()).count(), shapes.iter().map(|s| s.ties.len()).sum::<usize>()), (2, 2));
    assert_eq!(p.main.layers[0].masking, engine::Masking::None);
    // From before groups.
    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-10.live"))).unwrap();
    assert!(p.drawings().next().unwrap().shapes().iter().all(|s| s.groups.is_empty() && s.ties.is_empty()));
    assert_eq!(p.main.layers[0].items[0].effects[0].what, engine::What::Tint);
    // From before tints.
    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-9.live"))).unwrap();
    assert!(p.drawings().next().unwrap().shapes().iter().all(|s| s.paint.gradient().is_some_and(|g| g.round)));
    assert_eq!(p.main.layers[0].items[0].effects[0].what, engine::What::Color);
    // From before gradients.
    let p = file::open(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/version-8.live"))).unwrap();
    assert!(p.main.layers[0].items[0].motion().unwrap().keys[0].bend.is_some());
    let shapes = p.drawings().next().unwrap().shapes();
    assert_eq!((shapes[0].paint.clone(), shapes[1].paint.clone()), (p.palette.last().unwrap().paint(), engine::Paint::Color(Color([9, 8, 7, 255]))));
}

#[test]
fn scenes_swatches_and_keyframes_survive_saving() {
    let dir = folder();
    let mut e = drawn(1);
    let item = e.project().main.layers[0].items[0].id;
    let swatch = Swatch { locked: true, ..Swatch::new("Shirt", Color([1, 2, 3, 255])) };
    e.run(&Command::AddSwatch(swatch.clone())).unwrap();
    let layer = e.project().main.layers[0].id;
    let line = Shape::line(geom::Path::line(geom::Vec2::new(0.0, 90.0), geom::Vec2::new(50.0, 90.0)), swatch.paint(), 3.0);
    let gradient = |g: engine::Gradient| engine::Paint::Gradient(std::sync::Arc::new(g));
    let faded = gradient(engine::Gradient { past: engine::Past::Mirror, ..engine::Gradient::from_color(Color([9, 80, 7, 100]), false) });
    let faded = Shape::fill(geom::Path::rect(200.0, 0.0, 33.3, 40.1), faded.clone()).painted(&faded);
    let ball = gradient(engine::Gradient { focus: -0.3, ..engine::Gradient::from_color(Color([200, 80, 7, 255]), true) });
    let ball = Shape::line(geom::Path::ellipse(400.0, 100.0, 50.0, 20.0), ball.clone(), 7.0).painted(&ball);
    e.run(&Command::Draw { layer, frame: 0, hold: 1, shapes: vec![line, faded, ball] }).unwrap();
    e.run(&Command::ResizeItem { item, edge: Edge::End, by: Rate::whole(24).unwrap().frames(9) }).unwrap();
    let id = e.run(&Command::AddKey { item, frame: 5 }).unwrap().items[0];
    e.run(&Command::SetEase { item: id, frame: 0, ease: Ease::SpeedUp }).unwrap();
    let bend = Some(engine::Bend { leave: geom::Vec2::new(10.0, -20.5), arrive: geom::Vec2::new(-7.0, 30.0) });
    e.run(&Command::BendPath { item: id, key: 0, bend }).unwrap();
    let path = dir.join("Scenes.live");
    file::save(e.project(), &path).unwrap();
    assert!(same(&file::open(&path).unwrap(), e.project()));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Not a test of its own: the other half of the one below, run as a separate process.
#[test]
fn child_edits_until_killed() {
    let Ok(dir) = std::env::var("LIVE_ANIMATOR_KILL_TEST") else { return };
    let auto = Autosave::start(dir.as_ref());
    let mut e = drawn(0);
    for k in 0..100_000 {
        add(&mut e, k);
        auto.changed(e.project().clone(), Some("/somewhere/My Cartoon.live".into()));
        println!("\nedit {}", k + 1);
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// M1's pass mark: force-quitting loses no more than a few seconds of work.
#[test]
fn a_force_quit_loses_almost_nothing() {
    let runs: Vec<_> = (0..8)
        .map(|n| {
            std::thread::spawn(move || {
                let dir = folder();
                let me = std::env::current_exe().unwrap();
                let mut child = Process::new(me)
                    .args(["child_edits_until_killed", "--exact", "--nocapture"])
                    .env("LIVE_ANIMATOR_KILL_TEST", &dir)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap();
                let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
                let stop = Instant::now() + Duration::from_millis(1700 + n * 137);
                let mut edits: Vec<Instant> = Vec::new();
                while Instant::now() < stop {
                    let line = lines.next().unwrap().unwrap();
                    if line.starts_with("edit ") {
                        edits.push(Instant::now());
                    }
                }
                child.kill().unwrap(); // SIGKILL: no chance to tidy up
                child.wait().unwrap();
                let killed = Instant::now();
                let found = recovery::find(&dir);
                assert_eq!(found.len(), 1);
                assert_eq!(found[0].name(), "My Cartoon");
                let project = found[0].open().unwrap();
                let kept = project.main.layers[0].items.len();
                assert!(kept > 0 && project.drawings().all(|d| d.shapes().len() == 1), "recovered a broken project");
                let lost = edits.get(kept).map_or(0.0, |t| (killed - *t).as_secs_f64());
                found[0].clone().discard();
                assert!(recovery::find(&dir).is_empty());
                std::fs::remove_dir_all(dir).unwrap();
                (edits.len(), kept, lost)
            })
        })
        .collect();
    for r in runs {
        let (made, kept, lost) = r.join().unwrap();
        println!("made {made} edits, got back {kept}, lost {lost:.2} s");
        assert!(lost < 2.0);
    }
}

/// An app that was force quit while the graphics driver was stuck never quite goes away, and keeps its
/// lock. A stopped one looks just like that from outside.
#[cfg(unix)]
#[test]
fn work_is_offered_even_if_the_app_that_had_it_is_stuck() {
    let dir = folder();
    let mut child = Process::new(std::env::current_exe().unwrap())
        .args(["child_edits_until_killed", "--exact", "--nocapture"])
        .env("LIVE_ANIMATOR_KILL_TEST", &dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait("the first autosave", || std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with("-wal")));
    std::thread::sleep(Duration::from_secs(1));
    assert!(recovery::find(&dir).is_empty(), "it's still being worked on");
    assert!(Process::new("kill").args(["-STOP", &child.id().to_string()]).status().unwrap().success());
    assert!(recovery::find(&dir).is_empty(), "it hasn't been quiet for long enough to tell");
    std::thread::sleep(recovery::QUIET + Duration::from_millis(500));
    let found = recovery::find(&dir);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name(), "My Cartoon");
    assert!(!found[0].open().unwrap().main.layers[0].items.is_empty());
    assert_eq!(recovery::find(&dir).len(), 1, "it should be offered once, however often it's looked for");
    found[0].clone().discard();
    assert_eq!(files(&dir), 0);
    // If it does wake up, it makes a new file for its work.
    assert!(Process::new("kill").args(["-CONT", &child.id().to_string()]).status().unwrap().success());
    std::thread::sleep(Duration::from_secs(4));
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(recovery::find(&dir).len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn settings_fall_through_project_user_default() {
    let (mut project, mut user) = (Values::new(), Values::new());
    assert_eq!(settings::number(settings::HOLD, &project, &user), 1);
    user.insert(settings::HOLD.into(), Value::Number(3));
    assert_eq!(settings::number(settings::HOLD, &project, &user), 3);
    project.insert(settings::HOLD.into(), Value::Number(2));
    assert_eq!(settings::number(settings::HOLD, &project, &user), 2);
    project.insert(settings::HOLD.into(), Value::Number(-5));
    assert_eq!(settings::number(settings::HOLD, &project, &user), 3);
    project.insert(settings::THEME.into(), Value::Text("light".into()));
    assert_eq!(settings::get(settings::THEME, &project, &user), Value::Text("system".into()));
    for s in settings::ALL {
        assert!(s.accepts(&s.default()), "{} has a default it wouldn't accept", s.key);
    }
    let dir = folder();
    let path = dir.join("deeper/settings.json");
    settings::save(&path, &user).unwrap();
    assert_eq!(settings::load(&path), user);
    std::fs::remove_dir_all(dir).unwrap();
}
