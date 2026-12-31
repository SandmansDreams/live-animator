//! Painting with pixels on the stage.

use crate::app::{App, Tool};
use engine::palette::color_of;
use engine::settings::{ERASER, GAP, HOLD, PIXEL_CRISP, PIXEL_OPACITY, PIXEL_PRESS, PIXEL_PRESS_SIZE, PIXEL_RANGE, PIXEL_SIZE, PIXEL_SOFT, PRESSURE, SMOOTH};
use engine::{Brushed, Command, Drawing, Id, Ink, Item, Paint, Painting, PixelTip, Pixels, Reach};
use geom::brush::Sample;
use geom::{Affine, Rect, Vec2};
use std::sync::Arc;

/// A stroke that's still being painted.
pub(crate) struct PixelStroke {
    work: Painting,
    /// Turns places on the timeline into places among the drawing's pixels.
    onto: Affine,
    layer: Id,
    frame: i64,
    /// The drawing it goes on, if there is one.
    from: Option<Id>,
    how: Brushed,
    last: Sample,
}

impl PixelStroke {
    pub fn go(&mut self, moved: &[Sample]) {
        for s in moved {
            self.last = Sample { at: self.onto.apply(s.at), ..*s };
            self.work.go(&self.last);
        }
    }
    /// What the drawing looks like now.
    pub fn shown(&mut self) -> Arc<Drawing> {
        Arc::new(Drawing::of_pixels(self.work.shown().clone()))
    }
    /// The drawing that's in place of.
    pub fn from(&self) -> Option<Id> {
        self.from
    }
}

impl App {
    /// The pixels the current layer shows now, if that's what its drawing is made of.
    pub(crate) fn pixels_here(&self) -> Option<Arc<Drawing>> {
        self.drawing_on(self.layer).filter(|d| d.pixels().is_some())
    }

    /// Whether how hard a pen is pressed changes anything about what the current tool does.
    pub(crate) fn feels_pressure(&self) -> bool {
        match self.tool {
            Tool::PixelBrush => self.is_on(PIXEL_PRESS_SIZE) || self.is_on(PIXEL_PRESS),
            Tool::Eraser if self.pixels_here().is_some() => self.is_on(PRESSURE) || self.is_on(PIXEL_PRESS),
            _ => self.is_on(PRESSURE),
        }
    }

    /// Starts a stroke, or says why there can't be one.
    pub(crate) fn start_painting(&mut self, s: Sample, erase: bool) -> Option<PixelStroke> {
        self.finish_merging();
        let (layer, frame) = (self.layer, self.frame());
        let from = self.drawing_on(layer);
        let base = from.as_ref().and_then(|d| d.pixels()).cloned().unwrap_or_default();
        let how = if erase { Brushed::Erased } else { Brushed::Painted };
        let nothing = Command::Paint { layer, frame, hold: 1, pixels: base.clone(), how: Brushed::Painted };
        if let Err(why) = nothing.apply(self.project()) {
            self.say(why.0);
            return None;
        }
        let onto = base.place.inverse()?.mul(&self.drawing_from(layer));
        let scale = onto.mean_scale();
        let share = |key| self.setting(key) as f32 / 100.0;
        let smoothing = share(SMOOTH);
        let tip = if erase {
            PixelTip {
                size: self.setting(ERASER) as f32 * scale,
                softness: share(PIXEL_SOFT),
                crisp: self.is_on(PIXEL_CRISP),
                press_size: self.is_on(PRESSURE),
                press_opacity: self.is_on(PIXEL_PRESS),
                smoothing,
                ..Default::default()
            }
        } else {
            let mut tip = self.brush_now();
            tip.size *= scale;
            if let Some(paper) = &mut tip.paper {
                paper.scale *= scale;
            }
            PixelTip { smoothing, seed: fastrand::u64(..), ..tip }
        };
        let ink = if erase { Ink::Eraser } else { Ink::Color(self.one_color()) };
        let mut stroke = PixelStroke { work: Painting::new(base, tip, ink), onto, layer, frame, from: from.map(|d| d.id), how, last: s };
        stroke.go(&[s]);
        Some(stroke)
    }

    /// The fill color. Pixels can't be painted with a gradient, so for one it's what it comes to.
    fn one_color(&mut self) -> engine::Color {
        if matches!(self.fill, Paint::Gradient(_)) {
            self.say("Pixels are painted in one color, so this is the middle of the gradient.");
        }
        color_of(&self.project().palette, &self.fill)
    }

    pub(crate) fn finish_painting(&mut self, mut stroke: PixelStroke) {
        let last = stroke.last;
        stroke.work.end(Some(&last));
        let PixelStroke { mut work, layer, frame, how, .. } = stroke;
        self.run(&Command::Paint { layer, frame, hold: self.setting(HOLD), pixels: work.shown().clone(), how });
    }

    /// The paint bucket, at a place in the current drawing.
    pub(crate) fn fill_pixels(&mut self, pixels: &Pixels, at: Vec2) {
        let color = self.one_color();
        let into = self.drawing_from(self.layer);
        let (w, h) = self.project().stage;
        // The whole stage, even from inside a scene that's opened in place.
        let back = into.mul(&self.within().inverse().unwrap_or(Affine::IDENTITY));
        let stage = Rect::new(0.0, 0.0, w as f32, h as f32).transformed(&back);
        let scale = into.mean_scale() * pixels.place.inverse().map_or(1.0, |p| p.mean_scale());
        let reach = Reach { range: self.setting(PIXEL_RANGE) as f32 / 100.0, gap: self.setting(GAP) as f32 * scale };
        match pixels.filled(at, color, &reach, &stage) {
            Ok(pixels) => self.run(&Command::Paint { layer: self.layer, frame: self.frame(), hold: 1, pixels, how: Brushed::Filled }),
            Err(why) => self.say(why.0),
        }
    }

    /// Whether an item shows pixels that move by being put somewhere else, and not by a tween.
    pub(crate) fn is_loose_pixels(&self, item: &Item) -> bool {
        item.motion().is_none() && item.drawing_at(self.playhead).is_some_and(|d| d.pixels().is_some())
    }
    /// The layer and the pixels of the selected drawing, if that's all that's selected.
    pub(crate) fn selected_pixels(&self) -> Option<(Id, Pixels)> {
        let [one] = self.selection.as_slice() else { return None };
        let (n, item) = self.timeline().item(*one)?;
        let pixels = item.drawing_at(self.playhead).filter(|_| self.is_loose_pixels(item))?.pixels()?;
        Some((self.timeline().layers[n].id, pixels.clone()))
    }
    /// Moves a whole drawing from where it was. It goes by whole pixels, so it stays just as sharp.
    pub(crate) fn moved_pixels(&self, layer: Id, was: &Pixels, by: &Affine) -> Command {
        let within = self.drawing_from(layer).mul(by).mul(&self.drawing_lies(layer));
        let off = within.translation();
        let place = Affine::translate(off.x.round(), off.y.round()).mul(&was.place);
        let mut pixels = was.clone();
        pixels.place = place;
        Command::Paint { layer, frame: self.frame(), hold: 1, pixels, how: Brushed::Moved }
    }

    /// The settings of a tool, as far as they do something to what's on the current layer.
    pub(crate) fn pixel_options(&self) -> Option<&'static [&'static str]> {
        match self.tool {
            Tool::PixelBrush => Some(&[PIXEL_SIZE, PIXEL_SOFT, PIXEL_OPACITY, PIXEL_CRISP, SMOOTH, PIXEL_PRESS_SIZE, PIXEL_PRESS]),
            Tool::Eraser if self.pixels_here().is_some() => Some(&[ERASER, PIXEL_SOFT, PIXEL_CRISP, SMOOTH, PRESSURE, PIXEL_PRESS]),
            Tool::Bucket if self.pixels_here().is_some() => Some(&[GAP, PIXEL_RANGE]),
            _ => None,
        }
    }
}
