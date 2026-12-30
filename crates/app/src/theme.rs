//! Colors for dark and light. The timeline and stage use [`Colors`], egui's own widgets use the
//! visuals set here.

use eframe::egui::{self, Color32, Theme, ThemePreference};
use engine::settings::{self, Value, Values};

pub struct Colors {
    pub panel: Color32,
    pub sunken: Color32,
    pub row: Color32,
    pub row_active: Color32,
    pub line: Color32,
    pub faint_line: Color32,
    pub text: Color32,
    pub faint_text: Color32,
    pub cel: Color32,
    pub cel_empty: Color32,
    pub tween: Color32,
    pub cel_edge: Color32,
    pub group: Color32,
    pub scene: Color32,
    pub video: Color32,
    pub sound: Color32,
    pub image: Color32,
    pub title: Color32,
    pub missing: Color32,
    pub wave: Color32,
    pub volume: Color32,
    pub accent: Color32,
    pub playhead: Color32,
    pub around_stage: Color32,
}

const fn g(v: u8) -> Color32 {
    Color32::from_gray(v)
}

const DARK: Colors = Colors {
    panel: g(38),
    sunken: g(26),
    row: g(32),
    row_active: Color32::from_rgb(40, 44, 54),
    line: g(58),
    faint_line: g(39),
    text: g(222),
    faint_text: g(150),
    cel: Color32::from_rgb(104, 124, 158),
    cel_empty: g(70),
    tween: Color32::from_rgb(66, 108, 190),
    cel_edge: g(20),
    group: Color32::from_rgb(92, 134, 112),
    scene: Color32::from_rgb(134, 104, 158),
    video: Color32::from_rgb(56, 104, 128),
    sound: Color32::from_rgb(38, 92, 76),
    image: Color32::from_rgb(128, 96, 58),
    title: Color32::from_rgb(120, 84, 110),
    missing: Color32::from_rgb(122, 48, 48),
    wave: Color32::from_rgb(112, 196, 160),
    volume: Color32::from_rgb(255, 226, 150),
    accent: Color32::from_rgb(255, 176, 66),
    playhead: Color32::from_rgb(255, 92, 72),
    around_stage: g(22),
};

const LIGHT: Colors = Colors {
    panel: g(240),
    sunken: g(222),
    row: g(232),
    row_active: Color32::from_rgb(216, 225, 240),
    line: g(196),
    faint_line: g(219),
    text: g(30),
    faint_text: g(92),
    cel: Color32::from_rgb(150, 174, 214),
    cel_empty: g(204),
    tween: Color32::from_rgb(122, 164, 242),
    cel_edge: g(120),
    group: Color32::from_rgb(142, 190, 164),
    scene: Color32::from_rgb(196, 170, 218),
    video: Color32::from_rgb(150, 196, 216),
    sound: Color32::from_rgb(168, 214, 194),
    image: Color32::from_rgb(226, 200, 160),
    title: Color32::from_rgb(222, 182, 206),
    missing: Color32::from_rgb(236, 170, 166),
    wave: Color32::from_rgb(52, 128, 98),
    volume: Color32::from_rgb(150, 84, 0),
    accent: Color32::from_rgb(198, 98, 0),
    playhead: Color32::from_rgb(212, 48, 30),
    around_stage: g(205),
};

pub fn colors(ui: &egui::Ui) -> &'static Colors {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

pub fn install(ctx: &egui::Context, user: &Values) {
    // Those keys zoom the timeline instead.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    for (theme, c, base) in [(Theme::Dark, &DARK, egui::Visuals::dark()), (Theme::Light, &LIGHT, egui::Visuals::light())] {
        let mut v = base;
        v.panel_fill = c.panel;
        v.window_fill = c.panel;
        v.extreme_bg_color = c.sunken;
        v.widgets.noninteractive.bg_stroke.color = c.line;
        v.widgets.noninteractive.fg_stroke.color = c.text;
        v.widgets.inactive.fg_stroke.color = c.text;
        ctx.set_visuals_of(theme, v);
    }
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.interaction.selectable_labels = false;
    });
    apply(ctx, user);
}

pub fn apply(ctx: &egui::Context, user: &Values) {
    let choice = settings::get(settings::THEME, &Values::new(), user);
    ctx.set_theme(match choice {
        Value::Text(t) if t == "dark" => ThemePreference::Dark,
        Value::Text(t) if t == "light" => ThemePreference::Light,
        _ => ThemePreference::System,
    });
}
