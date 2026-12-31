//! Pressure from a drawing tablet. The window library reports a pen as a plain mouse, so this
//! listens to the system for the rest.

use craft_tablet::Sample;
use eframe::egui;
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Default)]
struct Heard {
    /// Since the last frame, in order.
    samples: Vec<f32>,
    now: Option<Sample>,
}

pub struct Pen {
    heard: Arc<Mutex<Heard>>,
    #[cfg(target_os = "macos")]
    _listener: Option<craft_tablet::macos::Monitor>,
    #[cfg(windows)]
    _listener: Option<craft_tablet::windows_ink::Monitor>,
}

impl Pen {
    /// Starts listening. Without a tablet, or if the system refuses, drawing still works as it
    /// does with a mouse.
    pub fn start() -> Pen {
        let heard = Arc::new(Mutex::new(Heard::default()));
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
        let hear = {
            let heard = heard.clone();
            move |s: Option<Sample>| {
                let mut h = heard.lock().unwrap_or_else(PoisonError::into_inner);
                h.now = s;
                if let Some(s) = s.filter(|s| s.pressure > 0.0)
                    && h.samples.len() < 10_000
                {
                    h.samples.push(s.pressure);
                }
            }
        };
        #[cfg(target_os = "linux")]
        let _ = craft_tablet::spawn_pen("live-animator-pen", hear, || {});
        Pen {
            heard,
            #[cfg(target_os = "macos")]
            _listener: craft_tablet::macos::Monitor::install(hear).map_err(|e| crate::log::add(&format!("Pen pressure isn't available: {e:?}"))).ok(),
            #[cfg(windows)]
            _listener: craft_tablet::windows_ink::Monitor::install_with(hear).map_err(|e| crate::log::add(&format!("Pen pressure isn't available: {e:?}"))).ok(),
        }
    }

    /// The pressures felt since the last call, oldest first. Empty for a mouse, never for a pen.
    pub fn take(&self) -> Vec<f32> {
        let mut h = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
        let mut taken = std::mem::take(&mut h.samples);
        if taken.is_empty() {
            // A pen that has only just touched down starts thin, not at full width.
            taken.extend(h.now.map(|s| s.pressure.max(0.02)));
        }
        taken
    }

    /// Whether the pen is turned over to its eraser.
    pub fn is_eraser(&self) -> bool {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner).now.is_some_and(|s| s.eraser)
    }
}

/// The places the pointer went this frame while drawing, each with its pressure.
pub fn path(events: &[egui::Event], pressures: &[f32]) -> Vec<(egui::Pos2, f32)> {
    let places: Vec<egui::Pos2> = events.iter().filter_map(|e| if let egui::Event::PointerMoved(p) = e { Some(*p) } else { None }).collect();
    let count = places.len();
    // The system reports places and pressures side by side, so they line up in order.
    let pressure = |n: usize| pressures.get(n * pressures.len() / count.max(1)).copied().unwrap_or(1.0);
    places.into_iter().enumerate().map(|(n, p)| (p, pressure(n))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{App, Folders};
    use egui::{Event, Modifiers, PointerButton, pos2, vec2};
    use geom::{Affine, Vec2};

    #[test]
    fn pressures_line_up_with_places() {
        let moves: Vec<Event> = (0..4).map(|n| Event::PointerMoved(pos2(n as f32, 0.0))).collect();
        let of = |p: &[f32]| path(&moves, p).into_iter().map(|(_, p)| p).collect::<Vec<_>>();
        assert_eq!(of(&[0.1, 0.2, 0.3, 0.4]), [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(of(&[0.1, 0.5]), [0.1, 0.1, 0.5, 0.5]);
        assert_eq!(of(&[]), [1.0; 4]);
    }

    #[test]
    fn pressing_harder_draws_thicker() {
        let dir = tempfile::tempdir().unwrap();
        let folders = Folders::inside(dir.path());
        let mut w = egui_kittest::Harness::builder().with_size(vec2(1280.0, 800.0)).wgpu().build_eframe(|cc| App::new(cc, folders, None));
        w.run_steps(4);
        let feel = |w: &egui_kittest::Harness<'_, App>, pressure: f32| {
            let mut h = w.state().pen.heard.lock().unwrap();
            let s = Sample { pressure, ..Sample::default() };
            h.now = Some(s);
            h.samples.push(pressure);
        };
        let at = |w: &egui_kittest::Harness<'_, App>, k: usize| w.state().on_screen(Vec2::new(300.0 + 20.0 * k as f32, 500.0));
        for k in 0..=60 {
            let pos = at(&w, k);
            feel(&w, 0.1 + 0.9 * k as f32 / 60.0);
            w.input_mut().events.push(Event::PointerMoved(pos));
            if k == 0 {
                w.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
            }
            w.step();
        }
        let pos = at(&w, 60);
        w.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        w.step();
        w.state_mut().finish_merging();
        let shape = w.state().project().drawings().next().unwrap().shapes()[0].clone();
        let thick = |x: f32| (0..400).filter(|n| shape.path.contains(Vec2::new(x, 480.0 + *n as f32 * 0.1), &Affine::IDENTITY, engine::art::RULE)).count() as f32 * 0.1;
        let (light, middle, hard) = (thick(400.0), thick(900.0), thick(1400.0));
        assert!(light * 1.6 < middle && middle * 1.3 < hard && hard < 13.0, "widths {light} {middle} {hard}");
    }
}
