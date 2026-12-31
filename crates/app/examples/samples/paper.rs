//! A windmill cut out of paper, for shadows, glows and bevels, pivots, and tying colors to a swatch.

use super::*;

const LEN: i64 = 144;

/// Turns an item around a place on it, given as turns in degrees at some frames.
fn swing(m: &mut Making, item: Id, around: Vec2, turns: &[(i64, f32, Ease)]) {
    m.run(Command::Tween(vec![item]));
    // Nothing has moved yet, so its own places are those on the stage.
    m.run(Command::SetPivot { item, pivot: around });
    for (frame, turn, ease) in turns {
        // The tween made the first and last ones itself.
        if !m.item(item).motion().unwrap().keys.iter().any(|k| k.at == f(*frame)) {
            m.run(Command::AddKey { item, frame: *frame });
        }
        m.run(Command::SetPlaces { places: vec![(item, Place { turn: *turn, ..Place::at(around) })], frame: *frame });
        m.run(Command::SetEase { item, frame: *frame, ease: *ease });
    }
}

/// Ground whose top runs through some places, smoothly.
fn hill(points: &[(f32, f32)], c: u32) -> Shape {
    let mut p = Path::new();
    p.move_to(v(points[0].0, points[0].1));
    for w in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        let mid = (x0 + x1) / 2.0;
        p.cubic_to(v(mid, y0), v(mid, y1), v(x1, y1));
    }
    p.line_to(v(2100.0, 1200.0));
    p.line_to(v(-180.0, 1200.0));
    p.close();
    Shape::fill(p, color(c))
}

pub fn windmill() -> Project {
    let mut m = Making::new("Sky", 0x1D_2B4F);
    let sky = m.first();
    m.cel(sky, 0, LEN, vec![Shape::fill(Path::rect(0.0, 0.0, 1920.0, 1080.0), color(0x24_3460))]);

    let moon = m.layer("Moon (Colored Glow)");
    m.cel(moon, 0, LEN, vec![Shape::fill(Path::ellipse(1500.0, 250.0, 110.0, 110.0), color(0xFF_EDB8))]);
    m.effect(Target::Layer(moon), What::ColoredGlow, &[("red", &[(0, 255.0)]), ("green", &[(0, 214.0)]), ("blue", &[(0, 120.0)]), ("size", &[(0, 45.0), (72, 110.0), (143, 45.0)]), ("strength", &[(0, 130.0)])]);

    let far = m.layer("Far hills (Drop Shadow)");
    m.cel(far, 0, LEN, vec![hill(&[(-180.0, 760.0), (260.0, 610.0), (760.0, 780.0), (1300.0, 640.0), (2100.0, 800.0)], 0x3F_5E86)]);
    let middle = m.layer("Middle hills (Drop Shadow)");
    m.cel(middle, 0, LEN, vec![hill(&[(-180.0, 900.0), (520.0, 730.0), (1150.0, 880.0), (1700.0, 760.0), (2100.0, 850.0)], 0x4F_8A78)]);

    // The sails are one drawing, and their middle isn't at the hub.
    let hub = v(620.0, 420.0);
    let tower = m.layer("Mill (Bevel)");
    m.cel(tower, 0, LEN, vec![
        Shape::fill(polygon(&[(540.0, 440.0), (700.0, 440.0), (760.0, 830.0), (480.0, 830.0)]), color(0xE9_D9BC)),
        Shape::fill(polygon(&[(520.0, 445.0), (620.0, 340.0), (720.0, 445.0)]), color(0xB4_4C43)),
    ]);
    m.effect(Target::Layer(tower), What::Bevel, &[("size", &[(0, 14.0)]), ("distance", &[(0, 8.0)])]);
    let holes = m.layer("Door and window (Inner Shade)");
    m.cel(holes, 0, LEN, vec![Shape::fill(Path::rounded_rect(575.0, 690.0, 90.0, 142.0, 40.0), color(0xF2_B65A)), Shape::fill(Path::ellipse(620.0, 560.0, 38.0, 38.0), color(0xF2_B65A))]);
    m.effect(Target::Layer(holes), What::InnerShade, &[("size", &[(0, 22.0)]), ("distance", &[(0, 10.0)])]);

    let sails = m.layer("Sails (their pivot is at the hub)");
    let mut blades = Vec::new();
    for n in 0..3 {
        let turn = geom::Affine::translate(hub.x, hub.y).mul(&geom::Affine::rotate((n as f32 * 120.0).to_radians()));
        blades.push(Shape::fill(Path::rect(-9.0, -290.0, 18.0, 290.0), color(0x6E_4A34)).transformed(&turn));
        blades.push(Shape::fill(polygon(&[(9.0, -280.0), (78.0, -262.0), (62.0, -70.0), (9.0, -56.0)]), color(0xF7_EEDC)).transformed(&turn));
    }
    blades.push(Shape::fill(Path::ellipse(hub.x, hub.y, 24.0, 24.0), color(0x6E_4A34)));
    let sail = m.cel(sails, 0, LEN, blades);
    swing(&mut m, sail, hub, &[(0, 0.0, Ease::Even), (LEN - 1, 360.0, Ease::Even)]);

    // Trees of exactly the same green on two layers, not tied to anything.
    let tree = |x: f32, y: f32, s: f32| {
        let part = |w: f32, top: f32, bottom: f32| Shape::fill(polygon(&[(x - w * s, y - bottom * s), (x, y - top * s), (x + w * s, y - bottom * s)]), color(0x2F_9E5B));
        [Shape::fill(Path::rect(x - 9.0 * s, y - 40.0 * s, 18.0 * s, 44.0 * s), color(0x6E_4A34)), part(62.0, 190.0, 34.0), part(48.0, 240.0, 110.0)]
    };
    let trees = m.layer("Trees");
    m.cel(trees, 0, LEN, [(930.0, 850.0, 0.9), (1050.0, 890.0, 1.1), (1660.0, 800.0, 0.8)].into_iter().flat_map(|(x, y, s)| tree(x, y, s)).collect());
    let near = m.layer("Near hill (Drop Shadow)");
    m.cel(near, 0, LEN, vec![hill(&[(-180.0, 880.0), (300.0, 960.0), (1000.0, 1000.0), (1500.0, 900.0), (2100.0, 940.0)], 0x79_B96B)]);
    let bushes = m.layer("More trees, the same green");
    m.cel(bushes, 0, LEN, [(170.0, 975.0, 1.3), (330.0, 1000.0, 1.0)].into_iter().flat_map(|(x, y, s)| tree(x, y, s)).collect());
    for (layer, size) in [(far, 26.0), (middle, 26.0), (sails, 14.0), (trees, 14.0), (near, 26.0), (bushes, 14.0)] {
        m.effect(Target::Layer(layer), What::Shadow, &[("size", &[(0, size)]), ("distance", &[(0, 14.0)]), ("opacity", &[(0, 55.0)])]);
    }

    let post = m.layer("Post");
    m.cel(post, 0, LEN, vec![Shape::fill(Path::rect(1250.0, 560.0, 26.0, 460.0), color(0x4A_3226)), Shape::fill(Path::rect(1250.0, 580.0, 330.0, 20.0), color(0x4A_3226))]);
    let signs = m.layer("Sign (it hangs from its pivot)");
    let nail = v(1430.0, 598.0);
    let mut board = vec![
        Shape::line(Path::line(nail, v(1330.0, 690.0)), color(0x2B_2622), 5.0),
        Shape::line(Path::line(nail, v(1530.0, 690.0)), color(0x2B_2622), 5.0),
        Shape::fill(Path::rounded_rect(1290.0, 686.0, 280.0, 120.0, 16.0), color(0xB9_7A48)),
    ];
    board.extend(letters("MILL", 74.0, v(1430.0, 746.0), color(0xFF_F4DC)));
    let sign = m.cel(signs, 0, LEN, board);
    let swings: Vec<(i64, f32, Ease)> = [0.0, 14.0, -12.0, 9.0, -6.0, 3.0, 0.0].iter().enumerate().map(|(n, t)| (n as i64 * 23, *t, Ease::Both)).collect();
    swing(&mut m, sign, nail, &swings);
    m.effect(Target::Layer(signs), What::Bevel, &[("size", &[(0, 8.0)]), ("distance", &[(0, 5.0)])]);
    m.effect(Target::Layer(signs), What::Shadow, &[("size", &[(0, 16.0)]), ("distance", &[(0, 16.0)]), ("opacity", &[(0, 60.0)])]);
    m.done()
}
