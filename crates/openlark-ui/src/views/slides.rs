use std::cell::Cell;

use jian_kit::prelude::*;
use jian_ui::prelude::*;
use jian_ui::{BoxShadow, LayoutId, Length, Painter, Style};

use openlark_core::model::{SlideElement, SlidePage};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::{OpenLarkAppView, SlideElemDrag};
use crate::caret_text::CaretTextLine;
use crate::icons::{self, IconLayer, SvgIcon};
use crate::text_wrap::hex_color;
use crate::theme::OpenLarkTheme;
use crate::views::slides_extras::{
    self, FooterLayoutPreset, PresenterAnnotationCanvas, PresenterTool, SlideChartKind,
    SlideChartPlot,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlideLayoutKind {
    Cover = 0,
    TitleContent = 1,
    TwoColumn = 2,
    Dashboard = 3,
}

impl SlideLayoutKind {
    const ALL: [SlideLayoutKind; 4] = [
        SlideLayoutKind::Cover,
        SlideLayoutKind::TitleContent,
        SlideLayoutKind::TwoColumn,
        SlideLayoutKind::Dashboard,
    ];

    fn from_u8(v: u8) -> Self {
        match v % 4 {
            0 => Self::Cover,
            1 => Self::TitleContent,
            2 => Self::TwoColumn,
            _ => Self::Dashboard,
        }
    }

    fn as_u8(self) -> u8 {
        self as u8
    }

    fn label(self) -> &'static str {
        match self {
            Self::Cover => "标题页",
            Self::TitleContent => "标题与内容",
            Self::TwoColumn => "双栏对比",
            Self::Dashboard => "数据看板",
        }
    }
}

thread_local! {
    static SLIDES_ZOOM_PCT: Cell<u16> = const { Cell::new(100) };
}

fn current_zoom_pct() -> u16 {
    SLIDES_ZOOM_PCT.with(|z| z.get())
}

fn step_zoom_pct(delta: i16) -> u16 {
    SLIDES_ZOOM_PCT.with(|z| {
        let cur = z.get() as i16;
        let next = (cur + delta).clamp(65, 130) as u16;
        z.set(next);
        next
    })
}

fn cycle_zoom_pct() -> u16 {
    SLIDES_ZOOM_PCT.with(|z| {
        let next = match z.get() {
            85 => 100,
            100 => 115,
            _ => 85,
        };
        z.set(next);
        next
    })
}

fn resolve_page_layout(view: &OpenLarkAppView, page_id: u64, page_idx: usize) -> SlideLayoutKind {
    if let Some(&idx) = view.slide_layout_modes.get(&page_id) {
        SlideLayoutKind::from_u8(idx)
    } else if page_idx == 0 {
        SlideLayoutKind::Cover
    } else {
        SlideLayoutKind::TitleContent
    }
}

fn resolve_page_notes<'a>(view: &'a OpenLarkAppView, page: &'a SlidePage) -> &'a str {
    view.slide_notes
        .get(&page.id)
        .map(|s| s.as_str())
        .unwrap_or(page.notes.as_str())
}

fn resolve_page_transition(view: &OpenLarkAppView, page_id: u64) -> &str {
    view.slide_transitions
        .get(&page_id)
        .map(|s| s.as_str())
        .unwrap_or("淡入")
}

struct AccentSwatch {
    hex: &'static str,
    name: &'static str,
}

const ACCENT_SWATCHES: [AccentSwatch; 6] = [
    AccentSwatch {
        hex: "#1456F0",
        name: "OpenLark蓝",
    },
    AccentSwatch {
        hex: "#00B42A",
        name: "森氧绿",
    },
    AccentSwatch {
        hex: "#7C3AED",
        name: "极光紫",
    },
    AccentSwatch {
        hex: "#ED6D0C",
        name: "晨光橙",
    },
    AccentSwatch {
        hex: "#F54A45",
        name: "朱砂红",
    },
    AccentSwatch {
        hex: "#1F2329",
        name: "极简墨",
    },
];

fn stroke_icon(size: f32, paths: &[&'static str], color: Color, width: f32) -> SvgIcon {
    SvgIcon::new(
        size,
        paths
            .iter()
            .map(|d| IconLayer::Stroke { d, color, width })
            .collect(),
    )
}

fn icon_text_box(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        &[
            "M4 5.5a1.5 1.5 0 0 1 1.5-1.5h13A1.5 1.5 0 0 1 20 5.5v13a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 18.5v-13Z",
            "M8.5 8.5h7",
            "M12 8.5v7.5",
            "M10 16h4",
        ],
        color,
        1.7,
    )
}

fn icon_shapes(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            IconLayer::Stroke {
                d: "M3.5 10a2 2 0 0 1 2-2h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2v-7Z",
                color,
                width: 1.7,
            },
            IconLayer::StrokeOval {
                cx: 15.5,
                cy: 8.5,
                r: 4.5,
                viewbox: 24.0,
                color,
                width: 1.7,
            },
        ],
    )
}

fn icon_table(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        &[
            "M3 5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5Z",
            "M3 9.5h18",
            "M3 14.5h18",
            "M9.5 3v18",
            "M14.5 3v18",
        ],
        color,
        1.65,
    )
}

fn icon_chart(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        &["M3 3v18h18", "M8 17v-5", "M13 17V7", "M18 17v-8"],
        color,
        1.8,
    )
}

fn icon_move_up(size: f32, color: Color) -> SvgIcon {
    stroke_icon(size, &["M12 19V5", "M6 11l6-6 6 6"], color, 1.8)
}

fn icon_move_down(size: f32, color: Color) -> SvgIcon {
    stroke_icon(size, &["M12 5v14", "M18 13l-6 6-6-6"], color, 1.8)
}

struct SlideShapeSpec {
    key: &'static str,
    label: &'static str,
    group: u8,
}

const SLIDE_SHAPES: &[SlideShapeSpec] = &[
    SlideShapeSpec { key: "rectangle", label: "矩形", group: 0 },
    SlideShapeSpec { key: "rounded-rectangle", label: "圆角矩形", group: 0 },
    SlideShapeSpec { key: "parallelogram", label: "平行四边形", group: 0 },
    SlideShapeSpec { key: "ellipse", label: "椭圆", group: 0 },
    SlideShapeSpec { key: "triangle", label: "三角形", group: 0 },
    SlideShapeSpec { key: "right-triangle", label: "直角三角形", group: 0 },
    SlideShapeSpec { key: "diamond", label: "菱形", group: 0 },
    SlideShapeSpec { key: "pentagon", label: "五边形", group: 0 },
    SlideShapeSpec { key: "hexagon", label: "六边形", group: 0 },
    SlideShapeSpec { key: "star", label: "五角星", group: 0 },
    SlideShapeSpec { key: "trapezoid", label: "梯形", group: 0 },
    SlideShapeSpec { key: "line", label: "直线", group: 1 },
    SlideShapeSpec { key: "line-arrow", label: "箭头线", group: 1 },
    SlideShapeSpec { key: "line-double-arrow", label: "双向箭头", group: 1 },
    SlideShapeSpec { key: "arrow-right", label: "向右箭头", group: 2 },
];

fn shape_polygon_points(shape_key: &str) -> &'static [(f32, f32)] {
    match shape_key {
        "triangle" => &[(0.5, 0.06), (0.94, 0.92), (0.06, 0.92)],
        "right-triangle" => &[(0.08, 0.08), (0.92, 0.92), (0.08, 0.92)],
        "diamond" => &[(0.5, 0.06), (0.94, 0.5), (0.5, 0.94), (0.06, 0.5)],
        "pentagon" => &[
            (0.5, 0.06),
            (0.94, 0.38),
            (0.77, 0.92),
            (0.23, 0.92),
            (0.06, 0.38),
        ],
        "hexagon" => &[
            (0.26, 0.08),
            (0.74, 0.08),
            (0.94, 0.5),
            (0.74, 0.92),
            (0.26, 0.92),
            (0.06, 0.5),
        ],
        "star" => &[
            (0.5, 0.06),
            (0.61, 0.36),
            (0.94, 0.36),
            (0.67, 0.56),
            (0.77, 0.92),
            (0.5, 0.70),
            (0.23, 0.92),
            (0.33, 0.56),
            (0.06, 0.36),
            (0.39, 0.36),
        ],
        "parallelogram" => &[(0.24, 0.14), (0.94, 0.14), (0.76, 0.86), (0.06, 0.86)],
        "trapezoid" => &[(0.22, 0.14), (0.78, 0.14), (0.94, 0.86), (0.06, 0.86)],
        "arrow-right" => &[
            (0.06, 0.30),
            (0.58, 0.30),
            (0.58, 0.10),
            (0.94, 0.50),
            (0.58, 0.90),
            (0.58, 0.70),
            (0.06, 0.70),
        ],
        _ => &[],
    }
}

fn slide_shape_icon(shape_key: &str, size: f32, stroke: Color, fill: Option<Color>) -> SvgIcon {
    let mut layers = Vec::new();
    match shape_key {
        "ellipse" => {
            if let Some(fc) = fill {
                layers.push(IconLayer::Oval {
                    cx: 12.0,
                    cy: 12.0,
                    r: 9.0,
                    viewbox: 24.0,
                    color: fc,
                });
            }
            layers.push(IconLayer::StrokeOval {
                cx: 12.0,
                cy: 12.0,
                r: 9.0,
                viewbox: 24.0,
                color: stroke,
                width: 1.8,
            });
        }
        "line" => {
            layers.push(IconLayer::Stroke {
                d: "M3 12h18",
                color: stroke,
                width: 2.0,
            });
        }
        "line-arrow" => {
            layers.push(IconLayer::Stroke {
                d: "M3 12h17",
                color: stroke,
                width: 2.0,
            });
            layers.push(IconLayer::Stroke {
                d: "M15 7l5 5-5 5",
                color: stroke,
                width: 2.0,
            });
        }
        "line-double-arrow" => {
            layers.push(IconLayer::Stroke {
                d: "M4 12h16",
                color: stroke,
                width: 2.0,
            });
            layers.push(IconLayer::Stroke {
                d: "M8 7l-4 5 4 5",
                color: stroke,
                width: 2.0,
            });
            layers.push(IconLayer::Stroke {
                d: "M16 7l4 5-4 5",
                color: stroke,
                width: 2.0,
            });
        }
        _ => {
            let d = match shape_key {
                "rectangle" => "M3 4h18v16H3Z",
                "rounded-rectangle" => {
                    "M6 4h12a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3Z"
                }
                "parallelogram" => "M6 5h15l-3 14H3Z",
                "triangle" => "M12 3l9 17H3Z",
                "right-triangle" => "M4 4l16 16H4Z",
                "diamond" => "M12 2.5L21.5 12 12 21.5 2.5 12Z",
                "pentagon" => "M12 2.5l9 7-3.4 11H6.4L3 9.5Z",
                "hexagon" => "M7 4h10l5 8-5 8H7l-5-8Z",
                "star" => "M12 2.5l2.8 6.2 6.7.7-5 4.5 1.4 6.6-5.9-3.4-5.9 3.4 1.4-6.6-5-4.5 6.7-.7Z",
                "trapezoid" => "M6.5 5h11L21 19H3Z",
                "arrow-right" => "M3 8.5h11V4l7 8-7 8v-4.5H3Z",
                _ => "M5 5h14v14H5Z",
            };
            if let Some(fc) = fill {
                layers.push(IconLayer::Fill {
                    d,
                    viewbox: 24.0,
                    color: fc,
                    even_odd: false,
                });
            }
            layers.push(IconLayer::Stroke {
                d,
                color: stroke,
                width: 1.8,
            });
        }
    }
    SvgIcon::new(size, layers)
}

struct SlideVectorShape {
    shape_key: String,
    fill: Color,
    stroke: Color,
}

impl SlideVectorShape {
    fn new(shape_key: impl Into<String>, fill: Color, stroke: Color) -> Self {
        Self {
            shape_key: shape_key.into(),
            fill,
            stroke,
        }
    }
}

impl Element for SlideVectorShape {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&ElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            width: Length::Percent(1.0),
            height: Length::Percent(1.0),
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
        _window: &mut Window,
        _cx: &mut App,
        painter: &mut dyn Painter,
    ) {
        let w = bounds.size.x.max(4.0);
        let h = bounds.size.y.max(4.0);
        let sw = 1.8;
        let pad = 2.0;
        let inner = Rect::xywh(
            bounds.origin.x + pad,
            bounds.origin.y + pad,
            (w - pad * 2.0).max(2.0),
            (h - pad * 2.0).max(2.0),
        );

        match self.shape_key.as_str() {
            "rectangle" => {
                painter.fill_round_rect(inner, 2.0, self.fill);
                painter.stroke_round_rect(inner, 2.0, self.stroke, sw);
            }
            "rounded-rectangle" => {
                let r = (inner.size.x.min(inner.size.y) * 0.14).clamp(6.0, 14.0);
                painter.fill_round_rect(inner, r, self.fill);
                painter.stroke_round_rect(inner, r, self.stroke, sw);
            }
            "ellipse" => {
                painter.fill_oval(inner, self.fill);
                painter.stroke_oval(inner, self.stroke, sw);
            }
            "line" | "line-arrow" | "line-double-arrow" => {
                let y = bounds.origin.y + h * 0.5;
                let x0 = bounds.origin.x + 6.0;
                let x1 = bounds.origin.x + w - 6.0;
                painter.stroke_line(Point2D::new(x0, y), Point2D::new(x1, y), self.stroke, 2.2);
                let ah = (h * 0.22).clamp(6.0, 11.0);
                if self.shape_key == "line-arrow" || self.shape_key == "line-double-arrow" {
                    painter.stroke_line(
                        Point2D::new(x1 - ah, y - ah * 0.72),
                        Point2D::new(x1, y),
                        self.stroke,
                        2.2,
                    );
                    painter.stroke_line(
                        Point2D::new(x1 - ah, y + ah * 0.72),
                        Point2D::new(x1, y),
                        self.stroke,
                        2.2,
                    );
                }
                if self.shape_key == "line-double-arrow" {
                    painter.stroke_line(
                        Point2D::new(x0 + ah, y - ah * 0.72),
                        Point2D::new(x0, y),
                        self.stroke,
                        2.2,
                    );
                    painter.stroke_line(
                        Point2D::new(x0 + ah, y + ah * 0.72),
                        Point2D::new(x0, y),
                        self.stroke,
                        2.2,
                    );
                }
            }
            key => {
                let pts = shape_polygon_points(key);
                if pts.len() >= 3 {
                    let extent = w.max(h);
                    let mut path = String::new();
                    for (idx, &(nx, ny)) in pts.iter().enumerate() {
                        let px = nx * w;
                        let py = ny * h;
                        if idx == 0 {
                            path.push_str(&format!("M{px:.2} {py:.2}"));
                        } else {
                            path.push_str(&format!(" L{px:.2} {py:.2}"));
                        }
                    }
                    path.push('Z');
                    painter.fill_svg_path_with_fill_rule(
                        &path,
                        bounds.origin,
                        extent,
                        extent,
                        self.fill,
                        false,
                    );
                    for i in 0..pts.len() {
                        let (ax, ay) = pts[i];
                        let (bx, by) = pts[(i + 1) % pts.len()];
                        painter.stroke_line(
                            Point2D::new(bounds.origin.x + ax * w, bounds.origin.y + ay * h),
                            Point2D::new(bounds.origin.x + bx * w, bounds.origin.y + by * h),
                            self.stroke,
                            sw,
                        );
                    }
                } else {
                    painter.fill_round_rect(inner, 8.0, self.fill);
                    painter.stroke_round_rect(inner, 8.0, self.stroke, sw);
                }
            }
        }
    }
}

impl IntoElement for SlideVectorShape {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

fn icon_undo(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        &[
            "M9 14L4 9l5-5",
            "M4 9h10.5a5.5 5.5 0 0 1 0 11H11",
        ],
        color,
        1.8,
    )
}

fn icon_redo(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        &[
            "M15 14l5-5-5-5",
            "M20 9H9.5a5.5 5.5 0 0 0 0 11H13",
        ],
        color,
        1.8,
    )
}

fn icon_minus(size: f32, color: Color) -> SvgIcon {
    stroke_icon(size, &["M5 12h14"], color, 1.9)
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in input.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn tint_color(c: Color, alpha: f32) -> Color {
    Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: alpha.clamp(0.0, 1.0),
    }
}

fn wrap_byte_ranges(raw: &str, max_units: usize) -> Vec<(usize, usize)> {
    let limit = max_units.max(8);
    let mut ranges = Vec::new();
    let mut line_start = 0usize;
    let mut units = 0usize;

    for (byte_idx, ch) in raw.char_indices() {
        if ch == '\n' {
            ranges.push((line_start, byte_idx));
            line_start = byte_idx + 1;
            units = 0;
            continue;
        }
        let w = if ch.is_ascii() { 1 } else { 2 };
        if units + w > limit && byte_idx > line_start {
            ranges.push((line_start, byte_idx));
            line_start = byte_idx;
            units = 0;
        }
        units += w;
    }

    ranges.push((line_start, raw.len()));
    ranges
}

#[allow(clippy::too_many_arguments)]
fn render_editable_field_text(
    raw: &str,
    caret: usize,
    focused: bool,
    placeholder: &str,
    font_size: f32,
    weight: u16,
    color: Color,
    muted_color: Color,
    caret_color: Color,
    wrap_units: usize,
) -> Div {
    render_editable_field_text_aligned(
        raw,
        caret,
        focused,
        placeholder,
        font_size,
        weight,
        color,
        muted_color,
        caret_color,
        wrap_units,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_editable_field_text_aligned(
    raw: &str,
    caret: usize,
    focused: bool,
    placeholder: &str,
    font_size: f32,
    weight: u16,
    color: Color,
    muted_color: Color,
    caret_color: Color,
    wrap_units: usize,
    align_center: bool,
) -> Div {
    let mut col = v_flex().w_full().gap(2.0);

    if raw.is_empty() {
        return col.child(
            CaretTextLine::new("")
                .caret(if focused { Some(0) } else { None })
                .placeholder(placeholder)
                .size(font_size)
                .weight(weight)
                .color(color)
                .placeholder_color(muted_color)
                .caret_color(caret_color)
                .align_center(align_center),
        );
    }

    let mut safe_caret = caret.min(raw.len());
    while safe_caret > 0 && !raw.is_char_boundary(safe_caret) {
        safe_caret -= 1;
    }

    let ranges = wrap_byte_ranges(raw, wrap_units);
    let mut caret_drawn = false;

    for &(start, end) in &ranges {
        let has_caret = focused && !caret_drawn && safe_caret >= start && safe_caret <= end;
        let line_caret = if has_caret {
            caret_drawn = true;
            Some(safe_caret.saturating_sub(start))
        } else {
            None
        };
        let slice = &raw[start..end];
        col = col.child(
            CaretTextLine::new(if slice.is_empty() && line_caret.is_none() {
                " "
            } else {
                slice
            })
            .caret(line_caret)
            .size(font_size)
            .weight(weight)
            .color(color)
            .placeholder_color(muted_color)
            .caret_color(caret_color)
            .align_center(align_center),
        );
    }

    col
}

fn handle_slide_drag_move(
    ev_pos: Point2D,
    win: &Window,
    app: &mut App,
    entity: &Entity<OpenLarkAppView>,
) -> bool {
    let Some(stage_rect) = win.element_bounds(&ElementId::from("slides-canvas-card")) else {
        return false;
    };
    let sw = stage_rect.size.x.max(1.0);
    let sh = stage_rect.size.y.max(1.0);
    let nx = ((ev_pos.x - stage_rect.origin.x) / sw) * 1000.0;
    let ny = ((ev_pos.y - stage_rect.origin.y) / sh) * 1000.0;
    entity.update(app, |this, tcx| {
        let Some(drag) = this.slide_elem_drag.clone() else {
            return false;
        };
        match drag {
            SlideElemDrag::Move {
                elem_id,
                start_nx,
                start_ny,
                orig_x,
                orig_y,
                moved,
                ..
            } => {
                let dx = (nx - start_nx).round() as i32;
                let dy = (ny - start_ny).round() as i32;
                if !moved && dx.abs() < 3 && dy.abs() < 3 {
                    return true;
                }
                let mut changed = false;
                if !moved {
                    this.push_slides_undo();
                    this.slide_edit_target = None;
                    if let Some(SlideElemDrag::Move { moved: ref mut m, .. }) =
                        this.slide_elem_drag
                    {
                        *m = true;
                    }
                    changed = true;
                }
                if this.move_slide_element(elem_id, orig_x + dx, orig_y + dy) {
                    changed = true;
                }
                if changed {
                    tcx.notify();
                }
                true
            }
            SlideElemDrag::Resize {
                elem_id,
                corner,
                start_nx,
                start_ny,
                orig_x,
                orig_y,
                orig_w,
                orig_h,
                undo_pushed,
            } => {
                let dx = (nx - start_nx).round() as i32;
                let dy = (ny - start_ny).round() as i32;
                if dx == 0 && dy == 0 {
                    return true;
                }
                if !undo_pushed {
                    this.push_slides_undo();
                    if let Some(SlideElemDrag::Resize {
                        undo_pushed: ref mut up,
                        ..
                    }) = this.slide_elem_drag
                    {
                        *up = true;
                    }
                }
                let (rx, ry, rw, rh) = match corner {
                    0 => {
                        let nw = (orig_w - dx).max(80);
                        let nh = (orig_h - dy).max(48);
                        (orig_x + orig_w - nw, orig_y + orig_h - nh, nw, nh)
                    }
                    1 => {
                        let nw = (orig_w + dx).max(80);
                        let nh = (orig_h - dy).max(48);
                        (orig_x, orig_y + orig_h - nh, nw, nh)
                    }
                    2 => {
                        let nw = (orig_w - dx).max(80);
                        let nh = (orig_h + dy).max(48);
                        (orig_x + orig_w - nw, orig_y, nw, nh)
                    }
                    _ => {
                        let nw = (orig_w + dx).max(80);
                        let nh = (orig_h + dy).max(48);
                        (orig_x, orig_y, nw, nh)
                    }
                };
                if this.resize_slide_element(elem_id, rx, ry, rw, rh) {
                    tcx.notify();
                }
                true
            }
        }
    })
}

fn handle_slide_drag_up(win: &mut Window, app: &mut App, entity: &Entity<OpenLarkAppView>) -> bool {
    entity.update(app, |this, tcx| {
        if let Some(drag) = this.slide_elem_drag.take() {
            if let SlideElemDrag::Move {
                elem_id,
                moved: false,
                was_selected: true,
                ..
            } = drag
            {
                let doc_id = this.active_slides_doc_id;
                let slide_idx = this.active_slide_idx;
                let can_focus_inline = this
                    .snapshot
                    .slides
                    .iter()
                    .find(|d| d.doc_id == doc_id)
                    .and_then(|d| d.pages.get(slide_idx).or_else(|| d.pages.first()))
                    .and_then(|p| p.elements.iter().find(|e| e.id == elem_id))
                    .map(|el| {
                        let is_line = matches!(
                            el.kind.strip_prefix("shape:").unwrap_or(""),
                            "line" | "line-arrow" | "line-double-arrow"
                        );
                        (el.kind.starts_with("shape") && !is_line)
                            || el.kind == "textbox"
                            || el.kind == "chart"
                    })
                    .unwrap_or(false);
                if can_focus_inline {
                    this.focus_slide_field(&format!("elem:{elem_id}"), Some(win));
                }
            }
            win.focus(&this.slide_edit_focus);
            tcx.notify();
            true
        } else {
            false
        }
    })
}

/// Authentic OpenLark 3-pane Presentation Studio with inline editing & fullscreen click-to-advance presenter mode.
pub fn render_slides_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    _window: &mut Window,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let deck = view
        .snapshot
        .slides
        .iter()
        .find(|s| s.doc_id == view.active_slides_doc_id)
        .or_else(|| view.snapshot.slides.first());

    let Some(deck) = deck else {
        return v_flex()
            .id("slides-view")
            .size_full()
            .items_center()
            .justify_center()
            .bg(theme.canvas_bg)
            .child(
                text("暂无演示文稿")
                    .size(14.0)
                    .color(theme.kit.text_muted),
            );
    };

    let dark = matches!(
        theme.kit.mode,
        ThemeMode::Dark | ThemeMode::HighContrastDark
    );
    let total_pages = deck.pages.len();
    let page_idx = view.active_slide_idx.min(total_pages.saturating_sub(1));
    let Some(active_page) = deck.pages.get(page_idx) else {
        return v_flex()
            .id("slides-view")
            .size_full()
            .items_center()
            .justify_center()
            .bg(theme.canvas_bg)
            .child(
                text("暂无幻灯片页面")
                    .size(14.0)
                    .color(theme.kit.text_muted),
            );
    };

    let active_layout = resolve_page_layout(view, active_page.id, page_idx);
    let active_transition = resolve_page_transition(view, active_page.id);
    let active_notes = resolve_page_notes(view, active_page);
    let zoom_pct = current_zoom_pct();

    // True Fullscreen Click-to-Advance Presenter Mode
    if view.presenter_mode {
        return render_presenter_mode(
            view,
            deck.title.as_str(),
            active_page,
            page_idx,
            total_pages,
            active_layout,
            profile,
            dark,
            entity,
        );
    }

    let compact = profile.mode == LayoutMode::Compact;
    let show_left_filmstrip = !compact;
    let shell_left = if profile.mode == LayoutMode::Expanded && !view.sidebar_collapsed {
        crate::shell::SIDEBAR_WIDTH + 1.0
    } else {
        0.0
    };
    let shell_right = if profile.mode == LayoutMode::Expanded
        && ((view.share_drawer_open && !view.web_storage) || view.ai_drawer_open)
    {
        341.0
    } else {
        0.0
    };
    let show_inspector = profile.mode == LayoutMode::Expanded
        && (profile.viewport_width - shell_left - shell_right) >= 820.0;

    let toolbar = render_slides_toolbar(
        page_idx,
        total_pages,
        zoom_pct,
        view.can_undo_active(),
        view.can_redo_active(),
        view.slide_shape_picker_open,
        profile,
        theme,
        entity.clone(),
    );

    let stage_bg = if dark {
        Color::rgb_u8(24, 26, 30) // #181A1E
    } else {
        Color::rgb_u8(238, 240, 243) // #EEF0F3
    };

    let filmstrip_w = if show_left_filmstrip { 193.0 } else { 0.0 };
    let inspector_w = if show_inspector { 225.0 } else { 0.0 };
    let stage_pad = if compact { 12.0 } else { 20.0 };
    let avail_w = (profile.viewport_width
        - shell_left
        - shell_right
        - filmstrip_w
        - inspector_w
        - stage_pad * 2.0)
        .max(260.0);
    let notes_h = if compact { 44.0 } else { 52.0 };
    let compact_rail_h = if compact { 64.0 } else { 0.0 };
    let avail_h = (profile.viewport_height - 52.0 - 53.0 - notes_h - compact_rail_h - stage_pad * 2.0)
        .max(190.0);

    let zoom_factor = (zoom_pct as f32) / 100.0;
    let max_stage_w = (760.0 * zoom_factor).min(avail_w);
    let max_stage_h = (430.0 * zoom_factor).min(avail_h);
    let stage_w = max_stage_w.min(max_stage_h * (16.0 / 9.0)).max(240.0);
    let stage_h = (stage_w * (9.0 / 16.0)).max(150.0);

    let slide_canvas = render_slide_canvas(
        view,
        active_page,
        page_idx,
        total_pages,
        active_layout,
        stage_w,
        stage_h,
        dark,
        false,
        entity.clone(),
    );

    let e_blur_stage = entity.clone();

    let mut center_stage = v_flex()
        .id("slides-center-pane")
        .relative()
        .flex_1()
        .h_full()
        .overflow_hidden()
        .child(
            v_flex()
                .id("slides-stage-backdrop")
                .flex_1()
                .w_full()
                .p(stage_pad)
                .items_center()
                .justify_center()
                .bg(stage_bg)
                .overflow_hidden()
                .on_click(move |_, _, app| {
                    e_blur_stage.update(app, |this, tcx| {
                        let changed = this.slide_edit_target.is_some()
                            || this.selected_slide_elem_id.is_some()
                            || this.slide_shape_picker_open;
                        this.slide_edit_target = None;
                        this.selected_slide_elem_id = None;
                        this.slide_shape_picker_open = false;
                        if changed {
                            tcx.notify();
                        }
                    });
                })
                .child(slide_canvas),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(render_speaker_notes_strip(
            view,
            active_notes,
            page_idx,
            total_pages,
            compact,
            theme,
            entity.clone(),
        ));

    if view.slide_shape_picker_open {
        let picker_left = ((avail_w + stage_pad * 2.0 - 360.0) * 0.5).clamp(8.0, 220.0);
        center_stage = center_stage.child(render_shape_picker_popover(
            view.slide_shape_picker_group,
            picker_left,
            theme,
            dark,
            entity.clone(),
        ));
    }

    let mut studio_body = h_flex().w_full().flex_1().overflow_hidden();

    if show_left_filmstrip {
        studio_body = studio_body
            .child(render_filmstrip_rail(
                view,
                &deck.pages,
                page_idx,
                theme,
                dark,
                entity.clone(),
            ))
            .child(div().w(1.0).h_full().bg(theme.kit.border));
    }

    studio_body = studio_body.child(center_stage);

    if let Some(extras_drawer) =
        slides_extras::render_slides_extras_side_panel(view, active_page, theme, entity.clone())
    {
        studio_body = studio_body.child(extras_drawer);
    }

    if show_inspector {
        let selected_elem = view
            .selected_slide_elem_id
            .and_then(|eid| active_page.elements.iter().find(|e| e.id == eid));
        studio_body = studio_body
            .child(div().w(1.0).h_full().bg(theme.kit.border))
            .child(render_inspector_panel(
                view,
                active_page,
                selected_elem,
                page_idx,
                total_pages,
                deck.revision,
                active_layout,
                active_transition,
                theme,
                dark,
                entity.clone(),
            ));
    }

    let e_key = entity.clone();
    let e_drag_move = entity.clone();
    let e_drag_up = entity.clone();

    let mut root = v_flex()
        .id("slides-view")
        .relative()
        .size_full()
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .track_focus(&view.slide_edit_focus)
        .when(view.slide_edit_target.is_some(), |d| {
            d.a11y_role(jian_ui::accesskit::Role::MultilineTextInput)
        })
        .on_key_down(move |ev, _, app| {
            let mut handled = false;
            e_key.update(app, |this, tcx| {
                handled = this.handle_slide_key(
                    &ev.keystroke.key,
                    &ev.raw_key,
                    ev.keystroke.modifiers,
                );
                if handled {
                    tcx.notify();
                }
            });
            handled
        })
        .on_mouse_move(move |ev, win, app| handle_slide_drag_move(ev.position, win, app, &e_drag_move))
        .on_mouse_up(move |_, win, app| handle_slide_drag_up(win, app, &e_drag_up))
        .child(toolbar)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .when(!compact, |d| {
            d.child(slides_extras::render_slides_extras_toolbar_strip(
                view,
                theme,
                entity.clone(),
            ))
            .child(div().w_full().h(1.0).bg(theme.kit.border))
        })
        .child(studio_body);

    if compact {
        root = root
            .child(div().w_full().h(1.0).bg(theme.kit.border))
            .child(render_compact_filmstrip(
                &deck.pages,
                page_idx,
                theme,
                dark,
                entity.clone(),
            ));
    }

    if !view.presenter_mode {
        if let Some(active_drag) = &view.slide_elem_drag {
            let drag_cursor = match active_drag {
                SlideElemDrag::Move { .. } => CursorStyle::Grabbing,
                SlideElemDrag::Resize { corner, .. } => {
                    if matches!(corner, 0 | 3) {
                        CursorStyle::NwseResize
                    } else {
                        CursorStyle::NeswResize
                    }
                }
            };
            let e_cap_move = entity.clone();
            let e_cap_up = entity;
            root = root.child(
                div()
                    .id("slides-drag-capture")
                    .absolute()
                    .top(0.0)
                    .left(0.0)
                    .size_full()
                    .cursor(drag_cursor)
                    .block_mouse()
                    .on_mouse_move(move |ev, win, app| {
                        handle_slide_drag_move(ev.position, win, app, &e_cap_move)
                    })
                    .on_mouse_up(move |_, win, app| handle_slide_drag_up(win, app, &e_cap_up)),
            );
        }
    }

    root
}

#[allow(clippy::too_many_arguments)]
fn render_slides_toolbar(
    page_idx: usize,
    total_pages: usize,
    zoom_pct: u16,
    can_undo: bool,
    can_redo: bool,
    shape_picker_open: bool,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let compact = profile.mode == LayoutMode::Compact;
    let expanded = profile.mode == LayoutMode::Expanded;
    let can_move_up = page_idx > 0;
    let can_move_down = page_idx + 1 < total_pages;

    let e_add = entity.clone();
    let e_undo = entity.clone();
    let e_redo = entity.clone();
    let e_dup = entity.clone();
    let e_del = entity.clone();
    let e_move_up = entity.clone();
    let e_move_down = entity.clone();
    let e_zoom_out = entity.clone();
    let e_zoom_reset = entity.clone();
    let e_zoom_in = entity.clone();
    let e_pres = entity.clone();

    // Left cluster: Undo / Redo (stacked icon + label, matching apps/web)
    let mut left_group = h_flex()
        .gap(2.0)
        .items_center()
        .flex_shrink_0()
        .when(compact, |d| {
            d.child(
                h_flex()
                    .id("slide-add-page-compact")
                    .h(30.0)
                    .px(9.0)
                    .gap(4.0)
                    .flex_shrink_0()
                    .items_center()
                    .rounded(6.0)
                    .bg(theme.canvas_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        e_add.update(app, |this, tcx| {
                            this.add_slide_page(tcx);
                            tcx.notify();
                        });
                    })
                    .child(icons::add(12.0, theme.kit.accent))
                    .child(
                        text("新建页")
                            .size(11.5)
                            .weight(500)
                            .color(theme.kit.text_primary),
                    ),
            )
        })
        .child(
            v_flex()
                .id("slide-undo-btn")
                .min_w(42.0)
                .h(42.0)
                .px(6.0)
                .gap(2.0)
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(6.0)
                .cursor(if can_undo {
                    CursorStyle::Pointer
                } else {
                    CursorStyle::NotAllowed
                })
                .when(can_undo, |d| {
                    d.hover(|s| s.bg(theme.hover_bg)).on_click(move |_, _, app| {
                        e_undo.update(app, |this, tcx| {
                            this.undo_active_module(tcx);
                            tcx.notify();
                        });
                    })
                })
                .opacity(if can_undo { 1.0 } else { 0.38 })
                .child(icon_undo(14.5, theme.kit.text_secondary))
                .child(
                    text("撤销")
                        .size(11.0)
                        .weight(500)
                        .color(theme.kit.text_secondary),
                ),
        )
        .child(
            v_flex()
                .id("slide-redo-btn")
                .min_w(42.0)
                .h(42.0)
                .px(6.0)
                .gap(2.0)
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(6.0)
                .cursor(if can_redo {
                    CursorStyle::Pointer
                } else {
                    CursorStyle::NotAllowed
                })
                .when(can_redo, |d| {
                    d.hover(|s| s.bg(theme.hover_bg)).on_click(move |_, _, app| {
                        e_redo.update(app, |this, tcx| {
                            this.redo_active_module(tcx);
                            tcx.notify();
                        });
                    })
                })
                .opacity(if can_redo { 1.0 } else { 0.38 })
                .child(icon_redo(14.5, theme.kit.text_secondary))
                .child(
                    text("重做")
                        .size(11.0)
                        .weight(500)
                        .color(theme.kit.text_secondary),
                ),
        );

    if !compact {
        left_group = left_group.child(div().w(1.0).h(24.0).mx(6.0).bg(theme.kit.border));
    }

    // Center cluster: Insert tools (文本 / 图形 / 表格 / 图表) + Page actions (复制 / 删除 / 上移 / 下移)
    let mut center_group = h_flex().flex_1().gap(2.0).items_center().justify_center();
    if !compact {
        let e_text = entity.clone();
        let e_shape_btn = entity.clone();
        let e_table = entity.clone();
        let e_chart = entity.clone();
        let shape_fg = if shape_picker_open {
            theme.kit.accent
        } else {
            theme.kit.text_secondary
        };

        center_group = center_group
            .child(
                v_flex()
                    .id("slide-ins-text")
                    .min_w(44.0)
                    .h(42.0)
                    .px(7.0)
                    .gap(2.0)
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(6.0)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, win, app| {
                        e_text.update(app, |this, tcx| {
                            this.add_slide_element("text", Some(win), tcx);
                            tcx.notify();
                        });
                    })
                    .child(icon_text_box(16.5, theme.kit.text_secondary))
                    .child(
                        text("文本")
                            .size(11.0)
                            .weight(500)
                            .color(theme.kit.text_secondary),
                    ),
            )
            .child(
                v_flex()
                    .id("slide-ins-shape")
                    .min_w(48.0)
                    .h(42.0)
                    .px(7.0)
                    .gap(2.0)
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(6.0)
                    .cursor_pointer()
                    .when(shape_picker_open, |d| {
                        d.bg(tint_color(theme.kit.accent, 0.10))
                    })
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, win, app| {
                        e_shape_btn.update(app, |this, tcx| {
                            this.slide_shape_picker_open = !this.slide_shape_picker_open;
                            if this.slide_shape_picker_open {
                                win.focus(&this.slide_edit_focus);
                            }
                            tcx.notify();
                        });
                    })
                    .child(icon_shapes(16.5, shape_fg))
                    .child(
                        h_flex()
                            .gap(2.0)
                            .items_center()
                            .child(text("图形").size(11.0).weight(500).color(shape_fg))
                            .child(icons::chevron_down(8.5, shape_fg)),
                    ),
            )
            .child(
                v_flex()
                    .id("slide-ins-table")
                    .min_w(44.0)
                    .h(42.0)
                    .px(7.0)
                    .gap(2.0)
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(6.0)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, win, app| {
                        e_table.update(app, |this, tcx| {
                            this.add_slide_element("table", Some(win), tcx);
                            tcx.notify();
                        });
                    })
                    .child(icon_table(16.5, theme.kit.text_secondary))
                    .child(
                        text("表格")
                            .size(11.0)
                            .weight(500)
                            .color(theme.kit.text_secondary),
                    ),
            )
            .child(
                v_flex()
                    .id("slide-ins-chart")
                    .min_w(44.0)
                    .h(42.0)
                    .px(7.0)
                    .gap(2.0)
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(6.0)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, win, app| {
                        e_chart.update(app, |this, tcx| {
                            this.add_slide_element("chart", Some(win), tcx);
                            tcx.notify();
                        });
                    })
                    .child(icon_chart(16.5, theme.kit.text_secondary))
                    .child(
                        text("图表")
                            .size(11.0)
                            .weight(500)
                            .color(theme.kit.text_secondary),
                    ),
            );

        center_group = center_group
            .child(div().w(1.0).h(22.0).mx(6.0).bg(theme.kit.border))
            .child(
                v_flex()
                    .id("slide-dup-page")
                    .min_w(40.0)
                    .h(42.0)
                    .px(6.0)
                    .gap(2.0)
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(6.0)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        e_dup.update(app, |this, tcx| {
                            this.duplicate_active_slide(tcx);
                            tcx.notify();
                        });
                    })
                    .child(icons::copy(14.5, theme.kit.text_secondary))
                    .child(
                        text("复制")
                            .size(11.0)
                            .weight(500)
                            .color(theme.kit.text_secondary),
                    ),
            )
            .child(
                v_flex()
                    .id("slide-del-page")
                    .min_w(40.0)
                    .h(42.0)
                    .px(6.0)
                    .gap(2.0)
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(6.0)
                    .cursor(if total_pages > 1 {
                        CursorStyle::Pointer
                    } else {
                        CursorStyle::NotAllowed
                    })
                    .when(total_pages > 1, |d| {
                        d.hover(|s| s.bg(theme.hover_bg)).on_click(move |_, _, app| {
                            e_del.update(app, |this, tcx| {
                                this.delete_active_slide(tcx);
                                tcx.notify();
                            });
                        })
                    })
                    .when(total_pages <= 1, |d| d.opacity(0.38))
                    .child(icons::trash(14.5, theme.kit.text_secondary))
                    .child(
                        text("删除")
                            .size(11.0)
                            .weight(500)
                            .color(theme.kit.text_secondary),
                    ),
            );

        if expanded {
            center_group = center_group
                .child(
                    v_flex()
                        .id("slide-move-up")
                        .min_w(40.0)
                        .h(42.0)
                        .px(6.0)
                        .gap(2.0)
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .rounded(6.0)
                        .cursor(if can_move_up {
                            CursorStyle::Pointer
                        } else {
                            CursorStyle::NotAllowed
                        })
                        .when(can_move_up, |d| {
                            d.hover(|s| s.bg(theme.hover_bg)).on_click(move |_, _, app| {
                                e_move_up.update(app, |this, tcx| {
                                    this.move_active_slide(-1, tcx);
                                    tcx.notify();
                                });
                            })
                        })
                        .when(!can_move_up, |d| d.opacity(0.38))
                        .child(icon_move_up(14.5, theme.kit.text_secondary))
                        .child(
                            text("上移")
                                .size(11.0)
                                .weight(500)
                                .color(theme.kit.text_secondary),
                        ),
                )
                .child(
                    v_flex()
                        .id("slide-move-down")
                        .min_w(40.0)
                        .h(42.0)
                        .px(6.0)
                        .gap(2.0)
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .rounded(6.0)
                        .cursor(if can_move_down {
                            CursorStyle::Pointer
                        } else {
                            CursorStyle::NotAllowed
                        })
                        .when(can_move_down, |d| {
                            d.hover(|s| s.bg(theme.hover_bg)).on_click(move |_, _, app| {
                                e_move_down.update(app, |this, tcx| {
                                    this.move_active_slide(1, tcx);
                                    tcx.notify();
                                });
                            })
                        })
                        .when(!can_move_down, |d| d.opacity(0.38))
                        .child(icon_move_down(14.5, theme.kit.text_secondary))
                        .child(
                            text("下移")
                                .size(11.0)
                                .weight(500)
                                .color(theme.kit.text_secondary),
                        ),
                );
        }
    }

    // Right cluster: Zoom stepper (- 100% +) & primary 放映 button
    let mut right_group = h_flex().gap(8.0).items_center().flex_shrink_0();

    if !compact {
        right_group = right_group.child(
            h_flex()
                .h(28.0)
                .flex_shrink_0()
                .items_center()
                .rounded(6.0)
                .border_1()
                .border_color(theme.kit.border)
                .bg(theme.canvas_bg)
                .overflow_hidden()
                .child(
                    h_flex()
                        .id("slide-zoom-out")
                        .w(26.0)
                        .h_full()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(move |_, _, app| {
                            let _ = step_zoom_pct(-10);
                            e_zoom_out.update(app, |_, tcx| {
                                tcx.notify();
                            });
                        })
                        .child(icon_minus(12.0, theme.kit.text_secondary)),
                )
                .child(div().w(1.0).h_full().bg(theme.kit.border))
                .child(
                    h_flex()
                        .id("slide-zoom-badge")
                        .h_full()
                        .px(8.0)
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(move |_, _, app| {
                            let _ = cycle_zoom_pct();
                            e_zoom_reset.update(app, |_, tcx| {
                                tcx.notify();
                            });
                        })
                        .child(
                            text(format!("{zoom_pct}%"))
                                .size(11.5)
                                .weight(500)
                                .color(theme.kit.text_secondary),
                        ),
                )
                .child(div().w(1.0).h_full().bg(theme.kit.border))
                .child(
                    h_flex()
                        .id("slide-zoom-in")
                        .w(26.0)
                        .h_full()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(move |_, _, app| {
                            let _ = step_zoom_pct(10);
                            e_zoom_in.update(app, |_, tcx| {
                                tcx.notify();
                            });
                        })
                        .child(icons::add(11.5, theme.kit.text_secondary)),
                ),
        );
    }

    right_group = right_group.child(
        h_flex()
            .id("slide-pres")
            .h(30.0)
            .px(12.0)
            .gap(5.0)
            .flex_shrink_0()
            .items_center()
            .rounded(6.0)
            .bg(theme.kit.accent)
            .cursor_pointer()
            .hover(|s| s.bg(theme.kit.accent_hover))
            .on_click(move |_, win, app| {
                e_pres.update(app, |this, tcx| {
                    this.slide_edit_target = None;
                    this.selected_slide_elem_id = None;
                    this.slide_elem_drag = None;
                    this.slide_shape_picker_open = false;
                    this.presenter_mode = true;
                    win.focus(&this.slide_edit_focus);
                    tcx.notify();
                });
            })
            .child(icons::play(11.0, Color::WHITE))
            .child(text("放映").size(12.5).weight(500).color(Color::WHITE)),
    );

    h_flex()
        .id("slides-toolbar")
        .w_full()
        .h(52.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .bg(theme.canvas_bg)
        .child(left_group)
        .child(center_group)
        .child(right_group)
}

fn render_filmstrip_rail(
    view: &OpenLarkAppView,
    pages: &[SlidePage],
    active_idx: usize,
    theme: OpenLarkTheme,
    dark: bool,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let slide_paper_bg = if dark {
        Color::rgb_u8(32, 36, 42)
    } else {
        Color::WHITE
    };
    let active_ring = Color::rgb_u8(20, 86, 240); // #1456F0

    let mut list_col = v_flex()
        .id("slides-filmstrip-list")
        .w_full()
        .flex_1()
        .px(10.0)
        .py(6.0)
        .gap(10.0)
        .overflow_hidden();

    for (idx, pg) in pages.iter().enumerate() {
        let active = idx == active_idx;
        let pg_accent = hex_color(&pg.accent_hex, active_ring);
        let pg_layout = resolve_page_layout(view, pg.id, idx);
        let e_sel = entity.clone();

        let mut mini_body = v_flex()
            .w_full()
            .flex_1()
            .px(7.0)
            .py(6.0)
            .gap(3.0)
            .overflow_hidden();

        let title_preview = if pg.title.trim().is_empty() {
            "未命名幻灯片".to_string()
        } else {
            truncate_chars(&pg.title, 13)
        };

        if pg_layout == SlideLayoutKind::Cover {
            mini_body = mini_body
                .justify_center()
                .child(div().w(24.0).h(3.0).rounded_full().bg(pg_accent))
                .child(
                    text(title_preview)
                        .size(9.5)
                        .weight(700)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text(truncate_chars(&pg.subtitle, 16))
                        .size(7.5)
                        .color(pg_accent),
                );
        } else {
            mini_body = mini_body.child(
                text(title_preview)
                    .size(9.0)
                    .weight(700)
                    .color(theme.kit.text_primary),
            );
            for bullet in pg.bullets.iter().take(2) {
                mini_body = mini_body.child(
                    h_flex()
                        .w_full()
                        .gap(4.0)
                        .items_center()
                        .child(
                            div()
                                .size(3.5)
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(pg_accent),
                        )
                        .child(
                            text(truncate_chars(bullet, 14))
                                .size(7.5)
                                .color(theme.kit.text_muted),
                        ),
                );
            }
        }

        let mut card = v_flex()
            .relative()
            .flex_1()
            .h(86.0)
            .rounded(5.0)
            .bg(slide_paper_bg)
            .overflow_hidden()
            .when(active, |d| {
                d.border_width(2.0)
                    .border_color(if dark { theme.kit.accent } else { active_ring })
                    .shadow(BoxShadow {
                        offset_x: 0.0,
                        offset_y: 2.0,
                        blur_radius: 8.0,
                        spread_radius: 0.0,
                        color: tint_color(active_ring, 0.18),
                    })
            })
            .when(!active, |d| {
                d.border_1()
                    .border_color(theme.kit.border)
                    .hover(|s| s.border_color(theme.kit.border_strong))
            })
            .child(div().w_full().h(4.0).bg(pg_accent))
            .child(mini_body);

        for elem in pg.elements.iter().take(4) {
            let ex = (elem.x as f32 / 1000.0) * 144.0;
            let ey = (elem.y as f32 / 1000.0) * 82.0 + 4.0;
            let ew = ((elem.w.max(80) as f32 / 1000.0) * 144.0).max(10.0);
            let eh = ((elem.h.max(48) as f32 / 1000.0) * 82.0).max(6.0);
            let el_c = hex_color(&elem.accent_hex, pg_accent);
            card = card.child(
                div()
                    .absolute()
                    .left(ex)
                    .top(ey)
                    .w(ew)
                    .h(eh)
                    .rounded(2.0)
                    .bg(tint_color(el_c, 0.16))
                    .border_1()
                    .border_color(tint_color(el_c, 0.55)),
            );
        }

        list_col = list_col.child(
            h_flex()
                .id(("slide-thumb", idx))
                .w_full()
                .gap(6.0)
                .items_start()
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_sel.update(app, |this, tcx| {
                        this.active_slide_idx = idx;
                        this.slide_edit_target = None;
                        this.selected_slide_elem_id = None;
                        this.slide_shape_picker_open = false;
                        tcx.notify();
                    });
                })
                .child(
                    div()
                        .w(16.0)
                        .pt(4.0)
                        .flex_shrink_0()
                        .child(
                            text(format!("{}", idx + 1))
                                .size(11.0)
                                .weight(if active { 700 } else { 500 })
                                .color(if active {
                                    if dark {
                                        theme.kit.accent
                                    } else {
                                        active_ring
                                    }
                                } else {
                                    theme.kit.text_muted
                                }),
                        ),
                )
                .child(card),
        );
    }

    let e_add_rail = entity.clone();

    v_flex()
        .id("slides-filmstrip")
        .w(192.0)
        .h_full()
        .flex_shrink_0()
        .bg(theme.sidebar_bg)
        .overflow_hidden()
        .child(
            h_flex()
                .w_full()
                .h(52.0)
                .px(10.0)
                .gap(6.0)
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .id("slides-filmstrip-add")
                        .flex_1()
                        .h(32.0)
                        .gap(5.0)
                        .items_center()
                        .justify_center()
                        .rounded(6.0)
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.kit.border_strong)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(move |_, _, app| {
                            e_add_rail.update(app, |this, tcx| {
                                this.add_slide_page(tcx);
                                tcx.notify();
                            });
                        })
                        .child(icons::add(12.0, theme.kit.accent))
                        .child(
                            text("新建幻灯片")
                                .size(12.0)
                                .weight(500)
                                .color(theme.kit.text_primary),
                        ),
                )
                .child(
                    text(format!("{} 页", pages.len()))
                        .size(11.0)
                        .color(theme.kit.text_muted),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(list_col)
}

fn render_compact_filmstrip(
    pages: &[SlidePage],
    active_idx: usize,
    theme: OpenLarkTheme,
    dark: bool,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let slide_paper_bg = if dark {
        Color::rgb_u8(32, 36, 42)
    } else {
        Color::WHITE
    };
    let active_ring = Color::rgb_u8(20, 86, 240);

    let mut row = h_flex()
        .id("slides-compact-filmstrip")
        .w_full()
        .h(64.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .bg(theme.sidebar_bg)
        .overflow_hidden();

    for (idx, pg) in pages.iter().take(5).enumerate() {
        let active = idx == active_idx;
        let pg_accent = hex_color(&pg.accent_hex, active_ring);
        let e_sel = entity.clone();

        row = row.child(
            v_flex()
                .id(("slide-thumb", idx))
                .w(78.0)
                .h(46.0)
                .flex_shrink_0()
                .rounded(5.0)
                .bg(slide_paper_bg)
                .overflow_hidden()
                .cursor_pointer()
                .when(active, |d| {
                    d.border_width(2.0).border_color(theme.kit.accent)
                })
                .when(!active, |d| d.border_1().border_color(theme.kit.border))
                .on_click(move |_, _, app| {
                    e_sel.update(app, |this, tcx| {
                        this.active_slide_idx = idx;
                        this.slide_edit_target = None;
                        this.selected_slide_elem_id = None;
                        this.slide_shape_picker_open = false;
                        tcx.notify();
                    });
                })
                .child(div().w_full().h(3.0).bg(pg_accent))
                .child(
                    v_flex()
                        .flex_1()
                        .px(5.0)
                        .py(3.0)
                        .justify_center()
                        .child(
                            text(format!("{}. {}", idx + 1, truncate_chars(&pg.title, 6)))
                                .size(9.0)
                                .weight(if active { 700 } else { 500 })
                                .color(theme.kit.text_primary),
                        ),
                ),
        );
    }

    row
}

#[allow(clippy::too_many_arguments)]
fn render_slide_canvas(
    view: &OpenLarkAppView,
    page: &SlidePage,
    page_idx: usize,
    total_pages: usize,
    layout: SlideLayoutKind,
    stage_w: f32,
    stage_h: f32,
    dark: bool,
    presenter: bool,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let accent = hex_color(&page.accent_hex, Color::rgb_u8(20, 86, 240));
    let edit_blue = Color::rgb_u8(20, 86, 240); // #1456F0
    let edit_fill = tint_color(edit_blue, if dark { 0.14 } else { 0.04 });

    let paper_bg = if dark {
        Color::rgb_u8(32, 36, 42)
    } else {
        Color::WHITE
    };
    let card_surface = if dark {
        Color::rgb_u8(40, 44, 52)
    } else {
        Color::rgb_u8(247, 248, 250)
    };
    let paper_border = if dark {
        Color::rgb_u8(60, 64, 72)
    } else {
        Color::rgb_u8(216, 220, 226)
    };
    let title_fg = if dark {
        Color::rgb_u8(240, 242, 245)
    } else {
        Color::rgb_u8(31, 35, 41)
    };
    let body_fg = if dark {
        Color::rgb_u8(184, 190, 198)
    } else {
        Color::rgb_u8(78, 89, 105)
    };
    let muted_fg = if dark {
        Color::rgb_u8(128, 134, 144)
    } else {
        Color::rgb_u8(143, 149, 158)
    };

    let heading_scale = view.slides_extras.brand_kit.heading_scale.clamp(0.8, 1.4);
    let scale = (stage_w / 760.0).clamp(0.45, 1.48);
    let pad_x = (36.0 * scale).clamp(14.0, 56.0);
    let pad_y = (24.0 * scale).clamp(10.0, 38.0);
    let title_sz = (24.0 * scale * heading_scale).clamp(13.0, 44.0);
    let cover_title_sz = (28.0 * scale * heading_scale).clamp(15.0, 48.0);
    let sub_sz = (13.5 * scale).clamp(9.5, 20.0);
    let bullet_sz = (13.0 * scale).clamp(9.5, 19.0);
    let wrap_title = ((stage_w - pad_x * 2.0) / (title_sz * 0.58)).round() as usize;
    let wrap_cover_title = ((stage_w - pad_x * 2.0) / (cover_title_sz * 0.58)).round() as usize;
    let wrap_sub = ((stage_w - pad_x * 2.0) / (sub_sz * 0.56)).round() as usize;
    let wrap_bullet = ((stage_w - pad_x * 2.0 - 64.0) / (bullet_sz * 0.56)).round() as usize;

    let accent_soft = tint_color(accent, if dark { 0.20 } else { 0.10 });
    let accent_border = tint_color(accent, if dark { 0.36 } else { 0.22 });

    let edit_target = if presenter {
        None
    } else {
        view.slide_edit_target.as_deref()
    };
    let edit_caret = view.slide_edit_caret;

    let is_title_active = edit_target == Some("title");
    let is_sub_active = edit_target == Some("subtitle");

    let e_focus_title = entity.clone();
    let e_focus_sub = entity.clone();

    let make_title_box = |font_sz: f32, wrap_u: usize| -> Div {
        let mut box_div = div()
            .id("slide-field-title")
            .w_full()
            .px(4.0)
            .py(2.0)
            .rounded(5.0)
            .when(!presenter, |d| d.cursor(CursorStyle::Text).block_mouse())
            .when(is_title_active, |d| {
                d.bg(edit_fill)
                    .border_width(1.5)
                    .border_color(edit_blue)
            })
            .when(!presenter && !is_title_active, |d| {
                d.hover(move |s| s.bg(tint_color(edit_blue, 0.04)))
            })
            .child(render_editable_field_text(
                &page.title,
                edit_caret,
                is_title_active,
                "点击编辑幻灯片标题",
                font_sz,
                700,
                title_fg,
                muted_fg,
                edit_blue,
                wrap_u.max(14),
            ));
        if !presenter {
            box_div = box_div.on_click(move |_, win, app| {
                e_focus_title.update(app, |this, tcx| {
                    this.focus_slide_field("title", Some(win));
                    tcx.notify();
                });
            });
        }
        box_div
    };

    let make_subtitle_box = |font_sz: f32, color: Color, wrap_u: usize| -> Div {
        let mut box_div = div()
            .id("slide-field-subtitle")
            .w_full()
            .px(4.0)
            .py(2.0)
            .rounded(5.0)
            .when(!presenter, |d| d.cursor(CursorStyle::Text).block_mouse())
            .when(is_sub_active, |d| {
                d.bg(edit_fill)
                    .border_width(1.5)
                    .border_color(edit_blue)
            })
            .when(!presenter && !is_sub_active, |d| {
                d.hover(move |s| s.bg(tint_color(edit_blue, 0.04)))
            })
            .child(render_editable_field_text(
                &page.subtitle,
                edit_caret,
                is_sub_active,
                "点击编辑副标题",
                font_sz,
                500,
                color,
                muted_fg,
                edit_blue,
                wrap_u.max(16),
            ));
        if !presenter {
            box_div = box_div.on_click(move |_, win, app| {
                e_focus_sub.update(app, |this, tcx| {
                    this.focus_slide_field("subtitle", Some(win));
                    tcx.notify();
                });
            });
        }
        box_div
    };

    let make_delete_bullet_btn = |bi: usize, show_prominent: bool| -> Div {
        let e_del = entity.clone();
        h_flex()
            .id(("slide-bullet-del", bi))
            .w(18.0)
            .h(18.0)
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .rounded(4.0)
            .cursor_pointer()
            .block_mouse()
            .when(show_prominent, |d| {
                d.bg(tint_color(Color::rgb_u8(245, 74, 69), 0.14))
            })
            .hover(|s| s.bg(tint_color(Color::rgb_u8(245, 74, 69), 0.22)))
            .on_click(move |_, _, app| {
                e_del.update(app, |this, tcx| {
                    this.delete_slide_bullet(bi);
                    tcx.notify();
                });
            })
            .child(icons::close(
                10.0,
                if show_prominent {
                    Color::rgb_u8(216, 57, 49)
                } else {
                    muted_fg
                },
            ))
    };

    let content_area = match layout {
        SlideLayoutKind::Cover => {
            let bullet_count = page.bullets.len().max(1);
            let cols = bullet_count.min(3);
            let card_font = (11.0 * scale).clamp(8.5, 16.0);
            let card_wrap = (((stage_w - pad_x * 2.0) / (cols as f32) - 26.0) / (card_font * 0.58))
                .round()
                .max(11.0) as usize;

            let mut highlights_col = v_flex().w_full().gap((8.0 * scale).clamp(5.0, 12.0));
            for (row_idx, chunk) in page.bullets.chunks(3).enumerate() {
                let mut row = h_flex().w_full().gap((10.0 * scale).clamp(6.0, 14.0));
                for (col_idx, b) in chunk.iter().enumerate() {
                    let bi = row_idx * 3 + col_idx;
                    let target_key = format!("bullet:{bi}");
                    let is_active = edit_target == Some(target_key.as_str());
                    let e_b = entity.clone();

                    let mut card = v_flex()
                        .id(("slide-bullet-card", bi))
                        .flex_1()
                        .p((10.0 * scale).clamp(6.0, 14.0))
                        .gap((5.0 * scale).clamp(3.0, 8.0))
                        .rounded(6.0)
                        .bg(if is_active { edit_fill } else { card_surface })
                        .when(!presenter, |d| d.cursor_pointer().block_mouse())
                        .when(is_active, |d| {
                            d.border_width(1.5).border_color(edit_blue)
                        })
                        .when(!is_active, |d| {
                            d.border_1()
                                .border_color(paper_border)
                                .when(!presenter, |d2| {
                                    d2.hover(move |s| s.border_color(tint_color(edit_blue, 0.55)))
                                })
                        })
                        .child(
                            h_flex()
                                .w_full()
                                .gap(5.0)
                                .items_center()
                                .child(
                                    h_flex()
                                        .px(5.0)
                                        .py(1.5)
                                        .rounded(4.0)
                                        .bg(accent_soft)
                                        .child(
                                            text(format!("0{}", bi + 1))
                                                .size((10.0 * scale).clamp(8.0, 13.0))
                                                .weight(700)
                                                .color(accent),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .h(1.5)
                                        .rounded_full()
                                        .bg(accent_border),
                                )
                                .when(!presenter && is_active, |d| {
                                    d.child(make_delete_bullet_btn(bi, true))
                                }),
                        )
                        .child(render_editable_field_text(
                            b,
                            edit_caret,
                            is_active,
                            "点击编辑要点",
                            card_font,
                            400,
                            body_fg,
                            muted_fg,
                            edit_blue,
                            card_wrap,
                        ));

                    if !presenter {
                        card = card.on_click(move |_, win, app| {
                            e_b.update(app, |this, tcx| {
                                this.focus_slide_field(&target_key, Some(win));
                                tcx.notify();
                            });
                        });
                    }
                    row = row.child(card);
                }
                highlights_col = highlights_col.child(row);
            }

            v_flex()
                .w_full()
                .flex_1()
                .px(pad_x)
                .py(pad_y)
                .justify_between()
                .overflow_hidden()
                .child(
                    v_flex()
                        .w_full()
                        .gap((8.0 * scale).clamp(4.0, 12.0))
                        .child(
                            h_flex().gap(6.0).items_center().child(
                                h_flex()
                                    .px((9.0 * scale).clamp(6.0, 12.0))
                                    .py((3.0 * scale).clamp(2.0, 5.0))
                                    .gap(5.0)
                                    .items_center()
                                    .rounded_full()
                                    .bg(accent_soft)
                                    .border_1()
                                    .border_color(accent_border)
                                    .child(div().size(5.0).rounded_full().bg(accent))
                                    .child(
                                        text("KEYNOTE · OpenLark 演示文稿")
                                            .size((10.5 * scale).clamp(8.0, 14.0))
                                            .weight(600)
                                            .color(accent),
                                    ),
                            ),
                        )
                        .child(make_title_box(cover_title_sz, wrap_cover_title))
                        .child(make_subtitle_box(sub_sz, accent, wrap_sub))
                        .child(
                            div()
                                .w((56.0 * scale).clamp(32.0, 76.0))
                                .h(3.0)
                                .rounded_full()
                                .bg(accent),
                        ),
                )
                .child(highlights_col)
        }
        SlideLayoutKind::TitleContent => {
            let mut bullets_col = v_flex()
                .w_full()
                .flex_1()
                .gap((8.0 * scale).clamp(4.0, 12.0))
                .justify_center()
                .overflow_hidden();

            for (bi, bullet) in page.bullets.iter().enumerate() {
                let target_key = format!("bullet:{bi}");
                let is_active = edit_target == Some(target_key.as_str());
                let e_b = entity.clone();

                let mut row_card = h_flex()
                    .id(("slide-bullet-card", bi))
                    .w_full()
                    .px((12.0 * scale).clamp(8.0, 16.0))
                    .py((8.0 * scale).clamp(5.0, 12.0))
                    .gap((10.0 * scale).clamp(6.0, 12.0))
                    .items_center()
                    .rounded(7.0)
                    .bg(if is_active { edit_fill } else { card_surface })
                    .when(!presenter, |d| d.cursor_pointer().block_mouse())
                    .when(is_active, |d| {
                        d.border_width(1.5).border_color(edit_blue)
                    })
                    .when(!is_active, |d| {
                        d.border_1()
                            .border_color(paper_border)
                            .when(!presenter, |d2| {
                                d2.hover(move |s| s.border_color(tint_color(edit_blue, 0.55)))
                            })
                    })
                    .child(
                        h_flex()
                            .w((24.0 * scale).clamp(18.0, 30.0))
                            .h((24.0 * scale).clamp(18.0, 30.0))
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .rounded(6.0)
                            .bg(accent_soft)
                            .child(
                                text(format!("0{}", bi + 1))
                                    .size((10.5 * scale).clamp(8.0, 13.5))
                                    .weight(700)
                                    .color(accent),
                            ),
                    )
                    .child(div().flex_1().child(render_editable_field_text(
                        bullet,
                        edit_caret,
                        is_active,
                        "点击输入要点内容（Enter 新增一行）",
                        bullet_sz,
                        500,
                        body_fg,
                        muted_fg,
                        edit_blue,
                        wrap_bullet.max(16),
                    )))
                    .when(!presenter && is_active, |d| {
                        d.child(make_delete_bullet_btn(bi, true))
                    });

                if !presenter {
                    row_card = row_card.on_click(move |_, win, app| {
                        e_b.update(app, |this, tcx| {
                            this.focus_slide_field(&target_key, Some(win));
                            tcx.notify();
                        });
                    });
                }

                bullets_col = bullets_col.child(row_card);
            }

            if page.bullets.is_empty() && !presenter {
                let e_add_b = entity.clone();
                bullets_col = bullets_col.child(
                    h_flex()
                        .id("slide-empty-add-bullet")
                        .w_full()
                        .h(40.0)
                        .gap(6.0)
                        .items_center()
                        .justify_center()
                        .rounded(7.0)
                        .bg(card_surface)
                        .border_1()
                        .border_color(paper_border)
                        .cursor_pointer()
                        .block_mouse()
                        .on_click(move |_, win, app| {
                            e_add_b.update(app, |this, tcx| {
                                this.add_slide_bullet("新要点内容", Some(win));
                                tcx.notify();
                            });
                        })
                        .child(icons::add(12.0, accent))
                        .child(text("点击添加本页要点").size(12.0).color(muted_fg)),
                );
            }

            v_flex()
                .w_full()
                .flex_1()
                .px(pad_x)
                .py(pad_y)
                .gap((10.0 * scale).clamp(6.0, 15.0))
                .overflow_hidden()
                .child(
                    v_flex()
                        .w_full()
                        .gap((4.0 * scale).clamp(2.0, 6.0))
                        .child(
                            h_flex()
                                .w_full()
                                .gap(8.0)
                                .items_center()
                                .child(
                                    h_flex()
                                        .flex_shrink_0()
                                        .px(6.0)
                                        .py(2.0)
                                        .rounded(4.0)
                                        .bg(accent_soft)
                                        .child(
                                            text(format!("SLIDE {:02}", page_idx + 1))
                                                .size((9.5 * scale).clamp(7.5, 12.0))
                                                .weight(700)
                                                .color(accent),
                                        ),
                                )
                                .child(div().flex_1().child(make_subtitle_box(
                                    (11.5 * scale).clamp(8.5, 15.0),
                                    muted_fg,
                                    wrap_sub.saturating_sub(10),
                                ))),
                        )
                        .child(make_title_box(title_sz, wrap_title)),
                )
                .child(div().w_full().h(1.0).bg(paper_border))
                .child(bullets_col)
        }
        SlideLayoutKind::TwoColumn => {
            let split_at = page.bullets.len().div_ceil(2);
            let col_font = (12.0 * scale).clamp(9.0, 16.0);
            let col_wrap = (((stage_w - pad_x * 2.0) / 2.0 - 44.0) / (col_font * 0.58))
                .round()
                .max(12.0) as usize;

            let render_col_card =
                |heading: &str, start_idx: usize, items: &[String], accent_tint: bool| -> Div {
                    let mut card = v_flex()
                        .flex_1()
                        .h_full()
                        .p((13.0 * scale).clamp(8.0, 18.0))
                        .gap((7.0 * scale).clamp(4.0, 10.0))
                        .rounded(8.0)
                        .bg(if accent_tint { accent_soft } else { card_surface })
                        .border_1()
                        .border_color(if accent_tint {
                            accent_border
                        } else {
                            paper_border
                        })
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(div().w(4.0).h(12.0).rounded_full().bg(accent))
                                .child(
                                    text(heading)
                                        .size((12.5 * scale).clamp(9.5, 16.0))
                                        .weight(700)
                                        .color(title_fg),
                                ),
                        );
                    for (offset, b) in items.iter().enumerate() {
                        let bi = start_idx + offset;
                        let target_key = format!("bullet:{bi}");
                        let is_active = edit_target == Some(target_key.as_str());
                        let e_b = entity.clone();

                        let mut row = h_flex()
                            .id(("slide-bullet-card", bi))
                            .w_full()
                            .px(5.0)
                            .py(3.0)
                            .gap(6.0)
                            .items_start()
                            .rounded(5.0)
                            .when(!presenter, |d| d.cursor_pointer().block_mouse())
                            .when(is_active, |d| {
                                d.bg(edit_fill)
                                    .border_width(1.5)
                                    .border_color(edit_blue)
                            })
                            .child(
                                div()
                                    .pt(5.0)
                                    .flex_shrink_0()
                                    .child(div().size(5.0).rounded_full().bg(accent)),
                            )
                            .child(div().flex_1().child(render_editable_field_text(
                                b,
                                edit_caret,
                                is_active,
                                "点击编辑要点",
                                col_font,
                                400,
                                body_fg,
                                muted_fg,
                                edit_blue,
                                col_wrap,
                            )))
                            .when(!presenter && is_active, |d| {
                                d.child(make_delete_bullet_btn(bi, true))
                            });
                        if !presenter {
                            row = row.on_click(move |_, win, app| {
                                e_b.update(app, |this, tcx| {
                                    this.focus_slide_field(&target_key, Some(win));
                                    tcx.notify();
                                });
                            });
                        }
                        card = card.child(row);
                    }
                    if items.is_empty() {
                        card = card.child(
                            text("支持协同对比分析与关键结论提炼")
                                .size((11.5 * scale).clamp(8.5, 14.0))
                                .color(muted_fg),
                        );
                    }
                    card
                };

            let (left_items, right_items) =
                page.bullets.split_at(split_at.min(page.bullets.len()));

            v_flex()
                .w_full()
                .flex_1()
                .px(pad_x)
                .py(pad_y)
                .gap((10.0 * scale).clamp(6.0, 15.0))
                .overflow_hidden()
                .child(
                    v_flex()
                        .w_full()
                        .gap(3.0)
                        .child(make_title_box(title_sz, wrap_title))
                        .child(make_subtitle_box(
                            (12.0 * scale).clamp(9.0, 16.0),
                            accent,
                            wrap_sub,
                        )),
                )
                .child(
                    h_flex()
                        .w_full()
                        .flex_1()
                        .gap((12.0 * scale).clamp(8.0, 16.0))
                        .child(render_col_card("核心能力", 0, left_items, false))
                        .child(render_col_card(
                            "交付价值",
                            left_items.len(),
                            right_items,
                            true,
                        )),
                )
        }
        SlideLayoutKind::Dashboard => {
            let kpis = [
                ("60 FPS".to_string(), "原生 GPU 帧率"),
                ("16:9".to_string(), "高精宽屏矢量排版"),
                (
                    format!("{} 项", page.bullets.len() + page.elements.len() + 2),
                    "当前页结构元素",
                ),
            ];
            let mut kpi_row = h_flex().w_full().gap((10.0 * scale).clamp(6.0, 14.0));
            for (val, caption) in kpis {
                kpi_row = kpi_row.child(
                    v_flex()
                        .flex_1()
                        .p((11.0 * scale).clamp(6.0, 15.0))
                        .gap(3.0)
                        .rounded(7.0)
                        .bg(card_surface)
                        .border_1()
                        .border_color(paper_border)
                        .child(
                            text(val)
                                .size((19.0 * scale).clamp(12.0, 26.0))
                                .weight(700)
                                .color(accent),
                        )
                        .child(
                            text(caption)
                                .size((10.5 * scale).clamp(8.0, 13.5))
                                .color(muted_fg),
                        ),
                );
            }

            let mut bars = h_flex()
                .h((42.0 * scale).clamp(26.0, 58.0))
                .gap(5.0)
                .items_end()
                .flex_shrink_0();
            for h_ratio in [0.45_f32, 0.72, 0.58, 0.92, 0.78] {
                bars = bars.child(
                    div()
                        .w((10.0 * scale).clamp(6.0, 14.0))
                        .h(((40.0 * scale).clamp(24.0, 54.0)) * h_ratio)
                        .rounded(3.0)
                        .bg(tint_color(accent, 0.35 + h_ratio * 0.65)),
                );
            }

            let dash_font = (11.5 * scale).clamp(8.5, 15.0);
            let dash_wrap = ((stage_w - pad_x * 2.0 - 130.0) / (dash_font * 0.58))
                .round()
                .max(14.0) as usize;
            let mut insights = v_flex().flex_1().gap((4.0 * scale).clamp(2.0, 6.0));
            for (bi, b) in page.bullets.iter().enumerate() {
                let target_key = format!("bullet:{bi}");
                let is_active = edit_target == Some(target_key.as_str());
                let e_b = entity.clone();

                let mut row = h_flex()
                    .id(("slide-bullet-card", bi))
                    .w_full()
                    .px(5.0)
                    .py(2.0)
                    .gap(6.0)
                    .items_center()
                    .rounded(5.0)
                    .when(!presenter, |d| d.cursor_pointer().block_mouse())
                    .when(is_active, |d| {
                        d.bg(edit_fill)
                            .border_width(1.5)
                            .border_color(edit_blue)
                    })
                    .child(div().size(5.0).flex_shrink_0().rounded_full().bg(accent))
                    .child(div().flex_1().child(render_editable_field_text(
                        b,
                        edit_caret,
                        is_active,
                        "点击编辑指标说明",
                        dash_font,
                        400,
                        body_fg,
                        muted_fg,
                        edit_blue,
                        dash_wrap,
                    )))
                    .when(!presenter && is_active, |d| {
                        d.child(make_delete_bullet_btn(bi, true))
                    });
                if !presenter {
                    row = row.on_click(move |_, win, app| {
                        e_b.update(app, |this, tcx| {
                            this.focus_slide_field(&target_key, Some(win));
                            tcx.notify();
                        });
                    });
                }
                insights = insights.child(row);
            }

            v_flex()
                .w_full()
                .flex_1()
                .px(pad_x)
                .py(pad_y)
                .gap((10.0 * scale).clamp(6.0, 15.0))
                .overflow_hidden()
                .child(
                    v_flex()
                        .w_full()
                        .gap(3.0)
                        .child(make_title_box(title_sz, wrap_title))
                        .child(make_subtitle_box(
                            (11.5 * scale).clamp(8.5, 15.0),
                            muted_fg,
                            wrap_sub,
                        )),
                )
                .child(kpi_row)
                .child(
                    h_flex()
                        .w_full()
                        .flex_1()
                        .p((11.0 * scale).clamp(7.0, 16.0))
                        .gap((14.0 * scale).clamp(8.0, 18.0))
                        .items_center()
                        .rounded(7.0)
                        .bg(accent_soft)
                        .border_1()
                        .border_color(accent_border)
                        .child(insights)
                        .child(bars),
                )
        }
    };

    let brand = &view.slides_extras.brand_kit;
    let footer_h = (28.0 * scale).clamp(20.0, 36.0);
    let footer_label = if brand.footer_text.trim().is_empty() {
        format!("{} 演示文稿", brand.logo_text)
    } else {
        format!("{} · {}", brand.logo_text, brand.footer_text)
    };
    let page_num_str = format!("{:02} / {:02}", page_idx + 1, total_pages);
    let slide_footer = match brand.footer_layout {
        FooterLayoutPreset::CenterBrand => h_flex()
            .w_full()
            .h(footer_h)
            .px(pad_x)
            .items_center()
            .justify_center()
            .gap(12.0)
            .child(icons::slides_color((11.0 * scale).clamp(9.0, 14.0)))
            .child(
                text(footer_label)
                    .size((10.0 * scale).clamp(8.0, 12.5))
                    .color(muted_fg),
            )
            .when(brand.show_page_number, |d| {
                d.child(
                    text(page_num_str)
                        .size((10.0 * scale).clamp(8.0, 12.5))
                        .weight(500)
                        .color(muted_fg),
                )
            }),
        FooterLayoutPreset::Minimal => h_flex()
            .w_full()
            .h(footer_h)
            .px(pad_x)
            .items_center()
            .justify_end()
            .when(brand.show_page_number, |d| {
                d.child(
                    text(page_num_str)
                        .size((10.0 * scale).clamp(8.0, 12.5))
                        .weight(500)
                        .color(muted_fg),
                )
            }),
        FooterLayoutPreset::LeftLogoRightPage => h_flex()
            .w_full()
            .h(footer_h)
            .px(pad_x)
            .items_center()
            .justify_between()
            .child(
                h_flex()
                    .gap(5.0)
                    .items_center()
                    .child(icons::slides_color((11.0 * scale).clamp(9.0, 14.0)))
                    .child(
                        text(footer_label)
                            .size((10.0 * scale).clamp(8.0, 12.5))
                            .color(muted_fg),
                    ),
            )
            .when(brand.show_page_number, |d| {
                d.child(
                    text(page_num_str)
                        .size((10.0 * scale).clamp(8.0, 12.5))
                        .weight(500)
                        .color(muted_fg),
                )
            }),
    };

    let top_stripe_h = if layout == SlideLayoutKind::Cover {
        (7.0 * scale).clamp(5.0, 10.0)
    } else {
        (4.5 * scale).clamp(3.0, 6.5)
    };

    let mut card = v_flex()
        .id("slides-canvas-card")
        .relative()
        .w(stage_w)
        .h(stage_h)
        .when(presenter, |d| d.max_w(1120.0))
        .bg(paper_bg)
        .rounded(if presenter { 8.0 } else { 6.0 })
        .border_1()
        .border_color(paper_border)
        .shadow_md()
        .overflow_hidden()
        .child(div().w_full().h(top_stripe_h).bg(accent))
        .child(content_area)
        .when(brand.show_footer, |d| {
            d.child(div().w_full().h(1.0).bg(paper_border))
                .child(slide_footer)
        });

    if !page.elements.is_empty() {
        card = card.child(render_slide_objects_overlay(
            view,
            page,
            stage_w,
            stage_h,
            scale,
            accent,
            edit_blue,
            edit_fill,
            paper_bg,
            card_surface,
            paper_border,
            title_fg,
            body_fg,
            muted_fg,
            dark,
            presenter,
            entity,
        ));
    }

    card
}

fn render_shape_picker_popover(
    active_group: u8,
    picker_left: f32,
    theme: OpenLarkTheme,
    dark: bool,
    entity: Entity<OpenLarkAppView>,
) -> AnyElement {
    let groups: [(u8, &str); 3] = [(0, "基础"), (1, "线条"), (2, "箭头")];
    let panel_bg = if dark {
        Color::rgb_u8(36, 40, 48)
    } else {
        Color::WHITE
    };
    let tile_hover = if dark {
        Color::rgba_u8(255, 255, 255, 0.08)
    } else {
        Color::rgb_u8(242, 243, 245)
    };

    let mut left_nav = v_flex()
        .w(88.0)
        .h_full()
        .px(6.0)
        .py(8.0)
        .gap(4.0)
        .flex_shrink_0();

    for (gid, glabel) in groups {
        let is_sel = active_group == gid;
        let e_grp = entity.clone();
        left_nav = left_nav.child(
            h_flex()
                .id(("slide-shape-grp", gid as usize))
                .w_full()
                .h(32.0)
                .px(10.0)
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .when(is_sel, |d| {
                    d.bg(tint_color(theme.kit.accent, if dark { 0.22 } else { 0.10 }))
                })
                .when(!is_sel, |d| d.hover(move |s| s.bg(tile_hover)))
                .on_click(move |_, _, app| {
                    e_grp.update(app, |this, tcx| {
                        this.slide_shape_picker_group = gid;
                        tcx.notify();
                    });
                })
                .child(
                    text(glabel)
                        .size(12.5)
                        .weight(if is_sel { 600 } else { 400 })
                        .color(if is_sel {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                ),
        );
    }

    let mut grid_pane = v_flex()
        .flex_1()
        .h_full()
        .px(12.0)
        .py(10.0)
        .gap(8.0)
        .overflow_hidden();

    let group_title = groups
        .iter()
        .find(|(gid, _)| *gid == active_group)
        .map(|(_, l)| *l)
        .unwrap_or("基础");
    grid_pane = grid_pane.child(
        text(format!("{group_title}图形"))
            .size(11.5)
            .weight(500)
            .color(theme.kit.text_muted),
    );

    let specs: Vec<&SlideShapeSpec> = SLIDE_SHAPES
        .iter()
        .filter(|s| s.group == active_group)
        .collect();
    for row_specs in specs.chunks(4) {
        let mut row = h_flex().w_full().gap(6.0).items_center();
        for spec in row_specs {
            let e_pick = entity.clone();
            let shape_kind = format!("shape:{}", spec.key);
            row = row.child(
                v_flex()
                    .id(("slide-shape-item", spec.key.as_ptr() as usize))
                    .w(54.0)
                    .h(52.0)
                    .items_center()
                    .justify_center()
                    .gap(3.0)
                    .rounded(6.0)
                    .cursor_pointer()
                    .hover(move |s| s.bg(tile_hover))
                    .on_click(move |_, win, app| {
                        e_pick.update(app, |this, tcx| {
                            this.add_slide_element(&shape_kind, Some(win), tcx);
                            tcx.notify();
                        });
                    })
                    .child(slide_shape_icon(spec.key, 24.0, theme.kit.text_secondary, None))
                    .child(
                        text(spec.label)
                            .size(9.0)
                            .color(theme.kit.text_muted),
                    ),
            );
        }
        grid_pane = grid_pane.child(row);
    }

    let e_close_picker = entity;
    let picker = div()
        .id("slide-shape-picker-overlay")
        .absolute()
        .top(6.0)
        .left(picker_left)
        .w(360.0)
        .h(268.0)
        .rounded(8.0)
        .bg(panel_bg)
        .border_1()
        .border_color(theme.kit.border_strong)
        .shadow(BoxShadow {
            offset_x: 0.0,
            offset_y: 8.0,
            blur_radius: 24.0,
            spread_radius: 0.0,
            color: Color::rgba_u8(16, 24, 40, 0.16),
        })
        .block_mouse()
        .overflow_hidden()
        .child(
            v_flex()
                .size_full()
                .child(
                    h_flex()
                        .w_full()
                        .h(36.0)
                        .px(14.0)
                        .items_center()
                        .justify_between()
                        .child(
                            v_flex()
                                .h_full()
                                .justify_between()
                                .child(div().h(4.0))
                                .child(
                                    text("形状")
                                        .size(12.5)
                                        .weight(600)
                                        .color(theme.kit.accent),
                                )
                                .child(div().w(28.0).h(2.0).bg(theme.kit.accent)),
                        )
                        .child(icons::icon_button(
                            "slide-shape-picker-close",
                            icons::close(12.5, theme.kit.text_muted),
                            24.0,
                            tile_hover,
                            move |_, _, app| {
                                e_close_picker.update(app, |this, tcx| {
                                    this.slide_shape_picker_open = false;
                                    tcx.notify();
                                });
                            },
                        )),
                )
                .child(div().w_full().h(1.0).bg(theme.kit.border))
                .child(
                    h_flex()
                        .w_full()
                        .flex_1()
                        .child(left_nav)
                        .child(div().w(1.0).h_full().bg(theme.kit.border))
                        .child(grid_pane),
                ),
        );

    deferred(picker).into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_slide_objects_overlay(
    view: &OpenLarkAppView,
    page: &SlidePage,
    stage_w: f32,
    stage_h: f32,
    scale: f32,
    accent: Color,
    edit_blue: Color,
    edit_fill: Color,
    paper_bg: Color,
    card_surface: Color,
    paper_border: Color,
    title_fg: Color,
    body_fg: Color,
    muted_fg: Color,
    dark: bool,
    presenter: bool,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let selected_id = if presenter {
        None
    } else {
        view.selected_slide_elem_id
    };
    let edit_target = if presenter {
        None
    } else {
        view.slide_edit_target.as_deref()
    };
    let edit_caret = view.slide_edit_caret;

    let mut overlay = div()
        .id("slide-objects-overlay")
        .absolute()
        .top(0.0)
        .left(0.0)
        .w(stage_w)
        .h(stage_h);

    for elem in &page.elements {
        let eid = elem.id;
        let (pres_visible, pres_emphasized) = if presenter {
            view.slides_extras.element_presenter_state(page.id, eid)
        } else {
            (true, false)
        };
        if !pres_visible {
            continue;
        }
        let ex_norm = elem.x.max(0);
        let ey_norm = elem.y.max(0);
        let ew_norm = if elem.w > 0 { elem.w } else { 280 };
        let eh_norm = if elem.h > 0 { elem.h } else { 150 };

        let px = (ex_norm as f32 / 1000.0) * stage_w;
        let py = (ey_norm as f32 / 1000.0) * stage_h;
        let pw = ((ew_norm as f32 / 1000.0) * stage_w).max(56.0);
        let ph = ((eh_norm as f32 / 1000.0) * stage_h).max(28.0);

        let is_selected = selected_id == Some(eid);
        let el_accent = hex_color(&elem.accent_hex, accent);
        let el_soft = tint_color(el_accent, if dark { 0.24 } else { 0.14 });
        let target_key = format!("elem:{eid}");
        let is_editing = edit_target == Some(target_key.as_str());

        let inner_body: Div = if elem.kind == "image" {
            crate::workbench::formats::picture(&view.snapshot, view.active_slides_doc_id, &elem.body)
                .unwrap_or_else(|| h_flex().size_full().items_center().justify_center()
                    .child(icons::image_cover(24., muted_fg)))
        } else if elem.kind.starts_with("shape") {
            let shape_key = elem.kind.strip_prefix("shape:").unwrap_or("rounded-rectangle");
            let is_line = matches!(shape_key, "line" | "line-arrow" | "line-double-arrow");
            let mut box_inner = div()
                .relative()
                .size_full()
                .child(SlideVectorShape::new(shape_key, el_soft, el_accent));

            if !is_line {
                let e_focus = entity.clone();
                let tk = target_key.clone();
                let mut label_wrap = h_flex()
                    .id(("slide-shape-label", eid as usize))
                    .absolute()
                    .top(0.0)
                    .left(0.0)
                    .size_full()
                    .px(10.0)
                    .items_center()
                    .justify_center()
                    .when(!presenter && is_editing, |d| d.cursor(CursorStyle::Text))
                    .child(render_editable_field_text_aligned(
                        &elem.title,
                        edit_caret,
                        is_editing,
                        "输入文本",
                        (12.0 * scale).clamp(9.0, 16.0),
                        600,
                        title_fg,
                        muted_fg,
                        edit_blue,
                        18,
                        true,
                    ));
                if !presenter {
                    label_wrap = label_wrap.on_click(move |_, win, app| {
                        e_focus.update(app, |this, tcx| {
                            this.selected_slide_elem_id = Some(eid);
                            this.focus_slide_field(&tk, Some(win));
                            tcx.notify();
                        });
                    });
                }
                box_inner = box_inner.child(label_wrap);
            }
            box_inner
        } else if elem.kind == "table" {
            let mut tbl = v_flex()
                .size_full()
                .rounded(5.0)
                .bg(paper_bg)
                .border_1()
                .border_color(paper_border)
                .shadow_md()
                .overflow_hidden();

            for (r_idx, row) in elem.rows.iter().take(4).enumerate() {
                let is_header = r_idx == 0;
                let mut r_div = h_flex()
                    .w_full()
                    .flex_1()
                    .items_center()
                    .bg(if is_header {
                        tint_color(el_accent, if dark { 0.22 } else { 0.11 })
                    } else if r_idx % 2 == 1 {
                        paper_bg
                    } else {
                        card_surface
                    });

                for (c_idx, cell_val) in row.iter().take(4).enumerate() {
                    if c_idx > 0 {
                        r_div = r_div.child(div().w(1.0).h_full().bg(paper_border));
                    }
                    let cell_key = format!("elem_cell:{eid}:{r_idx}:{c_idx}");
                    let cell_editing = edit_target == Some(cell_key.as_str());
                    let e_cell = entity.clone();
                    let mut c_box = h_flex()
                        .id(("slide-tbl-cell", (eid as usize) * 100 + r_idx * 10 + c_idx))
                        .flex_1()
                        .h_full()
                        .px(6.0)
                        .items_center()
                        .when(cell_editing, |d| d.bg(edit_fill))
                        .when(!presenter, |d| d.cursor(CursorStyle::Text))
                        .child(
                            CaretTextLine::new(cell_val.clone())
                                .caret(if cell_editing { Some(edit_caret) } else { None })
                                .size((10.0 * scale).clamp(8.5, 13.0))
                                .weight(if is_header { 700 } else { 400 })
                                .color(if is_header { title_fg } else { body_fg })
                                .caret_color(edit_blue),
                        );
                    if !presenter {
                        let e_cell_down = entity.clone();
                        let ck_down = cell_key.clone();
                        c_box = c_box
                            .on_mouse_down(move |_, win, app| {
                                e_cell_down.update(app, |this, tcx| {
                                    this.selected_slide_elem_id = Some(eid);
                                    this.slide_elem_drag = None;
                                    this.focus_slide_field(&ck_down, Some(win));
                                    tcx.notify();
                                    true
                                })
                            })
                            .on_click(move |_, win, app| {
                                e_cell.update(app, |this, tcx| {
                                    this.selected_slide_elem_id = Some(eid);
                                    this.focus_slide_field(&cell_key, Some(win));
                                    tcx.notify();
                                });
                            });
                    }
                    r_div = r_div.child(c_box);
                }
                if r_idx > 0 {
                    tbl = tbl.child(div().w_full().h(1.0).bg(paper_border));
                }
                tbl = tbl.child(r_div);
            }
            tbl
        } else if elem.kind == "chart" {
            let chart_kind = view.slides_extras.chart_kind(eid);
            let max_val = elem.bars.iter().map(|(_, v)| *v).max().unwrap_or(100).max(1) as f32;
            let bar_area_h = (ph - 44.0 * scale).clamp(24.0, 96.0);
            let chart_body: Div = if chart_kind == SlideChartKind::Bar {
                let mut bars_row = h_flex()
                    .w_full()
                    .flex_1()
                    .px(10.0)
                    .pb(6.0)
                    .gap(8.0)
                    .items_end()
                    .justify_around();
                for (lbl, val) in elem.bars.iter().take(5) {
                    let ratio = (*val as f32 / max_val).clamp(0.15, 1.0);
                    let bh = (bar_area_h * ratio).max(8.0);
                    bars_row = bars_row.child(
                        v_flex()
                            .flex_1()
                            .gap(2.0)
                            .items_center()
                            .child(
                                text(format!("{val}"))
                                    .size((9.0 * scale).clamp(7.5, 11.5))
                                    .weight(600)
                                    .color(el_accent),
                            )
                            .child(
                                div()
                                    .w((16.0 * scale).clamp(10.0, 26.0))
                                    .h(bh)
                                    .rounded(3.0)
                                    .bg(tint_color(el_accent, 0.55 + 0.45 * ratio)),
                            )
                            .child(
                                text(lbl.as_str())
                                    .size((9.0 * scale).clamp(7.5, 11.5))
                                    .color(muted_fg),
                            ),
                    );
                }
                bars_row
            } else {
                div().w_full().flex_1().child(SlideChartPlot {
                    kind: chart_kind,
                    bars: elem.bars.clone(),
                    accent: el_accent,
                    muted: paper_border,
                })
            };
            let e_ch_title = entity.clone();
            let tk = target_key.clone();
            let mut title_bar = h_flex()
                .id(("slide-chart-title", eid as usize))
                .w_full()
                .px(8.0)
                .py(4.0)
                .justify_between()
                .items_center()
                .bg(el_soft)
                .when(!presenter, |d| d.cursor(CursorStyle::Text))
                .child(
                    CaretTextLine::new(elem.title.clone())
                        .caret(if is_editing { Some(edit_caret) } else { None })
                        .size((10.5 * scale).clamp(8.5, 13.5))
                        .weight(700)
                        .color(el_accent)
                        .caret_color(edit_blue),
                )
                .child(
                    text(chart_kind.label())
                        .size((9.0 * scale).clamp(7.5, 11.0))
                        .color(muted_fg),
                );
            if !presenter {
                title_bar = title_bar.on_click(move |_, win, app| {
                    e_ch_title.update(app, |this, tcx| {
                        this.selected_slide_elem_id = Some(eid);
                        this.focus_slide_field(&tk, Some(win));
                        tcx.notify();
                    });
                });
            }
            v_flex()
                .size_full()
                .rounded(6.0)
                .bg(paper_bg)
                .border_1()
                .border_color(paper_border)
                .shadow_md()
                .overflow_hidden()
                .child(title_bar)
                .child(chart_body)
        } else {
            // Free-positioned editable TextBox
            let e_tb = entity.clone();
            let tk = target_key.clone();
            let mut tb = v_flex()
                .id(("slide-textbox-body", eid as usize))
                .size_full()
                .p(8.0)
                .rounded(5.0)
                .bg(if is_editing { edit_fill } else { tint_color(paper_bg, 0.92) })
                .border_1()
                .border_color(if is_editing { edit_blue } else { paper_border })
                .shadow_md()
                .when(!presenter, |d| d.cursor(CursorStyle::Text))
                .child(render_editable_field_text(
                    &elem.body,
                    edit_caret,
                    is_editing,
                    "点击输入文本",
                    (12.0 * scale).clamp(9.0, 16.0),
                    400,
                    title_fg,
                    muted_fg,
                    edit_blue,
                    ((pw / (12.0 * scale * 0.58)).round().max(10.0)) as usize,
                ));
            if !presenter {
                tb = tb.on_click(move |_, win, app| {
                    e_tb.update(app, |this, tcx| {
                        this.selected_slide_elem_id = Some(eid);
                        this.focus_slide_field(&tk, Some(win));
                        tcx.notify();
                    });
                });
            }
            tb
        };

        let is_moving_this = matches!(
            view.slide_elem_drag,
            Some(SlideElemDrag::Move { elem_id, moved: true, .. }) if elem_id == eid
        );
        let mut wrapper = div()
            .id(("slide-obj", eid as usize))
            .absolute()
            .left(px)
            .top(py)
            .w(pw)
            .h(ph)
            .when(!presenter, |d| {
                d.cursor(if is_moving_this {
                    CursorStyle::Grabbing
                } else {
                    CursorStyle::Move
                })
                .block_mouse()
            })
            .when(!presenter && !is_selected, |d| {
                d.rounded(4.0)
                    .border_1()
                    .border_color(Color::TRANSPARENT)
                    .hover(move |s| s.border_color(tint_color(edit_blue, 0.55)))
            })
            .when(presenter && pres_emphasized, |d| {
                d.rounded(6.0)
                    .border_width(2.5)
                    .border_color(Color::rgb_u8(255, 136, 0))
            })
            .child(inner_body);

        if !presenter {
            let e_down = entity.clone();
            wrapper = wrapper.on_mouse_down(move |ev, win, app| {
                let stage_rect = win
                    .element_bounds(&ElementId::from("slides-canvas-card"))
                    .unwrap_or(Rect::xywh(0.0, 0.0, stage_w, stage_h));
                let sw = stage_rect.size.x.max(1.0);
                let sh = stage_rect.size.y.max(1.0);
                let nx = ((ev.position.x - stage_rect.origin.x) / sw) * 1000.0;
                let ny = ((ev.position.y - stage_rect.origin.y) / sh) * 1000.0;
                e_down.update(app, |this, tcx| {
                    let was_selected = this.selected_slide_elem_id == Some(eid);
                    this.slide_shape_picker_open = false;
                    this.selected_slide_elem_id = Some(eid);
                    this.slide_elem_drag = Some(SlideElemDrag::Move {
                        elem_id: eid,
                        start_nx: nx,
                        start_ny: ny,
                        orig_x: ex_norm,
                        orig_y: ey_norm,
                        moved: false,
                        was_selected,
                    });
                    win.focus(&this.slide_edit_focus);
                    tcx.notify();
                    true
                })
            });

            if is_selected {
                wrapper = wrapper.child(
                    div()
                        .absolute()
                        .top(-1.0)
                        .left(-1.0)
                        .w(pw + 2.0)
                        .h(ph + 2.0)
                        .rounded(4.0)
                        .border_width(1.5)
                        .border_color(edit_blue),
                );
                let handle_coords: [(u8, f32, f32, CursorStyle); 4] = [
                    (0, -5.0, -5.0, CursorStyle::NwseResize),
                    (1, pw - 5.0, -5.0, CursorStyle::NeswResize),
                    (2, -5.0, ph - 5.0, CursorStyle::NeswResize),
                    (3, pw - 5.0, ph - 5.0, CursorStyle::NwseResize),
                ];
                for (corner, hx, hy, cur) in handle_coords {
                    let e_res = entity.clone();
                    wrapper = wrapper.child(
                        div()
                            .id(("slide-obj-handle", (eid as usize) * 10 + corner as usize))
                            .absolute()
                            .left(hx)
                            .top(hy)
                            .size(10.0)
                            .rounded(2.0)
                            .bg(Color::WHITE)
                            .border_width(1.6)
                            .border_color(edit_blue)
                            .cursor(cur)
                            .block_mouse()
                            .hover(move |s| s.bg(edit_blue))
                            .on_mouse_down(move |ev, win, app| {
                                let stage_rect = win
                                    .element_bounds(&ElementId::from("slides-canvas-card"))
                                    .unwrap_or(Rect::xywh(0.0, 0.0, stage_w, stage_h));
                                let sw = stage_rect.size.x.max(1.0);
                                let sh = stage_rect.size.y.max(1.0);
                                let nx = ((ev.position.x - stage_rect.origin.x) / sw) * 1000.0;
                                let ny = ((ev.position.y - stage_rect.origin.y) / sh) * 1000.0;
                                e_res.update(app, |this, tcx| {
                                    this.selected_slide_elem_id = Some(eid);
                                    this.slide_edit_target = None;
                                    this.slide_elem_drag = Some(SlideElemDrag::Resize {
                                        elem_id: eid,
                                        corner,
                                        start_nx: nx,
                                        start_ny: ny,
                                        orig_x: ex_norm,
                                        orig_y: ey_norm,
                                        orig_w: ew_norm,
                                        orig_h: eh_norm,
                                        undo_pushed: false,
                                    });
                                    win.focus(&this.slide_edit_focus);
                                    tcx.notify();
                                    true
                                })
                            }),
                    );
                }
            }
        }

        overlay = overlay.child(wrapper);
    }

    overlay
}

fn render_speaker_notes_strip(
    view: &OpenLarkAppView,
    notes_raw: &str,
    page_idx: usize,
    total_pages: usize,
    compact: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let edit_blue = Color::rgb_u8(20, 86, 240);
    let is_editing = view.slide_edit_target.as_deref() == Some("notes");
    let e_notes = entity;

    h_flex()
        .id("slides-notes-strip")
        .w_full()
        .h(if compact { 44.0 } else { 52.0 })
        .px(16.0)
        .gap(10.0)
        .items_center()
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .child(
            h_flex()
                .flex_shrink_0()
                .gap(5.0)
                .items_center()
                .child(icons::comment(
                    13.0,
                    if is_editing {
                        edit_blue
                    } else {
                        theme.kit.text_muted
                    },
                ))
                .child(
                    text("演讲者备注")
                        .size(12.0)
                        .weight(600)
                        .color(if is_editing {
                            edit_blue
                        } else {
                            theme.kit.text_secondary
                        }),
                ),
        )
        .child(div().w(1.0).h(16.0).flex_shrink_0().bg(theme.kit.border))
        .child(
            h_flex()
                .id("slide-field-notes")
                .flex_1()
                .h(32.0)
                .px(8.0)
                .items_center()
                .rounded(5.0)
                .cursor(CursorStyle::Text)
                .block_mouse()
                .overflow_hidden()
                .when(is_editing, |d| {
                    d.bg(tint_color(edit_blue, 0.05))
                        .border_width(1.5)
                        .border_color(edit_blue)
                })
                .when(!is_editing, |d| {
                    d.hover(|s| s.bg(theme.hover_bg))
                })
                .on_click(move |_, win, app| {
                    e_notes.update(app, |this, tcx| {
                        this.focus_slide_field("notes", Some(win));
                        tcx.notify();
                    });
                })
                .child(render_editable_field_text(
                    notes_raw,
                    view.slide_edit_caret,
                    is_editing,
                    "点击添加演讲者备注，放映模式下仅演讲者可见",
                    12.0,
                    400,
                    theme.kit.text_primary,
                    theme.kit.text_muted,
                    edit_blue,
                    if compact { 32 } else { 90 },
                )),
        )
        .when(!compact, |d| {
            d.child(
                text(format!("第 {} / {} 页", page_idx + 1, total_pages))
                    .size(11.5)
                    .color(theme.kit.text_muted),
            )
        })
}

#[allow(clippy::too_many_arguments)]
fn render_inspector_panel(
    view: &OpenLarkAppView,
    page: &SlidePage,
    selected_elem: Option<&SlideElement>,
    page_idx: usize,
    total_pages: usize,
    revision: u64,
    active_layout: SlideLayoutKind,
    active_transition: &str,
    theme: OpenLarkTheme,
    dark: bool,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    if let Some(elem) = selected_elem {
        let eid = elem.id;
        let elem_accent = elem.accent_hex.trim().to_ascii_uppercase();
        let kind_label = match elem.kind.as_str() {
            "image" => "图片",
            "text" => "文本框",
            "table" => "数据表格",
            "chart" => "统计图表",
            k => SLIDE_SHAPES
                .iter()
                .find(|s| Some(s.key) == k.strip_prefix("shape:"))
                .map(|s| s.label)
                .unwrap_or("矢量图形"),
        };

        let mut el_swatches = h_flex().w_full().gap(8.0).flex_wrap();
        for (idx, sw) in ACCENT_SWATCHES.iter().enumerate() {
            let sw_c = hex_color(sw.hex, theme.kit.accent);
            let is_sel = elem_accent == sw.hex.to_ascii_uppercase();
            let e_col = entity.clone();
            let hex_s = sw.hex;
            el_swatches = el_swatches.child(
                h_flex()
                    .id(("slide-el-swatch", idx))
                    .size(24.0)
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(sw_c)
                    .cursor_pointer()
                    .when(is_sel, |d| {
                        d.border_width(2.0).border_color(theme.kit.text_primary)
                    })
                    .when(!is_sel, |d| {
                        d.border_1().border_color(Color::rgba_u8(0, 0, 0, 0.12))
                    })
                    .on_click(move |_, _, app| {
                        e_col.update(app, |this, tcx| {
                            this.set_slide_element_accent(eid, hex_s);
                            tcx.notify();
                        });
                    })
                    .when(is_sel, |d| d.child(icons::check(12.0, Color::WHITE))),
            );
        }

        let metric_chip = |label: &str, val: i32| -> Div {
            h_flex()
                .flex_1()
                .h(28.0)
                .px(8.0)
                .items_center()
                .justify_between()
                .rounded(5.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(text(label).size(11.0).color(theme.kit.text_muted))
                .child(
                    text(format!("{val}"))
                        .size(11.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
        };

        let e_back = entity.clone();
        let e_front = entity.clone();
        let e_back_z = entity.clone();
        let e_dup_el = entity.clone();
        let e_del_el = entity.clone();

        return v_flex()
            .id("slides-inspector")
            .when_some(crate::workbench::references::shortcuts::slide(view,theme,&entity,page.id,eid),|d,b|d.child(b))
            .w(224.0)
            .h_full()
            .flex_shrink_0()
            .bg(theme.canvas_bg)
            .overflow_hidden()
            .child(
                h_flex()
                    .w_full()
                    .h(38.0)
                    .px(14.0)
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .gap(6.0)
                            .items_center()
                            .child(icons::settings(13.0, theme.kit.accent))
                            .child(
                                text("元素格式")
                                    .size(13.0)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            ),
                    )
                    .child(
                        h_flex()
                            .id("slide-inspector-back")
                            .px(6.0)
                            .py(3.0)
                            .rounded(4.0)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.hover_bg))
                            .on_click(move |_, _, app| {
                                e_back.update(app, |this, tcx| {
                                    this.selected_slide_elem_id = None;
                                    this.slide_edit_target = None;
                                    tcx.notify();
                                });
                            })
                            .child(
                                text("返回页面")
                                    .size(11.5)
                                    .color(theme.kit.accent),
                            ),
                    ),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border))
            .child(
                v_flex()
                    .w_full()
                    .flex_1()
                    .p(14.0)
                    .gap(14.0)
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(
                                text("元素类型")
                                    .size(12.0)
                                    .color(theme.kit.text_secondary),
                            )
                            .child(
                                text(kind_label)
                                    .size(12.0)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            ),
                    )
                    .child(div().w_full().h(1.0).bg(theme.kit.border))
                    .child(
                        v_flex()
                            .w_full()
                            .gap(8.0)
                            .child(
                                text("图形与主题色")
                                    .size(12.0)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            )
                            .child(el_swatches),
                    )
                    .child(div().w_full().h(1.0).bg(theme.kit.border))
                    .child(
                        v_flex()
                            .w_full()
                            .gap(6.0)
                            .child(
                                text("位置与尺寸 (‰)")
                                    .size(12.0)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(6.0)
                                    .child(metric_chip("X", elem.x))
                                    .child(metric_chip("Y", elem.y)),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(6.0)
                                    .child(metric_chip("宽", elem.w))
                                    .child(metric_chip("高", elem.h)),
                            ),
                    )
                    .child(div().w_full().h(1.0).bg(theme.kit.border))
                    .child(
                        v_flex()
                            .w_full()
                            .gap(8.0)
                            .child(
                                text("图层与操作")
                                    .size(12.0)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(6.0)
                                    .child(
                                        h_flex()
                                            .id("slide-el-front")
                                            .flex_1()
                                            .h(28.0)
                                            .items_center()
                                            .justify_center()
                                            .rounded(5.0)
                                            .bg(theme.sidebar_bg)
                                            .border_1()
                                            .border_color(theme.kit.border)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(theme.hover_bg))
                                            .on_click(move |_, _, app| {
                                                e_front.update(app, |this, tcx| {
                                                    this.reorder_slide_element(eid, true);
                                                    tcx.notify();
                                                });
                                            })
                                            .child(
                                                text("置顶")
                                                    .size(11.5)
                                                    .color(theme.kit.text_primary),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .id("slide-el-back")
                                            .flex_1()
                                            .h(28.0)
                                            .items_center()
                                            .justify_center()
                                            .rounded(5.0)
                                            .bg(theme.sidebar_bg)
                                            .border_1()
                                            .border_color(theme.kit.border)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(theme.hover_bg))
                                            .on_click(move |_, _, app| {
                                                e_back_z.update(app, |this, tcx| {
                                                    this.reorder_slide_element(eid, false);
                                                    tcx.notify();
                                                });
                                            })
                                            .child(
                                                text("置底")
                                                    .size(11.5)
                                                    .color(theme.kit.text_primary),
                                            ),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(6.0)
                                    .child(
                                        h_flex()
                                            .id("slide-el-dup")
                                            .flex_1()
                                            .h(28.0)
                                            .items_center()
                                            .justify_center()
                                            .rounded(5.0)
                                            .bg(theme.sidebar_bg)
                                            .border_1()
                                            .border_color(theme.kit.border)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(theme.hover_bg))
                                            .on_click(move |_, _, app| {
                                                e_dup_el.update(app, |this, tcx| {
                                                    this.duplicate_slide_element(eid);
                                                    tcx.notify();
                                                });
                                            })
                                            .child(
                                                text("复制元素")
                                                    .size(11.5)
                                                    .color(theme.kit.text_primary),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .id("slide-el-del")
                                            .flex_1()
                                            .h(28.0)
                                            .items_center()
                                            .justify_center()
                                            .rounded(5.0)
                                            .bg(tint_color(Color::rgb_u8(245, 74, 69), 0.10))
                                            .border_1()
                                            .border_color(tint_color(Color::rgb_u8(245, 74, 69), 0.25))
                                            .cursor_pointer()
                                            .hover(|s| {
                                                s.bg(tint_color(Color::rgb_u8(245, 74, 69), 0.18))
                                            })
                                            .on_click(move |_, _, app| {
                                                e_del_el.update(app, |this, tcx| {
                                                    this.remove_slide_element(eid);
                                                    tcx.notify();
                                                });
                                            })
                                            .child(
                                                text("删除元素")
                                                    .size(11.5)
                                                    .weight(500)
                                                    .color(Color::rgb_u8(216, 57, 49)),
                                            ),
                                    ),
                            ),
                    ),
            );
    }

    let active_accent = page.accent_hex.trim().to_ascii_uppercase();
    let wire_bg = if dark {
        Color::rgb_u8(36, 40, 48)
    } else {
        Color::rgb_u8(248, 249, 251)
    };
    let wire_line = if dark {
        Color::rgb_u8(94, 102, 114)
    } else {
        Color::rgb_u8(184, 190, 197)
    };
    let wire_block = if dark {
        Color::rgb_u8(56, 62, 72)
    } else {
        Color::rgb_u8(229, 232, 238)
    };

    // Layout 2x2 presets wired to this.set_slide_layout(idx)
    let mut layout_rows = v_flex().w_full().gap(8.0);
    for pair in SlideLayoutKind::ALL.chunks(2) {
        let mut row = h_flex().w_full().gap(8.0);
        for &preset in pair {
            let selected = preset == active_layout;
            let e_lay = entity.clone();

            let preview_inner = match preset {
                SlideLayoutKind::Cover => v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .gap(4.0)
                    .child(div().w(44.0).h(5.0).rounded(2.0).bg(wire_line))
                    .child(div().w(28.0).h(3.0).rounded(2.0).bg(wire_block)),
                SlideLayoutKind::TitleContent => v_flex()
                    .size_full()
                    .p(6.0)
                    .gap(4.0)
                    .child(div().w(46.0).h(4.0).rounded(2.0).bg(wire_line))
                    .child(div().w(56.0).h(3.0).rounded(2.0).bg(wire_block))
                    .child(div().w(48.0).h(3.0).rounded(2.0).bg(wire_block))
                    .child(div().w(52.0).h(3.0).rounded(2.0).bg(wire_block)),
                SlideLayoutKind::TwoColumn => v_flex()
                    .size_full()
                    .p(6.0)
                    .gap(4.0)
                    .child(div().w(42.0).h(4.0).rounded(2.0).bg(wire_line))
                    .child(
                        h_flex()
                            .w_full()
                            .flex_1()
                            .gap(4.0)
                            .child(div().flex_1().h_full().rounded(2.0).bg(wire_block))
                            .child(div().flex_1().h_full().rounded(2.0).bg(wire_block)),
                    ),
                SlideLayoutKind::Dashboard => v_flex()
                    .size_full()
                    .p(6.0)
                    .gap(4.0)
                    .child(
                        h_flex()
                            .w_full()
                            .h(12.0)
                            .gap(3.0)
                            .child(div().flex_1().h_full().rounded(2.0).bg(wire_block))
                            .child(div().flex_1().h_full().rounded(2.0).bg(wire_block))
                            .child(div().flex_1().h_full().rounded(2.0).bg(wire_block)),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex_1()
                            .rounded(2.0)
                            .bg(wire_line)
                            .opacity(0.45),
                    ),
            };

            row = row.child(
                v_flex()
                    .id(("slide-layout-preset", preset as usize))
                    .flex_1()
                    .gap(4.0)
                    .items_center()
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_lay.update(app, |this, tcx| {
                            this.set_slide_layout(preset.as_u8());
                            tcx.notify();
                        });
                    })
                    .child(
                        div()
                            .w_full()
                            .h(46.0)
                            .rounded(5.0)
                            .bg(if selected { theme.active_bg } else { wire_bg })
                            .when(selected, |d| {
                                d.border_width(1.5).border_color(theme.kit.accent)
                            })
                            .when(!selected, |d| {
                                d.border_1()
                                    .border_color(theme.kit.border)
                                    .hover(|s| s.border_color(theme.kit.border_strong))
                            })
                            .overflow_hidden()
                            .child(preview_inner),
                    )
                    .child(
                        text(preset.label())
                            .size(11.0)
                            .weight(if selected { 600 } else { 400 })
                            .color(if selected {
                                theme.kit.accent
                            } else {
                                theme.kit.text_secondary
                            }),
                    ),
            );
        }
        layout_rows = layout_rows.child(row);
    }

    // Theme accent swatches wired to this.set_slide_accent(hex)
    let mut swatches_row = h_flex().w_full().gap(8.0).flex_wrap();
    for (idx, sw) in ACCENT_SWATCHES.iter().enumerate() {
        let swatch_color = hex_color(sw.hex, theme.kit.accent);
        let selected = active_accent == sw.hex.to_ascii_uppercase();
        let e_sw = entity.clone();
        let hex_str = sw.hex;

        swatches_row = swatches_row.child(
            h_flex()
                .id(("slide-accent-swatch", idx))
                .size(24.0)
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(swatch_color)
                .cursor_pointer()
                .when(selected, |d| {
                    d.border_width(2.0).border_color(theme.kit.text_primary)
                })
                .when(!selected, |d| {
                    d.border_1().border_color(Color::rgba_u8(0, 0, 0, 0.12))
                })
                .on_click(move |_, _, app| {
                    e_sw.update(app, |this, tcx| {
                        this.set_slide_accent(hex_str);
                        tcx.notify();
                    });
                })
                .when(selected, |d| d.child(icons::check(12.0, Color::WHITE))),
        );
    }

    let current_accent_name = ACCENT_SWATCHES
        .iter()
        .find(|s| s.hex.eq_ignore_ascii_case(&active_accent))
        .map(|s| s.name)
        .unwrap_or("自定义主题");

    // Transition click handler wired to this.cycle_slide_transition()
    let e_trans = entity.clone();

    let meta_row = |label: &str, value: String| -> Div {
        h_flex()
            .w_full()
            .h(26.0)
            .items_center()
            .justify_between()
            .child(text(label).size(12.0).color(theme.kit.text_secondary))
            .child(
                text(value)
                    .size(12.0)
                    .weight(500)
                    .color(theme.kit.text_primary),
            )
    };

    v_flex()
        .id("slides-inspector")
        .w(224.0)
        .h_full()
        .flex_shrink_0()
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .child(
            h_flex()
                .w_full()
                .h(38.0)
                .px(14.0)
                .gap(6.0)
                .items_center()
                .child(icons::settings(13.0, theme.kit.text_secondary))
                .child(
                    text("幻灯片格式")
                        .size(13.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            v_flex()
                .w_full()
                .flex_1()
                .p(14.0)
                .gap(14.0)
                .overflow_hidden()
                .child(
                    v_flex()
                        .w_full()
                        .gap(8.0)
                        .child(
                            text("版式布局")
                                .size(12.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(layout_rows),
                )
                .child(div().w_full().h(1.0).bg(theme.kit.border))
                .child(
                    v_flex()
                        .w_full()
                        .gap(8.0)
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .child(
                                    text("主题配色")
                                        .size(12.0)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    text(current_accent_name)
                                        .size(11.0)
                                        .color(theme.kit.text_muted),
                                ),
                        )
                        .child(swatches_row),
                )
                .child(div().w_full().h(1.0).bg(theme.kit.border))
                .child(
                    v_flex()
                        .w_full()
                        .gap(4.0)
                        .child(
                            text("页面属性")
                                .size(12.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(meta_row(
                            "元素数",
                            format!("{} 项", page.bullets.len() + page.elements.len() + 2),
                        ))
                        .child(meta_row("比例", "16:9".to_string()))
                        .child(
                            h_flex()
                                .w_full()
                                .h(26.0)
                                .items_center()
                                .justify_between()
                                .child(
                                    text("切换效果")
                                        .size(12.0)
                                        .color(theme.kit.text_secondary),
                                )
                                .child(
                                    h_flex()
                                        .id("slide-transition-toggle")
                                        .h(22.0)
                                        .px(8.0)
                                        .gap(4.0)
                                        .items_center()
                                        .rounded(5.0)
                                        .bg(theme.sidebar_bg)
                                        .border_1()
                                        .border_color(theme.kit.border)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.hover_bg))
                                        .on_click(move |_, _, app| {
                                            e_trans.update(app, |this, tcx| {
                                                this.cycle_slide_transition();
                                                tcx.notify();
                                            });
                                        })
                                        .child(
                                            text(active_transition.to_string())
                                                .size(11.5)
                                                .weight(500)
                                                .color(theme.kit.text_primary),
                                        )
                                        .child(icons::chevron_down(10.0, theme.kit.text_muted)),
                                ),
                        )
                        .child(meta_row(
                            "页码",
                            format!("{} / {}", page_idx + 1, total_pages),
                        ))
                        .child(meta_row("版本", format!("v{revision}"))),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_presenter_mode(
    view: &OpenLarkAppView,
    deck_title: &str,
    page: &SlidePage,
    page_idx: usize,
    total_pages: usize,
    layout: SlideLayoutKind,
    profile: LayoutProfile,
    dark: bool,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let theater_bg = Color::rgb_u8(17, 19, 24); // #111318
    let pill_bg = Color::rgba_u8(28, 32, 40, 0.94);
    let pill_border = Color::rgba_u8(255, 255, 255, 0.14);
    let pill_hover = Color::rgba_u8(255, 255, 255, 0.10);
    let light_text = Color::rgb_u8(236, 239, 244);
    let muted_text = Color::rgb_u8(154, 162, 174);

    let can_prev = page_idx > 0;
    let can_next = page_idx + 1 < total_pages;

    let avail_w = (profile.viewport_width - 72.0).clamp(320.0, 1120.0);
    let avail_h = (profile.viewport_height - 160.0).clamp(200.0, 630.0);
    let stage_w = avail_w.min(avail_h * (16.0 / 9.0)).max(280.0);
    let stage_h = (stage_w * (9.0 / 16.0)).max(160.0);

    let e_key = entity.clone();
    let e_stage_advance = entity.clone();
    let e_prev = entity.clone();
    let e_next = entity.clone();
    let e_exit_top = entity.clone();
    let e_exit = entity.clone();

    let top_bar = h_flex()
        .w_full()
        .h(44.0)
        .px(20.0)
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .gap(8.0)
                .items_center()
                .child(icons::slides_color(16.0))
                .child(
                    text(truncate_chars(deck_title, 36))
                        .size(13.0)
                        .weight(600)
                        .color(light_text),
                )
                .child(
                    h_flex()
                        .px(7.0)
                        .py(2.0)
                        .rounded_full()
                        .bg(Color::rgba_u8(20, 86, 240, 0.24))
                        .child(
                            text("放映中")
                                .size(11.0)
                                .weight(500)
                                .color(Color::rgb_u8(130, 176, 255)),
                        ),
                ),
        )
        .child(
            h_flex()
                .id("slide-pres-exit-top")
                .h(28.0)
                .px(10.0)
                .gap(5.0)
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .block_mouse()
                .hover(move |s| s.bg(pill_hover))
                .on_click(move |_, _, app| {
                    e_exit_top.update(app, |this, tcx| {
                        this.presenter_mode = false;
                        tcx.notify();
                    });
                })
                .child(icons::close(12.0, muted_text))
                .child(text("退出放映").size(12.0).color(muted_text)),
        );

    let active_pres_tool = view.slides_extras.presenter_tool;
    let total_anim_steps = view.slides_extras.total_click_steps(page.id);
    let cur_anim_step = view.slides_extras.presenter_anim_step.min(total_anim_steps);
    let page_strokes: Vec<_> = view
        .slides_extras
        .ink_strokes
        .iter()
        .filter(|s| s.page_id == page.id)
        .cloned()
        .collect();
    let e_ann_down = entity.clone();
    let e_ann_move = entity.clone();
    let e_ann_up = entity.clone();

    let slide_stage = div()
        .relative()
        .w(stage_w)
        .h(stage_h)
        .child(render_slide_canvas(
            view,
            page,
            page_idx,
            total_pages,
            layout,
            stage_w,
            stage_h,
            dark,
            true,
            entity.clone(),
        ))
        .child(
            div()
                .id("slides-presenter-annotation-layer")
                .absolute()
                .top(0.0)
                .left(0.0)
                .size_full()
                .when(active_pres_tool != PresenterTool::Pointer, |d| {
                    d.cursor(CursorStyle::Crosshair).block_mouse()
                })
                .on_mouse_down(move |ev, win, app| {
                    let tool = e_ann_down.read(app).slides_extras.presenter_tool;
                    if tool == PresenterTool::Pointer {
                        return false;
                    }
                    let rect = win
                        .element_bounds(&ElementId::from("slides-canvas-card"))
                        .unwrap_or(Rect::xywh(0.0, 0.0, stage_w, stage_h));
                    let nx = ((ev.position.x - rect.origin.x) / rect.size.x.max(1.0)).clamp(0.0, 1.0);
                    let ny = ((ev.position.y - rect.origin.y) / rect.size.y.max(1.0)).clamp(0.0, 1.0);
                    e_ann_down.update(app, |this, tcx| {
                        match tool {
                            PresenterTool::Laser => this.record_presenter_laser_point(nx, ny),
                            PresenterTool::Pen => this.begin_presenter_ink_stroke(nx, ny),
                            PresenterTool::Pointer => {}
                        }
                        tcx.notify();
                    });
                    true
                })
                .on_mouse_move(move |ev, win, app| {
                    let tool = e_ann_move.read(app).slides_extras.presenter_tool;
                    if tool == PresenterTool::Pointer {
                        return false;
                    }
                    let rect = win
                        .element_bounds(&ElementId::from("slides-canvas-card"))
                        .unwrap_or(Rect::xywh(0.0, 0.0, stage_w, stage_h));
                    let nx = ((ev.position.x - rect.origin.x) / rect.size.x.max(1.0)).clamp(0.0, 1.0);
                    let ny = ((ev.position.y - rect.origin.y) / rect.size.y.max(1.0)).clamp(0.0, 1.0);
                    e_ann_move.update(app, |this, tcx| {
                        match tool {
                            PresenterTool::Laser => this.record_presenter_laser_point(nx, ny),
                            PresenterTool::Pen => this.extend_presenter_ink_stroke(nx, ny),
                            PresenterTool::Pointer => {}
                        }
                        tcx.notify();
                    });
                    true
                })
                .on_mouse_up(move |_, _, app| {
                    e_ann_up.update(app, |this, tcx| {
                        if this.slides_extras.active_ink_drawing {
                            this.finish_presenter_ink_stroke();
                            tcx.notify();
                            true
                        } else {
                            false
                        }
                    })
                })
                .child(PresenterAnnotationCanvas {
                    laser_trail: view.slides_extras.laser_trail.clone(),
                    strokes: page_strokes,
                }),
        );

    let e_tool_ptr = entity.clone();
    let e_tool_laser = entity.clone();
    let e_tool_pen = entity.clone();
    let e_clear_ink = entity.clone();
    let e_anim_step = entity.clone();

    let tool_pill = |id: &'static str,
                     label: &'static str,
                     tool: PresenterTool,
                     ent: Entity<OpenLarkAppView>| {
        let on = active_pres_tool == tool;
        h_flex()
            .id(id)
            .h(26.0)
            .px(8.0)
            .items_center()
            .rounded_full()
            .bg(if on {
                Color::rgba_u8(20, 86, 240, 0.42)
            } else {
                Color::TRANSPARENT
            })
            .cursor_pointer()
            .hover(move |s| s.bg(pill_hover))
            .on_click(move |_, _, app| {
                ent.update(app, |this, tcx| {
                    this.slides_extras.presenter_tool = tool;
                    tcx.notify();
                });
            })
            .child(text(label).size(11.5).weight(if on { 600 } else { 400 }).color(light_text))
    };

    let floating_dock = h_flex()
        .id("slides-presenter-dock")
        .h(42.0)
        .px(14.0)
        .gap(8.0)
        .items_center()
        .rounded_full()
        .bg(pill_bg)
        .border_1()
        .border_color(pill_border)
        .shadow_md()
        .block_mouse()
        .child(tool_pill("slide-pres-tool-pointer", "指针", PresenterTool::Pointer, e_tool_ptr))
        .child(tool_pill("slide-pres-tool-laser", "激光笔", PresenterTool::Laser, e_tool_laser))
        .child(tool_pill("slide-pres-tool-pen", "画笔", PresenterTool::Pen, e_tool_pen))
        .child(
            h_flex()
                .id("slide-pres-clear-ink")
                .h(26.0)
                .px(8.0)
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .hover(move |s| s.bg(pill_hover))
                .on_click(move |_, _, app| {
                    e_clear_ink.update(app, |this, tcx| {
                        this.clear_presenter_annotations();
                        tcx.notify();
                    });
                })
                .child(text("清标注").size(11.5).color(muted_text)),
        )
        .when(total_anim_steps > 0, |d| {
            d.child(div().w(1.0).h(18.0).bg(pill_border)).child(
                h_flex()
                    .id("slide-pres-anim-step")
                    .h(26.0)
                    .px(9.0)
                    .items_center()
                    .rounded_full()
                    .bg(Color::rgba_u8(255, 136, 0, 0.25))
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_anim_step.update(app, |this, tcx| {
                            this.presenter_step_forward(tcx);
                            tcx.notify();
                        });
                    })
                    .child(
                        text(format!("动画 {cur_anim_step}/{total_anim_steps}"))
                            .size(11.5)
                            .weight(600)
                            .color(Color::rgb_u8(255, 198, 112)),
                    ),
            )
        })
        .child(div().w(1.0).h(18.0).bg(pill_border))
        .child(
            h_flex()
                .id("slide-prev")
                .h(30.0)
                .px(10.0)
                .gap(4.0)
                .items_center()
                .rounded_full()
                .cursor(if can_prev {
                    CursorStyle::Pointer
                } else {
                    CursorStyle::NotAllowed
                })
                .when(can_prev, |d| {
                    d.hover(move |s| s.bg(pill_hover))
                        .on_click(move |_, win, app| {
                            e_prev.update(app, |this, tcx| {
                                this.advance_presenter_slide(-1, tcx);
                                win.focus(&this.slide_edit_focus);
                                tcx.notify();
                            });
                        })
                })
                .when(!can_prev, |d| d.opacity(0.35))
                .child(icons::arrow_up(12.0, light_text))
                .child(text("上一页").size(12.0).color(light_text)),
        )
        .child(
            h_flex().px(8.0).items_center().child(
                text(format!("{} / {}", page_idx + 1, total_pages))
                    .size(12.5)
                    .weight(600)
                    .color(light_text),
            ),
        )
        .child(
            h_flex()
                .id("slide-next")
                .h(30.0)
                .px(10.0)
                .gap(4.0)
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .hover(move |s| s.bg(pill_hover))
                .on_click(move |_, win, app| {
                    e_next.update(app, |this, tcx| {
                        this.advance_presenter_slide(1, tcx);
                        win.focus(&this.slide_edit_focus);
                        tcx.notify();
                    });
                })
                .child(
                    text(if can_next { "下一页" } else { "结束放映" })
                        .size(12.0)
                        .color(light_text),
                )
                .child(icons::arrow_down(12.0, light_text)),
        )
        .child(div().w(1.0).h(18.0).bg(pill_border))
        .child(
            h_flex()
                .id("slide-pres")
                .h(30.0)
                .px(12.0)
                .gap(5.0)
                .items_center()
                .rounded_full()
                .bg(Color::rgba_u8(245, 74, 69, 0.22))
                .cursor_pointer()
                .hover(|s| s.bg(Color::rgba_u8(245, 74, 69, 0.34)))
                .on_click(move |_, _, app| {
                    e_exit.update(app, |this, tcx| {
                        this.presenter_mode = false;
                        tcx.notify();
                    });
                })
                .child(icons::close(11.0, Color::rgb_u8(255, 168, 165)))
                .child(
                    text("退出放映")
                        .size(12.0)
                        .weight(500)
                        .color(Color::rgb_u8(255, 186, 184)),
                ),
        );

    v_flex()
        .id("slides-view")
        .size_full()
        .bg(theater_bg)
        .overflow_hidden()
        .track_focus(&view.slide_edit_focus)
        .when(view.slide_edit_target.is_some(), |d| {
            d.a11y_role(jian_ui::accesskit::Role::MultilineTextInput)
        })
        .on_key_down(move |ev, _, app| {
            let mut handled = false;
            e_key.update(app, |this, tcx| {
                handled = match ev.keystroke.key.as_str() {
                    "arrowright" | "arrowdown" | " " | "space" | "enter" => {
                        this.advance_presenter_slide(1, tcx);
                        true
                    }
                    "arrowleft" | "arrowup" | "backspace" => {
                        this.advance_presenter_slide(-1, tcx);
                        true
                    }
                    "escape" => {
                        this.presenter_mode = false;
                        true
                    }
                    _ => false,
                };
                if handled {
                    tcx.notify();
                }
            });
            handled
        })
        .child(top_bar)
        .child(
            v_flex()
                .id("slides-presenter-stage")
                .flex_1()
                .w_full()
                .items_center()
                .justify_center()
                .p(16.0)
                .cursor_pointer()
                .on_click(move |_, win, app| {
                    e_stage_advance.update(app, |this, tcx| {
                        this.advance_presenter_slide(1, tcx);
                        win.focus(&this.slide_edit_focus);
                        tcx.notify();
                    });
                })
                .child(slide_stage),
        )
        .child(
            v_flex()
                .w_full()
                .pb(16.0)
                .gap(8.0)
                .items_center()
                .justify_center()
                .child(floating_dock)
                .child(
                    text("点击画面或按 → / 空格切换下一页 · Esc 退出放映")
                        .size(11.0)
                        .color(Color::rgba_u8(154, 162, 174, 0.72)),
                ),
        )
}
