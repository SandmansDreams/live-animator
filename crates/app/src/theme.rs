//! Colors for dark and light. The timeline and stage use [`Colors`], egui's own widgets use the
//! visuals set here.

use crate::parts::FILLED;
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Theme, ThemePreference};
use engine::settings::{self, Value, Values};
use std::sync::Arc;

/// The bolder font, for headings.
pub const STRONG: &str = "strong";

pub struct Colors {
    pub panel: Color32,
    /// Windows and menus, which float over the rest.
    pub window: Color32,
    /// Between panels.
    pub edge: Color32,
    pub button: Color32,
    pub hover: Color32,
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
    /// Text and icons on the accent color.
    pub on_accent: Color32,
    /// Around what's selected on the timeline, where the accent color would get lost.
    pub picked: Color32,
    pub playhead: Color32,
    pub around_stage: Color32,
}

const DARK: Colors = Colors {
    panel: Color32::from_rgb(32, 35, 39),
    window: Color32::from_rgb(38, 42, 47),
    edge: Color32::from_rgb(16, 18, 21),
    button: Color32::from_rgb(44, 48, 54),
    hover: Color32::from_rgb(58, 64, 72),
    sunken: Color32::from_rgb(22, 24, 27),
    row: Color32::from_rgb(28, 31, 35),
    row_active: Color32::from_rgb(38, 48, 65),
    line: Color32::from_rgb(51, 56, 63),
    faint_line: Color32::from_rgb(35, 39, 44),
    text: Color32::from_rgb(228, 231, 235),
    faint_text: Color32::from_rgb(154, 162, 172),
    cel: Color32::from_rgb(95, 120, 168),
    cel_empty: Color32::from_rgb(69, 75, 83),
    tween: Color32::from_rgb(63, 111, 196),
    cel_edge: Color32::from_rgb(20, 22, 26),
    group: Color32::from_rgb(78, 138, 108),
    scene: Color32::from_rgb(133, 96, 168),
    video: Color32::from_rgb(53, 111, 140),
    sound: Color32::from_rgb(42, 107, 87),
    image: Color32::from_rgb(138, 104, 56),
    title: Color32::from_rgb(138, 85, 120),
    missing: Color32::from_rgb(125, 52, 52),
    wave: Color32::from_rgb(111, 196, 160),
    volume: Color32::from_rgb(255, 226, 150),
    accent: Color32::from_rgb(76, 157, 255),
    on_accent: Color32::from_rgb(6, 24, 45),
    picked: Color32::from_rgb(255, 255, 255),
    playhead: Color32::from_rgb(255, 92, 72),
    around_stage: Color32::from_rgb(17, 19, 22),
};

const LIGHT: Colors = Colors {
    panel: Color32::from_rgb(246, 247, 249),
    window: Color32::from_rgb(255, 255, 255),
    edge: Color32::from_rgb(207, 212, 218),
    button: Color32::from_rgb(228, 232, 236),
    hover: Color32::from_rgb(214, 219, 225),
    sunken: Color32::from_rgb(230, 233, 237),
    row: Color32::from_rgb(239, 241, 244),
    row_active: Color32::from_rgb(217, 230, 248),
    line: Color32::from_rgb(203, 209, 215),
    faint_line: Color32::from_rgb(224, 228, 232),
    text: Color32::from_rgb(27, 31, 36),
    faint_text: Color32::from_rgb(88, 96, 106),
    cel: Color32::from_rgb(157, 183, 226),
    cel_empty: Color32::from_rgb(201, 206, 212),
    tween: Color32::from_rgb(123, 166, 242),
    cel_edge: Color32::from_rgb(124, 132, 142),
    group: Color32::from_rgb(143, 196, 168),
    scene: Color32::from_rgb(198, 172, 223),
    video: Color32::from_rgb(152, 198, 218),
    sound: Color32::from_rgb(166, 214, 194),
    image: Color32::from_rgb(228, 201, 158),
    title: Color32::from_rgb(222, 180, 205),
    missing: Color32::from_rgb(236, 170, 166),
    wave: Color32::from_rgb(52, 128, 95),
    volume: Color32::from_rgb(138, 82, 0),
    accent: Color32::from_rgb(28, 106, 224),
    on_accent: Color32::from_rgb(255, 255, 255),
    picked: Color32::from_rgb(13, 71, 161),
    playhead: Color32::from_rgb(212, 48, 30),
    around_stage: Color32::from_rgb(205, 210, 216),
};

pub fn colors(ui: &egui::Ui) -> &'static Colors {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

pub fn install(ctx: &egui::Context, user: &Values) {
    // Those keys zoom the timeline instead.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.set_fonts(fonts());
    for (theme, c, base) in [(Theme::Dark, &DARK, egui::Visuals::dark()), (Theme::Light, &LIGHT, egui::Visuals::light())] {
        ctx.set_visuals_of(theme, visuals(c, base));
    }
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 4.0);
        s.spacing.button_padding = egui::vec2(8.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        s.spacing.window_margin = egui::Margin::same(16);
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.slider_width = 84.0;
        s.interaction.selectable_labels = false;
        let strong = FontFamily::Name(STRONG.into());
        for (style, font) in [
            (TextStyle::Body, FontId::proportional(12.5)),
            (TextStyle::Button, FontId::proportional(12.5)),
            (TextStyle::Small, FontId::proportional(10.5)),
            (TextStyle::Heading, FontId::new(17.0, strong)),
        ] {
            s.text_styles.insert(style, font);
        }
    });
    apply(ctx, user);
}

/// Inter for words, with the icons and egui's own fonts for whatever it doesn't have.
fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    f.font_data.insert("inter".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.ttf"))));
    f.font_data.insert(STRONG.into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Inter-SemiBold.ttf"))));
    f.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".into());
    // Before adding the filled icons, or the plain ones would come first in their family.
    let mut words = f.families[&FontFamily::Proportional].clone();
    egui_phosphor::add_font_bytes_as_family(&mut f, FILLED, egui_phosphor::Variant::Fill.font_bytes());
    egui_phosphor::add_to_fonts(&mut f, egui_phosphor::Variant::Regular);
    words.insert(0, STRONG.into());
    words.insert(1, "phosphor".into());
    f.families.insert(FontFamily::Name(STRONG.into()), words);
    f
}

fn visuals(c: &Colors, base: egui::Visuals) -> egui::Visuals {
    let mut v = base;
    v.panel_fill = c.panel;
    v.window_fill = c.window;
    v.window_stroke = Stroke::new(1.0, c.line);
    v.extreme_bg_color = c.sunken;
    v.faint_bg_color = c.row;
    v.weak_text_color = Some(c.faint_text);
    v.hyperlink_color = c.accent;
    v.selection.bg_fill = c.accent;
    v.selection.stroke = Stroke::new(1.0, c.on_accent);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(6);
    v.slider_trailing_fill = true;
    v.indent_has_left_vline = false;
    let w = &mut v.widgets;
    for (state, fill, edge) in [
        (&mut w.inactive, c.button, Stroke::NONE),
        (&mut w.hovered, c.hover, Stroke::NONE),
        (&mut w.active, c.hover, Stroke::new(1.0, c.accent)),
        (&mut w.open, c.hover, Stroke::NONE),
    ] {
        (state.bg_fill, state.weak_bg_fill, state.bg_stroke) = (fill, fill, edge);
        state.fg_stroke = Stroke::new(1.2, c.text);
        state.corner_radius = CornerRadius::same(4);
        state.expansion = 0.0;
    }
    // Empty checkboxes and the rails of sliders, which are hard to see any fainter.
    w.inactive.bg_fill = c.line;
    w.noninteractive.bg_stroke = Stroke::new(1.0, c.edge);
    w.noninteractive.fg_stroke = Stroke::new(1.0, c.text);
    v
}

pub fn apply(ctx: &egui::Context, user: &Values) {
    let choice = settings::get(settings::THEME, &Values::new(), user);
    ctx.set_theme(match choice {
        Value::Text(t) if t == "dark" => ThemePreference::Dark,
        Value::Text(t) if t == "light" => ThemePreference::Light,
        _ => ThemePreference::System,
    });
}
