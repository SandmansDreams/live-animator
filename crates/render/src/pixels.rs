//! Keeps painted drawings on the GPU. Only the tiles that have changed since the last time are sent,
//! so a stroke on a big drawing costs no more than one on a small drawing.

use engine::pixels::{Area, SIDE, corner};
use engine::{Id, Pixels};
use geom::{Affine, Rect};
use std::collections::HashMap;
use vello::Renderer;
use vello::peniko::ImageData;
use vello::wgpu;

/// Drawings that haven't been shown for this many draws give up their memory.
const IDLE: u64 = 60;
/// Drawings are cut to what's in view, in steps this big, so that moving the view a little doesn't
/// need everything to be sent again.
const STEP: i32 = 256;
/// The same while one is being painted, because it keeps growing.
const LIVE_STEP: i32 = 1024;
/// How many pixels of pictures Vello can hold at once, with some room left for everything else. It
/// leaves out whatever doesn't fit.
const ROOM: u64 = (crate::LARGEST as u64).pow(2) / 4 * 3;
/// The smallest a drawing gets shrunk, as one pixel for this many each way.
const SMALLEST: u32 = 16;

pub struct Sheets {
    module: wgpu::ShaderModule,
    /// By how much they shrink.
    shrink: HashMap<u32, wgpu::RenderPipeline>,
    slots: Vec<Slot>,
    draw: u64,
    /// How many pixels have been handed out for this draw.
    taken: u64,
}

struct Slot {
    drawing: Id,
    pixels: Pixels,
    area: Area,
    by: u32,
    source: wgpu::Texture,
    /// Where it's shrunk to, if it is.
    small: Option<wgpu::TextureView>,
    image: ImageData,
    used: u64,
}

/// A drawing that's ready to be drawn.
pub struct Sheet {
    pub image: ImageData,
    /// Turns places in the image into places among the drawing's pixels.
    pub place: Affine,
}

/// How much bigger something gets, in the direction where that's the most.
pub fn enlarged(at: &Affine) -> f32 {
    let [a, b, c, d, ..] = at.m;
    a.hypot(b).max(c.hypot(d))
}

impl Sheets {
    pub fn new(device: &wgpu::Device) -> Sheets {
        Sheets { module: device.create_shader_module(wgpu::include_wgsl!("pixels.wgsl")), shrink: HashMap::new(), slots: Vec::new(), draw: 0, taken: 0 }
    }

    /// Call before each drawing of the stage.
    pub fn begin(&mut self, renderer: &mut Renderer) {
        self.draw += 1;
        self.taken = 0;
        for old in self.slots.extract_if(.., |s| s.used + IDLE < self.draw) {
            renderer.unregister_texture(old.image);
        }
    }

    /// The part of a painted drawing that's in view. `at` turns its pixels into those of what's being
    /// drawn on, which is `size` big. `None` if none of it shows.
    #[expect(clippy::too_many_arguments, reason = "the first three are the GPU")]
    pub fn sheet(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, renderer: &mut Renderer, id: Id, pixels: &Pixels, at: &Affine, size: (u32, u32), live: bool) -> Option<Sheet> {
        let view = Rect::new(0.0, 0.0, size.0 as f32, size.1 as f32).transformed(&at.inverse()?).inflate(2.0);
        let area = stepped(&pixels.area()?.intersect(&Area::around(&view)), if live { LIVE_STEP } else { STEP })?;
        let scale = enlarged(at);
        let (w, h) = area.size();
        let most = device.limits().max_texture_dimension_2d.min(crate::LARGEST);
        let mut by = 1;
        while by < SMALLEST && scale * (by * 2) as f32 <= 1.0 {
            by *= 2;
        }
        // Less detail is better than leaving it out.
        while by < SMALLEST && (w.max(h) / by > most || u64::from(w / by) * u64::from(h / by) + self.taken > ROOM) {
            by *= 2;
        }
        if w.max(h) > device.limits().max_texture_dimension_2d {
            // Only if it's far bigger than any stage.
            return None;
        }
        self.taken += u64::from(w / by) * u64::from(h / by);
        let image = self.image(device, queue, renderer, id, pixels, &area, by);
        let place = Affine::translate(area.left as f32, area.top as f32).mul(&Affine::scale(by as f32, by as f32));
        Some(Sheet { image, place })
    }

    #[expect(clippy::too_many_arguments, reason = "the first three are the GPU")]
    fn image(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, renderer: &mut Renderer, id: Id, pixels: &Pixels, area: &Area, by: u32) -> ImageData {
        let fits = |s: &Slot| s.area == *area && s.by == by;
        if let Some(s) = self.slots.iter_mut().find(|s| s.drawing == id && fits(s)) {
            s.used = self.draw;
            return s.image.clone();
        }
        let same = |s: &Slot, spot| s.pixels.tile(spot).map(|t| t.id) == pixels.tile(spot).map(|t| t.id);
        // One that isn't in use now, with as much as possible of the same on it already.
        let free = self.slots.iter().enumerate().filter(|(_, s)| s.used < self.draw && fits(s));
        let n = free.min_by_key(|(_, s)| area.spots().filter(|p| !same(s, *p)).count()).map(|(n, _)| n);
        let n = n.unwrap_or_else(|| self.add(device, renderer, *area, by));
        let slot = &mut self.slots[n];
        let changed: Vec<_> = area.spots().filter(|p| !same(slot, *p)).collect();
        (slot.drawing, slot.pixels, slot.used) = (id, pixels.clone(), self.draw);
        if changed.is_empty() {
            return slot.image.clone();
        }
        renderer.mark_override_image_dirty(&slot.image);
        let (w, h) = area.size();
        let layout = |wide: u32| wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(wide * 4), rows_per_image: None };
        if changed.len() * 4 > area.spots().count() {
            queue.write_texture(slot.source.as_image_copy(), pixels.copy(area).as_flattened(), layout(w), wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
        } else {
            let side = SIDE as u32;
            for spot in changed {
                let (x, y) = corner(spot);
                let origin = wgpu::Origin3d { x: (x - area.left) as u32, y: (y - area.top) as u32, z: 0 };
                let block = pixels.tile(spot).map(|t| t.block());
                let bytes = block.as_ref().map_or(&[0; SIDE * SIDE * 4][..], |b| b.as_flattened());
                let to = wgpu::TexelCopyTextureInfo { origin, ..slot.source.as_image_copy() };
                queue.write_texture(to, bytes, layout(side), wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 });
            }
        }
        if let Some(small) = &slot.small {
            let pipeline = self.shrink.entry(by).or_insert_with(|| shrinker(device, &self.module, by));
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&slot.source.create_view(&Default::default())) }],
            });
            let mut commands = device.create_command_encoder(&Default::default());
            {
                let target = wgpu::RenderPassColorAttachment {
                    view: small,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                };
                let mut pass = commands.begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[Some(target)], ..Default::default() });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bind, &[]);
                pass.draw(0..3, 0..1);
            }
            queue.submit([commands.finish()]);
        }
        slot.image.clone()
    }

    fn add(&mut self, device: &wgpu::Device, renderer: &mut Renderer, area: Area, by: u32) -> usize {
        let make = |width, height, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("painted drawing"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage,
                view_formats: &[],
            })
        };
        let (w, h) = area.size();
        let source = make(w, h, wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING);
        let small = (by > 1).then(|| make(w / by, h / by, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC));
        let view = small.as_ref().map(|t| t.create_view(&Default::default()));
        let image = renderer.register_texture(small.unwrap_or_else(|| source.clone()));
        self.slots.push(Slot { drawing: Id(0), pixels: Pixels::default(), area, by, source, small: view, image, used: 0 });
        self.slots.len() - 1
    }
}

fn shrinker(device: &wgpu::Device, module: &wgpu::ShaderModule, by: u32) -> wgpu::RenderPipeline {
    let by = [("by", f64::from(by))];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("shrink"),
        layout: None,
        vertex: wgpu::VertexState { module, entry_point: None, compilation_options: Default::default(), buffers: &[] },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: None,
            compilation_options: wgpu::PipelineCompilationOptions { constants: &by, ..Default::default() },
            targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// An area made bigger, to the next whole step on every side. `None` if there's nothing in it.
fn stepped(a: &Area, step: i32) -> Option<Area> {
    let (down, up) = (|v: i32| v.div_euclid(step) * step, |v: i32| -(-v).div_euclid(step) * step);
    (!a.is_empty()).then(|| Area { left: down(a.left), top: down(a.top), right: up(a.right), bottom: up(a.bottom) })
}
