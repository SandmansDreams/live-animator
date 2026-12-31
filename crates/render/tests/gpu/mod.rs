//! Draws pictures and reads the pixels back.
#![allow(dead_code)]

use engine::Picture;
use filmcraft_frame::VideoFrame;
use render::{Painter, View};
use std::sync::Arc;
use vello::wgpu;

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    painter: Painter,
}
impl Gpu {
    pub fn new() -> Gpu {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let painter = Painter::new(&device).unwrap();
        Gpu { device, queue, painter }
    }
    pub fn effect_memory(&self) -> u64 {
        self.painter.effect_memory()
    }
    /// Draws a picture and waits until it's really finished.
    pub fn finish(&mut self, picture: &Picture, view: &View, frame: Option<&Arc<VideoFrame>>) {
        self.painter.draw(&self.device, &self.queue, picture, view, &|_, _| frame.cloned()).unwrap();
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    }
    /// Draws a picture and gives back its pixels.
    pub fn draw(&mut self, picture: &Picture, size: (u32, u32), frame: Option<&Arc<VideoFrame>>) -> Vec<[u8; 4]> {
        self.show(picture, &View::whole(picture.stage, size), frame)
    }
    pub fn show(&mut self, picture: &Picture, view: &View, frame: Option<&Arc<VideoFrame>>) -> Vec<[u8; 4]> {
        let size = view.size;
        self.painter.draw(&self.device, &self.queue, picture, view, &|_, _| frame.cloned()).unwrap();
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
