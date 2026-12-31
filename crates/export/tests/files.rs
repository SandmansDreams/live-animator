//! Exports small projects and reads the files back.

use engine::*;
use export::{Job, Progress, Quality, Stopped, What};
use filmcraft_media::FrameRequest;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const STAGE: (u32, u32) = (640, 360);
const RED: Color = Color([230, 20, 20, 255]);
const BLUE: Color = Color([20, 40, 230, 255]);

/// Three seconds at 30 fps. Each picture has its number along the bottom as black and white
/// blocks, and there's a beep every two seconds.
fn counting() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../media/tests/files/counting.mp4")
}
fn number(rgba: &[u8], (w, h): (u32, u32)) -> i64 {
    let (w, h) = (w as usize, h as usize);
    let block = w as f32 * 60.0 / 1920.0;
    let y = h - (h as f32 * 30.0 / 1080.0) as usize;
    (0..16).map(|b| i64::from(rgba[(y * w + ((b as f32 + 0.5) * block) as usize) * 4] > 128) << b).sum()
}

struct Set {
    editor: Editor,
    dir: tempfile::TempDir,
}

impl Set {
    fn new() -> Set {
        Set { editor: Editor::new(Project::new(Rate::whole(30).unwrap(), STAGE)), dir: tempfile::tempdir().unwrap() }
    }
    /// The one at the bottom.
    fn layer(&self) -> Id {
        self.editor.project().main.layers.last().unwrap().id
    }
    fn run(&mut self, c: Command) -> Vec<Id> {
        self.editor.run(&c).unwrap().items
    }
    /// A rectangle on a new layer of its own.
    fn block(&mut self, area: [f32; 4], color: Color, from: i64, frames: i64) -> (Id, Id) {
        self.run(Command::AddLayer { beside: None, below: false, guide: false });
        let layer = self.editor.project().main.layers[0].id;
        let [x, y, w, h] = area;
        let shape = Shape::fill(geom::Path::rect(x, y, w, h), Paint::Color(color));
        self.run(Command::Draw { layer, frame: from, hold: frames, shapes: vec![shape] });
        let project = self.editor.project();
        (layer, project.main.layer(layer).unwrap().items[0].id)
    }
    fn video(&mut self, at: i64) -> Vec<Id> {
        let source = media::open(&counting()).unwrap();
        let m = media::describe(&counting(), &source).unwrap();
        let (layer, at) = (self.layer(), self.editor.project().rate.frames(at));
        self.run(Command::PlaceMedia { media: vec![m], layer, at, skip: Tick::ZERO, onto: Onto::FreeSpace })
    }
    fn job(&self, what: What, name: &str, hidden: bool) -> Job {
        Job { project: self.editor.project().clone(), saved: None, which: None, area: None, hidden, what, to: self.dir.path().join(name) }
    }
    fn make(&self, what: What, name: &str) -> PathBuf {
        let job = self.job(what, name, false);
        export::run(&job, &Progress::default()).unwrap();
        job.to
    }
}

const MP4: What = What::Mp4 { size: STAGE, quality: Quality::Best };

fn frame(source: &media::SharedSource, n: i64) -> (Vec<u8>, (u32, u32)) {
    let at = Rate::whole(30).unwrap().frames(n).0 + Tick::PER_SECOND / 100;
    let f = source.video_frame(FrameRequest::full(filmcraft_time::Tick(at))).unwrap();
    (f.to_rgba8().to_vec(), (f.width, f.height))
}
fn at(p: &[u8], size: (u32, u32), x: u32, y: u32) -> [u8; 3] {
    let n = ((y * size.0 + x) * 4) as usize;
    [p[n], p[n + 1], p[n + 2]]
}
fn near(a: [u8; 3], b: Color, off: u8) -> bool {
    a.iter().zip(b.0).all(|(a, b)| a.abs_diff(b) <= off)
}
/// When the sound first gets loud, in seconds.
fn first_beep(samples: &[f32], rate: f64) -> f64 {
    samples.iter().position(|s| s.abs() > 0.05).unwrap() as f64 / rate
}

#[test]
fn an_mp4_has_every_frame_and_its_sound_in_the_right_place() {
    let mut s = Set::new();
    s.video(15);
    let original = media::open(&counting()).unwrap();
    let beep = first_beep(&original.audio_stream(0, 0, 48_000 * 3, 48_000).unwrap().channels[0], 48_000.0);
    let source = media::open(&s.make(MP4, "a.mp4")).unwrap();
    let info = source.info();
    assert_eq!(info.video.as_ref().unwrap().frame_rate.as_f64(), 30.0);
    assert!((info.duration.0 as f64 / Tick::PER_SECOND as f64 - 3.5).abs() < 0.03, "{:?}", info.duration);
    for n in [15, 16, 17, 40, 75, 76, 103, 104] {
        let (p, size) = frame(&source, n);
        assert_eq!(size, STAGE);
        assert_eq!(number(&p, size), n - 15, "frame {n}");
    }
    let sound = source.audio_stream(0, 0, 48_000 * 3, 48_000).unwrap();
    let heard = first_beep(&sound.channels[0], 48_000.0);
    assert!((heard - beep - 0.5).abs() < 0.004, "{heard} and not {}", beep + 0.5);
}

#[test]
fn colors_come_back_the_same() {
    let mut s = Set::new();
    s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 20);
    s.block([400.0, 50.0, 100.0, 200.0], BLUE, 0, 20);
    let source = media::open(&s.make(MP4, "a.mp4")).unwrap();
    let (p, size) = frame(&source, 10);
    assert!(near(at(&p, size, 200, 150), RED, 8), "{:?}", at(&p, size, 200, 150));
    assert!(near(at(&p, size, 450, 150), BLUE, 8), "{:?}", at(&p, size, 450, 150));
    assert!(near(at(&p, size, 20, 20), Color::WHITE, 4));
    assert!(source.info().audio_streams.is_empty(), "there's no sound, so there's no silent track");
}

#[test]
fn odd_sizes_and_other_sizes_work() {
    let mut s = Set::new();
    s.block([0.0, 0.0, 320.0, 360.0], RED, 0, 5);
    let source = media::open(&s.make(What::Mp4 { size: (321, 181), quality: Quality::Draft }, "a.mp4")).unwrap();
    let (p, size) = frame(&source, 2);
    assert_eq!(size, (322, 182));
    assert!(near(at(&p, size, 80, 90), RED, 10) && near(at(&p, size, 240, 90), Color::WHITE, 5));
}

#[test]
fn hidden_layers_are_left_out_unless_asked_for() {
    let mut s = Set::new();
    let ids = s.video(0);
    let (red, _) = s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 30);
    let sound = s.editor.project().main.layers.iter().find(|l| l.items.iter().any(|i| i.sound().is_some())).unwrap().id;
    s.run(Command::HideLayer { layer: red, hidden: true });
    s.run(Command::HideLayer { layer: sound, hidden: true });
    assert!(!ids.is_empty());
    let before = s.editor.project().clone();
    for hidden in [false, true] {
        let job = s.job(MP4, "a.mp4", hidden);
        export::run(&job, &Progress::default()).unwrap();
        let source = media::open(&job.to).unwrap();
        let (p, size) = frame(&source, 10);
        assert_eq!(near(at(&p, size, 200, 150), RED, 10), hidden);
        assert_eq!(source.info().audio_streams.len(), usize::from(hidden));
        let png = s.job(What::Picture { at: Tick::ZERO, size: STAGE }, "a.png", hidden);
        export::run(&png, &Progress::default()).unwrap();
        let image = image::open(&png.to).unwrap().to_rgb8();
        assert_eq!(image.get_pixel(200, 150).0 == [230, 20, 20], hidden);
    }
    assert_eq!(before, *s.editor.project());
}

#[test]
fn pictures_are_saved_as_png_and_jpg() {
    let mut s = Set::new();
    s.block([100.0, 100.0, 200.0, 100.0], RED, 5, 30);
    let time = s.editor.project().rate.frames(10);
    let png = image::open(s.make(What::Picture { at: time, size: STAGE }, "a.png")).unwrap().to_rgba8();
    assert_eq!((png.width(), png.height()), STAGE);
    assert_eq!((png.get_pixel(200, 150).0, png.get_pixel(20, 20).0), (RED.0, [255; 4]));
    let jpg = image::open(s.make(What::Picture { at: time, size: (1280, 720) }, "a.jpg")).unwrap().to_rgb8();
    assert_eq!((jpg.width(), jpg.height()), (1280, 720));
    assert!(near(jpg.get_pixel(400, 300).0, RED, 4));
}

#[test]
fn stopping_keeps_the_file_that_was_there() {
    let mut s = Set::new();
    s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 300);
    for (what, name) in [(MP4, "a.mp4"), (What::Swf { video: true }, "a.swf")] {
        let job = s.job(what, name, false);
        std::fs::write(&job.to, "before").unwrap();
        let progress = Progress::default();
        progress.cancel();
        assert_eq!(export::run(&job, &progress), Err(Stopped::Canceled));
        assert_eq!(std::fs::read(&job.to).unwrap(), b"before");
        assert_eq!(std::fs::read_dir(s.dir.path()).unwrap().filter(|f| f.as_ref().unwrap().path().extension().unwrap() == "part").count(), 0);
        std::fs::remove_file(&job.to).unwrap();
    }
}

#[test]
fn problems_are_explained() {
    let mut s = Set::new();
    let failed = |s: &Set, what, name: &str| match export::run(&s.job(what, name, false), &Progress::default()) {
        Err(Stopped::Failed(why)) => why,
        other => panic!("{other:?}"),
    };
    assert!(failed(&s, MP4, "a.mp4").contains("nothing on the timeline"));
    s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 3);
    assert!(failed(&s, MP4, "no such folder/a.mp4").contains("couldn't be written"));
    assert!(failed(&s, What::Mp4 { size: (20_000, 100), quality: Quality::Best }, "a.mp4").contains("up to"));
    s.video(0);
    let mut project = (**s.editor.project()).clone();
    Arc::make_mut(&mut project.media[0]).path = "/no/such/file.mp4".into();
    let job = Job { project: Arc::new(project), ..s.job(MP4, "a.mp4", false) };
    let Err(Stopped::Failed(why)) = export::run(&job, &Progress::default()) else { panic!() };
    assert!(why.contains("counting.mp4"), "{why}");
}

// ----- SWF ----------------------------------------------------------------------------------------

struct Read {
    header: swf::HeaderExt,
    data: Vec<u8>,
}
fn read(path: &Path) -> Read {
    let b = swf::decompress_swf(std::io::Cursor::new(std::fs::read(path).unwrap())).unwrap();
    Read { header: b.header, data: b.data }
}
impl Read {
    fn tags(&self) -> Vec<swf::Tag<'_>> {
        let mut reader = swf::read::Reader::new(&self.data, self.header.version());
        std::iter::from_fn(|| reader.read_tag().ok()).collect()
    }
}
fn count(tags: &[swf::Tag], f: impl Fn(&swf::Tag) -> bool) -> usize {
    tags.iter().filter(|t| f(t)).count()
}
const SWF: What = What::Swf { video: true };
fn is_bitmap(t: &swf::Tag) -> bool {
    matches!(t, swf::Tag::DefineBitsLossless(_) | swf::Tag::DefineBitsJpeg2 { .. } | swf::Tag::DefineBitsJpeg3(_))
}

#[test]
fn an_swf_keeps_drawings_and_only_writes_what_changes() {
    let mut s = Set::new();
    s.block([10.0, 10.0, 50.0, 50.0], BLUE, 0, 60);
    let (_, item) = s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 60);
    s.run(Command::Tween(vec![item]));
    let mut place = s.editor.project().main.item(item).unwrap().1.motion().unwrap().place_at(Tick::ZERO);
    place.at.x += 200.0;
    s.run(Command::SetPlaces { places: vec![(item, place)], frame: 59 });
    let file = read(&s.make(SWF, "a.swf"));
    assert_eq!((file.header.num_frames(), file.header.frame_rate().to_f32()), (60, 30.0));
    let size = file.header.stage_size();
    assert_eq!((size.x_max.to_pixels(), size.y_max.to_pixels()), (640.0, 360.0));
    let tags = file.tags();
    assert_eq!(count(&tags, |t| matches!(t, swf::Tag::ShowFrame)), 60);
    // One of each drawing, however many frames it's on.
    assert_eq!(count(&tags, |t| matches!(t, swf::Tag::DefineShape(_))), 2);
    assert_eq!(count(&tags, is_bitmap), 0);
    let placed: Vec<_> = tags.iter().filter_map(|t| if let swf::Tag::PlaceObject(p) = t { Some(p) } else { None }).collect();
    assert_eq!(placed.len(), 61, "the still one once, and the moving one on every frame");
    let last = placed.last().unwrap().matrix.unwrap();
    assert!((last.tx.to_pixels() - 200.0).abs() < 0.06, "{last:?}");
}

#[test]
fn an_swf_fades_drawings_and_bakes_what_overlaps() {
    let half = |s: &mut Set, item: Id| {
        let on = Target::Item(item);
        s.run(Command::AddEffect { on: vec![on], what: engine::What::Opacity });
        let effect = s.editor.project().main.item(item).unwrap().1.effects[0].id;
        s.run(Command::SetKnob { on, effect, to: vec![("amount".into(), 50.0)], frame: 0 });
    };
    // One shape can simply be made see-through.
    let mut s = Set::new();
    let (_, item) = s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 10);
    half(&mut s, item);
    let file = read(&s.make(SWF, "a.swf"));
    let tags = file.tags();
    assert_eq!(count(&tags, is_bitmap), 0);
    let alpha = tags.iter().find_map(|t| if let swf::Tag::PlaceObject(p) = t { p.color_transform } else { None }).unwrap().a_multiply;
    assert!((alpha.to_f32() - 0.5).abs() < 0.01);
    assert_eq!(export::limits(s.editor.project(), false), export::Limits::default());

    // With a line around it, the fill would show through the line.
    let mut s = Set::new();
    let (layer, item) = s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 10);
    let line = Shape::line(geom::Path::rect(100.0, 100.0, 200.0, 100.0), Paint::Color(BLUE), 20.0);
    s.run(Command::Draw { layer, frame: 0, hold: 10, shapes: vec![line] });
    half(&mut s, item);
    let file = read(&s.make(SWF, "a.swf"));
    assert_eq!(count(&file.tags(), is_bitmap), 1, "one picture for all ten frames");
}

#[test]
fn an_swf_turns_video_into_pictures_or_leaves_it_out() {
    let mut s = Set::new();
    s.video(0);
    s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 90);
    let l = export::limits(s.editor.project(), false);
    assert_eq!(l, export::Limits { video: true, ..Default::default() });
    let with = read(&s.make(SWF, "a.swf"));
    assert_eq!(count(&with.tags(), is_bitmap), 90);
    let without = read(&s.make(What::Swf { video: false }, "b.swf"));
    assert_eq!(count(&without.tags(), is_bitmap), 0);
    assert_eq!(count(&without.tags(), |t| matches!(t, swf::Tag::DefineShape(_))), 1);
    s.run(Command::SetRate(Rate::whole(24).unwrap()));
    assert_eq!(export::limits(s.editor.project(), false).uneven.unwrap(), "counting.mp4");
}

#[test]
fn the_sound_in_an_swf_is_on_time() {
    let mut s = Set::new();
    s.video(15);
    let original = media::open(&counting()).unwrap();
    let beep = first_beep(&original.audio_stream(0, 0, 44_100 * 3, 44_100).unwrap().channels[0], 44_100.0);
    let file = read(&s.make(SWF, "a.swf"));
    let tags = file.tags();
    let head = tags.iter().find_map(|t| if let swf::Tag::SoundStreamHead2(h) = t { Some(h) } else { None }).unwrap();
    assert_eq!((head.stream_format.sample_rate, head.num_samples_per_block), (44_100, 1470));
    let blocks: Vec<&[u8]> = tags.iter().filter_map(|t| if let swf::Tag::SoundStreamBlock(b) = t { Some(*b) } else { None }).collect();
    assert_eq!(blocks.len(), 105);
    let mp3: Vec<u8> = blocks.iter().flat_map(|b| &b[4..]).copied().collect();
    let path = s.dir.path().join("a.mp3");
    std::fs::write(&path, &mp3).unwrap();
    let sound = media::open(&path).unwrap().audio_stream(0, 0, 44_100 * 3, 44_100).unwrap();
    let heard = first_beep(&sound.channels[0], 44_100.0);
    // Players wait out the silence that encoding adds at the start.
    assert!((heard - f64::from(head.latency_seek) / 44_100.0 - beep - 0.5).abs() < 0.03, "{heard} for {beep}");
    // Each block has enough to play until the next.
    let mut samples = 0;
    for (n, b) in blocks.iter().enumerate().take(100) {
        samples += i64::from(u16::from_le_bytes([b[0], b[1]]));
        assert!(samples >= (n as i64 + 1) * 1470, "frame {n}");
    }
}

/// Styles are picked by number, and a number that doesn't fit is silently lost. That dropped the
/// first line after any fill.
#[test]
fn lines_and_fills_in_an_swf_all_keep_their_styles() {
    let dir = tempfile::tempdir().unwrap();
    let mut project = Project::new(Rate::whole(24).unwrap(), (400, 300));
    let paint = |n: u8| Paint::Color(Color([n, 0, 0, 255]));
    let line = |y: f32, n: u8| Shape::line(geom::Path::line(geom::Vec2::new(10.0, y), geom::Vec2::new(390.0, y)), paint(n), 6.0);
    let shapes = vec![Shape::fill(geom::Path::rect(20.0, 20.0, 60.0, 60.0), paint(1)), Shape::fill(geom::Path::rect(120.0, 20.0, 60.0, 60.0), paint(2)), line(200.0, 3), line(240.0, 4)];
    let layer = project.main.layers[0].id;
    project = Command::Draw { layer, frame: 0, hold: 1, shapes }.apply(&project).unwrap().project;
    let to = dir.path().join("a.swf");
    let job = Job { project: Arc::new(project), saved: None, which: None, area: None, hidden: false, what: What::Swf { video: true }, to: to.clone() };
    export::run(&job, &Progress::default()).unwrap();
    let buf = swf::decompress_swf(std::fs::read(&to).unwrap().as_slice()).unwrap();
    let parsed = swf::parse_swf(&buf).unwrap();
    let shape = parsed.tags.iter().find_map(|t| if let swf::Tag::DefineShape(s) = t { Some(s) } else { None }).unwrap();
    // Goes through the way a player does, noting which color each outline ends up with.
    let mut styles = shape.styles.clone();
    let (mut fill, mut stroke) = (0, 0);
    let mut seen = Vec::new();
    for r in &shape.shape {
        match r {
            swf::ShapeRecord::StyleChange(c) => {
                if let Some(new) = &c.new_styles {
                    styles = new.clone();
                }
                fill = c.fill_style_1.unwrap_or(fill);
                stroke = c.line_style.unwrap_or(stroke);
            }
            _ => {
                let color = if stroke > 0 {
                    styles.line_styles[stroke as usize - 1].fill_style().clone()
                } else {
                    styles.fill_styles[(fill as usize).checked_sub(1).expect("this outline has no style")].clone()
                };
                let swf::FillStyle::Color(c) = color else { panic!("not a plain color") };
                if seen.last() != Some(&c.r) {
                    seen.push(c.r);
                }
            }
        }
    }
    assert_eq!(seen, [1, 2, 3, 4]);
}

#[test]
fn guide_layers_are_never_exported() {
    let mut s = Set::new();
    s.video(0);
    s.block([400.0, 100.0, 100.0, 100.0], BLUE, 0, 30);
    let (red, _) = s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 200);
    for l in s.editor.project().main.layers.clone().iter().filter(|l| l.id == red || l.items.iter().any(|i| i.clip().is_some())) {
        s.run(Command::SetGuide { layer: l.id, guide: true });
    }
    assert!(evaluate(s.editor.project(), Tick::ZERO).drawings.len() == 3, "guides don't show on the stage");
    // Not even when hidden layers are asked for.
    for hidden in [false, true] {
        s.run(Command::HideLayer { layer: red, hidden });
        let job = s.job(MP4, "a.mp4", hidden);
        export::run(&job, &Progress::default()).unwrap();
        let source = media::open(&job.to).unwrap();
        let (p, size) = frame(&source, 10);
        assert!(near(at(&p, size, 450, 150), BLUE, 10) && near(at(&p, size, 200, 150), Color::WHITE, 5));
        assert!(source.info().audio_streams.is_empty());
        // It stops with the last thing that isn't a guide.
        let long = media::describe(&job.to, &source).unwrap().len.seconds();
        assert!((long - 1.0).abs() < 0.05, "it lasts {long} s");
    }
    let swf = s.make(What::Swf { video: true }, "a.swf");
    let data = std::fs::read(swf).unwrap();
    assert_eq!(swf::decompress_swf(&data[..]).unwrap().header.num_frames(), 30);
}

#[test]
fn gradients_stay_gradients_in_an_swf() {
    let dir = tempfile::tempdir().unwrap();
    let project = Project::new(Rate::whole(24).unwrap(), (400, 300));
    let paint = |g: engine::Gradient| Paint::Gradient(Arc::new(g));
    let flat = paint(engine::Gradient::from_color(Color([200, 0, 0, 255]), false));
    let round = paint(engine::Gradient { focus: 0.5, past: engine::Past::Mirror, ..engine::Gradient::from_color(Color([0, 200, 0, 128]), true) });
    let shapes = vec![
        Shape::fill(geom::Path::rect(20.0, 20.0, 60.0, 60.0), flat.clone()).painted(&flat),
        Shape::fill(geom::Path::rect(120.0, 20.0, 60.0, 40.0), round.clone()).painted(&round),
        Shape::line(geom::Path::line(geom::Vec2::new(10.0, 200.0), geom::Vec2::new(390.0, 200.0)), flat.clone(), 6.0).painted(&flat),
    ];
    let layer = project.main.layers[0].id;
    let project = Command::Draw { layer, frame: 0, hold: 1, shapes }.apply(&project).unwrap().project;
    let to = dir.path().join("a.swf");
    let job = Job { project: Arc::new(project), saved: None, which: None, area: None, hidden: false, what: What::Swf { video: true }, to: to.clone() };
    export::run(&job, &Progress::default()).unwrap();
    let read = read(&to);
    let tags = read.tags();
    assert_eq!(count(&tags, is_bitmap), 0, "a gradient became a picture");
    let shape = tags.iter().find_map(|t| if let swf::Tag::DefineShape(s) = t { Some(s) } else { None }).unwrap();
    let later = shape.shape.iter().filter_map(|r| if let swf::ShapeRecord::StyleChange(c) = r { c.new_styles.as_ref() } else { None });
    let styles: Vec<&swf::ShapeStyles> = std::iter::once(&shape.styles).chain(later).collect();
    let fills: Vec<&swf::FillStyle> = styles.iter().flat_map(|s| s.fill_styles.iter().chain(s.line_styles.iter().map(swf::LineStyle::fill_style))).collect();
    let [swf::FillStyle::LinearGradient(a), swf::FillStyle::FocalGradient { gradient: b, focal_point }, swf::FillStyle::LinearGradient(c)] = fills.as_slice() else { panic!("{fills:?}") };
    // The middle of each, whatever size the drawing is written at.
    let fine = |m: &swf::Matrix, x: f64| m.tx.to_pixels() / x;
    let scale = fine(&a.matrix, 50.0);
    assert!((fine(&b.matrix, 150.0) - scale).abs() < 0.01 && (fine(&c.matrix, 200.0) - scale).abs() < 0.01);
    // Half as wide as the shape, on a square that's 819.2 pixels to each side.
    assert!((f64::from(a.matrix.a.to_f32()) * 819.2 / scale - 30.0).abs() < 0.1, "{:?}", a.matrix);
    assert!((f64::from(b.matrix.d.to_f32()) * 819.2 / scale - 20.0).abs() < 0.1);
    assert_eq!((b.spread, focal_point.to_f32(), b.records[0].color.a), (swf::GradientSpread::Reflect, 0.5, 128));
    assert_eq!(a.records.iter().map(|r| (r.ratio, r.color.r)).collect::<Vec<_>>(), [(0, 200), (255, 255)]);
}

#[test]
fn a_tint_stays_a_tint_in_an_swf() {
    let mut s = Set::new();
    let (layer, item) = s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 10);
    // It wouldn't matter if these overlapped, because each one gets the same tint.
    let line = Shape::line(geom::Path::rect(100.0, 100.0, 200.0, 100.0), Paint::Color(BLUE), 20.0);
    s.run(Command::Draw { layer, frame: 0, hold: 10, shapes: vec![line] });
    let on = Target::Item(item);
    s.run(Command::AddEffect { on: vec![on], what: engine::What::Tint });
    let effect = s.editor.project().main.item(item).unwrap().1.effects[0].id;
    let to = vec![("red".into(), 0.0), ("green".into(), 200.0), ("blue".into(), 100.0), ("amount".into(), 25.0)];
    s.run(Command::SetKnob { on, effect, to, frame: 0 });
    let file = read(&s.make(SWF, "a.swf"));
    let tags = file.tags();
    assert_eq!(count(&tags, is_bitmap), 0);
    let t = tags.iter().find_map(|t| if let swf::Tag::PlaceObject(p) = t { p.color_transform } else { None }).unwrap();
    assert_eq!((t.r_multiply.to_f32(), t.b_multiply.to_f32(), t.a_multiply.to_f32()), (0.75, 0.75, 1.0));
    assert_eq!((t.r_add, t.g_add, t.b_add), (0, 50, 25));
    assert_eq!(export::limits(s.editor.project(), false), export::Limits::default());
}

#[test]
fn a_painted_drawing_is_one_picture_in_an_swf() {
    let paint = |crisp, points: &[(f32, f32)]| {
        let tip = engine::PixelTip { size: 30.0, softness: 0.0, opacity: 1.0, crisp, press_size: false, press_opacity: false, smoothing: 0.0, ..Default::default() };
        let mut p = engine::Painting::new(engine::Pixels::default(), tip, engine::Ink::Color(RED));
        points.iter().for_each(|(x, y)| p.go(&geom::brush::Sample::new(geom::Vec2::new(*x, *y), 1.0)));
        p.end(None);
        p.shown().clone()
    };
    for (crisp, points) in [(false, [(100.0, 100.0), (300.0, 200.0)]), (true, [(100.0, 100.0), (300.0, 200.0)]), (false, [(100.0, 100.0), (6000.0, 200.0)])] {
        let mut s = Set::new();
        let layer = s.layer();
        s.run(Command::Paint { layer, frame: 0, hold: 10, pixels: paint(crisp, &points), how: engine::Brushed::Painted });
        let file = read(&s.make(SWF, "a.swf"));
        let tags = file.tags();
        // Held for ten frames, it's still only there once.
        assert_eq!((count(&tags, is_bitmap), count(&tags, |t| matches!(t, swf::Tag::PlaceObject(_)))), (1, 1));
        let exact = count(&tags, |t| matches!(t, swf::Tag::DefineBitsLossless(b) if b.width <= 4096));
        let shape = tags.iter().find_map(|t| if let swf::Tag::DefineShape(s) = t { Some(s) } else { None }).unwrap();
        assert!(matches!(shape.styles.fill_styles[0], swf::FillStyle::Bitmap { is_smoothed, .. } if is_smoothed != crisp));
        assert_eq!(exact, 1);
        assert_eq!(export::limits(s.editor.project(), false), export::Limits::default());
    }
}

#[test]
fn a_mask_stays_a_mask_in_an_swf() {
    let mut s = Set::new();
    s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 10);
    let (over, _) = s.block([150.0, 50.0, 60.0, 300.0], BLUE, 0, 10);
    s.run(Command::SetMasking { layer: over, masking: engine::Masking::Mask });
    s.block([10.0, 10.0, 20.0, 20.0], BLUE, 0, 10);
    let placed = |s: &mut Set| {
        let file = read(&s.make(SWF, "a.swf"));
        let tags = file.tags();
        let placed: Vec<_> = tags.iter().filter_map(|t| if let swf::Tag::PlaceObject(p) = t { Some((p.depth, p.clip_depth)) } else { None }).collect();
        (placed, count(&tags, is_bitmap))
    };
    // It goes under what it masks, which is one thing here.
    assert_eq!(placed(&mut s), (vec![(1, Some(2)), (2, None), (3, None)], 0));
    assert_eq!(export::limits(s.editor.project(), false), export::Limits::default());
    // Lines don't mask anything in Flash, so they're turned into fills. It's still one thing.
    let line = Shape::line(geom::Path::line(geom::Vec2::new(0.0, 150.0), geom::Vec2::new(400.0, 150.0)), Paint::Color(RED), 20.0);
    s.run(Command::Draw { layer: over, frame: 0, hold: 10, shapes: vec![line] });
    assert_eq!(placed(&mut s), (vec![(1, Some(2)), (2, None), (3, None)], 0));
    // A soft mask is something SWF doesn't have.
    let half = Shape::fill(geom::Path::rect(110.0, 110.0, 30.0, 30.0), Paint::Color(Color([0, 0, 0, 90])));
    s.run(Command::Draw { layer: over, frame: 0, hold: 10, shapes: vec![half] });
    assert_eq!(placed(&mut s), (vec![(1, None), (2, None)], 1));
    assert!(export::limits(s.editor.project(), false).baked.is_some_and(|b| b.contains("masks")));
}

#[test]
fn blend_modes_in_an_swf() {
    let gray = Color([128, 128, 128, 255]);
    let placed = |s: &Set| {
        let file = read(&s.make(SWF, "a.swf"));
        let tags = file.tags();
        let find = |tags: &[swf::Tag]| tags.iter().filter_map(|t| if let swf::Tag::PlaceObject(p) = t { Some((p.depth, p.blend_mode)) } else { None }).collect::<Vec<_>>();
        let inside: Vec<_> = tags.iter().filter_map(|t| if let swf::Tag::DefineSprite(s) = t { Some(find(&s.tags).len()) } else { None }).collect();
        (find(&tags), inside, count(&tags, is_bitmap))
    };
    let set = |s: &mut Set, layer: Id, blend| s.run(Command::SetBlend { layer, blend });
    let mut s = Set::new();
    s.block([50.0, 50.0, 300.0, 200.0], gray, 0, 10);
    let (over, item) = s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 10);
    s.block([10.0, 10.0, 20.0, 20.0], BLUE, 0, 10);
    // Flash has this one, and it's still a drawing.
    set(&mut s, over, Blend::Multiply);
    let multiply = Some(swf::BlendMode::Multiply);
    assert_eq!(placed(&s), (vec![(1, None), (2, multiply), (3, None)], vec![1], 0));
    assert_eq!(export::limits(s.editor.project(), false), export::Limits::default());
    // Moving it doesn't take a new one for each frame.
    s.run(Command::Tween(vec![item]));
    let place = Place { at: geom::Vec2::new(400.0, 300.0), ..s.editor.project().main.item(item).unwrap().1.motion().unwrap().place_at(Tick::ZERO) };
    s.run(Command::SetPlaces { places: vec![(item, place)], frame: 9 });
    let (all, inside, _) = placed(&s);
    assert_eq!((all.iter().filter(|p| **p == (2, multiply)).count(), inside), (10, vec![1]));

    // Flash doesn't have this one, so it's in a picture with everything under it, and only that.
    set(&mut s, over, Blend::SoftLight);
    let (all, inside, pictures) = placed(&s);
    assert_eq!((all.len(), inside.len(), pictures), (11, 0, 10));
    assert_eq!(export::limits(s.editor.project(), false).baked.unwrap(), "Soft Light layers with everything under them");
}

#[test]
fn shadows_glows_and_blurs_in_an_swf() {
    use engine::What;
    let mut s = Set::new();
    let (layer, item) = s.block([100.0, 100.0, 200.0, 100.0], RED, 0, 10);
    for what in [What::Shadow, What::Bevel, What::Blur] {
        s.run(Command::AddEffect { on: vec![Target::Item(item)], what });
    }
    let filters = |s: &Set| {
        let file = read(&s.make(SWF, "a.swf"));
        let tags = file.tags();
        let placed = tags.iter().filter_map(|t| if let swf::Tag::PlaceObject(p) = t { p.filters.clone() } else { None }).collect::<Vec<_>>();
        (placed, count(&tags, is_bitmap), count(&tags, |t| matches!(t, swf::Tag::DefineSprite(_))))
    };
    // All of them are Flash's own, on one thing, in the same order.
    let (placed, pictures, sprites) = filters(&s);
    let [swf::Filter::DropShadowFilter(shadow), swf::Filter::BevelFilter(bevel), swf::Filter::BlurFilter(blur)] = placed[0].as_slice() else { panic!("{placed:?}") };
    assert_eq!((placed.len(), pictures, sprites), (1, 0, 1));
    assert!((shadow.angle.to_f32() - 45f32.to_radians()).abs() < 1e-3 && (shadow.distance.to_f32() - 12.0).abs() < 1e-3 && !shadow.is_inner() && !shadow.hide_object() && shadow.color.a == 128);
    assert!(bevel.is_inner() && !bevel.is_on_top() && bevel.num_passes() == 3 && bevel.highlight_color.r == 255);
    assert_eq!((blur.blur_x.to_f32(), blur.num_passes()), (10.0, 3));
    assert_eq!(export::limits(s.editor.project(), false), export::Limits::default());
    // A fade around it fades the shadow too, without a picture.
    s.run(Command::AddEffect { on: vec![Target::Layer(layer)], what: What::Opacity });
    let effect = s.editor.project().effects(Target::Layer(layer)).unwrap()[0].id;
    s.run(Command::SetKnob { on: Target::Layer(layer), effect, to: vec![("amount".into(), 50.0)], frame: 0 });
    let (placed, pictures, _) = filters(&s);
    assert_eq!((placed.len(), placed[0].len(), pictures), (1, 3, 0));
}
