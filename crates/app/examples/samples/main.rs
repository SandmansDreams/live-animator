//! Makes a sample project for each milestone, to open in the app and try things on.
//!
//! `cargo run --release --example samples -- <folder with the video, songs and pictures> <where to put them> [M5]`

mod blends;
mod moon;
mod paper;
mod pixels;
mod tune;

use engine::effects::What;
use engine::title::{Title, Words};
use engine::*;
use geom::{Path, Vec2};
use std::path::{Path as File, PathBuf};

const VIDEO: &str = "The Goose Splosion.mov";
const STEMS: &str = "On The Inside Stems005/On The Inside Revist";
/// The song runs at 175 beats a minute, and every beat is a whole number of ticks.
const BEAT: i64 = Tick::PER_SECOND * 60 / 175;
/// Where the samples start in the song. The drop comes four bars later.
const SONG_FROM: i64 = 36;
/// The frame of the video where everything goes up, and so has to land on the drop.
const BURST: i64 = 150;

fn main() {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(from), Some(to)) = (args.next(), args.next()) else {
        eprintln!("Usage: samples <folder with the files> <folder to put the projects in>");
        std::process::exit(1);
    };
    std::fs::create_dir_all(&to).unwrap();
    let sounds = to.join("The Moon Slipped sounds");
    tune::save(&sounds);
    // One can be made by itself, which doesn't need the files.
    let only = args.next().map(|n| n.to_string_lossy().into_owned());
    let all: [(&str, &dyn Fn() -> Project); 9] = [
        ("M1 Timeline", &timeline),
        ("M2 Drawing", &drawing),
        ("M3 Video and audio", &|| video(&from)),
        ("M4 Effects and titles", &|| effects(&from)),
        ("M5 The Moon Slipped", &|| moon::film(&sounds)),
        ("M6 Guides and names", &guides),
        ("M7a Blend modes", &blends::street),
        ("M7b Shadows and pivots", &paper::windmill),
        ("M15a Pixel brushes", &pixels::campfire),
    ];
    for (name, make) in all.into_iter().filter(|(name, _)| only.as_ref().is_none_or(|o| name.starts_with(o))) {
        let project = make();
        let path = to.join(format!("{name}.live"));
        file::save(&project, &path).unwrap();
        assert_eq!(file::open(&path).unwrap(), project, "{name} came back different");
        println!("{}", path.display());
    }
}

fn rate() -> Rate {
    Rate::whole(24).unwrap()
}
fn f(n: i64) -> Tick {
    rate().frames(n)
}
fn bar(n: i64) -> Tick {
    Tick(n * 4 * BEAT)
}
fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}
fn color(c: u32) -> Paint {
    Paint::Color(rgb(c))
}
fn rgb(c: u32) -> Color {
    Color([(c >> 16) as u8, (c >> 8) as u8, c as u8, 255])
}
fn polygon(points: &[(f32, f32)]) -> Path {
    let mut p = Path::new();
    for (n, (x, y)) in points.iter().enumerate() {
        if n == 0 { p.move_to(v(*x, *y)) } else { p.line_to(v(*x, *y)) };
    }
    p.close();
    p
}

struct Making(Editor);

impl Making {
    /// Starts with one layer.
    fn new(first: &str, background: u32) -> Making {
        let mut m = Making(Editor::new(Project::new(rate(), (1920, 1080))));
        m.run(Command::SetBackground(rgb(background)));
        let layer = m.0.project().main.layers[0].id;
        m.run(Command::RenameLayer { layer, name: first.into() });
        m
    }
    fn done(self) -> Project {
        (**self.0.project()).clone()
    }
    fn run(&mut self, c: Command) -> Vec<Id> {
        match self.0.run(&c) {
            Ok(done) => done.items,
            Err(why) => panic!("{}: {}", c.name(), why.0),
        }
    }
    fn first(&self) -> Id {
        self.0.project().main.layers[0].id
    }
    /// A new layer on top of the others.
    fn layer(&mut self, name: &str) -> Id {
        self.run(Command::AddLayer { beside: None, below: false, guide: false });
        let layer = self.first();
        self.run(Command::RenameLayer { layer, name: name.into() });
        layer
    }
    /// A new layer under the others.
    fn under(&mut self, name: &str) -> Id {
        let layer = self.layer(name);
        let to = self.0.project().main.layers.len() - 1;
        self.run(Command::MoveLayer { layer, to });
        layer
    }
    fn item(&self, id: Id) -> &Item {
        self.0.project().main.item(id).unwrap().1
    }
    fn cel(&mut self, layer: Id, frame: i64, hold: i64, shapes: Vec<Shape>) -> Id {
        self.run(Command::Draw { layer, frame, hold, shapes });
        self.0.project().main.layer(layer).unwrap().item_at(f(frame)).unwrap().id
    }
    fn swatch(&mut self, name: &str, c: u32) -> Paint {
        let s = Swatch { locked: true, ..Swatch::new(name, rgb(c)) };
        self.run(Command::AddSwatch(s.clone()));
        s.paint()
    }
    fn hold(&mut self, item: Id, frames: i64) {
        let by = f(frames) - self.item(item).len;
        self.run(Command::ResizeItem { item, edge: Edge::End, by });
    }
    /// Makes a scene, names it, and returns the scene and the instance left in place of the items.
    fn scene(&mut self, items: Vec<Id>, name: &str) -> (Id, Id) {
        let instance = self.run(Command::MakeScene(items))[0];
        let scene = self.item(instance).instance().unwrap().scene;
        self.run(Command::RenameScene { scene, name: name.into() });
        (scene, instance)
    }
    /// Tweens an item through places, given as how far to shift, scale and turn it from where it is.
    fn tween(&mut self, item: Id, keys: &[(i64, (f32, f32), f32, f32, Ease)]) {
        self.run(Command::Tween(vec![item]));
        let start = rate().frame_at(self.item(item).start);
        let rest = self.item(item).motion().unwrap().keys[0].place;
        for (at, (x, y), scale, turn, ease) in keys {
            let frame = start + at;
            let has = self.item(item).motion().unwrap().keys.iter().any(|k| k.at == f(*at));
            if !has {
                self.run(Command::AddKey { item, frame });
            }
            let place = Place { at: v(rest.at.x + x, rest.at.y + y), scale: v(*scale, *scale), turn: *turn, skew: 0.0 };
            self.run(Command::SetPlaces { places: vec![(item, place)], frame });
            self.run(Command::SetEase { item, frame, ease: *ease });
        }
    }
    /// Part of a media file, filling `[at, to)` on a layer.
    fn clip(&mut self, m: &Media, layer: Id, (at, to): (Tick, Tick), from: Tick, speed: f64) -> Id {
        let item = self.run(Command::PlaceMedia { media: vec![m.clone()], layer, at, skip: from, onto: Onto::Overwrite })[0];
        let len = Tick(((to - at).0 as f64 * speed).round() as i64);
        let by = len - self.item(item).len;
        self.run(Command::ResizeItem { item, edge: Edge::End, by });
        if speed != 1.0 {
            self.run(Command::SetSpeed { items: vec![item], speed });
        }
        assert_eq!((self.item(item).start, self.item(item).end()), (at, to), "{} is the wrong length", m.name);
        item
    }
    /// Adds an effect with some of its values set. More than one value is a set of keyframes.
    fn effect(&mut self, on: Target, what: What, values: &[(&str, &[(i64, f32)])]) {
        self.run(Command::AddEffect { on: vec![on], what });
        let effect = self.0.project().effects(on).unwrap().last().unwrap().id;
        for (key, marks) in values {
            assert!(what.about().knob(key).is_some(), "there's no {key}");
            for (frame, value) in *marks {
                if marks.len() > 1 {
                    self.run(Command::KeyKnob { on, effect, keys: vec![(*key).into()], frame: *frame, set: true });
                }
                self.run(Command::SetKnob { on, effect, to: vec![((*key).into(), *value)], frame: *frame });
            }
        }
    }
    fn title(&mut self, layer: Id, (from, to): (i64, i64), at: Vec2, words: Words) -> Id {
        let item = self.run(Command::PlaceTitle { layer, frame: from, at, words })[0];
        self.hold(item, to - from);
        item
    }
}

/// Letters as plain shapes, with their middle at `at`.
fn letters(text: &str, size: f32, at: Vec2, paint: Paint) -> Vec<Shape> {
    let title = Title::new(&Words { bold: true, paint, ..Words::new(text, size) }, Vec2::ZERO);
    let by = at - title.bounds().center();
    title.drawing().shapes().iter().map(|s| s.transformed(&geom::Affine::translate(by.x, by.y))).collect()
}

/// A film countdown, made of nothing but cels.
fn timeline() -> Project {
    const LEN: i64 = 144;
    let mut m = Making::new("Backdrop (one hold)", 0xE8_E1D0);
    let (cx, cy) = (960.0, 540.0);
    let ink = color(0x2B_2622);
    let backdrop = m.first();
    let ring = |r: f32| Shape::line(Path::ellipse(cx, cy, r, r), ink.clone(), 10.0);
    let cross = [Path::line(v(0.0, cy), v(1920.0, cy)), Path::line(v(cx, 0.0), v(cx, 1080.0))].map(|p| Shape::line(p, ink.clone(), 5.0));
    m.cel(backdrop, 0, LEN, cross.into_iter().chain([ring(400.0), ring(440.0)]).collect());

    let sweep = m.layer("Sweep (loose cels)");
    for n in 0..60 {
        let part = (n % 12 + 1) as f32 / 12.0;
        let mut points = vec![(cx, cy)];
        for k in 0..=60 {
            let a = (part * k as f32 / 60.0 - 0.25) * std::f32::consts::TAU;
            points.push((cx + 395.0 * a.cos(), cy + 395.0 * a.sin()));
        }
        m.cel(sweep, n * 2, 2, vec![Shape::fill(polygon(&points), color(0xC9_BDA3))]);
    }

    let numbers = m.layer("Numbers (held cels)");
    for (n, text) in ["5", "4", "3", "2", "1", "GO!"].iter().enumerate() {
        m.cel(numbers, n as i64 * 24, 24, letters(text, 520.0, v(cx, cy), ink.clone()));
    }

    let dirt = m.layer("Film dirt (frame group)");
    let mut chance = fastrand::Rng::with_seed(7);
    let mut cels = Vec::new();
    for n in 0..LEN / 2 {
        let x = chance.f32() * 1920.0;
        let mut shapes = vec![Shape::line(Path::line(v(x, 0.0), v(x + 12.0, 1080.0)), color(0xA3_9883), 3.0)];
        for _ in 0..5 {
            let r = 3.0 + chance.f32() * 9.0;
            shapes.push(Shape::fill(Path::ellipse(chance.f32() * 1920.0, chance.f32() * 1080.0, r, r * 0.7), ink.clone()));
        }
        cels.push(m.cel(dirt, n * 2, 2, shapes));
    }
    m.run(Command::Group(cels));

    let hidden = m.layer("Hidden (click its eye)");
    let mut found = vec![Shape::fill(Path::rounded_rect(560.0, 850.0, 800.0, 160.0, 40.0), color(0xD9_3025))];
    found.extend(letters("You found me!", 90.0, v(cx, 930.0), color(0xFF_FFFF)));
    m.cel(hidden, 0, LEN, found);
    m.run(Command::HideLayer { layer: hidden, hidden: true });
    m.done()
}

const WALK: i64 = 16;
/// How far the goose's foot travels while it's on the ground, before scaling.
const STEP: f32 = 180.0;

/// One leg, `phase` of the way through a step cycle.
fn leg(phase: f32, hip: Vec2, paint: Paint) -> Vec<Shape> {
    let phase = phase.rem_euclid(1.0);
    let (x, lift) = if phase < 0.5 {
        (STEP * (0.5 - phase * 2.0), 0.0)
    } else {
        let q = phase * 2.0 - 1.0;
        (STEP * (q - 0.5), 60.0 * (q * std::f32::consts::PI).sin())
    };
    let foot = v(hip.x + x, 900.0 - lift);
    // Both halves of the leg are the same length, and a bird's knee points back.
    let (middle, along) = (hip.lerp(foot, 0.5), foot - hip);
    let out = (112.0f32.powi(2) - (along.length() / 2.0).powi(2)).max(0.0).sqrt();
    let back = along.perp().normalized();
    let back = if back.x > 0.0 { v(-back.x, -back.y) } else { back };
    let knee = v(middle.x + back.x * out, middle.y + back.y * out);
    let mut line = Path::new();
    line.move_to(hip).line_to(knee).line_to(foot);
    let toes = polygon(&[(foot.x - 14.0, foot.y - 14.0), (foot.x + 78.0, foot.y + 6.0), (foot.x + 60.0, foot.y + 16.0), (foot.x - 18.0, foot.y + 14.0)]);
    vec![Shape::line(line, paint.clone(), 20.0), Shape::fill(toes, paint)]
}

/// A goose out for a walk.
fn drawing() -> Project {
    const LEN: i64 = 240;
    let mut m = Making::new("Ground", 0xA9_DCF0);
    let grass = m.swatch("Grass", 0x6F_B34F);
    let feathers = m.swatch("Goose", 0xFB_FAF5);
    let orange = m.swatch("Beak and feet", 0xF2_8C28);
    let cap = m.swatch("Cap", 0xD9_3025);

    let ground = m.first();
    m.cel(ground, 0, LEN, vec![
        Shape::fill(Path::ellipse(420.0, 980.0, 700.0, 300.0), grass.clone()),
        Shape::fill(Path::ellipse(1500.0, 1000.0, 800.0, 240.0), grass.clone()),
        Shape::fill(Path::rect(-20.0, 860.0, 1960.0, 240.0), grass),
        // This one cuts a hole in the grass.
        Shape::fill(Path::ellipse(520.0, 1000.0, 260.0, 34.0), color(0x2F_6FDE)),
    ]);

    let clouds = m.layer("Cloud (a scene)");
    let puffs = [(0.0, 0.0, 90.0), (90.0, -30.0, 110.0), (190.0, 0.0, 85.0), (90.0, 25.0, 130.0)];
    let cloud = m.cel(clouds, 0, LEN, puffs.iter().map(|(x, y, r)| Shape::fill(Path::ellipse(500.0 + x, 230.0 + y, *r, r * 0.6), color(0xFF_FFFF))).collect());
    let (cloud, near) = m.scene(vec![cloud], "Cloud");
    m.tween(near, &[(0, (0.0, 0.0), 1.0, 0.0, Ease::Even), (LEN - 1, (260.0, 0.0), 1.0, 0.0, Ease::Even)]);
    let far = m.layer("The same scene again");
    let far = m.run(Command::PlaceScene { scene: cloud, layer: far, frame: 0, at: v(1200.0, 330.0) })[0];
    m.tween(far, &[(0, (0.0, 0.0), 0.6, 0.0, Ease::Even), (LEN - 1, (130.0, 0.0), 0.6, 0.0, Ease::Even)]);

    let sun = m.layer("Sun (eased tween)");
    let star = m.cel(sun, 0, LEN, vec![Shape::fill(Path::star(1640.0, 210.0, 130.0, 90.0, 12), color(0xF9_C846)), Shape::fill(Path::ellipse(1640.0, 210.0, 70.0, 70.0), color(0xF2_6430))]);
    m.tween(star, &[(0, (0.0, 0.0), 1.0, 0.0, Ease::Both), (60, (0.0, 0.0), 1.35, 180.0, Ease::Both), (120, (0.0, 0.0), 1.0, 360.0, Ease::Both), (180, (0.0, 0.0), 1.35, 540.0, Ease::Both), (LEN - 1, (0.0, 0.0), 1.0, 720.0, Ease::Even)]);

    let ball = m.layer("Ball (frame by frame)");
    let (floor, r, pull) = (900.0f32, 46.0f32, 2.2f32);
    let (mut height, mut speed, mut x) = (560.0f32, 0.0f32, 1180.0f32);
    let mut frame = 0;
    while frame < 130 {
        let landing = height <= 0.0;
        // Flat as it lands, long while it's fast.
        let (w, h) = if landing { (1.3, 0.7) } else { let s = 1.0 + speed.abs() / 160.0; (1.0 / s, s) };
        let y = floor - height.max(0.0) - r * h;
        m.cel(ball, frame, 1, vec![Shape::fill(Path::ellipse(x, y, r * w, r * h), color(0x7E_57C2)), Shape::fill(Path::ellipse(x - r * w * 0.35, y - r * h * 0.4, r * 0.2 * w, r * 0.16 * h), color(0xFF_FFFF))]);
        if landing {
            speed = -speed.abs() * 0.76;
            height = 0.01;
        }
        speed += pull;
        height -= speed;
        x += 4.2;
        frame += 1;
    }
    m.cel(ball, frame, LEN - frame, vec![Shape::fill(Path::ellipse(x, floor - r, r, r), color(0x7E_57C2)), Shape::fill(Path::ellipse(x - r * 0.35, floor - r * 1.4, r * 0.2, r * 0.16), color(0xFF_FFFF))]);

    // The legs are a scene in the goose, which is a scene too.
    let walk = m.layer("Goose (nested scene)");
    let mut legs = Vec::new();
    for n in 0..WALK / 2 {
        let phase = n as f32 * 2.0 / WALK as f32;
        let mut shapes = leg(phase + 0.5, v(915.0, 712.0), color(0xB8_6414));
        shapes.extend(leg(phase, v(945.0, 716.0), orange.clone()));
        legs.push(m.cel(walk, n * 2, 2, shapes));
    }
    let (_, legs) = m.scene(legs, "Goose legs");
    let top = m.layer("Body");
    let mut dome = Path::new();
    dome.move_to(v(1036.0, 378.0)).cubic_to(v(1038.0, 290.0), v(1160.0, 290.0), v(1164.0, 378.0)).close();
    let black = color(0x1C_1C1C);
    let body = m.cel(top, 0, WALK, vec![
        Shape::fill(polygon(&[(800.0, 570.0), (690.0, 520.0), (800.0, 680.0)]), feathers.clone()),
        Shape::fill(Path::ellipse(940.0, 620.0, 175.0, 112.0), feathers.clone()),
        Shape::fill(polygon(&[(1000.0, 560.0), (1062.0, 400.0), (1136.0, 400.0), (1106.0, 640.0)]), feathers.clone()),
        Shape::fill(Path::ellipse(1100.0, 390.0, 66.0, 62.0), feathers),
        Shape::fill(polygon(&[(1150.0, 372.0), (1262.0, 408.0), (1146.0, 432.0)]), orange),
        Shape::fill(Path::ellipse(915.0, 610.0, 105.0, 58.0), color(0xDA_D8CE)),
        Shape::fill(dome, cap.clone()),
        Shape::fill(Path::rounded_rect(976.0, 362.0, 90.0, 18.0, 9.0), cap),
        Shape::fill(Path::rounded_rect(1086.0, 380.0, 84.0, 30.0, 10.0), black),
    ]);
    let bob = |at: i64, y: f32| (at, (0.0, y), 1.0, y * 0.12, Ease::Both);
    m.tween(body, &[bob(0, 0.0), bob(4, -16.0), bob(8, 0.0), bob(12, -16.0), bob(WALK - 1, -4.0)]);
    let (_, goose) = m.scene(vec![body, legs], "Goose");
    let (row, _) = m.0.project().main.item(goose).unwrap();
    let spare = m.0.project().main.layers[1 - row].id;
    m.run(Command::DeleteLayer(spare));
    let layer = m.first();
    m.run(Command::RenameLayer { layer, name: "Goose (nested scene)".into() });
    m.hold(goose, LEN);
    // As far as its feet carry it, so they don't slide.
    let (scale, frames) = (0.47, (LEN - 1) as f32);
    let far = STEP / (WALK as f32 / 2.0) * scale * frames;
    m.tween(goose, &[(0, (-1230.0, 155.0), scale, 0.0, Ease::Even), (LEN - 1, (far - 1230.0, 155.0), scale, 0.0, Ease::Even)]);
    m.done()
}

/// The goose again, with a guide to work from and a group with a name.
fn guides() -> Project {
    let mut m = Making(Editor::new(drawing()));
    let main = m.0.project().main.clone();
    let (ball, len) = (main.layers.iter().find(|l| l.name.starts_with("Ball")).unwrap(), rate().frame_at(main.end()));
    let group = m.run(Command::Group(ball.items.iter().map(|i| i.id).collect()))[0];
    m.run(Command::RenameGroup { item: group, name: "Bounce".into() });
    m.run(Command::RenameLayer { layer: ball.id, name: "Ball (a named group)".into() });

    m.run(Command::AddLayer { beside: None, below: false, guide: true });
    let guide = m.first();
    m.run(Command::RenameLayer { layer: guide, name: "Notes".into() });
    let blue = color(0x2F_6FDE);
    let mut notes = vec![Shape::line(Path::line(v(0.0, 900.0), v(1920.0, 900.0)), blue.clone(), 4.0), Shape::line(Path::line(v(0.0, 575.0), v(1920.0, 575.0)), blue.clone(), 4.0)];
    notes.extend(letters("Guide layer: you see this, an export doesn't", 44.0, v(960.0, 80.0), blue.clone()));
    notes.extend(letters("feet stay on this line", 30.0, v(300.0, 930.0), blue));
    // Two seconds longer than the film, which still ends when the art does.
    m.cel(guide, 0, len + 48, notes);
    m.done()
}

fn read(folder: &File, name: &str) -> Media {
    let path = folder.join(name).canonicalize().unwrap_or_else(|e| panic!("{name}: {e}"));
    media::describe(&path, &media::open(&path).unwrap()).unwrap()
}

/// Sixteen bars of the song, with each stem on a layer of its own under the pictures.
fn song(m: &mut Making, from: &File) -> Vec<(Id, Id)> {
    let stems = [("kicksnare", "Kick and snare"), ("Basses Summed", "Bass"), ("melodic", "Melody"), ("Perc", "Percussion")];
    stems.iter().map(|(file, name)| {
        let layer = m.under(name);
        let clip = m.clip(&read(from, &format!("{STEMS} {file}.wav")), layer, (bar(0), bar(16)), bar(SONG_FROM), 1.0);
        (layer, clip)
    }).collect()
}

/// The goose, cut to the song.
fn video(from: &File) -> Project {
    let mut m = Making::new("Goose", 0x00_0000);
    let goose = read(from, VIDEO);
    let layer = m.first();
    m.clip(&goose, layer, (bar(0), bar(4)), f(BURST) - bar(4), 1.0);
    m.clip(&goose, layer, (bar(4), bar(8)), f(BURST), 0.5);
    m.clip(&goose, layer, (bar(8), bar(9)), f(45), 1.0);
    m.clip(&goose, layer, (bar(10), bar(11)), f(26), 2.0);
    m.clip(&goose, layer, (bar(14), bar(16)), f(221), 0.65);

    let pictures = m.layer("Pictures");
    for (n, name) in [(9, "Kinetik.png"), (11, "V3.png"), (12, "Kirby Stress Ball.png")] {
        m.clip(&read(from, name), pictures, (bar(n), bar(if n == 12 { 14 } else { n + 1 })), Tick::ZERO, 1.0);
    }

    // Two bars of video as single frames, with sparks drawn around the goose.
    let frames = m.layer("Drawn over frames");
    let (first, last) = (rate().nearest(bar(12)), rate().nearest(bar(14)));
    let part = m.clip(&goose, frames, (f(first), f(last)), f(45), 1.0);
    m.run(Command::BreakIntoFrames(vec![part]));
    let mut chance = fastrand::Rng::with_seed(3);
    for frame in first..last {
        let shapes = (0..9).map(|_| {
            let (a, d, r) = (chance.f32() * std::f32::consts::TAU, 380.0 + chance.f32() * 120.0, 14.0 + chance.f32() * 26.0);
            let paint = color([0xF9_C846, 0xF2_6430, 0xD9_3025][chance.usize(0..3)]);
            Shape::fill(Path::star(960.0 + d * 1.5 * a.cos(), 540.0 + d * a.sin(), r, r * 0.4, 5), paint)
        });
        let shapes = shapes.collect();
        m.run(Command::Draw { layer: frames, frame, hold: 1, shapes });
    }

    let song = song(&mut m, from);
    let bass = song[1].1;
    // Creeps in under the build-up, then hits.
    let levels = vec![Level { at: bar(0), db: -40.0 }, Level { at: bar(4) - Tick(BEAT), db: -10.0 }, Level { at: bar(4), db: 0.0 }, Level { at: bar(15), db: 0.0 }, Level { at: bar(16), db: Level::SILENT }];
    m.run(Command::SetLevels { item: bass, levels });
    m.run(Command::Link(song.iter().map(|s| s.1).collect()));
    m.done()
}

/// The same song, with everything thrown at it.
fn effects(from: &File) -> Project {
    let mut m = Making::new("Shots", 0x00_0000);
    let goose = read(from, VIDEO);
    let shots = m.first();
    let frame = |bars: i64| rate().nearest(bar(bars));
    let on = Target::Item;

    let fly = m.clip(&goose, shots, (bar(0), bar(2)), f(22), 1.0);
    m.effect(on(fly), What::Color, &[("warmth", &[(0, 45.0)]), ("contrast", &[(0, 25.0)])]);
    m.effect(on(fly), What::Position, &[("size", &[(0, 100.0), (frame(2), 125.0)])]);
    m.run(Command::SetFade { item: fly, edge: Edge::Start, len: Tick(2 * BEAT) });

    let fall = m.clip(&goose, shots, (bar(2), bar(4)), f(BURST) - bar(2), 1.0);
    m.effect(on(fall), What::Color, &[("warmth", &[(0, -60.0)]), ("saturation", &[(0, 40.0)])]);
    m.effect(on(fall), What::Blur, &[("size", &[(frame(2), 0.0), (frame(4) - 12, 0.0), (frame(4) - 1, 24.0)])]);

    let burst = m.clip(&goose, shots, (bar(4), bar(8)), f(BURST), 0.5);
    let hit = frame(4) + 1;
    m.effect(on(burst), What::Color, &[("warmth", &[(0, 70.0)]), ("hue", &[(0, -22.0)]), ("contrast", &[(0, 40.0)]), ("brightness", &[(hit, 50.0), (hit + 8, -18.0)])]);
    // A shake that dies down.
    let shake: Vec<(i64, f32)> = (0..12).map(|n| (hit + n * 2, 60.0 * (1.0 - n as f32 / 11.0) * if n % 2 == 0 { 1.0 } else { -1.0 })).collect();
    let nod: Vec<(i64, f32)> = shake.iter().map(|(at, by)| (*at, by * 0.6)).collect();
    m.effect(on(burst), What::Position, &[("size", &[(0, 112.0)]), ("x", &shake), ("y", &nod)]);
    m.effect(on(burst), What::Glow, &[("strength", &[(hit, 200.0), (hit + 12, 40.0), (frame(8), 20.0)]), ("size", &[(0, 70.0)])]);

    let shot = |m: &mut Making, name: &str, bars: (i64, i64), size: (f32, f32), y: (f32, f32)| {
        let item = m.clip(&read(from, name), shots, (bar(bars.0), bar(bars.1)), Tick::ZERO, 1.0);
        let (a, b) = (frame(bars.0) + 1, frame(bars.1));
        m.effect(on(item), What::Position, &[("size", &[(a, size.0), (b, size.1)]), ("y", &[(a, y.0), (b, y.1)])]);
        item
    };
    let kinetik = shot(&mut m, "Kinetik.png", (8, 10), (185.0, 230.0), (300.0, 420.0));
    m.effect(on(kinetik), What::Glow, &[("strength", &[(0, 90.0)]), ("least", &[(0, 35.0)])]);
    let troll = shot(&mut m, "V3.png", (10, 12), (150.0, 115.0), (0.0, 0.0));
    m.effect(on(troll), What::Glow, &[("strength", &[(0, 120.0)]), ("size", &[(0, 60.0)])]);
    let kirby = shot(&mut m, "Kirby Stress Ball.png", (12, 14), (190.0, 200.0), (0.0, 0.0));
    m.effect(on(kirby), What::Color, &[("hue", &[(frame(12) + 1, -180.0), (frame(14), 180.0)]), ("saturation", &[(0, 30.0)])]);
    let crater = m.clip(&goose, shots, (bar(14), bar(16)), f(221), 0.65);
    m.effect(on(crater), What::Blur, &[("size", &[(frame(14) + 1, 0.0), (frame(16), 30.0)])]);
    m.run(Command::SetFade { item: crater, edge: Edge::End, len: Tick(3 * BEAT) });
    for item in [fall, kinetik, troll, kirby, crater] {
        m.run(Command::SetTransition { item, len: Some(Tick(2 * BEAT)) });
    }

    let titles = m.layer("Titles");
    let white = |text: &str, size| Words { bold: true, paint: color(0xFF_FFFF), ..Words::new(text, size) };
    let name = m.title(titles, (frame(1), frame(4) - 6), v(960.0, 880.0), white("THE GOOSE SPLOSION", 150.0));
    m.effect(on(name), What::Glow, &[("strength", &[(0, 120.0)]), ("size", &[(0, 40.0)])]);
    let end = m.title(titles, (frame(14) + 6, frame(16)), v(960.0, 300.0), white("honk.", 220.0));
    m.effect(on(end), What::Position, &[("size", &[(frame(14) + 6, 80.0), (frame(16), 110.0)])]);
    for item in [name, end] {
        for edge in [Edge::Start, Edge::End] {
            m.run(Command::SetFade { item, edge, len: f(12) });
        }
    }

    m.effect(Target::Layer(shots), What::Color, &[("contrast", &[(0, 10.0)])]);
    m.effect(Target::Timeline(None), What::Grain, &[("strength", &[(0, 18.0)])]);
    m.effect(Target::Timeline(None), What::Vignette, &[]);

    let song = song(&mut m, from);
    let layer = |n: usize| Target::Layer(song[n].0);
    m.effect(layer(0), What::Compressor, &[("threshold", &[(0, -24.0)]), ("makeup", &[(0, 2.0)])]);
    // Muffled until the drop.
    m.effect(layer(1), What::Equalizer, &[("low", &[(0, -24.0), (hit - 4, -10.0), (hit, 2.0)]), ("high", &[(0, -24.0), (hit - 4, -12.0), (hit, 0.0)])]);
    m.effect(layer(2), What::Reverb, &[("strength", &[(0, 45.0)]), ("length", &[(0, 3.5)])]);
    let sway: Vec<(i64, f32)> = (0..=16).map(|n| (frame(n), if n % 2 == 0 { -70.0 } else { 70.0 })).collect();
    m.effect(layer(3), What::Pan, &[("place", &sway)]);
    m.effect(layer(3), What::Volume, &[("level", &[(0, -3.0)])]);
    for (_, clip) in &song {
        m.run(Command::SetFade { item: *clip, edge: Edge::End, len: bar(1) });
    }
    m.done()
}
