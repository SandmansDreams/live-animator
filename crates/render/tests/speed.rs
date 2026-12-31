//! How long effects take on a 1080p video, and painting on a 4K drawing. That's only worth knowing for
//! a release build:
//!
//! `cargo test --release -p render --test speed -- --ignored --nocapture`

mod gpu;

use engine::*;
use filmcraft_color::{ColorInfo, Matrix, Primaries, Range, Transfer};
use filmcraft_frame::{Chroma, PixelData, VideoFrame};
use gpu::Gpu;
use render::View;
use std::sync::Arc;
use std::time::Instant;

const SIZE: (u32, u32) = (1920, 1080);

fn video(n: usize) -> Arc<VideoFrame> {
    let plane = |w: usize, h: usize, k: usize| -> Arc<Vec<u8>> { Arc::new((0..w * h).map(|i| ((i % w * 3 + i / w * 2 + n * 7 + k) % 200 + 30) as u8).collect()) };
    let planes = [plane(1920, 1080, 0), plane(960, 540, 50), plane(960, 540, 90)];
    let color = ColorInfo { primaries: Primaries::Bt709, transfer: Transfer::Bt709, matrix: Matrix::Bt709, range: Range::Limited };
    Arc::new(VideoFrame { width: SIZE.0, height: SIZE.1, data: PixelData::Yuv8 { planes, chroma: Chroma::C420, alpha: None }, color, par: (1, 1), pts: filmcraft_time::Tick(0) })
}
fn still(media: i64) -> Placed {
    Placed::new(Arc::new(Drawing::of_still(Still { media: Id(media), at: Tick::ZERO, size: SIZE, place: geom::Affine::IDENTITY })), geom::Affine::IDENTITY, Id(1))
}

#[test]
#[ignore = "measures speed"]
fn effects_on_a_1080p_video() {
    let mut gpu = Gpu::new();
    let frames: Vec<_> = (0..8).map(video).collect();
    let color = Look::Color { brightness: 0.1, contrast: 0.2, saturation: 0.3, warmth: 0.1, hue: 10.0 };
    let blur = Look::Blur { size: geom::Vec2::new(20.0, 20.0), edges: true };
    let glow = Look::Glow { size: 40.0, strength: 0.8, least: 0.5 };
    let grain = Look::Grain { strength: 0.25, size: 2.0, seed: 1 };
    let vignette = Look::Vignette { strength: 0.6, size: 0.4, softness: 0.6 };
    let fade = Look::Fade(0.5);
    let sets: Vec<(&str, i64, Vec<(usize, usize, Look)>)> = vec![
        ("nothing", 1, vec![]),
        ("opacity", 1, vec![(0, 1, fade)]),
        ("color", 1, vec![(0, 1, color)]),
        ("blur 20", 1, vec![(0, 1, blur)]),
        ("blur 500", 1, vec![(0, 1, Look::Blur { size: geom::Vec2::new(500.0, 500.0), edges: true })]),
        ("glow", 1, vec![(0, 1, glow)]),
        ("grain", 1, vec![(0, 1, grain)]),
        ("vignette", 1, vec![(0, 1, vignette)]),
        ("all of them", 1, vec![(0, 1, vignette), (0, 1, grain), (0, 1, glow), (0, 1, blur), (0, 1, color)]),
        ("a crossfade", 2, vec![(0, 2, Look::Whole), (0, 1, fade), (1, 2, Look::Arrive(0.5))]),
        ("a crossfade, with all of them on both sides and on everything", 2, vec![
            (0, 2, vignette), (0, 2, grain), (0, 2, glow), (0, 2, Look::Whole),
            (0, 1, fade), (0, 1, blur), (0, 1, color), (0, 1, glow), (0, 1, grain),
            (1, 2, Look::Arrive(0.5)), (1, 2, blur), (1, 2, color), (1, 2, glow), (1, 2, grain),
        ]),
    ];
    let mut worst = 0.0f64;
    for (name, count, groups) in sets {
        let drawings = (0..count).map(|n| still(5 + n)).collect();
        let groups = groups.into_iter().map(|(from, to, look)| Group { from, to, look, background: to == 2 && look != Look::Whole }).collect();
        let picture = Picture { stage: SIZE, background: Color::WHITE, palette: Arc::default(), drawings, groups };
        let view = View::whole(SIZE, SIZE);
        let mut times: Vec<f64> = (0..70)
            .map(|n| {
                let t = Instant::now();
                gpu.finish(&picture, &view, Some(&frames[n % 8]));
                t.elapsed().as_secs_f64() * 1000.0
            })
            .skip(10)
            .collect();
        times.sort_by(f64::total_cmp);
        println!("{name}: {:.1} ms, 95 % under {:.1} ms", times[30], times[56]);
        worst = worst.max(times[56]);
    }
    assert!(worst < 1000.0 / 30.0, "the slowest one can't keep up with 30 frames a second");
}

/// On a window the size of a laptop's screen, with the sizes that once stopped the whole computer.
#[test]
#[ignore = "measures speed"]
fn dragging_a_wide_glow_on_a_big_window() {
    let mut gpu = Gpu::new();
    let window = (2600, 1500);
    for zoom in [1.2, 4.0] {
        let (mut most, mut slowest) = (0, 0.0f64);
        for n in 0..=100 {
            let much = n as f32 * 5.0;
            let shape = Shape::fill(geom::Path::ellipse(960.0, 540.0, 200.0, 300.0), Paint::Color(Color([240, 200, 90, 255])));
            let looks = [Look::Glow { size: 34.0, strength: 3.0, least: 0.0 }, Look::Glow { size: much, strength: 0.9, least: 0.5 }, Look::Blur { size: geom::Vec2::new(446.0, 446.0), edges: true }];
            let groups = looks.into_iter().map(|look| Group { from: 0, to: 1, look, background: false }).collect();
            let drawings = vec![Placed::new(Arc::new(Drawing::new(vec![shape])), geom::Affine::IDENTITY, Id(1))];
            let picture = Picture { stage: SIZE, background: Color::WHITE, palette: Arc::default(), drawings, groups };
            let t = Instant::now();
            gpu.finish(&picture, &View { size: window, to_pixels: geom::Affine::scale(zoom, zoom), around: Some(Color([0, 0, 0, 255])) }, None);
            slowest = slowest.max(if n < 3 { 0.0 } else { t.elapsed().as_secs_f64() * 1000.0 });
            most = most.max(gpu.effect_memory() >> 20);
        }
        println!("zoomed to {zoom}: at most {most} MB, and {slowest:.0} ms for the slowest");
        assert!(most < 1500, "{most} MB");
    }
}

#[test]
#[ignore = "measures speed"]
fn painting_on_a_4k_drawing() {
    const BIG: (u32, u32) = (3840, 2160);
    let mut gpu = Gpu::new();
    let at = |x: f32, y: f32| geom::brush::Sample::new(geom::Vec2::new(x, y), 1.0);
    let tip = |size: f32, softness: f32| PixelTip { size, softness, opacity: 0.8, crisp: false, press_size: false, press_opacity: false, smoothing: 0.2, ..Default::default() };
    let mut show = |pixels: &Pixels, live: bool| {
        let placed = Placed { live, ..Placed::new(Arc::new(Drawing::of_pixels(pixels.clone())), geom::Affine::IDENTITY, Id(1)) };
        let picture = Picture { stage: BIG, background: Color::WHITE, palette: Arc::default(), drawings: vec![placed], groups: vec![] };
        gpu.finish(&picture, &View::whole(BIG, SIZE), None);
    };
    // Something to paint over, everywhere, that doesn't pack to nothing.
    let mut base = Pixels::default();
    for row in 0..12 {
        let mut p = Painting::new(base, tip(260.0, 1.0), Ink::Color(Color([(row * 20) as u8, 90, 200 - (row * 15) as u8, 255])));
        let y = row as f32 * 190.0 + 30.0;
        (0..=20).for_each(|n| p.go(&at(n as f32 * 192.0, y + (n % 2) as f32 * 40.0)));
        p.end(None);
        base = p.shown().clone();
    }
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let mut worst = 0.0f64;
    let black = Ink::Color(Color([0, 0, 0, 255]));
    let folder = std::env::temp_dir().join("no brushes here");
    let mut library = brushes::Library::open(&folder).0;
    let mut textured = |name: &str, size: f32| {
        let brush = library.all().find(|b| b.name == name).unwrap().clone();
        PixelTip { size, press_size: false, smoothing: 0.2, ..library.tip(&brush.id, &brush.how) }
    };
    for (name, tip, ink) in [
        ("20 px, soft", tip(20.0, 0.2), black),
        ("200 px, soft", tip(200.0, 0.5), black),
        ("1000 px, soft", tip(1000.0, 1.0), black),
        ("500 px eraser", tip(500.0, 0.0), Ink::Eraser),
        ("9 px pencil", textured("Pencil", 9.0), black),
        ("70 px dry brush", textured("Dry Brush", 70.0), black),
        ("200 px chalk", textured("Chalk", 200.0), black),
        ("200 px dry brush", textured("Dry Brush", 200.0), black),
        ("500 px airbrush", textured("Airbrush", 500.0), black),
        ("500 px chalk", textured("Chalk", 500.0), black),
        ("1000 px chalk", textured("Chalk", 1000.0), black),
        ("1000 px dry brush", textured("Dry Brush", 1000.0), black),
        ("300 px splatter, thrown 300 %", PixelTip { scatter: 3.0, count: 4, ..textured("Splatter", 300.0) }, black),
        ("1000 px splatter, thrown 100 %", PixelTip { scatter: 1.0, count: 4, ..textured("Splatter", 1000.0) }, black),
        ("600 px soft, thrown 300 %, 8 at once", PixelTip { scatter: 3.0, count: 8, spacing: 0.1, flow: 0.3, ..tip(600.0, 1.0) }, black),
        ("1000 px chalk, thrown 200 %, 16 at once", PixelTip { scatter: 2.0, count: 16, ..textured("Chalk", 1000.0) }, black),
    ] {
        let mut p = Painting::new(base.clone(), tip, ink);
        // A quick circle, with four places from the mouse or pen for each picture.
        let mut times: Vec<(f64, f64)> = (0..45)
            .map(|n| {
                let t = Instant::now();
                for k in 0..4 {
                    let turn = (n * 4 + k) as f32 * 0.02;
                    p.go(&at(1920.0 + turn.cos() * 1200.0, 1080.0 + turn.sin() * 700.0));
                }
                let shown = p.shown().clone();
                let painted = ms(t);
                show(&shown, true);
                (painted, ms(t))
            })
            .skip(5)
            .collect();
        let t = Instant::now();
        p.end(None);
        let _ = p.shown();
        let end = ms(t);
        times.sort_by(|a, b| a.1.total_cmp(&b.1));
        println!("{name}: {:.1} ms for a picture ({:.1} of it painting), 95 % under {:.1} ms, letting go {end:.1} ms", times[20].1, times[20].0, times[38].1);
        // Nobody needs this one to be smooth. It's here so it never freezes the app.
        let allowed = if name.ends_with("16 at once") { 2.0 } else { 1.0 };
        worst = worst.max(times[38].1 / allowed);
    }
    let stage = geom::Rect::new(0.0, 0.0, BIG.0 as f32, BIG.1 as f32);
    for (name, pixels, gap) in [("an empty stage", Pixels::default(), 0.0), ("a painted one", base.clone(), 0.0), ("a painted one, closing gaps", base.clone(), 12.0)] {
        let t = Instant::now();
        let _ = pixels.filled(geom::Vec2::new(1000.0, 1000.0), Color([0, 0, 0, 255]), &Reach { range: 0.5, gap }, &stage);
        println!("the bucket on {name}: {:.0} ms", ms(t));
    }
    // The biggest brush there is gets some more time.
    assert!(worst < 50.0, "painting can't keep up with 20 pictures a second");
}
