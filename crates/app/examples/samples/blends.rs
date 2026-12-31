//! A street at night whose light and shadow are all blended layers, over a chip of every blend mode.

use super::*;

fn stop(at: f32, c: u32, alpha: u8) -> Stop {
    let Color([r, g, b, _]) = rgb(c);
    Stop { at, color: Color([r, g, b, alpha]) }
}
/// From one place to another.
fn fade(from: Vec2, to: Vec2, stops: Vec<Stop>) -> Paint {
    let (mid, half) = (from.lerp(to, 0.5), (to - from) * 0.5);
    Paint::Gradient(Gradient { round: false, place: geom::Affine { m: [half.x, half.y, -half.y, half.x, mid.x, mid.y] }, stops, past: Past::Hold, focus: 0.0 }.into())
}
fn glow(at: Vec2, (w, h): (f32, f32), c: u32, alpha: u8) -> Shape {
    let place = geom::Affine { m: [w, 0.0, 0.0, h, at.x, at.y] };
    let paint = Paint::Gradient(Gradient { round: true, place, stops: vec![stop(0.0, c, alpha), stop(0.45, c, alpha / 3), stop(1.0, c, 0)], past: Past::Hold, focus: 0.0 }.into());
    Shape::fill(Path::ellipse(at.x, at.y, w, h), paint)
}
fn rect(x: f32, y: f32, w: f32, h: f32, paint: Paint) -> Shape {
    Shape::fill(Path::rect(x, y, w, h), paint)
}

pub fn street() -> Project {
    const LEN: i64 = 144;
    const ROAD: f32 = 800.0;
    let mut m = Making::new("Street", 0x20_2A50);
    let street = m.first();
    let mut shapes = vec![rect(0.0, 0.0, 1920.0, ROAD, fade(v(0.0, 0.0), v(0.0, ROAD), vec![stop(0.0, 0x1C_2450, 255), stop(1.0, 0x6B_5A86, 255)]))];
    let houses = [(0.0, 340.0, 330.0, 0x7A_6A8C), (330.0, 210.0, 300.0, 0x8C_6F78), (630.0, 400.0, 390.0, 0x6C_7896), (1020.0, 160.0, 310.0, 0x86_748E), (1330.0, 330.0, 280.0, 0x90_7A6E), (1610.0, 240.0, 310.0, 0x70_7090)];
    for (n, (x, y, w, c)) in houses.into_iter().enumerate() {
        shapes.push(rect(x, y, w, ROAD - y, color(c)));
        for k in 0..12 {
            let (col, row) = ((k % 3) as f32, (k / 3) as f32);
            let at = y + 45.0 + row * 125.0;
            if at < ROAD - 130.0 {
                let lit = (k * 5 + n * 3) % 4 == 0;
                shapes.push(rect(x + w * (0.16 + 0.26 * col), at, w * 0.16, 74.0, color(if lit { 0xE8_C27A } else { 0x3A_3E5C })));
            }
        }
    }
    shapes.push(rect(0.0, ROAD, 1920.0, 1080.0 - ROAD, color(0x4C_4A5E)));
    shapes.push(rect(0.0, ROAD - 14.0, 1920.0, 26.0, color(0x8A_8698)));
    shapes.push(rect(706.0, 330.0, 14.0, ROAD - 330.0, color(0x25_2636)));
    shapes.push(rect(706.0, 326.0, 100.0, 12.0, color(0x25_2636)));
    shapes.push(rect(776.0, 336.0, 48.0, 18.0, color(0xFF_E9B0)));
    m.cel(street, 0, LEN, shapes);

    let shadows = m.layer("Shadows (Multiply)");
    let dark = |from: Vec2, to: Vec2| fade(from, to, vec![stop(0.0, 0x4A_4678, 255), stop(1.0, 0xFF_FFFF, 255)]);
    let mut shapes: Vec<Shape> = houses.iter().map(|(x, y, w, _)| rect(*x, *y, w * 0.6, ROAD - y, dark(v(*x, 0.0), v(x + w * 0.6, 0.0)))).collect();
    shapes.push(rect(0.0, ROAD + 12.0, 1920.0, 1068.0 - ROAD, dark(v(0.0, 1080.0), v(0.0, ROAD))));
    m.cel(shadows, 0, LEN, shapes);
    m.run(Command::SetBlend { layer: shadows, blend: Blend::Multiply });

    let cars = m.layer("Car");
    let mut body = vec![Shape::fill(Path::rounded_rect(-560.0, ROAD - 60.0, 380.0, 100.0, 34.0), color(0xB2_3A48))];
    body.push(Shape::fill(polygon(&[(-500.0, ROAD - 55.0), (-450.0, ROAD - 125.0), (-310.0, ROAD - 125.0), (-250.0, ROAD - 55.0)]), color(0x8E_2C3A)));
    body.push(Shape::fill(polygon(&[(-470.0, ROAD - 62.0), (-438.0, ROAD - 112.0), (-322.0, ROAD - 112.0), (-280.0, ROAD - 62.0)]), color(0x9F_C2DA)));
    for x in [-480.0, -260.0] {
        body.push(Shape::fill(Path::ellipse(x, ROAD + 40.0, 40.0, 40.0), color(0x1C_1A24)));
        body.push(Shape::fill(Path::ellipse(x, ROAD + 40.0, 17.0, 17.0), color(0xA8_A6B4)));
    }
    let car = m.cel(cars, 0, LEN, body);

    let lights = m.layer("Headlights (Screen)");
    let beam = Shape::fill(polygon(&[(-190.0, ROAD - 25.0), (420.0, ROAD - 130.0), (420.0, ROAD + 150.0), (-190.0, ROAD + 5.0)]), fade(v(-190.0, 0.0), v(420.0, 0.0), vec![stop(0.0, 0xFF_F2C4, 230), stop(1.0, 0xFF_F2C4, 0)]));
    let beam = m.cel(lights, 0, LEN, vec![beam]);
    // Shapes on one layer merge, so each light has its own.
    let bulbs = m.layer("Bulb (Screen)");
    let bulb = m.cel(bulbs, 0, LEN, vec![glow(v(-188.0, ROAD - 10.0), (70.0, 70.0), 0xFF_FFFF, 255)]);
    for layer in [lights, bulbs] {
        m.run(Command::SetBlend { layer, blend: Blend::Screen });
    }
    for item in [car, beam, bulb] {
        m.tween(item, &[(0, (300.0, 0.0), 1.0, 0.0, Ease::Even), (LEN - 1, (2300.0, 0.0), 1.0, 0.0, Ease::Even)]);
    }

    let lamp = m.layer("Street lamp (Add)");
    let cone = Shape::fill(polygon(&[(782.0, 352.0), (818.0, 352.0), (1040.0, ROAD + 60.0), (560.0, ROAD + 60.0)]), fade(v(800.0, 352.0), v(800.0, ROAD + 60.0), vec![stop(0.0, 0xFF_A040, 200), stop(1.0, 0xFF_A040, 40)]));
    m.cel(lamp, 0, LEN, vec![cone]);
    let halo = m.layer("Lamp glow (Add)");
    m.cel(halo, 0, LEN, vec![glow(v(800.0, 350.0), (210.0, 210.0), 0xFF_A850, 220), glow(v(800.0, ROAD + 60.0), (330.0, 60.0), 0xFF_A040, 130)]);
    let flicker = [(0, 100.0), (50, 100.0), (52, 30.0), (54, 95.0), (57, 20.0), (60, 100.0), (110, 100.0), (112, 45.0), (115, 100.0)];
    for layer in [lamp, halo] {
        m.run(Command::SetBlend { layer, blend: Blend::Add });
        m.effect(Target::Layer(layer), What::Opacity, &[("amount", &flicker)]);
    }

    // Each on a layer of its own, all in one scene.
    let mut chips = Vec::new();
    let names = m.layer("Names");
    let modes: Vec<Blend> = Blend::ALL.iter().flat_map(|a| *a).copied().collect();
    let x = |n: usize| 62.0 + n as f32 * 112.25;
    let text = modes.iter().enumerate().flat_map(|(n, b)| letters(b.name(), 17.0, v(x(n), 1050.0), color(0xFF_FFFF))).collect();
    let paper = modes.iter().enumerate().map(|(n, _)| rect(x(n) - 48.0, 930.0, 96.0, 96.0, fade(v(x(n) - 48.0, 0.0), v(x(n) + 48.0, 0.0), vec![stop(0.0, 0x10_2040, 255), stop(0.5, 0x3F_8FA8, 255), stop(1.0, 0xF4_F0D0, 255)]))).collect();
    chips.push(m.cel(names, 0, LEN, text));
    let under = m.layer("Paper");
    chips.push(m.cel(under, 0, LEN, paper));
    for (n, blend) in modes.iter().enumerate() {
        let layer = m.layer(blend.name());
        chips.push(m.cel(layer, 0, LEN, vec![Shape::fill(Path::ellipse(x(n), 978.0, 36.0, 36.0), color(0xE8_7030))]));
        m.run(Command::SetBlend { layer, blend: *blend });
    }
    let (_, chart) = m.scene(chips, "Every blend mode");
    // They've left their layers empty.
    let used: Vec<Id> = m.0.project().main.layers.iter().filter(|l| l.items.is_empty()).map(|l| l.id).collect();
    used.into_iter().for_each(|l| drop(m.run(Command::DeleteLayer(l))));
    let home = m.0.project().main.layers.iter().find(|l| l.items.iter().any(|i| i.id == chart)).unwrap().id;
    m.run(Command::RenameLayer { layer: home, name: "Every blend mode (a scene)".into() });

    let old = m.layer("Old photo (Color, click its eye)");
    m.cel(old, 0, LEN, vec![rect(0.0, 0.0, 1920.0, 1080.0, color(0xA8_7C48))]);
    m.run(Command::SetBlend { layer: old, blend: Blend::Color });
    m.run(Command::HideLayer { layer: old, hidden: true });
    m.done()
}
