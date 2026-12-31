//! Flash's filters, as effects.

use crate::Notes;
use anicraft_doc::{Filter, FilterEntry, FilterSide, GradientStop, Rgba};
use engine::effects::{Dial, KnobKind};
use engine::{Effect, What};

/// What some filters do, in the same order. The ones that are turned off are left out.
pub fn effects(filters: &[FilterEntry], notes: &mut Notes) -> Vec<Effect> {
    filters.iter().filter(|f| f.enabled).map(|f| effect(&f.filter, notes)).collect()
}

/// Whether some effects can turn into others by changing their values over time.
pub fn go_on(from: &[Effect], to: &[Effect]) -> bool {
    let switches = |e: &Effect| e.what.about().knobs.iter().filter(|k| k.kind == KnobKind::Switch).map(|k| value(e, k.key)).collect::<Vec<_>>();
    from.len() == to.len() && from.iter().zip(to).all(|(a, b)| a.what == b.what && switches(a) == switches(b))
}

/// One of the values of an effect that doesn't change.
pub fn value(e: &Effect, key: &str) -> f32 {
    e.get(key, engine::Tick::ZERO)
}

fn effect(f: &Filter, notes: &mut Notes) -> Effect {
    let yes = |b: bool| f32::from(u8::from(b));
    match f {
        Filter::Blur { blur_x, blur_y, quality } => with(What::Blur, &blur(*blur_x, *blur_y, *quality)),
        Filter::AdjustColor { brightness, contrast, saturation, hue } => {
            with(What::Color, &[("brightness", *brightness), ("contrast", *contrast), ("saturation", *saturation), ("hue", *hue)])
        }
        Filter::DropShadow { blur_x, blur_y, strength, quality, angle, distance, color, inner, knockout, hide_object } => {
            let mut dials = shadow(*color, *strength, (*distance, *angle), &blur(*blur_x, *blur_y, *quality));
            // Without the artwork, only the part that's inside its shape is left.
            dials.push(("cut", yes(*knockout || (*inner && *hide_object))));
            if *inner {
                return with(What::InnerShade, &dials);
            }
            dials.push(("alone", yes(*hide_object)));
            with(What::Shadow, &dials)
        }
        Filter::Glow { blur_x, blur_y, strength, quality, color, inner, knockout } => {
            let mut dials = colored(["red", "green", "blue", "opacity"], *color);
            dials.extend(blur(*blur_x, *blur_y, *quality));
            dials.extend([("strength", strength * 100.0), ("inside", yes(*inner)), ("cut", yes(*knockout))]);
            with(What::ColoredGlow, &dials)
        }
        Filter::Bevel { blur_x, blur_y, strength, quality, angle, distance, shadow_color, highlight_color, side, knockout } => {
            bevel((*highlight_color, *shadow_color), *strength, (*distance, *angle), &blur(*blur_x, *blur_y, *quality), *side, *knockout)
        }
        Filter::GradientGlow { blur_x, blur_y, strength, quality, angle, distance, stops, side, knockout } => {
            notes.count(PLAIN);
            let color = end(stops.last());
            let mut dials = shadow(color, *strength, (*distance, *angle), &blur(*blur_x, *blur_y, *quality));
            dials.push(("cut", yes(*knockout)));
            with(if *side == FilterSide::Inner { What::InnerShade } else { What::Shadow }, &dials)
        }
        Filter::GradientBevel { blur_x, blur_y, strength, quality, angle, distance, stops, side, knockout } => {
            notes.count(PLAIN);
            bevel((end(stops.first()), end(stops.last())), *strength, (*distance, *angle), &blur(*blur_x, *blur_y, *quality), *side, *knockout)
        }
    }
}

pub const PLAIN: &str = "glows and bevels with gradients (now with plain colors)";

type Dials = Vec<(&'static str, f32)>;

fn end(stop: Option<&GradientStop>) -> Rgba {
    stop.map_or(Rgba::BLACK, |s| s.color)
}

/// Flash blurs by averaging a box, up to three times. This is as soft as what comes out of that. One
/// that isn't blurred at all doesn't say in which direction it isn't.
fn blur(x: f32, y: f32, quality: u8) -> Dials {
    let most = x.max(y);
    let mut dials = vec![("size", most * (f32::from(quality.clamp(1, 3)) / 3.0).sqrt())];
    if most > 0.0 {
        dials.extend([("wide", x / most * 100.0), ("tall", y / most * 100.0)]);
    }
    dials
}

fn colored(keys: [&'static str; 4], c: Rgba) -> Dials {
    keys.into_iter().zip([c.r * 255.0, c.g * 255.0, c.b * 255.0, c.a * 100.0]).collect()
}

fn shadow(color: Rgba, strength: f32, (distance, angle): (f32, f32), blur: &[(&'static str, f32)]) -> Dials {
    let mut dials = colored(["red", "green", "blue", "opacity"], color);
    dials.extend_from_slice(blur);
    dials.extend([("strength", strength * 100.0), ("distance", distance), ("angle", angle)]);
    dials
}

fn bevel((light, dark): (Rgba, Rgba), strength: f32, by: (f32, f32), blur: &[(&'static str, f32)], side: FilterSide, cut: bool) -> Effect {
    let mut dials = shadow(light, strength, by, blur);
    dials.extend(colored(["dark_red", "dark_green", "dark_blue", "dark_opacity"], dark));
    let yes = |b: bool| f32::from(u8::from(b));
    dials.extend([("inside", yes(side != FilterSide::Outer)), ("outside", yes(side != FilterSide::Inner)), ("cut", yes(cut))]);
    with(What::Bevel, &dials)
}

pub fn with(what: What, dials: &[(&str, f32)]) -> Effect {
    let mut e = Effect::new(what);
    e.dials = dials.iter().map(|(key, v)| ((*key).to_owned(), Dial::Still(*v))).collect();
    e
}
