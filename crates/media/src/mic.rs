//! Records the microphone to a WAV file.

use crate::lock;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub struct Mic {
    stream: cpal::Stream,
    path: PathBuf,
    writer: Option<JoinHandle<std::io::Result<u64>>>,
    /// When the first sample was made, and the loudest lately.
    heard: Arc<Mutex<(Option<Instant>, f32)>>,
}

impl Mic {
    /// Starts recording to a new file.
    pub fn start(path: &Path) -> Result<Mic, String> {
        const NONE: &str = "There's no microphone, or Live Animator isn't allowed to use it.";
        let device = cpal::default_host().default_input_device().ok_or(NONE)?;
        let config = device.default_input_config().map_err(|_| NONE)?;
        let (rate, channels) = (config.sample_rate(), config.channels());
        let file = File::create(path).map_err(|e| format!("The recording can't be saved. {e}"))?;
        let heard = Arc::new(Mutex::new((None, 0.0f32)));
        let (send, blocks) = channel::<Vec<f32>>();
        let seen = heard.clone();
        let hear = move |data: &[f32], info: &cpal::InputCallbackInfo| {
            let times = info.timestamp();
            let loudest = data.iter().fold(0.0f32, |a, v| a.max(v.abs()));
            if let Ok(mut h) = seen.try_lock() {
                h.0.get_or_insert_with(|| Instant::now() - times.callback.duration_since(times.capture));
                h.1 = loudest.max(h.1 * 0.8);
            }
            let _ = send.send(data.to_vec());
        };
        let stream = device.build_input_stream(config.config(), hear, |_| {}, None).map_err(|_| NONE)?;
        stream.play().map_err(|_| NONE)?;
        // Most microphones have one channel. More than two is unusual, and only the first two count.
        let keep = channels.min(2);
        let writer = std::thread::spawn(move || write_wav(file, &blocks, rate, usize::from(channels.max(1)), usize::from(keep.max(1))));
        Ok(Mic { stream, path: path.to_owned(), writer: Some(writer), heard })
    }

    /// When the first sample was made.
    pub fn began(&self) -> Option<Instant> {
        lock(&self.heard).0
    }
    /// How loud it is now, from 0 to 1.
    pub fn level(&self) -> f32 {
        lock(&self.heard).1
    }

    /// Finishes the file. `None` if nothing was recorded.
    pub fn stop(mut self) -> Result<Option<PathBuf>, String> {
        let _ = self.stream.pause();
        let (path, writer) = (self.path.clone(), self.writer.take());
        // Dropping the stream closes the channel, which ends the writer.
        drop(self);
        let wrote = writer.and_then(|w| w.join().ok()).ok_or("The recording couldn't be finished.")?.map_err(|e| format!("The recording couldn't be saved. {e}"))?;
        if wrote == 0 {
            let _ = std::fs::remove_file(&path);
            return Ok(None);
        }
        Ok(Some(path))
    }
}

/// Writes 32-bit samples as they arrive. The sizes at the top are kept up to date, so a recording
/// cut off by a crash still opens.
fn write_wav(file: File, blocks: &Receiver<Vec<f32>>, rate: u32, channels: usize, keep: usize) -> std::io::Result<u64> {
    let mut out = BufWriter::new(file);
    out.write_all(&header(0, rate, keep as u16))?;
    let mut bytes = 0u64;
    let mut noted = Instant::now();
    while let Ok(block) = blocks.recv() {
        for frame in block.chunks_exact(channels) {
            for v in &frame[..keep] {
                out.write_all(&v.to_le_bytes())?;
            }
            bytes += keep as u64 * 4;
        }
        if noted.elapsed() > Duration::from_secs(1) {
            noted = Instant::now();
            note_size(&mut out, bytes, rate, keep as u16)?;
        }
    }
    note_size(&mut out, bytes, rate, keep as u16)?;
    Ok(bytes)
}

fn note_size(out: &mut BufWriter<File>, bytes: u64, rate: u32, channels: u16) -> std::io::Result<()> {
    out.seek(SeekFrom::Start(0))?;
    out.write_all(&header(bytes, rate, channels))?;
    out.seek(SeekFrom::End(0))?;
    out.flush()
}

fn header(bytes: u64, rate: u32, channels: u16) -> Vec<u8> {
    // A WAV file can't say it's bigger than 4 GB, which is about three hours.
    let data = u32::try_from(bytes).unwrap_or(u32::MAX - 36);
    let frame = channels * 4;
    let mut h = Vec::with_capacity(44);
    h.extend(b"RIFF");
    h.extend((data + 36).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    // 3 means the samples are decimal numbers.
    h.extend(3u16.to_le_bytes());
    h.extend(channels.to_le_bytes());
    h.extend(rate.to_le_bytes());
    h.extend((rate * u32::from(frame)).to_le_bytes());
    h.extend(frame.to_le_bytes());
    h.extend(32u16.to_le_bytes());
    h.extend(b"data");
    h.extend(data.to_le_bytes());
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recordings_are_files_that_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Recording.wav");
        let (send, blocks) = channel();
        for n in 0..10 {
            // Three channels, of which two are kept.
            send.send((0..480).flat_map(|i| [(i + n) as f32 / 1000.0, 0.25, 0.9]).collect()).unwrap();
        }
        drop(send);
        let wrote = write_wav(File::create(&path).unwrap(), &blocks, 48_000, 3, 2).unwrap();
        assert_eq!(wrote, 4800 * 8);
        let source = crate::open(&path).unwrap();
        let m = crate::describe(&path, &source).unwrap();
        assert_eq!((m.kind, m.sounds, m.len), (engine::MediaKind::Audio, 1, engine::Tick::from_seconds(0.1)));
        let b = source.audio(480, 2, 48_000).unwrap();
        assert_eq!(b.channels, [[0.001, 0.002], [0.25, 0.25]]);
    }
}
