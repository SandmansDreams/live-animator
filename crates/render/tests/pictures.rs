//! Video and images on the stage, checked pixel by pixel.

use engine::*;
use filmcraft_color::{ColorInfo, Matrix, Primaries, Range, Transfer};
use filmcraft_frame::{Chroma, PixelData, VideoFrame};
use render::{Painter, View};
use std::sync::Arc;
use vello::wgpu;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    painter: Painter,
}
impl Gpu {
    fn new() -> Gpu {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let painter = Painter::new(&device).unwrap();
        Gpu { device, queue, painter }
    }
    /// Draws a picture and gives back its pixels.
    fn draw(&mut self, picture: &Picture, size: (u32, u32), frame: Option<&Arc<VideoFrame>>) -> Vec<[u8; 4]> {
        self.painter.draw(&self.device, &self.queue, picture, &View::whole(picture.stage, size), &|_, _| frame.cloned()).unwrap();
        let texture = self.painter.view().unwrap().texture().clone();
        let row = (size.0 * 4).next_multiple_of(256);
        let usage = wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: u64::from(row * size.1), usage, mapped_at_creation: false });
        let mut c = self.device.create_command_encoder(&Default::default());
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
        c.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, texture.size());
        self.queue.submit([c.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = buffer.slice(..).get_mapped_range().unwrap().to_vec();
        data.chunks(row as usize).flat_map(|r| r[..size.0 as usize * 4].as_chunks::<4>().0.to_vec()).collect()
    }
}

fn stage(stage: (u32, u32), drawings: Vec<Placed>) -> Picture {
    Picture { stage, background: Color::WHITE, palette: Arc::default(), drawings }
}
fn still(size: (u32, u32), shapes: Vec<Shape>) -> Placed {
    let still = Still { media: Id(5), at: Tick::ZERO, size, place: geom::Affine::IDENTITY };
    Placed::new(Arc::new(Drawing::of_still(still).with(shapes)), geom::Affine::IDENTITY, Id(1))
}
fn frame(size: (u32, u32), data: PixelData, color: ColorInfo) -> Arc<VideoFrame> {
    Arc::new(VideoFrame { width: size.0, height: size.1, data, color, par: (1, 1), pts: filmcraft_time::Tick(0) })
}
/// Blocks of different colors, as Y'CbCr samples out of 255.
fn blocks(n: u32) -> [u8; 3] {
    [[180, 128, 128], [81, 90, 240], [145, 54, 34], [41, 240, 110], [235, 128, 128], [16, 128, 128], [120, 160, 90], [90, 100, 170]][n as usize % 8]
}

#[test]
fn every_kind_of_video_comes_out_the_right_color() {
    let mut gpu = Gpu::new();
    let size = (64, 32);
    let info = |matrix, range| ColorInfo { matrix, transfer: Transfer::Bt709, primaries: Primaries::Bt709, range };
    let limited = info(Matrix::Bt709, Range::Limited);
    for (name, chroma, bits, color) in [
        ("8-bit 4:2:0", Chroma::C420, 8, limited),
        ("8-bit 4:2:2", Chroma::C422, 8, limited),
        ("8-bit 4:4:4", Chroma::C444, 8, limited),
        ("10-bit", Chroma::C420, 10, limited),
        ("old television", Chroma::C420, 8, info(Matrix::Bt601, Range::Limited)),
        ("full range", Chroma::C420, 8, info(Matrix::Bt709, Range::Full)),
    ] {
        let (sx, sy) = chroma.shifts();
        let plane = |c: usize, sx: u32, sy: u32| -> Vec<u8> {
            (0..size.1 >> sy).flat_map(|y| (0..size.0 >> sx).map(move |x| blocks((x << sx) / 16 + ((y << sy) / 16) * 4)[c])).collect()
        };
        let planes = [plane(0, 0, 0), plane(1, sx, sy), plane(2, sx, sy)];
        let data = if bits == 8 {
            PixelData::Yuv8 { planes: planes.map(Arc::new), chroma, alpha: None }
        } else {
            PixelData::Yuv16 { planes: planes.map(|p| Arc::new(p.iter().map(|v| u16::from(*v) << (bits - 8)).collect())), chroma, bits, alpha: None }
        };
        let f = frame(size, data, color);
        let want = f.to_rgba8();
        let got = gpu.draw(&stage(size, vec![still(size, vec![])]), size, Some(&f));
        for block in 0..8u32 {
            // The middle of each block, away from where colors blend.
            let n = ((block / 4 * 16 + 8) * size.0 + block % 4 * 16 + 8) as usize;
            let want = &want[n * 4..n * 4 + 3];
            let off = got[n][..3].iter().zip(want).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(off <= 3, "{name}, block {block}: {:?} should be {want:?}", got[n]);
        }
    }
}

#[test]
fn bright_video_from_phones_looks_natural() {
    let mut gpu = Gpu::new();
    let size = (32, 32);
    let color = |transfer| ColorInfo { matrix: Matrix::Bt2020Ncl, transfer, primaries: Primaries::Bt2020, range: Range::Limited };
    let gray = |signal: f32, transfer| {
        let y = (64.0 + signal * 876.0).round() as u16;
        let planes = [Arc::new(vec![y; 1024]), Arc::new(vec![512; 256]), Arc::new(vec![512; 256])];
        frame(size, PixelData::Yuv16 { planes, chroma: Chroma::C420, bits: 10, alpha: None }, color(transfer))
    };
    let mut shade = |f: Arc<VideoFrame>| gpu.draw(&stage(size, vec![still(size, vec![])]), size, Some(&f))[500];
    for transfer in [Transfer::Hlg, Transfer::Pq] {
        let steps: Vec<[u8; 4]> = (0..=10).map(|n| shade(gray(n as f32 / 10.0, transfer))).collect();
        assert!(steps.iter().all(|c| c[0].abs_diff(c[1]) <= 2 && c[1].abs_diff(c[2]) <= 2), "gray isn't gray: {steps:?}");
        assert!(steps.is_sorted_by_key(|c| c[0]) && steps[0][0] < 3 && steps[10][0] >= 250, "{steps:?}");
    }
    // White paper in both kinds comes out nearly white.
    for (signal, transfer) in [(0.75, Transfer::Hlg), (0.58, Transfer::Pq)] {
        let c = shade(gray(signal, transfer))[0];
        assert!((215..=250).contains(&c), "{transfer:?}: {c}");
    }
}

#[test]
fn drawings_go_over_video_and_video_over_the_background() {
    let mut gpu = Gpu::new();
    let size = (64, 64);
    let rgba = |c: [u8; 4], (w, h): (u32, u32)| frame((w, h), PixelData::Rgba8(Arc::new(c.repeat((w * h) as usize))), ColorInfo::SRGB_FULL);
    let square = |x: f32, c: [u8; 4]| Shape::fill(geom::Path::rect(x, 20.0, 20.0, 20.0), Paint::Color(Color(c)));
    let mut p = still((32, 32), vec![square(4.0, [0, 0, 255, 255])]);
    p.at = geom::Affine::translate(16.0, 16.0);
    let at = |v: &[[u8; 4]], x: usize, y: usize| v[y * 64 + x];
    let green = rgba([0, 200, 0, 255], (32, 32));
    let v = gpu.draw(&stage(size, vec![p.clone()]), size, Some(&green));
    assert_eq!((at(&v, 5, 5), at(&v, 20, 20), at(&v, 30, 45)), ([255; 4], [0, 200, 0, 255], [0, 0, 255, 255]));
    // Half see-through, from the picture and from the layer.
    let half = rgba([0, 0, 0, 128], (32, 32));
    assert!(at(&gpu.draw(&stage(size, vec![p.clone()]), size, Some(&half)), 20, 20)[0].abs_diff(127) <= 1);
    let faded = Placed { alpha: 0.5, ..p.clone() };
    assert!(at(&gpu.draw(&stage(size, vec![faded]), size, Some(&green)), 20, 20)[0].abs_diff(127) <= 1);
    // The eraser shows the picture under the drawing, and doesn't rub that out too.
    let cut = Placed { cut: Some(Arc::new(geom::Path::rect(0.0, 0.0, 32.0, 32.0))), ..p.clone() };
    let v = gpu.draw(&stage(size, vec![cut]), size, Some(&green));
    assert_eq!((at(&v, 30, 45), at(&v, 20, 20)), ([0, 200, 0, 255], [0, 200, 0, 255]));
    // Nothing to show yet: a gray stand-in, not a crash.
    let v = gpu.draw(&stage(size, vec![p]), size, None);
    assert!(at(&v, 20, 20)[0] < 230 && at(&v, 20, 20)[0] > 128);
}

#[test]
fn fine_detail_shown_small_is_averaged_and_not_dropped() {
    let mut gpu = Gpu::new();
    // Every other column black and white, which should shrink to an even gray.
    let (w, h) = (1024u32, 512u32);
    let data: Vec<u8> = (0..w * h).flat_map(|n| if n % 2 == 0 { [255u8; 4] } else { [0, 0, 0, 255] }).collect();
    let f = frame((w, h), PixelData::Rgba8(Arc::new(data)), ColorInfo::SRGB_FULL);
    for by in [2, 4, 8] {
        let size = (w / by, h / by);
        let v = gpu.draw(&stage((w, h), vec![still((w, h), vec![])]), size, Some(&f));
        let middle = &v[(size.0 * size.1 / 2) as usize..][..20];
        assert!(middle.iter().all(|c| c[0].abs_diff(127) < 8), "at 1/{by}: {middle:?}");
    }
}
