use super::{CursorIcon, CursorStyle};

pub(super) fn map_cursor_icon(style: CursorStyle) -> CursorIcon {
    match style {
        CursorStyle::Default => CursorIcon::Default,
        CursorStyle::Pointer => CursorIcon::Pointer,
        CursorStyle::Text => CursorIcon::Text,
        CursorStyle::Grab => CursorIcon::Grab,
        CursorStyle::Grabbing => CursorIcon::Grabbing,
        CursorStyle::NotAllowed => CursorIcon::NotAllowed,
        CursorStyle::EwResize => CursorIcon::EwResize,
        CursorStyle::NsResize => CursorIcon::NsResize,
        CursorStyle::NwseResize => CursorIcon::NwseResize,
        CursorStyle::NeswResize => CursorIcon::NeswResize,
        CursorStyle::Move => CursorIcon::Move,
        CursorStyle::Crosshair => CursorIcon::Crosshair,
    }
}
