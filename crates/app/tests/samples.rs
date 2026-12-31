//! Opens the sample projects in the app, looks at them and plays them. They're made from files on
//! one computer, so this only runs when it's told where they are:
//! `LIVE_ANIMATOR_SAMPLES=samples cargo test --release --test samples -- --ignored --nocapture`

mod kit;
use engine::{Command, MediaKind, Target, What, evaluate};
use kit::*;
use live_animator::Tool;
use std::time::{Duration, Instant};

#[test]
#[ignore = "needs the samples, and plays them"]
fn samples_open_and_play() {
    let Ok(samples) = std::env::var("LIVE_ANIMATOR_SAMPLES") else { return };
    let mut files: Vec<_> = std::fs::read_dir(samples).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "live")).collect();
    files.sort();
    let mut bad = Vec::new();
    for path in files {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let dir = folder();
        let mut w = window(&dir, "dark");
        w.state_mut().open(&path);
        w.run_steps(10);
        assert!(!w.state().project().main.layers.iter().all(|l| l.items.is_empty()), "{name} didn't open");
        w.state_mut().tool = Tool::Select;
        let p = w.state().project().clone();
        let length = p.rate.frame_at(p.main.end());
        for part in 0..12 {
            w.state_mut().go_to(length * (2 * part + 1) / 24);
            settle(&mut w);
            picture(&mut w, &format!("sample-{}-{part:02}", &name[..2]));
        }

        // Quietly, since this may be somebody's evening.
        let loud = p.media.iter().any(|m| m.kind == MediaKind::Audio);
        if loud {
            w.state_mut().run(&Command::AddEffect { on: vec![Target::Timeline(None)], what: What::Volume });
            let effect = w.state().project().effects(Target::Timeline(None)).unwrap().last().unwrap().id;
            w.state_mut().run(&Command::SetKnob { on: Target::Timeline(None), effect, to: vec![("level".into(), -45.0)], frame: 0 });
        }
        w.state_mut().go_to(0);
        settle(&mut w);
        w.state_mut().silent = !loud;
        w.state_mut().play();
        let (began, seconds) = (Instant::now(), p.main.end().seconds() - 0.5);
        let (mut frames, mut late, mut skipped, mut last) = (0, 0, 0, -1);
        while began.elapsed().as_secs_f64() < seconds {
            let t = Instant::now();
            w.step();
            let a = w.state();
            if a.frame() != last {
                skipped += (a.frame() - last - 1).max(0);
                last = a.frame();
                frames += 1;
                late += i64::from(!ready(&w));
            }
            std::thread::sleep(Duration::from_micros(16_600).saturating_sub(t.elapsed()));
        }
        let gaps = w.state().sources.gaps();
        println!("{name}: {seconds:.1} s, {frames} frames, {skipped} skipped, {late} not ready in time, {gaps} gaps in the sound");
        if late * 20 > frames || skipped * 20 > frames || gaps > 0 {
            bad.push(name);
        }
        w.state_mut().stop();
    }
    assert!(bad.is_empty(), "these didn't play well: {bad:?}");
}

fn ready(w: &Window) -> bool {
    let a = w.state();
    evaluate(a.project(), a.playhead).drawings.iter().filter_map(|d| d.drawing.still()).all(|s| a.sources.frames.get((s.media, s.at)).is_some())
}
/// Waits for the pictures of video to arrive.
fn settle(w: &mut Window) {
    for _ in 0..400 {
        w.step();
        if ready(w) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    w.run_steps(4);
}
