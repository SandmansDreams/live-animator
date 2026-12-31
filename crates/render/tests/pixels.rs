//! Painted drawings, checked pixel by pixel.

mod gpu;

use engine::*;
use geom::brush::Sample;
use geom::{Affine, Vec2};
use gpu::Gpu;
use render::View;
use std::sync::Arc;

const RED: Color = Color([220, 40, 20, 255]);
const STAGE: (u32, u32) = (300, 200);

fn paint(base: &Pixels, tip: PixelTip, color: Color, points: &[(f32, f32)]) -> Pixels {
    let mut p = Painting::new(base.clone(), tip, Ink::Color(color));
    points.iter().for_each(|(x, y)| p.go(&Sample::new(Vec2::new(*x, *y), 1.0)));
    p.end(None);
    p.shown().clone()
}
fn tip(size: f32) -> PixelTip {
    PixelTip { size, softness: 0.0, opacity: 1.0, crisp: false, press_size: false, press_opacity: false, smoothing: 0.0, ..Default::default() }
}
fn placed(p: &Pixels, at: Affine) -> Placed {
    Placed::new(Arc::new(Drawing::of_pixels(p.clone())), at, Id(1))
}
fn picture(drawings: Vec<Placed>, groups: Vec<(usize, usize, Look)>) -> Picture {
    let groups = groups.into_iter().map(|(from, to, look)| Group { from, to, look, background: false }).collect();
    Picture { stage: STAGE, background: Color::WHITE, palette: Arc::default(), drawings, groups }
}
fn over_white(c: [u8; 4]) -> [u8; 3] {
    let a = f32::from(c[3]) / 255.0;
    [0, 1, 2].map(|n| (f32::from(c[n]) * a + 255.0 * (1.0 - a)).round() as u8)
}
fn near(a: &[u8], b: &[u8], off: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= off)
}

#[test]
fn what_is_painted_is_what_shows() {
    let mut gpu = Gpu::new();
    let soft = PixelTip { softness: 0.8, opacity: 0.7, ..tip(60.0) };
    let mut p = paint(&Pixels::default(), soft, RED, &[(20.0, 30.0), (150.0, 120.0), (280.0, 50.0)]);
    // Again after a second stroke, for which only some of the tiles are sent.
    for more in [false, true] {
        if more {
            p = paint(&p, tip(9.0), Color([10, 90, 200, 255]), &[(200.0, 20.0), (210.0, 180.0)]);
        }
        let shown = gpu.draw(&picture(vec![placed(&p, Affine::IDENTITY)], vec![]), STAGE, None);
        let area = engine::pixels::Area { left: 0, top: 0, right: STAGE.0 as i32, bottom: STAGE.1 as i32 };
        let worst = shown.iter().zip(p.copy(&area)).map(|(a, b)| a.iter().zip(over_white(b)).map(|(a, b)| a.abs_diff(b)).max().unwrap()).max();
        assert!(worst <= Some(2), "{worst:?} out");
    }
    // What was rubbed out is gone from the GPU too.
    let mut rub = Painting::new(p.clone(), tip(80.0), Ink::Eraser);
    rub.go(&Sample::new(Vec2::new(205.0, 100.0), 1.0));
    let rubbed = rub.shown().clone();
    let shown = gpu.draw(&picture(vec![placed(&rubbed, Affine::IDENTITY)], vec![]), STAGE, None);
    assert_eq!(shown[(100 * STAGE.0 + 205) as usize], [255; 4]);
}

#[test]
fn shown_small_it_has_no_dark_edges_and_enlarged_hard_pixels_stay_hard() {
    let mut gpu = Gpu::new();
    let yellow = Color([255, 230, 60, 255]);
    let p = paint(&Pixels::default(), tip(37.0), yellow, &[(20.0, 30.0), (150.0, 121.0), (280.0, 50.0)]);
    for by in [2, 3, 4, 8] {
        let small = gpu.draw(&picture(vec![placed(&p, Affine::IDENTITY)], vec![]), (STAGE.0 / by, STAGE.1 / by), None);
        // Only mixes of yellow and white, which both have a lot of red and green.
        assert!(small.iter().all(|c| c[0] > 250 && c[1] > 226), "{by}: {:?}", small.iter().min_by_key(|c| c[1]));
        assert!(small.iter().any(|c| c[2] < 70));
    }
    let hard = paint(&Pixels::default(), PixelTip { crisp: true, ..tip(1.0) }, RED, &[(3.5, 3.5), (12.5, 9.5)]);
    let big = gpu.draw(&picture(vec![placed(&hard, Affine::scale(12.0, 12.0))], vec![]), STAGE, None);
    let between = big.iter().filter(|c| !near(&c[..3], &RED.0[..3], 1) && **c != [255; 4]).count();
    assert!(between == 0, "{between} pixels are neither one color nor the other");
    assert_eq!(big.iter().filter(|c| **c != [255; 4]).count(), 10 * 12 * 12);
    let smooth = gpu.draw(&picture(vec![placed(&p, Affine::scale(12.0, 12.0))], vec![]), STAGE, None);
    assert!(smooth.iter().any(|c| (80..240).contains(&c[2])));
}

#[test]
fn zoomed_in_hard_strokes_stay_hard_next_to_soft_ones() {
    let mut gpu = Gpu::new();
    let soft = paint(&Pixels::default(), PixelTip { softness: 1.0, ..tip(8.0) }, RED, &[(20.0, 4.0)]);
    let both = paint(&soft, PixelTip { crisp: true, ..tip(1.0) }, RED, &[(3.5, 3.5), (12.5, 9.5)]);
    assert!(!both.crisp);
    // Not a whole number, as zooming with the mouse isn't either.
    let zoom = 11.3;
    let view = View { size: STAGE, to_pixels: Affine::scale(zoom, zoom), around: Some(Color::WHITE) };
    let shown = gpu.show(&picture(vec![placed(&both, Affine::IDENTITY)], vec![]), &view, None);
    // Every pixel on screen is exactly the color of the one it's in, whichever brush that's from.
    let area = engine::pixels::Area { left: 0, top: 0, right: 27, bottom: 18 };
    let under = both.copy(&area);
    let off = shown.iter().enumerate().filter(|(n, c)| {
        let (x, y) = ((*n as u32 % STAGE.0) as f32 + 0.5, (*n as u32 / STAGE.0) as f32 + 0.5);
        let at = (y / zoom) as usize * 27 + (x / zoom) as usize;
        !near(&c[..3], &over_white(under[at]), 2)
    });
    assert_eq!(off.count(), 0);
    // Made bigger as an item, it's smoothed on the stage as well, because that's how it's exported.
    let view = View { to_pixels: Affine::IDENTITY, ..view };
    let big = [Some(Color::WHITE), None].map(|around| gpu.show(&picture(vec![placed(&both, Affine::scale(zoom, zoom))], vec![]), &View { around, ..view }, None));
    assert!(big[0] == big[1] && big[0] != shown);
}

#[test]
fn painted_drawings_take_tints_effects_and_masks() {
    let mut gpu = Gpu::new();
    let p = paint(&Pixels::default(), PixelTip { opacity: 0.5, ..tip(100.0) }, RED, &[(100.0, 100.0)]);
    let middle = (100 * STAGE.0 + 100) as usize;
    let tinted = Placed { tint: Some(Color([0, 0, 255, 255])), alpha: 0.5, ..placed(&p, Affine::IDENTITY) };
    let shown = gpu.draw(&picture(vec![tinted], vec![]), STAGE, None);
    assert!(near(&shown[middle], &[191, 191, 255], 2), "{:?}", shown[middle]);
    assert_eq!(shown[0], [255; 4]);
    let green = Tone { times: [0.0; 3], plus: [0.0, 1.0, 0.0] };
    let shown = gpu.draw(&picture(vec![placed(&p, Affine::IDENTITY)], vec![(0, 1, Look::Tone(green))]), STAGE, None);
    assert!(near(&shown[middle], &[128, 255, 128], 2), "{:?}", shown[middle]);
    let solid = Shape::fill(geom::Path::rect(0.0, 0.0, 300.0, 200.0), Paint::Color(Color([0, 0, 0, 255])));
    let under = Placed::new(Arc::new(Drawing::new(vec![solid])), Affine::IDENTITY, Id(2));
    let shown = gpu.draw(&picture(vec![under, placed(&p, Affine::IDENTITY)], vec![(0, 2, Look::Masked { by: 1 })]), STAGE, None);
    assert!(near(&shown[middle], &[127, 127, 127], 2) && shown[0] == [255; 4], "{:?}", shown[middle]);
}

#[test]
fn more_large_drawings_than_fit_get_softer_instead_of_going_missing() {
    let mut gpu = Gpu::new();
    let size = (3840, 2160);
    let each: Vec<Placed> = (0..9)
        .map(|n| {
            let corners = [(5.0, 5.0), (3835.0, 2155.0)];
            let p = corners.iter().fold(Pixels::default(), |p, c| paint(&p, tip(8.0), RED, &[*c]));
            placed(&paint(&p, tip(60.0), RED, &[(200.0 + n as f32 * 400.0, 1000.0)]), Affine::IDENTITY)
        })
        .collect();
    let picture = Picture { stage: size, background: Color::WHITE, palette: Arc::default(), drawings: each, groups: Vec::new() };
    let shown = gpu.show(&picture, &View::whole(size, size), None);
    for n in 0..9 {
        assert!(near(&shown[(1000 * 3840 + 200 + n * 400) as usize], &RED.0, 2), "drawing {n} is missing");
    }
}

#[test]
fn paint_far_off_the_stage_still_shows_however_far_out_the_view_is() {
    let mut gpu = Gpu::new();
    // What a big brush that throws its tips around leaves: much wider than a texture can be.
    let yellow = Color([255, 230, 60, 255]);
    let far = [(-9000.0, -700.0), (150.0, 100.0), (14000.0, 900.0), (30000.0, 100.0)];
    let p = far.iter().fold(Pixels::default(), |p, at| paint(&p, tip(400.0), yellow, &[*at]));
    let size = (1400, 300);
    for zoom in [0.3f32, 0.12, 0.09, 0.05, 0.03, 0.02] {
        let to_pixels = Affine::translate(500.0, 150.0).mul(&Affine::scale(zoom, zoom));
        let view = View { size, to_pixels, around: Some(Color::WHITE) };
        let shown = gpu.show(&picture(vec![placed(&p, Affine::IDENTITY)], vec![]), &view, None);
        let seen = far.iter().map(|at| to_pixels.apply(Vec2::new(at.0, at.1))).filter(|v| (0.0..size.0 as f32).contains(&v.x));
        let mut count = 0;
        for at in seen {
            count += 1;
            let c = shown[(at.y as u32 * size.0 + at.x as u32) as usize];
            assert!(near(&c, &yellow.0, 3), "{zoom}: {c:?} at {at:?}");
        }
        assert!(count > 0);
        // Each is as big as it should be, in the color it should be.
        let paint = shown.iter().filter(|c| c[2] < 158).count() as f32;
        let radius = (paint / count as f32 / std::f32::consts::PI).sqrt();
        assert!((radius - 200.0 * zoom).abs() < 0.6, "{zoom}: {radius} pixels");
        assert!(shown.iter().all(|c| c[0] > 250 && c[1] > 226), "{zoom}: dark edges");
    }
}
