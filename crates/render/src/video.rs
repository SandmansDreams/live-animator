//! Gets decoded pictures onto the GPU as ordinary color, ready for Vello to draw.

use filmcraft_color::{Matrix, Primaries, Range, Transfer};
use filmcraft_frame::{PixelData, VideoFrame};
use std::sync::Arc;
use vello::Renderer;
use vello::peniko::ImageData;
use vello::wgpu::{self, util::DeviceExt};

/// Pictures that haven't been drawn for this many draws give up their memory.
const IDLE: u64 = 60;

pub struct Pictures {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    /// Stands in for the planes a picture doesn't have.
    blank: wgpu::TextureView,
    slots: Vec<Slot>,
    draw: u64,
}

struct Slot {
    frame: Arc<VideoFrame>,
    size: (u32, u32),
    image: ImageData,
    view: wgpu::TextureView,
    planes: Vec<wgpu::Texture>,
    used: u64,
}

fn texture(device: &wgpu::Device, (width, height): (u32, u32), format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("picture"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

/// One plane of a picture: its size, format and bytes.
struct Plane<'a> {
    size: (u32, u32),
    format: wgpu::TextureFormat,
    bytes: std::borrow::Cow<'a, [u8]>,
}

impl Pictures {
    pub fn new(device: &wgpu::Device) -> Pictures {
        let module = device.create_shader_module(wgpu::include_wgsl!("video.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("picture"),
            layout: None,
            vertex: wgpu::VertexState { module: &module, entry_point: None, compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let linear = wgpu::FilterMode::Linear;
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: linear, min_filter: linear, ..Default::default() });
        let blank = texture(device, (1, 1), wgpu::TextureFormat::R8Unorm, wgpu::TextureUsages::TEXTURE_BINDING);
        Pictures { pipeline, sampler, blank: blank.create_view(&Default::default()), slots: Vec::new(), draw: 0 }
    }

    /// Call before each drawing of the stage.
    pub fn begin(&mut self, renderer: &mut Renderer) {
        self.draw += 1;
        for old in self.slots.extract_if(.., |s| s.used + IDLE < self.draw) {
            renderer.unregister_texture(old.image);
        }
    }

    /// The image for a picture that's shown `scale` times its real size.
    pub fn image(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, renderer: &mut Renderer, frame: &Arc<VideoFrame>, scale: f32) -> ImageData {
        let (w, h) = (frame.width.max(1), frame.height.max(1));
        // Half the size, or a quarter and so on, as long as that's still enough detail.
        let mut shrink = 1;
        let most = device.limits().max_texture_dimension_2d.min(4096);
        while (scale * (shrink * 2) as f32 <= 1.0 && shrink < 16 && w.min(h) / (shrink * 2) >= 16) || w.max(h) / shrink > most {
            shrink *= 2;
        }
        let size = ((w / shrink).max(1), (h / shrink).max(1));
        if let Some(s) = self.slots.iter_mut().find(|s| Arc::ptr_eq(&s.frame, frame) && s.size == size) {
            s.used = self.draw;
            return s.image.clone();
        }
        let Some((planes, how)) = planes(frame, shrink) else { return self.unreadable(device, renderer, frame, size) };
        // Reuse one from an earlier drawing that's the same shape, or else make another.
        let same = |s: &Slot| {
            s.used < self.draw
                && s.size == size
                && s.planes.len() == planes.len()
                && s.planes.iter().zip(&planes).all(|(t, p)| (t.width(), t.height()) == p.size && t.format() == p.format)
        };
        let n = self.slots.iter().position(same).unwrap_or_else(|| {
            let up = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
            self.add(device, renderer, frame, size, planes.iter().map(|p| texture(device, p.size, p.format, up)).collect())
        });
        let slot = &mut self.slots[n];
        (slot.frame, slot.used) = (frame.clone(), self.draw);
        renderer.mark_override_image_dirty(&slot.image);
        for (t, p) in slot.planes.iter().zip(&planes) {
            let row = p.size.0 * p.format.block_copy_size(None).unwrap_or(1);
            if p.bytes.len() >= row as usize * p.size.1 as usize {
                let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
                queue.write_texture(t.as_image_copy(), &p.bytes, layout, t.size());
            }
        }
        let how = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: &how, usage: wgpu::BufferUsages::UNIFORM });
        let views: Vec<wgpu::TextureView> = slot.planes.iter().map(|t| t.create_view(&Default::default())).collect();
        let view = |n: usize| wgpu::BindingResource::TextureView(views.get(n).unwrap_or(&self.blank));
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                entry(0, view(0)),
                entry(1, view(1)),
                entry(2, view(2)),
                entry(3, view(3)),
                entry(4, wgpu::BindingResource::Sampler(&self.sampler)),
                entry(5, how.as_entire_binding()),
            ],
        });
        let mut commands = device.create_command_encoder(&Default::default());
        {
            let target = wgpu::RenderPassColorAttachment {
                view: &slot.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
            };
            let mut pass = commands.begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[Some(target)], ..Default::default() });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([commands.finish()]);
        slot.image.clone()
    }

    fn add(&mut self, device: &wgpu::Device, renderer: &mut Renderer, frame: &Arc<VideoFrame>, size: (u32, u32), planes: Vec<wgpu::Texture>) -> usize {
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let target = texture(device, size, wgpu::TextureFormat::Rgba8Unorm, usage);
        let view = target.create_view(&Default::default());
        let image = renderer.register_texture(target);
        self.slots.push(Slot { frame: frame.clone(), size, image, view, planes, used: self.draw });
        self.slots.len() - 1
    }

    /// An empty image, for a picture whose pixels can't be got at.
    fn unreadable(&mut self, device: &wgpu::Device, renderer: &mut Renderer, frame: &Arc<VideoFrame>, size: (u32, u32)) -> ImageData {
        let n = self.add(device, renderer, frame, size, Vec::new());
        self.slots[n].image.clone()
    }
}

/// A picture's planes, and the instructions for turning them into color.
fn planes(frame: &VideoFrame, taps: u32) -> Option<(Vec<Plane<'_>>, Vec<u8>)> {
    let size = (frame.width.max(1), frame.height.max(1));
    let (r8, rg8, rgba8) = (wgpu::TextureFormat::R8Unorm, wgpu::TextureFormat::Rg8Unorm, wgpu::TextureFormat::Rgba8Unorm);
    let (planes, bits, alpha) = match &frame.data {
        PixelData::Rgba8(p) => (vec![Plane { size, format: rgba8, bytes: p.as_slice().into() }], None, false),
        PixelData::Yuv8 { planes, chroma, alpha } => {
            let small = small(size, chroma.shifts());
            let all = planes.iter().zip([size, small, small]).chain(alpha.iter().map(|a| (a, size)));
            (all.map(|(p, size)| Plane { size, format: r8, bytes: p.as_slice().into() }).collect(), Some(8), alpha.is_some())
        }
        PixelData::Yuv16 { planes, chroma, bits, alpha } => {
            let small = small(size, chroma.shifts());
            let all = planes.iter().zip([size, small, small]).chain(alpha.iter().map(|a| (a, size)));
            let bytes = |p: &[u16]| p.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
            (all.map(|(p, size)| Plane { size, format: rg8, bytes: bytes(p).into() }).collect(), Some(*bits), alpha.is_some())
        }
        PixelData::RgbaF32(_) => (vec![Plane { size, format: rgba8, bytes: frame.to_rgba8().into() }], None, false),
        PixelData::Nv12(_) => return None,
    };
    Some((planes, instructions(frame, bits, alpha, taps)))
}

fn small((w, h): (u32, u32), (x, y): (u32, u32)) -> (u32, u32) {
    (w.div_ceil(1 << x), h.div_ceil(1 << y))
}

/// Laid out as `How` in the shader.
fn instructions(frame: &VideoFrame, bits: Option<u32>, alpha: bool, taps: u32) -> Vec<u8> {
    let c = &frame.color;
    let peak = f64::from((1u32 << bits.unwrap_or(8)) - 1);
    // Where black, white and the colors sit among the values a sample can have.
    let step = f64::from(1u32 << (bits.unwrap_or(8) - 8));
    let (black, tall, wide) = match c.range {
        Range::Limited => (16.0 * step / peak, 219.0 * step / peak, 224.0 * step / peak),
        Range::Full => (0.0, 1.0, 1.0),
    };
    let middle = 128.0 * step / peak;
    let (kr, kb) = match c.matrix {
        Matrix::Bt601 => (0.299, 0.114),
        Matrix::Bt709 => (0.2126, 0.0722),
        Matrix::Bt2020Ncl => (0.2627, 0.0593),
    };
    let kg = 1.0 - kr - kb;
    let row = |u: f64, v: f64| [1.0 / tall, u / wide, v / wide, -black / tall - (u + v) * middle / wide];
    let red = row(0.0, 2.0 * (1.0 - kr));
    let green = row(-2.0 * kb * (1.0 - kb) / kg, -2.0 * kr * (1.0 - kr) / kg);
    let blue = row(2.0 * (1.0 - kb), 0.0);
    let from_primaries: [[f64; 4]; 3] = match c.primaries {
        Primaries::Bt2020 => [[1.6605, -0.5876, -0.0728, 0.0], [-0.1246, 1.1329, -0.0083, 0.0], [-0.0182, -0.1006, 1.1187, 0.0]],
        Primaries::P3D65 => [[1.2249, -0.2247, 0.0, 0.0], [-0.0420, 1.0419, 0.0, 0.0], [-0.0197, -0.0786, 1.0979, 0.0]],
        // The old television colors are so close to today's that nobody converts them.
        Primaries::Bt709 | Primaries::Bt601_625 | Primaries::Bt601_525 => [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]],
    };
    let is_rgb = bits.is_none();
    let curve: u32 = match c.transfer {
        // Those are already ordinary color.
        _ if is_rgb => 0,
        Transfer::Bt709 | Transfer::Srgb => 0,
        Transfer::Hlg => 1,
        Transfer::Pq => 2,
        Transfer::Linear => 3,
    };
    let linear = !is_rgb && (curve != 0 || matches!(c.primaries, Primaries::Bt2020 | Primaries::P3D65));
    let mut out: Vec<u8> = Vec::with_capacity(128);
    for r in [red, green, blue].iter().chain(&from_primaries) {
        r.iter().for_each(|v| out.extend((*v as f32).to_le_bytes()));
    }
    for v in [curve, u32::from(linear), u32::from(bits.is_some_and(|b| b > 8)), taps.div_ceil(2)] {
        out.extend(v.to_le_bytes());
    }
    out.extend((peak as f32 / 255.0).to_le_bytes());
    out.extend(u32::from(is_rgb).to_le_bytes());
    out.extend(u32::from(alpha).to_le_bytes());
    out.extend([0; 4]);
    out
}
