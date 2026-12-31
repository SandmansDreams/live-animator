//! Changing colors all in the same way, as a tint does.

use crate::gradient::{Gradient, Stop};
use crate::project::Color;

/// What happens to the red, green and blue of every color. Colors go from 0 to 1 here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    /// What each is multiplied by.
    pub times: [f32; 3],
    /// What's added to each after that.
    pub plus: [f32; 3],
}

impl Tone {
    /// Leaves every color as it is.
    pub const SAME: Tone = Tone { times: [1.0; 3], plus: [0.0; 3] };

    /// Mixes a color in. With an `amount` of 1, nothing else is left.
    pub fn tint(color: [f32; 3], amount: f32) -> Tone {
        Tone { times: [1.0 - amount; 3], plus: color.map(|c| c * amount) }
    }

    /// The color and amount that would do this, if a tint can.
    pub fn as_tint(&self) -> Option<([f32; 3], f32)> {
        let [r, g, b] = self.times;
        let amount = 1.0 - r;
        if (r - g).abs() > 1e-3 || (r - b).abs() > 1e-3 || !(0.0..=1.0).contains(&amount) {
            return None;
        }
        if amount < 1e-3 {
            return self.plus.iter().all(|p| p.abs() < 1e-3).then_some(([0.0; 3], 0.0));
        }
        let color = self.plus.map(|p| p / amount);
        color.iter().all(|c| (-0.005..=1.005).contains(c)).then(|| (color.map(|c| c.clamp(0.0, 1.0)), amount))
    }

    /// This one, and then another.
    pub fn then(&self, after: &Tone) -> Tone {
        let each = |n: usize| (self.times[n] * after.times[n], self.plus[n] * after.times[n] + after.plus[n]);
        Tone { times: [0, 1, 2].map(|n| each(n).0), plus: [0, 1, 2].map(|n| each(n).1) }
    }

    pub fn on(&self, Color([r, g, b, a]): Color) -> Color {
        let part = |n: usize, v: u8| ((f32::from(v) / 255.0 * self.times[n] + self.plus[n]) * 255.0).round().clamp(0.0, 255.0) as u8;
        Color([part(0, r), part(1, g), part(2, b), a])
    }

    pub fn on_gradient(&self, g: &Gradient) -> Gradient {
        Gradient { stops: g.stops.iter().map(|s| Stop { color: self.on(s.color), ..*s }).collect(), ..g.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tint_mixes_a_color_in() {
        let half = Tone::tint([1.0, 0.0, 0.0], 0.5);
        assert_eq!(half.on(Color([0, 100, 200, 90])), Color([128, 50, 100, 90]));
        assert_eq!(Tone::tint([0.2, 0.4, 0.6], 1.0).on(Color([9, 9, 9, 255])), Color([51, 102, 153, 255]));
        let (color, amount) = Tone::tint([0.2, 0.4, 0.6], 0.3).as_tint().unwrap();
        assert!((amount - 0.3).abs() < 1e-5 && color.iter().zip([0.2, 0.4, 0.6]).all(|(a, b)| (a - b).abs() < 1e-5));
        assert_eq!(Tone::SAME.as_tint(), Some(([0.0; 3], 0.0)));
        assert_eq!(Tone { times: [1.0, 0.5, 1.0], plus: [0.0; 3] }.as_tint(), None);
        assert_eq!(Tone { times: [1.0; 3], plus: [0.2; 3] }.as_tint(), None);
    }

    #[test]
    fn one_after_another_is_the_same_as_both_at_once() {
        let (a, b) = (Tone::tint([0.9, 0.1, 0.4], 0.3), Tone { times: [0.5, 1.0, -1.0], plus: [0.1, 0.0, 1.0] });
        let c = Color([40, 120, 220, 255]);
        let (one, both) = (b.on(a.on(c)), a.then(&b).on(c));
        assert!(one.0.iter().zip(both.0).all(|(x, y)| x.abs_diff(y) <= 1), "{one:?} {both:?}");
    }
}
