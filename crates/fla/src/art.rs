//! Shapes, colors and text.

use crate::Notes;
use anicraft_doc as ani;
use engine::art::RULE;
use engine::title::{Align, Words};
use engine::{Color, Gradient, Paint, Past, Shape, Stop, Title, Tone};
use geom::{Affine, FillRule, Path, PathCmd, Rect, Vec2};
use std::collections::HashMap;
use std::sync::Arc;

/// The gradients that some lines are painted with, by where their paths are in memory.
pub type Lines<'a> = HashMap<*const anicraft_geom::Path, &'a ani::Paint>;

pub fn affine(m: &anicraft_geom::Affine) -> Affine {
    Affine { m: m.m }
}
pub fn vec(v: anicraft_geom::Vec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

pub fn path(p: &anicraft_geom::Path) -> Path {
    use anicraft_geom::PathCmd as From;
    let cmds = p.cmds.iter().map(|c| match *c {
        From::MoveTo(p) => PathCmd::MoveTo(vec(p)),
        From::LineTo(p) => PathCmd::LineTo(vec(p)),
        From::QuadTo(a, p) => PathCmd::QuadTo(vec(a), vec(p)),
        From::CubicTo(a, b, p) => PathCmd::CubicTo(vec(a), vec(b), vec(p)),
        From::Close => PathCmd::Close,
    });
    Path { cmds: cmds.collect() }
}

pub fn color(c: ani::Rgba) -> Color {
    let c = c.sanitized();
    Color([c.r, c.g, c.b, c.a].map(|v| (v * 255.0).round() as u8))
}

/// What a color change does, apart from making things see-through.
pub fn tone(t: &ani::ColorTransform) -> Tone {
    let t = t.sanitized();
    let three = |v: [f32; 4]| [v[0], v[1], v[2]];
    Tone { times: three(t.mul), plus: three(t.add) }
}

/// A gradient, unless it has nothing in it.
fn gradient(paint: &ani::Paint, tint: &ani::ColorTransform, at: &Affine) -> Option<Paint> {
    let (round, stops, spread, focus) = match paint {
        ani::Paint::Linear { stops, spread, .. } => (false, stops, spread, 0.0),
        ani::Paint::Radial { stops, spread, focal, .. } => (true, stops, spread, *focal),
        ani::Paint::Solid(_) | ani::Paint::Bitmap { .. } => return None,
    };
    let place = at.mul(&affine(&paint.frame(None)?));
    let past = match spread {
        ani::Spread::Pad => Past::Hold,
        ani::Spread::Repeat => Past::Repeat,
        ani::Spread::Reflect => Past::Mirror,
    };
    let stops = stops.iter().map(|s| Stop { at: s.offset, color: color(tint.apply(s.color)) }).collect();
    Some(Paint::Gradient(Arc::new(Gradient { round, place, stops, past, focus }.tidy())))
}

fn average_of_picture(doc: &ani::Document, id: ani::BitmapId) -> ani::Rgba {
    let Some(p) = doc.bitmap(id).and_then(ani::Bitmap::pixels) else { return ani::Rgba::new(0.5, 0.5, 0.5, 1.0) };
    let (mut sum, mut n) = ([0.0f64; 4], 0.0f64);
    let every = (p.rgba.len() / 4 / 10_000).max(1);
    for c in p.rgba.as_chunks::<4>().0.iter().step_by(every) {
        let a = f64::from(c[3]) / 255.0;
        for (sum, v) in sum.iter_mut().zip([f64::from(c[0]) * a, f64::from(c[1]) * a, f64::from(c[2]) * a, a]) {
            *sum += v;
        }
        n += 1.0;
    }
    let a = sum[3].max(1e-9);
    ani::Rgba::new((sum[0] / a / 255.0) as f32, (sum[1] / a / 255.0) as f32, (sum[2] / a / 255.0) as f32, (sum[3] / n.max(1.0)) as f32)
}

/// Adds what an element draws, in the layer's own space.
pub fn shapes(doc: &ani::Document, lines: &Lines, el: &ani::Element, notes: &mut Notes, out: &mut Vec<Shape>) {
    let ani::ElementKind::Shape(s) = &el.kind else { return };
    let (at, tint) = (affine(&el.transform), el.color.transform());
    let whole = path(&s.path);
    if whole.is_empty() || !at.is_finite() {
        return;
    }
    if let Some(fill) = &s.fill {
        let flat = match fill {
            ani::Paint::Solid(c) => *c,
            ani::Paint::Linear { stops, .. } | ani::Paint::Radial { stops, .. } => stops.first().map_or(ani::Rgba::new(0.0, 0.0, 0.0, 0.0), |s| s.color),
            ani::Paint::Bitmap { bitmap, .. } => {
                notes.count("shapes filled with a picture (now one color)");
                average_of_picture(doc, *bitmap)
            }
        };
        let ours = if s.fill_rule == anicraft_geom::FillRule::EvenOdd { FillRule::EvenOdd } else { FillRule::NonZero };
        let pieces = whole.cmds.iter().filter(|c| matches!(c, PathCmd::MoveTo(_))).count();
        // The two ways of filling only differ where an outline crosses itself or another.
        let filled = if ours == RULE || pieces < 2 { whole.clone() } else { geom::planar::union(&[(&whole, ours)]).unwrap_or_else(|| whole.clone()) };
        if let ani::Paint::Linear { linear_rgb: true, .. } | ani::Paint::Radial { linear_rgb: true, .. } = fill {
            notes.count("gradients mixed as light (now mixed as colors)");
        }
        let paint = gradient(fill, &tint, &at).unwrap_or_else(|| Paint::Color(color(tint.apply(flat))));
        out.push(Shape::fill(filled.transformed(&at), paint));
    }
    if let Some(line) = &s.stroke
        && line.width > 0.0
    {
        if line.style.dash.is_some() {
            notes.count("dashed or dotted lines (now solid)");
        }
        let width = line.width * at.mean_scale();
        let paint = lines.get(&Arc::as_ptr(&s.path)).and_then(|p| gradient(p, &tint, &at)).unwrap_or_else(|| Paint::Color(color(tint.apply(line.color))));
        out.push(Shape::line(whole.transformed(&at), paint, width.max(0.05)));
    }
}

/// Text as a title, and how to place it so the letters are where they were. `None` if the title
/// would come out a different size: it wraps, or is spaced in a way that titles can't be.
pub fn title(t: &ani::TextBlock) -> Option<(Title, Affine)> {
    let plain = t.on_path.is_none() && t.runs.is_empty() && t.fills.len() < 2 && !t.underline;
    let was = path(&t.outline).bounds();
    if !plain || was.is_empty() {
        return None;
    }
    let mut words = Words::new(t.text.replace("\r\n", "\n").replace('\r', "\n").trim_end_matches('\n'), t.size);
    words.font.clone_from(&t.font);
    (words.bold, words.italic) = (t.bold, t.italic);
    words.paint = Paint::Color(color(t.color));
    words.align = match t.align {
        ani::TextAlign::Left => Align::Left,
        ani::TextAlign::Center => Align::Center,
        ani::TextAlign::Right => Align::Right,
    };
    let title = Title::new(&words, Vec2::ZERO);
    let now = title.bounds();
    let close = |a: f32, b: f32| (a - b).abs() <= (0.04 * a.max(b)).max(1.5);
    let moved = was.center() - now.center();
    (close(was.width(), now.width()) && close(was.height(), now.height())).then(|| (title, Affine::translate(moved.x, moved.y)))
}

/// Text as shapes, one for each color.
pub fn letters(t: &ani::TextBlock, el: &ani::Element) -> Vec<ani::Element> {
    let whole = &t.outline.cmds;
    let mut from = 0;
    let mut pieces: Vec<(ani::Rgba, &[anicraft_geom::PathCmd])> = Vec::new();
    for f in &t.fills {
        let to = (from + f.cmds as usize).min(whole.len());
        pieces.push((f.color, &whole[from..to]));
        from = to;
    }
    if from < whole.len() {
        pieces.push((t.color, &whole[from..]));
    }
    let shape = |(color, cmds): (ani::Rgba, &[anicraft_geom::PathCmd])| {
        let shape = ani::Shape::filled(anicraft_geom::Path { cmds: cmds.to_vec() }, ani::Paint::Solid(color));
        ani::Element { kind: ani::ElementKind::Shape(shape), ..el.clone() }
    };
    pieces.into_iter().filter(|(_, cmds)| !cmds.is_empty()).map(shape).collect()
}

/// Whether a shape is a whole picture and nothing else. If so, which one, and where its pixels go.
pub fn picture(doc: &ani::Document, s: &ani::Shape) -> Option<(ani::BitmapId, Affine)> {
    let (Some(ani::Paint::Bitmap { bitmap, matrix, .. }), None) = (&s.fill, &s.stroke) else { return None };
    let b = doc.bitmap(*bitmap)?;
    let m = affine(matrix);
    let area = Rect::new(0.0, 0.0, b.width as f32, b.height as f32);
    let corners = [area.min, Vec2::new(area.max.x, area.min.y), area.max, Vec2::new(area.min.x, area.max.y)].map(|c| m.apply(c));
    let (mut found, mut near) = ([false; 4], true);
    for c in &s.path.cmds {
        use anicraft_geom::PathCmd as C;
        let p = match c {
            C::MoveTo(p) | C::LineTo(p) => vec(*p),
            C::QuadTo(..) | C::CubicTo(..) => return None,
            C::Close => continue,
        };
        match corners.iter().position(|c| c.distance(p) < 1.0) {
            Some(n) => found[n] = true,
            None => near = false,
        }
    }
    (near && found == [true; 4]).then_some((*bitmap, m))
}
