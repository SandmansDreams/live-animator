//! MP4 with H.264 video and AAC audio. The computer's own video encoder does the work where there
//! is one, and otherwise a slower one that runs anywhere.

use crate::reel::{Reel, Track};
use crate::{Progress, Quality, Stopped, failed, unwritten};
use craft_video::h264;
use engine::{Rate, Tick};
use filmcraft_export::{BitrateMode, EncodedPacket, EncoderFrame, ExportError, ExportSettings, Format, HardwareEncoding, VideoEncoder};
use filmcraft_isobmff::{AvcConfig, Brand, Mp4Writer, SampleEntry, TrackConfig, WriteSample, WriterOptions};
use filmcraft_time::FrameRate;
use std::fs::File;
use std::path::Path;
use std::sync::mpsc::{Receiver, sync_channel};

/// Samples per second, as YouTube asks for.
const SOUND_RATE: u32 = 48_000;
/// Samples in each piece of AAC.
const AAC_PIECE: u32 = 1024;
/// Pictures being drawn at once.
const DRAWING: usize = 3;

pub(crate) fn write(reel: &mut Reel, size: (u32, u32), quality: Quality, count: i64, to: &Path, progress: &Progress) -> Result<(), Stopped> {
    // The format only has even sizes.
    let size = (size.0.next_multiple_of(2), size.1.next_multiple_of(2));
    progress.begin(count);
    let rate = reel.project.rate;
    let encoder = encoder(size, rate, quality)?;
    let sound = reel.sound(SOUND_RATE);
    let (send, pictures) = sync_channel(2);
    std::thread::scope(|s| {
        let file = s.spawn(move || Movie::new(encoder, sound, size, rate, quality, to)?.write(&pictures, count, progress));
        let mut coming = reel.play(count);
        let mut draw = || -> Result<(), Stopped> {
            loop {
                let picture = coming.next(reel);
                let more = picture.is_some();
                if let Some(p) = picture {
                    reel.send(&p, size)?;
                }
                if reel.studio.coming() == 0 {
                    return Ok(());
                }
                // Stops listening if it was canceled or something went wrong, and says which below.
                if (!more || reel.studio.coming() >= DRAWING) && send.send(reel.receive()?).is_err() {
                    return Ok(());
                }
            }
        };
        let drawn = draw();
        drop(send);
        let written = file.join().unwrap_or_else(|_| Err(failed("The video encoder stopped working.")));
        drawn.and(written)
    })
}

/// Bits per second for the video. YouTube asks for 8 to 12 million at 1080p, and gets a bit more.
fn bits(size: (u32, u32), rate: Rate, quality: Quality) -> u32 {
    let pixels = f64::from(size.0) * f64::from(size.1) * rate.fps().clamp(12.0, 120.0);
    let each = if quality == Quality::Best { 0.24 } else { 0.16 };
    (pixels * each).clamp(1.0e6, 1.2e8) as u32
}

fn encoder(size: (u32, u32), rate: Rate, quality: Quality) -> Result<Box<dyn VideoEncoder>, Stopped> {
    let settings = ExportSettings {
        format: Format::H264,
        hardware_encoding: HardwareEncoding::Auto,
        bitrate_mode: BitrateMode::Vbr1Pass,
        bitrate_kbps: bits(size, rate, quality) / 1000,
        ..Default::default()
    };
    let (num, den) = rate.parts();
    let frame_rate = FrameRate { num: num.into(), den: den.into() };
    let ours = hardware().into_iter().find_map(|f| f(Format::H264, size.0, size.1, frame_rate, &settings));
    match ours {
        Some(Ok(e)) => Ok(e),
        _ => Ok(Box::new(Software::new(size, rate, &settings)?)),
    }
}

type Factory = fn(Format, u32, u32, FrameRate, &ExportSettings) -> Option<filmcraft_export::Result<Box<dyn VideoEncoder>>>;

fn hardware() -> Vec<Factory> {
    #[cfg(target_os = "macos")]
    return vec![filmcraft_platform::hardware_encode::videotoolbox_encoder_factory];
    #[cfg(target_os = "windows")]
    return vec![filmcraft_platform::nvenc::export::factory, filmcraft_platform::amf::export::factory, filmcraft_platform::qsv::export::factory];
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    return vec![filmcraft_platform::nvenc::export::factory];
    #[allow(unreachable_code)]
    Vec::new()
}

/// The encoder that runs on the processor.
struct Software {
    encoder: h264::Encoder,
    size: (u32, u32),
    rate: Rate,
    planes: [Vec<u8>; 3],
}

impl Software {
    fn new(size: (u32, u32), rate: Rate, settings: &ExportSettings) -> Result<Software, Stopped> {
        let mut c = h264::EncoderConfig::new(size.0, size.1, rate.parts().0, rate.parts().1);
        c.format = h264::PacketFormat::LengthPrefixed;
        // A place to jump to every two seconds.
        c.keyint = (rate.fps() * 2.0).round().max(1.0) as u32;
        c.slices = (size.1.div_ceil(16) / 4).clamp(1, 32) as usize;
        c.rate = h264::RateControl::Vbr { target_kbps: settings.bitrate_kbps, max_kbps: settings.bitrate_kbps * 3 / 2 };
        Ok(Software { encoder: h264::Encoder::new(c).map_err(failed)?, size, rate, planes: Default::default() })
    }
    fn packets(&self, all: Vec<h264::Packet>) -> Vec<EncodedPacket> {
        let each = |p: h264::Packet| EncodedPacket { data: p.data, key: p.keyframe, duration: self.rate.parts().1, composition_offset: (p.pts - p.dts) as i32 };
        all.into_iter().map(each).collect()
    }
}

impl VideoEncoder for Software {
    fn sample_entry(&self) -> SampleEntry {
        let config = AvcConfig::parse(&self.encoder.avcc()).unwrap_or_else(|_| {
            let (sps, pps) = self.encoder.sps_pps();
            AvcConfig::new(vec![sps], vec![pps], 4)
        });
        SampleEntry::avc(config, self.size.0 as u16, self.size.1 as u16)
    }
    fn timescale(&self) -> u32 {
        self.rate.parts().0
    }
    fn encode(&mut self, f: &EncoderFrame) -> filmcraft_export::Result<Vec<EncodedPacket>> {
        let (w, h) = (f.width as usize, f.height as usize);
        let [y, u, v] = &mut self.planes;
        filmcraft_export::rgba_to_yuv420_8(f.rgba, w, h, y, u, v);
        let frame = h264::YuvFrame { y, u, v, y_stride: w, uv_stride: w.div_ceil(2) };
        let done = self.encoder.try_encode(&frame, f.index as i64 * i64::from(self.rate.parts().1));
        Ok(self.packets(done.map_err(|e| ExportError::Encode(e.to_string()))?))
    }
    fn flush(&mut self) -> filmcraft_export::Result<Vec<EncodedPacket>> {
        let left = self.encoder.flush();
        Ok(self.packets(left))
    }
    fn media_start(&self) -> Option<i64> {
        (self.encoder.delay() > 0).then_some(self.rate.parts().1.into())
    }
}

struct Audio {
    track: Track,
    encoder: craft_audio::aac::Encoder,
    /// Which track it is in the file.
    number: usize,
}

/// The file being written.
struct Movie {
    file: Mp4Writer<File>,
    encoder: Box<dyn VideoEncoder>,
    size: (u32, u32),
    rate: Rate,
    video: usize,
    audio: Option<Audio>,
}

impl Movie {
    fn new(encoder: Box<dyn VideoEncoder>, sound: Option<Track>, size: (u32, u32), rate: Rate, quality: Quality, to: &Path) -> Result<Movie, Stopped> {
        let file = File::options().read(true).write(true).create(true).truncate(true).open(to).map_err(unwritten)?;
        let mut file = Mp4Writer::new(file, WriterOptions::new(Brand::Mp4)).map_err(unwritten)?;
        let video = file.add_track(TrackConfig { media_start: encoder.media_start(), ..TrackConfig::new(encoder.sample_entry(), encoder.timescale()) });
        let video = video.map_err(unwritten)?;
        let audio = sound.map(|track| -> Result<Audio, Stopped> {
            let bits = if quality == Quality::Best { 320_000 } else { 160_000 };
            let encoder = craft_audio::aac::Encoder::new(craft_audio::aac::EncoderConfig::cbr(SOUND_RATE, 2, bits)).map_err(failed)?;
            let entry = SampleEntry::aac(encoder.audio_specific_config(), 2, SOUND_RATE);
            let start = Some(encoder.priming_samples().into());
            let number = file.add_track(TrackConfig { media_start: start, ..TrackConfig::new(entry, SOUND_RATE) }).map_err(unwritten)?;
            Ok(Audio { track, encoder, number })
        });
        Ok(Movie { file, encoder, size, rate, video, audio: audio.transpose()? })
    }

    fn write(mut self, pictures: &Receiver<Vec<u8>>, count: i64, progress: &Progress) -> Result<(), Stopped> {
        // Sound goes in every half a second or so, to be near the pictures it belongs to.
        let group = (self.rate.fps() / 2.0).ceil().max(1.0) as i64;
        let mut n = 0;
        while let Ok(rgba) = pictures.recv() {
            let frame = EncoderFrame { width: self.size.0, height: self.size.1, rgba: &rgba, hdr: None, index: n as u64 };
            let done = self.encoder.encode(&frame).map_err(failed)?;
            self.put_video(&done)?;
            n += 1;
            if n % group == 0 {
                self.put_audio(self.rate.frames(n))?;
            }
            progress.step()?;
        }
        if n < count {
            // Whoever sends the pictures knows why.
            return Err(Stopped::Canceled);
        }
        let last = self.encoder.flush().map_err(failed)?;
        self.put_video(&last)?;
        self.put_audio(self.rate.frames(n))?;
        if let Some(a) = &mut self.audio {
            let last = a.encoder.flush();
            put_sound(&mut self.file, a.number, &last)?;
        }
        // Hardware encoders only know this once they've made something.
        self.file.set_sample_entry(self.video, self.encoder.sample_entry()).map_err(unwritten)?;
        // Players on the web can start before they have the whole file.
        self.file.finish_faststart().map_err(unwritten)?.sync_all().map_err(unwritten)
    }

    fn put_video(&mut self, packets: &[EncodedPacket]) -> Result<(), Stopped> {
        for p in packets {
            let sample = WriteSample { data: &p.data, duration: p.duration, composition_offset: p.composition_offset, is_sync: p.key };
            self.file.write_sample(self.video, sample).map_err(unwritten)?;
        }
        Ok(())
    }

    fn put_audio(&mut self, until: Tick) -> Result<(), Stopped> {
        let Some(a) = &mut self.audio else { return Ok(()) };
        let [left, right] = a.track.up_to(until);
        let done = a.encoder.encode(&[&left, &right]);
        put_sound(&mut self.file, a.number, &done)
    }
}

fn put_sound(file: &mut Mp4Writer<File>, track: usize, pieces: &[Vec<u8>]) -> Result<(), Stopped> {
    for data in pieces {
        file.write_sample(track, WriteSample { data, duration: AAC_PIECE, composition_offset: 0, is_sync: true }).map_err(unwritten)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one for computers without an encoder of their own, which a Mac would never use.
    #[test]
    fn the_slower_encoder_works_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mp4");
        let (size, rate) = ((320, 180), Rate::whole(24).unwrap());
        let settings = ExportSettings { bitrate_kbps: 2000, ..Default::default() };
        let encoder = Box::new(Software::new(size, rate, &settings).unwrap());
        // Each frame is a shade of gray.
        let shade = |n: usize| (40 + n * 5) as u8;
        let (send, pictures) = sync_channel(40);
        for n in 0..40 {
            send.send([shade(n), shade(n), shade(n), 255].repeat(320 * 180)).unwrap();
        }
        drop(send);
        Movie::new(encoder, None, size, rate, Quality::Best, &path).unwrap().write(&pictures, 40, &Progress::default()).unwrap();
        let source = media::open(&path).unwrap();
        assert!((source.info().duration.0 as f64 / Tick::PER_SECOND as f64 - 40.0 / 24.0).abs() < 0.01);
        for n in [0, 1, 17, 39] {
            let ask = filmcraft_media::FrameRequest::full(filmcraft_time::Tick(rate.frames(n as i64).0 + Tick::PER_SECOND / 100));
            let got = source.video_frame(ask).unwrap().to_rgba8()[320 * 90 * 4 + 640];
            assert!(got.abs_diff(shade(n)) <= 3, "frame {n}: {got} and not {}", shade(n));
        }
    }
}
