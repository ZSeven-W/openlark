//! One line of text for rows that mix scripts.
//!
//! `jian_ui::text()` takes its baseline from the fonts a string happens to use
//! and its width from an estimate, so a count next to a Chinese label sits too
//! high and the gap between them varies. This element centers every string on
//! the same baseline and takes its real width.

use jian_a11y::accesskit::Role;
use jian_ui::prelude::*;
use jian_ui::{A11yNodeSpec, LayoutId, Length, Painter, Style};
use jian_widgets::{TextBaselineRequest, TextLayout};

use crate::views::op_scene::line_width;

const FAMILY: &str = "sans-serif";
/// Distance from the middle of the line down to the baseline, in ems: half the
/// height of a capital, which is also where CJK glyphs are centered.
const BASELINE: f32 = 0.37;

/// Create a [`LineText`].
pub fn line_text(content: impl Into<String>) -> LineText {
    LineText {
        content: content.into(),
        color: Color::rgb_u8(0, 0, 0),
        size: 12.0,
        weight: 400,
    }
}

pub struct LineText {
    content: String,
    color: Color,
    size: f32,
    weight: u16,
}

impl LineText {
    pub fn size(mut self, px: f32) -> Self {
        self.size = px.max(1.0);
        self
    }

    pub fn weight(mut self, weight: u16) -> Self {
        self.weight = weight;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    fn width(&self, content: &str) -> f32 {
        line_width(content, FAMILY, self.size, self.weight)
    }

    /// The longest start of the text that fits in `room` with an ellipsis.
    fn shortened(&self, room: f32) -> String {
        let ends: Vec<usize> = self.content.char_indices().map(|(at, _)| at).collect();
        let cut = |chars: usize| format!("{}…", self.content[..ends[chars]].trim_end());
        let fits = ends.partition_point(|&at| {
            self.width(&format!("{}…", self.content[..at].trim_end())) <= room
        });
        cut(fits.saturating_sub(1))
    }
}

impl Element for LineText {
    type RequestLayoutState = f32;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&ElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, f32) {
        let width = self.width(&self.content).ceil();
        let height = Length::Px((self.size * 1.35).ceil());
        let style = Style {
            width: Length::Px(width),
            height,
            min_width: Length::Px(0.0),
            min_height: height,
            flex_shrink: 1.0,
            ..Default::default()
        };
        (window.request_layout(style.to_taffy_style(), &[]), width)
    }

    fn prepaint(
        &mut self,
        _id: Option<&ElementId>,
        bounds: Rect,
        _width: &mut f32,
        window: &mut Window,
        _cx: &mut App,
    ) {
        if !self.content.is_empty() {
            window.register_a11y_node(A11yNodeSpec {
                stable_key: format!("text:{}", self.content),
                role: Role::Label,
                label: Some(self.content.clone()),
                value: None,
                bounds,
                focusable: false,
                disabled: false,
                focus_id: None,
            });
        }
    }

    fn paint(
        &mut self,
        _id: Option<&ElementId>,
        bounds: Rect,
        width: &mut f32,
        _prepaint: &mut (),
        _window: &mut Window,
        _cx: &mut App,
        painter: &mut dyn Painter,
    ) {
        if self.content.is_empty() || bounds.size.x <= 0.0 {
            return;
        }
        let shortened = (bounds.size.x + 0.5 < *width).then(|| self.shortened(bounds.size.x));
        let content = shortened.as_deref().unwrap_or(&self.content);
        let mut y = bounds.origin.y + bounds.size.y * 0.5 + self.size * BASELINE;
        if !painter.text_origin_is_baseline() {
            y -= painter.text_first_baseline(&TextBaselineRequest {
                text: content,
                font_family: FAMILY,
                font_size: self.size,
                font_weight: self.weight,
                italic: false,
                line_height: 0.0,
            });
        }
        let layout = TextLayout::single_run(
            content,
            FAMILY,
            self.size,
            self.color.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(self.weight);
        painter.draw_text(&layout, Point2D::new(bounds.origin.x, y));
    }
}

impl IntoElement for LineText {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_to_the_room_it_has() {
        let line = line_text("openlark-知识图谱-canvas").size(12.0);
        let full = line.width(&line.content);
        for room in [full * 0.75, full * 0.4, 20.0] {
            let cut = line.shortened(room);
            assert!(
                cut.ends_with('…') && line.width(&cut) <= room,
                "{cut} in {room}"
            );
        }
        assert_eq!(line.shortened(0.0), "…");
    }
}
