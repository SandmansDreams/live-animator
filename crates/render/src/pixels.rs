//! Keeps painted drawings on the GPU. Only the tiles that have changed since the last time are sent,
//! so a stroke on a big drawing costs no more than one on a small drawing.

use engine::pixels::{Area, SIDE, Spot, corner};
use engine::{Id, Pixels};
use geom::{Affine, Rect};
use std::collections::{BTreeMap, HashMap};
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
/// The smallest a drawing gets shrunk, as one pixel for this many each way. A tile still has to come
/// out as a whole number of pixels.
const SMALLEST: u32 = SIDE as u32;
/// Drawings are shrunk in pieces of up to this size, so it doesn't matter how big they are.
const PIECE: i32 = 2048;

pub struct Sheets {
    module: wgpu::ShaderModule,
    /// By how much they shrink.
    shrink: HashMap<u32, wgpu::RenderPipeline>,
    /// Where each piece goes before it's shrunk.
    piece: Option<wgpu::Texture>,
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
    /// Shrunk, unless `by` is 1.
    texture: wgpu::Texture,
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
        Sheets { module: device.create_shader_module(wgpu::include_wgsl!("pixels.wgsl")), shrink: HashMap::new(), piece: None, slots: Vec::new(), draw: 0, taken: 0 }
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
        if w.max(h) / by > most {
            // Only if it's as big as a hundred stages.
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
        // One that isn't in use now, with as much as possible of the same on it already.
        let free = self.slots.iter().enumerate().filter(|(_, s)| s.used < self.draw && fits(s));
        let n = free.min_by_key(|(_, s)| changed(&s.pixels, pixels, area).len()).map(|(n, _)| n);
        let n = n.unwrap_or_else(|| self.add(device, renderer, *area, by));
        let slot = &mut self.slots[n];
        let changed = changed(&slot.pixels, pixels, area);
        (slot.drawing, slot.pixels, slot.used) = (id, pixels.clone(), self.draw);
        if changed.is_empty() {
            return slot.image.clone();
        }
        renderer.mark_override_image_dirty(&slot.image);
        let send = |to: wgpu::TexelCopyTextureInfo, part: &Area| {
            let (width, height) = part.size();
            let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None };
            queue.write_texture(to, pixels.copy(part).as_flattened(), layout, wgpu::Extent3d { width, height, depth_or_array_layers: 1 });
        };
        let inside = |part: &Area| ((part.left - area.left) as u32, (part.top - area.top) as u32);
        if by == 1 {
            for strip in strips(&changed, area) {
                let (x, y) = inside(&strip);
                send(wgpu::TexelCopyTextureInfo { origin: wgpu::Origin3d { x, y, z: 0 }, ..slot.texture.as_image_copy() }, &strip);
            }
            return slot.image.clone();
        }
        let piece = self.piece.get_or_insert_with(|| {
            texture(device, (PIECE as u32, PIECE as u32), wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING)
        });
        let pipeline = self.shrink.entry(by).or_insert_with(|| shrinker(device, &self.module, by));
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&piece.create_view(&Default::default())) }],
        });
        let small = slot.texture.create_view(&Default::default());
        for part in pieces(&changed, area) {
            let ((x, y), (w, h)) = (inside(&part), part.size());
            // The shader looks for it at the same place, counting from where a whole piece would start.
            let origin = wgpu::Origin3d { x: x % PIECE as u32, y: y % PIECE as u32, z: 0 };
            send(wgpu::TexelCopyTextureInfo { origin, ..piece.as_image_copy() }, &part);
            let mut commands = device.create_command_encoder(&Default::default());
            {
                // What's around it stays as it is.
                let target = wgpu::RenderPassColorAttachment {
                    view: &small,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                };
                let mut pass = commands.begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[Some(target)], ..Default::default() });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bind, &[]);
                pass.set_scissor_rect(x / by, y / by, w / by, h / by);
                pass.draw(0..3, 0..1);
            }
            // Before the next piece takes its place.
            queue.submit([commands.finish()]);
        }
        slot.image.clone()
    }

    fn add(&mut self, device: &wgpu::Device, renderer: &mut Renderer, area: Area, by: u32) -> usize {
        let (w, h) = area.size();
        let how = if by == 1 { wgpu::TextureUsages::COPY_DST } else { wgpu::TextureUsages::RENDER_ATTACHMENT };
        let texture = texture(device, (w / by, h / by), how | wgpu::TextureUsages::COPY_SRC);
        let image = renderer.register_texture(texture.clone());
        self.slots.push(Slot { drawing: Id(0), pixels: Pixels::default(), area, by, texture, image, used: 0 });
        self.slots.len() - 1
    }
}

fn texture(device: &wgpu::Device, (width, height): (u32, u32), usage: wgpu::TextureUsages) -> wgpu::Texture {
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
}

/// The tiles in an area that aren't the same in both, row by row and from left to right. Only looks
/// at tiles that have paint, because an area can be far bigger than what's painted in it.
fn changed(was: &Pixels, now: &Pixels, area: &Area) -> Vec<Spot> {
    let side = SIDE as i32;
    let (columns, rows) = (area.left.div_euclid(side)..=(area.right - 1).div_euclid(side), area.top.div_euclid(side)..=(area.bottom - 1).div_euclid(side));
    let new = now.tiles().filter(|(s, t)| was.tile(*s).is_none_or(|o| o.id != t.id));
    let gone = was.tiles().filter(|(s, _)| now.tile(*s).is_none());
    let mut all: Vec<Spot> = new.chain(gone).map(|(s, _)| s).filter(|(x, y)| columns.contains(x) && rows.contains(y)).collect();
    all.sort_unstable_by_key(|(x, y)| (*y, *x));
    all
}

/// The tiles that have changed, cut up so that each part is within one piece, counting pieces from
/// the area's corner.
fn pieces(changed: &[Spot], area: &Area) -> Vec<Area> {
    let mut by_piece: BTreeMap<(i32, i32), Vec<Spot>> = BTreeMap::new();
    for spot in changed {
        let (x, y) = corner(*spot);
        by_piece.entry(((y - area.top).div_euclid(PIECE), (x - area.left).div_euclid(PIECE))).or_default().push(*spot);
    }
    by_piece.values().flat_map(|spots| strips(spots, area)).collect()
}

/// The tiles that have changed, as a few bigger pieces, because sending many small ones is slow. Each
/// is as wide as the tiles in its rows need, and rows that need nearly the same go together.
fn strips(changed: &[Spot], area: &Area) -> Vec<Area> {
    let side = SIDE as i32;
    let mut all: Vec<Area> = Vec::new();
    // They come row by row, and from left to right.
    for row in changed.chunk_by(|a, b| a.1 == b.1) {
        let (Some(first), Some(last)) = (row.first(), row.last()) else { continue };
        let ((left, top), (right, _)) = (corner(*first), corner(*last));
        let new = Area { left, top, right: right + side, bottom: top + side }.intersect(area);
        match all.last_mut() {
            Some(a) if a.bottom == new.top && (a.left - new.left).abs() + (a.right - new.right).abs() <= side * 4 => *a = a.union(&new),
            _ => all.push(new),
        }
    }
    all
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
