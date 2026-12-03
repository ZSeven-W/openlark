//! Sub-pixel accurate single-line text + blinking caret element backed by
//! `Painter::measure_text_family_styled` and `jian_ui::caret_blink_visible()`.
//!
//! Uses the exact same font shaper (`"sans-serif"`, weight, italic) that draws the glyphs so
//! the vertical caret bar always sits flush against the glyph at `caret_byte` across ASCII,
//! CJK, bold, italic, and right-aligned cells.

use jian_ui::prelude::*;
use jian_ui::{LayoutId, Length, Painter, Style};
use jian_widgets::{TextBaselineRequest, TextLayout};

/// Single-line text element with optional sub-pixel accurate blinking vertical caret bar and placeholder.
#[derive(Debug, Clone)]
pub struct CaretTextLine {
    id: Option<ElementId>,
    text: String,
    caret_byte: Option<usize>,
    placeholder: String,
    font_size: f32,
    weight: u16,
    italic: bool,
    color: Color,
    placeholder_color: Color,
    caret_color: Color,
    align_right: bool,
    align_center: bool,
}

impl CaretTextLine {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            id: None,
            text: text.into(),
            caret_byte: None,
            placeholder: String::new(),
            font_size: 14.0,
            weight: 400,
            italic: false,
            color: Color::rgb_u8(31, 35, 41),
            placeholder_color: Color::rgb_u8(143, 149, 158),
            caret_color: Color::rgb_u8(20, 86, 240),
            align_right: false,
            align_center: false,
        }
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn caret(mut self, caret_byte: Option<usize>) -> Self {
        self.caret_byte = caret_byte;
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn size(mut self, px: f32) -> Self {
        self.font_size = px.max(1.0);
        self
    }

    pub fn weight(mut self, weight: u16) -> Self {
        self.weight = weight;
        self
    }

    pub fn italic(mut self, italic: bool) -> Self {
        self.italic = italic;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    pub fn placeholder_color(mut self, color: Color) -> Self {
        self.placeholder_color = color;
        self
    }

    pub fn caret_color(mut self, color: Color) -> Self {
        self.caret_color = color;
        self
    }

    pub fn align_right(mut self, align_right: bool) -> Self {
        self.align_right = align_right;
        self
    }

    pub fn align_center(mut self, align_center: bool) -> Self {
        self.align_center = align_center;
        self
    }
}

fn clamp_char_boundary(s: &str, byte_idx: usize) -> usize {
    let mut idx = byte_idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

impl Element for CaretTextLine {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        self.id.clone()
    }

    fn request_layout(
        &mut self,
        _id: Option<&ElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, ()) {
        let h = (self.font_size * 1.25).ceil().max(15.0);
        let style = Style {
            width: Length::Percent(1.0),
            height: Length::Px(h),
            min_width: Length::Px(4.0),
            flex_grow: 1.0,
            ..Default::default()
        };
        (window.request_layout(style.to_taffy_style(), &[]), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&ElementId>,
        _bounds: Rect,
        _request_layout: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&ElementId>,
        bounds: Rect,
        _request_layout: &mut (),
        _prepaint: &mut (),
        window: &mut Window,
        _cx: &mut App,
        painter: &mut dyn Painter,
    ) {
        let preedit = self
            .caret_byte
            .and_then(|_| window.ime_preedit().filter(|s| !s.is_empty()).map(str::to_owned));

        if let (Some(raw_caret), Some(pre)) = (self.caret_byte, preedit) {
            let safe_caret = clamp_char_boundary(&self.text, raw_caret);
            let prefix = &self.text[..safe_caret];
            let suffix = &self.text[safe_caret..];
            let baseline_sample = if prefix.is_empty() { pre.as_str() } else { prefix };
            let baseline = painter.text_first_baseline(&TextBaselineRequest {
                text: baseline_sample,
                font_family: "sans-serif",
                font_size: self.font_size,
                font_weight: self.weight,
                italic: self.italic,
                line_height: 0.0,
            });
            let prefix_w = if prefix.is_empty() {
                0.0
            } else {
                painter.measure_text_family_styled(
                    prefix,
                    self.font_size,
                    "sans-serif",
                    self.weight,
                    self.italic,
                )
            };
            let pre_w = painter.measure_text_family_styled(
                &pre,
                self.font_size,
                "sans-serif",
                self.weight,
                self.italic,
            );
            let suffix_w = if suffix.is_empty() {
                0.0
            } else {
                painter.measure_text_family_styled(
                    suffix,
                    self.font_size,
                    "sans-serif",
                    self.weight,
                    self.italic,
                )
            };
            let total_w = prefix_w + pre_w + suffix_w;
            let draw_x = if self.align_right {
                bounds.origin.x + (bounds.size.x - total_w - 2.0).max(0.0)
            } else if self.align_center {
                bounds.origin.x + ((bounds.size.x - total_w) * 0.5).max(0.0)
            } else {
                bounds.origin.x
            };
            let caret_w = (self.font_size * 0.14).clamp(1.8, 2.5);
            let caret_top =
                (bounds.origin.y + baseline - self.font_size * 0.88).max(bounds.origin.y);
            let caret_bottom = (bounds.origin.y + baseline + self.font_size * 0.24)
                .min(bounds.origin.y + bounds.size.y);
            let caret_h = (caret_bottom - caret_top)
                .clamp((self.font_size * 1.05).round().min(bounds.size.y), bounds.size.y);
            let text_y = bounds.origin.y
                + if painter.text_origin_is_baseline() {
                    baseline
                } else {
                    0.0
                };

            if !prefix.is_empty() {
                let layout = TextLayout::single_run(
                    prefix,
                    "sans-serif",
                    self.font_size,
                    self.color.to_jian(),
                    Point2D::ZERO,
                )
                .with_font_weight(self.weight)
                .with_italic(self.italic);
                painter.draw_text(&layout, Point2D::new(draw_x, text_y));
            }

            let pre_x = draw_x + prefix_w;
            painter.fill_round_rect(
                Rect::xywh(pre_x, caret_top, pre_w, caret_h),
                3.0,
                Color::rgba_u8(20, 86, 240, 0.08),
            );
            let pre_layout = TextLayout::single_run(
                &pre,
                "sans-serif",
                self.font_size,
                self.color.to_jian(),
                Point2D::ZERO,
            )
            .with_font_weight(self.weight)
            .with_italic(self.italic);
            painter.draw_text(&pre_layout, Point2D::new(pre_x, text_y));
            painter.fill_rect(
                Rect::xywh(pre_x, (caret_bottom - 1.5).max(caret_top), pre_w, 1.5),
                self.caret_color,
            );

            if !suffix.is_empty() {
                let suffix_layout = TextLayout::single_run(
                    suffix,
                    "sans-serif",
                    self.font_size,
                    self.color.to_jian(),
                    Point2D::ZERO,
                )
                .with_font_weight(self.weight)
                .with_italic(self.italic);
                painter.draw_text(&suffix_layout, Point2D::new(pre_x + pre_w, text_y));
            }

            window.set_ime_cursor_rect(Rect::xywh(
                pre_x,
                caret_top,
                pre_w.max(caret_w),
                caret_h,
            ));
            if jian_ui::caret_blink_visible() {
                let max_x = bounds.origin.x + (bounds.size.x - caret_w).max(0.0);
                let caret_x = (pre_x + pre_w).clamp(bounds.origin.x, max_x);
                painter.fill_round_rect(
                    Rect::xywh(caret_x, caret_top, caret_w, caret_h),
                    caret_w * 0.45,
                    self.caret_color,
                );
            }
            return;
        }

        let is_empty = self.text.is_empty();
        let display_str = if is_empty {
            self.placeholder.as_str()
        } else {
            self.text.as_str()
        };
        let draw_color = if is_empty {
            self.placeholder_color
        } else {
            self.color
        };

        let full_w = if display_str.is_empty() {
            0.0
        } else {
            painter.measure_text_family_styled(
                display_str,
                self.font_size,
                "sans-serif",
                self.weight,
                self.italic,
            )
        };

        let draw_x = if self.align_right {
            let content_w = if is_empty { 0.0 } else { full_w };
            bounds.origin.x + (bounds.size.x - content_w - 2.0).max(0.0)
        } else if self.align_center {
            if is_empty {
                bounds.origin.x + (bounds.size.x * 0.5).max(0.0)
            } else {
                bounds.origin.x + ((bounds.size.x - full_w) * 0.5).max(0.0)
            }
        } else {
            bounds.origin.x
        };

        let baseline = painter.text_first_baseline(&TextBaselineRequest {
            text: if display_str.is_empty() {
                "Hg"
            } else {
                display_str
            },
            font_family: "sans-serif",
            font_size: self.font_size,
            font_weight: self.weight,
            italic: self.italic,
            line_height: 0.0,
        });

        if !display_str.is_empty() {
            let layout = TextLayout::single_run(
                display_str,
                "sans-serif",
                self.font_size,
                draw_color.to_jian(),
                Point2D::ZERO,
            )
            .with_font_weight(self.weight)
            .with_italic(self.italic);

            let mut draw_y = bounds.origin.y;
            if painter.text_origin_is_baseline() {
                draw_y += baseline;
            }
            let text_x = if self.align_right && is_empty {
                bounds.origin.x + (bounds.size.x - full_w - 2.0).max(0.0)
            } else if self.align_center && is_empty {
                bounds.origin.x + ((bounds.size.x - full_w) * 0.5).max(0.0)
            } else {
                draw_x
            };
            painter.draw_text(&layout, Point2D::new(text_x, draw_y));
        }

        if let Some(raw_caret) = self.caret_byte {
            let safe_caret = clamp_char_boundary(&self.text, raw_caret);
            let prefix_w = if safe_caret == 0 {
                0.0
            } else {
                painter.measure_text_family_styled(
                    &self.text[..safe_caret],
                    self.font_size,
                    "sans-serif",
                    self.weight,
                    self.italic,
                )
            };
            let caret_w = (self.font_size * 0.14).clamp(1.8, 2.5);
            let caret_top =
                (bounds.origin.y + baseline - self.font_size * 0.88).max(bounds.origin.y);
            let caret_bottom = (bounds.origin.y + baseline + self.font_size * 0.24)
                .min(bounds.origin.y + bounds.size.y);
            let caret_h = (caret_bottom - caret_top)
                .clamp((self.font_size * 1.05).round().min(bounds.size.y), bounds.size.y);
            let max_x = bounds.origin.x + (bounds.size.x - caret_w).max(0.0);
            let caret_x = (draw_x + prefix_w).clamp(bounds.origin.x, max_x);
            let caret_rect = Rect::xywh(caret_x, caret_top, caret_w, caret_h);
            window.set_ime_cursor_rect(caret_rect);
            if jian_ui::caret_blink_visible() {
                painter.fill_round_rect(caret_rect, caret_w * 0.45, self.caret_color);
            }
        }
    }
}

impl IntoElement for CaretTextLine {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}
