//! Turns a [`Picture`] into pixels with Vello. Never changes the project.

mod effects;
mod pixels;
pub mod studio;
mod video;

use engine::palette::color_of;
use effects::{Effects, needs_pixels, reach};
use engine::{Blend, Color, Drawing, Gradient, Paint, Past, Group, Id, Look, Picture, Pixels, Placed, Still, Swatch, Tick, Tone};
pub use filmcraft_frame::VideoFrame;
use geom::PathCmd;
use std::collections::HashMap;
use std::sync::Arc;
use vello::kurbo::{Affine, BezPath, Cap, Join, Point, Rect, Stroke};
use vello::peniko::{self, BlendMode, Compose, Extend, Fill, ImageBrush, ImageQuality, InterpolationAlphaSpace, Mix};
use vello::wgpu;
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene};

/// A drawing, the one color it's all shown in if there is one, and the tint around it.
type Colored = (Id, Option<[u8; 4]>, [u32; 6]);

pub struct Painter {
    renderer: Renderer,
    target: Option<Target>,
    scene: Scene,
    /// Drawings already turned into what Vello wants. They never change.
    ready: HashMap<Colored, Scene>,
    /// How many shapes are in those, so they can be dropped before they take up much memory.
    held: usize,
    palette: Arc<Vec<Swatch>>,
    pictures: video::Pictures,
    sheets: pixels::Sheets,
    effects: Effects,
}

/// Finds a picture from a media file, by the file and the moment in it.
pub type Find<'a> = &'a dyn Fn(Id, Tick) -> Option<Arc<VideoFrame>>;

/// What a drawing needs from the GPU.
struct Gpu<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    find: Find<'a>,
}

/// Which part of the stage to draw, and how big.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Pixels to draw.
    pub size: (u32, u32),
    /// Turns places on the stage into pixels.
    pub to_pixels: geom::Affine,
    /// The color around the stage. Artwork out there shows too. Without one, everything
    /// outside the stage is cut off, as in an export.
    pub around: Option<Color>,
}

impl View {
    /// The whole stage and nothing else.
    pub fn whole(stage: (u32, u32), size: (u32, u32)) -> View {
        let scale = geom::Affine::scale(size.0 as f32 / stage.0 as f32, size.1 as f32 / stage.1 as f32);
        View { size, to_pixels: scale, around: None }
    }
}

/// The most pixels a group with effects gets, with what comes in from around the picture. On the
/// stage, zooming in on a wide blur would otherwise need gigabytes for things far out of view.
const MOST_PIXELS: f32 = 40e6;
const MOST_ZOOMED: f32 = 16e6;

/// The largest image Vello can draw.
const LARGEST: u32 = 8192;

/// What's being drawn on: the stage itself, or a texture for a group with a border around it.
#[derive(Clone, Copy)]
struct Canvas<'a> {
    picture: &'a Picture,
    to_pixels: geom::Affine,
    size: (u32, u32),
    gpu: &'a Gpu<'a>,
    /// The stage as it's worked on, which can be zoomed in to see every pixel.
    zoomed: bool,
    /// Without the effects that need pixels.
    plain: bool,
    /// What the tints around this do to its colors.
    tone: Tone,
}

impl Canvas<'_> {
    fn stage(&self) -> Rect {
        Rect::new(0.0, 0.0, self.picture.stage.0.into(), self.picture.stage.1.into())
    }
    fn everything(&self) -> Rect {
        Rect::new(0.0, 0.0, self.size.0.into(), self.size.1.into())
    }
}

struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl Painter {
    pub fn new(device: &wgpu::Device) -> Result<Painter, String> {
        // Only the smoothing that's used. The other kinds take a while to get ready on Windows.
        let options = RendererOptions { antialiasing_support: AaSupport::area_only(), ..RendererOptions::default() };
        let renderer = Renderer::new(device, options).map_err(|e| e.to_string())?;
        Ok(Painter { renderer, target: None, scene: Scene::new(), ready: HashMap::new(), held: 0, palette: Arc::default(), pictures: video::Pictures::new(device), sheets: pixels::Sheets::new(device), effects: Effects::new(device) })
    }

    /// How much graphics memory effects are holding on to, in bytes.
    pub fn effect_memory(&self) -> u64 {
        self.effects.bytes()
    }

    pub fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, picture: &Picture, view: &View, find: Find) -> Result<(), String> {
        let most = device.limits().max_texture_dimension_2d;
        let (width, height) = (view.size.0.clamp(1, most), view.size.1.clamp(1, most));
        if self.target.as_ref().is_none_or(|t| (t.texture.width(), t.texture.height()) != (width, height)) {
            self.target = Some(Target::new(device, width, height));
        }
        self.pictures.begin(&mut self.renderer);
        self.sheets.begin(&mut self.renderer);
        self.effects.begin(&mut self.renderer);
        self.build(picture, &View { size: (width, height), ..*view }, &Gpu { device, queue, find })?;
        let Some(target) = &self.target else { return Ok(()) };
        // With nothing behind the drawings, whatever they don't cover stays see-through.
        let base = view.around.unwrap_or(Color([0, 0, 0, if picture.background.0[3] == 0 { 0 } else { 255 }]));
        let params = RenderParams { base_color: color(base), width, height, antialiasing_method: AaConfig::Area };
        self.renderer.render_to_texture(device, queue, &self.scene, &target.view, &params).map_err(|e| e.to_string())
    }

    fn build(&mut self, picture: &Picture, view: &View, gpu: &Gpu) -> Result<(), String> {
        if self.palette != picture.palette || self.held > 30_000 {
            self.palette = picture.palette.clone();
            self.ready.clear();
            self.held = 0;
        }
        let mut scene = std::mem::take(&mut self.scene);
        scene.reset();
        let on = Canvas { picture, to_pixels: view.to_pixels, size: view.size, gpu, zoomed: view.around.is_some(), plain: false, tone: Tone::SAME };
        let (to_pixels, stage) = (affine(&view.to_pixels), on.stage());
        scene.fill(Fill::NonZero, to_pixels, color(picture.background), None, &stage);
        let whole = picture.groups.iter().take_while(|g| g.background).count();
        let (whole, groups) = picture.groups.split_at(whole);
        if !whole.is_empty() && view.around.is_some() {
            // Effects on everything stop at the edge of the stage. What's outside shows without.
            self.run(&mut scene, &Canvas { plain: true, ..on }, (0, picture.drawings.len()), groups)?;
        }
        let clipped = view.around.is_none() || !whole.is_empty();
        if clipped {
            scene.push_clip_layer(Fill::NonZero, to_pixels, &stage);
        }
        if whole.is_empty() {
            self.run(&mut scene, &on, (0, picture.drawings.len()), groups)?;
        } else {
            self.background(&mut scene, &on, whole, groups)?;
        }
        if clipped {
            scene.pop_layer();
        }
        self.scene = scene;
        Ok(())
    }

    /// Effects on everything, with the background.
    fn background(&mut self, scene: &mut Scene, on: &Canvas, whole: &[Group], groups: &[Group]) -> Result<(), String> {
        let all = (0, on.picture.drawings.len());
        let Some((g, inner)) = whole.split_first() else {
            // Beyond the stage too, so nothing else gets blurred into it.
            scene.fill(Fill::NonZero, Affine::IDENTITY, color(on.picture.background), None, &on.everything());
            return self.run(scene, on, all, groups);
        };
        if let Look::Fade(alpha) | Look::Arrive(alpha) = g.look {
            scene.fill(Fill::NonZero, Affine::IDENTITY, peniko::Color::BLACK, None, &on.everything());
            scene.push_layer(Fill::NonZero, BlendMode::default(), alpha, Affine::IDENTITY, &on.everything());
            self.background(scene, on, inner, groups)?;
            scene.pop_layer();
            return Ok(());
        }
        if !needs_pixels(&g.look) {
            return self.background(scene, on, inner, groups);
        }
        let same = whole.iter().take_while(|g| needs_pixels(&g.look)).count();
        self.pixels(scene, on, &whole[..same], |me, scene, on| me.background(scene, on, &whole[same..], groups))
    }

    /// Draws some of the drawings, with the groups they're in.
    fn run(&mut self, scene: &mut Scene, on: &Canvas, (from, to): (usize, usize), groups: &[Group]) -> Result<(), String> {
        let mut n = from;
        let mut left = groups;
        while let Some((g, after)) = left.split_first() {
            let inside = after.iter().take_while(|h| h.from >= g.from && h.to <= g.to).count();
            let (mut inner, rest) = after.split_at(inside);
            left = rest;
            for p in &on.picture.drawings[n..g.from.max(n)] {
                self.add(scene, p, on);
            }
            n = g.to;
            let span = (g.from, g.to);
            if let Look::Tone(tone) = &g.look
                && tones_paint(on.picture, span, inner)
            {
                self.run(scene, &Canvas { tone: tone.then(&on.tone), ..*on }, span, inner)?;
                continue;
            }
            if needs_pixels(&g.look) {
                if on.plain {
                    self.run(scene, on, span, inner)?;
                    continue;
                }
                // Several in a row can share their textures.
                let same = inner.iter().take_while(|h| (h.from, h.to) == span && needs_pixels(&h.look)).count();
                let looks = &groups[groups.len() - left.len() - inside - 1..][..=same];
                inner = &inner[same..];
                self.pixels(scene, on, looks, |me, scene, on| me.run(scene, on, span, inner))?;
                continue;
            }
            if let Look::Masked { .. } = g.look {
                let mask = g.mask();
                let (shown, masks) = inner.split_at(inner.partition_point(|h| h.from < mask.start));
                scene.push_layer(Fill::NonZero, BlendMode::default(), 1.0, Affine::IDENTITY, &on.everything());
                self.run(scene, on, (g.from, mask.start), shown)?;
                // Keeps only as much of that as there is of the mask.
                scene.push_layer(Fill::NonZero, BlendMode::new(Mix::Normal, Compose::DestIn), 1.0, Affine::IDENTITY, &on.everything());
                self.run(scene, on, (mask.start, mask.end), masks)?;
                scene.pop_layer();
                scene.pop_layer();
                continue;
            }
            let (how, alpha) = match g.look {
                Look::Fade(alpha) => (BlendMode::default(), alpha),
                Look::Arrive(alpha) => (BlendMode::new(Mix::Normal, Compose::Plus), alpha),
                Look::Blend(b) => (blend(b), 1.0),
                _ => (BlendMode::default(), 1.0),
            };
            scene.push_layer(Fill::NonZero, how, alpha, Affine::IDENTITY, &on.everything());
            self.run(scene, on, span, inner)?;
            scene.pop_layer();
        }
        for p in &on.picture.drawings[n..to.max(n)] {
            self.add(scene, p, on);
        }
        Ok(())
    }

    /// Draws something into a texture, does things to its pixels, and draws the result.
    fn pixels(&mut self, scene: &mut Scene, on: &Canvas, looks: &[Group], fill: impl FnOnce(&mut Painter, &mut Scene, &Canvas) -> Result<(), String>) -> Result<(), String> {
        let scale = on.to_pixels.mean_scale();
        let wanted: u32 = looks.iter().map(|g| reach(&g.look, scale)).sum();
        // In steps, so that a blur that changes doesn't need new textures all the time.
        let room = (LARGEST.min(on.gpu.device.limits().max_texture_dimension_2d)).saturating_sub(on.size.0.max(on.size.1)) / 2;
        let (w, h) = (on.size.0 as f32, on.size.1 as f32);
        let most = if on.zoomed { MOST_ZOOMED } else { MOST_PIXELS };
        // The border that makes it exactly that many: (w + 2 edge) (h + 2 edge) = most.
        let fits = (((w - h).powi(2) + 4.0 * most).sqrt() - w - h).max(0.0) / 4.0;
        let edge = wanted.next_multiple_of(64).min(room).min(fits as u32);
        let shift = geom::Affine::translate(edge as f32, edge as f32);
        let inner = Canvas { to_pixels: shift.mul(&on.to_pixels), size: (on.size.0 + edge * 2, on.size.1 + edge * 2), ..*on };
        let mut own = Scene::new();
        fill(self, &mut own, &inner)?;
        let whole = looks.iter().any(|g| g.background);
        // The outermost comes first in the list, and is done last.
        let looks: Vec<Look> = looks.iter().rev().map(|g| g.look).collect();
        let place = effects::Place { size: inner.size, to_pixels: inner.to_pixels, stage: on.picture.stage, whole };
        let image = self.effects.image((on.gpu.device, on.gpu.queue), &mut self.renderer, &own, peniko::Color::TRANSPARENT, &place, &looks)?;
        let back = Affine::translate((-f64::from(edge), -f64::from(edge)));
        scene.draw_image(&ImageBrush::new(image).with_quality(ImageQuality::Low), back);
        Ok(())
    }

    fn add(&mut self, scene: &mut Scene, p: &Placed, on: &Canvas) {
        let at = affine(&on.to_pixels) * affine(&p.at);
        let everything = &on.everything();
        let plain = p.alpha >= 1.0 && p.cut.is_none();
        if !plain {
            scene.push_layer(Fill::NonZero, BlendMode::default(), p.alpha, Affine::IDENTITY, everything);
        }
        if let Some(still) = p.drawing.still() {
            self.still(scene, still, at, on.gpu);
        }
        if let Some(pixels) = p.drawing.pixels() {
            self.painted(scene, pixels, p, on);
        }
        if !p.drawing.shapes().is_empty() || p.cut.is_some() {
            // The eraser only rubs out what's drawn, and not the picture underneath.
            let own_layer = p.cut.is_some() && p.drawing.still().is_some();
            if own_layer {
                scene.push_layer(Fill::NonZero, BlendMode::default(), 1.0, Affine::IDENTITY, everything);
            }
            if p.live {
                // Not kept, as it will be different next time.
                scene.append(&shapes(&p.drawing, &self.palette, p.tint, &on.tone, Fill::NonZero), Some(at));
            } else {
                let tone = [on.tone.times, on.tone.plus].concat();
                let ready = self.ready.entry((p.drawing.id, p.tint.map(|c| c.0), std::array::from_fn(|n| tone[n].to_bits()))).or_insert_with(|| {
                    // Even an empty one takes a little.
                    self.held += p.drawing.shapes().len() + 10;
                    shapes(&p.drawing, &self.palette, p.tint, &on.tone, Fill::EvenOdd)
                });
                scene.append(ready, Some(at));
            }
            if let Some(cut) = &p.cut {
                scene.push_layer(Fill::NonZero, BlendMode::new(Mix::Normal, Compose::DestOut), 1.0, Affine::IDENTITY, everything);
                scene.fill(Fill::NonZero, at, peniko::Color::BLACK, None, &curves(cut));
                scene.pop_layer();
            }
            if own_layer {
                scene.pop_layer();
            }
        }
        if !plain {
            scene.pop_layer();
        }
    }

    fn still(&mut self, scene: &mut Scene, still: &Still, at: Affine, gpu: &Gpu) {
        let at = at * affine(&still.place);
        let area = Rect::new(0.0, 0.0, still.size.0.into(), still.size.1.into());
        let Some(frame) = (gpu.find)(still.media, still.at) else {
            // Not ready, or the file is missing.
            scene.fill(Fill::NonZero, at, peniko::Color::from_rgba8(128, 128, 128, 90), None, &area);
            return;
        };
        let [a, b, c, d, ..] = at.as_coeffs();
        // How much of the picture's own detail can be seen.
        let shown = (a.hypot(b)).max(c.hypot(d)) * area.width() / f64::from(frame.width.max(1));
        let image = self.pictures.image(gpu.device, gpu.queue, &mut self.renderer, &frame, shown as f32);
        let fit = Affine::scale_non_uniform(area.width() / f64::from(image.width), area.height() / f64::from(image.height));
        scene.draw_image(&ImageBrush::new(image).with_quality(ImageQuality::Medium), at * fit);
    }

    fn painted(&mut self, scene: &mut Scene, pixels: &Pixels, p: &Placed, on: &Canvas) {
        let at = on.to_pixels.mul(&p.at).mul(&pixels.place);
        let (device, queue) = (on.gpu.device, on.gpu.queue);
        let Some(sheet) = self.sheets.sheet(device, queue, &mut self.renderer, p.drawing.id, pixels, &at, on.size, p.live) else { return };
        let everything = &on.everything();
        if p.tint.is_some() {
            scene.push_layer(Fill::NonZero, BlendMode::default(), 1.0, Affine::IDENTITY, everything);
        }
        // Zooming in shows the pixels there are. What's been made bigger itself is smoothed, as it is in
        // an export, unless all of it has hard edges.
        let as_painted = on.zoomed && pixels::enlarged(&p.at.mul(&pixels.place)) < 1.01;
        let blocky = pixels::enlarged(&at) > 1.0 && (pixels.crisp || as_painted);
        let quality = if blocky { ImageQuality::Low } else { ImageQuality::Medium };
        scene.draw_image(&ImageBrush::new(sheet.image).with_quality(quality), affine(&at.mul(&sheet.place)));
        if let Some(tint) = p.tint {
            // The color goes only where there's paint.
            scene.push_layer(Fill::NonZero, BlendMode::new(Mix::Normal, Compose::SrcAtop), 1.0, Affine::IDENTITY, everything);
            scene.fill(Fill::NonZero, Affine::IDENTITY, color(tint), None, everything);
            scene.pop_layer();
            scene.pop_layer();
        }
    }

    /// What was last drawn.
    pub fn view(&self) -> Option<&wgpu::TextureView> {
        self.target.as_ref().map(|t| &t.view)
    }
}

impl Target {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Target {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("stage"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Target { texture, view }
    }
}

/// Whether a tint around some drawings can go straight into the colors they're painted with, which
/// comes to the same thing as changing the finished pixels and costs nothing. Fading and blurring
/// only mix colors with each other, so it doesn't matter which of the two happens first.
fn tones_paint(picture: &Picture, (from, to): (usize, usize), inner: &[Group]) -> bool {
    let mixes = |g: &Group| matches!(g.look, Look::Fade(_) | Look::Arrive(_) | Look::Whole | Look::Blur { .. } | Look::Tone(_) | Look::Masked { .. });
    picture.drawings[from..to].iter().all(|p| p.drawing.still().is_none() && p.drawing.pixels().is_none()) && inner.iter().all(mixes)
}

fn shapes(drawing: &Drawing, palette: &[Swatch], tint: Option<Color>, tone: &Tone, rule: Fill) -> Scene {
    let mut scene = Scene::new();
    for s in drawing.shapes() {
        let (paint, lies) = match (&s.paint, tint) {
            (Paint::Gradient(g), None) if g.has_room() => (gradient(&tone.on_gradient(g)), Some(affine(&g.place))),
            (p, _) => (color(tint.unwrap_or_else(|| tone.on(color_of(palette, p)))).into(), None),
        };
        let path = curves(&s.path);
        match s.width {
            Some(w) => {
                let line = Stroke::new(w.into()).with_caps(Cap::Round).with_join(Join::Round);
                scene.stroke(&line, Affine::IDENTITY, &paint, lies, &path);
            }
            None => scene.fill(rule, Affine::IDENTITY, &paint, lies, &path),
        }
    }
    scene
}

fn gradient(g: &Gradient) -> peniko::Brush {
    let stops: Vec<peniko::ColorStop> = g.stops.iter().map(|s| (s.at, color(s.color)).into()).collect();
    let kind = if g.round { peniko::Gradient::new_two_point_radial((f64::from(g.focus), 0.0), 0.0, (0.0, 0.0), 1.0) } else { peniko::Gradient::new_linear((-1.0, 0.0), (1.0, 0.0)) };
    let past = match g.past {
        Past::Hold => Extend::Pad,
        Past::Repeat => Extend::Repeat,
        Past::Mirror => Extend::Reflect,
    };
    // Mixed the way Flash does, so a color that fades out doesn't go gray on the way.
    kind.with_extend(past).with_interpolation_alpha_space(InterpolationAlphaSpace::Unpremultiplied).with_stops(stops.as_slice()).into()
}

fn blend(b: Blend) -> BlendMode {
    let mix = match b {
        Blend::Normal => Mix::Normal,
        Blend::Add => return BlendMode::new(Mix::Normal, Compose::Plus),
        Blend::Darken => Mix::Darken,
        Blend::Multiply => Mix::Multiply,
        Blend::ColorBurn => Mix::ColorBurn,
        Blend::Lighten => Mix::Lighten,
        Blend::Screen => Mix::Screen,
        Blend::ColorDodge => Mix::ColorDodge,
        Blend::Overlay => Mix::Overlay,
        Blend::SoftLight => Mix::SoftLight,
        Blend::HardLight => Mix::HardLight,
        Blend::Difference => Mix::Difference,
        Blend::Exclusion => Mix::Exclusion,
        Blend::Hue => Mix::Hue,
        Blend::Saturation => Mix::Saturation,
        Blend::Color => Mix::Color,
        Blend::Luminosity => Mix::Luminosity,
    };
    BlendMode::new(mix, Compose::SrcOver)
}

fn affine(a: &geom::Affine) -> Affine {
    Affine::new(a.m.map(f64::from))
}

fn color(Color([r, g, b, a]): Color) -> peniko::Color {
    peniko::Color::from_rgba8(r, g, b, a)
}

fn curves(path: &geom::Path) -> BezPath {
    let p = |v: geom::Vec2| Point::new(v.x.into(), v.y.into());
    let mut out = BezPath::new();
    for cmd in &path.cmds {
        match *cmd {
            PathCmd::MoveTo(a) => out.move_to(p(a)),
            PathCmd::LineTo(a) => out.line_to(p(a)),
            PathCmd::QuadTo(a, b) => out.quad_to(p(a), p(b)),
            PathCmd::CubicTo(a, b, c) => out.curve_to(p(a), p(b), p(c)),
            PathCmd::Close => out.close_path(),
        }
    }
    out
}
