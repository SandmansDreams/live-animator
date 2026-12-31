//! Titles: text on the stage. The letters are worked out whenever the text changes and kept as an
//! ordinary drawing, so a project looks the same on a computer that doesn't have the font.

use crate::art::RULE;
use crate::project::{Color, Drawing, Paint, Shape, by_id};
use crate::scene::Motion;
use geom::{Affine, FillRule, Path, Rect, Vec2};
use parley::{FontContext, FontFamily, FontFamilyName, FontStyle, FontWeight, GenericFamily, LayoutContext, PositionedLayoutItem, StyleProperty};
use serde::{Deserialize, Serialize};
use skrifa::MetadataProvider;
use skrifa::instance::{NormalizedCoord, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Title {
    pub words: Words,
    pub motion: Motion,
    /// The letters, around a point on the first line: where it starts, its middle or its end.
    #[serde(with = "by_id")]
    pub(crate) drawing: Arc<Drawing>,
}

/// What a title says, and how it's written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Words {
    pub text: String,
    /// The name of a font family. Empty for the computer's usual one.
    #[serde(default)]
    pub font: String,
    /// In stage pixels.
    pub size: f32,
    pub paint: Paint,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub align: Align,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

impl Align {
    pub const ALL: [(Align, &'static str); 3] = [(Align::Left, "Left"), (Align::Center, "Center"), (Align::Right, "Right")];
}

impl Words {
    pub const SIZES: std::ops::RangeInclusive<f32> = 1.0..=2000.0;
    /// More than anyone needs on screen at once, and still quick to lay out.
    pub const LONGEST: usize = 5_000;

    pub fn new(text: impl Into<String>, size: f32) -> Words {
        Words { text: text.into(), font: String::new(), size, paint: Paint::Color(Color([0, 0, 0, 255])), bold: false, italic: false, align: Align::Center }
    }
    fn tidied(&self) -> Words {
        let size = if self.size.is_finite() { self.size.clamp(*Words::SIZES.start(), *Words::SIZES.end()) } else { 48.0 };
        Words { text: self.text.chars().take(Words::LONGEST).collect(), size, ..self.clone() }
    }
}

impl Title {
    /// With the middle of its text at `at`.
    pub fn new(words: &Words, at: Vec2) -> Title {
        let words = words.tidied();
        let drawing = Drawing::new(letters(&words));
        Title { motion: Motion::new(middle(&drawing, &words), at), words, drawing: Arc::new(drawing) }
    }

    pub fn drawing(&self) -> &Arc<Drawing> {
        &self.drawing
    }

    pub fn bounds(&self) -> Rect {
        self.drawing.bounds().fold(Rect::EMPTY, |a, b| a.union(&b))
    }

    /// Changes the text, keeping the side it's aligned to where it is.
    pub(crate) fn rewrite(&mut self, words: &Words) {
        let words = words.tidied();
        if words == self.words {
            return;
        }
        let drawing = Drawing::new(letters(&words));
        let pivot = middle(&drawing, &words);
        let moved = pivot - self.motion.pivot;
        for k in &mut self.motion.keys {
            k.place.at = k.place.at + k.place.matrix(Vec2::ZERO).apply_vector(moved);
        }
        self.motion.pivot = pivot;
        (self.words, self.drawing) = (words, Arc::new(drawing));
    }
}

fn middle(d: &Drawing, words: &Words) -> Vec2 {
    let area = d.bounds().fold(Rect::EMPTY, |a, b| a.union(&b));
    if area.is_empty() { Vec2::new(0.0, words.size * -0.35) } else { area.center() }
}

/// Finding the computer's fonts takes a moment, so it's only done once.
struct Fonts {
    fonts: FontContext,
    layouts: LayoutContext<()>,
}

fn with_fonts<R>(f: impl FnOnce(&mut Fonts) -> R) -> R {
    static FONTS: Mutex<Option<Fonts>> = Mutex::new(None);
    let mut fonts = FONTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    f(fonts.get_or_insert_with(|| Fonts { fonts: FontContext::new(), layouts: LayoutContext::new() }))
}

/// The names of the fonts on this computer, in order. Ones starting with a dot are the system's
/// own and aren't meant to be picked.
pub fn font_names() -> Vec<String> {
    let mut all: Vec<String> = with_fonts(|f| f.fonts.collection.family_names().filter(|n| !n.starts_with('.')).map(str::to_owned).collect());
    all.sort_by_key(|n| n.to_lowercase());
    all.dedup();
    all
}

/// One shape for each letter, so they can be picked apart later.
fn letters(words: &Words) -> Vec<Shape> {
    with_fonts(|f| {
        let mut b = f.layouts.ranged_builder(&mut f.fonts, &words.text, 1.0, false);
        b.push_default(StyleProperty::FontSize(words.size));
        let mut families = vec![FontFamilyName::from(GenericFamily::SansSerif)];
        if !words.font.is_empty() {
            families.insert(0, FontFamilyName::named(&words.font));
        }
        b.push_default(FontFamily::from(families.as_slice()));
        b.push_default(if words.bold { FontWeight::BOLD } else { FontWeight::NORMAL });
        b.push_default(if words.italic { FontStyle::Italic } else { FontStyle::Normal });
        let mut layout = b.build(&words.text);
        layout.break_all_lines(None);

        let mut shapes = Vec::new();
        let first = layout.first_baseline().unwrap_or(0.0);
        for line in layout.lines() {
            let m = line.metrics();
            let part = match words.align {
                Align::Left => 0.0,
                Align::Center => 0.5,
                Align::Right => 1.0,
            };
            let left = -m.offset - (m.advance - m.hanging_advance) * part;
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else { continue };
                let (font, size, synthesis) = (run.run().font(), run.run().font_size(), run.run().synthesis());
                let Ok(face) = skrifa::FontRef::from_index(font.data.as_ref(), font.index) else { continue };
                let outlines = face.outline_glyphs();
                let coords: Vec<NormalizedCoord> = run.run().normalized_coords().iter().map(|c| NormalizedCoord::from_bits(c.to_bits())).collect();
                let lean = synthesis.skew().map_or(0.0, |d| d.to_radians().tan());
                let mut known: HashMap<u32, Option<Path>> = HashMap::new();
                for g in run.positioned_glyphs() {
                    let path = known.entry(g.id).or_insert_with(|| {
                        let mut pen = Pen { path: Path::new(), lean };
                        let settings = DrawSettings::unhinted(Size::new(size), coords.as_slice());
                        outlines.get(skrifa::GlyphId::new(g.id))?.draw(settings, &mut pen).ok()?;
                        if pen.path.is_empty() {
                            return None;
                        }
                        // Letters can be made of pieces that overlap, which would leave holes.
                        let whole = geom::planar::union(&[(&pen.path, FillRule::NonZero)]).unwrap_or(pen.path);
                        let bolder = synthesis.embolden().then(|| geom::outline::offset(&whole, RULE, size / 40.0)).flatten();
                        Some(bolder.unwrap_or(whole))
                    });
                    if let Some(path) = path {
                        shapes.push(Shape::fill(path.transformed(&Affine::translate(g.x + left, g.y - first)), words.paint.clone()));
                    }
                }
            }
        }
        // A gradient goes over all of the letters, and not each of them.
        if words.paint.gradient().is_some() {
            let paint = words.paint.over(&shapes.iter().fold(Rect::EMPTY, |r, s| r.union(&s.bounds())));
            shapes.iter_mut().for_each(|s| s.paint = paint.clone());
        }
        shapes
    })
}

/// Fonts count upwards, and the stage downwards.
struct Pen {
    path: Path,
    lean: f32,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> Vec2 {
        Vec2::new(x + y * self.lean, -y)
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.at(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.at(x, y));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.path.quad_to(self.at(cx, cy), self.at(x, y));
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.path.cubic_to(self.at(ax, ay), self.at(bx, by), self.at(x, y));
    }
    fn close(&mut self) {
        self.path.close();
    }
}
