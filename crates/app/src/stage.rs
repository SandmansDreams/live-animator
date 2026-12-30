//! The stage: shows the picture at the playhead, and takes clicks from the current tool.

use crate::app::{App, Tool};
use crate::theme::colors;
use eframe::egui::{self, Color32, Rect, Sense, TextureId, pos2, vec2};
use eframe::wgpu;
use engine::project::Paint;
use engine::settings::HOLD;
use engine::{Command, Picture, Shape, evaluate};
use render::Painter;

const SQUARE: f32 = 120.0;

#[derive(Default)]
pub struct Stage {
    painter: Option<Painter>,
    texture: Option<TextureId>,
    /// What the texture shows, so it's only redrawn when that changes.
    drawn: Option<(Picture, (u32, u32))>,
    /// Where the stage last was on screen.
    pub rect: Option<Rect>,
    problem: Option<String>,
}

impl App {
    pub(crate) fn stage_ui(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame, margin: f32) {
        let c = colors(ui);
        let area = ui.available_rect_before_wrap();
        let picture = evaluate(self.project(), self.playhead);
        let stage = vec2(picture.stage.0 as f32, picture.stage.1 as f32);
        let room = (area.size() - egui::Vec2::splat(margin * 2.0)).max(vec2(1.0, 1.0));
        let scale = (room.x / stage.x).min(room.y / stage.y);
        // On whole pixels, so edges stay crisp.
        let px = ui.ctx().pixels_per_point();
        let size = ((stage.x * scale * px).round().max(1.0), (stage.y * scale * px).round().max(1.0));
        let corner = area.center() - vec2(size.0, size.1) / px / 2.0;
        let corner = pos2((corner.x * px).round() / px, (corner.y * px).round() / px);
        let rect = Rect::from_min_size(corner, vec2(size.0, size.1) / px);
        self.stage.rect = Some(rect);
        let response = ui.interact(area, ui.scope_id().with("stage"), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "Stage"));

        self.stage.show(frame, picture, (size.0 as u32, size.1 as u32));
        if let Some(t) = self.stage.texture {
            ui.painter().image(t, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if let Some(why) = &self.stage.problem {
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, format!("The stage can't be drawn. {why}"), egui::FontId::proportional(14.0), c.text);
        }

        if self.full_screen {
            if self.playing.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            }
            return;
        }
        if self.tool == Tool::Square {
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if let Some(p) = response.clicked().then(|| response.interact_pointer_pos()).flatten() {
                let at = (p - rect.min) / scale;
                let path = geom::Path::rect(at.x - SQUARE / 2.0, at.y - SQUARE / 2.0, SQUARE, SQUARE);
                let shape = Shape { path, paint: Paint::Color(self.color) };
                self.stop();
                self.run(&Command::AddShape { layer: self.layer, frame: self.frame(), hold: self.setting(HOLD), shape });
            }
        } else if response.clicked() {
            self.selection.clear();
        }
    }
}

impl Stage {
    fn show(&mut self, frame: &eframe::Frame, picture: Picture, size: (u32, u32)) {
        if self.drawn.as_ref().is_some_and(|(p, s)| *p == picture && *s == size) {
            return;
        }
        let Some(gpu) = frame.wgpu_render_state() else { return };
        self.problem = self.redraw(gpu, &picture, size).err();
        self.drawn = Some((picture, size));
    }

    fn redraw(&mut self, gpu: &eframe::egui_wgpu::RenderState, picture: &Picture, size: (u32, u32)) -> Result<(), String> {
        let painter = match &mut self.painter {
            Some(p) => p,
            none => none.insert(Painter::new(&gpu.device)?),
        };
        painter.draw(&gpu.device, &gpu.queue, picture, size)?;
        let resized = self.drawn.as_ref().is_none_or(|(_, s)| *s != size);
        let Some(view) = painter.view().filter(|_| resized) else { return Ok(()) };
        let mut renderer = gpu.renderer.write();
        match self.texture {
            Some(id) => renderer.update_egui_texture_from_wgpu_texture(&gpu.device, view, wgpu::FilterMode::Linear, id),
            None => self.texture = Some(renderer.register_native_texture(&gpu.device, view, wgpu::FilterMode::Linear)),
        }
        Ok(())
    }
}
