//! M3's pass mark: a two-minute video cut together with music and a voice track. Needs long test
//! videos that are too big to keep here, so it only runs when it's told where one is:
//!
//! `LIVE_ANIMATOR_VIDEO=long.mov cargo test --release --test pass_mark -- --ignored --nocapture`

mod kit;

use engine::{Command, Item, Level, Tick, evaluate};
use kit::*;
use live_animator::{To, Tool};
use std::time::{Duration, Instant};

fn seconds(s: f64) -> Tick {
    Tick::from_seconds(s)
}

#[test]
#[ignore = "needs a long video and the speakers"]
fn two_minutes_of_video_music_and_voice() {
    let Ok(video) = std::env::var("LIVE_ANIMATOR_VIDEO") else { return };
    let play_for = std::env::var("LIVE_ANIMATOR_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(35.0);
    let dir = folder();
    let mut w = window(&dir, "dark");
    w.state_mut().tool = Tool::Select;
    let layer = w.state().layer;
    let t = Instant::now();
    w.state_mut().import(vec![video.into()], To::Timeline { layer, at: Tick::ZERO, onto: engine::Onto::Overwrite });
    finish_importing(&mut w);
    println!("imported in {:.2} s", t.elapsed().as_secs_f64());
    if w.state().project().rate.to_string() != "30" {
        push(&mut w, "Convert the Project to 30 fps");
    }
    let item = |w: &Window, layer: usize, n: usize| -> Item { w.state().timeline().layers[layer].items[n].clone() };

    // Rough cut: every five seconds, throw away the five seconds after, until two minutes are left.
    let mut edits = 0;
    let t = Instant::now();
    for k in 0..24 {
        for at in [5.0, 10.0] {
            let ids = vec![w.state().timeline().layers[0].items.last().unwrap().id];
            w.state_mut().run(&Command::Split { items: ids, at: seconds(5.0 * f64::from(k) + at) });
        }
        let n = w.state().timeline().layers[0].items.len();
        let (gap, rest) = (item(&w, 0, n - 2), item(&w, 0, n - 1));
        w.state_mut().run(&Command::DeleteItems(vec![gap.id]));
        w.state_mut().run(&Command::MoveItems { items: vec![rest.id], by: seconds(-5.0), layers: 0, insert: false });
        w.step();
        edits += 4;
    }
    let last = w.state().timeline().layers[0].items.last().unwrap().id;
    w.state_mut().run(&Command::DeleteItems(vec![last]));
    println!("{edits} edits, {:.1} ms each with a redraw every four", t.elapsed().as_secs_f64() * 1000.0 / f64::from(edits));
    let end = w.state().timeline().end();
    assert!((end.seconds() - 120.0).abs() < 0.01, "{}", end.seconds());

    // Music underneath, dipping for each piece of voice. All of it very quiet: this really plays.
    let music = tone(&dir, "Music.wav", 121.0);
    w.state_mut().layer = w.state().timeline().layers[1].id;
    let bottom = w.state().layer;
    w.state_mut().import(vec![music], To::Timeline { layer: bottom, at: Tick::ZERO, onto: engine::Onto::FreeSpace });
    finish_importing(&mut w);
    let song = w.state().selection[0];
    let mut levels = vec![Level { at: Tick::ZERO, db: -45.0 }];
    for (n, at) in [4.0, 22.0, 60.0, 95.0].into_iter().enumerate() {
        w.state_mut().layer = w.state().timeline().item(song).map(|(n, _)| w.state().timeline().layers[n].id).unwrap();
        w.state_mut().place_recording(&tone(&dir, &format!("Voice {n}.wav"), 8.0), seconds(at), seconds(-0.1));
        let voice = w.state().selection[0];
        w.state_mut().run(&Command::SetLevels { item: voice, levels: vec![Level { at: Tick::ZERO, db: -45.0 }] });
        for (dt, db) in [(-0.5, -45.0), (0.0, -58.0), (8.0, -58.0), (8.5, -45.0)] {
            levels.push(Level { at: seconds(at + dt), db });
        }
    }
    w.state_mut().run(&Command::SetLevels { item: song, levels });
    let sounds: Vec<Item> = w.state().timeline().layers.iter().flat_map(|l| l.items.clone()).filter(|i| i.sound().is_some()).collect();
    for s in sounds.iter().filter(|s| s.sound().unwrap().levels.is_empty()) {
        w.state_mut().run(&Command::SetLevels { item: s.id, levels: vec![Level { at: Tick::ZERO, db: -45.0 }] });
    }
    key(&mut w, CMD, eframe::egui::Key::Num0);
    let path = dir.path().join("Two minutes.live");
    assert!(w.state_mut().save_to(&path));
    println!("the project file is {} KB", std::fs::metadata(&path).unwrap().len() / 1024);
    for _ in 0..100 {
        w.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    picture(&mut w, "pass-mark");

    // Play it for real, redrawing 60 times a second, and look at what was on the stage.
    w.state_mut().go_to(0);
    w.run_steps(5);
    w.state_mut().silent = false;
    w.state_mut().play();
    let began = Instant::now();
    let (mut frames, mut late, mut wrong, mut worst) = (0, 0, 0, 0.0f64);
    let mut last_frame = -1;
    let mut skipped = 0;
    let mut spent = Vec::new();
    while began.elapsed().as_secs_f64() < play_for {
        let t = Instant::now();
        w.step();
        // What the window does with the picture afterwards.
        spent.push(t.elapsed().as_secs_f64() * 1000.0);
        let a = w.state();
        let f = a.frame();
        if f != last_frame {
            skipped += (f - last_frame - 1).max(0);
            last_frame = f;
            frames += 1;
            let p = evaluate(a.project(), a.playhead);
            let still = p.drawings[0].drawing.still().unwrap();
            match a.sources.frames.get((still.media, still.at)) {
                None => late += 1,
                Some(shown) => {
                    // Now and then, read the number in the picture itself.
                    if frames % 10 == 0 && number_in(&shown) != (still.at.seconds() * 30.0).floor() as i64 {
                        wrong += 1;
                    }
                }
            }
        }
        worst = worst.max(t.elapsed().as_secs_f64() * 1000.0);
        std::thread::sleep(Duration::from_micros(16_600).saturating_sub(t.elapsed()));
    }
    spent.sort_by(f64::total_cmp);
    let went = w.state().playhead.seconds();
    println!("played {went:.2} s in {:.2} s: {frames} frames, {skipped} skipped, {late} not ready in time, {wrong} wrong", began.elapsed().as_secs_f64());
    println!("each redraw took {:.1} ms, 99 % under {:.1} ms, worst {worst:.1} ms", spent[spent.len() / 2], spent[spent.len() * 99 / 100]);
    println!("{} gaps in the sound, {} MB of pictures", w.state().sources.gaps(), w.state().sources.frames.bytes() >> 20);
    w.state_mut().stop();

    // Drag the playhead across the cuts, with sound. How long until each picture is the right one?
    let mut waits = Vec::new();
    for k in 0..60 {
        w.state_mut().scrub_to(k * 61 % 3600);
        let t = Instant::now();
        loop {
            w.step();
            let a = w.state();
            let still = *evaluate(a.project(), a.playhead).drawings[0].drawing.still().unwrap();
            if a.sources.frames.get((still.media, still.at)).is_some() || t.elapsed() > Duration::from_secs(2) {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        waits.push(t.elapsed().as_secs_f64() * 1000.0);
        std::thread::sleep(Duration::from_millis(30));
    }
    waits.sort_by(f64::total_cmp);
    println!("jumping about: {:.0} ms to the right picture, 90 % under {:.0} ms, worst {:.0} ms", waits[30], waits[54], waits[59]);
    println!("{} gaps in the sound after scrubbing", w.state().sources.gaps());
    assert_eq!(wrong, 0);
    assert!(late * 50 < frames && w.state().sources.gaps() == 0);
}

fn number_in(f: &media::frames::VideoFrame) -> i64 {
    let (w, h) = (f.width as usize, f.height as usize);
    let rgba = f.to_rgba8();
    let block = w as f32 * 60.0 / 1920.0;
    let y = h - (h as f32 * 30.0 / 1080.0) as usize;
    (0..16).map(|b| i64::from(rgba[(y * w + ((b as f32 + 0.5) * block) as usize) * 4] > 128) << b).sum()
}

/// Any video at all, such as one from a phone: it has to keep up and be the right way round.
#[test]
#[ignore = "needs a video and the speakers"]
fn any_video_plays() {
    let Ok(video) = std::env::var("LIVE_ANIMATOR_VIDEO") else { return };
    let dir = folder();
    let mut w = window(&dir, "dark");
    let layer = w.state().layer;
    w.state_mut().import(vec![video.into()], To::Timeline { layer, at: Tick::ZERO, onto: engine::Onto::Overwrite });
    finish_importing(&mut w);
    let m = (*w.state().project().media[0]).clone();
    println!("{} × {}, {} fps, {:.2} s, {} sounds", m.size.0, m.size.1, m.rate.map_or_else(String::new, |r| r.to_string()), m.len.seconds(), m.sounds);
    if let Some(rate) = m.rate.map(engine::Rate::usual).filter(|r| r.to_string() != "24") {
        push(&mut w, &format!("Convert the Project to {rate} fps"));
    }
    let sounds: Vec<Item> = w.state().timeline().layers.iter().flat_map(|l| l.items.clone()).filter(|i| i.sound().is_some()).collect();
    for s in sounds {
        w.state_mut().run(&Command::SetLevels { item: s.id, levels: vec![Level { at: Tick::ZERO, db: -45.0 }] });
    }
    w.state_mut().silent = false;
    w.state_mut().play();
    let began = Instant::now();
    let (mut frames, mut late, mut last) = (0, 0, -1);
    while began.elapsed().as_secs_f64() < 10.0 {
        let t = Instant::now();
        w.step();
        let a = w.state();
        if a.frame() != last {
            last = a.frame();
            frames += 1;
            let p = evaluate(a.project(), a.playhead);
            let still = p.drawings[0].drawing.still().unwrap();
            match a.sources.frames.get((still.media, still.at)) {
                None => late += 1,
                Some(f) => assert_eq!((f.width > f.height, f.width), (m.size.0 > m.size.1, m.size.0), "the picture isn't the shape the file said"),
            }
        }
        std::thread::sleep(Duration::from_micros(16_600).saturating_sub(t.elapsed()));
    }
    println!("{frames} frames, {late} not ready in time, {} gaps in the sound", w.state().sources.gaps());
    w.state_mut().stop();
    picture(&mut w, "any-video");
    assert!(late * 50 < frames && w.state().sources.gaps() == 0);
}

/// M4's pass mark: a 1080p project full of effects, in picture and sound, still plays in time.
#[test]
#[ignore = "needs a long video and the speakers"]
fn effects_play_in_real_time() {
    use engine::{Target, What};
    let Ok(video) = std::env::var("LIVE_ANIMATOR_VIDEO") else { return };
    let dir = folder();
    let mut w = window(&dir, "dark");
    w.state_mut().tool = Tool::Select;
    let layer = w.state().layer;
    w.state_mut().import(vec![video.into()], To::Timeline { layer, at: Tick::ZERO, onto: engine::Onto::Overwrite });
    finish_importing(&mut w);
    if w.state().project().rate.to_string() != "30" {
        push(&mut w, "Convert the Project to 30 fps");
    }
    let run = |w: &mut Window, c: Command| w.state_mut().run(&c);
    let item = |w: &Window, layer: usize, n: usize| w.state().timeline().layers[layer].items[n].id;
    // Four cuts, each a crossfade, and each piece with effects of its own.
    for k in 1..=4 {
        let last = w.state().timeline().layers[0].items.last().unwrap().id;
        run(&mut w, Command::Split { items: vec![last], at: seconds(5.0 * f64::from(k)) });
    }
    for n in 0..5 {
        let (picture, sound) = (item(&w, 0, n), item(&w, 1, n));
        if n > 0 {
            run(&mut w, Command::SetTransition { item: picture, len: Some(seconds(1.0)) });
        }
        for what in [What::Color, What::Blur, What::Position] {
            run(&mut w, Command::AddEffect { on: vec![Target::Item(picture)], what });
        }
        for what in [What::Equalizer, What::Compressor, What::Pan] {
            run(&mut w, Command::AddEffect { on: vec![Target::Item(sound)], what });
        }
        // The blur and the position both keep changing.
        let effects = w.state().project().effects(Target::Item(picture)).unwrap().to_vec();
        for (e, key, from, to) in [(1, "size", 0.0, 12.0), (2, "size", 100.0, 110.0)] {
            let start = n as i64 * 150;
            let id = effects[e].id;
            run(&mut w, Command::KeyKnob { on: Target::Item(picture), effect: id, keys: vec![key.into()], frame: start, set: true });
            for (frame, value) in [(start, from), (start + 140, to)] {
                run(&mut w, Command::SetKnob { on: Target::Item(picture), effect: id, to: vec![(key.into(), value)], frame });
            }
        }
    }
    let (pictures, sounds) = (w.state().timeline().layers[0].id, w.state().timeline().layers[1].id);
    run(&mut w, Command::AddEffect { on: vec![Target::Layer(sounds)], what: What::Reverb });
    run(&mut w, Command::AddEffect { on: vec![Target::Layer(sounds)], what: What::Volume });
    let volume = w.state().project().effects(Target::Layer(sounds)).unwrap()[1].id;
    run(&mut w, Command::SetKnob { on: Target::Layer(sounds), effect: volume, to: vec![("level".into(), -40.0)], frame: 0 });
    run(&mut w, Command::AddEffect { on: vec![Target::Layer(pictures)], what: What::Color });
    for what in [What::Glow, What::Grain, What::Vignette] {
        run(&mut w, Command::AddEffect { on: vec![Target::Timeline(None)], what });
    }
    let words = engine::title::Words { paint: engine::Paint::Color(engine::Color::WHITE), ..engine::title::Words::new("Pass mark", 160.0) };
    run(&mut w, Command::AddLayer { beside: Some(pictures), below: false, guide: false });
    let top = w.state().timeline().layers[0].id;
    run(&mut w, Command::PlaceTitle { layer: top, frame: 30, at: point(960.0, 800.0), words });
    let title = w.state().selection[0];
    run(&mut w, Command::AddEffect { on: vec![Target::Item(title)], what: What::Fade });
    w.state_mut().go_to(150);
    for _ in 0..100 {
        w.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    picture(&mut w, "pass-mark-effects");

    w.state_mut().go_to(0);
    w.run_steps(5);
    w.state_mut().silent = false;
    w.state_mut().play();
    let began = Instant::now();
    let (mut frames, mut late, mut skipped, mut last) = (0, 0, 0, -1);
    let mut spent = Vec::new();
    while began.elapsed().as_secs_f64() < 24.0 {
        let t = Instant::now();
        w.step();
        spent.push(t.elapsed().as_secs_f64() * 1000.0);
        let a = w.state();
        if a.frame() != last {
            skipped += (a.frame() - last - 1).max(0);
            last = a.frame();
            frames += 1;
            let p = evaluate(a.project(), a.playhead);
            let ready = p.drawings.iter().filter_map(|d| d.drawing.still()).all(|s| a.sources.frames.get((s.media, s.at)).is_some());
            late += i32::from(!ready);
        }
        std::thread::sleep(Duration::from_micros(16_600).saturating_sub(t.elapsed()));
    }
    let went = w.state().playhead.seconds();
    spent.sort_by(f64::total_cmp);
    println!("played {went:.2} s in {:.2} s: {frames} frames, {skipped} skipped, {late} not ready in time", began.elapsed().as_secs_f64());
    println!("each redraw took {:.1} ms, 99 % under {:.1} ms, worst {:.1} ms", spent[spent.len() / 2], spent[spent.len() * 99 / 100], spent[spent.len() - 1]);
    println!("{} gaps in the sound, {} MB of pictures", w.state().sources.gaps(), w.state().sources.frames.bytes() >> 20);
    w.state_mut().stop();
    assert!(late * 50 < frames && skipped * 50 < i64::from(frames) && w.state().sources.gaps() == 0);
}
