//! What reading brushes from every other app has in common.

use crate::light;
use engine::Grain;
use engine::settings::*;

/// Settings, kept within what they can be.
#[derive(Default)]
pub struct How(pub Values);

impl How {
    pub fn number(&mut self, key: &str, v: f64) {
        if let Some(Control::Number { min, max, .. }) = find(key).map(|s| &s.control)
            && v.is_finite()
        {
            self.0.insert(key.into(), Value::Number((v.round() as i64).clamp(*min, *max)));
        }
    }
    pub fn toggle(&mut self, key: &str, on: bool) {
        self.0.insert(key.into(), Value::Toggle(on));
    }
}

/// Counts the brushes that do things that aren't possible here, by what that is.
pub struct LeftOut<const N: usize>(pub [(&'static str, usize); N]);

impl<const N: usize> LeftOut<N> {
    pub fn new(what: [&'static str; N]) -> Self {
        LeftOut(what.map(|w| (w, 0)))
    }
    pub fn count(&mut self, does: [bool; N]) {
        self.0.iter_mut().zip(does).for_each(|((_, n), does)| *n += usize::from(does));
    }
    /// What to tell someone about them, and about the ones that couldn't be read at all.
    pub fn notes(self, lost: usize) -> Vec<String> {
        let some = |n: usize| if n == 1 { "1 brush".to_owned() } else { format!("{n} brushes") };
        let left_out = self.0.into_iter().filter(|(_, n)| *n > 0);
        let mut notes: Vec<String> =
            left_out.map(|(what, n)| format!("{} had {what}, which {} without here.", some(n), if n == 1 { "it paints" } else { "they paint" })).collect();
        if lost > 0 {
            notes.push(format!("{} couldn't be read.", some(lost)));
        }
        notes
    }
}

/// Dark parts of a picture paint and white ones don't. If parts of it are see-through, it's the rest
/// that paints.
pub fn dark_paints(bytes: &[u8]) -> Result<Option<Grain>, String> {
    let picture = image::load_from_memory(bytes).map_err(|why| why.to_string())?.into_rgba8();
    let see_through = picture.pixels().any(|p| p.0[3] < 250);
    let paint = picture.pixels().map(|p| {
        let [r, g, b, a] = p.0.map(|v| f32::from(v) / 255.0);
        if see_through { a } else { 1.0 - light([r, g, b]) }
    });
    Ok(Grain::new((picture.width() as usize, picture.height() as usize), paint.collect()))
}

/// Light parts of a picture paint and black ones don't. `change` can adjust how light each part is.
pub fn light_paints(bytes: &[u8], change: impl Fn(f32) -> f32) -> Option<Grain> {
    let picture = image::load_from_memory(bytes).ok()?.into_luma_alpha8();
    let paint = picture.pixels().map(|p| change(f32::from(p.0[0]) / 255.0) * f32::from(p.0[1]) / 255.0);
    Grain::new((picture.width() as usize, picture.height() as usize), paint.collect())
}
