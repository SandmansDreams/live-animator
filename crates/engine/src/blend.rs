//! Blend modes: how the colors of a layer mix with what's under it.

use serde::{Deserialize, Serialize};

/// How the finished picture of a layer goes on top of everything under it. Where there's nothing
/// under it, all of them look the same as `Normal`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    #[default]
    Normal,
    Darken,
    Multiply,
    ColorBurn,
    Lighten,
    Screen,
    ColorDodge,
    Add,
    Overlay,
    SoftLight,
    HardLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl Blend {
    /// In the order they're listed, with the ones that do much the same together.
    pub const ALL: &[&[Blend]] = &[
        &[Blend::Normal],
        &[Blend::Darken, Blend::Multiply, Blend::ColorBurn],
        &[Blend::Lighten, Blend::Screen, Blend::ColorDodge, Blend::Add],
        &[Blend::Overlay, Blend::SoftLight, Blend::HardLight],
        &[Blend::Difference, Blend::Exclusion],
        &[Blend::Hue, Blend::Saturation, Blend::Color, Blend::Luminosity],
    ];

    pub(crate) fn is_normal(&self) -> bool {
        *self == Blend::Normal
    }

    pub fn name(self) -> &'static str {
        match self {
            Blend::Normal => "Normal",
            Blend::Darken => "Darken",
            Blend::Multiply => "Multiply",
            Blend::ColorBurn => "Color Burn",
            Blend::Lighten => "Lighten",
            Blend::Screen => "Screen",
            Blend::ColorDodge => "Color Dodge",
            Blend::Add => "Add",
            Blend::Overlay => "Overlay",
            Blend::SoftLight => "Soft Light",
            Blend::HardLight => "Hard Light",
            Blend::Difference => "Difference",
            Blend::Exclusion => "Exclusion",
            Blend::Hue => "Hue",
            Blend::Saturation => "Saturation",
            Blend::Color => "Color",
            Blend::Luminosity => "Luminosity",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Blend::Normal => "Covers what's under it.",
            Blend::Darken => "Keeps whichever is darker.",
            Blend::Multiply => "Darkens, like ink on paper. Good for shadows. White disappears.",
            Blend::ColorBurn => "Darkens with more contrast.",
            Blend::Lighten => "Keeps whichever is lighter.",
            Blend::Screen => "Lightens, like two projectors on one wall. Good for glows. Black disappears.",
            Blend::ColorDodge => "Lightens with more contrast.",
            Blend::Add => "Adds the two up, for light and fire. Black disappears.",
            Blend::Overlay => "Makes dark parts darker and light parts lighter, going by what's under it.",
            Blend::SoftLight => "A gentle Overlay, going by this layer.",
            Blend::HardLight => "A strong Overlay, going by this layer.",
            Blend::Difference => "How far apart the two are. White inverts what's under it.",
            Blend::Exclusion => "A softer Difference.",
            Blend::Hue => "This layer's hue on what's under it.",
            Blend::Saturation => "This layer's strength of color on what's under it.",
            Blend::Color => "Colors what's under it, and keeps its light and dark.",
            Blend::Luminosity => "This layer's light and dark, in the colors under it.",
        }
    }
}
