//! The buttons, rows and headings that every panel is made of, so they all look and work alike.
//! Each one tells screen readers its plain name, without its icon.

use crate::actions::{ALL, Action, Entry};
use crate::app::App;
use crate::help;
use crate::icons;
use crate::theme::{Colors, STRONG, colors};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontFamily, FontId, Key, Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use egui_phosphor::regular as p;

/// Icons in the filled style, for the few buttons that should stand out.
pub const FILLED: &str = "filled icons";

pub fn icon_font(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn filled(icon: &str, size: f32) -> RichText {
    RichText::new(icon).font(FontId::new(size, FontFamily::Name(FILLED.into())))
}
pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(FontFamily::Name(STRONG.into()))
}

/// What shows when the mouse rests on something: its name, its keys, and what it's for.
pub fn tip(r: Response, name: &str, keys: &str, about: &str) -> Response {
    let show = |ui: &mut Ui| {
        ui.set_max_width(270.0);
        ui.horizontal(|ui| {
            ui.label(strong(name));
            if !keys.is_empty() {
                ui.label(RichText::new(keys).weak());
            }
        });
        if !about.is_empty() {
            ui.label(about);
        }
    };
    if r.enabled() { r.on_hover_ui(show) } else { r.on_disabled_hover_ui(show) }
}

/// How thick a line is: a slider that goes by whole pixels, or smoothly with Option held, and a box
/// to type any number in. Returns whether it changed, and whether that's done with for now.
pub fn width_field(ui: &mut Ui, width: &mut f32, range: std::ops::RangeInclusive<f32>, name: egui::Id) -> (bool, bool) {
    let was = *width;
    ui.horizontal(|ui| {
        // Thin lines matter most, so they get most of the room.
        let slider = egui::Slider::new(width, range.clone()).logarithmic(true).show_value(false);
        let hint = if cfg!(target_os = "macos") { "Hold Option to slide smoothly." } else { "Hold Alt to slide smoothly." };
        let slid = ui.add(slider).labelled_by(name).on_hover_text(hint);
        if slid.changed() {
            *width = if ui.input(|i| i.modifiers.alt) { (*width * 10.0).round() / 10.0 } else { whole(*width, was, slid.dragged()) };
            *width = width.clamp(*range.start(), *range.end());
        }
        let typed = number(ui, width, name, |d| d.range(range).speed(0.2).max_decimals(1).suffix(" px"));
        (slid.changed() || typed.changed(), settled(&slid) || settled(&typed))
    })
    .inner
}
/// Whether someone has just finished dragging or typing a value.
pub fn settled(r: &Response) -> bool {
    r.drag_stopped() || r.lost_focus()
}
/// The whole number nearest to where a slider is. An arrow key always gets to the next one.
fn whole(now: f32, was: f32, dragged: bool) -> f32 {
    if dragged || now.round() != was.round() {
        now.round()
    } else if now > was {
        was.floor() + 1.0
    } else {
        was.ceil() - 1.0
    }
}
/// A box to type a number in, or to drag. While someone is typing it keeps what they typed, even
/// where that gets changed to something that's possible: egui would start the box over then.
pub fn number<N: egui::emath::Numeric>(ui: &mut Ui, v: &mut N, name: egui::Id, set_up: impl for<'a> FnOnce(egui::DragValue<'a>) -> egui::DragValue<'a>) -> Response {
    let key = name.with("typed");
    let typed = ui.data(|d| d.get_temp::<f64>(key));
    if let Some(typed) = typed {
        *v = N::from_f64(typed);
    }
    let r = ui.add(set_up(egui::DragValue::new(v))).labelled_by(name);
    if r.has_focus() && (r.changed() || typed.is_some()) {
        ui.data_mut(|d| d.insert_temp(key, v.to_f64()));
    } else if typed.is_some() {
        ui.data_mut(|d| d.remove::<f64>(key));
    }
    r
}

/// A button with an icon before its name.
pub fn button(ui: &mut Ui, icon: &str, name: &str) -> Response {
    let r = ui.button(format!("{icon}  {name}"));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    r
}
/// An entry in a menu for something that isn't an [`Action`]. It closes the menu.
pub fn menu_item(ui: &mut Ui, icon: &str, name: &str, enabled: bool) -> Response {
    let r = ui.add_enabled(enabled, egui::Button::new((RichText::new(icon).size(15.0).weak(), name)).gap(8.0));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    if r.clicked() {
        ui.close();
    }
    r
}
/// A menu inside a menu, lined up with everything else in it.
pub fn submenu(ui: &mut Ui, icon: &str, name: &str, enabled: bool, contents: impl FnOnce(&mut Ui)) {
    use egui::containers::menu::SubMenuButton;
    let button = egui::Button::new((RichText::new(icon).size(15.0).weak(), name)).gap(8.0).right_text(SubMenuButton::arrow_atom(None));
    let r = ui.add_enabled_ui(enabled, |ui| SubMenuButton::from_button(button).ui(ui, contents).0).inner;
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
}
/// The one button in a window that does what the window is for.
pub fn primary(ui: &mut Ui, enabled: bool, name: &str) -> Response {
    let c = colors(ui);
    let r = ui.add_enabled(enabled, egui::Button::new(strong(name).color(c.on_accent)).fill(c.accent));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    r
}
/// Behind whatever is turned on. The accent color itself is kept for the tool in use and the main
/// buttons, so those are what stands out.
fn soft(c: &Colors) -> Color32 {
    c.panel.lerp_to_gamma(c.accent, 0.22)
}
/// A square button that's only an icon. Its name shows when the mouse rests on it.
pub fn icon_button(ui: &mut Ui, icon: impl Into<RichText>, name: &str, enabled: bool, on: bool) -> Response {
    let c = colors(ui);
    let icon = icon.into().size(16.0);
    let look = if on { egui::Button::new(icon.color(c.accent)).fill(soft(c)) } else { egui::Button::selectable(false, icon) };
    let r = ui.add_enabled(enabled, look.min_size(vec2(28.0, 26.0)));
    r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, name));
    r
}

/// A small button that puts a value back. It only shows when there's something to put back, but it
/// always takes up the same room, so nothing jumps.
pub fn reset(ui: &mut Ui, name: &str, back_to: Option<String>) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(18.0, 18.0), if back_to.is_some() { Sense::click() } else { Sense::hover() });
    let Some(to) = back_to else { return false };
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Reset {name}")));
    let c = colors(ui);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, icons::RESET, icon_font(13.0), if r.hovered() || r.has_focus() { c.accent } else { c.faint_text });
    r.on_hover_text(format!("Back to {to}")).clicked()
}

/// The heading of a part of a panel, which opens and closes it.
pub fn section<R>(ui: &mut Ui, icon: &str, name: &str, open: bool, body: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let c = colors(ui);
    ui.add_space(2.0);
    let id = ui.make_persistent_id(("section", name));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, state.is_open(), name));
    if r.clicked() {
        state.toggle(ui);
    }
    if r.hovered() {
        ui.painter().rect_filled(rect.expand2(vec2(4.0, 0.0)), 4, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    heading_in(ui, rect, icon, name);
    let arrow = if state.is_open() { icons::CARET_DOWN } else { icons::CARET_RIGHT };
    ui.painter().text(rect.right_center() - vec2(2.0, 0.0), Align2::RIGHT_CENTER, arrow, icon_font(12.0), c.faint_text);
    let shown = state.show_body_unindented(ui, |ui| {
        ui.add_space(2.0);
        let r = body(ui);
        ui.add_space(2.0);
        r
    });
    shown.map(|r| r.inner)
}
/// The heading of a panel, or of a part that's always open.
pub fn heading(ui: &mut Ui, icon: &str, name: &str) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
    heading_in(ui, rect, icon, name);
}
fn heading_in(ui: &Ui, rect: Rect, icon: &str, name: &str) {
    let c = colors(ui);
    let paint = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    paint.text(rect.left_center(), Align2::LEFT_CENTER, icon, icon_font(16.0), c.faint_text);
    paint.text(rect.left_center() + vec2(23.0, 0.0), Align2::LEFT_CENTER, name, FontId::new(13.0, FontFamily::Name(STRONG.into())), c.text);
}

/// Names on the left and controls on the right, lined up the same way in every part of a panel.
pub fn grid(name: &str) -> egui::Grid {
    egui::Grid::new(name).num_columns(2).min_col_width(86.0).spacing(vec2(8.0, 4.0))
}

/// How a row in a list stands out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    None,
    /// It's what the buttons under the list are for.
    Chosen,
    /// It's what's open now.
    Open,
}

/// One row of a list, as wide as the panel. The icon has the color its items have on the timeline.
pub fn row(ui: &mut Ui, (icon, color): (&str, Color32), name: RichText, mark: Mark, sense: Sense) -> Response {
    let c = colors(ui);
    let plain = name.text().to_owned();
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), sense);
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, mark != Mark::None, &plain));
    let v = &ui.visuals().widgets;
    let back = match mark {
        Mark::Open | Mark::Chosen => v.inactive.weak_bg_fill,
        Mark::None if r.hovered() => v.hovered.weak_bg_fill,
        Mark::None => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(rect, 4, back);
    if mark == Mark::Open {
        let edge = Rect::from_min_size(rect.min + vec2(0.0, 5.0), vec2(3.0, rect.height() - 10.0));
        ui.painter().rect_filled(edge, 2, c.accent);
    } else if mark == Mark::Chosen {
        ui.painter().rect_stroke(rect, 4, Stroke::new(1.0, c.accent), StrokeKind::Inside);
    }
    ui.painter().text(rect.left_center() + vec2(9.0, 0.0), Align2::LEFT_CENTER, icon, icon_font(16.0), color.lerp_to_gamma(c.text, 0.35));
    let text = egui::WidgetText::from(name).into_galley(ui, Some(egui::TextWrapMode::Truncate), rect.width() - 40.0, egui::TextStyle::Body);
    let at = pos2(rect.left() + 32.0, rect.center().y - text.size().y / 2.0);
    ui.painter().galley(at, text, c.text);
    r
}

/// What a list says while there's nothing in it. The icon only shows if there's room.
pub fn nothing(ui: &mut Ui, icon: &str, text: &str) {
    let c = colors(ui);
    let room = ui.available_height() > 90.0;
    ui.add_space(if room { 10.0 } else { 0.0 });
    ui.vertical_centered(|ui| {
        if room {
            ui.label(RichText::new(icon).size(28.0).color(c.faint_text));
        }
        ui.label(RichText::new(text).weak());
    });
}

/// A window over everything else, which has to be answered or closed first.
pub fn modal(ctx: &egui::Context, id: egui::Id) -> egui::Modal {
    let style = ctx.global_style();
    egui::Modal::new(id).frame(egui::Frame::popup(&style).inner_margin(20).corner_radius(8))
}

/// The first of an action's shortcuts, or nothing if it has none.
pub fn keys_of(ui: &Ui, e: &Entry) -> String {
    e.keys.first().map(|k| key_text(ui, k)).unwrap_or_default()
}
/// All of them, for the list of shortcuts.
pub fn all_keys_of(ui: &Ui, e: &Entry) -> String {
    let mut all: Vec<String> = e.keys.iter().map(|k| key_text(ui, k)).collect();
    // A Mac's two kinds of Delete have the same name.
    all.dedup();
    all.join(" or ")
}
/// A shortcut as this computer writes it: ⇧⌘S or Ctrl+Shift+S.
fn key_text(ui: &Ui, k: &egui::KeyboardShortcut) -> String {
    let (mac, m) = (ui.ctx().os().is_mac(), k.modifiers);
    let key = match k.logical_key {
        Key::Backspace if mac => "Delete",
        // Some fonts have no arrows, so they're spelled out.
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        key => key.symbol_or_name(),
    };
    if mac {
        // The text font has no ⌃⌥⇧⌘, but the icons do.
        let held = [(m.ctrl, p::CONTROL), (m.alt, p::OPTION), (m.shift, p::ARROW_FAT_UP), (m.command || m.mac_cmd, p::COMMAND)];
        return held.iter().filter(|h| h.0).map(|h| h.1).chain([key]).collect();
    }
    let held = [(m.command || m.ctrl, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+")];
    held.iter().filter(|h| h.0).map(|h| h.1).chain([key]).collect()
}
pub fn entry_of(action: Action) -> &'static Entry {
    ALL.iter().find(|e| e.action == action).unwrap_or(&ALL[0])
}

/// How a button for an action looks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Only its icon.
    Icon,
    /// Its icon and name.
    Named,
    /// Those and its keys, for tools.
    Keyed,
}

impl App {
    /// A tool: its icon, with its name and key underneath.
    pub(crate) fn tool_button(&mut self, ui: &mut Ui, e: &Entry, on: bool, size: egui::Vec2) {
        let c = colors(ui);
        let keys = keys_of(ui, e);
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, e.name));
        let v = ui.visuals().widgets.style(&r);
        let (back, ink, soft) = if on {
            (c.accent, c.on_accent, c.on_accent)
        } else if r.hovered() || r.has_focus() {
            (v.weak_bg_fill, c.text, c.faint_text)
        } else {
            (Color32::TRANSPARENT, c.text, c.faint_text)
        };
        let paint = ui.painter();
        paint.rect_filled(rect, CornerRadius::same(4), back);
        let family = if on { FontFamily::Name(FILLED.into()) } else { FontFamily::Proportional };
        paint.text(pos2(rect.center().x, rect.top() + 10.5), Align2::CENTER_CENTER, icons::of(e.action), FontId::new(17.0, family), ink);
        let small = FontId::proportional(10.5);
        let mut words = egui::text::LayoutJob::simple_singleline(e.name.to_owned(), small.clone(), ink);
        words.append(&format!("({keys})"), 3.0, egui::TextFormat::simple(small, soft));
        let words = paint.layout_job(words);
        paint.galley(pos2(rect.center().x - words.size().x / 2.0, rect.bottom() - 1.5 - words.size().y), words, ink);
        if tip(r, e.name, &keys, help::about(e.action)).clicked() {
            self.act(e.action, &ui.ctx().clone());
        }
    }

    /// A button for an action anywhere else, with the name it has at the moment.
    pub(crate) fn action_button(&mut self, ui: &mut Ui, action: Action, look: Look, on: bool) {
        let e = entry_of(action);
        let (can, keys, icon) = (self.can(action), keys_of(ui, e), icons::of(action));
        let name = self.action_name(e);
        let r = if look == Look::Icon {
            icon_button(ui, icon, &name, can, on)
        } else {
            let c = colors(ui);
            let mut text = egui::text::LayoutJob::default();
            let ink = if on { c.accent } else { c.text };
            let font = FontId::proportional(12.5);
            text.append(icon, 0.0, egui::TextFormat::simple(icon_font(15.0), ink));
            text.append(&name, 6.0, egui::TextFormat { valign: egui::Align::Center, ..egui::TextFormat::simple(font.clone(), ink) });
            if look == Look::Keyed {
                let faint = if on { c.accent } else { c.faint_text };
                text.append(&format!("({keys})"), 4.0, egui::TextFormat { valign: egui::Align::Center, ..egui::TextFormat::simple(font, faint) });
            }
            let button = match look {
                Look::Keyed if on => egui::Button::new(text).fill(soft(c)),
                Look::Keyed => egui::Button::selectable(false, text),
                _ => egui::Button::new(text),
            };
            let r = ui.add_enabled(can, button);
            r.widget_info(|| WidgetInfo::selected(Role::Button, can, on, &name));
            r
        };
        if tip(r, &name, &keys, help::about(action)).clicked() {
            self.act(action, &ui.ctx().clone());
        }
    }

    /// Buttons for whichever of these can be used now.
    pub(crate) fn action_buttons(&mut self, ui: &mut Ui, list: &[Action]) {
        ui.horizontal_wrapped(|ui| {
            for a in list {
                if self.can(*a) {
                    self.action_button(ui, *a, Look::Named, false);
                }
            }
        });
    }
}
