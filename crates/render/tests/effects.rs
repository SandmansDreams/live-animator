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
        let look = |edges| Look::Blur { size: geom::Vec2::new(size, size), edges };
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
    p.groups = vec![Group { from: 0, to: 1, look: Look::Blur { size: geom::Vec2::new(10.0, 10.0), edges: false }, background: true }];
    let blurred = gpu.draw(&p, SIZE, None);
    assert!(near(at(&blurred, 0, 0), [255, 255, 255], 1), "the edges of the stage stay as they were");
    assert!(at(&blurred, 50, 48)[1] < 250);
    p.groups[0].look = Look::Fade(0.25);
    assert!(near(at(&gpu.draw(&p, SIZE, None), 0, 0), [64, 64, 64], 1), "it fades to black");
    // In the app, what's beside the stage still shows.
    p.drawings.push(block(-20.0, 0.0, 20.0, 96.0, BLUE));
    p.groups[0] = Group { from: 0, to: 2, look: Look::Blur { size: geom::Vec2::new(10.0, 10.0), edges: false }, background: true };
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
    p.groups[0].look = Look::Blur { size: geom::Vec2::new(20.0, 20.0), edges: false };
    assert!(gpu.draw(&p, SIZE, None).iter().all(|c| near(*c, [20, 20, 20], 1)));
}

#[test]
fn effects_inside_effects() {
    let mut gpu = Gpu::new();
    let blur = Look::Blur { size: geom::Vec2::new(8.0, 8.0), edges: false };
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

#[test]
fn gradients_show_where_they_lie() {
    let mut gpu = Gpu::new();
    let stops = |a: [u8; 4], b: [u8; 4]| vec![Stop { at: 0.0, color: Color(a) }, Stop { at: 1.0, color: Color(b) }];
    let mut draw = |g: Gradient, width: Option<f32>| {
        let paint = Paint::Gradient(Arc::new(g));
        let path = if width.is_some() { geom::Path::line(geom::Vec2::new(14.0, 48.0), geom::Vec2::new(114.0, 48.0)) } else { geom::Path::rect(14.0, 8.0, 100.0, 80.0) };
        let shape = Shape { width, ..Shape::fill(path, paint) };
        gpu.draw(&picture(vec![Placed::new(Arc::new(Drawing::new(vec![shape])), geom::Affine::IDENTITY, Id(1))], vec![]), SIZE, None)
    };
    let flat = |a, b| Gradient { stops: stops(a, b), ..Gradient::from_color(Color(a), false) }.along(geom::Vec2::new(14.0, 48.0), geom::Vec2::new(114.0, 48.0));
    for width in [None, Some(20.0)] {
        let p = draw(flat(RED, BLUE), width);
        assert!(near(at(&p, 15, 48), [252, 0, 3], 4) && near(at(&p, 64, 48), [127, 0, 128], 4) && near(at(&p, 112, 48), [3, 0, 252], 4), "{width:?}: {:?}", at(&p, 64, 48));
    }
    // Fading out never goes through gray, as mixing it the other way would.
    let p = draw(flat(RED, [255, 0, 0, 0]), None);
    assert!(near(at(&p, 64, 48), [255, 128, 128], 4), "{:?}", at(&p, 64, 48));
    let p = draw(flat(RED, [0, 0, 255, 0]), None);
    assert!(near(at(&p, 64, 48), [191, 128, 191], 5), "{:?}", at(&p, 64, 48));

    let round = Gradient { round: true, stops: stops(RED, BLUE), ..Gradient::from_color(Color(RED), true) }.over(&geom::Rect::new(24.0, 28.0, 104.0, 68.0));
    let p = draw(round.clone(), None);
    // Half as tall as it's wide, and blue all around it.
    assert!(near(at(&p, 64, 48), [252, 0, 3], 6) && near(at(&p, 84, 48), [126, 0, 129], 6) && near(at(&p, 64, 58), [124, 0, 131], 8), "{:?} {:?}", at(&p, 84, 48), at(&p, 64, 58));
    assert!(near(at(&p, 16, 10), [0, 0, 255], 1));
    let p = draw(Gradient { focus: 0.5, ..round.clone() }, None);
    assert!(near(at(&p, 84, 48), [252, 0, 3], 8) && at(&p, 64, 48)[2] > 60, "the highlight didn't move: {:?}", at(&p, 84, 48));
    let half = Gradient { stops: stops(RED, BLUE), ..Gradient::from_color(Color(RED), false) }.along(geom::Vec2::new(14.0, 48.0), geom::Vec2::new(64.0, 48.0));
    for (past, there) in [(Past::Hold, [0, 0, 255]), (Past::Repeat, [127, 0, 128]), (Past::Mirror, [127, 0, 128])] {
        assert!(near(at(&draw(Gradient { past, ..half.clone() }, None), 89, 48), there, 5), "{past:?}");
    }
    let mut near_end = |past| at(&draw(Gradient { past, ..half.clone() }, None), 70, 48);
    assert!(near_end(Past::Repeat)[0] > 200 && near_end(Past::Mirror)[2] > 200);
    // Squashed flat, it's all the last color.
    let p = draw(round.placed(geom::Affine::scale(0.0, 1.0)), None);
    assert!(near(at(&p, 64, 48), [0, 0, 255], 1));
}

#[test]
fn a_tint_looks_the_same_however_its_drawn() {
    let mut gpu = Gpu::new();
    let tone = Tone { times: [0.5, 0.5, -0.5], plus: [0.0, 0.4, 0.6] };
    let shapes = || vec![block(10.0, 10.0, 60.0, 60.0, [255, 60, 0, 255]), block(30.0, 30.0, 60.0, 60.0, [0, 60, 200, 128])];
    // By itself it goes into the colors, but with something that only works on pixels it can't.
    let nothing = Look::Color { brightness: 0.0, contrast: 0.0, saturation: 0.0, warmth: 0.0, hue: 0.0 };
    let quick = gpu.draw(&picture(shapes(), vec![(0, 2, Look::Tone(tone))]), SIZE, None);
    let slow = gpu.draw(&picture(shapes(), vec![(0, 2, Look::Tone(tone)), (0, 2, nothing)]), SIZE, None);
    assert!(quick.iter().zip(&slow).all(|(a, b)| near(*a, [b[0], b[1], b[2]], 3)));
    assert!(near(at(&quick, 15, 15), [128, 132, 153], 1) && near(at(&quick, 5, 5), [255, 255, 255], 0), "{:?}", at(&quick, 15, 15));

    // Tints inside each other, with a fade and a blur between them.
    let red = Tone::tint([1.0, 0.0, 0.0], 0.5);
    let groups = |extra: Vec<(usize, usize, Look)>| [vec![(0, 2, Look::Tone(red)), (0, 2, Look::Fade(0.7)), (0, 2, Look::Blur { size: geom::Vec2::new(6.0, 6.0), edges: false }), (0, 1, Look::Tone(tone))], extra].concat();
    let quick = gpu.draw(&picture(shapes(), groups(vec![])), SIZE, None);
    let slow = gpu.draw(&picture(shapes(), groups(vec![(0, 1, nothing)])), SIZE, None);
    let off = quick.iter().zip(&slow).map(|(a, b)| (0..3).map(|n| a[n].abs_diff(b[n])).max().unwrap()).max().unwrap();
    assert!(off <= 4, "{off}");
}

#[test]
fn a_mask_only_lets_through_what_is_inside_it() {
    let mut gpu = Gpu::new();
    let whole = || block(0.0, 0.0, 128.0, 96.0, BLUE);
    let red = || block(10.0, 10.0, 60.0, 60.0, RED);
    let mask = |c: [u8; 4]| block(40.0, 40.0, 60.0, 40.0, c);
    let white = [255, 255, 255];
    let draw = |gpu: &mut Gpu, drawings: Vec<Placed>, groups: Vec<(usize, usize, Look)>| gpu.draw(&picture(drawings, groups), SIZE, None);
    // What's under the masked drawings isn't touched, and the mask itself can't be seen.
    let p = draw(&mut gpu, vec![whole(), red(), mask([0, 255, 0, 255])], vec![(1, 3, Look::Masked { by: 1 })]);
    assert!(near(at(&p, 50, 50), [255, 0, 0], 0) && near(at(&p, 20, 20), [0, 0, 255], 0) && near(at(&p, 90, 70), [0, 0, 255], 0));
    // One that's half see-through lets half of it through.
    let p = draw(&mut gpu, vec![red(), mask([0, 255, 0, 128])], vec![(0, 2, Look::Masked { by: 1 })]);
    assert!(near(at(&p, 50, 50), [255, 127, 127], 2) && near(at(&p, 20, 20), white, 0), "{:?}", at(&p, 50, 50));
    // Blurring the mask makes its edge soft, and blurring the whole thing works too.
    let soft = Look::Blur { size: geom::Vec2::new(16.0, 16.0), edges: false };
    let p = draw(&mut gpu, vec![whole(), mask(RED)], vec![(0, 2, Look::Masked { by: 1 }), (1, 2, soft)]);
    let edge = at(&p, 40, 60);
    assert!((90..165).contains(&edge[0]) && edge[2] == 255 && near(at(&p, 70, 60), [0, 0, 255], 12) && near(at(&p, 5, 5), white, 2), "{edge:?}");
    let p = draw(&mut gpu, vec![whole(), mask(RED)], vec![(0, 2, soft), (0, 2, Look::Masked { by: 1 })]);
    assert!((90..165).contains(&at(&p, 40, 60)[0]) && near(at(&p, 5, 5), white, 2));
    // A mask in a mask: only where both are.
    let small = block(45.0, 45.0, 10.0, 10.0, RED);
    let p = draw(&mut gpu, vec![whole(), mask(RED), small], vec![(0, 3, Look::Masked { by: 1 }), (0, 2, Look::Masked { by: 1 })]);
    assert!(near(at(&p, 50, 50), [0, 0, 255], 0) && near(at(&p, 80, 60), white, 0) && near(at(&p, 20, 20), white, 0));
    // A tint around it goes into the colors, and changes nothing about the mask.
    let p = draw(&mut gpu, vec![red(), mask(RED)], vec![(0, 2, Look::Tone(Tone::tint([0.0, 0.0, 1.0], 1.0))), (0, 2, Look::Masked { by: 1 })]);
    assert!(near(at(&p, 50, 50), [0, 0, 255], 0) && near(at(&p, 20, 20), white, 0));
}

/// What a blend mode makes of two solid colors, by the formulas that every program uses.
fn blended(mode: Blend, under: [f32; 3], over: [f32; 3]) -> [f32; 3] {
    let light = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let strength = |c: [f32; 3]| c.iter().copied().fold(0.0, f32::max) - c.iter().copied().fold(1.0, f32::min);
    let lit = |c: [f32; 3], l: f32| {
        let c = c.map(|v| v + l - light(c));
        let (l, low, high) = (light(c), c.iter().copied().fold(1.0, f32::min), c.iter().copied().fold(0.0, f32::max));
        let c = if low < 0.0 { c.map(|v| l + (v - l) * l / (l - low)) } else { c };
        if high > 1.0 { c.map(|v| l + (v - l) * (1.0 - l) / (high - l)) } else { c }
    };
    let strong = |c: [f32; 3], s: f32| {
        let low = c.iter().copied().fold(1.0, f32::min);
        c.map(|v| if strength(c) > 0.0 { (v - low) * s / strength(c) } else { 0.0 })
    };
    let hard = |b: f32, s: f32| if s <= 0.5 { b * 2.0 * s } else { b + (2.0 * s - 1.0) - b * (2.0 * s - 1.0) };
    let each = |f: &dyn Fn(f32, f32) -> f32| std::array::from_fn(|n| f(under[n], over[n]));
    match mode {
        Blend::Normal => over,
        Blend::Darken => each(&f32::min),
        Blend::Multiply => each(&|b, s| b * s),
        Blend::ColorBurn => each(&|b, s| if b >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - b) / s).min(1.0) }),
        Blend::Lighten => each(&f32::max),
        Blend::Screen => each(&|b, s| b + s - b * s),
        Blend::ColorDodge => each(&|b, s| if b <= 0.0 { 0.0 } else if s >= 1.0 { 1.0 } else { (b / (1.0 - s)).min(1.0) }),
        Blend::Add => each(&|b, s| (b + s).min(1.0)),
        Blend::Overlay => each(&|b, s| hard(s, b)),
        Blend::HardLight => each(&hard),
        Blend::SoftLight => each(&|b, s| {
            let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
            if s <= 0.5 { b - (1.0 - 2.0 * s) * b * (1.0 - b) } else { b + (2.0 * s - 1.0) * (d - b) }
        }),
        Blend::Difference => each(&|b, s| (b - s).abs()),
        Blend::Exclusion => each(&|b, s| b + s - 2.0 * b * s),
        Blend::Hue => lit(strong(over, strength(under)), light(under)),
        Blend::Saturation => lit(strong(under, strength(over)), light(under)),
        Blend::Color => lit(over, light(under)),
        Blend::Luminosity => lit(under, light(over)),
    }
}

#[test]
fn every_blend_mode_mixes_colors_the_usual_way() {
    let mut gpu = Gpu::new();
    for (under, over) in [([200, 120, 40], [60, 160, 220]), ([30, 90, 210], [240, 200, 20]), ([128, 128, 128], [255, 0, 0])] {
        let solid = |[r, g, b]: [u8; 3]| [r, g, b, 255];
        for mode in Blend::ALL.iter().flat_map(|a| *a) {
            let both = vec![block(0.0, 0.0, 128.0, 96.0, solid(under)), block(40.0, 40.0, 40.0, 40.0, solid(over))];
            let p = gpu.draw(&picture(both, vec![(1, 2, Look::Blend(*mode))]), SIZE, None);
            let part = |c: [u8; 3]| c.map(|v| f32::from(v) / 255.0);
            let want = blended(*mode, part(under), part(over)).map(|v| (v * 255.0).round() as u8);
            assert!(near(at(&p, 60, 60), want, 2), "{}: {:?} and not {want:?}", mode.name(), at(&p, 60, 60));
            assert!(near(at(&p, 10, 10), under, 0), "nothing happens around it");
        }
    }
}

#[test]
fn blending_goes_with_everything_else() {
    let mut gpu = Gpu::new();
    let gray = [128, 128, 128, 255];
    let half = || block(0.0, 0.0, 128.0, 96.0, gray);
    let red = || block(20.0, 20.0, 60.0, 60.0, [255, 128, 0, 255]);
    let multiply = Look::Blend(Blend::Multiply);
    // The background counts as something under it.
    let mut p = picture(vec![red()], vec![(0, 1, multiply)]);
    p.background = Color(gray);
    assert!(near(at(&gpu.draw(&p, SIZE, None), 50, 50), [128, 64, 0], 1));
    // Without anything there, it's just itself.
    p.background = Color([0; 4]);
    assert_eq!(at(&gpu.draw(&p, SIZE, None), 50, 50), [255, 128, 0, 255]);
    // Half faded, it does half as much.
    let p = gpu.draw(&picture(vec![half(), red()], vec![(1, 2, multiply), (1, 2, Look::Fade(0.5))]), SIZE, None);
    assert!(near(at(&p, 50, 50), [128, 96, 64], 2), "{:?}", at(&p, 50, 50));
    // Its effects are done before it's blended, also the slow ones.
    let blur = Look::Blur { size: geom::Vec2::new(16.0, 16.0), edges: false };
    let p = gpu.draw(&picture(vec![half(), red()], vec![(1, 2, multiply), (1, 2, blur)]), SIZE, None);
    let edge = at(&p, 80, 50);
    assert!(near(at(&p, 50, 50), [128, 64, 0], 4) && (60..100).contains(&edge[2]) && near(edge, [128, 96, 64], 8), "{edge:?}");
    // Through a mask, it still sees what's under that.
    let mask = block(40.0, 0.0, 88.0, 96.0, RED);
    let p = gpu.draw(&picture(vec![half(), red(), mask], vec![(1, 3, multiply), (1, 3, Look::Masked { by: 1 })]), SIZE, None);
    assert!(near(at(&p, 50, 50), [128, 64, 0], 1) && near(at(&p, 30, 50), [128, 128, 128], 0) && near(at(&p, 100, 50), [128, 128, 128], 0));
    // A tint around both changes what comes out, and not what goes in.
    let tone = Tone { times: [0.5, 1.0, 1.0], plus: [0.0, 0.0, 0.5] };
    let p = gpu.draw(&picture(vec![half(), red()], vec![(0, 2, Look::Tone(tone)), (1, 2, multiply)]), SIZE, None);
    assert!(near(at(&p, 50, 50), [64, 64, 128], 2), "{:?}", at(&p, 50, 50));
}

#[test]
fn shadows_and_shades_follow_the_shape() {
    let mut gpu = Gpu::new();
    let sharp = |inside, rest| Look::Shadow { color: Color([0, 0, 255, 128]), size: geom::Vec2::ZERO, by: geom::Vec2::new(10.0, 6.0), strength: 1.0, inside, rest };
    let mut draw = |look| gpu.draw(&picture(vec![block(30.0, 30.0, 40.0, 30.0, RED)], vec![(0, 1, look)]), SIZE, None);
    let under = [127, 127, 255];
    let p = draw(sharp(false, Rest::Shown));
    assert!(near(at(&p, 50, 45), [255, 0, 0], 1) && near(at(&p, 75, 60), under, 2) && near(at(&p, 35, 63), [255; 3], 1) && near(at(&p, 82, 50), [255; 3], 1));
    let p = draw(sharp(false, Rest::Cut));
    assert!(near(at(&p, 50, 45), [255; 3], 1) && near(at(&p, 75, 60), under, 2));
    let p = draw(sharp(false, Rest::Hidden));
    assert!(near(at(&p, 50, 45), under, 2) && near(at(&p, 32, 32), [255; 3], 1));
    // Inside, it's along the edges it moves away from, and nothing shows outside.
    let p = draw(sharp(true, Rest::Shown));
    assert!(near(at(&p, 33, 45), [127, 0, 128], 2) && near(at(&p, 60, 45), [255, 0, 0], 1) && near(at(&p, 75, 60), [255; 3], 1));
    let p = draw(sharp(true, Rest::Cut));
    assert!(near(at(&p, 33, 45), under, 2) && near(at(&p, 60, 45), [255; 3], 1));

    // Stronger makes a soft one reach further, up to a solid outline.
    let glow = |strength| Look::Shadow { color: Color([0, 0, 0, 255]), size: geom::Vec2::new(12.0, 12.0), by: geom::Vec2::ZERO, strength, inside: false, rest: Rest::Shown };
    let mut beside = |strength| at(&gpu.draw(&picture(vec![block(30.0, 30.0, 40.0, 30.0, RED)], vec![(0, 1, glow(strength))]), SIZE, None), 74, 45)[0];
    let (weak, usual, strong) = (beside(0.5), beside(1.0), beside(50.0));
    assert!(weak > usual && usual > 150 && strong == 0, "{weak} {usual} {strong}");
}

#[test]
fn a_bevel_has_light_on_one_side_and_shade_on_the_other() {
    let mut gpu = Gpu::new();
    let by = geom::Vec2::new(4.0, 4.0);
    let mut draw = |inside, outside| {
        let look = Look::Bevel { light: Color::WHITE, dark: Color([0, 0, 0, 255]), size: geom::Vec2::new(3.0, 3.0), by, strength: 1.0, inside, outside, rest: Rest::Shown };
        let mut p = picture(vec![block(30.0, 30.0, 40.0, 30.0, RED)], vec![(0, 1, look)]);
        p.background = Color([128, 128, 128, 255]);
        gpu.draw(&p, SIZE, None)
    };
    let p = draw(true, false);
    assert!(at(&p, 31, 45)[1] > 150 && at(&p, 68, 45)[0] < 90 && near(at(&p, 50, 45), [255, 0, 0], 2));
    assert!(near(at(&p, 27, 45), [128; 3], 1) && near(at(&p, 73, 45), [128; 3], 1));
    let p = draw(false, true);
    assert!(near(at(&p, 31, 45), [255, 0, 0], 1) && at(&p, 27, 45)[0] > 190 && at(&p, 72, 45)[0] < 60);
}

#[test]
fn a_blur_can_go_one_way_only() {
    let mut gpu = Gpu::new();
    for much in [6.0, 60.0] {
        let look = Look::Blur { size: geom::Vec2::new(much, 0.0), edges: false };
        let p = gpu.draw(&picture(vec![block(44.0, 28.0, 40.0, 40.0, BLUE)], vec![(0, 1, look)]), SIZE, None);
        let row = |y| (0..SIZE.0).map(|x| at(&p, x, y)).collect::<Vec<_>>();
        assert!(row(27).iter().all(|c| near(*c, [255; 3], 1)) && row(28) == row(50) && row(67) == row(50), "{much}");
        assert!((5..250).contains(&row(50)[43][0]), "{much}");
    }
}

/// Every size of blur needs textures of its own size. They used to pile up while it was dragged, until
/// the whole computer stopped.
#[test]
fn dragging_the_size_of_a_blur_does_not_pile_up_memory() {
    let mut gpu = Gpu::new();
    let mut draw = |blur: f32, zoom: f32| {
        let square = vec![block(44.0, 28.0, 40.0, 40.0, RED)];
        let looks = vec![(0, 1, Look::Glow { size: 34.0, strength: 1.0, least: 0.0 }), (0, 1, Look::Glow { size: 146.0, strength: 0.9, least: 0.5 }), (0, 1, Look::Blur { size: geom::Vec2::new(blur, blur), edges: true })];
        let p = Picture { stage: (640, 360), ..picture(square, looks) };
        let view = render::View { size: (640, 360), to_pixels: geom::Affine::scale(zoom, zoom), around: Some(Color::WHITE) };
        gpu.finish(&p, &view, None);
        gpu.effect_memory() >> 20
    };
    let sizes = (0..=25).map(|n| draw(n as f32 * 20.0, 1.0)).collect::<Vec<_>>();
    println!("{sizes:?}");
    let alone = (0..3).map(|_| draw(500.0, 1.0)).last().unwrap();
    // The 256 MB it may keep, and what one draw needs.
    let most = *sizes.iter().max().unwrap();
    assert!(most <= 256 + alone, "{most} MB, when the widest needs {alone}");
    // Zooming in makes a blur wider still.
    let close = (0..3).map(|_| draw(500.0, 8.0)).last().unwrap();
    println!("{alone} MB, and {close} MB zoomed in");
    assert!(close < 1200, "{close} MB when zoomed in");
}
