//! Effects, checked pixel by pixel.

mod gpu;

use engine::*;
use gpu::Gpu;
use std::sync::Arc;

const SIZE: (u32, u32) = (128, 96);

fn block(x: f32, y: f32, w: f32, h: f32, c: [u8; 4]) -> Placed {
    let shape = Shape::fill(geom::Path::rect(x, y, w, h), Paint::Color(Color(c)));
    Placed::new(Arc::new(Drawing::new(vec![shape])), geom::Affine::IDENTITY, Id(1))
}
fn picture(drawings: Vec<Placed>, groups: Vec<(usize, usize, Look)>) -> Picture {
    let groups = groups.into_iter().map(|(from, to, look)| Group { from, to, look, background: false }).collect();
    Picture { stage: SIZE, background: Color::WHITE, palette: Arc::default(), drawings, groups }
}
fn at(pixels: &[[u8; 4]], x: u32, y: u32) -> [u8; 4] {
    pixels[(y * SIZE.0 + x) as usize]
}
fn near(a: [u8; 4], b: [u8; 3], off: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= off)
}
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

#[test]
fn fading_a_group_is_not_fading_each_part() {
    let mut gpu = Gpu::new();
    let both = vec![block(10.0, 10.0, 60.0, 60.0, RED), block(30.0, 30.0, 60.0, 60.0, BLUE)];
    let p = gpu.draw(&picture(both, vec![(0, 2, Look::Fade(0.5))]), SIZE, None);
    assert!(near(at(&p, 15, 15), [255, 128, 128], 2) && near(at(&p, 50, 50), [128, 128, 255], 2));
    assert!(near(at(&p, 5, 5), [255, 255, 255], 0));
}

#[test]
fn a_crossfade_between_solid_pictures_stays_solid() {
    let mut gpu = Gpu::new();
    let both = vec![block(0.0, 0.0, 128.0, 96.0, RED), block(0.0, 0.0, 128.0, 96.0, BLUE)];
    let groups = vec![(0, 2, Look::Whole), (0, 1, Look::Fade(0.75)), (1, 2, Look::Arrive(0.25))];
    let p = gpu.draw(&picture(both, groups), SIZE, None);
    assert!(near(at(&p, 60, 40), [191, 0, 64], 2), "{:?}", at(&p, 60, 40));
}

#[test]
fn blur_spreads_and_keeps_the_amount_of_paint() {
    let mut gpu = Gpu::new();
    for size in [4.0, 12.0, 30.0] {
        let black = || vec![block(44.0, 28.0, 40.0, 40.0, [0, 0, 0, 255])];
        let look = |edges| Look::Blur { size, edges };
        let sharp = gpu.draw(&picture(black(), vec![]), SIZE, None);
        let soft = gpu.draw(&picture(black(), vec![(0, 1, look(false))]), SIZE, None);
        let paint = |p: &[[u8; 4]]| p.iter().map(|c| 255.0 - f64::from(c[0])).sum::<f64>();
        assert!((paint(&soft) / paint(&sharp) - 1.0).abs() < 0.03, "{size}: {}", paint(&soft) / paint(&sharp));
        // Half of it is left right at the edge, and it's the same on every side.
        let edge = [at(&soft, 44, 48)[0], at(&soft, 83, 48)[0], at(&soft, 64, 28)[0], at(&soft, 64, 67)[0]];
        assert!(edge.iter().all(|e| e.abs_diff(edge[0]) <= 3), "{size}: {edge:?}");
        assert!((90..165).contains(&edge[0]), "{size}: {edge:?}");
        // The softness matches a real Gaussian blur, half as wide as its size.
        let x = 44.0 - f64::from(size) / 2.0;
        let there = f64::from(at(&soft, x as u32, 48)[0]);
        assert!((there - 255.0 * 0.841).abs() < 24.0, "{size}: {there}");
        let kept = gpu.draw(&picture(black(), vec![(0, 1, look(true))]), SIZE, None);
        assert!(kept.iter().zip(&sharp).all(|(a, b)| near(*a, [b[0], b[1], b[2]], 3)), "a plain square with sharp edges looks the same");
    }
}

#[test]
fn colors_change_the_way_they_say() {
    let mut gpu = Gpu::new();
    let mut with = |c: [u8; 4], f: &dyn Fn(&mut [f32; 5])| {
        let mut v = [0.0; 5];
        f(&mut v);
        let look = Look::Color { brightness: v[0], contrast: v[1], saturation: v[2], warmth: v[3], hue: v[4] };
        at(&gpu.draw(&picture(vec![block(0.0, 0.0, 128.0, 96.0, c)], vec![(0, 1, look)]), SIZE, None), 60, 40)
    };
    let c = [200, 100, 50, 255];
    assert!(near(with(c, &|_| ()), [200, 100, 50], 1));
    let gray = with(c, &|v| v[2] = -1.0);
    assert!(gray[0].abs_diff(gray[1]) <= 1 && gray[1].abs_diff(gray[2]) <= 1 && gray[0].abs_diff(118) <= 2, "{gray:?}");
    assert!(near(with(c, &|v| v[1] = -1.0), [128, 128, 128], 1));
    assert!(with(c, &|v| v[0] = 0.5)[1] > 150 && with(c, &|v| v[0] = -0.5)[1] < 50);
    let warm = with(c, &|v| v[3] = 1.0);
    assert!(warm[0] > 200 && warm[2] < 50);
    assert!(near(with(RED, &|v| v[4] = 120.0), [0, 255, 0], 2));
}

#[test]
fn glow_only_comes_from_bright_parts() {
    let mut gpu = Gpu::new();
    let mut lit = |c: [u8; 4]| {
        let look = Look::Glow { size: 16.0, strength: 1.0, least: 0.5 };
        let p = Picture { background: Color([0, 0, 0, 255]), ..picture(vec![block(44.0, 28.0, 40.0, 40.0, c)], vec![(0, 1, look)]) };
        at(&gpu.draw(&p, SIZE, None), 40, 48)
    };
    assert!(lit([255, 255, 200, 255])[0] > 50);
    assert!(near(lit([60, 60, 60, 255]), [0, 0, 0], 0));
}

#[test]
fn grain_and_vignette() {
    let mut gpu = Gpu::new();
    let gray = || vec![block(0.0, 0.0, 128.0, 96.0, [128, 128, 128, 255])];
    let mut grain = |seed| gpu.draw(&picture(gray(), vec![(0, 1, Look::Grain { strength: 0.5, size: 2.0, seed })]), SIZE, None);
    let (a, again, b) = (grain(1), grain(1), grain(2));
    assert!(a == again && a != b);
    let average = a.iter().map(|c| f64::from(c[0])).sum::<f64>() / a.len() as f64;
    let varies = (a.iter().map(|c| (f64::from(c[0]) - average).powi(2)).sum::<f64>() / a.len() as f64).sqrt();
    assert!((average - 128.0).abs() < 2.0 && varies > 5.0, "{average} {varies}");
    let p = gpu.draw(&picture(gray(), vec![(0, 1, Look::Vignette { strength: 1.0, size: 0.4, softness: 0.6 })]), SIZE, None);
    assert!(near(at(&p, 64, 48), [128, 128, 128], 1) && at(&p, 1, 1)[0] < 10 && at(&p, 1, 48)[0] > 40);
}

#[test]
fn effects_on_everything_take_in_the_background() {
    let mut gpu = Gpu::new();
    let mut p = picture(vec![block(54.0, 38.0, 20.0, 20.0, RED)], vec![]);
    p.groups = vec![Group { from: 0, to: 1, look: Look::Blur { size: 10.0, edges: false }, background: true }];
    let blurred = gpu.draw(&p, SIZE, None);
    assert!(near(at(&blurred, 0, 0), [255, 255, 255], 1), "the edges of the stage stay as they were");
    assert!(at(&blurred, 50, 48)[1] < 250);
    p.groups[0].look = Look::Fade(0.25);
    assert!(near(at(&gpu.draw(&p, SIZE, None), 0, 0), [64, 64, 64], 1), "it fades to black");
    // In the app, what's beside the stage still shows.
    p.drawings.push(block(-20.0, 0.0, 20.0, 96.0, BLUE));
    p.groups[0] = Group { from: 0, to: 2, look: Look::Blur { size: 10.0, edges: false }, background: true };
    let view = render::View { size: SIZE, to_pixels: geom::Affine::translate(30.0, 0.0), around: Some(Color([40, 40, 40, 255])) };
    let out = gpu.show(&p, &view, None);
    assert!(near(at(&out, 20, 40), [0, 0, 255], 1) && near(at(&out, 3, 40), [40, 40, 40], 0));
}

#[test]
fn a_glow_on_everything_doesnt_come_in_from_outside_the_stage() {
    let mut gpu = Gpu::new();
    // Dark all over, on a white background that would show if it could.
    let mut p = picture(vec![block(0.0, 0.0, 128.0, 96.0, [20, 20, 20, 255])], vec![]);
    p.groups = vec![Group { from: 0, to: 1, look: Look::Glow { size: 20.0, strength: 1.0, least: 0.5 }, background: true }];
    for size in [SIZE, (200, 150)] {
        let out = gpu.draw(&p, size, None);
        let wrong = out.iter().filter(|c| !near(**c, [20, 20, 20], 1)).count();
        assert_eq!(wrong, 0, "at {size:?}");
    }
    p.groups[0].look = Look::Blur { size: 20.0, edges: false };
    assert!(gpu.draw(&p, SIZE, None).iter().all(|c| near(*c, [20, 20, 20], 1)));
}

#[test]
fn effects_inside_effects() {
    let mut gpu = Gpu::new();
    let blur = Look::Blur { size: 8.0, edges: false };
    let gray = Look::Color { brightness: 0.0, contrast: 0.0, saturation: -1.0, warmth: 0.0, hue: 0.0 };
    let drawings = || vec![block(10.0, 10.0, 30.0, 30.0, RED), block(60.0, 10.0, 30.0, 30.0, RED), block(60.0, 60.0, 30.0, 30.0, BLUE)];
    // Two blurred on their own, then one of them turned gray along with a third.
    let p = gpu.draw(&picture(drawings(), vec![(0, 1, blur), (1, 3, gray), (1, 2, blur)]), SIZE, None);
    let red = at(&p, 25, 25);
    let grays = [at(&p, 75, 25), at(&p, 75, 75)];
    assert!(red[0] > 250 && red[1] < 10);
    assert!(grays.iter().all(|c| c[0].abs_diff(c[1]) <= 1 && c[0] < 100), "{grays:?}");
    assert!(near(at(&p, 50, 90), [255, 255, 255], 0));
}
