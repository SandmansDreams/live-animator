//! What the interface tests share: a window without a screen, and a mouse and keyboard for it.
#![allow(dead_code)]

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use engine::settings::{self, Value};
use geom::Vec2;
use live_animator::{App, Folders, Tool};

pub type Window = Harness<'static, App>;

pub fn folder() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}
pub fn window(dir: &tempfile::TempDir, theme: &str) -> Window {
    let folders = Folders::inside(dir.path());
    if !folders.settings.exists() {
        settings::save(&folders.settings, &[(settings::THEME.to_owned(), Value::Text(theme.into()))].into()).unwrap();
    }
    let mut w = Harness::builder().with_size(vec2(1280.0, 800.0)).with_max_steps(40).with_step_dt(1.0 / 60.0).wgpu().build_eframe(|cc| App::new(cc, folders, None));
    // The test kit picks its own theme after starting the app. Do what a real launch leaves in place.
    let preference = if theme == "light" { eframe::egui::Theme::Light } else { eframe::egui::Theme::Dark };
    w.ctx.set_theme(preference);
    w.run_steps(4);
    w
}
/// Saves what the window looks like, for a person to check.
pub fn picture(w: &mut Window, name: &str) {
    let out = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/pictures");
    std::fs::create_dir_all(out).unwrap();
    w.render().unwrap().save(format!("{out}/{name}.png")).unwrap();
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
/// Presses something by its name on screen.
pub fn push(w: &mut Window, label: &str) {
    let at = find(w, label).center();
    click(w, at);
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
    let [r, g, b, _] = w.render().unwrap().get_pixel(at.x as u32, at.y as u32).0;
    [r, g, b]
}
pub fn point(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}
