//! A campfire painted frame by frame with the pixel brushes that come with the app, next to a stroke
//! of each of them.

use super::*;
use brushes::Library;
use engine::settings::{PIXEL_SIZE, Value};
use engine::{Brushed, Ink, Painting, Pixels};
use geom::brush::Sample;

struct Paints(Library);

impl Paints {
    /// Paints a stroke through some points, pressed harder in the middle of it.
    fn stroke(&mut self, on: Pixels, name: &str, size: Option<i64>, c: u32, points: &[Vec2], seed: u64) -> Pixels {
        let brush = self.0.all().find(|b| b.name == name).unwrap().clone();
        let mut how = brush.how.clone();
        if let Some(size) = size {
            how.insert(PIXEL_SIZE.into(), Value::Number(size));
        }
        let tip = engine::PixelTip { seed, ..self.0.tip(&brush.id, &how) };
        let mut painting = Painting::new(on, tip, Ink::Color(rgb(c)));
        for (n, p) in points.iter().enumerate() {
            let t = n as f32 / (points.len() - 1).max(1) as f32;
            painting.go(&Sample::new(*p, (t * std::f32::consts::PI).sin().powf(0.6).max(0.08)));
        }
        painting.end(None);
        painting.shown().clone()
    }
}

/// Points along a wavy line.
fn wave(from: Vec2, to: Vec2, high: f32, turns: f32, start: f32) -> Vec<Vec2> {
    (0..=30).map(|n| n as f32 / 30.0).map(|t| from.lerp(to, t) + v(0.0, ((t * turns + start) * std::f32::consts::TAU).sin() * high)).collect()
}

pub fn campfire() -> Project {
    const LEN: i64 = 96;
    /// How many different flames there are, and how long each one shows.
    const FLAMES: i64 = 8;
    const HOLD: i64 = 3;
    // Nothing is saved in it.
    let mut paints = Paints(Library::open(&std::env::temp_dir().join("no brushes here")).0);
    let mut m = Making::new("Ground (dry brush, charcoal)", 0x1A_1D2E);
    let ground = m.first();
    let mut on = Pixels::default();
    for n in 0..7 {
        let y = 890.0 + n as f32 * 34.0;
        on = paints.stroke(on, "Dry Brush", Some(120), [0x2C_3A35, 0x35_4A3C, 0x27_3330][n % 3], &wave(v(840.0, y), v(1990.0, y - 10.0), 8.0, 1.5, n as f32 * 0.3), n as u64);
    }
    for (n, (a, b)) in [((1210.0, 905.0), (1560.0, 850.0)), ((1230.0, 850.0), (1550.0, 910.0)), ((1290.0, 925.0), (1480.0, 920.0))].into_iter().enumerate() {
        let (a, b) = (v(a.0, a.1), v(b.0, b.1));
        on = paints.stroke(on, "Round", Some(44), 0x4A_2F22, &wave(a, b, 3.0, 1.0, 0.0), 40);
        on = paints.stroke(on, "Charcoal", Some(34), 0x9A_6238, &wave(a - v(0.0, 9.0), b - v(0.0, 9.0), 3.0, 1.0, 0.0), 50 + n as u64);
    }
    m.run(Command::Paint { layer: ground, frame: 0, hold: LEN, pixels: on, how: Brushed::Painted });

    let sky = m.under("Stars (soft round)");
    let mut on = Pixels::default();
    for n in 0..130u64 {
        // Spread out evenly, without lining up.
        let (across, down) = (n as f32 * 0.618_034 % 1.0, n as f32 * 0.754_878 % 1.0);
        let at = v(850.0 + across * 1050.0, 20.0 + down * 520.0);
        on = paints.stroke(on, "Soft Round", Some(4 + (n * 7 % 5) as i64), [0xDF_E6FF, 0x9A_A8E0, 0xF7_E3C0][n as usize % 3], &[at, at, at], n);
    }
    m.run(Command::Paint { layer: sky, frame: 0, hold: LEN, pixels: on, how: Brushed::Painted });

    let glow = m.layer("Glow (soft round)");
    let flames = m.layer("Flames (one painting per cel)");
    let sparks = m.layer("Sparks (splatter)");
    for cel in 0..LEN / HOLD {
        let n = cel % FLAMES;
        let turn = n as f32 / FLAMES as f32;
        let sway = |k: f32| ((turn + k) * std::f32::consts::TAU).sin();
        let paint = |m: &mut Making, layer: Id, pixels: Pixels| {
            m.run(Command::Paint { layer, frame: cel * HOLD, hold: HOLD, pixels, how: Brushed::Painted });
        };
        let at = v(1385.0, 770.0);
        paint(&mut m, glow, paints.stroke(Pixels::default(), "Airbrush", Some(760 + (sway(0.2) * 40.0) as i64), 0xB8_4A20, &[at, at + v(300.0, 0.0), at - v(300.0, 0.0), at + v(200.0, 0.0), at], 1));
        // Red at the outside, then orange and yellow, each thinner and lower.
        let mut on = Pixels::default();
        for (layer, (c, size, high)) in [(0xD6_3A1E, 92, 400.0), (0xF2_7A22, 70, 300.0), (0xFF_C845, 48, 190.0)].into_iter().enumerate() {
            for tongue in -2..=2 {
                let side = tongue as f32;
                let tall = high * (1.0 - side.abs() * 0.24) * (1.0 + sway(side * 0.37 + layer as f32 * 0.2) * 0.16);
                let foot = v(1385.0 + side * (58.0 - layer as f32 * 14.0), 868.0);
                let path: Vec<Vec2> = (0..=24)
                    .map(|k| k as f32 / 24.0)
                    .map(|t| foot + v(-side * 20.0 * t + ((t * 1.3 - turn * 2.0 + side * 0.2) * std::f32::consts::TAU).sin() * 26.0 * t, -tall * t))
                    .collect();
                on = paints.stroke(on, "Chalk", Some(size), c, &path, (n * 100 + layer as i64 * 10 + tongue + 5) as u64);
            }
        }
        paint(&mut m, flames, on);
        let mut on = Pixels::default();
        for k in 0..9 {
            // Each one goes all the way up while the flames go around once.
            let t = (k as f32 / 9.0 + turn) % 1.0;
            let at = v(1385.0 + ((k * 5 % 9) as f32 - 4.0) * (14.0 + 34.0 * t) + (t * 9.0 + k as f32).sin() * 16.0, 660.0 - t * 460.0);
            on = paints.stroke(on, "Splatter", Some((30.0 * (1.0 - t * 0.7)) as i64), 0xFF_B347, &[at, at, at], k as u64 + 900);
        }
        paint(&mut m, sparks, on);
    }

    let strokes = m.layer("A stroke of each brush");
    let names: Vec<String> = paints.0.all().map(|b| b.name.clone()).collect();
    let (mut on, mut words) = (Pixels::default(), Vec::new());
    for (n, name) in names.iter().enumerate() {
        let y = 70.0 + n as f32 * 94.0;
        // The airbrush only leaves a little at a time, and one pixel is hard to see.
        let size = match name.as_str() {
            "Hard Pixels" => Some(5),
            "Soft Round" | "Dry Brush" | "Charcoal" | "Spray" | "Splatter" => Some(56),
            "Airbrush" => Some(80),
            _ => None,
        };
        on = paints.stroke(on, name, size, 0xF4_EBD9, &wave(v(300.0, y), v(780.0, y), 16.0, 1.0, 0.5), n as u64);
        let mut title = letters(name, 30.0, v(0.0, y), color(0x9F_A6BF));
        let left = title.iter().map(|s| s.bounds().min.x).fold(f32::INFINITY, f32::min);
        title.iter_mut().for_each(|s| *s = s.transformed(&geom::Affine::translate(50.0 - left, 0.0)));
        words.extend(title);
    }
    m.run(Command::Paint { layer: strokes, frame: 0, hold: LEN, pixels: on, how: Brushed::Painted });
    let labels = m.layer("Their names");
    m.cel(labels, 0, LEN, words);
    m.layer("Paint here");
    m.done()
}
