//! Which icon goes with what. They're letters of the Phosphor font, so they're drawn like text.

use crate::actions::Action;
use crate::app::Tool;
use egui_phosphor::regular as p;
use engine::{Item, Kind, Layer, Masking, MediaKind, Part, Project};

pub use p::{
    CARET_DOWN, CARET_RIGHT, EYE, EYE_SLASH, FILM_SLATE, FRAME_CORNERS, GEAR, HOUSE, INFO, LIGHTBULB, PALETTE, PAUSE, PLAY,
    PLUS, REPEAT, SLIDERS_HORIZONTAL, SPARKLE, STACK, STOP, SWAP, TIMER, TRASH, WARNING,
};

pub const BRUSH_TIP: &str = p::DOTS_THREE_CIRCLE;
pub const RESET: &str = p::ARROW_COUNTER_CLOCKWISE;
pub const FIND: &str = p::MAGNIFYING_GLASS;
pub const RECENT: &str = p::CLOCK_COUNTER_CLOCKWISE;
pub const PIVOT: &str = p::CROSSHAIR;
pub const LOCKED: &str = p::LOCK_SIMPLE;
pub const UNLOCKED: &str = p::LOCK_SIMPLE_OPEN;
pub const EASING: &str = p::BEZIER_CURVE;

pub fn of(action: Action) -> &'static str {
    match action {
        Action::New => p::FILE_PLUS,
        Action::Open => p::FOLDER_OPEN,
        Action::Save | Action::SaveAs => p::FLOPPY_DISK,
        Action::Import => p::DOWNLOAD_SIMPLE,
        Action::ImportBrushes => p::PAINT_BRUSH_BROAD,
        Action::Export => p::EXPORT,
        Action::Settings => GEAR,
        Action::Quit => p::SIGN_OUT,
        Action::Undo => p::ARROW_U_UP_LEFT,
        Action::Redo => p::ARROW_U_UP_RIGHT,
        Action::Cut | Action::SplitTool | Action::SplitHere => p::SCISSORS,
        Action::Copy => p::COPY,
        Action::Paste => p::CLIPBOARD_TEXT,
        Action::Delete | Action::DeleteLayer => TRASH,
        Action::SelectAll => p::SELECTION_ALL,
        Action::Rename => p::TEXTBOX,
        Action::MakeScene | Action::ScenesPanel => FILM_SLATE,
        Action::SelectColor => p::SELECTION_PLUS,
        Action::TieColor => p::LINK_SIMPLE,
        Action::LinesToFills => p::LINE_SEGMENTS,
        Action::OpenScene => p::SIGN_IN,
        Action::LeaveScene => p::ARROW_BEND_UP_LEFT,
        Action::Tween | Action::TweenWhole => p::PATH,
        Action::RemoveTween => p::X_CIRCLE,
        Action::EditShapes => p::PENCIL_SIMPLE,
        Action::AddKey | Action::DeleteKey => p::DIAMOND,
        Action::OnionSkin => p::INTERSECT,
        Action::FitStage => FRAME_CORNERS,
        Action::Smaller => p::MINUS,
        Action::Bigger => PLUS,
        Action::NewCel => p::FILE_PLUS,
        Action::DuplicateCel => p::COPY_SIMPLE,
        Action::Extend => p::PLUS_SQUARE,
        Action::ExtendTo => p::ARROW_LINE_RIGHT,
        Action::RemoveFrame => p::MINUS_SQUARE,
        Action::RemoveItems => p::X_SQUARE,
        Action::Group => p::BOUNDING_BOX,
        Action::Ungroup => p::SELECTION_SLASH,
        Action::MoveTool => p::ARROWS_OUT_CARDINAL,
        Action::StretchTool => p::ARROWS_HORIZONTAL,
        Action::Link => p::LINK_SIMPLE,
        Action::Unlink => p::LINK_BREAK,
        Action::BreakApart => p::IMAGES,
        Action::Crossfade => p::INTERSECT_SQUARE,
        Action::NewLayer => p::STACK_PLUS,
        Action::NewGuide | Action::GuideLayer => p::RULER,
        Action::NewMask | Action::MaskLayer | Action::MaskedLayer => p::MASK_HAPPY,
        Action::HideLayer => EYE,
        Action::LockLayer => LOCKED,
        Action::Play => PLAY,
        Action::Preview => p::MONITOR_PLAY,
        Action::Record => p::MICROPHONE,
        Action::PreviousFrame => p::CARET_LEFT,
        Action::NextFrame => CARET_RIGHT,
        Action::PreviousItem => p::CARET_DOUBLE_LEFT,
        Action::NextItem => p::CARET_DOUBLE_RIGHT,
        Action::Start => p::SKIP_BACK,
        Action::End => p::SKIP_FORWARD,
        Action::FullScreen => p::ARROWS_OUT,
        Action::ZoomIn => p::MAGNIFYING_GLASS_PLUS,
        Action::ZoomOut => p::MAGNIFYING_GLASS_MINUS,
        Action::Fit => p::ARROWS_OUT_LINE_HORIZONTAL,
        Action::Shortcuts => p::KEYBOARD,
        Action::ShowLog => p::FILE_TEXT,
        Action::Tool(tool) => tool_icon(tool),
    }
}

pub fn tool_icon(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => p::CURSOR,
        Tool::Lasso => p::LASSO,
        Tool::Points => p::BEZIER_CURVE,
        Tool::Brush => p::PAINT_BRUSH,
        Tool::PixelBrush => p::PAINT_BRUSH_BROAD,
        Tool::Eraser => p::ERASER,
        Tool::Line => p::LINE_SEGMENT,
        Tool::Rectangle => p::RECTANGLE,
        Tool::Oval => p::CIRCLE,
        Tool::Bucket => p::PAINT_BUCKET,
        Tool::Gradient => p::GRADIENT,
        Tool::Dropper => p::EYEDROPPER,
        Tool::Text => p::TEXT_T,
    }
}

pub fn media(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Video => p::FILM_STRIP,
        MediaKind::Audio => p::SPEAKER_HIGH,
        MediaKind::Image => p::IMAGE,
    }
}

pub fn item(project: &Project, item: &Item) -> &'static str {
    match &item.kind {
        Kind::Cel(_) => p::PENCIL_SIMPLE,
        Kind::Group(_) => p::BOUNDING_BOX,
        Kind::Instance(_) => FILM_SLATE,
        Kind::Title(_) => p::TEXT_T,
        Kind::Clip(c) if matches!(c.part, Part::Sound(_)) => media(MediaKind::Audio),
        Kind::Clip(c) => media(project.media(c.media).map_or(MediaKind::Video, |m| m.kind)),
    }
}

/// What a layer is for, going by what's first on it.
pub fn layer(project: &Project, layer: &Layer) -> &'static str {
    if layer.guide {
        return p::RULER;
    }
    if layer.masking == Masking::Mask {
        return p::MASK_HAPPY;
    }
    layer.items.first().map_or(p::PENCIL_SIMPLE, |i| match i.kind {
        Kind::Group(_) => p::PENCIL_SIMPLE,
        _ => item(project, i),
    })
}

/// For each group in the settings.
pub fn settings(group: &str) -> &'static str {
    match group {
        "Appearance" => PALETTE,
        "Timeline" => STACK,
        "Playback" => PLAY,
        "Drawing" => p::PAINT_BRUSH,
        "Onion skin" => p::INTERSECT,
        "Exporting" => p::EXPORT,
        "New projects" => p::FILE_PLUS,
        _ => GEAR,
    }
}
