//! The music and sounds for "The Moon Slipped", worked out here instead of coming from anywhere:
//! a music box waltz at 90 beats a minute, a slide whistle and some splashes.

use std::f32::consts::TAU;
use std::path::Path;

const RATE: usize = 48_000;
/// Seconds.
const BEAT: f32 = 60.0 / 90.0;

/// Sound for two ears.
struct Sound(Vec<[f32; 2]>);

impl Sound {
    fn new(seconds: f32) -> Sound {
        Sound(vec![[0.0; 2]; (seconds * RATE as f32) as usize])
    }
    /// Adds `make(seconds since it began)`, placed from left (-1) to right (1).
    fn add(&mut self, from: f32, long: f32, side: f32, mut make: impl FnMut(f32) -> f32) {
        let first = (from * RATE as f32) as usize;
        let (left, right) = (((1.0 - side) / 2.0).sqrt(), ((1.0 + side) / 2.0).sqrt());
        for (n, out) in self.0.iter_mut().skip(first).take((long * RATE as f32) as usize).enumerate() {
            let s = make(n as f32 / RATE as f32);
            *out = [out[0] + s * left, out[1] + s * right];
        }
    }
    /// One tine of a music box, given as a note on a piano, 69 being A at 440 Hz.
    fn tine(&mut self, beat: f32, note: i32, loud: f32) {
        let hz = 440.0 * 2f32.powf((note - 69) as f32 / 12.0);
        let side = ((note - 76) as f32 / 40.0).clamp(-0.6, 0.6);
        self.add(beat * BEAT, 3.2, side, |t| {
            let part = |times: f32, much: f32, fade: f32| much * (hz * times * t * TAU).sin() * (-t * fade).exp();
            loud * (t * 900.0).min(1.0) * (part(1.0, 0.6, 2.2) + part(2.0, 0.16, 3.5) + part(4.03, 0.2, 7.0) + part(9.1, 0.07, 22.0))
        });
    }
    /// A soft plucked bass.
    fn pluck(&mut self, beat: f32, note: i32, loud: f32) {
        let hz = 440.0 * 2f32.powf((note - 69) as f32 / 12.0);
        self.add(beat * BEAT, 2.0, 0.0, |t| {
            let part = |times: f32, much: f32, fade: f32| much * (hz * times * t * TAU).sin() * (-t * fade).exp();
            loud * (t * 250.0).min(1.0) * (part(1.0, 0.8, 2.0) + part(2.0, 0.3, 4.0) + part(3.0, 0.12, 7.0))
        });
    }
    /// A held chord, very quiet.
    fn pad(&mut self, beat: f32, beats: f32, notes: &[i32], loud: f32) {
        let long = beats * BEAT;
        for (n, note) in notes.iter().enumerate() {
            let hz = 440.0 * 2f32.powf((note - 69) as f32 / 12.0);
            self.add(beat * BEAT, long + 0.6, if n % 2 == 0 { -0.5 } else { 0.5 }, |t| {
                let swell = (t / 0.5).min(1.0) * ((long + 0.6 - t) / 0.6).clamp(0.0, 1.0);
                loud * swell * ((hz * t * TAU).sin() + 0.5 * (hz * 1.003 * t * TAU).sin())
            });
        }
    }
    fn save(self, to: &Path) {
        let loudest = self.0.iter().flatten().fold(0.0f32, |a, s| a.max(s.abs())).max(1e-6);
        let gain = 0.7 / loudest * f32::from(i16::MAX);
        let data: Vec<u8> = self.0.iter().flatten().flat_map(|s| ((s * gain) as i16).to_le_bytes()).collect();
        let mut out = b"RIFF".to_vec();
        out.extend((data.len() as u32 + 36).to_le_bytes());
        out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        out.extend((RATE as u32).to_le_bytes());
        out.extend((RATE as u32 * 4).to_le_bytes());
        out.extend([4, 0, 16, 0]);
        out.extend(b"data");
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        std::fs::write(to, out).unwrap();
    }
}

/// Fourteen bars of three beats, two seconds each.
fn waltz() -> Sound {
    let mut s = Sound::new(28.0);
    // A bass note, then a chord for the other two beats.
    const G: (i32, [i32; 3]) = (43, [59, 62, 67]);
    const E: (i32, [i32; 3]) = (40, [59, 64, 67]);
    const C: (i32, [i32; 3]) = (48, [60, 64, 67]);
    const A: (i32, [i32; 3]) = (45, [60, 64, 69]);
    const D: (i32, [i32; 3]) = (38, [60, 62, 66]);
    let bars = [G, E, C, A, D, E, C, G, E, D, G, C, G, G];
    for (n, (bass, chord)) in bars.iter().enumerate() {
        let at = n as f32 * 3.0;
        let loud = if n == 3 { 0.35 } else { 0.55 };
        s.pluck(at, *bass, 0.8);
        s.pad(at, 3.0, chord, 0.018);
        // Nothing keeps time while the moon is falling, or once it's all over.
        if ![2, 3, 13].contains(&n) {
            for beat in [1.0, 2.0] {
                for (k, note) in chord.iter().enumerate() {
                    s.tine(at + beat + k as f32 * 0.02, *note, loud * 0.35);
                }
            }
        }
    }
    let tune: &[(f32, i32)] = &[
        (0.0, 71), (1.0, 74), (2.0, 79),
        (3.0, 78), (4.0, 76), (5.5, 74),
        (6.0, 76), (7.0, 74),
        // Down it goes.
        (7.5, 84), (7.625, 83), (7.75, 81), (7.875, 79), (8.0, 78), (8.125, 76), (8.25, 74), (8.375, 72), (8.5, 71), (8.625, 69), (8.75, 67), (8.875, 64),
        (10.5, 72), (11.0, 76),
        (12.0, 74), (12.5, 78), (13.0, 81), (14.0, 84),
        (15.0, 83), (16.5, 79), (17.0, 76),
        // Three pulls.
        (18.0, 72), (18.0, 76), (19.0, 76), (19.0, 79), (20.0, 78), (20.0, 81), (20.5, 83), (20.75, 85),
        (21.0, 79), (21.5, 83), (22.0, 86),
        (24.0, 83), (25.0, 79), (26.0, 76), (26.5, 78),
        // Back where it belongs.
        (30.0, 67), (30.125, 69), (30.25, 71), (30.375, 72), (30.5, 74), (30.625, 76), (30.75, 78), (30.875, 79), (31.0, 81), (31.125, 83), (31.25, 84), (31.5, 86), (32.25, 91),
        (33.0, 88), (33.5, 91), (34.0, 84), (34.5, 88), (35.0, 79), (35.5, 84),
        (36.0, 83), (37.0, 74), (38.0, 79),
        (39.0, 55), (39.1, 59), (39.2, 62), (39.3, 67), (39.4, 71), (39.5, 74), (39.7, 79),
    ];
    for (beat, note) in tune {
        s.tine(*beat, *note, 0.9);
    }
    // Winding up, round and round.
    for n in 0..24 {
        let notes = [62, 66, 69, 72, 74, 78];
        s.tine(27.0 + n as f32 / 8.0, notes[n % 6] + (n as i32 / 12) * 12, 0.4 + n as f32 * 0.02);
    }
    s
}

/// Water being hit by something heavy.
fn splash() -> Sound {
    let mut s = Sound::new(1.6);
    let mut chance = fastrand::Rng::with_seed(11);
    for side in [-0.6, 0.6] {
        let (mut low, mut lower) = (0.0f32, 0.0f32);
        s.add(0.0, 1.6, side, |t| {
            // Hiss that gets duller as it dies away.
            let open = 0.05 + 0.5 * (-t * 5.0).exp();
            low += (chance.f32() * 2.0 - 1.0 - low) * open;
            lower += (low - lower) * 0.02;
            (low - lower) * (t * 200.0).min(1.0) * (-t * 3.2).exp()
        });
    }
    let mut turn = 0.0f32;
    s.add(0.0, 0.6, 0.0, |t| {
        turn += (55.0 + 90.0 * (-t * 16.0).exp()) / RATE as f32;
        1.1 * (turn * TAU).sin() * (-t * 8.0).exp()
    });
    // A few drops coming back down.
    for (at, hz) in [(0.55, 900.0), (0.72, 1250.0), (0.86, 760.0), (1.05, 1480.0)] {
        let mut turn = 0.0f32;
        s.add(at, 0.12, (hz - 1000.0) / 900.0, |t| {
            turn += hz * (1.0 + t * 5.0) / RATE as f32;
            0.16 * (turn * TAU).sin() * (t * 500.0).min(1.0) * (-t * 34.0).exp()
        });
    }
    s
}

/// A slide whistle going from one note to another.
fn slide(long: f32, from: f32, to: f32) -> Sound {
    let mut s = Sound::new(long + 0.05);
    let mut chance = fastrand::Rng::with_seed(5);
    let mut turn = 0.0f32;
    s.add(0.0, long, 0.0, |t| {
        let u = t / long;
        let hz = from * (to / from).powf(u * u) * (1.0 + 0.012 * (t * 38.0).sin());
        turn += hz / RATE as f32;
        let loud = (t * 30.0).min(1.0) * ((1.0 - u) * 8.0).min(1.0);
        loud * ((turn * TAU).sin() + 0.12 * (turn * 3.0 * TAU).sin() + 0.05 * (chance.f32() - 0.5))
    });
    s
}

/// Something swinging past.
fn whoosh() -> Sound {
    let mut s = Sound::new(0.5);
    let mut chance = fastrand::Rng::with_seed(2);
    let (mut a, mut b) = (0.0f32, 0.0f32);
    s.add(0.0, 0.5, 0.2, |t| {
        let swell = (t / 0.5 * std::f32::consts::PI).sin().max(0.0);
        a += (chance.f32() * 2.0 - 1.0 - a) * (0.04 + 0.25 * swell);
        b += (a - b) * 0.03;
        (a - b) * swell * swell
    });
    s
}

pub const FILES: [&str; 5] = ["Waltz.wav", "Splash.wav", "Whistle down.wav", "Whistle up.wav", "Whoosh.wav"];

pub fn save(folder: &Path) {
    std::fs::create_dir_all(folder).unwrap();
    let sounds = [waltz(), splash(), slide(1.0, 1500.0, 260.0), slide(1.1, 330.0, 1900.0), whoosh()];
    for (name, sound) in FILES.iter().zip(sounds) {
        sound.save(&folder.join(name));
    }
}
