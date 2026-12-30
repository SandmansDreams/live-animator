//! Turns a [`Picture`] into pixels with Vello. Never changes the project.

use engine::palette::color_of;
use engine::{Color, Drawing, Id, Picture, Placed, Swatch};
use geom::PathCmd;
use std::collections::HashMap;
use std::sync::Arc;
use vello::kurbo::{Affine, BezPath, Cap, Join, Point, Rect, Stroke};
use vello::peniko::{self, BlendMode, Compose, Fill, Mix};
use vello::wgpu;
use vello::{AaConfig, RenderParams, Renderer, RendererOptions, Scene};

pub struct Painter {
    renderer: Renderer,
    target: Option<Target>,
    scene: Scene,
    /// Drawings already turned into what Vello wants. They never change.
    ready: HashMap<(Id, Option<[u8; 4]>), Scene>,
    /// How many shapes are in those, so they can be dropped before they take up much memory.
    held: usize,
    palette: Arc<Vec<Swatch>>,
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

struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl Painter {
    pub fn new(device: &wgpu::Device) -> Result<Painter, String> {
        let renderer = Renderer::new(device, RendererOptions::default()).map_err(|e| e.to_string())?;
        Ok(Painter { renderer, target: None, scene: Scene::new(), ready: HashMap::new(), held: 0, palette: Arc::default() })
    }

    pub fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, picture: &Picture, view: &View) -> Result<(), String> {
        let most = device.limits().max_texture_dimension_2d;
        let (width, height) = (view.size.0.clamp(1, most), view.size.1.clamp(1, most));
        if self.target.as_ref().is_none_or(|t| (t.texture.width(), t.texture.height()) != (width, height)) {
            self.target = Some(Target::new(device, width, height));
        }
        self.build(picture, view);
        let Some(target) = &self.target else { return Ok(()) };
        let base = view.around.unwrap_or(Color([0, 0, 0, 255]));
        let params = RenderParams { base_color: color(base), width, height, antialiasing_method: AaConfig::Area };
        self.renderer.render_to_texture(device, queue, &self.scene, &target.view, &params).map_err(|e| e.to_string())
    }

    fn build(&mut self, picture: &Picture, view: &View) {
        if self.palette != picture.palette || self.held > 30_000 {
            self.palette = picture.palette.clone();
            self.ready.clear();
            self.held = 0;
        }
        self.scene.reset();
        let to_pixels = affine(&view.to_pixels);
        let stage = Rect::new(0.0, 0.0, picture.stage.0.into(), picture.stage.1.into());
        self.scene.fill(Fill::NonZero, to_pixels, color(picture.background), None, &stage);
        if view.around.is_none() {
            self.scene.push_clip_layer(Fill::NonZero, to_pixels, &stage);
        }
        let everything = Rect::new(0.0, 0.0, view.size.0.into(), view.size.1.into());
        for p in &picture.drawings {
            self.add(p, to_pixels, &everything);
        }
        if view.around.is_none() {
            self.scene.pop_layer();
        }
    }

    fn add(&mut self, p: &Placed, to_pixels: Affine, everything: &Rect) {
        let at = to_pixels * affine(&p.at);
        let ready = self.ready.entry((p.drawing.id, p.tint.map(|c| c.0))).or_insert_with(|| {
            // Even an empty one takes a little.
            self.held += p.drawing.shapes().len() + 10;
            shapes(&p.drawing, &self.palette, p.tint)
        });
        if p.alpha >= 1.0 && p.cut.is_none() {
            self.scene.append(ready, Some(at));
            return;
        }
        self.scene.push_layer(Fill::NonZero, BlendMode::default(), p.alpha, Affine::IDENTITY, everything);
        self.scene.append(ready, Some(at));
        if let Some(cut) = &p.cut {
            self.scene.push_layer(Fill::NonZero, BlendMode::new(Mix::Normal, Compose::DestOut), 1.0, Affine::IDENTITY, everything);
            self.scene.fill(Fill::EvenOdd, at, peniko::Color::BLACK, None, &curves(cut));
            self.scene.pop_layer();
        }
        self.scene.pop_layer();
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

fn shapes(drawing: &Drawing, palette: &[Swatch], tint: Option<Color>) -> Scene {
    let mut scene = Scene::new();
    for s in drawing.shapes() {
        let paint = color(tint.unwrap_or_else(|| color_of(palette, s.paint)));
        let path = curves(&s.path);
        match s.width {
            Some(w) => {
                let line = Stroke::new(w.into()).with_caps(Cap::Round).with_join(Join::Round);
                scene.stroke(&line, Affine::IDENTITY, paint, None, &path);
            }
            None => scene.fill(Fill::EvenOdd, Affine::IDENTITY, paint, None, &path),
        }
    }
    scene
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
