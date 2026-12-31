//! What the interface tests share: a window without a screen, and a mouse and keyboard for it.
#![allow(dead_code)]

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, vec2};
use egui_kittest::{Harness, kittest::{NodeT, Queryable}};
use engine::settings::{self, Value};
use geom::Vec2;
use live_animator::{App, Folders, Tool};

pub type Window = Harness<'static, App>;

thread_local! {
    /// The graphics of the windows this test has opened.
    static GRAPHICS: std::cell::RefCell<Vec<eframe::wgpu::Device>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn folder() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}
pub fn window(dir: &tempfile::TempDir, theme: &str) -> Window {
    let folders = Folders::inside(dir.path());
    if !folders.settings.exists() {
        settings::save(&folders.settings, &[(settings::THEME.to_owned(), Value::Text(theme.into()))].into()).unwrap();
    }
    let mut w = Harness::builder().with_size(vec2(1280.0, 800.0)).with_max_steps(40).with_step_dt(1.0 / 60.0).wgpu().build_eframe(|cc| {
        GRAPHICS.with_borrow_mut(|all| all.extend(cc.wgpu_render_state.as_ref().map(|g| g.device.clone())));
        App::new(cc, folders, None)
    });
    // The test kit picks its own theme after starting the app. Do what a real launch leaves in place.
    let preference = if theme == "light" { eframe::egui::Theme::Light } else { eframe::egui::Theme::Dark };
    w.ctx.set_theme(preference);
    w.state_mut().silent = true;
    w.run_steps(4);
    w
}
/// What the window looks like. The test kit gives up after 10 seconds, which isn't long enough for
/// everything drawn before this to finish on a computer with no graphics card.
pub fn shot(w: &mut Window) -> image::RgbaImage {
    GRAPHICS.with_borrow(|all| {
        for g in all {
            g.poll(eframe::wgpu::PollType::wait_indefinitely()).unwrap();
        }
    });
    w.render().unwrap()
}
/// Saves what the window looks like, for a person to check.
pub fn picture(w: &mut Window, name: &str) {
    let out = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/pictures");
    std::fs::create_dir_all(out).unwrap();
    shot(w).save(format!("{out}/{name}.png")).unwrap();
}
pub fn find(w: &Window, label: &str) -> Rect {
    w.get_by_label(label).rect()
}
pub fn button(w: &mut Window, at: Pos2, down: bool, modifiers: Modifiers) {
    w.input_mut().events.push(Event::PointerMoved(at));
    w.input_mut().events.push(Event::ModifiersChanged(modifiers));
    w.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: down, modifiers });
    w.step();
    w.step();
}
pub fn click(w: &mut Window, at: Pos2) {
    button(w, at, true, Modifiers::NONE);
    button(w, at, false, Modifiers::NONE);
    // Long enough that the next click isn't a double click.
    w.run_steps(40);
}
pub fn press(w: &mut Window, from: Pos2, to: Pos2, modifiers: Modifiers) {
    button(w, from, true, modifiers);
    for k in 1..=6 {
        w.input_mut().events.push(Event::PointerMoved(from.lerp(to, k as f32 / 6.0)));
        w.step();
    }
}
pub fn drag(w: &mut Window, from: Pos2, to: Pos2, modifiers: Modifiers) {
    press(w, from, to, modifiers);
    button(w, to, false, modifiers);
    w.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    w.run_steps(40);
}
pub fn key(w: &mut Window, modifiers: Modifiers, k: Key) {
    w.key_press_modifiers(modifiers, k);
    w.run_steps(3);
}
pub const CMD: Modifiers = Modifiers::COMMAND;
/// Points per frame at the zoom the app starts with.
pub const FRAME: f32 = 14.0;


pub fn plain(w: &mut Window, k: Key) {
    key(w, Modifiers::NONE, k);
}
/// Where a place on the timeline being edited is on screen.
pub fn on_stage(w: &Window, x: f32, y: f32) -> Pos2 {
    w.state().on_screen(Vec2::new(x, y))
}
/// Drags between two places on the stage.
pub fn drag_stage(w: &mut Window, from: (f32, f32), to: (f32, f32), modifiers: Modifiers) {
    let (from, to) = (on_stage(w, from.0, from.1), on_stage(w, to.0, to.1));
    drag(w, from, to, modifiers);
    w.state_mut().finish_merging();
}
pub fn click_stage(w: &mut Window, x: f32, y: f32) {
    let at = on_stage(w, x, y);
    click(w, at);
    w.state_mut().finish_merging();
}
pub fn double_click_stage(w: &mut Window, x: f32, y: f32) {
    let at = on_stage(w, x, y);
    for _ in 0..2 {
        button(w, at, true, Modifiers::NONE);
        button(w, at, false, Modifiers::NONE);
    }
    w.run_steps(40);
}
/// Draws through all of these places in one stroke.
pub fn stroke(w: &mut Window, points: &[(f32, f32)]) {
    let points: Vec<Pos2> = points.iter().map(|p| on_stage(w, p.0, p.1)).collect();
    button(w, points[0], true, Modifiers::NONE);
    for p in &points[1..] {
        w.input_mut().events.push(Event::PointerMoved(*p));
        w.step();
    }
    button(w, points[points.len() - 1], false, Modifiers::NONE);
    w.state_mut().finish_merging();
    w.run_steps(20);
}
/// What a pen sends on Windows, where the window library reports it as a touch: nothing while it
/// hovers, and a pointer that's gone the moment it lifts.
pub fn pen(w: &mut Window, points: &[Pos2]) {
    use eframe::egui::{TouchDeviceId, TouchId, TouchPhase};
    let touch = |phase, pos| Event::Touch { device_id: TouchDeviceId(1), id: TouchId(1), phase, pos, force: Some(0.5) };
    let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let last = points[points.len() - 1];
    w.input_mut().events.extend([touch(TouchPhase::Start, points[0]), Event::PointerMoved(points[0]), press(points[0], true)]);
    w.step();
    for p in &points[1..] {
        w.input_mut().events.extend([touch(TouchPhase::Move, *p), Event::PointerMoved(*p)]);
        w.step();
    }
    w.input_mut().events.extend([touch(TouchPhase::End, last), press(last, false), Event::PointerGone]);
    w.run_steps(3);
}
/// Presses something by its name on screen.
pub fn push(w: &mut Window, label: &str) {
    let at = find(w, label).center();
    click(w, at);
}
/// Scrolls the properties panel, down for more than 0.
pub fn scroll_properties(w: &mut Window, by: f32) {
    use eframe::egui::{MouseWheelUnit, TouchPhase};
    let at = Pos2::new(1200.0, 150.0);
    w.input_mut().events.push(Event::PointerMoved(at));
    w.step();
    let source = eframe::egui::MouseWheelSource::Trackpad;
    w.input_mut().events.push(Event::MouseWheel { source, unit: MouseWheelUnit::Point, delta: vec2(0.0, -by), phase: TouchPhase::Move, modifiers: Modifiers::NONE });
    w.run_steps(30);
}
/// A square without an outline, around the middle of the stage.
pub fn draw_square(w: &mut Window, x: f32, y: f32) {
    if w.state().tool != Tool::Rectangle {
        plain(w, Key::R);
        push(w, "Outline it");
    }
    drag_stage(w, (960.0 + x - 60.0, 540.0 + y - 60.0), (960.0 + x + 60.0, 540.0 + y + 60.0), Modifiers::NONE);
}
/// Each cel, group or instance on a layer of the timeline being edited, as (first frame, frames).
pub fn spans(w: &Window, layer: usize) -> Vec<(i64, i64)> {
    let rate = w.state().project().rate;
    w.state().timeline().layers[layer].items.iter().map(|i| (rate.frame_at(i.start), rate.frame_at(i.len))).collect()
}
/// The pixel showing at a place on the stage.
pub fn pixel(w: &mut Window, x: f32, y: f32) -> [u8; 3] {
    // The test kit draws its own pointer, which would be in the way.
    if !w.ctx.input(|i| i.pointer.any_down()) {
        w.input_mut().events.push(Event::PointerGone);
    }
    w.run_steps(2);
    let at = on_stage(w, x, y);
    let [r, g, b, _] = shot(w).get_pixel(at.x as u32, at.y as u32).0;
    [r, g, b]
}
pub fn point(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

// ----- media --------------------------------------------------------------------------------------

/// Three seconds at 30 fps. Each picture has its number as bars along the bottom.
pub fn counting() -> std::path::PathBuf {
    std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../media/tests/files/counting.mp4")).canonicalize().unwrap()
}

/// A steady tone, as a WAV file.
pub fn tone(dir: &tempfile::TempDir, name: &str, seconds: f32) -> std::path::PathBuf {
    let samples = (0..(48_000.0 * seconds) as usize).map(|n| 0.5 * (n as f32 / 48_000.0 * 440.0 * std::f32::consts::TAU).sin());
    let data: Vec<u8> = samples.flat_map(f32::to_le_bytes).collect();
    let mut out = b"RIFF".to_vec();
    out.extend((data.len() as u32 + 36).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x03\0\x01\0");
    out.extend(48_000u32.to_le_bytes());
    out.extend(192_000u32.to_le_bytes());
    out.extend([4, 0, 32, 0]);
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    let path = dir.path().canonicalize().unwrap().join(name);
    std::fs::write(&path, out).unwrap();
    path
}

#[derive(Debug)]
struct Dropped(std::path::PathBuf);
impl eframe::egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Drops files on the window, and waits until they've been read.
pub fn drop_files(w: &mut Window, at: Pos2, files: &[&std::path::Path]) {
    w.input_mut().events.push(Event::PointerMoved(at));
    w.step();
    w.input_mut().dropped_files = files.iter().map(|f| std::sync::Arc::new(Dropped(f.to_path_buf())) as _).collect();
    w.step();
    w.input_mut().dropped_files.clear();
    finish_importing(w);
}
pub fn finish_importing(w: &mut Window) {
    for _ in 0..1000 {
        w.step();
        if !w.state().is_importing() {
            w.run_steps(4);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the files were never read");
}

/// The number on the picture that the stage is showing.
fn number_now(w: &mut Window) -> i64 {
    let places: Vec<Pos2> = (0..16).map(|b| on_stage(w, 60.0 * (b as f32 + 0.5), 1064.0)).collect();
    let image = shot(w);
    places.iter().enumerate().map(|(b, p)| i64::from(image.get_pixel(p.x as u32, p.y as u32).0[0] > 128) << b).sum()
}
/// Waits for the stage to show a numbered picture, which has to be decoded first.
pub fn expect_number(w: &mut Window, number: i64) {
    w.input_mut().events.push(Event::PointerGone);
    let mut seen = -1;
    for _ in 0..100 {
        w.step();
        seen = number_now(w);
        if seen == number {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the stage shows picture {seen}, not {number}, at frame {}", w.state().frame());
}

// ----- right-click menus --------------------------------------------------------------------------

pub fn right_click(w: &mut Window, at: Pos2) {
    for pressed in [true, false] {
        w.input_mut().events.push(Event::PointerMoved(at));
        w.input_mut().events.push(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        w.step();
        w.step();
    }
    w.run_steps(10);
}
pub fn right_click_stage(w: &mut Window, x: f32, y: f32) {
    let at = on_stage(w, x, y);
    right_click(w, at);
}
/// The middle of a frame on a layer of the timeline.
pub fn track(w: &Window, layer: usize, frame: i64) -> Pos2 {
    let name = w.state().timeline().layers[layer].name.clone();
    Pos2::new(find(w, "Ruler").left() + (frame as f32 + 0.5) * FRAME, find(w, &name).center().y)
}
/// Everything the open menu offers. A panel's button with the same name can be partly under the menu,
/// but it isn't all inside.
pub fn offered(w: &Window) -> Vec<(String, Rect)> {
    let menus = w.ctx.memory(|m| m.layer_ids().filter(|l| l.order == eframe::egui::Order::Foreground).filter_map(|l| m.area_rect(l.id)).collect::<Vec<_>>());
    let all = w.query_all_by_role(eframe::egui::accesskit::Role::Button);
    all.filter(|n| menus.iter().any(|m| m.contains_rect(n.rect()))).map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect())).collect()
}
pub fn choose(w: &mut Window, name: &str) {
    let all = offered(w);
    let Some((_, rect)) = all.iter().find(|(n, _)| n.starts_with(name)) else {
        panic!("the menu has no {name}, only {:?}", all.iter().map(|a| &a.0).collect::<Vec<_>>());
    };
    let at = rect.center();
    click(w, at);
}
