//! Draws pictures without a window and gives back their pixels, for exports.

use crate::{Find, Painter, View};
use engine::Picture;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, channel};
use vello::wgpu;

pub struct Studio {
    device: wgpu::Device,
    queue: wgpu::Queue,
    painter: Painter,
    /// Drawn, with their pixels still on the way back. The oldest is first.
    coming: VecDeque<Shot>,
    /// Buffers to use again.
    spare: Vec<wgpu::Buffer>,
}

struct Shot {
    buffer: wgpu::Buffer,
    size: (u32, u32),
    ready: Receiver<Result<(), wgpu::BufferAsyncError>>,
}

/// Rows are this many bytes, or a multiple of it.
fn row(width: u32) -> u32 {
    (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
}

impl Studio {
    pub fn new() -> Result<Studio, String> {
        let instance = wgpu::Instance::default();
        let ask = wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() };
        let adapter = pollster::block_on(instance.request_adapter(&ask)).map_err(|e| e.to_string())?;
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).map_err(|e| e.to_string())?;
        let painter = Painter::new(&device)?;
        Ok(Studio { device, queue, painter, coming: VecDeque::new(), spare: Vec::new() })
    }

    /// The widest and tallest picture it can make.
    pub fn largest(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d.min(crate::LARGEST)
    }

    /// Starts drawing the whole stage at a size. The pixels come from [`Studio::receive`].
    pub fn send(&mut self, picture: &Picture, size: (u32, u32), find: Find) -> Result<(), String> {
        self.painter.draw(&self.device, &self.queue, picture, &View::whole(picture.stage, size), find)?;
        let Some(texture) = self.painter.view().map(|v| v.texture().clone()) else { return Err("Nothing was drawn.".into()) };
        let bytes = u64::from(row(size.0)) * u64::from(size.1);
        let usual = self.spare.iter().position(|b| b.size() == bytes).map(|n| self.spare.swap_remove(n));
        let buffer = usual.unwrap_or_else(|| {
            self.spare.clear();
            let usage = wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ;
            self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("export"), size: bytes, usage, mapped_at_creation: false })
        });
        let mut commands = self.device.create_command_encoder(&Default::default());
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row(size.0)), rows_per_image: None };
        commands.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, texture.size());
        self.queue.submit([commands.finish()]);
        let (done, ready) = channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = done.send(r);
        });
        self.coming.push_back(Shot { buffer, size, ready });
        Ok(())
    }

    /// How many pictures are on the way.
    pub fn coming(&self) -> usize {
        self.coming.len()
    }

    /// Waits for the oldest picture that was sent. Each pixel is red, green, blue and how solid it
    /// is, with the color not dimmed where it's see-through.
    pub fn receive(&mut self) -> Result<Vec<u8>, String> {
        let shot = self.coming.pop_front().ok_or("Nothing was sent.")?;
        loop {
            if let Ok(done) = shot.ready.try_recv() {
                done.map_err(|e| e.to_string())?;
                break;
            }
            self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        }
        let wide = shot.size.0 as usize * 4;
        let mut out = Vec::with_capacity(wide * shot.size.1 as usize);
        {
            let mapped = shot.buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
            for line in mapped.chunks(row(shot.size.0) as usize) {
                out.extend_from_slice(&line[..wide]);
            }
        }
        shot.buffer.unmap();
        self.spare.push(shot.buffer);
        Ok(out)
    }

    /// Draws one picture and waits for it. Nothing else may be on the way.
    pub fn draw(&mut self, picture: &Picture, size: (u32, u32), find: Find) -> Result<Vec<u8>, String> {
        self.send(picture, size, find)?;
        self.receive()
    }
}
