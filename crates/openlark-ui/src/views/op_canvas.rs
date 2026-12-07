//! Shared GPU vector canvas painter for OpenPencil (`.op`) scenes.
//!
//! Used by both Cloud Doc embedded OpenPencil blocks (`views/openpencil_embed.rs`)
//! and OpenPencil Studio Pro Mode (`views/openpencil_studio.rs`).

use std::cell::RefCell;
use std::collections::HashMap;

use crate::theme::OpenLarkTheme;
use jian_ui::prelude::*;
use jian_ui::{LayoutId, Length, Painter, Style};
use jian_widgets::TextLayout;
use openlark_core::openpencil::{OpNodeKind, ResolvedOpNode};

/// Viewport transform mapping OpenPencil document coordinates to canvas-local pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpCanvasTransform {
    pub zoom: f32,
    pub pan: Point2D,
}

impl Default for OpCanvasTransform {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Point2D::new(24.0, 24.0),
        }
    }
}

impl OpCanvasTransform {
    pub fn doc_to_screen(&self, canvas_origin: Point2D, doc_pt: Point2D) -> Point2D {
        Point2D::new(
            canvas_origin.x + self.pan.x + doc_pt.x * self.zoom,
            canvas_origin.y + self.pan.y + doc_pt.y * self.zoom,
        )
    }

    pub fn screen_to_doc(&self, canvas_origin: Point2D, window_pt: Point2D) -> Point2D {
        let z = self.zoom.max(0.001);
        Point2D::new(
            (window_pt.x - canvas_origin.x - self.pan.x) / z,
            (window_pt.y - canvas_origin.y - self.pan.y) / z,
        )
    }

    /// Computes a centered fit transform for `rects` inside `(viewport_w, viewport_h)`.
    pub fn fit_rects(rects: &[ResolvedOpNode], viewport_w: f32, viewport_h: f32, pad: f32) -> Self {
        Self::fit(rects, viewport_w, viewport_h, pad, 0.0, 0.0, 2.0)
    }

    /// Opening the inspector should not recenter a design that already fits.
    fn fit(
        rects: &[ResolvedOpNode],
        viewport_w: f32,
        viewport_h: f32,
        pad: f32,
        left: f32,
        inspector: f32,
        max_zoom: f32,
    ) -> Self {
        let mut visible = rects.iter().filter(|n| n.visible).peekable();
        if visible.peek().is_none() || viewport_w <= 20.0 || viewport_h <= 20.0 {
            return Self {
                zoom: 1.0,
                pan: Point2D::new(pad + left, pad),
            };
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for n in visible {
            min_x = min_x.min(n.x);
            min_y = min_y.min(n.y);
            max_x = max_x.max(n.x + n.width.max(1.0));
            max_y = max_y.max(n.y + n.height.max(1.0));
        }
        let bw = (max_x - min_x).max(40.0);
        let bh = (max_y - min_y).max(40.0);
        let avail_w = (viewport_w - left - pad * 2.0).max(40.0);
        let avail_h = (viewport_h - pad * 2.0).max(40.0);
        let zoom = (avail_w / bw).min(avail_h / bh).clamp(0.001, max_zoom);
        let desired_x = (viewport_w + inspector - bw * zoom) * 0.5;
        let pan_x = desired_x.clamp(left + pad, (viewport_w - pad - bw * zoom).max(left + pad))
            - min_x * zoom;
        let pan_y = pad + (avail_h - bh * zoom) * 0.5 - min_y * zoom;
        Self {
            zoom,
            pan: Point2D::new(pan_x.round(), pan_y.round()),
        }
    }
}

thread_local! {
    static CANVAS_GEOMETRY: RefCell<HashMap<String, (Rect, OpCanvasTransform)>> =
        RefCell::new(HashMap::new());
}

pub fn record_canvas_geometry(key: &str, rect: Rect, transform: OpCanvasTransform) {
    CANVAS_GEOMETRY.with(|map| {
        map.borrow_mut().insert(key.to_string(), (rect, transform));
    });
}

pub fn get_canvas_geometry(key: &str) -> Option<(Rect, OpCanvasTransform)> {
    CANVAS_GEOMETRY.with(|map| map.borrow().get(key).copied())
}

pub fn window_to_doc_point(key: &str, window_pt: Point2D) -> Option<Point2D> {
    let (rect, tr) = get_canvas_geometry(key)?;
    Some(tr.screen_to_doc(rect.origin, window_pt))
}

/// Hit-tests the 4 corner resize handles of `node` in document coordinates:
/// `0 = NW`, `1 = NE`, `2 = SW`, `3 = SE`.
pub fn hit_test_resize_handle(node: &ResolvedOpNode, doc_pt: Point2D, zoom: f32) -> Option<u8> {
    let hit_r = 10.0 / zoom.max(0.2);
    let corners = [
        (0u8, node.x, node.y),
        (1u8, node.x + node.width, node.y),
        (2u8, node.x, node.y + node.height),
        (3u8, node.x + node.width, node.y + node.height),
    ];
    let mut best: Option<(u8, f32)> = None;
    for (idx, cx, cy) in corners {
        let dist = (doc_pt.x - cx).hypot(doc_pt.y - cy);
        if dist <= hit_r && best.is_none_or(|(_, d)| dist < d) {
            best = Some((idx, dist));
        }
    }
    best.map(|(idx, _)| idx)
}

/// Parses `#RGB`, `#RRGGBB`, or `#RRGGBBAA` with an additional opacity multiplier.
pub fn parse_op_color(raw: &str, opacity: f32) -> Option<Color> {
    let hex = raw.trim().strip_prefix('#')?;
    let (r, g, b, a_base) = match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            (r, g, b, 255u8)
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            (r, g, b, 255u8)
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            (r, g, b, a)
        }
        _ => return None,
    };
    let a = ((a_base as f32) / 255.0) * opacity.clamp(0.0, 1.0);
    Some(Color::rgba_u8(r, g, b, a))
}

/// The editor shows the grid and frame names. Embedded previews show just the artwork.
#[allow(clippy::too_many_arguments)]
pub fn paint_op_scene(
    painter: &mut dyn Painter,
    bounds: Rect,
    nodes: &[ResolvedOpNode],
    transform: OpCanvasTransform,
    selected_id: Option<&str>,
    hovered_id: Option<&str>,
    dark: bool,
    guides: bool,
    studio: Option<(Color, Color)>,
) {
    if bounds.size.x <= 1.0 || bounds.size.y <= 1.0 {
        return;
    }

    painter.save();
    painter.clip_rect(bounds);

    let bg = if let Some((surface, _)) = studio {
        surface
    } else if dark {
        Color::rgb_u8(0x18, 0x1A, 0x1F)
    } else {
        Color::rgb_u8(0xF5, 0xF6, 0xF8)
    };
    painter.fill_rect(bounds, bg);

    if guides && studio.is_none() {
        paint_dot_grid(painter, bounds, transform, dark);
    }

    let zoom = transform.zoom.max(0.001);
    let accent = studio.map_or(Color::rgb_u8(0x33, 0x70, 0xFF), |(_, accent)| accent);
    let hover_stroke = Color::rgba_u8(0x33, 0x70, 0xFF, 0.5);
    let default_text_color = if dark {
        Color::rgb_u8(0xE8, 0xEA, 0xED)
    } else {
        Color::rgb_u8(0x1F, 0x23, 0x29)
    };

    for node in nodes {
        if !node.visible {
            continue;
        }
        let tl = transform.doc_to_screen(bounds.origin, Point2D::new(node.x, node.y));
        let sw = (node.width * zoom).max(1.0);
        let sh = (node.height * zoom).max(1.0);
        let rect = Rect::xywh(tl.x, tl.y, sw, sh);

        // Quick frustum cull
        if rect.origin.x + rect.size.x < bounds.origin.x - 40.0
            || rect.origin.y + rect.size.y < bounds.origin.y - 40.0
            || rect.origin.x > bounds.origin.x + bounds.size.x + 40.0
            || rect.origin.y > bounds.origin.y + bounds.size.y + 40.0
        {
            continue;
        }

        let radius = (node.corner_radius * zoom).min(sw * 0.5).min(sh * 0.5);
        let fill_color = node
            .fill_hex
            .as_deref()
            .and_then(|h| parse_op_color(h, node.opacity));
        let stroke_color = node
            .stroke_hex
            .as_deref()
            .and_then(|h| parse_op_color(h, node.opacity));
        let stroke_w = (node.stroke_width * zoom).clamp(0.75, 8.0);

        // Top-level frame title + soft elevation shadow
        if node.depth == 0 && node.kind == OpNodeKind::Frame {
            // Two-layer elevation: a tight contact shadow plus a wide ambient blur.
            let (contact, ambient) = if dark {
                (Color::rgba_u8(0, 0, 0, 0.35), Color::rgba_u8(0, 0, 0, 0.30))
            } else {
                (
                    Color::rgba_u8(0x1F, 0x23, 0x29, 0.06),
                    Color::rgba_u8(0x1F, 0x23, 0x29, 0.08),
                )
            };
            let r = radius.max(2.0);
            let blur = (16.0 * zoom).clamp(4.0, 24.0);
            painter.fill_drop_shadow(
                Rect::xywh(rect.origin.x, rect.origin.y + 1.0, rect.size.x, rect.size.y),
                r,
                2.0,
                contact,
            );
            painter.fill_drop_shadow(
                Rect::xywh(
                    rect.origin.x,
                    rect.origin.y + blur * 0.35,
                    rect.size.x,
                    rect.size.y,
                ),
                r,
                blur,
                ambient,
            );
            if guides && zoom >= 0.32 && !node.name.trim().is_empty() {
                let lbl_col = if selected_id == Some(node.id.as_str()) {
                    accent
                } else if dark {
                    Color::rgb_u8(0x9A, 0xA0, 0xA6)
                } else {
                    Color::rgb_u8(0x64, 0x6A, 0x73)
                };
                let lbl = TextLayout::single_run(
                    &node.name,
                    "sans-serif",
                    11.0,
                    lbl_col.to_jian(),
                    Point2D::ZERO,
                )
                .with_font_weight(500);
                painter.draw_text(
                    &lbl,
                    Point2D::new(
                        rect.origin.x,
                        (rect.origin.y - 16.0).max(bounds.origin.y + 2.0),
                    ),
                );
            }
        }

        match &node.kind {
            OpNodeKind::Ellipse => {
                if let Some(fc) = fill_color {
                    painter.fill_oval(rect, fc);
                }
                if let Some(sc) = stroke_color {
                    painter.stroke_oval(rect, sc, stroke_w);
                }
            }
            OpNodeKind::Line => {
                let lc = stroke_color
                    .or(fill_color)
                    .unwrap_or(Color::rgb_u8(0x8F, 0x95, 0x9E));
                let from = Point2D::new(rect.origin.x, rect.origin.y + rect.size.y * 0.5);
                let to = Point2D::new(
                    rect.origin.x + rect.size.x,
                    if node.height.abs() > 2.0 {
                        rect.origin.y + rect.size.y
                    } else {
                        rect.origin.y + rect.size.y * 0.5
                    },
                );
                painter.stroke_line(from, to, lc, stroke_w.max(1.2));
            }
            OpNodeKind::Path => {
                if let Some(d) = node.path_d.as_deref().filter(|s| !s.trim().is_empty()) {
                    if let Some(fc) = fill_color {
                        painter.fill_svg_path_in_rect(d, rect, fc);
                    }
                    if let Some(sc) = stroke_color {
                        painter.stroke_svg_path_in_rect(d, rect, sc, stroke_w);
                    }
                } else {
                    if let Some(fc) = fill_color {
                        painter.fill_round_rect(rect, radius, fc);
                    }
                    if let Some(sc) = stroke_color {
                        painter.stroke_round_rect(rect, radius, sc, stroke_w);
                    }
                }
            }
            OpNodeKind::Text | OpNodeKind::IconFont => {
                let content = node.text.as_deref().unwrap_or("");
                if !content.is_empty() {
                    let tc = fill_color.unwrap_or(default_text_color);
                    let font_px = (node.font_size * zoom).clamp(1.0, 72.0);
                    let line_h = font_px * 1.32;
                    painter.save();
                    painter.clip_rect(Rect::xywh(
                        rect.origin.x - 2.0,
                        rect.origin.y - 2.0,
                        rect.size.x + 12.0,
                        rect.size.y + line_h,
                    ));
                    for (li, line) in content.split('\n').enumerate() {
                        let layout = TextLayout::single_run(
                            line,
                            "sans-serif",
                            font_px,
                            tc.to_jian(),
                            Point2D::ZERO,
                        )
                        .with_font_weight(node.font_weight);
                        painter.draw_text(
                            &layout,
                            Point2D::new(rect.origin.x, rect.origin.y + (li as f32) * line_h),
                        );
                    }
                    painter.restore();
                }
            }
            _ => {
                if let Some(fc) = fill_color {
                    if radius > 0.25 {
                        painter.fill_round_rect(rect, radius, fc);
                    } else {
                        painter.fill_rect(rect, fc);
                    }
                }
                if let Some(sc) = stroke_color {
                    if radius > 0.25 {
                        painter.stroke_round_rect(rect, radius, sc, stroke_w);
                    } else {
                        painter.stroke_rect(rect, sc, stroke_w);
                    }
                }
            }
        }
    }

    // Hover outline
    if let Some(hid) = hovered_id {
        if selected_id != Some(hid) {
            if let Some(node) = nodes.iter().find(|n| n.id == hid && n.visible) {
                let tl = transform.doc_to_screen(bounds.origin, Point2D::new(node.x, node.y));
                let rect = Rect::xywh(
                    tl.x,
                    tl.y,
                    (node.width * zoom).max(1.0),
                    (node.height * zoom).max(1.0),
                );
                painter.stroke_rect(rect, hover_stroke, 1.0);
            }
        }
    }

    // Selection bounding box, 4 corner resize handles & dimension badge
    if let Some(sid) = selected_id {
        if let Some(node) = nodes.iter().find(|n| n.id == sid && n.visible) {
            let tl = transform.doc_to_screen(bounds.origin, Point2D::new(node.x, node.y));
            let sw = (node.width * zoom).max(2.0);
            let sh = (node.height * zoom).max(2.0);
            let sel_rect = Rect::xywh(tl.x, tl.y, sw, sh);
            let sel_color = if node.locked {
                Color::rgb_u8(0xF5, 0x9E, 0x0B)
            } else {
                accent
            };
            painter.stroke_rect(sel_rect, sel_color, 1.5);

            if !node.locked {
                let hs = 7.0_f32;
                let half = hs * 0.5;
                let corners = [
                    (sel_rect.origin.x, sel_rect.origin.y),
                    (sel_rect.origin.x + sel_rect.size.x, sel_rect.origin.y),
                    (sel_rect.origin.x, sel_rect.origin.y + sel_rect.size.y),
                    (
                        sel_rect.origin.x + sel_rect.size.x,
                        sel_rect.origin.y + sel_rect.size.y,
                    ),
                ];
                for (cx, cy) in corners {
                    let hr = Rect::xywh(cx - half, cy - half, hs, hs);
                    painter.fill_rect(hr, Color::WHITE);
                    painter.stroke_rect(hr, accent, 1.4);
                }
            }

            // Prefer the outside edge for text so the badge doesn't hide the next line.
            let dim_label = if node.locked {
                format!(
                    "{} × {} (锁定)",
                    node.width.round() as i32,
                    node.height.round() as i32
                )
            } else {
                format!(
                    "{} × {}",
                    node.width.round() as i32,
                    node.height.round() as i32
                )
            };
            let pill_w = (painter
                .measure_text_family_styled(&dim_label, 10.0, "sans-serif", 600, false)
                .ceil()
                + 12.0)
                .max(48.0);
            let alongside = node.kind == OpNodeKind::Text
                && tl.x + sw + 8.0 + pill_w < bounds.origin.x + bounds.size.x;
            let x = if alongside {
                tl.x + sw + 8.0
            } else {
                tl.x + (sw - pill_w) * 0.5
            };
            let y = if alongside {
                tl.y + (sh - 18.0) * 0.5
            } else {
                tl.y + sh + 6.0
            };
            let pill_x = x.clamp(
                bounds.origin.x,
                (bounds.origin.x + bounds.size.x - pill_w).max(bounds.origin.x),
            );
            let pill_y = if y + 18.0 > bounds.origin.y + bounds.size.y {
                (tl.y - 24.0).max(bounds.origin.y)
            } else {
                y
            };
            let pill_rect = Rect::xywh(pill_x, pill_y, pill_w, 18.0);
            painter.fill_round_rect(pill_rect, 4.0, sel_color);
            let pill_txt = TextLayout::single_run(
                &dim_label,
                "sans-serif",
                10.0,
                Color::WHITE.to_jian(),
                Point2D::ZERO,
            )
            .with_font_weight(600);
            painter.draw_text(&pill_txt, Point2D::new(pill_x + 6.0, pill_y + 3.0));
        }
    }

    painter.restore();
}

fn paint_dot_grid(
    painter: &mut dyn Painter,
    bounds: Rect,
    transform: OpCanvasTransform,
    dark: bool,
) {
    let step = (24.0 * transform.zoom).clamp(12.0, 64.0);
    let dot_col = if dark {
        Color::rgb_u8(0x34, 0x38, 0x42)
    } else {
        Color::rgb_u8(0xDC, 0xE0, 0xE6)
    };
    let start_x = bounds.origin.x + (transform.pan.x.rem_euclid(step));
    let start_y = bounds.origin.y + (transform.pan.y.rem_euclid(step));
    let mut y = start_y;
    let max_x = bounds.origin.x + bounds.size.x;
    let max_y = bounds.origin.y + bounds.size.y;
    while y < max_y {
        let mut x = start_x;
        while x < max_x {
            painter.fill_rect(Rect::xywh(x, y, 1.5, 1.5), dot_col);
            x += step;
        }
        y += step;
    }
}

#[derive(Clone, Copy)]
struct StudioViewport {
    left: f32,
    inspector: f32,
    surface: Color,
    accent: Color,
}

/// Custom `jian-ui` element that paints a resolved OpenPencil scene and records
/// its painted bounds & effective transform for 1:1 pointer hit-testing.
pub struct OpSceneCanvas {
    id: ElementId,
    canvas_key: String,
    fixed_height: Option<f32>,
    nodes: Vec<ResolvedOpNode>,
    transform: Option<OpCanvasTransform>,
    manual_view: Option<(Point2D, OpCanvasTransform)>,
    fit_zoom_scale: f32,
    fit_pad: f32,
    selected_id: Option<String>,
    hovered_id: Option<String>,
    dark: bool,
    guides: bool,
    studio: Option<StudioViewport>,
}

impl OpSceneCanvas {
    pub fn new(
        id: impl Into<ElementId>,
        canvas_key: impl Into<String>,
        nodes: Vec<ResolvedOpNode>,
    ) -> Self {
        Self {
            id: id.into(),
            canvas_key: canvas_key.into(),
            fixed_height: None,
            nodes,
            transform: None,
            manual_view: None,
            fit_zoom_scale: 1.0,
            fit_pad: 24.0,
            selected_id: None,
            hovered_id: None,
            dark: false,
            guides: true,
            studio: None,
        }
    }

    /// Keep auto-fit artwork clear of the editing tools and assistant.
    pub(super) fn studio(mut self, left: f32, inspector: f32, theme: OpenLarkTheme) -> Self {
        self.studio = Some(StudioViewport {
            left,
            inspector,
            surface: theme.sidebar_bg,
            accent: theme.kit.accent,
        });
        self.fit_pad = 24.0;
        self
    }

    pub(super) fn manual_view(mut self, view: Option<(Point2D, OpCanvasTransform)>) -> Self {
        self.manual_view = view;
        self
    }

    pub fn height(mut self, px: f32) -> Self {
        self.fixed_height = Some(px.max(80.0));
        self
    }

    pub fn transform(mut self, tr: OpCanvasTransform) -> Self {
        self.transform = Some(tr);
        self
    }

    pub fn fit_with_scale(mut self, scale: f32, pad: f32) -> Self {
        self.transform = None;
        self.fit_zoom_scale = scale.clamp(0.25, 3.0);
        self.fit_pad = pad;
        self
    }

    pub fn selected(mut self, id: Option<String>) -> Self {
        self.selected_id = id;
        self
    }

    pub fn hovered(mut self, id: Option<String>) -> Self {
        self.hovered_id = id;
        self
    }

    pub fn guides(mut self, show: bool) -> Self {
        self.guides = show;
        self
    }

    pub fn dark(mut self, dark: bool) -> Self {
        self.dark = dark;
        self
    }
}

impl Element for OpSceneCanvas {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn request_layout(
        &mut self,
        _id: Option<&ElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = if let Some(h) = self.fixed_height {
            Style {
                width: Length::Percent(1.0),
                height: Length::Px(h),
                flex_shrink: 0.0,
                ..Default::default()
            }
        } else {
            Style {
                width: Length::Percent(1.0),
                height: Length::Percent(1.0),
                flex_grow: 1.0,
                flex_shrink: 1.0,
                ..Default::default()
            }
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
        let manual = self
            .manual_view
            .filter(|(size, _)| *size == bounds.size)
            .map(|(_, tr)| tr);
        let effective = if let Some(tr) = self.transform.or(manual) {
            tr
        } else {
            let mut fit = match self.studio {
                Some(view) => OpCanvasTransform::fit(
                    &self.nodes,
                    bounds.size.x,
                    bounds.size.y,
                    self.fit_pad,
                    view.left.min((bounds.size.x - 128.0).max(0.0)),
                    view.inspector,
                    1.0,
                ),
                None => OpCanvasTransform::fit_rects(
                    &self.nodes,
                    bounds.size.x,
                    bounds.size.y,
                    self.fit_pad,
                ),
            };
            if (self.fit_zoom_scale - 1.0).abs() > 0.005 {
                let cx = bounds.size.x * 0.5;
                let cy = bounds.size.y * 0.5;
                let ratio = (fit.zoom * self.fit_zoom_scale).clamp(0.001, 4.0) / fit.zoom;
                fit.pan.x = cx - (cx - fit.pan.x) * ratio;
                fit.pan.y = cy - (cy - fit.pan.y) * ratio;
                fit.zoom *= ratio;
            }
            fit
        };

        record_canvas_geometry(&self.canvas_key, bounds, effective);
        paint_op_scene(
            painter,
            bounds,
            &self.nodes,
            effective,
            self.selected_id.as_deref(),
            self.hovered_id.as_deref(),
            self.dark,
            self.guides,
            self.studio.map(|view| (view.surface, view.accent)),
        );
    }
}

impl IntoElement for OpSceneCanvas {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}
