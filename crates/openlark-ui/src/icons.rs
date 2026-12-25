//! Crisp GPU-tessellated vector SVG icons aligned 1:1 with `apps/web` (`openlark-mark.svg`,
//! suite icon paths, `drive-action-icons.tsx`, and 24px Lucide UI chrome paths).

use jian_ui::prelude::*;
use jian_ui::{ClickEvent, LayoutId, Length, Painter, Style};
use jian_widgets::{TextBaselineRequest, TextLayout};

use openlark_core::model::NavModule;

#[derive(Debug, Clone)]
pub enum IconLayer {
    Fill {
        d: &'static str,
        viewbox: f32,
        color: Color,
        even_odd: bool,
    },
    Stroke {
        d: &'static str,
        color: Color,
        width: f32,
    },
    Oval {
        cx: f32,
        cy: f32,
        r: f32,
        viewbox: f32,
        color: Color,
    },
    StrokeOval {
        cx: f32,
        cy: f32,
        r: f32,
        viewbox: f32,
        color: Color,
        width: f32,
    },
}

/// Custom `jian-ui` element rendering multi-layer vector SVG primitives via GPU paths.
#[derive(Debug, Clone)]
pub struct SvgIcon {
    id: Option<ElementId>,
    size: f32,
    layers: Vec<IconLayer>,
}

impl SvgIcon {
    pub fn new(size: f32, layers: Vec<IconLayer>) -> Self {
        Self {
            id: None,
            size: size.max(1.0),
            layers,
        }
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn layers(&self) -> &[IconLayer] {
        &self.layers
    }

    pub fn size_px(&self) -> f32 {
        self.size
    }
}

impl Element for SvgIcon {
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
        let style = Style {
            width: Length::Px(self.size),
            height: Length::Px(self.size),
            flex_shrink: 0.0,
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
        let origin = bounds.origin;
        for layer in &self.layers {
            match *layer {
                IconLayer::Fill {
                    d,
                    viewbox,
                    color,
                    even_odd,
                } => {
                    painter.fill_svg_path_with_fill_rule(
                        d, origin, self.size, viewbox, color, even_odd,
                    );
                }
                IconLayer::Stroke { d, color, width } => {
                    let stroke_w = (width * (self.size / 24.0)).clamp(1.0, 3.0);
                    painter.stroke_svg_path(d, origin, self.size, color, stroke_w);
                }
                IconLayer::Oval {
                    cx,
                    cy,
                    r,
                    viewbox,
                    color,
                } => {
                    let s = self.size / viewbox.max(1.0);
                    painter.fill_oval(
                        Rect::xywh(
                            origin.x + (cx - r) * s,
                            origin.y + (cy - r) * s,
                            2.0 * r * s,
                            2.0 * r * s,
                        ),
                        color,
                    );
                }
                IconLayer::StrokeOval {
                    cx,
                    cy,
                    r,
                    viewbox,
                    color,
                    width,
                } => {
                    let s = self.size / viewbox.max(1.0);
                    let stroke_w = (width * (self.size / 24.0)).clamp(1.0, 3.0);
                    painter.stroke_oval(
                        Rect::xywh(
                            origin.x + (cx - r) * s,
                            origin.y + (cy - r) * s,
                            2.0 * r * s,
                            2.0 * r * s,
                        ),
                        color,
                        stroke_w,
                    );
                }
            }
        }
    }
}

impl IntoElement for SvgIcon {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

/// Clickable square icon button wrapping a crisp `SvgIcon` without text glyph fallback.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon: SvgIcon,
    box_px: f32,
    hover_bg: Color,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .w(box_px)
        .h(box_px)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(6.0)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(on_click)
        .child(icon)
}

/// Text element painted via real measured glyph width & baseline so badges and pills sit
/// optically centered regardless of `TextElement` heuristic widths.
pub struct CenteredTextElement {
    id: Option<ElementId>,
    label: String,
    font_size: f32,
    font_weight: u16,
    color: Color,
    prefix: Option<(String, f32, u16, Color, f32)>,
}

impl CenteredTextElement {
    pub fn new(label: impl Into<String>, font_size: f32, font_weight: u16, color: Color) -> Self {
        Self {
            id: None,
            label: label.into(),
            font_size,
            font_weight,
            color,
            prefix: None,
        }
    }

    pub fn with_prefix(
        mut self,
        text: impl Into<String>,
        font_size: f32,
        font_weight: u16,
        color: Color,
        gap: f32,
    ) -> Self {
        self.prefix = Some((text.into(), font_size, font_weight, color, gap));
        self
    }

    fn draw_centered_run(
        painter: &mut dyn Painter,
        text: &str,
        font_size: f32,
        font_weight: u16,
        color: Color,
        x: f32,
        bounds: Rect,
    ) {
        if text.is_empty() {
            return;
        }
        let baseline = painter.text_first_baseline(&TextBaselineRequest {
            text,
            font_family: "sans-serif",
            font_size,
            font_weight,
            italic: false,
            line_height: 0.0,
        });
        let target_baseline_y = bounds.origin.y + bounds.size.y * 0.5 + font_size * 0.35;
        let y = if painter.text_origin_is_baseline() {
            target_baseline_y
        } else {
            target_baseline_y - baseline
        };
        let layout = TextLayout::single_run(
            text,
            "sans-serif",
            font_size,
            color.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(font_weight);
        painter.draw_text(&layout, Point2D::new(x, y));
    }
}

impl Element for CenteredTextElement {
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
        if bounds.size.x <= 0.0 || bounds.size.y <= 0.0 {
            return;
        }
        let main_w = if self.label.is_empty() {
            0.0
        } else {
            painter.measure_text_family_styled(
                &self.label,
                self.font_size,
                "sans-serif",
                self.font_weight,
                false,
            )
        };
        if let Some((ref p_txt, p_fs, p_fw, p_col, gap)) = self.prefix {
            let p_w = painter.measure_text_family_styled(p_txt, p_fs, "sans-serif", p_fw, false);
            let total_w = p_w + if main_w > 0.0 { gap + main_w } else { 0.0 };
            let start_x = bounds.origin.x + ((bounds.size.x - total_w) * 0.5).max(0.0);
            Self::draw_centered_run(painter, p_txt, p_fs, p_fw, p_col, start_x, bounds);
            if main_w > 0.0 {
                Self::draw_centered_run(
                    painter,
                    &self.label,
                    self.font_size,
                    self.font_weight,
                    self.color,
                    start_x + p_w + gap,
                    bounds,
                );
            }
        } else if !self.label.is_empty() {
            let x = bounds.origin.x + ((bounds.size.x - main_w) * 0.5).max(0.0);
            Self::draw_centered_run(
                painter,
                &self.label,
                self.font_size,
                self.font_weight,
                self.color,
                x,
                bounds,
            );
        }
    }
}

impl IntoElement for CenteredTextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

/// Optically centered circular/pill count badge (`20px` circle for single digits).
pub fn count_badge(
    id: impl Into<ElementId>,
    label: impl Into<String>,
    bg: Color,
    fg: Color,
    border: Option<Color>,
) -> Div {
    let text_str = label.into();
    let chars = text_str.chars().count();
    let h = 20.0;
    let w = if chars <= 1 {
        20.0
    } else {
        (chars as f32 * 7.5 + 12.0).max(20.0)
    };
    let mut pill = h_flex()
        .id(id)
        .w(w)
        .h(h)
        .flex_shrink_0()
        .rounded(999.0)
        .bg(bg);
    if let Some(bc) = border {
        pill = pill.border_1().border_color(bc);
    }
    pill.child(CenteredTextElement::new(text_str, 11.0, 600, fg))
}

fn fill24(d: &'static str, color: Color) -> IconLayer {
    IconLayer::Fill {
        d,
        viewbox: 24.0,
        color,
        even_odd: false,
    }
}

fn fill24_eo(d: &'static str, color: Color) -> IconLayer {
    IconLayer::Fill {
        d,
        viewbox: 24.0,
        color,
        even_odd: true,
    }
}

fn stroke24(d: &'static str, color: Color, width: f32) -> IconLayer {
    IconLayer::Stroke { d, color, width }
}

/// OpenLark brand mark (`assets/brand/openlark-mark.svg`).
pub fn openlark_logo(size: f32) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            IconLayer::Fill {
                d: "M28 3 H45 C53 3 59 9 59 17 V41 C59 53 52 61 40 61 H19 C8 61 3 55 3 47 V46 C3 43 5 42 8 42 H14 C17 42 19 44 19 46 C19 49 21 50 25 50 V34 H14 V23 H22 C26 23 28 21 28 17 Z M33.7 25 H38.3 Q40 25 40 26.7 V30.3 Q40 32 38.3 32 H33.7 Q32 32 32 30.3 V26.7 Q32 25 33.7 25 Z M44.7 25 H49.3 Q51 25 51 26.7 V30.3 Q51 32 49.3 32 H44.7 Q43 32 43 30.3 V26.7 Q43 25 44.7 25 Z M33.7 36 H38.3 Q40 36 40 37.7 V41.3 Q40 43 38.3 43 H33.7 Q32 43 32 41.3 V37.7 Q32 36 33.7 36 Z M44.7 36 H49.3 Q51 36 51 37.7 V41.3 Q51 43 49.3 43 H44.7 Q43 43 43 41.3 V37.7 Q43 36 44.7 36 Z",
                viewbox: 64.0,
                color: Color::rgb_u8(23, 78, 240), // #174EF0
                even_odd: true,
            },
            IconLayer::Fill {
                d: "M26 4 L10 21 H22 C24.5 21 26 19.5 26 17 Z",
                viewbox: 64.0,
                color: Color::rgb_u8(64, 150, 255), // #4096FF
                even_odd: false,
            },
        ],
    )
}

// ── File Type Color Icons (`apps/web/src/components/`) ──────────────────────────────

const DOC_PAGE_BODY: &str = "M2.5 2.5a1 1 0 0 1 1-1h12.865a5.24 5.24 0 0 1 3.631 1.447A4.848 4.848 0 0 1 21.5 6.441V21.5a1 1 0 0 1-1 1H7.635a5.24 5.24 0 0 1-3.63-1.447A4.849 4.849 0 0 1 2.5 17.559V2.5Z";

pub fn doc_color(size: f32) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            fill24(DOC_PAGE_BODY, Color::rgb_u8(51, 109, 244)), // #336DF4
            fill24(
                "M7 8.7a.7.7 0 0 1 .7-.7h8.6a.7.7 0 1 1 0 1.4H7.7a.7.7 0 0 1-.7-.7Zm0 3.4a.7.7 0 0 1 .7-.7h8.6a.7.7 0 1 1 0 1.4H7.7a.7.7 0 0 1-.7-.7Zm0 3.4a.7.7 0 0 1 .7-.7h4.6a.7.7 0 1 1 0 1.4H7.7a.7.7 0 0 1-.7-.7Z",
                Color::WHITE,
            ),
        ],
    )
}

pub fn sheet_color(size: f32) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            fill24(DOC_PAGE_BODY, Color::rgb_u8(0, 180, 42)), // #00B42A
            fill24(
                "M7.3 8.2a1 1 0 0 1 1-1h7.4a1 1 0 0 1 1 1v7.6a1 1 0 0 1-1 1H8.3a1 1 0 0 1-1-1V8.2Zm1.4.4v2h2.6v-2H8.7Zm4 0v2h2.6v-2h-2.6Zm-4 3.4v2.4h2.6V12H8.7Zm4 0v2.4h2.6V12h-2.6Z",
                Color::WHITE,
            ),
        ],
    )
}

pub fn base_color(size: f32) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            fill24(DOC_PAGE_BODY, Color::rgb_u8(128, 70, 243)), // #8046F3
            fill24(
                "M12 8.26 15.74 12 12 15.735 8.26 12 12 8.26ZM8.26 12 6.5 14.275 9.725 17.5 12 15.735l2.275 1.765 3.225-3.225L15.74 12l1.76-2.275L14.275 6.5 12 8.26 9.725 6.5 6.5 9.725 8.26 12Z",
                Color::WHITE,
            ),
        ],
    )
}

pub fn slides_color(size: f32) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            fill24(
                "M2.5 2.498c0-.552.446-.998.998-.998h12.865c1.365 0 2.669.516 3.632 1.444A4.86 4.86 0 0 1 21.5 6.437v15.065a.997.997 0 0 1-.998.998H7.637a5.227 5.227 0 0 1-3.632-1.444A4.861 4.861 0 0 1 2.5 17.563V2.498Z",
                Color::rgb_u8(237, 109, 12), // #ED6D0C
            ),
            fill24(
                "M11.88 12.28h4.278l-.009-.01h1.05c.254 0 .464.22.438.473a5.24 5.24 0 0 1-.184.928 5.767 5.767 0 0 1-6.606 4.05c-2.31-.42-4.165-2.292-4.576-4.601a5.755 5.755 0 0 1 4.217-6.615c.307-.079.613-.14.937-.167a.432.432 0 0 1 .455.438v5.504Zm-4.095.778a4.22 4.22 0 0 0 3.263 3.273l.01.008c2.178.447 4.129-.805 4.829-2.66h-4.961a.439.439 0 0 1-.438-.437V8.22c-1.872.682-3.15 2.642-2.703 4.838Z",
                Color::WHITE,
            ),
            fill24(
                "M14.093 6.417a6.272 6.272 0 0 1 3.509 3.666.441.441 0 0 1-.411.595h-3.71V6.82a.44.44 0 0 1 .612-.403Z",
                Color::WHITE,
            ),
        ],
    )
}

pub fn whiteboard_color(size: f32) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![fill24(
            "M13.728 18.56h1.914c.376 0 .736-.146 1.002-.406l5.601-5.48a2.357 2.357 0 0 0 0-3.379 2.472 2.472 0 0 0-3.447 0l-5.6 5.48c-.265.26-.415.614-.415.982v1.877c0 .512.423.926.945.926Zm-4.612-.35c.043.471-.094.959-.27 1.4a3.27 3.27 0 0 0-.026.068c.196-.028.438-.082.715-.165a9.1 9.1 0 0 0 1.183-.456 1.184 1.184 0 0 1 1.565.544 1.14 1.14 0 0 1-.555 1.534c-.808.377-2.13.875-3.21.865-.53-.005-1.393-.142-1.87-.93-.316-.522-.318-1.105-.194-1.649-1.014.504-2.183 1.31-2.549 1.586a1.19 1.19 0 0 1-1.646-.209 1.136 1.136 0 0 1 .214-1.613c.455-.344 1.986-1.407 3.294-1.994.332-.149.69-.286 1.04-.367.31-.073.8-.147 1.285.03a1.55 1.55 0 0 1 1.024 1.356ZM2 5.513a3.374 3.374 0 0 1 3.374-3.375h14.087a3.374 3.374 0 0 1 3.374 3.375v.294a1 1 0 1 1-2 0v-.294c0-.76-.615-1.375-1.374-1.375H5.374C4.615 4.138 4 4.754 4 5.513V15.5a1 1 0 1 1-2 0V5.513Z",
            Color::rgb_u8(52, 199, 89), // #34C759
        )],
    )
}

pub fn folder_color(size: f32) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            fill24(
                "M2.5 5.5A1.5 1.5 0 0 1 4 4h4.7a1.5 1.5 0 0 1 1.15.54l1.1 1.32a1.5 1.5 0 0 0 1.15.54H20A1.5 1.5 0 0 1 21.5 7.9V18.5A1.5 1.5 0 0 1 20 20H4A1.5 1.5 0 0 1 2.5 18.5V5.5Z",
                Color::rgb_u8(245, 183, 49), // #F5B731
            ),
            fill24(
                "M2.5 8.5A1 1 0 0 1 3.5 7.5h17A1 1 0 0 1 21.5 8.5V18.5A1.5 1.5 0 0 1 20 20H4A1.5 1.5 0 0 1 2.5 18.5V8.5Z",
                Color::rgb_u8(255, 209, 92), // #FFD15C
            ),
        ],
    )
}

pub fn file_kind(kind: &str, size: f32) -> SvgIcon {
    match kind {
        "sheet" => sheet_color(size),
        "base" => base_color(size),
        "slides" => slides_color(size),
        "board" | "whiteboard" => whiteboard_color(size),
        "design" | "openpencil" => design_color(size),
        "folder" => folder_color(size),
        _ => doc_color(size),
    }
}

// ── Home / Drive Action Glyphs (`apps/web/src/components/drive-action-icons.tsx`) ───

pub fn new_doc_glyph(size: f32) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            fill24(
                "M2.5 2a1 1 0 0 0-1 1v15.059c0 1.31.541 2.567 1.504 3.494A5.24 5.24 0 0 0 6.635 23h6.073A8 8 0 0 1 20.5 9.398V6.941c0-1.31-.541-2.567-1.504-3.494A5.24 5.24 0 0 0 15.365 2z",
                Color::rgb_u8(80, 131, 251), // #5083FB
            ),
            IconLayer::Oval {
                cx: 18.0,
                cy: 17.0,
                r: 6.0,
                viewbox: 24.0,
                color: Color::rgb_u8(20, 86, 240), // #1456F0
            },
            fill24(
                "M15 17a.75.75 0 0 1 .75-.75h4.5a.75.75 0 0 1 0 1.5h-4.5A.75.75 0 0 1 15 17",
                Color::WHITE,
            ),
            fill24(
                "M18 20a.75.75 0 0 1-.75-.75v-4.5a.75.75 0 0 1 1.5 0v4.5A.75.75 0 0 1 18 20",
                Color::WHITE,
            ),
        ],
    )
}

pub fn upload_glyph(size: f32) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            IconLayer::Oval {
                cx: 18.0,
                cy: 17.0,
                r: 6.0,
                viewbox: 24.0,
                color: Color::rgb_u8(237, 109, 12), // #ED6D0C
            },
            fill24_eo(
                "M11.07 21H6a6 6 0 0 1-.94-11.927 7.001 7.001 0 0 1 13.877-.02A8 8 0 0 0 11.07 21",
                Color::rgb_u8(255, 129, 26), // #FF811A
            ),
            fill24(
                "m19.488 16.68-.816-.816v3.977a.701.701 0 1 1-1.403 0v-3.917l-.756.757a.701.701 0 1 1-.992-.992l1.983-1.984a.7.7 0 0 1 .992 0l1.984 1.984a.701.701 0 0 1-.992.992",
                Color::WHITE,
            ),
        ],
    )
}

pub fn template_glyph(size: f32) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            fill24(
                "M14 13.5a6.5 6.5 0 1 1-13 0 6.5 6.5 0 0 1 13 0",
                Color::rgb_u8(91, 101, 245), // #5B65F5
            ),
            fill24(
                "M10.65 2.848a2 2 0 0 1 2.45-1.414l7.702 2.064a2 2 0 0 1 1.414 2.45l-2.064 7.702a2 2 0 0 1-2.45 1.414L10 13a2 2 0 0 1-1.414-2.45z",
                Color::rgb_u8(252, 202, 3), // #FCCA03
            ),
            fill24(
                "M13.89 10.297a1 1 0 0 1 1.733 0l5.768 9.999a1 1 0 0 1-.866 1.5H8.988a1 1 0 0 1-.866-1.5z",
                Color::rgb_u8(245, 74, 69), // #F54A45
            ),
        ],
    )
}

// ── Navigation & UI Chrome Icons ────────────────────────────────────────────────────

pub fn home(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![fill24(
            "m20 10-8-5.939L4 10v10h5v-3.8a2.2 2.2 0 0 1 2.2-2.2h1.6a2.2 2.2 0 0 1 2.2 2.2V20h5zm-9 11a1 1 0 0 1-1 1H4a2 2 0 0 1-2-2V10a2 2 0 0 1 .75-1.562l8-5.938a2 2 0 0 1 2.5 0l8 5.938A2 2 0 0 1 22 10v10a2 2 0 0 1-2 2h-6a1 1 0 0 1-1-1v-4.8a.2.2 0 0 0-.2-.2h-1.6a.2.2 0 0 0-.2.2z",
            color,
        )],
    )
}

pub fn drive(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![fill24(
            "M8.9 22.8l-6.56-2.96a1 1 0 01-.57-.91V5.07c0-.38.23-.75.57-.9L8.9 1.2c.28-.14.62-.13.9.02l11.86 6.04c.32.17.54.52.54.89v7.37c0 .36-.21.7-.52.87L9.8 22.77c-.28.16-.63.17-.92.03zm-5.13-4.5l4.56 2.03V3.67L3.77 5.71v12.58zm6.56 1.91l9.83-5.27.04-.04V8.76l-9.87-5.02v5.69l2.96 1.82L16 9.68c.9-.52 1.95.61 1.3 1.47a1 1 0 01-.3.26l-6.67 3.86v4.94zm0-8.52v1.37l1.01-.68-1.01-.7z",
            color,
        )],
    )
}

pub fn wiki(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24(
                "M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z",
                color,
                1.8,
            ),
            stroke24(
                "M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z",
                color,
                1.8,
            ),
        ],
    )
}

pub fn sparkles(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            fill24(
                "M10 3L11.75 8.25L17 10L11.75 11.75L10 17L8.25 11.75L3 10L8.25 8.25L10 3Z",
                color,
            ),
            fill24(
                "M18.5 13L19.45 15.55L22 16.5L19.45 17.45L18.5 20L17.55 17.45L15 16.5L17.55 15.55L18.5 13Z",
                color,
            ),
        ],
    )
}

pub fn clock(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18Z", color, 1.8),
            stroke24("M12 7v5l3 2", color, 1.8),
        ],
    )
}

pub fn star(filled: bool, size: f32, color: Color) -> SvgIcon {
    let d = "M12 2.8l2.85 5.77 6.37.93-4.61 4.49 1.09 6.34L12 17.34l-5.7 2.99 1.09-6.34-4.61-4.49 6.37-.93L12 2.8Z";
    if filled {
        SvgIcon::new(size, vec![fill24(d, Color::rgb_u8(255, 170, 0))])
    } else {
        SvgIcon::new(size, vec![stroke24(d, color, 1.8)])
    }
}

pub fn building(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            fill24(
                "M7 7.5a.5.5 0 0 1 .5-.5h1a.5.5 0 0 1 .5.5v1a.5.5 0 0 1-.5.5h-1a.5.5 0 0 1-.5-.5v-1Zm4.5-.5a.5.5 0 0 0-.5.5v1a.5.5 0 0 0 .5.5h1a.5.5 0 0 0 .5-.5v-1a.5.5 0 0 0-.5-.5h-1ZM7 11.5a.5.5 0 0 1 .5-.5h1a.5.5 0 0 1 .5.5v1a.5.5 0 0 1-.5.5h-1a.5.5 0 0 1-.5-.5v-1Zm4.5-.5a.5.5 0 0 0-.5.5v1a.5.5 0 0 0 .5.5h1a.5.5 0 0 0 .5-.5v-1a.5.5 0 0 0-.5-.5h-1Z",
                color,
            ),
            fill24(
                "M5 23a2 2 0 0 1-2-2V3a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v2h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5ZM15 3H5v18h3v-3a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1v3h3V3Zm2 18h2V7h-2v14Z",
                color,
            ),
        ],
    )
}

pub fn trash(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M3 6h18", color, 1.8),
            stroke24("M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2", color, 1.8),
            stroke24("M6 6v14a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2V6", color, 1.8),
            stroke24("M10 11v6", color, 1.8),
            stroke24("M14 11v6", color, 1.8),
        ],
    )
}

pub fn globe(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(size, vec![IconLayer::Stroke {
        d:"M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM2 12h20M12 2c-5.5 5.5-5.5 14.5 0 20 5.5-5.5 5.5-14.5 0-20Z",
        color,width:1.65,
    }])
}

pub fn search(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![fill24(
            "M16.473 17.887A9.46 9.46 0 0 1 10.5 20a9.5 9.5 0 1 1 9.5-9.5 9.46 9.46 0 0 1-2.113 5.973l3.773 3.773a.996.996 0 0 1-.007 1.407.996.996 0 0 1-1.407.007l-3.773-3.773ZM18 10.5a7.5 7.5 0 1 0-15 0 7.5 7.5 0 0 0 15 0Z",
            color,
        )],
    )
}

pub fn sidebar_fold(collapsed: bool, size: f32, color: Color) -> SvgIcon {
    let d = if collapsed {
        "M22 4a1 1 0 0 0-1-1H3a1 1 0 0 0 0 2h18a1 1 0 0 0 1-1Zm-1.111 7c.614 0 1.111.448 1.111 1s-.497 1-1.111 1H13.11c-.613 0-1.11-.448-1.11-1s.498-1 1.111-1h7.778ZM22 20c0-.552-.497-1-1.111-1H13.11c-.614 0-1.111.448-1.111 1s.498 1 1.111 1h7.778c.614 0 1.111-.448 1.111-1ZM8.59 16.864a1.117 1.117 0 0 0 0-1.729l-4.95-3.916c-.676-.535-1.64-.027-1.64.864v7.834c0 .89.964 1.4 1.639.865l4.951-3.918Z"
    } else {
        "M22 4a1 1 0 0 0-1-1H3a1 1 0 0 0 0 2h18a1 1 0 0 0 1-1Zm-11.111 7c.614 0 1.111.448 1.111 1s-.498 1-1.111 1H3.11C2.497 13 2 12.552 2 12s.497-1 1.111-1h7.778ZM12 20c0-.552-.498-1-1.111-1H3.11C2.497 19 2 19.448 2 20s.497 1 1.111 1h7.778c.614 0 1.111-.448 1.111-1Zm3.41-3.136a1.117 1.117 0 0 1 0-1.729l4.951-3.917c.675-.534 1.639-.026 1.639.865v7.834c0 .89-.964 1.4-1.639.865l-4.951-3.918Z"
    };
    SvgIcon::new(size, vec![fill24(d, color)])
}

pub fn add(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![fill24(
            "M12 2a1 1 0 0 0-1 1v8H3a1 1 0 1 0 0 2h8v8a1 1 0 1 0 2 0v-8h8a1 1 0 1 0 0-2h-8V3a1 1 0 0 0-1-1Z",
            color,
        )],
    )
}

pub fn share(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![stroke24(
            "M13 4L21 11L13 18V14C8 14 5 16 3 20C3 12 6 8 13 8Z",
            color,
            1.8,
        )],
    )
}

pub fn cloud_check(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![stroke24(
            "M7 19H6A5 5 0 0 1 5 9A7 7 0 0 1 18.5 9A5 5 0 0 1 18 19H17M8 14L11 17L16 12",
            color,
            1.7,
        )],
    )
}

pub fn undo(redo: bool, size: f32, color: Color) -> SvgIcon {
    let path = if redo {
        "M15 4L21 10L15 16M21 10H10C6 10 3 13 3 17V20"
    } else {
        "M9 4L3 10L9 16M3 10H14C18 10 21 13 21 17V20"
    };
    SvgIcon::new(size, vec![stroke24(path, color, 1.8)])
}

pub fn more(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![fill24(
            "M5.5 11.75a1.75 1.75 0 1 1-3.5 0 1.75 1.75 0 0 1 3.5 0Zm8.225 0a1.75 1.75 0 1 1-3.5 0 1.75 1.75 0 0 1 3.5 0Zm8.275 0a1.75 1.75 0 1 1-3.5 0 1.75 1.75 0 0 1 3.5 0Z",
            color,
        )],
    )
}

pub fn chevron_down(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![stroke24("M6 9l6 6 6-6", color, 2.0)],
    )
}

pub fn chevron_right(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![stroke24("M9 6l6 6-6 6", color, 2.0)],
    )
}

pub fn close(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M6 6l12 12", color, 2.0),
            stroke24("M18 6L6 18", color, 2.0),
        ],
    )
}

pub fn check(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(size, vec![stroke24("M5 12.5l4.5 4.5L19 7", color, 2.2)])
}

pub fn sun(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8Z", color, 1.8),
            stroke24("M12 2v2", color, 1.8),
            stroke24("M12 20v2", color, 1.8),
            stroke24("M4.93 4.93l1.41 1.41", color, 1.8),
            stroke24("M17.66 17.66l1.41 1.41", color, 1.8),
            stroke24("M2 12h2", color, 1.8),
            stroke24("M20 12h2", color, 1.8),
            stroke24("M6.34 17.66l-1.41 1.41", color, 1.8),
            stroke24("M19.07 4.93l-1.41 1.41", color, 1.8),
        ],
    )
}

pub fn moon(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![stroke24(
            "M20.5 14.2A8.5 8.5 0 1 1 9.8 3.5a6.8 6.8 0 0 0 10.7 10.7Z",
            color,
            1.8,
        )],
    )
}

pub fn settings(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z", color, 1.8),
            stroke24(
                "M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z",
                color,
                1.6,
            ),
        ],
    )
}

pub fn lock(locked: bool, size: f32, color: Color) -> SvgIcon {
    if locked {
        SvgIcon::new(
            size,
            vec![
                stroke24(
                    "M5 11h14a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2Z",
                    color,
                    1.8,
                ),
                stroke24("M7 11V7a5 5 0 0 1 10 0v4", color, 1.8),
            ],
        )
    } else {
        SvgIcon::new(
            size,
            vec![
                stroke24(
                    "M5 11h14a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2Z",
                    color,
                    1.8,
                ),
                stroke24("M7 11V7a5 5 0 0 1 9.9-1", color, 1.8),
            ],
        )
    }
}

pub fn comment(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![stroke24(
            "M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v10Z",
            color,
            1.8,
        )],
    )
}

pub fn list_view(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M8 6h13", color, 1.9),
            stroke24("M8 12h13", color, 1.9),
            stroke24("M8 18h13", color, 1.9),
            fill24("M4 6a1.1 1.1 0 1 1-2.2 0A1.1 1.1 0 0 1 4 6Zm0 6a1.1 1.1 0 1 1-2.2 0A1.1 1.1 0 0 1 4 12Zm0 6a1.1 1.1 0 1 1-2.2 0A1.1 1.1 0 0 1 4 18Z", color),
        ],
    )
}

pub fn grid_view(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M3 3h7v7H3z", color, 1.8),
            stroke24("M14 3h7v7h-7z", color, 1.8),
            stroke24("M3 14h7v7H3z", color, 1.8),
            stroke24("M14 14h7v7h-7z", color, 1.8),
        ],
    )
}

pub fn grip_dots(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            IconLayer::Oval { cx: 9.0, cy: 6.0, r: 1.5, viewbox: 24.0, color },
            IconLayer::Oval { cx: 15.0, cy: 6.0, r: 1.5, viewbox: 24.0, color },
            IconLayer::Oval { cx: 9.0, cy: 12.0, r: 1.5, viewbox: 24.0, color },
            IconLayer::Oval { cx: 15.0, cy: 12.0, r: 1.5, viewbox: 24.0, color },
            IconLayer::Oval { cx: 9.0, cy: 18.0, r: 1.5, viewbox: 24.0, color },
            IconLayer::Oval { cx: 15.0, cy: 18.0, r: 1.5, viewbox: 24.0, color },
        ],
    )
}

pub fn outline(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M3 6h18", color, 1.9),
            stroke24("M7 12h14", color, 1.9),
            stroke24("M11 18h10", color, 1.9),
        ],
    )
}

pub fn image_cover(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M3 5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5Z", color, 1.8),
            stroke24("M21 15l-5-5L5 21", color, 1.8),
            IconLayer::Oval { cx: 8.5, cy: 8.5, r: 1.6, viewbox: 24.0, color },
        ],
    )
}

pub fn todo_box(checked: bool, size: f32, accent: Color, border: Color) -> SvgIcon {
    if checked {
        SvgIcon::new(
            size,
            vec![
                fill24(
                    "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z",
                    accent,
                ),
                stroke24("M7 12.2l3.4 3.4L17.2 8.8", Color::WHITE, 2.3),
            ],
        )
    } else {
        SvgIcon::new(
            size,
            vec![stroke24(
                "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z",
                border,
                1.8,
            )],
        )
    }
}

pub fn bullet_list(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            IconLayer::Oval { cx: 4.5, cy: 6.0, r: 1.5, viewbox: 24.0, color },
            IconLayer::Oval { cx: 4.5, cy: 12.0, r: 1.5, viewbox: 24.0, color },
            IconLayer::Oval { cx: 4.5, cy: 18.0, r: 1.5, viewbox: 24.0, color },
            stroke24("M9 6h12", color, 1.8),
            stroke24("M9 12h12", color, 1.8),
            stroke24("M9 18h12", color, 1.8),
        ],
    )
}

pub fn ordered_list(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M10 6h11", color, 1.8),
            stroke24("M10 12h11", color, 1.8),
            stroke24("M10 18h11", color, 1.8),
            stroke24("M4 6h1v4", color, 1.8),
            stroke24("M4 10h2", color, 1.8),
            stroke24("M4 15.5c.4-.5 1.6-.5 2 0 .3.5-.1 1-.8 1.5l-1.2 1h2", color, 1.6),
        ],
    )
}

pub fn callout(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Z", color, 1.7),
            stroke24("M12 8v5", color, 2.0),
            IconLayer::Oval { cx: 12.0, cy: 16.0, r: 1.1, viewbox: 24.0, color },
        ],
    )
}

pub fn quote(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            fill24("M4 5h2.8v14H4V5Z", color),
            stroke24("M10 8h10", color, 1.8),
            stroke24("M10 12h10", color, 1.8),
            stroke24("M10 16h7", color, 1.8),
        ],
    )
}

pub fn code(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M8 8l-5 4 5 4", color, 1.9),
            stroke24("M16 8l5 4-5 4", color, 1.9),
            stroke24("M13.5 5l-3 14", color, 1.7),
        ],
    )
}

pub fn divider(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M3 12h18", color, 2.0),
            stroke24("M7 6h10", color, 1.4),
            stroke24("M7 18h10", color, 1.4),
        ],
    )
}

pub fn copy(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M9 9h10a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2Z", color, 1.8),
            stroke24("M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1", color, 1.8),
        ],
    )
}

pub fn link(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![fill24(
            "M18.849 2.699a5.037 5.037 0 0 0-7.1.97L8.97 7.372a4.784 4.784 0 0 0 .957 6.699l.972.729a1 1 0 0 0 1.2-1.6l-.972-.73a2.784 2.784 0 0 1-.557-3.898l2.777-3.703a3.037 3.037 0 1 1 4.8 3.72l-1.429 1.786a1 1 0 1 0 1.562 1.25l1.43-1.788a5.037 5.037 0 0 0-.862-7.138ZM5.152 21.301a5.037 5.037 0 0 0 7.1-.97l2.777-3.703a4.784 4.784 0 0 0-.957-6.699L13.1 9.2a1 1 0 0 0-1.2 1.6l.973.73a2.784 2.784 0 0 1 .556 3.898l-2.777 3.703a3.037 3.037 0 1 1-4.8-3.72l1.429-1.786a1 1 0 0 0-1.562-1.25l-1.43 1.787a5.037 5.037 0 0 0 .863 7.14Z",
            color,
        )],
    )
}

pub fn play(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(size, vec![fill24("M7 5.2v13.6L19 12 7 5.2Z", color)])
}

pub fn edit(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![fill24(
            "m17.57 7.244-.006-.006.37-.37a1 1 0 0 0 .001-1.412l-3.434-3.453-.002-.002a1 1 0 0 0-1.414 0l-.705.706.01.01L2 13.186V17a1 1 0 0 0 1 1h3.814L17.57 7.244Zm-3.273.389-2.015-2.015 1.487-1.515 2.023 2.034-1.495 1.496Zm-3.415-.587 2.002 2.002-6.913 6.92h-.004l-1.934-1.935v-.003l6.849-6.984ZM3 20a1 1 0 1 0 0 2h18a1 1 0 1 0 0-2H3Z",
            color,
        )],
    )
}

pub fn arrow_up(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(size, vec![stroke24("M6 15l6-6 6 6", color, 1.9)])
}

pub fn arrow_down(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(size, vec![stroke24("M6 9l6 6 6-6", color, 1.9)])
}

pub fn upload_tray(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24("M12 15V4", color, 1.8),
            stroke24("M7.5 8.5L12 4l4.5 4.5", color, 1.8),
            stroke24("M4 15v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3", color, 1.8),
        ],
    )
}

pub fn design(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24(
                "M12 3l8 8-9.5 9.5L4 21l.5-6.5L12 3Z",
                color,
                1.8,
            ),
            stroke24("M9.5 6.5l8 8", color, 1.6),
            IconLayer::Oval {
                cx: 12.0,
                cy: 12.0,
                r: 1.5,
                viewbox: 24.0,
                color,
            },
        ],
    )
}

pub fn design_color(size: f32) -> SvgIcon {
    let indigo = Color::rgb_u8(0x4F, 0x46, 0xE5);
    let accent = Color::rgb_u8(0x33, 0x70, 0xFF);
    SvgIcon::new(
        size,
        vec![
            IconLayer::Fill {
                d: "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z",
                viewbox: 24.0,
                color: Color::rgb_u8(0xEB, 0xF1, 0xFF),
                even_odd: false,
            },
            stroke24(
                "M13.5 6.5l4 4L10 18H6v-4l7.5-7.5Z",
                indigo,
                1.8,
            ),
            IconLayer::Oval {
                cx: 17.5,
                cy: 17.5,
                r: 1.8,
                viewbox: 24.0,
                color: accent,
            },
        ],
    )
}

/// Vector sidebar/navigation icon matching `NavModule`.
pub fn brain(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24(
                "M9.5 4.5a3 3 0 0 0-3 3v.5a2.5 2.5 0 0 0-2 2.45c0 1.02.61 1.9 1.5 2.28V15a3.5 3.5 0 0 0 3.5 3.5h1V4.5h-1Z",
                color,
                1.7,
            ),
            stroke24(
                "M14.5 4.5a3 3 0 0 1 3 3v.5a2.5 2.5 0 0 1 2 2.45c0 1.02-.61 1.9-1.5 2.28V15a3.5 3.5 0 0 1-3.5 3.5h-1V4.5h1Z",
                color,
                1.7,
            ),
            stroke24("M9 9.5h2M13 9.5h2M9 13.5h2M13 13.5h2", color, 1.5),
        ],
    )
}

pub fn pin(pinned: bool, size: f32, color: Color) -> SvgIcon {
    if pinned {
        SvgIcon::new(
            size,
            vec![
                fill24(
                    "M15 4.5l4.5 4.5-2.1 2.1-1.1-.6-3.1 3.1.8 2.8-1.4 1.4-3.3-3.3-3.9 3.9-.7-.7 3.9-3.9-3.3-3.3 1.4-1.4 2.8.8 3.1-3.1-.6-1.1L15 4.5Z",
                    color,
                ),
            ],
        )
    } else {
        SvgIcon::new(
            size,
            vec![
                stroke24(
                    "M15 4.5l4.5 4.5-2 2-1.2-.5-3.1 3.1.8 2.8-1.4 1.4-6.4-6.4 1.4-1.4 2.8.8 3.1-3.1-.5-1.2 2-2Z",
                    color,
                    1.7,
                ),
                stroke24("M9.5 14.5L5 19", color, 1.8),
            ],
        )
    }
}

pub fn eye(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24(
                "M2.5 12s3.5-6 9.5-6 9.5 6 9.5 6-3.5 6-9.5 6-9.5-6-9.5-6Z",
                color,
                1.8,
            ),
            IconLayer::StrokeOval {
                cx: 12.0,
                cy: 12.0,
                r: 2.5,
                viewbox: 24.0,
                color,
                width: 1.8,
            },
        ],
    )
}

pub fn shield(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24(
                "M12 3l7 3v5.5c0 4.6-3 8.1-7 9.5-4-1.4-7-4.9-7-9.5V6l7-3Z",
                color,
                1.8,
            ),
            stroke24("M9.5 12l1.8 1.8 3.5-3.6", color, 1.8),
        ],
    )
}

pub fn network(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            IconLayer::StrokeOval {
                cx: 12.0,
                cy: 5.5,
                r: 2.2,
                viewbox: 24.0,
                color,
                width: 1.7,
            },
            IconLayer::StrokeOval {
                cx: 6.0,
                cy: 17.5,
                r: 2.2,
                viewbox: 24.0,
                color,
                width: 1.7,
            },
            IconLayer::StrokeOval {
                cx: 18.0,
                cy: 17.5,
                r: 2.2,
                viewbox: 24.0,
                color,
                width: 1.7,
            },
            stroke24("M10.8 7.5L7.1 15.4M13.2 7.5l3.7 7.9M8.3 17.5h7.4", color, 1.7),
        ],
    )
}

pub fn inbox(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            stroke24(
                "M4 13V6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v7l-2 6a2 2 0 0 1-1.9 1H7.9A2 2 0 0 1 6 19l-2-6Z",
                color,
                1.8,
            ),
            stroke24("M4 13h4.5l1.5 2.5h4L15.5 13H20", color, 1.8),
        ],
    )
}

pub fn nav_icon(module: NavModule, size: f32, color: Color) -> SvgIcon {
    match module {
        NavModule::Home => home(size, color),
        NavModule::Drive => drive(size, color),
        NavModule::Wiki => wiki(size, color),
        NavModule::Ai => sparkles(size, color),
        NavModule::Recent => clock(size, color),
        NavModule::Favorites => star(false, size, color),
        NavModule::Org => building(size, color),
        NavModule::Trash => trash(size, color),
        NavModule::Doc => doc_color(size),
        NavModule::Sheet => sheet_color(size),
        NavModule::Base => base_color(size),
        NavModule::Slides => slides_color(size),
        NavModule::Whiteboard => whiteboard_color(size),
        NavModule::Design => design(size, color),
    }
}
