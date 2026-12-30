//! Turns a [`Picture`] into pixels with Vello. Never changes the project.

use engine::project::Paint;
use engine::{Color, Picture};
use geom::PathCmd;
use vello::kurbo::{Affine, BezPath, Point, Rect};
use vello::peniko::{self, Fill};
use vello::wgpu;
use vello::{AaConfig, RenderParams, Renderer, RendererOptions, Scene};

pub struct Painter {
    renderer: Renderer,
    target: Option<Target>,
    scene: Scene,
}

struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl Painter {
    pub fn new(device: &wgpu::Device) -> Result<Painter, String> {
        let renderer = Renderer::new(device, RendererOptions::default()).map_err(|e| e.to_string())?;
        Ok(Painter { renderer, target: None, scene: Scene::new() })
    }

    /// Draws the whole stage at `size` pixels.
    pub fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, picture: &Picture, size: (u32, u32)) -> Result<(), String> {
        let most = device.limits().max_texture_dimension_2d;
        let (width, height) = (size.0.clamp(1, most), size.1.clamp(1, most));
        if self.target.as_ref().is_none_or(|t| (t.texture.width(), t.texture.height()) != (width, height)) {
            self.target = Some(Target::new(device, width, height));
        }
        let Some(target) = &self.target else { return Ok(()) };
        self.scene.reset();
        let scale = Affine::scale_non_uniform(f64::from(width) / f64::from(picture.stage.0), f64::from(height) / f64::from(picture.stage.1));
        add(&mut self.scene, picture, scale);
        let params = RenderParams { base_color: color(picture.background), width, height, antialiasing_method: AaConfig::Area };
        self.renderer.render_to_texture(device, queue, &self.scene, &target.view, &params).map_err(|e| e.to_string())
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

fn add(scene: &mut Scene, picture: &Picture, to_pixels: Affine) {
    let stage = Rect::new(0.0, 0.0, picture.stage.0.into(), picture.stage.1.into());
    scene.push_clip_layer(Fill::NonZero, to_pixels, &stage);
    for shape in picture.drawings.iter().flat_map(|d| d.shapes()) {
        let Paint::Color(c) = shape.paint;
        scene.fill(Fill::NonZero, to_pixels, color(c), None, &curves(&shape.path));
    }
    scene.pop_layer();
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
