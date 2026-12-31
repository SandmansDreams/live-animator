//! Effects that need finished pixels, such as blur. Each group is drawn into a texture of its own,
//! goes through these passes, and is then drawn as an image.

use engine::{Color, Look, Rest};
use geom::Vec2;
use std::collections::HashMap;
use vello::peniko::ImageData;
use vello::wgpu::{self, util::DeviceExt};
use vello::{Renderer, Scene};

const SOFT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const FINAL: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Textures that haven't been needed for this many draws are given up.
const IDLE: u64 = 60;
/// With more than this many bytes in textures, those the last draw didn't need go at once. While the
/// size of a blur is dragged, every step can need hundreds of megabytes in sizes of its own.
const PLENTY: u64 = 256 << 20;
/// The widest a blur gets in one pass, in pixels. Wider ones are done at a smaller size.
const WIDEST: f32 = 4.0;

pub struct Effects {
    layout: wgpu::BindGroupLayout,
    passes: HashMap<&'static str, wgpu::RenderPipeline>,
    sampler: wgpu::Sampler,
    pool: Vec<Spare>,
    draw: u64,
}

struct Spare {
    texture: wgpu::Texture,
    /// For finished ones, which Vello has to know about.
    image: Option<ImageData>,
    scene: bool,
    used: u64,
    busy: bool,
}

/// Where the pixels being worked on are.
#[derive(Clone, Copy)]
pub struct Place {
    pub size: (u32, u32),
    pub to_pixels: geom::Affine,
    pub stage: (u32, u32),
    /// It's the whole stage with its background, and nothing beyond it counts.
    pub whole: bool,
}

type Four = [f32; 4];

fn premultiplied(c: Color) -> Four {
    let [r, g, b, a] = c.0.map(|v| f32::from(v) / 255.0);
    [r * a, g * a, b * a, a]
}
/// Which of the ways to treat the artwork it is, as a number.
fn remains(rest: Rest) -> f32 {
    match rest {
        Rest::Shown => 0.0,
        Rest::Cut => 1.0,
        Rest::Hidden => 2.0,
    }
}

/// Whether something has to be done to pixels, instead of while drawing.
pub fn needs_pixels(look: &Look) -> bool {
    !matches!(look, Look::Fade(_) | Look::Arrive(_) | Look::Whole | Look::Masked { .. } | Look::Blend(_))
}

/// How far around the edge a look can bring things in from, in pixels.
pub fn reach(look: &Look, scale: f32) -> u32 {
    match look {
        Look::Blur { size, .. } => (size.x.max(size.y) * scale * 1.5).ceil() as u32,
        Look::Glow { size, .. } => (size * scale * 1.5).ceil() as u32,
        Look::Shadow { size, by, .. } | Look::Bevel { size, by, .. } => ((size.x.max(size.y) * 1.5 + by.length()) * scale).ceil() as u32,
        _ => 0,
    }
}

impl Effects {
    pub fn new(device: &wgpu::Device) -> Effects {
        let module = device.create_shader_module(wgpu::include_wgsl!("effects.wgsl"));
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let uniform = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("effects"),
            entries: &[entry(0, texture), entry(1, texture), entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)), entry(3, uniform)],
        });
        let all = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pass = |name: &'static str| {
            let format = if name == "finish" { FINAL } else { SOFT };
            let made = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&all),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("corners"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(name),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            });
            (name, made)
        };
        let passes = ["load", "extend", "finish", "shrink", "spread", "soften", "bright", "shine", "shadow", "bevel", "recolor", "tone", "grain", "vignette"].map(pass).into();
        let linear = wgpu::FilterMode::Linear;
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: linear, min_filter: linear, ..Default::default() });
        Effects { layout, passes, sampler, pool: Vec::new(), draw: 0 }
    }

    /// Call before each drawing of the stage.
    pub fn begin(&mut self, renderer: &mut Renderer) {
        let idle = if self.bytes() > PLENTY { 0 } else { IDLE };
        for old in self.pool.extract_if(.., |s| s.used + idle < self.draw) {
            if let Some(i) = old.image {
                renderer.unregister_texture(i);
            }
        }
        self.pool.iter_mut().for_each(|s| s.busy = false);
        self.draw += 1;
    }
    /// How much graphics memory it's holding on to.
    pub fn bytes(&self) -> u64 {
        let one = |t: &wgpu::Texture| u64::from(t.width()) * u64::from(t.height()) * if t.format() == SOFT { 8 } else { 4 };
        self.pool.iter().map(|s| one(&s.texture)).sum()
    }

    fn take(&mut self, device: &wgpu::Device, (width, height): (u32, u32), format: wgpu::TextureFormat, scene: bool) -> usize {
        let found = self.pool.iter().position(|s| {
            !s.busy && s.scene == scene && s.texture.format() == format && (s.texture.width(), s.texture.height()) == (width, height)
        });
        let n = found.unwrap_or_else(|| {
            let usage = if scene { wgpu::TextureUsages::STORAGE_BINDING } else { wgpu::TextureUsages::RENDER_ATTACHMENT };
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("effect"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: usage | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            self.pool.push(Spare { texture, image: None, scene, used: 0, busy: false });
            self.pool.len() - 1
        });
        (self.pool[n].busy, self.pool[n].used) = (true, self.draw);
        n
    }

    /// Draws a scene and does everything in `looks` to it, first to last. The image that comes back
    /// is good until the next [`Effects::begin`].
    pub fn image(&mut self, (device, queue): (&wgpu::Device, &wgpu::Queue), renderer: &mut Renderer, scene: &Scene, base: vello::peniko::Color, at: &Place, looks: &[Look]) -> Result<ImageData, String> {
        let drawn = self.take(device, at.size, FINAL, true);
        let view = self.pool[drawn].texture.create_view(&Default::default());
        let params = vello::RenderParams { base_color: base, width: at.size.0, height: at.size.1, antialiasing_method: vello::AaConfig::Area };
        renderer.render_to_texture(device, queue, scene, &view, &params).map_err(|e| e.to_string())?;

        let mut work = Work { effects: self, device, commands: device.create_command_encoder(&Default::default()), at: *at };
        let mut now = work.pass("load", drawn, None, at.size, &[]);
        work.done(drawn);
        if at.whole && looks.iter().any(|l| reach(l, 1.0) > 0) {
            let m = at.to_pixels.m;
            let next = work.pass("extend", now, None, at.size, &[[m[0], m[2], m[4], 0.0], [m[1], m[3], m[5], 0.0]]);
            work.done(now);
            now = next;
        }
        for look in looks {
            let next = work.look(look, now);
            work.done(now);
            now = next;
        }
        let last = work.pass("finish", now, None, at.size, &[]);
        work.done(now);
        queue.submit([work.commands.finish()]);

        let spare = &mut self.pool[last];
        if let Some(image) = &spare.image {
            renderer.mark_override_image_dirty(image);
        }
        Ok(spare.image.get_or_insert_with(|| renderer.register_texture(spare.texture.clone())).clone())
    }
}

/// The passes for one group.
struct Work<'a> {
    effects: &'a mut Effects,
    device: &'a wgpu::Device,
    commands: wgpu::CommandEncoder,
    at: Place,
}

impl Work<'_> {
    /// Its texture can be used for something else after this.
    fn done(&mut self, n: usize) {
        self.effects.pool[n].busy = false;
    }

    fn pass(&mut self, name: &str, first: usize, second: Option<usize>, size: (u32, u32), with: &[Four]) -> usize {
        let out = self.effects.take(self.device, size, if name == "finish" { FINAL } else { SOFT }, false);
        let back = self.at.to_pixels.inverse().unwrap_or(geom::Affine::IDENTITY).m;
        let stage = [self.at.stage.0 as f32, self.at.stage.1 as f32, 0.0, 0.0];
        let more = |n: usize| with.get(n).copied().unwrap_or_default();
        let how = [[back[0], back[2], back[4], 0.0], [back[1], back[3], back[5], 0.0], stage, more(0), more(1), more(2), more(3)];
        let bytes: Vec<u8> = how.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        let how = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: &bytes, usage: wgpu::BufferUsages::UNIFORM });
        let e = &*self.effects;
        let view = |n: usize| e.pool[n].texture.create_view(&Default::default());
        let (one, two, target) = (view(first), view(second.unwrap_or(first)), view(out));
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &e.layout,
            entries: &[
                entry(0, wgpu::BindingResource::TextureView(&one)),
                entry(1, wgpu::BindingResource::TextureView(&two)),
                entry(2, wgpu::BindingResource::Sampler(&e.sampler)),
                entry(3, how.as_entire_binding()),
            ],
        });
        let target = wgpu::RenderPassColorAttachment {
            view: &target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
        };
        let mut pass = self.commands.begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[Some(target)], ..Default::default() });
        pass.set_pipeline(&e.passes[name]);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
        out
    }

    /// Blurs into a smaller texture, by a size on the stage. Also says how to get from pixels to
    /// places in it.
    fn blur(&mut self, from: usize, much: Vec2) -> (usize, [f32; 2]) {
        let mut size = self.at.size;
        // Each direction by itself: one that's hardly blurred can't lose any detail.
        let spread = much * (self.at.to_pixels.mean_scale() / 2.0);
        let (mut now, mut shrunk) = (from, Vec2::new(1.0, 1.0));
        loop {
            let by = |spread: f32, shrunk: f32, side: u32| if spread / shrunk > WIDEST && side > 8 { 2 } else { 1 };
            let (x, y) = (by(spread.x, shrunk.x, size.0), by(spread.y, shrunk.y, size.1));
            if (x, y) == (1, 1) {
                break;
            }
            let small = (size.0.div_ceil(x), size.1.div_ceil(y));
            let next = self.pass("shrink", now, None, small, &[[x as f32, y as f32, 0.0, 0.0]]);
            if now != from {
                self.done(now);
            }
            (now, size, shrunk) = (next, small, Vec2::new(shrunk.x * x as f32, shrunk.y * y as f32));
        }
        // Shrinking and growing again blur a little themselves.
        let left = |spread: f32, shrunk: f32| ((spread / shrunk).powi(2) - if shrunk > 1.0 { 0.25 } else { 0.0 }).max(0.01).sqrt();
        for with in [[1.0, 0.0, left(spread.x, shrunk.x), 0.0], [0.0, 1.0, left(spread.y, shrunk.y), 0.0]] {
            let next = self.pass("spread", now, None, size, &[with]);
            if now != from {
                self.done(now);
            }
            now = next;
        }
        (now, [1.0 / (shrunk.x * size.0 as f32), 1.0 / (shrunk.y * size.1 as f32)])
    }

    fn look(&mut self, look: &Look, from: usize) -> usize {
        let size = self.at.size;
        let scale = self.at.to_pixels.mean_scale();
        match *look {
            Look::Blur { size: much, edges } => {
                let (soft, part) = self.blur(from, much);
                let out = self.pass("soften", from, Some(soft), size, &[[part[0], part[1], 0.0, 0.0], [f32::from(u8::from(edges)), 0.0, 0.0, 0.0]]);
                self.done(soft);
                out
            }
            Look::Glow { size: much, strength, least } => {
                let b = [least, strength, 0.0, 0.0];
                let bright = self.pass("bright", from, None, size, &[[0.0; 4], b]);
                let (soft, part) = self.blur(bright, Vec2::new(much, much));
                self.done(bright);
                let out = self.pass("shine", from, Some(soft), size, &[[part[0], part[1], 0.0, 0.0], b]);
                self.done(soft);
                out
            }
            Look::Shadow { color, size: much, by, strength, inside, rest } => {
                let (soft, part) = self.blur(from, much);
                let with = [[part[0], part[1], by.x * scale, by.y * scale], [strength, f32::from(u8::from(inside)), remains(rest), 0.0], premultiplied(color)];
                let out = self.pass("shadow", from, Some(soft), size, &with);
                self.done(soft);
                out
            }
            Look::Bevel { light, dark, size: much, by, strength, inside, outside, rest } => {
                let (soft, part) = self.blur(from, much);
                let sides = [strength, f32::from(u8::from(inside)), remains(rest), f32::from(u8::from(outside))];
                let with = [[part[0], part[1], by.x * scale, by.y * scale], sides, premultiplied(light), premultiplied(dark)];
                let out = self.pass("bevel", from, Some(soft), size, &with);
                self.done(soft);
                out
            }
            Look::Color { brightness, contrast, saturation, warmth, hue } => {
                self.pass("recolor", from, None, size, &[[brightness, contrast, saturation, warmth], [hue.to_radians(), 0.0, 0.0, 0.0]])
            }
            Look::Tone(t) => {
                let ([a, b, c], [d, e, f]) = (t.times, t.plus);
                self.pass("tone", from, None, size, &[[a, b, c, 0.0], [d, e, f, 0.0]])
            }
            // A float holds whole numbers up to 16 million exactly.
            Look::Grain { strength, size: speck, seed } => self.pass("grain", from, None, size, &[[strength, speck, 0.0, 0.0], [(seed & 0xFF_FFFF) as f32, 0.0, 0.0, 0.0]]),
            Look::Vignette { strength, size: clear, softness } => self.pass("vignette", from, None, size, &[[strength, clear, softness, 0.0]]),
            Look::Fade(_) | Look::Arrive(_) | Look::Whole | Look::Masked { .. } | Look::Blend(_) => self.pass("load", from, None, size, &[]),
        }
    }
}
