//! Colors that run into each other across a fill or along a line.

use crate::project::Color;
use geom::{Affine, Rect, Vec2};
use serde::{Deserialize, Serialize};

/// The most colors one can have, which is what SWF allows.
pub const MOST: usize = 15;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gradient {
    /// Runs outwards from the middle, instead of from one side to the other.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub round: bool,
    /// Where it lies. A straight one runs from (-1, 0) to (1, 0) before this moves it, and a round
    /// one fills the circle around (0, 0) that's 1 in radius.
    ///
    /// On a shape that's a place in the drawing. In a color that hasn't been used yet, it's a place
    /// in the box from (-1, -1) to (1, 1), which [`Gradient::over`] lays over whatever it paints.
    pub place: Affine,
    /// In order.
    pub stops: Vec<Stop>,
    #[serde(default, skip_serializing_if = "Past::is_hold")]
    pub past: Past,
    /// How far a round one's first color is from the middle, as a part of the radius. It moves
    /// along the gradient's own x axis.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub focus: f32,
}

/// A color, and how far along it is, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    pub at: f32,
    pub color: Color,
}

/// What shows past the ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Past {
    /// The last color goes on.
    #[default]
    Hold,
    /// It starts over.
    Repeat,
    /// It goes back and forth.
    Mirror,
}

impl Past {
    pub const ALL: [Past; 3] = [Past::Hold, Past::Repeat, Past::Mirror];
    pub fn name(self) -> &'static str {
        match self {
            Past::Hold => "Keep the last color",
            Past::Repeat => "Start over",
            Past::Mirror => "Go back and forth",
        }
    }
    #[expect(clippy::trivially_copy_pass_by_ref, reason = "Serde passes a reference")]
    fn is_hold(&self) -> bool {
        *self == Past::Hold
    }
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "Serde passes a reference")]
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

/// How far the focus can go. On the edge itself there'd be nothing between it and the last color.
const FARTHEST_FOCUS: f32 = 0.98;

/// Lays the box from (-1, -1) to (1, 1) over an area.
fn onto(area: &Rect) -> Affine {
    let (c, w, h) = (area.center(), (area.width() / 2.0).max(0.5), (area.height() / 2.0).max(0.5));
    Affine { m: [w, 0.0, 0.0, h, c.x, c.y] }
}

/// The place of a gradient that runs from one point to another, or from the middle of a circle to
/// its edge.
fn between(middle: Vec2, end: Vec2) -> Affine {
    let x = end - middle;
    Affine { m: [x.x, x.y, -x.y, x.x, middle.x, middle.y] }
}

impl Gradient {
    /// From a color to white, or to black if it's already light.
    pub fn from_color(color: Color, round: bool) -> Gradient {
        let Color([r, g, b, _]) = color;
        let light = (u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b)) / 10 > 200;
        let other = if light { Color([0, 0, 0, 255]) } else { Color::WHITE };
        Gradient { round, place: Affine::IDENTITY, stops: vec![Stop { at: 0.0, color }, Stop { at: 1.0, color: other }], past: Past::Hold, focus: 0.0 }
    }

    /// With everything within what can be drawn and saved.
    pub fn tidy(mut self) -> Gradient {
        for s in &mut self.stops {
            s.at = if s.at.is_finite() { s.at.clamp(0.0, 1.0) } else { 0.0 };
        }
        self.stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        self.stops.truncate(MOST);
        if self.stops.is_empty() {
            self.stops.push(Stop { at: 0.0, color: Color([0, 0, 0, 255]) });
        }
        self.focus = if self.round && self.focus.is_finite() { self.focus.clamp(-FARTHEST_FOCUS, FARTHEST_FOCUS) } else { 0.0 };
        self
    }

    pub fn placed(&self, place: Affine) -> Gradient {
        Gradient { place, ..self.clone() }
    }
    /// Laid over what it paints.
    pub fn over(&self, area: &Rect) -> Gradient {
        self.placed(onto(area).mul(&self.place))
    }
    /// The opposite: taken off what it paints, to paint something else with.
    pub fn off(&self, area: &Rect) -> Gradient {
        self.placed(onto(area).inverse().unwrap_or(Affine::IDENTITY).mul(&self.place))
    }
    /// Laid along a line that's drawn: from one side to the other, or from the middle out.
    pub fn along(&self, from: Vec2, to: Vec2) -> Gradient {
        self.placed(between(if self.round { from } else { from.lerp(to, 0.5) }, to))
    }

    /// Whether there's any room between its ends. One that has been squashed flat only shows its
    /// last color.
    pub fn has_room(&self) -> bool {
        self.place.is_finite() && self.place.inverse().is_some() && self.stops.len() > 1
    }

    /// The color at a place along it, from 0 to 1.
    pub fn color_at(&self, t: f32) -> Color {
        let Some(last) = self.stops.last() else { return Color([0, 0, 0, 255]) };
        let next = self.stops.iter().position(|s| s.at > t);
        match next {
            None => last.color,
            Some(0) => self.stops[0].color,
            Some(n) => {
                let (a, b) = (&self.stops[n - 1], &self.stops[n]);
                let share = (t - a.at) / (b.at - a.at);
                Color(std::array::from_fn(|k| (f32::from(a.color.0[k]) + (f32::from(b.color.0[k]) - f32::from(a.color.0[k])) * share).round() as u8))
            }
        }
    }

    /// Its colors mixed into one, for the places that can only show that.
    pub fn average(&self) -> Color {
        let (mut sum, mut seen) = ([0.0_f32; 3], 0.0);
        let steps = 64;
        for n in 0..steps {
            let Color([r, g, b, a]) = self.color_at((n as f32 + 0.5) / steps as f32);
            // See-through colors hardly show.
            let a = f32::from(a) / 255.0;
            for (sum, v) in sum.iter_mut().zip([r, g, b]) {
                *sum += f32::from(v) * a;
            }
            seen += a;
        }
        if seen <= 0.0 {
            return Color([0; 4]);
        }
        let [r, g, b] = sum.map(|v| (v / seen).round() as u8);
        Color([r, g, b, (seen / steps as f32 * 255.0).round() as u8])
    }

    /// The places on it that can be dragged.
    pub fn grips(&self) -> Vec<(Grip, Vec2)> {
        let at = |x: f32, y: f32| self.place.apply(Vec2::new(x, y));
        if self.round {
            vec![(Grip::Middle, at(0.0, 0.0)), (Grip::End, at(1.0, 0.0)), (Grip::Side, at(0.0, 1.0))]
        } else {
            vec![(Grip::Middle, at(0.0, 0.0)), (Grip::Start, at(-1.0, 0.0)), (Grip::End, at(1.0, 0.0))]
        }
    }

    /// Dragged by one of those. `None` if that would leave nothing between its ends.
    pub fn pulled(&self, grip: Grip, to: Vec2) -> Option<Gradient> {
        let [a, b, c, d, x, y] = self.place.m;
        let (across, down, middle) = (Vec2::new(a, b), Vec2::new(c, d), Vec2::new(x, y));
        let place = match grip {
            Grip::Middle => Affine { m: [a, b, c, d, to.x, to.y] },
            Grip::Start => between(to.lerp(middle + across, 0.5), middle + across),
            Grip::End if !self.round => between((middle - across).lerp(to, 0.5), to),
            Grip::End => {
                // Turns and grows the whole of it.
                let new = to - middle;
                let size = across.dot(across).max(1e-9);
                let (cos, sin) = (across.dot(new) / size, across.cross(new) / size);
                let down = Vec2::new(down.x * cos - down.y * sin, down.x * sin + down.y * cos);
                Affine { m: [new.x, new.y, down.x, down.y, x, y] }
            }
            Grip::Side => {
                let share = (to - middle).dot(down) / down.dot(down).max(1e-9);
                Affine { m: [a, b, c * share, d * share, x, y] }
            }
        };
        let new = self.placed(place);
        new.has_room().then_some(new)
    }
}

/// A part of a gradient that can be dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Middle,
    Start,
    End,
    /// Makes a round one narrower or wider.
    Side,
}
