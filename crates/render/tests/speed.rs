//! How long effects take on a 1080p video, which is only worth knowing for a release build:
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
    let blur = Look::Blur { size: 20.0, edges: true };
    let glow = Look::Glow { size: 40.0, strength: 0.8, least: 0.5 };
    let grain = Look::Grain { strength: 0.25, size: 2.0, seed: 1 };
    let vignette = Look::Vignette { strength: 0.6, size: 0.4, softness: 0.6 };
    let fade = Look::Fade(0.5);
    let sets: Vec<(&str, i64, Vec<(usize, usize, Look)>)> = vec![
        ("nothing", 1, vec![]),
        ("opacity", 1, vec![(0, 1, fade)]),
        ("color", 1, vec![(0, 1, color)]),
        ("blur 20", 1, vec![(0, 1, blur)]),
        ("blur 500", 1, vec![(0, 1, Look::Blur { size: 500.0, edges: true })]),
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
