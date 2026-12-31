//! Reading files, mixing sounds, stretching and waveforms, with real files.

use engine::*;
use media::frames::Frames;
use media::mixer::Mixer;
use media::wave::Waves;
use media::{Pool, Wake};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn quiet() -> Wake {
    Arc::new(|| {})
}
/// Three seconds at 30 fps. Each picture has its number along the bottom as black and white
/// blocks, and there's a beep and a white flash every two seconds.
fn counting() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/counting.mp4")
}
/// Reads the number off a picture.
fn number(f: &media::frames::VideoFrame) -> i64 {
    let (w, h) = (f.width as usize, f.height as usize);
    let rgba = f.to_rgba8();
    let block = w as f32 * 60.0 / 1920.0;
    let y = h - (h as f32 * 30.0 / 1080.0) as usize;
    (0..16).map(|b| i64::from(rgba[(y * w + ((b as f32 + 0.5) * block) as usize) * 4] > 128) << b).sum()
}
fn wav(path: &Path, rate: u32, samples: &[f32]) {
    let mut out = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x03\0\x01\0".to_vec();
    out.extend(rate.to_le_bytes());
    out.extend((rate * 4).to_le_bytes());
    out.extend([4, 0, 32, 0]);
    out.extend(b"data");
    out.extend((samples.len() as u32 * 4).to_le_bytes());
    samples.iter().for_each(|s| out.extend(s.to_le_bytes()));
    let len = out.len() as u32 - 8;
    out[4..8].copy_from_slice(&len.to_le_bytes());
    std::fs::write(path, out).unwrap();
}
fn tone(hz: f32, rate: u32, seconds: f32) -> Vec<f32> {
    (0..(rate as f32 * seconds) as usize).map(|n| 0.5 * (n as f32 / rate as f32 * hz * std::f32::consts::TAU).sin()).collect()
}
/// How many times a second the sound goes from below zero to above it.
fn pitch(s: &[[f32; 2]], rate: f32) -> f32 {
    s.windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count() as f32 / (s.len() as f32 / rate)
}
fn loudness(s: &[[f32; 2]]) -> f32 {
    (s.iter().map(|v| v[0] * v[0]).sum::<f32>() / s.len() as f32).sqrt()
}

/// A project with files placed on it, and everything open.
struct Set {
    editor: Editor,
    pool: Pool,
}
impl Set {
    fn new(fps: u32) -> Set {
        Set { editor: Editor::new(Project::new(Rate::whole(fps).unwrap(), (640, 360))), pool: Pool::new(quiet()) }
    }
    fn place(&mut self, path: &Path, at: f64) -> (Media, Vec<Id>) {
        let source = media::open(path).unwrap();
        let m = media::describe(path, &source).unwrap();
        self.pool.add(&m, source);
        let layer = self.editor.project().main.layers[0].id;
        let place = Command::PlaceMedia { media: vec![m.clone()], layer, at: Tick::from_seconds(at), skip: Tick::ZERO, onto: Onto::FreeSpace };
        let ids = self.editor.run(&place).unwrap().items;
        (m, ids)
    }
    fn mix(&self, from: f64, seconds: f64) -> Vec<[f32; 2]> {
        let mut m = Mixer::new(self.pool.clone(), 48_000);
        let mut out = vec![[0.0; 2]; (seconds * 48_000.0) as usize];
        m.mix(self.editor.project(), None, (from * 48_000.0) as i64, &mut out);
        out
    }
}

#[test]
fn a_video_is_described_and_every_picture_is_the_right_one() {
    let mut s = Set::new(30);
    let (m, ids) = s.place(&counting(), 0.0);
    assert_eq!((m.kind, m.sounds, m.rate), (MediaKind::Video, 1, Rate::whole(30)));
    assert!((m.len.seconds() - 3.0).abs() < 0.05, "{}", m.len.seconds());
    assert_eq!(ids.len(), 2);
    let shown = |p: &Project, f: i64| evaluate(p, p.rate.frames(f)).drawings[0].drawing.still().copied().unwrap();
    let frames = Frames::new(s.pool.clone(), quiet(), 64 << 20);
    let get = |key: (Id, Tick)| {
        frames.want(&[key], &[]);
        let began = Instant::now();
        while !frames.is_settled(&[key]) {
            assert!(began.elapsed() < Duration::from_secs(10), "it never came");
            std::thread::sleep(Duration::from_millis(1));
        }
        number(&frames.get(key).expect("a picture"))
    };
    let p = s.editor.project().clone();
    // In order, and jumping around.
    for f in (0..89).chain([70, 3, 88, 41, 40, 0]) {
        let still = shown(&p, f);
        assert_eq!(get((still.media, still.at)), f, "frame {f}");
    }
    // In a 24 fps project, the picture is the one from the same moment.
    let layer = p.main.layers[0].id;
    s.editor.run(&Command::SetRate(Rate::whole(24).unwrap())).unwrap();
    let _ = layer;
    let p = s.editor.project().clone();
    for f in 0..70 {
        let still = shown(&p, f);
        assert_eq!(get((still.media, still.at)), f * 30 / 24, "frame {f}");
    }
}

#[test]
fn pictures_are_kept_within_the_memory_allowed() {
    let mut s = Set::new(30);
    let (m, _) = s.place(&counting(), 0.0);
    let memory = 3 << 20;
    let frames = Frames::new(s.pool.clone(), quiet(), memory);
    for n in 0..60 {
        let key = (m.id, Tick(Rate::whole(30).unwrap().frames(n).0 + 1_000_000_000));
        frames.want(&[key], &[]);
        while !frames.is_settled(&[key]) {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(frames.bytes() <= memory, "holding {} bytes", frames.bytes());
    }
}

#[test]
fn sound_is_mixed_at_exactly_the_right_moment() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("click.wav");
    let mut click = vec![0.0; 48_000];
    click[4800] = 1.0;
    wav(&path, 48_000, &click);
    let mut s = Set::new(24);
    // Between frames: 0.5123 s, and the click is a tenth of a second in.
    let (_, ids) = s.place(&path, 0.5123);
    let expect = (0.6123f64 * 48_000.0).round() as usize;
    let at = |v: &[[f32; 2]]| v.iter().position(|s| s[0] > 0.5).unwrap();
    assert!(at(&s.mix(0.0, 1.0)).abs_diff(expect) <= 1);
    // The same however the time is cut up.
    let whole = s.mix(0.0, 1.0);
    let mut m = Mixer::new(s.pool.clone(), 48_000);
    let mut pieces = Vec::new();
    for n in 0..100 {
        let mut b = vec![[0.0; 2]; 480];
        m.mix(s.editor.project(), None, n * 480, &mut b);
        pieces.extend(b);
    }
    assert_eq!(pieces, whole);
    // Splitting it changes nothing that's heard.
    s.editor.run(&Command::Split { items: ids.clone(), at: Tick::from_seconds(0.55) }).unwrap();
    assert!(at(&s.mix(0.0, 1.0)).abs_diff(expect) <= 1);
    // Two at once add up, and a hidden layer is silent.
    let (_, _) = s.place(&path, 0.5123);
    assert!((s.mix(0.0, 1.0).iter().map(|s| s[0]).fold(0.0, f32::max) - 2.0).abs() < 0.01);
    for l in s.editor.project().main.layers.clone() {
        s.editor.run(&Command::HideLayer { layer: l.id, hidden: true }).unwrap();
    }
    assert_eq!(loudness(&s.mix(0.0, 1.0)), 0.0);
}

#[test]
fn a_video_and_its_sound_stay_together() {
    let mut s = Set::new(30);
    s.place(&counting(), 1.0);
    let heard = s.mix(0.0, 4.0);
    let loud = |from: f64, to: f64| loudness(&heard[(from * 48_000.0) as usize..(to * 48_000.0) as usize]);
    // Beeps on pictures 0 and 60, which are 1 and 3 seconds along here.
    assert!(loud(0.0, 0.98) < 0.001 && loud(1.02, 1.08) > 0.1 && loud(1.2, 2.95) < 0.001 && loud(3.02, 3.08) > 0.1);
    let start = heard.iter().skip(72_000).position(|v| v[0].abs() > 0.05).unwrap() + 72_000;
    assert!((start as f64 / 48_000.0 - 3.0).abs() < 0.005, "the beep is at {}", start as f64 / 48_000.0);
}

#[test]
fn stretching_changes_the_speed_but_not_the_pitch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    wav(&path, 44_100, &tone(440.0, 44_100, 4.0));
    for speed in [0.5, 0.8, 1.0, 1.5, 3.0] {
        let mut s = Set::new(24);
        let (_, ids) = s.place(&path, 0.0);
        if speed != 1.0 {
            s.editor.run(&Command::SetSpeed { items: ids, speed }).unwrap();
        }
        let long = s.editor.project().main.end().seconds();
        assert!((long - 4.0 / speed).abs() < 1e-6);
        let heard = s.mix(0.1, long - 0.3);
        assert!((pitch(&heard, 48_000.0) - 440.0).abs() < 5.0, "{speed}: {} Hz", pitch(&heard, 48_000.0));
        // Steady all the way through, with nothing missing.
        for (n, part) in heard.chunks_exact(4800).enumerate() {
            assert!((loudness(part) - 0.3535).abs() < 0.03, "{speed}, part {n}: {}", loudness(part));
        }
        // In small pieces it's the same as all at once, so playing matches exporting.
        let mut m = Mixer::new(s.pool.clone(), 48_000);
        let mut pieces = Vec::new();
        for n in 0..50 {
            let mut b = vec![[0.0; 2]; 512];
            m.mix(s.editor.project(), None, 4800 + n * 512, &mut b);
            pieces.extend(b);
        }
        let worst = pieces.iter().zip(&heard).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0, f32::max);
        assert!(worst < 1e-4, "{speed}: pieces differ by {worst}");
    }
}

#[test]
fn volume_curves_are_heard() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    wav(&path, 48_000, &tone(440.0, 48_000, 3.0));
    let mut s = Set::new(24);
    let (_, ids) = s.place(&path, 0.0);
    let level = |at: f64, db: f32| Level { at: Tick::from_seconds(at), db };
    s.editor.run(&Command::SetLevels { item: ids[0], levels: vec![level(1.0, 0.0), level(2.0, -20.0)] }).unwrap();
    let heard = s.mix(0.0, 3.0);
    let loud = |at: f64| loudness(&heard[(at * 48_000.0) as usize..][..960]) / 0.35355;
    assert!((loud(0.5) - 1.0).abs() < 0.02);
    assert!((loud(1.49) - 0.316).abs() < 0.02, "{}", loud(1.49));
    assert!((loud(2.5) - 0.1).abs() < 0.01);
}

#[test]
fn waveforms_match_the_sound() {
    let mut s = Set::new(30);
    let (m, _) = s.place(&counting(), 0.0);
    let waves = Waves::new(s.pool.clone(), quiet());
    let at = Tick::from_seconds;
    let began = Instant::now();
    while waves.get(&m, 0).between(at(2.9), at(2.95)).is_none() {
        assert!(began.elapsed() < Duration::from_secs(10), "it never came");
        std::thread::sleep(Duration::from_millis(5));
    }
    let w = waves.get(&m, 0);
    let height = |a: f64, b: f64| w.between(at(a), at(b)).map(|(lo, hi)| hi - lo).unwrap();
    assert!(height(2.02, 2.08) > 0.5 && height(0.5, 1.8) < 0.02 && height(0.0, 3.0) > 0.5);
}

#[test]
fn images_and_moving_images_open() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("red.png");
    image::RgbaImage::from_pixel(40, 30, image::Rgba([255, 0, 0, 128])).save(&png).unwrap();
    let mut s = Set::new(24);
    let (m, ids) = s.place(&png, 0.0);
    assert_eq!((m.kind, m.size, m.sounds, ids.len()), (MediaKind::Image, (40, 30), 0, 1));
    assert_eq!(s.editor.project().main.end(), Tick::from_seconds(5.0));
    // Smaller than the stage, so it isn't blown up.
    let b = scene::bounds_of(&evaluate(s.editor.project(), Tick::ZERO).drawings);
    assert_eq!((b.width(), b.height()), (40.0, 30.0));
    let gif = dir.path().join("moving.gif");
    let frame = |c: [u8; 4]| image::Frame::from_parts(image::RgbaImage::from_pixel(40, 30, image::Rgba(c)), 0, 0, image::Delay::from_numer_denom_ms(100, 1));
    let mut e = image::codecs::gif::GifEncoder::new(std::fs::File::create(&gif).unwrap());
    e.encode_frames([frame([255, 0, 0, 255]), frame([0, 0, 255, 255])]).unwrap();
    drop(e);
    let (m, _) = s.place(&gif, 0.0);
    assert_eq!((m.kind, m.len), (MediaKind::Video, Tick::from_seconds(0.2)));
}

#[test]
fn files_that_cant_be_used_say_why() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("bad.mp4");
    std::fs::write(&bad, b"this isn't a video").unwrap();
    assert!(media::open(&bad).err().unwrap().contains("kind of file"), "{:?}", media::open(&bad).err());
    assert!(media::open(&dir.path().join("gone.mp4")).err().unwrap().contains("isn't there"));
    // Half a video still opens, or says it can't. Either way nothing crashes.
    let whole = std::fs::read(counting()).unwrap();
    for part in [100, 5000, whole.len() / 2] {
        std::fs::write(&bad, &whole[..part]).unwrap();
        if let Ok(s) = media::open(&bad) {
            let _ = media::describe(&bad, &s);
        }
    }
    // A file that moved along with the project is found next to it.
    let moved = dir.path().join("counting.mp4");
    std::fs::copy(counting(), &moved).unwrap();
    let source = media::open(&moved).unwrap();
    let mut m = media::describe(&moved, &source).unwrap();
    m.path = PathBuf::from("/nowhere/counting.mp4");
    let pool = Pool::new(quiet());
    pool.sync(&[Arc::new(m.clone())], Some(&dir.path().join("Film.live")));
    assert!(pool.wait_for(m.id).is_some());
}

#[test]
fn effects_change_the_sound() {
    use engine::{Target, What};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    wav(&path, 48_000, &tone(440.0, 48_000, 2.0));
    let mut s = Set::new(24);
    let (_, ids) = s.place(&path, 0.0);
    let layer = s.editor.project().main.layers[0].id;
    let add = |s: &mut Set, on: Target, what: What, dials: &[(&str, f32)]| {
        s.editor.run(&Command::AddEffect { on: vec![on], what }).unwrap();
        let effect = s.editor.project().effects(on).unwrap().last().unwrap().id;
        for (key, value) in dials {
            s.editor.run(&Command::SetKnob { on, effect, to: vec![((*key).into(), *value)], frame: 0 }).unwrap();
        }
        effect
    };
    let loud = |heard: &[[f32; 2]], from: f64, c: usize| {
        let part: Vec<[f32; 2]> = heard[(from * 48_000.0) as usize..][..2400].iter().map(|s| [s[c]; 2]).collect();
        loudness(&part) / 0.35355
    };
    let item = Target::Item(ids[0]);
    let pan = add(&mut s, item, What::Pan, &[("place", -100.0)]);
    let h = s.mix(0.0, 2.0);
    assert!((loud(&h, 1.0, 0) - 1.0).abs() < 0.02 && loud(&h, 1.0, 1) < 0.001);
    s.editor.run(&Command::RemoveEffect { on: item, effect: pan }).unwrap();

    let fade = add(&mut s, item, What::Fade, &[("start", 1.0), ("end", 0.0)]);
    let h = s.mix(0.0, 2.0);
    assert!((loud(&h, 0.475, 0) - 0.5).abs() < 0.02 && (loud(&h, 1.5, 0) - 1.0).abs() < 0.02);
    s.editor.run(&Command::RemoveEffect { on: item, effect: fade }).unwrap();

    let low = add(&mut s, item, What::Equalizer, &[("mid", -24.0), ("low", -24.0)]);
    assert!(loud(&s.mix(0.0, 2.0), 1.0, 0) < 0.5);
    s.editor.run(&Command::RemoveEffect { on: item, effect: low }).unwrap();

    let squeeze = add(&mut s, item, What::Compressor, &[("threshold", -40.0), ("ratio", 10.0)]);
    assert!(loud(&s.mix(0.0, 2.0), 1.0, 0) < 0.3);
    s.editor.run(&Command::RemoveEffect { on: item, effect: squeeze }).unwrap();

    // Reverb on the layer carries on after the sound is over, and on the sound it's cut off.
    let ring = add(&mut s, Target::Layer(layer), What::Reverb, &[("strength", 50.0)]);
    let h = s.mix(0.0, 3.0);
    let (early, late) = (loud(&h, 2.05, 0), loud(&h, 2.9, 0));
    assert!(early > 0.005 && late < early, "{early} {late}");
    s.editor.run(&Command::RemoveEffect { on: Target::Layer(layer), effect: ring }).unwrap();
    add(&mut s, item, What::Reverb, &[("strength", 50.0)]);
    let h = s.mix(0.0, 3.0);
    assert!(h[96_100..].iter().all(|s| *s == [0.0; 2]) && loud(&h, 1.0, 0) > 0.1);
}

#[test]
fn a_crossfade_keeps_the_loudness() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b] = [("a.wav", 440.0), ("b.wav", 587.0)].map(|(name, hz)| {
        let path = dir.path().join(name);
        wav(&path, 48_000, &tone(hz, 48_000, 4.0));
        path
    });
    let mut s = Set::new(24);
    let (_, first) = s.place(&a, 0.0);
    let second = |s: f64| Tick::from_seconds(s);
    s.editor.run(&Command::ResizeItem { item: first[0], edge: engine::Edge::End, by: second(-2.0) }).unwrap();
    let (_, next) = s.place(&b, 2.0);
    s.editor.run(&Command::ResizeItem { item: next[0], edge: engine::Edge::Start, by: second(1.0) }).unwrap();
    s.editor.run(&Command::MoveItems { items: vec![next[0]], by: second(-1.0), layers: 0, insert: false }).unwrap();
    s.editor.run(&Command::SetTransition { item: next[0], len: Some(second(1.0)) }).unwrap();
    let h = s.mix(0.0, 4.0);
    for at in [0.5, 1.6, 1.8, 2.0, 2.2, 2.4, 3.0] {
        let loud = loudness(&h[(at * 48_000.0) as usize..][..4800]) / 0.35355;
        assert!((loud - 1.0).abs() < 0.06, "{at}: {loud}");
    }
}

#[test]
fn files_are_found_after_their_folder_moves_to_another_computer() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("From a friend");
    std::fs::create_dir_all(folder.join("Sounds/Loud")).unwrap();
    for f in ["splash.wav", "Sounds/splash.wav", "Sounds/Loud/bang.wav"] {
        std::fs::write(folder.join(f), f).unwrap();
    }
    let found = |path: &str| media::find(std::path::Path::new(path), Some(&folder));
    // From a Mac and from Windows, with one name in two places.
    assert_eq!(found("/Users/someone/Film/Sounds/splash.wav"), folder.join("Sounds").join("splash.wav"));
    assert_eq!(found(r"C:\Users\someone\Film\Sounds\Loud\bang.wav"), folder.join("Sounds").join("Loud").join("bang.wav"));
    assert_eq!(found("/Users/someone/Desktop/splash.wav"), folder.join("splash.wav"));
    // Never outside the project's folder.
    std::fs::write(dir.path().join("secret.wav"), "").unwrap();
    assert_eq!(found("/x/../secret.wav"), std::path::Path::new("/x/../secret.wav"));
    // One that's still where it was stays there.
    let here = folder.join("splash.wav");
    assert_eq!(media::find(&here, Some(dir.path())), here);
}

/// Macs often let a program have only 256 files open. The limit is for a whole program, so this
/// starts itself again with a lower one.
#[cfg(unix)]
#[test]
fn a_project_can_have_more_files_than_can_be_open_at_once() {
    if std::env::var_os("FEW_FILES").is_none() {
        let me = std::env::current_exe().unwrap();
        let args = ["--exact", "a_project_can_have_more_files_than_can_be_open_at_once", "--nocapture"];
        let run = std::process::Command::new("sh").args(["-c", "ulimit -n 256 && exec \"$0\" \"$@\""]).arg(me).args(args).env("FEW_FILES", "1").output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("0.wav");
    wav(&first, 8000, &tone(440.0, 8000, 0.1));
    let about = media::describe(&first, &media::open(&first).unwrap()).unwrap();
    let all: Vec<Arc<Media>> = (0..1500)
        .map(|n| {
            let path = dir.path().join(format!("{n}.wav"));
            if n > 0 {
                std::fs::copy(&first, &path).unwrap();
            }
            Arc::new(Media { id: Id::new(), path, ..about.clone() })
        })
        .collect();
    let pool = Pool::new(quiet());
    pool.sync(&all, None);
    let lost = all.iter().filter(|m| pool.wait_for(m.id).is_none()).count();
    assert_eq!(lost, 0, "files that couldn't be opened");
}
