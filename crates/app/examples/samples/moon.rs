//! "The Moon Slipped", a short film made of nothing but the app's shapes, scenes and tweens.
//!
//! A sleepy moon falls out of the sky and into a lake. A fox fishes it out again and slings it
//! back, and gets to keep its nightcap. Everything that happens is on one world, a scene as long as
//! the film. The camera is that scene, moved and scaled on the main timeline.

use crate::{Making, color, f, letters, polygon, read, rgb, v};
use engine::effects::What;
use engine::title::Words;
use engine::*;
use geom::{Affine, Path, Vec2};
use std::path::Path as File;

/// Two seconds of 3 beats, at 24 frames a second and 90 beats a minute.
const BAR: i64 = 48;
const END: i64 = BAR * 14;
/// The top of the water.
const WATER: f32 = 700.0;
/// Where the moon belongs.
const HOME: Vec2 = Vec2 { x: 1380.0, y: -420.0 };
/// Where it ends up at the bottom of the lake.
const SUNK: Vec2 = Vec2 { x: 1330.0, y: 1130.0 };

const NIGHT: u32 = 0x12_183C;
const CREAM: u32 = 0xFF_F6DC;
const INK: u32 = 0x2A_1F33;

/// When the moon falls, hits the water, and is back out of it.
const SLIP: i64 = 120;
const HIT: i64 = 144;
const POP: i64 = 336;
/// When it lands in the boat, starts being swung, is let go, and is home.
const SEATED: i64 = 370;
const SWING: i64 = 432;
const LET_GO: i64 = 480;
const BACK: i64 = 512;
/// When the nightcap lands on the fox.
const CAPPED: i64 = 212;
/// When the hook gets to the moon.
const BITE: i64 = 276;

/// Where something goes at a frame: its place, its scale each way, its turn, and how it moves on.
type Pose = (i64, Vec2, (f32, f32), f32, Ease);

fn p(svg: &str, paint: &Paint) -> Shape {
    Shape::fill(Path::from_svg(svg).unwrap(), paint.clone())
}
fn line(svg: &str, paint: &Paint, width: f32) -> Shape {
    Shape::line(Path::from_svg(svg).unwrap(), paint.clone(), width)
}
fn round(x: f32, y: f32, rx: f32, ry: f32, paint: &Paint) -> Shape {
    Shape::fill(Path::ellipse(x, y, rx, ry), paint.clone())
}
fn clear(c: u32, alpha: u8) -> Paint {
    let Color([r, g, b, _]) = rgb(c);
    Paint::Color(Color([r, g, b, alpha]))
}
/// A value that eases from one mark to the next.
fn along(marks: &[(i64, f32)], frame: i64) -> f32 {
    let after = marks.partition_point(|m| m.0 <= frame);
    let Some(from) = after.checked_sub(1).map(|n| marks[n]) else { return marks[0].1 };
    let Some(to) = marks.get(after) else { return from.1 };
    let t = (frame - from.0) as f32 / (to.0 - from.0) as f32;
    from.1 + (to.1 - from.1) * t * t * (3.0 - 2.0 * t)
}
fn wave(n: f32) -> f32 {
    (n * std::f32::consts::TAU).sin()
}

/// The colors that can be changed for the whole film at once.
struct Inks {
    fox: Paint,
    moon: Paint,
    cap: Paint,
    boat: Paint,
    cream: Paint,
    ink: Paint,
}

impl Making {
    /// Makes a scene out of everything `draw` puts on new layers.
    fn build(&mut self, name: &str, draw: impl FnOnce(&mut Making)) -> Id {
        let layers = |m: &Making| m.0.project().main.layers.iter().map(|l| (l.id, l.items.iter().map(|i| i.id).collect::<Vec<_>>())).collect::<Vec<_>>();
        let before = layers(self);
        let is_new = |id: Id| !before.iter().any(|b| b.0 == id);
        draw(self);
        let items = layers(self).into_iter().filter(|l| is_new(l.0)).flat_map(|l| l.1).collect();
        let (scene, _) = self.scene(items, name);
        for (layer, _) in layers(self) {
            if is_new(layer) {
                self.run(Command::DeleteLayer(layer));
            }
        }
        scene
    }
    /// An instance on `[from, to)`.
    fn put(&mut self, layer: Id, scene: Id, (from, to): (i64, i64)) -> Id {
        let item = self.run(Command::PlaceScene { scene, layer, frame: from, at: Vec2::ZERO })[0];
        self.hold(item, to - from);
        // Its own 0, 0 goes on the timeline's.
        self.poses(item, Vec2::ZERO, &[(from, Vec2::ZERO, (1.0, 1.0), 0.0, Ease::Even)]);
        item
    }
    /// Moves an item so that the point `about` inside it goes from place to place. Frames count
    /// from the start of the timeline.
    fn poses(&mut self, item: Id, about: Vec2, poses: &[Pose]) {
        let start = crate::rate().frame_at(self.item(item).start);
        let last = start + crate::rate().frame_at(self.item(item).len) - 1;
        if poses.len() > 1 {
            self.run(Command::Tween(vec![item]));
        }
        let pivot = self.item(item).motion().unwrap().pivot;
        let end = poses.last().filter(|p| poses.len() > 1 && p.0 < last).map(|p| (last, p.1, p.2, p.3, p.4));
        for (frame, to, scale, turn, ease) in poses.iter().copied().chain(end) {
            let place = Place { at: Vec2::ZERO, scale: v(scale.0, scale.1), turn, skew: 0.0 };
            let place = Place { at: to + place.matrix(Vec2::ZERO).apply(pivot - about), ..place };
            if poses.len() > 1 {
                let at = f(frame - start);
                if !self.item(item).motion().unwrap().keys.iter().any(|k| k.at == at) {
                    self.run(Command::AddKey { item, frame });
                }
                self.run(Command::SetPlaces { places: vec![(item, place)], frame });
                self.run(Command::SetEase { item, frame, ease });
            } else {
                self.run(Command::SetPlaces { places: vec![(item, place)], frame });
            }
        }
    }
    /// How an item lies on its timeline at a frame.
    fn lies(&self, item: Id, frame: i64) -> Affine {
        let i = self.item(item);
        i.motion().unwrap().matrix_at(f(frame) - i.start)
    }
    /// A drawing that keeps still, on `[from, to)`.
    fn still(&mut self, layer: Id, (from, to): (i64, i64), shapes: Vec<Shape>) -> Id {
        self.cel(layer, from, to - from, shapes)
    }
}

// ----- the cast -----------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Asleep,
    Awake,
    Surprised,
    Sad,
    Trying,
    Happy,
}

/// The middle of the moon is at 0, 0.
fn moon(m: &mut Making, inks: &Inks, mood: Mood, name: &str) -> Id {
    m.build(name, |m| {
        const LEN: i64 = 48;
        // Each ring of light goes on a layer of its own, so they add up.
        for (n, (size, alpha)) in [(330.0, 16), (235.0, 26), (165.0, 44)].into_iter().enumerate() {
            let layer = m.layer(&format!("Glow {}", n + 1));
            let ring = m.still(layer, (0, LEN), vec![round(0.0, 0.0, size, size, &clear(0xFF_EFB0, alpha))]);
            let big = 1.04 + n as f32 * 0.015;
            m.poses(ring, Vec2::ZERO, &[(0, Vec2::ZERO, (1.0, 1.0), 0.0, Ease::Both), (24, Vec2::ZERO, (big, big), 0.0, Ease::Both), (LEN - 1, Vec2::ZERO, (1.0, 1.0), 0.0, Ease::Both)]);
        }
        let body = m.layer("Moon");
        let shade = color(0xEE_D793);
        m.still(body, (0, LEN), vec![
            round(0.0, 0.0, 105.0, 105.0, &shade),
            Shape::fill(Path::ellipse(-9.0, -9.0, 94.0, 94.0), inks.moon.clone()),
            round(-62.0, -36.0, 15.0, 12.0, &shade),
            round(58.0, -58.0, 11.0, 9.0, &shade),
            round(66.0, 38.0, 17.0, 14.0, &shade),
            round(-46.0, 62.0, 11.0, 9.0, &shade),
        ]);
        let face = m.layer("Face");
        let ink = &inks.ink;
        let blush = color(0xF7_B7A0);
        let mut shapes = vec![round(-52.0, 20.0, 16.0, 10.0, &blush), round(48.0, 20.0, 16.0, 10.0, &blush)];
        match mood {
            Mood::Asleep => shapes.extend([line("M -46 -4 Q -32 12 -18 -4", ink, 6.0), line("M 14 -4 Q 28 12 42 -4", ink, 6.0), round(-2.0, 32.0, 8.0, 6.0, ink)]),
            Mood::Surprised => shapes.extend([
                round(-32.0, -10.0, 17.0, 21.0, &color(0xFF_FFFF)),
                round(28.0, -10.0, 17.0, 21.0, &color(0xFF_FFFF)),
                round(-30.0, -8.0, 7.0, 9.0, ink),
                round(26.0, -8.0, 7.0, 9.0, ink),
                round(-2.0, 42.0, 14.0, 19.0, ink),
                line("M -50 -46 Q -36 -56 -22 -48", ink, 5.0),
                line("M 18 -48 Q 32 -56 46 -46", ink, 5.0),
            ]),
            Mood::Sad => shapes.extend([
                round(-32.0, -2.0, 10.0, 13.0, ink),
                round(28.0, -2.0, 10.0, 13.0, ink),
                round(-29.0, -7.0, 3.5, 4.5, &color(0xFF_FFFF)),
                round(31.0, -7.0, 3.5, 4.5, &color(0xFF_FFFF)),
                line("M -52 -22 L -28 -32", ink, 5.0),
                line("M 24 -32 L 48 -22", ink, 5.0),
                line("M -20 48 Q -2 30 16 48", ink, 6.0),
            ]),
            // Holding on with its teeth.
            Mood::Trying => shapes.extend([
                line("M -48 -16 L -24 -4 L -48 8", ink, 6.0),
                line("M 44 -16 L 20 -4 L 44 8", ink, 6.0),
                Shape::fill(Path::rounded_rect(-28.0, 24.0, 52.0, 24.0, 11.0), ink.clone()),
                Shape::fill(Path::rect(-21.0, 29.0, 38.0, 13.0), color(0xFF_FFFF)),
            ]),
            Mood::Happy | Mood::Awake => shapes.extend([
                line("M -46 0 Q -32 -18 -18 0", ink, 6.0),
                line("M 14 0 Q 28 -18 42 0", ink, 6.0),
                p("M -26 24 C -16 30 12 30 22 24 C 20 50 8 58 -2 58 C -12 58 -24 50 -26 24 Z", ink),
                p("M -14 48 C -6 40 4 40 10 48 C 6 56 -8 56 -14 48 Z", &color(0xE8_6A5E)),
            ]),
        }
        m.still(face, (0, LEN), shapes);
    })
}

/// The bottom of the nightcap is at 0, 0.
fn nightcap(m: &mut Making, inks: &Inks) -> Id {
    m.build("Nightcap", |m| {
        let layer = m.layer("Cap");
        let stripe = color(0xF4_C95D);
        m.still(layer, (0, 1), vec![
            p("M -62 -14 C -54 -92 -4 -128 58 -104 C 98 -88 116 -60 116 -28 C 100 -54 82 -62 60 -54 C 66 -38 66 -24 62 -14 Z", &inks.cap),
            p("M -58 -44 C -50 -58 40 -72 62 -48 L 65 -30 C 40 -50 -40 -42 -62 -26 Z", &stripe),
            p("M -34 -88 C -10 -92 30 -94 44 -108 L 62 -102 C 44 -80 0 -76 -44 -72 Z", &stripe),
            round(116.0, -20.0, 18.0, 18.0, &inks.cream),
            Shape::fill(Path::rounded_rect(-72.0, -28.0, 144.0, 32.0, 16.0), inks.cream.clone()),
        ]);
    })
}

/// The bottom of the neck is at 0, 0.
fn fox_head(m: &mut Making, inks: &Inks, mood: Mood, name: &str) -> Id {
    m.build(name, |m| {
        let layer = m.layer("Head");
        let ink = &inks.ink;
        let up = if mood == Mood::Surprised { 12.0 } else { 0.0 };
        let ear = |x: f32, lean: f32| Shape::fill(polygon(&[(x - 30.0, -92.0), (x + lean, -158.0 - up), (x + 30.0, -92.0)]), inks.fox.clone());
        let inner = |x: f32, lean: f32| Shape::fill(polygon(&[(x - 14.0, -98.0), (x + lean * 0.9, -138.0 - up), (x + 14.0, -98.0)]), color(0x7A_2E1E));
        let head = |open: bool| {
            let mut s = vec![
                ear(-46.0, -14.0),
                ear(50.0, 14.0),
                inner(-46.0, -14.0),
                inner(50.0, 14.0),
                p("M -84 -52 C -86 -104 -46 -124 2 -124 C 50 -124 90 -104 88 -52 C 84 -20 44 8 4 12 C -40 8 -80 -20 -84 -52 Z", &inks.fox),
                p("M -84 -50 C -60 -58 -28 -46 4 -34 C 36 -46 66 -58 88 -50 C 84 -20 44 8 4 12 C -40 8 -80 -20 -84 -50 Z", &inks.cream),
                round(6.0, -20.0, 11.0, 8.0, ink),
            ];
            match mood {
                Mood::Asleep => s.extend([line("M -44 -58 Q -32 -46 -20 -58", ink, 5.5), line("M 30 -58 Q 42 -46 54 -58", ink, 5.5), line("M -2 -6 Q 6 0 14 -6", ink, 4.0)]),
                Mood::Surprised => s.extend([
                    round(-32.0, -62.0, 17.0, 20.0, &color(0xFF_FFFF)),
                    round(44.0, -62.0, 17.0, 20.0, &color(0xFF_FFFF)),
                    round(-28.0, -60.0, 6.5, 8.0, ink),
                    round(48.0, -60.0, 6.5, 8.0, ink),
                    round(6.0, -2.0, 7.0, 7.0, ink),
                ]),
                Mood::Trying => s.extend([line("M -46 -72 L -24 -60 L -46 -50", ink, 5.5), line("M 58 -72 L 36 -60 L 58 -50", ink, 5.5), line("M -10 -4 L -2 -9 L 6 -3 L 14 -9 L 22 -4", ink, 4.0)]),
                Mood::Happy => s.extend([
                    line("M -46 -56 Q -33 -72 -20 -56", ink, 5.5),
                    line("M 30 -56 Q 43 -72 56 -56", ink, 5.5),
                    p("M -12 -9 C -4 -5 16 -5 24 -9 C 22 8 -10 8 -12 -9 Z", ink),
                ]),
                Mood::Awake | Mood::Sad if open => {
                    s.extend([
                        round(-30.0, -60.0, 9.5, 12.5, ink),
                        round(46.0, -60.0, 9.5, 12.5, ink),
                        round(-26.0, -65.0, 3.5, 4.5, &color(0xFF_FFFF)),
                        round(50.0, -65.0, 3.5, 4.5, &color(0xFF_FFFF)),
                        line("M -4 -6 Q 6 2 16 -6", ink, 4.0),
                    ]);
                }
                Mood::Awake | Mood::Sad => s.extend([line("M -42 -58 L -18 -58", ink, 5.5), line("M 34 -58 L 58 -58", ink, 5.5), line("M -4 -6 Q 6 2 16 -6", ink, 4.0)]),
            }
            s
        };
        if mood == Mood::Awake {
            // Blinks now and then.
            for (from, to, open) in [(0, 20, true), (20, 23, false), (23, 60, true)] {
                m.still(layer, (from, to), head(open));
            }
        } else {
            m.still(layer, (0, 1), head(true));
        }
    })
}

/// Drawn a frame at a time, wagging from where it meets the body at 0, 0.
fn fox_tail(m: &mut Making, inks: &Inks) -> Id {
    m.build("Fox tail", |m| {
        let layer = m.layer("Tail");
        for n in 0..12 {
            let w = wave(n as f32 / 12.0) * 26.0;
            let tail = format!("M 20 0 C -40 26 -120 {} {} {} C {} {} -60 -56 20 -36 Z", 10.0 + w * 0.3, -132.0 + w * 0.2, -92.0 + w, -118.0, -48.0 + w * 0.6);
            let tip = format!("M {} {} C {} {} {} {} {} {} C {} {} {} {} {} {} Z",
                -118.0 + w * 0.1, -28.0 + w * 0.6, -128.0, -50.0 + w, -132.0, -72.0 + w, -132.0 + w * 0.2, -92.0 + w,
                -122.0, -72.0 + w * 0.9, -104.0, -56.0 + w * 0.7, -92.0, -47.0 + w * 0.5);
            m.still(layer, (n * 4, n * 4 + 4), vec![p(&tail, &inks.fox), p(&tip, &inks.cream)]);
        }
    })
}

// ----- the fishing rod ----------------------------------------------------------------------------

const PAW: Vec2 = Vec2 { x: 66.0, y: -66.0 };
const ROD: f32 = 270.0;

/// The end of the rod, seen from the fox, and what its middle bends around.
fn rod(frame: i64) -> (Vec2, Vec2) {
    let angle = along(&[(0, 30.0), (146, 30.0), (150, 48.0), (156, 24.0), (164, 33.0), (172, 30.0), (214, 30.0), (224, 128.0), (231, 14.0), (238, 34.0), (286, 34.0),
        (290, 44.0), (300, 34.0), (306, 50.0), (316, 38.0), (324, 62.0), (334, 70.0), (342, 84.0), (356, 48.0), (424, 46.0), (440, 92.0), (478, 92.0), (486, 40.0), (498, 58.0), (512, 44.0), (560, 38.0), (600, 28.0)], frame);
    let bend = along(&[(0, 8.0), (146, 8.0), (150, -10.0), (156, 14.0), (164, 8.0), (218, 10.0), (225, -34.0), (230, 60.0), (236, -14.0), (244, 8.0), (286, 14.0),
        (290, 96.0), (300, 50.0), (306, 118.0), (316, 70.0), (324, 140.0), (334, 150.0), (337, -50.0), (342, 26.0), (348, 0.0), (368, 10.0), (374, 40.0), (382, 16.0), (440, 0.0), (478, 0.0), (482, 70.0), (488, -36.0), (496, 18.0), (506, 6.0)], frame);
    let a = angle.to_radians();
    let (out, down) = (v(a.cos(), -a.sin()), v(a.sin(), a.cos()));
    // A bent rod doesn't reach as far.
    let reach = ROD - bend.abs() * 0.35;
    (PAW + out * reach + down * bend, PAW + out * (reach * 0.62))
}

// ----- the fox in its boat ------------------------------------------------------------------------

/// The fox sits at 0, 0. It lasts as long as the film does.
fn boat(m: &mut Making, inks: &Inks, cap: Id) -> Id {
    let tail = fox_tail(m, inks);
    let heads: Vec<(Mood, Id)> = [(Mood::Asleep, "Fox asleep"), (Mood::Awake, "Fox awake"), (Mood::Surprised, "Fox surprised"), (Mood::Trying, "Fox trying"), (Mood::Happy, "Fox happy")]
        .map(|(mood, name)| (mood, fox_head(m, inks, mood, name))).to_vec();
    let head = |mood: Mood| heads.iter().find(|h| h.0 == mood).unwrap().1;
    m.build("Fox and boat", |m| {
        let wood = color(0x5B_3423);
        let lights = m.layer("Lantern light");
        m.still(lights, (0, END), vec![round(-246.0, -76.0, 92.0, 92.0, &clear(0xFF_C25A, 40))]);
        let near = m.layer("Lantern light, closer");
        m.still(near, (0, END), vec![round(-246.0, -76.0, 52.0, 52.0, &clear(0xFF_C25A, 60))]);
        let lantern = m.layer("Lantern");
        m.still(lantern, (0, END), vec![
            line("M -206 0 L -206 -136 Q -208 -152 -226 -148 Q -246 -144 -246 -128 L -246 -108", &wood, 8.0),
            Shape::fill(Path::rounded_rect(-264.0, -104.0, 36.0, 52.0, 8.0), color(0xFF_D981)),
            Shape::fill(Path::rounded_rect(-268.0, -110.0, 44.0, 12.0, 5.0), wood.clone()),
            Shape::fill(Path::rounded_rect(-268.0, -56.0, 44.0, 10.0, 5.0), wood.clone()),
        ]);
        let tails = m.layer("Tail");
        let tail = m.put(tails, tail, (0, END));
        m.poses(tail, Vec2::ZERO, &[(0, v(-34.0, -6.0), (1.0, 1.0), 0.0, Ease::Even)]);

        let bodies = m.layer("Body");
        let scarf = color(0x2F_9C95);
        m.still(bodies, (0, END), vec![
            p("M -58 34 C -72 -40 -46 -112 2 -120 C 48 -112 66 -40 56 34 Z", &inks.fox),
            p("M -18 34 C -28 -30 -10 -88 18 -96 C 44 -80 48 -20 42 34 Z", &inks.cream),
            Shape::fill(Path::rounded_rect(-44.0, -122.0, 92.0, 28.0, 14.0), scarf.clone()),
            p("M -34 -104 L -62 -46 L -34 -50 L -16 -100 Z", &scarf),
        ]);

        // Nods along, and jumps when something happens.
        let neck = v(3.0, -114.0);
        let heads = m.layer("Head");
        let caps = m.layer("Nightcap");
        let nod = |frame: i64, dy: f32, squash: f32, turn: f32, ease: Ease| -> Pose { (frame, v(neck.x, neck.y + dy), (2.0 - squash, squash), turn, ease) };
        let acts: Vec<(Mood, i64, i64, Vec<Pose>)> = vec![
            (Mood::Asleep, 0, 148, (0..=6).map(|n| nod((n * 24).min(147), if n % 2 == 0 { 0.0 } else { 7.0 }, 1.0, 9.0 + if n % 2 == 0 { 0.0 } else { 4.0 }, Ease::Both)).collect()),
            (Mood::Surprised, 148, 222, vec![nod(148, 0.0, 0.8, 0.0, Ease::SlowDown), nod(152, -22.0, 1.16, -4.0, Ease::Both), nod(160, 0.0, 0.98, 6.0, Ease::Both), nod(CAPPED, 0.0, 1.0, 8.0, Ease::Even), nod(CAPPED + 2, 10.0, 0.86, 0.0, Ease::Both), nod(221, 0.0, 1.0, 0.0, Ease::Even)]),
            (Mood::Awake, 222, 288, vec![nod(222, 0.0, 1.0, -6.0, Ease::Both), nod(232, 0.0, 1.0, 10.0, Ease::Both), nod(260, 2.0, 1.0, 12.0, Ease::Both), nod(287, 0.0, 1.0, 10.0, Ease::Even)]),
            (Mood::Trying, 288, POP, vec![nod(288, 0.0, 1.0, -4.0, Ease::Both), nod(293, 6.0, 0.92, -12.0, Ease::Both), nod(302, 0.0, 1.0, -4.0, Ease::Both), nod(309, 8.0, 0.9, -16.0, Ease::Both), nod(318, 0.0, 1.0, -6.0, Ease::Both), nod(335, 12.0, 0.88, -22.0, Ease::Even)]),
            (Mood::Surprised, POP, 384, vec![nod(POP, 0.0, 1.1, -16.0, Ease::Both), nod(352, -4.0, 1.0, -14.0, Ease::Both), nod(SEATED, 0.0, 1.0, 8.0, Ease::Even), nod(SEATED + 3, 12.0, 0.84, 10.0, Ease::Both), nod(383, 0.0, 1.0, 8.0, Ease::Even)]),
            (Mood::Awake, 384, 414, vec![nod(384, 0.0, 1.0, 8.0, Ease::Both), nod(396, 0.0, 1.0, 13.0, Ease::Both), nod(406, 0.0, 1.0, -7.0, Ease::Both), nod(413, 4.0, 0.95, -9.0, Ease::Even)]),
            (Mood::Happy, 414, SWING, vec![nod(414, 4.0, 0.92, -4.0, Ease::SlowDown), nod(418, -14.0, 1.08, 2.0, Ease::Both), nod(424, 0.0, 1.0, 6.0, Ease::Both), nod(431, 0.0, 1.0, 4.0, Ease::Even)]),
            (Mood::Trying, SWING, LET_GO, (0..=6).map(|n| nod((SWING + n * 8).min(LET_GO - 1), 4.0, 0.96, if n % 2 == 0 { -9.0 } else { 9.0 }, Ease::Both)).collect()),
            (Mood::Happy, LET_GO, 604, vec![nod(LET_GO, 6.0, 0.9, 12.0, Ease::SlowDown), nod(488, -10.0, 1.08, -10.0, Ease::Both), nod(500, 0.0, 1.0, -14.0, Ease::Both), nod(528, 0.0, 1.0, -12.0, Ease::Both), nod(540, -8.0, 1.04, -16.0, Ease::Both), nod(552, 0.0, 1.0, -10.0, Ease::Both), nod(588, 0.0, 1.0, -10.0, Ease::Both), nod(603, 6.0, 1.0, 6.0, Ease::Even)]),
            (Mood::Asleep, 604, END, (0..=3).map(|n| nod((604 + n * 23).min(END - 1), if n % 2 == 0 { 0.0 } else { 7.0 }, 1.0, 8.0 + if n % 2 == 0 { 0.0 } else { 4.0 }, Ease::Both)).collect()),
        ];
        for (mood, from, to, poses) in acts {
            let item = m.put(heads, head(mood), (from, to));
            m.poses(item, Vec2::ZERO, &poses);
            let from = from.max(CAPPED);
            if from < to {
                let worn = m.put(caps, cap, (from, to));
                // Over its eyes at first. Then the fox pushes it back up.
                let frames = (from..to).step_by(3).chain([to - 1]);
                let on: Vec<Pose> = frames.map(|frame| {
                    let head = m.lies(item, frame);
                    let low = along(&[(CAPPED, 0.0), (CAPPED + 2, 46.0), (222, 46.0), (226, 0.0)], frame);
                    let turn = poses.iter().map(|p| (p.0, p.3)).collect::<Vec<_>>();
                    (frame, head.apply(v(0.0, -102.0 + low)), (0.92, 0.92), along(&turn, frame) - 4.0, Ease::Even)
                }).collect();
                let on: Vec<Pose> = on.iter().enumerate().filter(|(n, p)| *n == 0 || on[n - 1].0 != p.0).map(|(_, p)| *p).collect();
                m.poses(worn, Vec2::ZERO, &on);
            }
        }

        // The rod is drawn again whenever it moves.
        let rods = m.layer("Rod (frame by frame)");
        let mut frame = 0;
        while frame < END {
            let now = rod(frame);
            let next = (frame + 1..END).find(|n| (rod(*n).0 - now.0).length() > 1.5 || (rod(*n).1 - now.1).length() > 1.5).unwrap_or(END);
            let (tip, middle) = now;
            let mut stick = Path::new();
            let back = PAW - (middle - PAW).normalized() * 44.0;
            stick.move_to(back).line_to(PAW).quad_to(middle, tip);
            let mut arm = Path::new();
            let shoulder = v(20.0, -82.0);
            arm.move_to(shoulder).quad_to(v((shoulder.x + PAW.x) / 2.0 - 4.0, PAW.y + 34.0), PAW);
            m.still(rods, (frame, next), vec![Shape::line(stick, color(0xB9_7A45), 8.0), Shape::line(arm, inks.fox.clone(), 24.0), round(PAW.x, PAW.y, 14.0, 14.0, &color(0x7A_2E1E))]);
            frame = next;
        }

        let hull = m.layer("Hull");
        m.still(hull, (0, END), vec![
            p("M -232 -34 C -150 -10 250 -10 372 -56 C 352 34 292 84 214 90 L -122 90 C -192 84 -222 28 -232 -34 Z", &inks.boat),
            p("M -232 -34 C -150 -10 250 -10 372 -56 L 366 -32 C 250 12 -150 12 -227 -10 Z", &color(0xE9_C48A)),
            line("M -208 34 C -120 48 220 48 332 14", &wood, 4.0),
        ]);
    })
}

/// How the boat sits on the water: across, down and turned, from where it floats.
const RIDE: &[(i64, f32, f32, f32)] = &[
    (0, 0.0, 0.0, -1.5), (24, 0.0, 5.0, 1.5), (48, 0.0, 0.0, -1.5), (72, 0.0, 5.0, 1.5), (96, 0.0, 0.0, -1.5), (120, 0.0, 5.0, 1.5), (HIT, 0.0, 0.0, -1.0),
    // The wave gets there.
    (150, -14.0, -34.0, -15.0), (158, -22.0, 16.0, 11.0), (167, -20.0, -14.0, -7.0), (178, -16.0, 8.0, 5.0), (192, -10.0, 0.0, -2.0), (CAPPED, -4.0, 2.0, 1.0), (CAPPED + 3, -4.0, 9.0, 1.0),
    (224, 0.0, 2.0, -5.0), (232, 0.0, 6.0, 6.0), (244, 0.0, 0.0, -1.0), (264, 0.0, 4.0, 1.0), (286, 0.0, 0.0, 0.0),
    // Three pulls, each harder than the last.
    (293, 8.0, 16.0, 11.0), (302, 2.0, 4.0, 3.0), (309, 14.0, 22.0, 15.0), (318, 6.0, 8.0, 6.0), (334, 24.0, 30.0, 20.0),
    (340, -10.0, -20.0, -16.0), (350, -4.0, 6.0, 8.0), (360, 0.0, 0.0, -4.0), (SEATED, 0.0, 0.0, 0.0), (SEATED + 4, 0.0, 34.0, 8.0), (382, 0.0, 8.0, -4.0), (392, 0.0, 16.0, 2.0), (412, 0.0, 12.0, 0.0),
    (418, 0.0, 6.0, -2.0), (SWING, 0.0, 10.0, 1.0),
    (440, 4.0, 6.0, -5.0), (448, -4.0, 6.0, 5.0), (456, 6.0, 6.0, -6.0), (463, -6.0, 6.0, 6.0), (470, 8.0, 6.0, -7.0), (478, -6.0, 8.0, 5.0),
    (486, -20.0, -4.0, -11.0), (496, -10.0, 6.0, 7.0), (508, -4.0, 0.0, -4.0), (522, 0.0, 4.0, 2.0),
    (546, 0.0, 0.0, -1.5), (570, 0.0, 5.0, 1.5), (594, 0.0, 0.0, -1.5), (618, 0.0, 5.0, 1.5), (642, 0.0, 0.0, -1.5), (END - 1, 0.0, 5.0, 1.5),
];

// ----- the world ----------------------------------------------------------------------------------

fn hills(seed: u64, top: f32, rise: f32, trees: usize, paint: &Paint) -> Vec<Shape> {
    let mut chance = fastrand::Rng::with_seed(seed);
    let mut edge = Path::new();
    edge.move_to(v(-1000.0, 900.0)).line_to(v(-1000.0, top));
    let mut tops = Vec::new();
    let mut x = -1000.0;
    while x < 2900.0 {
        let wide = 420.0 + chance.f32() * 380.0;
        let high = top - rise * (0.4 + 0.6 * chance.f32());
        edge.cubic_to(v(x + wide * 0.3, high), v(x + wide * 0.7, high), v(x + wide, top));
        tops.push((x, wide, high));
        x += wide;
    }
    edge.line_to(v(x, 900.0)).close();
    let mut shapes = vec![Shape::fill(edge, paint.clone())];
    for _ in 0..trees {
        let (x, wide, high) = tops[chance.usize(0..tops.len())];
        let t = 0.15 + 0.7 * chance.f32();
        // On the curve at that point.
        let y = top + (high - top) * 3.0 * t * (1.0 - t);
        let at = x + wide * (3.0 * 0.3 * t * (1.0 - t).powi(2) + 3.0 * 0.7 * t * t * (1.0 - t) + t.powi(3));
        let tall = 60.0 + chance.f32() * 60.0;
        for k in 0..3 {
            let (low, half) = (y + 8.0 - tall * 0.28 * k as f32, tall * (0.26 - 0.05 * k as f32));
            shapes.push(Shape::fill(polygon(&[(at - half, low), (at, low - tall * 0.46), (at + half, low)]), paint.clone()));
        }
    }
    shapes
}

/// A star that shines brighter and dimmer.
fn star(m: &mut Making) -> Id {
    m.build("Star", |m| {
        let layer = m.layer("Star");
        let shape = m.still(layer, (0, 60), vec![p("M 0 -26 Q 3 -3 26 0 Q 3 3 0 26 Q -3 3 -26 0 Q -3 -3 0 -26 Z", &color(CREAM))]);
        let o = Vec2::ZERO;
        m.poses(shape, o, &[(0, o, (0.7, 0.7), 0.0, Ease::Both), (30, o, (1.0, 1.0), 0.0, Ease::Both), (59, o, (0.7, 0.7), 0.0, Ease::Both)]);
    })
}

fn zzz(m: &mut Making) -> Id {
    m.build("Zzz", |m| {
        for n in 0..3i64 {
            let layer = m.layer(&format!("z {}", n + 1));
            let from = n * 16;
            let z = m.still(layer, (from, from + 40), letters("z", 90.0, Vec2::ZERO, color(CREAM)));
            m.poses(z, Vec2::ZERO, &[(from, Vec2::ZERO, (0.4, 0.4), -12.0, Ease::SlowDown), (from + 39, v(70.0, -120.0), (1.0, 1.0), 14.0, Ease::Even)]);
            for edge in [Edge::Start, Edge::End] {
                m.run(Command::SetFade { item: z, edge, len: f(10) });
            }
        }
    })
}

fn fish(m: &mut Making) -> Id {
    m.build("Fish", |m| {
        let layer = m.layer("Fish");
        let (body, fin) = (color(0xF0_8A5D), color(0xF9_C06A));
        for n in 0..6 {
            let w = wave(n as f32 / 6.0) * 16.0;
            m.still(layer, (n * 2, n * 2 + 2), vec![
                p(&format!("M 44 0 L {} {} L {} {} Z", 92.0, -26.0 + w, 92.0, 26.0 + w), &fin),
                p("M -58 4 C -40 -34 20 -36 54 0 C 20 34 -40 34 -58 4 Z", &body),
                p("M -6 -26 L 22 -44 L 26 -20 Z", &fin),
                round(-34.0, -4.0, 8.0, 9.0, &color(0xFF_FFFF)),
                round(-36.0, -4.0, 4.0, 5.0, &color(INK)),
            ]);
        }
    })
}

/// Something heavy going through the top of the water.
fn splash(m: &mut Making, layer: Id, frame: i64, x: f32, power: f32, seed: u64) {
    let mut chance = fastrand::Rng::with_seed(seed);
    let (foam, spray) = (color(0xE6_F5FF), color(0x9C_CFF2));
    let mut drops: Vec<(Vec2, Vec2, f32)> = (0..26).map(|_| {
        let side = chance.f32() * 2.0 - 1.0;
        (v(x + side * 70.0, WATER), v(side * 15.0 * power, -(14.0 + chance.f32() * 24.0) * power), 5.0 + chance.f32() * 12.0)
    }).collect();
    for n in 0..30 {
        let mut shapes = Vec::new();
        // A crown of water that opens outward as it rises and falls.
        let up = (n as f32 / 15.0 * std::f32::consts::PI).sin();
        if n < 15 {
            for (k, high) in [90.0, 170.0, 235.0, 180.0, 100.0].into_iter().enumerate() {
                let side = k as f32 - 2.0;
                let base = x + side * (34.0 + n as f32 * 4.0);
                let tip = v(base + side * (14.0 + n as f32 * 3.0), WATER - high * up * power);
                let mut spike = Path::new();
                spike.move_to(v(base - 34.0, WATER + 14.0)).quad_to(v(base - 6.0, WATER - high * 0.4 * up * power), tip);
                spike.quad_to(v(base + 12.0, WATER - high * 0.35 * up * power), v(base + 34.0, WATER + 14.0)).close();
                shapes.push(Shape::fill(spike, if k % 2 == 0 { foam.clone() } else { spray.clone() }));
            }
        }
        for (at, speed, size) in &mut drops {
            *at = *at + *speed;
            speed.y += 1.9;
            if at.y < WATER {
                shapes.push(round(at.x, at.y, *size, *size * (1.0 + speed.y.abs() / 60.0), if *size > 11.0 { &foam } else { &spray }));
            }
        }
        // Rings going out along the top.
        let wide = 90.0 + n as f32 * 17.0 * power;
        let thin = (9.0 - n as f32 * 0.28).max(1.0);
        for side in [-1.0, 1.0] {
            shapes.push(round(x + side * wide, WATER - 2.0, 46.0, thin, &foam));
        }
        m.still(layer, (frame + n, frame + n + 1), shapes);
    }
}

fn world(m: &mut Making, inks: &Inks) -> Id {
    let cap = nightcap(m, inks);
    let boat = boat(m, inks, cap);
    let [asleep, surprised, sad, holding, happy] = [(Mood::Asleep, "Moon asleep"), (Mood::Surprised, "Moon surprised"), (Mood::Sad, "Moon sad"), (Mood::Trying, "Moon holding on"), (Mood::Happy, "Moon happy")].map(|(mood, name)| moon(m, inks, mood, name));
    let (star, zzz, fish) = (star(m), zzz(m), fish(m));
    let all = (0, END);
    let one = (1.0, 1.0);

    // Places for the stars, away from each other and from the moon.
    let mut chance = fastrand::Rng::with_seed(21);
    let mut places: Vec<Vec2> = Vec::new();
    while places.len() < 40 {
        let at = v(-700.0 + chance.f32() * 3300.0, -980.0 + chance.f32() * 1230.0);
        // Nor behind the lettering, which would look like dirt.
        let behind = |x: f32, y: f32, w: f32, h: f32| (at.x - x).abs() < w && (at.y - y).abs() < h;
        let lettering = behind(785.0, -385.0, 390.0, 190.0) || behind(218.0, -279.0, 540.0, 120.0);
        if !lettering && (at - HOME).length() > 320.0 && places.iter().all(|p| (*p - at).length() > 190.0) {
            places.push(at);
        }
    }
    let (early, late) = places.split_at(24);
    let stars = m.build("Stars", |m| {
        for (n, at) in early.iter().enumerate() {
            let layer = m.layer(&format!("Star {}", n + 1));
            let item = m.put(layer, star, all);
            let size = 0.45 + chance.f32() * 0.65;
            m.poses(item, Vec2::ZERO, &[(0, *at, (size, size), 0.0, Ease::Even)]);
            m.run(Command::ResizeItem { item, edge: Edge::End, by: f(0) });
        }
    });
    // The nearest to the moon come out first.
    let mut late = late.to_vec();
    late.sort_by(|a, b| (*a - HOME).length().total_cmp(&(*b - HOME).length()));
    let waking = m.build("Stars coming out", |m| {
        for (n, at) in late.iter().enumerate() {
            let from = n as i64 * 4;
            let layer = m.layer(&format!("Star {}", n + 1));
            let item = m.put(layer, star, (from, END - BACK));
            let size = 0.8 + chance.f32() * 0.7;
            m.poses(item, Vec2::ZERO, &[(from, *at, (0.05, 0.05), -120.0, Ease::SlowDown), (from + 6, *at, (size * 1.7, size * 1.7), 0.0, Ease::Both), (from + 12, *at, (size, size), 0.0, Ease::Even)]);
        }
    });
    let ripples = m.build("Ripples", |m| {
        const LONG: f32 = 260.0;
        let edge = |close: bool| {
            let mut e = Path::new();
            e.move_to(v(-1300.0, WATER));
            let mut x = -1300.0;
            while x < 3100.0 {
                e.quad_to(v(x + LONG * 0.25, WATER - 13.0), v(x + LONG * 0.5, WATER)).quad_to(v(x + LONG * 0.75, WATER + 13.0), v(x + LONG, WATER));
                x += LONG;
            }
            if close {
                e.line_to(v(x, 1900.0)).line_to(v(-1300.0, 1900.0)).close();
            }
            e
        };
        for (name, shape) in [("Water", Shape::fill(edge(true), clear(0x3E_86C9, 44))), ("Its edge", Shape::line(edge(false), color(0xB9_DFFA), 6.0))] {
            let layer = m.layer(name);
            let item = m.still(layer, (0, BAR), vec![shape]);
            // One frame short of a whole wave, so it starts again where it left off.
            let far = LONG * (BAR - 1) as f32 / BAR as f32;
            m.poses(item, Vec2::ZERO, &[(0, Vec2::ZERO, one, 0.0, Ease::Even), (BAR - 1, v(far, 0.0), one, 0.0, Ease::Even)]);
        }
    });
    let weeds = m.build("Weeds", |m| {
        let layer = m.layer("Weeds");
        for n in 0..12 {
            let mut shapes = Vec::new();
            let mut chance = fastrand::Rng::with_seed(8);
            for k in 0..34 {
                let x = -900.0 + k as f32 * 112.0 + chance.f32() * 60.0;
                let (tall, phase) = (90.0 + chance.f32() * 190.0, chance.f32());
                let lean = wave(n as f32 / 12.0 + phase) * 26.0;
                shapes.push(p(&format!("M {} 1290 C {} {} {} {} {} {} C {} {} {} {} {} 1290 Z", x - 13.0, x - 22.0, 1240.0 - tall * 0.3, x + lean * 0.4 - 6.0, 1240.0 - tall * 0.6, x + lean, 1240.0 - tall, x + lean * 0.6 + 14.0, 1240.0 - tall * 0.6, x + 20.0, 1240.0 - tall * 0.3, x + 13.0), &color(if k % 3 == 0 { 0x1F_5B66 } else { 0x17_4757 })));
            }
            m.still(layer, (n * 4, n * 4 + 4), shapes);
        }
    });

    m.build("World", |m| {
        let whole = |top: f32, bottom: f32| Path::rect(-1000.0, top, 3900.0, bottom - top);
        let sky = m.layer("Sky");
        let band = |top: f32, dip: f32, c: u32| {
            let mut b = Path::new();
            b.move_to(v(-1000.0, top)).quad_to(v(HOME.x, top + dip), v(2900.0, top - 40.0)).line_to(v(2900.0, 900.0)).line_to(v(-1000.0, 900.0)).close();
            Shape::fill(b, color(c))
        };
        m.still(sky, all, vec![Shape::fill(whole(-1300.0, 900.0), color(NIGHT)), band(-560.0, 220.0, 0x19_2150), band(-220.0, 180.0, 0x24_2C64), band(60.0, 140.0, 0x34_3879), band(270.0, 110.0, 0x4B_478D), band(430.0, 60.0, 0x68_599C)]);
        let star_layer = m.layer("Stars");
        m.put(star_layer, stars, all);
        let far = m.layer("Far hills");
        m.still(far, all, hills(4, 640.0, 260.0, 0, &color(0x2C_2F68)));
        let nearer = m.layer("Hills");
        m.still(nearer, all, hills(9, 720.0, 210.0, 46, &color(0x18_1C48)));
        let deep = m.layer("Under the water");
        let bed = p("M -1000 1900 L -1000 1270 C -400 1210 200 1300 900 1262 C 1500 1230 2200 1310 2900 1250 L 2900 1900 Z", &color(0x0C_1D40));
        m.still(deep, all, vec![Shape::fill(whole(WATER, 1900.0), color(0x1B_4A83)), Shape::fill(whole(860.0, 1900.0), color(0x17_3F75)), Shape::fill(whole(1040.0, 1900.0), color(0x13_3363)), bed]);
        let weed = m.layer("Weeds");
        m.put(weed, weeds, all);
        let swimming = m.layer("Fish");
        let fish = m.put(swimming, fish, (206, POP));
        m.poses(fish, Vec2::ZERO, &[(206, v(2300.0, 930.0), one, 0.0, Ease::SlowDown), (264, v(1590.0, 985.0), one, 6.0, Ease::Both), (290, v(1565.0, 975.0), one, 0.0, Ease::Jump), (291, v(1565.0, 975.0), (-1.0, 1.0), 0.0, Ease::SpeedUp), (POP - 1, v(2500.0, 860.0), (-1.0, 1.0), -8.0, Ease::Even)]);
        // Without a moon it's darker.
        let dark = m.layer("Darkness");
        let shade = m.still(dark, (HIT, 536), vec![Shape::fill(whole(-1300.0, 1900.0), clear(0x06_0820, 128))]);
        m.run(Command::SetFade { item: shade, edge: Edge::Start, len: f(16) });
        m.run(Command::SetFade { item: shade, edge: Edge::End, len: f(36) });
        let woken = m.layer("More stars");
        m.put(woken, waking, (BACK, END));

        let moons = m.layer("Moon");
        let boats = m.layer("Boat");
        let lines = m.layer("Fishing line (frame by frame)");
        let wet = m.layer("Splashes");
        let water = m.layer("Water in front");
        let caps = m.layer("Nightcap");
        let marks = m.layer("Zzz and !");
        let bubbles = m.layer("Bubbles");
        m.put(water, ripples, all);

        let boat = m.put(boats, boat, all);
        m.run(Command::SetLooping { item: boat, looping: false });
        let ride: Vec<Pose> = RIDE.iter().map(|(at, x, y, turn)| (*at, v(760.0 + x, WATER + y), one, *turn, Ease::Both)).collect();
        m.poses(boat, v(40.0, 34.0), &ride);
        let tip = |m: &Making, frame: i64| m.lies(boat, frame).apply(rod(frame).0);

        // ----- the moon
        let act = |m: &mut Making, scene: Id, from: i64, to: i64, poses: &[Pose]| {
            let item = m.put(moons, scene, (from, to));
            m.poses(item, Vec2::ZERO, poses);
            item
        };
        let up = |x: f32, y: f32| HOME + v(x, y);
        let sleeping = act(m, asleep, 0, 100, &[(0, up(0.0, 0.0), one, -5.0, Ease::Both), (24, up(0.0, 6.0), (1.03, 0.98), 4.0, Ease::Both), (48, up(0.0, 0.0), one, -5.0, Ease::Both), (72, up(0.0, 6.0), (1.03, 0.98), 5.0, Ease::Both), (88, up(6.0, 2.0), one, 12.0, Ease::Both), (99, up(16.0, 14.0), one, 20.0, Ease::Even)]);
        let slipping = act(m, surprised, 100, 166, &[
            (100, up(16.0, 14.0), (1.12, 0.88), 20.0, Ease::SlowDown), (104, up(10.0, 0.0), (0.92, 1.1), 10.0, Ease::Both), (109, up(6.0, 4.0), one, -8.0, Ease::Both), (114, up(0.0, 0.0), one, 7.0, Ease::Both),
            (SLIP, up(-6.0, -26.0), (0.95, 1.06), -3.0, Ease::SpeedUp), (HIT, v(1360.0, WATER), (0.86, 1.18), -10.0, Ease::Even),
            (HIT + 2, v(1358.0, WATER + 90.0), (1.16, 0.86), -14.0, Ease::SlowDown), (165, v(1344.0, 950.0), one, -26.0, Ease::Even)]);
        act(m, sad, 166, BITE, &[(166, v(1344.0, 952.0), one, -26.0, Ease::Both), (188, v(1366.0, 1050.0), one, 16.0, Ease::Both), (208, SUNK, one, -6.0, Ease::Even), (211, SUNK + v(0.0, 5.0), (1.05, 0.95), -4.0, Ease::Both), (216, SUNK, one, 0.0, Ease::Both), (240, SUNK, one, 5.0, Ease::Both), (260, SUNK, one, -8.0, Ease::Both), (BITE - 1, SUNK, one, -4.0, Ease::Even)]);
        let caught = act(m, holding, BITE, POP, &[
            (BITE, SUNK, (1.15, 0.86), -4.0, Ease::SlowDown), (BITE + 5, SUNK, one, 0.0, Ease::Even), (287, SUNK, one, 0.0, Ease::SlowDown),
            (294, v(1310.0, 1030.0), (0.94, 1.08), -10.0, Ease::Both), (302, v(1316.0, 1064.0), one, -4.0, Ease::SlowDown),
            (310, v(1270.0, 930.0), (0.93, 1.1), -14.0, Ease::Both), (318, v(1276.0, 966.0), one, -6.0, Ease::Both), (POP - 1, v(1200.0, 730.0), (0.88, 1.16), -12.0, Ease::Even)]);
        // Up out of the water and down into the boat.
        let seat = |m: &Making, frame: i64| m.lies(boat, frame).apply(v(176.0, -92.0));
        let landing = seat(m, SEATED);
        let from = v(1200.0, 700.0);
        let flight: Vec<Pose> = (0..=8).map(|n| {
            let t = n as f32 / 8.0;
            let at = from.lerp(landing, t) - v(0.0, 4.0 * 330.0 * t * (1.0 - t));
            (POP + (n * (SEATED - POP) / 8).min(SEATED - POP - 1), at, (1.0, 1.0 + 0.1 * (1.0 - 2.0 * t).abs()), -12.0 + 372.0 * t, Ease::Even)
        }).collect();
        let flying = act(m, surprised, POP, SEATED, &flight);
        let sits: Vec<Pose> = (SEATED..SWING).step_by(2).chain([SWING - 1]).map(|frame| {
            let squash = along(&[(SEATED, 1.0), (SEATED + 3, 0.76), (SEATED + 8, 1.08), (SEATED + 13, 1.0), (414, 1.0), (418, 1.08), (424, 1.0)], frame);
            let at = seat(m, frame) + v(0.0, (1.0 - squash) * 105.0);
            (frame, at, (2.0 - squash, squash), along(&[(SEATED, 0.0), (384, 0.0), (396, -10.0), (412, -8.0), (424, 0.0)], frame), Ease::Even)
        }).collect();
        let sitting = act(m, happy, SEATED, SWING, &sits);
        // Around and around over the fox's head, faster and faster.
        let around = |m: &Making, frame: i64| {
            let t = (frame - SWING) as f32 / (LET_GO - SWING) as f32;
            let a = (0.12 + 3.0 * t * t) * std::f32::consts::TAU;
            let middle = tip(m, frame) + v(0.0, 24.0);
            let wide = along(&[(SWING, 190.0), (LET_GO, 380.0)], frame);
            let on = v(middle.x + wide * a.cos(), middle.y + wide * 0.26 * a.sin());
            let join = along(&[(SWING, 0.0), (SWING + 9, 1.0)], frame);
            (seat(m, frame).lerp(on, join), 1.0 + 0.16 * a.sin() * join)
        };
        let swings: Vec<Pose> = (SWING..LET_GO).step_by(2).chain([LET_GO - 1]).map(|frame| {
            let (at, size) = around(m, frame);
            (frame, at, (size, size), along(&[(SWING, 0.0), (LET_GO, 40.0)], frame), Ease::Even)
        }).collect();
        let swinging = act(m, surprised, SWING, LET_GO, &swings);
        let thrown = m.lies(swinging, LET_GO - 1).apply(Vec2::ZERO);
        let away: Vec<Pose> = (0..=8).map(|n| {
            let t = n as f32 / 8.0;
            let u = 1.0 - (1.0 - t).powi(2);
            let at = thrown.lerp(up(0.0, -46.0), u) + v(260.0 * (t * std::f32::consts::PI).sin(), 0.0);
            let stretch = 0.2 * (1.0 - t);
            (LET_GO + (n * (BACK - LET_GO) / 8).min(BACK - LET_GO - 1), at, (1.0 - stretch * 0.6, 1.0 + stretch), 40.0 + 320.0 * t, Ease::Even)
        }).collect();
        act(m, surprised, LET_GO, BACK, &away);
        let mut home = vec![(BACK, up(0.0, -46.0), one, 0.0, Ease::SpeedUp), (BACK + 6, up(0.0, 22.0), (1.14, 0.88), 0.0, Ease::SlowDown), (BACK + 12, up(0.0, -14.0), (0.95, 1.05), 5.0, Ease::Both), (BACK + 18, up(0.0, 0.0), one, 0.0, Ease::Both)];
        home.extend((0..6).map(|n| (554 + n * 23, up(0.0, if n % 2 == 0 { 6.0 } else { 0.0 }), one, if n % 2 == 0 { 5.0 } else { -5.0 }, Ease::Both)));
        act(m, happy, BACK, END, &home);

        // ----- the nightcap, until the fox has it
        let brim = v(-14.0, -84.0);
        let mut falling: Vec<Pose> = (0..SLIP).step_by(3).chain([SLIP]).map(|frame| {
            let on = m.lies(if frame < 100 { sleeping } else { slipping }, frame);
            let turn = (on.apply(v(1.0, 0.0)) - on.apply(Vec2::ZERO)).y.asin().to_degrees();
            (frame, on.apply(brim), (1.1, 1.1), turn - 10.0, Ease::Even)
        }).collect();
        // It stays up for a moment before it notices. Then it floats down like a leaf.
        let left = falling[falling.len() - 1].1;
        falling.push((SLIP + 8, left + v(-6.0, -34.0), (1.05, 1.15), -4.0, Ease::Both));
        falling.push((SLIP + 14, left + v(-10.0, -20.0), (1.1, 1.1), 8.0, Ease::Both));
        let lands = m.lies(boat, CAPPED).apply(v(3.0 + 14.0, -114.0 - 102.0));
        for (frame, t, side, turn) in [(150, 0.2, -130.0, 24.0), (166, 0.42, 130.0, -26.0), (182, 0.62, -110.0, 24.0), (198, 0.83, 70.0, -18.0)] {
            falling.push((frame, left.lerp(lands, t) + v(side, 0.0), (1.0, 1.0), turn, Ease::Both));
        }
        falling.push((CAPPED - 1, lands + v(0.0, -12.0), (0.92, 0.92), 0.0, Ease::Even));
        let loose = m.put(caps, cap, (0, CAPPED));
        m.poses(loose, Vec2::ZERO, &falling);

        // ----- the line
        let holds = [(caught, BITE, POP), (flying, POP, SEATED), (sitting, SEATED, SWING), (swinging, SWING, LET_GO)];
        let (white, red) = (clear(0xFF_FFFF, 200), color(0xE4_4B3A));
        let bob = |at: Vec2| [round(at.x, at.y, 11.0, 11.0, &color(0xFF_FFFF)), p(&format!("M {} {} C {} {} {} {} {} {} Z", at.x - 11.0, at.y, at.x - 11.0, at.y - 15.0, at.x + 11.0, at.y - 15.0, at.x + 11.0, at.y), &red)];
        let slack = m.lies(swinging, LET_GO - 1).apply(v(-2.0, 34.0)) - tip(m, LET_GO - 1);
        for frame in 0..END {
            let tip = tip(m, frame);
            let mut shapes = Vec::new();
            let mut string = |to: Vec2, sag: f32| {
                let mut s = Path::new();
                let middle = tip.lerp(to, 0.5) + v(0.0, sag);
                s.move_to(tip).quad_to(middle, to);
                shapes.push(Shape::line(s, white.clone(), 3.0));
            };
            let floats = v(1330.0, WATER + 4.0 * wave(frame as f32 / 36.0));
            if let Some((moon, ..)) = holds.iter().find(|h| (h.1..h.2).contains(&frame)) {
                let mouth = m.lies(*moon, frame).apply(v(-2.0, 34.0));
                string(mouth, along(&[(BITE, 60.0), (287, 50.0), (291, 0.0), (POP + 4, 0.0), (350, 120.0), (SEATED, 90.0), (SWING, 70.0), (SWING + 8, 0.0)], frame));
            } else if (LET_GO..508).contains(&frame) {
                // It whips after the moon, then drops.
                let t = (frame - LET_GO) as f32 / 28.0;
                let end = tip + slack.lerp(v(120.0, -150.0), t) * (1.0 - t) + v(14.0 * t, 190.0 * t * t);
                string(end, 70.0 * wave(t * 1.5));
            } else {
                let near = v(tip.x + 14.0, WATER - 4.0);
                let bobber = match frame {
                    216..230 => tip + v(-46.0, 60.0).lerp(v(20.0, 70.0), (frame - 216) as f32 / 13.0),
                    230..240 => {
                        let t = (frame - 229) as f32 / 10.0;
                        let from = tip + v(20.0, 70.0);
                        from.lerp(floats, t) - v(0.0, 4.0 * 120.0 * t * (1.0 - t))
                    }
                    240..BITE => floats,
                    508..522 => near.lerp(tip + v(14.0, 190.0), 1.0 - (frame - 508) as f32 / 14.0),
                    _ => near,
                };
                string(bobber, if (216..240).contains(&frame) { 0.0 } else { 26.0 });
                shapes.extend(bob(bobber));
                if (240..BITE).contains(&frame) {
                    // The hook goes down to have a look.
                    let hook = v(1330.0 + 8.0 * wave(frame as f32 / 30.0), along(&[(240, WATER + 20.0), (BITE - 4, SUNK.y + 18.0)], frame));
                    let mut s = Path::new();
                    s.move_to(bobber).line_to(hook);
                    shapes.push(Shape::line(s, white.clone(), 3.0));
                    shapes.push(line(&format!("M {x} {} L {x} {} C {x} {} {} {} {} {}", hook.y - 6.0, hook.y + 14.0, hook.y + 34.0, hook.x - 24.0, hook.y + 34.0, hook.x - 24.0, hook.y + 14.0, x = hook.x), &color(0xDD_E6EE), 5.0));
                }
            }
            m.still(lines, (frame, frame + 1), shapes);
        }

        // ----- everything else
        splash(m, wet, HIT, 1360.0, 1.35, 1);
        splash(m, wet, 240, 1330.0, 0.3, 2);
        splash(m, wet, POP, 1200.0, 1.2, 3);
        splash(m, wet, SEATED + 2, 1020.0, 0.5, 4);

        let snore = m.put(marks, zzz, (0, 100));
        m.poses(snore, Vec2::ZERO, &[(0, HOME + v(150.0, -90.0), one, 0.0, Ease::Even)]);
        for (from, to, at, text) in [(150, 172, v(640.0, 350.0), "!"), (400, 414, v(612.0, 372.0), "?"), (414, 430, v(612.0, 372.0), "!")] {
            let mark = m.still(marks, (from, to), letters(text, 150.0, Vec2::ZERO, color(0xFF_D34D)));
            m.poses(mark, Vec2::ZERO, &[(from, at + v(0.0, 50.0), (0.2, 0.2), -20.0, Ease::SlowDown), (from + 4, at, (1.25, 1.25), 8.0, Ease::Both), (from + 8, at, one, 0.0, Ease::Even)]);
            m.run(Command::SetFade { item: mark, edge: Edge::End, len: f(4) });
        }
        let dozing = m.put(marks, zzz, (608, END));
        m.poses(dozing, Vec2::ZERO, &[(608, v(850.0, 420.0), (0.8, 0.8), 0.0, Ease::Even)]);

        // Bubbles from the moon while it's under.
        let mut chance = fastrand::Rng::with_seed(17);
        let mut rising: Vec<(Vec2, f32, f32)> = Vec::new();
        for n in 0..(POP - HIT) / 2 {
            let frame = HIT + 2 + n * 2;
            let near = if frame < 168 { v(1355.0, 860.0) } else if frame < 290 { SUNK } else { v(1270.0, 960.0) };
            if n < 16 || n % 4 == 0 || (frame > 288 && n % 2 == 0) {
                rising.push((near + v(chance.f32() * 160.0 - 80.0, -40.0 + chance.f32() * 60.0), 5.0 + chance.f32() * 11.0, chance.f32()));
            }
            for (at, size, phase) in &mut rising {
                at.y -= 9.0 + *size * 0.4;
                at.x += 4.0 * wave(n as f32 / 9.0 + *phase);
            }
            rising.retain(|b| b.0.y > WATER + 20.0);
            let shapes: Vec<Shape> = rising.iter().map(|(at, size, _)| Shape::line(Path::ellipse(at.x, at.y, *size, *size), color(0xBF_E4FA), 3.5)).collect();
            if !shapes.is_empty() {
                m.still(bubbles, (frame, frame + 2), shapes);
            }
        }
    })
}

// ----- the film -----------------------------------------------------------------------------------

/// Where the camera looks at a frame, and how closely.
type Look = (i64, (f32, f32), f32, f32, Ease);

pub fn film(sounds: &File) -> Project {
    let mut m = Making::new("Camera", NIGHT);
    let inks = Inks {
        fox: m.swatch("Fox", 0xE8_7431),
        moon: m.swatch("Moon", 0xFF_EDB0),
        cap: m.swatch("Nightcap", 0x4F_6BD8),
        boat: m.swatch("Boat", 0x9C_5A3C),
        cream: m.swatch("Cream", CREAM),
        ink: m.swatch("Ink", INK),
    };
    let world = world(&mut m, &inks);
    let camera = m.first();

    // The whole film is one instance of the world, split where the camera cuts.
    let shots: &[&[Look]] = &[
        &[
            (0, (960.0, 60.0), 0.62, 0.0, Ease::Both), (92, (1290.0, -330.0), 1.05, 0.0, Ease::Even), (SLIP, (1296.0, -345.0), 1.08, 0.0, Ease::SpeedUp),
            (HIT, (1220.0, 560.0), 0.95, 0.0, Ease::Even), (HIT + 2, (1220.0, 600.0), 0.95, 1.4, Ease::Even), (HIT + 4, (1212.0, 566.0), 0.95, -1.1, Ease::Even), (HIT + 6, (1220.0, 588.0), 0.95, 0.7, Ease::Even), (HIT + 9, (1215.0, 580.0), 0.95, 0.0, Ease::Both),
            (191, (1190.0, 850.0), 0.9, 0.0, Ease::Even),
        ],
        &[(192, (800.0, 505.0), 1.7, 0.0, Ease::Even), (239, (815.0, 500.0), 1.78, 0.0, Ease::Even)],
        &[(240, (1070.0, 870.0), 0.86, 0.0, Ease::Both), (286, (1070.0, 890.0), 0.94, 0.0, Ease::Both), (334, (1050.0, 850.0), 0.98, 0.0, Ease::SlowDown), (350, (980.0, 470.0), 0.98, 0.0, Ease::Both), (383, (930.0, 520.0), 1.05, 0.0, Ease::Even)],
        &[(384, (850.0, 520.0), 1.5, 0.0, Ease::Even), (SWING - 1, (850.0, 510.0), 1.6, 0.0, Ease::Even)],
        &[(SWING, (830.0, 430.0), 1.0, 0.0, Ease::Both), (LET_GO, (850.0, 410.0), 0.94, 0.0, Ease::Both), (BACK, (1330.0, -330.0), 0.98, 0.0, Ease::Both), (566, (1310.0, -340.0), 1.04, 0.0, Ease::Both), (622, (960.0, 60.0), 0.62, 0.0, Ease::Both), (END - 1, (960.0, 50.0), 0.61, 0.0, Ease::Even)],
    ];
    let mut shot = m.put(camera, world, (0, END));
    m.run(Command::SetLooping { item: shot, looping: false });
    for (n, looks) in shots.iter().enumerate() {
        let rest = shots.get(n + 1).map(|next| m.run(Command::Split { items: vec![shot], at: f(next[0].0) })[0]);
        let poses: Vec<Pose> = looks.iter().map(|(frame, at, zoom, turn, ease)| {
            let moved = Place { at: v(960.0, 540.0), scale: v(*zoom, *zoom), turn: *turn, skew: 0.0 }.matrix(v(at.0, at.1)).apply(Vec2::ZERO);
            (*frame, moved, (*zoom, *zoom), *turn, *ease)
        }).collect();
        // Splitting gives back both halves, or only the new one.
        let this = m.0.project().main.layer(camera).unwrap().item_at(f(looks[0].0)).unwrap().id;
        m.poses(this, Vec2::ZERO, &poses);
        if rest.is_some() {
            shot = m.0.project().main.layer(camera).unwrap().item_at(f(shots[n + 1][0].0)).unwrap().id;
        }
    }

    let words = |text: &str, size: f32| Words { bold: true, paint: inks.cream.clone(), ..Words::new(text, size) };
    let titles = m.layer("Title");
    let name = m.title(titles, (16, 108), v(420.0, 390.0), words("the moon", 130.0));
    let slipped = m.layer("Title that slips");
    let slips = m.title(slipped, (28, 118), v(440.0, 560.0), words("slipped", 190.0));
    // Held by its left end, until it isn't.
    let corner = v(150.0, 560.0);
    let held = m.lies(slips, 28).inverse().unwrap().apply(corner);
    m.poses(slips, held, &[(28, corner, (1.0, 1.0), 0.0, Ease::Even), (84, corner, (1.0, 1.0), 0.0, Ease::Both), (91, corner, (1.0, 1.0), 24.0, Ease::Both), (96, corner, (1.0, 1.0), 14.0, Ease::Both), (101, corner, (1.0, 1.0), 20.0, Ease::SpeedUp), (117, corner + v(60.0, 1100.0), (1.0, 1.0), 64.0, Ease::Even)]);
    let night = m.title(titles, (596, END), v(500.0, 330.0), words("good night", 130.0));
    for (item, edge, len) in [(name, Edge::Start, 14), (name, Edge::End, 12), (slips, Edge::Start, 14), (night, Edge::Start, 20)] {
        m.run(Command::SetFade { item, edge, len: f(len) });
    }
    let black = m.layer("Fade to black");
    for (from, to, edge, len) in [(0, 14, Edge::End, 14), (END - 26, END, Edge::Start, 22)] {
        let item = m.still(black, (from, to), vec![Shape::fill(Path::rect(0.0, 0.0, 1920.0, 1080.0), color(0))]);
        m.run(Command::SetFade { item, edge, len: f(len) });
    }

    // Sounds go underneath, each kind on a layer of its own.
    let mut sound = |layer: &str, file: &str, at: &[(i64, f32)]| {
        let media = read(sounds, file);
        let layer = m.under(layer);
        for (frame, db) in at {
            let item = m.run(Command::PlaceMedia { media: vec![media.clone()], layer, at: f(*frame), skip: Tick::ZERO, onto: Onto::Overwrite })[0];
            if *db != 0.0 {
                m.run(Command::SetLevels { item, levels: vec![Level { at: Tick::ZERO, db: *db }] });
            }
        }
        layer
    };
    let music = sound("Waltz", "Waltz.wav", &[(0, 0.0)]);
    sound("Whistle", "Whistle down.wav", &[(SLIP, -13.0)]);
    sound("Whistle back up", "Whistle up.wav", &[(LET_GO, -13.0)]);
    let swings = sound("Swinging", "Whoosh.wav", &[(224, -8.0), (442, -14.0), (454, -11.0), (463, -8.0), (471, -5.0)]);
    let splashes = sound("Splashes", "Splash.wav", &[(HIT, -3.0), (240, -20.0), (POP, -5.0), (SEATED + 2, -12.0)]);
    m.effect(Target::Layer(music), What::Reverb, &[("strength", &[(0, 22.0)]), ("length", &[(0, 2.4)])]);
    for layer in [swings, splashes] {
        m.effect(Target::Layer(layer), What::Reverb, &[("strength", &[(0, 12.0)])]);
    }
    m.done()
}
