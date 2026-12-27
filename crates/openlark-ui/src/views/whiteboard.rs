use std::cell::Cell;

use jian_kit::prelude::*;
use jian_ui::prelude::*;
use jian_ui::{ClickEvent, Painter};
use jian_widgets::TextLayout;

use openlark_core::model::{BoardEdge, BoardNode, WhiteboardDoc};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::{BoardResizeDrag, OpenLarkAppView};
use crate::icons::{self, IconLayer, SvgIcon};
use crate::text_wrap::hex_color;
use crate::theme::OpenLarkTheme;
use crate::views::wb_extras;

/// Consistent world-space origin padding so seeded nodes start clear of the top-left pill
/// and left vertical tool dock while staying 1:1 aligned between painting and hit-testing.
const BOARD_WORLD_OFFSET: Point2D = Point2D::new(96.0, 96.0);

const BOARD_MIN_ZOOM: f32 = 0.2;
const BOARD_MAX_ZOOM: f32 = 3.0;

thread_local! {
    /// Window-space rect of the painted `CanvasSurface`, captured during paint so
    /// pointer hit-testing and viewport-centered zoom/fit use exact geometry.
    static LAST_CANVAS_RECT: Cell<Rect> = const { Cell::new(Rect::ZERO) };
    /// Guard flags so clicking a node or corner handle without dragging never pushes
    /// a duplicate no-op snapshot onto `board_undo_stack`.
    static MOVE_UNDO_PUSHED: Cell<bool> = const { Cell::new(false) };
    static RESIZE_UNDO_PUSHED: Cell<bool> = const { Cell::new(false) };
}

fn last_canvas_rect() -> Rect {
    LAST_CANVAS_RECT.with(Cell::get)
}

fn last_canvas_origin() -> Point2D {
    last_canvas_rect().origin
}

fn last_canvas_center() -> Point2D {
    let r = last_canvas_rect();
    if r.size.x > 40.0 && r.size.y > 40.0 {
        Point2D::new(r.size.x * 0.5, r.size.y * 0.5)
    } else {
        Point2D::new(420.0, 280.0)
    }
}

fn record_canvas_rect(rect: Rect) {
    LAST_CANVAS_RECT.with(|c| c.set(rect));
}

fn zoom_canvas_clamped(c: &mut CanvasSurfaceState, factor: f32) {
    let anchor = last_canvas_center();
    let target = (c.zoom * factor).clamp(BOARD_MIN_ZOOM, BOARD_MAX_ZOOM);
    if c.zoom > 0.001 {
        c.zoom_around(target / c.zoom, anchor);
    }
}

fn fit_board_viewport(c: &mut CanvasSurfaceState, nodes: &[BoardNode]) {
    let r = last_canvas_rect();
    if nodes.is_empty() || r.size.x < 160.0 || r.size.y < 160.0 {
        c.pan = Point2D::ZERO;
        c.zoom = 1.0;
        return;
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for n in nodes {
        min_x = min_x.min(n.x + BOARD_WORLD_OFFSET.x);
        min_y = min_y.min(n.y + BOARD_WORLD_OFFSET.y);
        max_x = max_x.max(n.x + n.w + BOARD_WORLD_OFFSET.x);
        max_y = max_y.max(n.y + n.h + BOARD_WORLD_OFFSET.y);
    }
    let pad_l = 76.0;
    let pad_r = 40.0;
    let pad_t = 76.0;
    let pad_b = 76.0;
    // If all nodes already sit cleanly inside the default 100% viewport, restore clean 1:1 framing.
    if min_x >= pad_l && min_y >= pad_t && max_x <= r.size.x - pad_r && max_y <= r.size.y - pad_b {
        c.pan = Point2D::ZERO;
        c.zoom = 1.0;
        return;
    }
    let usable_w = (r.size.x - pad_l - pad_r).max(120.0);
    let usable_h = (r.size.y - pad_t - pad_b).max(120.0);
    let bw = (max_x - min_x).max(120.0);
    let bh = (max_y - min_y).max(80.0);
    let zoom = (usable_w / bw).min(usable_h / bh).clamp(0.35, 1.25);
    let pan_x = pad_l + (usable_w - bw * zoom) * 0.5 - min_x * zoom;
    let pan_y = pad_t + (usable_h - bh * zoom) * 0.5 - min_y * zoom;
    c.zoom = zoom;
    c.pan = Point2D::new(pan_x.round(), pan_y.round());
}

fn window_to_board_world(window_pos: Point2D, cam: &CanvasSurfaceState) -> Point2D {
    let local = window_pos - last_canvas_origin();
    let world = cam.screen_to_world(local);
    Point2D::new(
        world.x - BOARD_WORLD_OFFSET.x,
        world.y - BOARD_WORLD_OFFSET.y,
    )
}

fn hit_test_board_node(nodes: &[BoardNode], world_pt: Point2D) -> Option<&BoardNode> {
    nodes.iter().rev().find(|n| {
        world_pt.x >= n.x
            && world_pt.x <= n.x + n.w
            && world_pt.y >= n.y
            && world_pt.y <= n.y + n.h
    })
}

/// Hit-test the 4 corner resize handles of a selected node in world coordinates:
/// `0 = NW`, `1 = NE`, `2 = SW`, `3 = SE`, with a generous `14.0 / zoom` hit radius.
fn hit_test_resize_corner(node: &BoardNode, world_pt: Point2D, zoom: f32) -> Option<u8> {
    let hit_r = 14.0 / zoom.max(0.25);
    let corners = [
        (0u8, node.x, node.y),
        (1u8, node.x + node.w, node.y),
        (2u8, node.x, node.y + node.h),
        (3u8, node.x + node.w, node.y + node.h),
    ];
    let mut best: Option<(u8, f32)> = None;
    for (idx, cx, cy) in corners {
        let dist = (world_pt.x - cx).hypot(world_pt.y - cy);
        if dist <= hit_r && best.map(|(_, d)| dist < d).unwrap_or(true) {
            best = Some((idx, dist));
        }
    }
    best.map(|(idx, _)| idx)
}

fn clamp_char_boundary(s: &str, byte_idx: usize) -> usize {
    let mut idx = byte_idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

// ── Crisp 24px Vector Tool Icons (via crate::icons::SvgIcon) ───────────────────────

fn stroke_icon(size: f32, color: Color, width: f32, paths: &[&'static str]) -> SvgIcon {
    SvgIcon::new(
        size,
        paths
            .iter()
            .map(|&d| IconLayer::Stroke { d, color, width })
            .collect(),
    )
}

fn icon_select(size: f32, color: Color) -> SvgIcon {
    stroke_icon(size, color, 1.8, &["M4 4l7.1 17 2.5-7.4L21 11.1 4 4Z"])
}

fn icon_pan(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        color,
        1.7,
        &[
            "M18 11V6a2 2 0 0 0-4 0",
            "M14 10V4a2 2 0 0 0-4 0v6",
            "M10 10.5V6a2 2 0 0 0-4 0v8",
            "M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L6 15",
        ],
    )
}

fn icon_sticky(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        color,
        1.8,
        &[
            "M5 3h14a2 2 0 0 1 2 2v10l-6 6H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z",
            "M15 21v-4a2 2 0 0 1 2-2h4",
        ],
    )
}

fn icon_shape(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        color,
        1.8,
        &["M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Z"],
    )
}

fn icon_connector(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        color,
        1.8,
        &["M4 18h6V6h10", "M16 3l4 3-4 3"],
    )
}

fn icon_text_tool(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        color,
        1.8,
        &["M4 7V4h16v3", "M9 20h6", "M12 4v16"],
    )
}

fn icon_mindmap(size: f32, color: Color) -> SvgIcon {
    SvgIcon::new(
        size,
        vec![
            IconLayer::Stroke {
                d: "M4 12h5",
                color,
                width: 1.8,
            },
            IconLayer::Stroke {
                d: "M9 12c2.5 0 2.5-6 5.5-6H20",
                color,
                width: 1.8,
            },
            IconLayer::Stroke {
                d: "M9 12h11",
                color,
                width: 1.8,
            },
            IconLayer::Stroke {
                d: "M9 12c2.5 0 2.5 6 5.5 6H20",
                color,
                width: 1.8,
            },
            IconLayer::Oval {
                cx: 4.5,
                cy: 12.0,
                r: 2.2,
                viewbox: 24.0,
                color,
            },
        ],
    )
}

fn icon_minus(size: f32, color: Color) -> SvgIcon {
    stroke_icon(size, color, 2.0, &["M5 12h14"])
}

fn icon_fit_view(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        color,
        1.8,
        &[
            "M4 9V4h5",
            "M20 9V4h-5",
            "M4 15v5h5",
            "M20 15v5h-5",
        ],
    )
}

fn icon_undo(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        color,
        1.8,
        &[
            "M9 14L4 9l5-5",
            "M4 9h10.5a5.5 5.5 0 0 1 0 11H11",
        ],
    )
}

fn icon_redo(size: f32, color: Color) -> SvgIcon {
    stroke_icon(
        size,
        color,
        1.8,
        &[
            "M15 14l5-5-5-5",
            "M20 9H9.5a5.5 5.5 0 0 0 0 11H13",
        ],
    )
}

// ── Geometry & Painting Helpers ────────────────────────────────────────────────────

fn mix_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn kind_badge_label(kind: &str) -> &'static str {
    match kind {
        "core" => "核心层",
        "target" => "终端适配",
        "backend" => "服务层",
        "sticky" => "便利贴",
        "text" => "文本批注",
        "shape" => "流程图形",
        _ => "节点",
    }
}

fn measure_sans(painter: &mut dyn Painter, text: &str, font_size: f32, weight: u16) -> f32 {
    painter.measure_text_family_styled(text, font_size, "sans-serif", weight, false)
}

fn truncate_to_width(
    painter: &mut dyn Painter,
    text: &str,
    font_size: f32,
    weight: u16,
    max_width: f32,
) -> String {
    if max_width <= 8.0 {
        return String::new();
    }
    if measure_sans(painter, text, font_size, weight) <= max_width {
        return text.to_string();
    }
    let ellipsis = "...";
    let ell_w = measure_sans(painter, ellipsis, font_size, weight);
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if measure_sans(painter, &out, font_size, weight) + ell_w > max_width {
            out.pop();
            break;
        }
    }
    out.push_str(ellipsis);
    out
}

fn draw_cubic_bezier(
    painter: &mut dyn Painter,
    p0: Point2D,
    p1: Point2D,
    p2: Point2D,
    p3: Point2D,
    color: Color,
    width: f32,
) {
    const STEPS: usize = 18;
    let mut prev = p0;
    for i in 1..=STEPS {
        let t = i as f32 / STEPS as f32;
        let u = 1.0 - t;
        let x = u * u * u * p0.x
            + 3.0 * u * u * t * p1.x
            + 3.0 * u * t * t * p2.x
            + t * t * t * p3.x;
        let y = u * u * u * p0.y
            + 3.0 * u * u * t * p1.y
            + 3.0 * u * t * t * p2.y
            + t * t * t * p3.y;
        let curr = Point2D::new(x, y);
        painter.stroke_line(prev, curr, color, width);
        prev = curr;
    }
}

fn draw_arrowhead(
    painter: &mut dyn Painter,
    from: Point2D,
    tip: Point2D,
    size: f32,
    color: Color,
) {
    let dx = tip.x - from.x;
    let dy = tip.y - from.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.001 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let px = -uy;
    let py = ux;
    let base = Point2D::new(tip.x - ux * size, tip.y - uy * size);
    let half_w = size * 0.52;
    let left = Point2D::new(base.x + px * half_w, base.y + py * half_w);
    let right = Point2D::new(base.x - px * half_w, base.y - py * half_w);
    painter.fill_polygon(&[tip, left, right], color);
}

fn paint_dot_grid(
    painter: &mut dyn Painter,
    rect: Rect,
    cam: &CanvasSurfaceState,
    dot_color: Color,
) {
    let mut step = 24.0 * cam.zoom;
    while step < 12.0 {
        step *= 2.0;
    }
    while step > 72.0 {
        step *= 0.5;
    }

    let ox = cam.pan.x.rem_euclid(step);
    let oy = cam.pan.y.rem_euclid(step);
    let radius = (1.15 * cam.zoom.sqrt()).clamp(0.85, 2.2);

    let mut centers = Vec::new();
    let mut gx = rect.origin.x + ox;
    while gx < rect.origin.x + rect.size.x {
        let mut gy = rect.origin.y + oy;
        while gy < rect.origin.y + rect.size.y {
            centers.push(Point2D::new(gx, gy));
            gy += step;
        }
        gx += step;
    }
    painter.fill_dots(&centers, radius, dot_color);
}

struct PaintPalette {
    is_dark: bool,
    card_bg: Color,
    card_border: Color,
    frame_bg: Color,
    frame_border: Color,
    edge_stroke: Color,
    label_pill_bg: Color,
    label_pill_border: Color,
    text_primary: Color,
    text_secondary: Color,
    text_muted: Color,
    shadow_color: Color,
    accent: Color,
}

struct RoutedEdge {
    screen_pts: Vec<Point2D>,
    label_screen: Point2D,
    label: String,
    tight_gap: bool,
}

fn route_orthogonal_edge(
    rect: Rect,
    cam: &CanvasSurfaceState,
    world_offset: Point2D,
    a: &BoardNode,
    b: &BoardNode,
    edge: &BoardEdge,
) -> RoutedEdge {
    let to_screen = |wx: f32, wy: f32| {
        cam.world_to_screen(Point2D::new(wx + world_offset.x, wy + world_offset.y)) + rect.origin
    };

    let acx = a.x + a.w * 0.5;
    let acy = a.y + a.h * 0.5;
    let bcx = b.x + b.w * 0.5;
    let bcy = b.y + b.h * 0.5;

    let (pts_world, label_world, tight_gap): (Vec<Point2D>, Point2D, bool) =
        if b.x >= a.x + a.w - 8.0 {
            let p0 = Point2D::new(a.x + a.w, acy);
            let p3 = Point2D::new(b.x, bcy);
            let mid_x = (p0.x + p3.x) * 0.5;
            let pts = if (p0.y - p3.y).abs() < 4.0 {
                vec![p0, p3]
            } else {
                vec![
                    p0,
                    Point2D::new(mid_x, p0.y),
                    Point2D::new(mid_x, p3.y),
                    p3,
                ]
            };
            let label = Point2D::new(mid_x, (p0.y + p3.y) * 0.5);
            (pts, label, (b.x - (a.x + a.w)) < 96.0)
        } else if a.x >= b.x + b.w - 8.0 {
            let p0 = Point2D::new(a.x, acy);
            let p3 = Point2D::new(b.x + b.w, bcy);
            let mid_x = (p0.x + p3.x) * 0.5;
            let pts = if (p0.y - p3.y).abs() < 4.0 {
                vec![p0, p3]
            } else {
                vec![
                    p0,
                    Point2D::new(mid_x, p0.y),
                    Point2D::new(mid_x, p3.y),
                    p3,
                ]
            };
            let label = Point2D::new(mid_x, (p0.y + p3.y) * 0.5);
            (pts, label, (a.x - (b.x + b.w)) < 96.0)
        } else if b.y >= a.y + a.h - 8.0 {
            let p0 = Point2D::new(acx, a.y + a.h);
            let p3 = Point2D::new(bcx, b.y);
            let mid_y = (p0.y + p3.y) * 0.5;
            let pts = if (p0.x - p3.x).abs() < 4.0 {
                vec![p0, p3]
            } else {
                vec![
                    p0,
                    Point2D::new(p0.x, mid_y),
                    Point2D::new(p3.x, mid_y),
                    p3,
                ]
            };
            let label = Point2D::new((p0.x + p3.x) * 0.5, mid_y);
            (pts, label, false)
        } else {
            let p0 = Point2D::new(acx, a.y);
            let p3 = Point2D::new(bcx, b.y + b.h);
            let mid_y = (p0.y + p3.y) * 0.5;
            let pts = if (p0.x - p3.x).abs() < 4.0 {
                vec![p0, p3]
            } else {
                vec![
                    p0,
                    Point2D::new(p0.x, mid_y),
                    Point2D::new(p3.x, mid_y),
                    p3,
                ]
            };
            let label = Point2D::new((p0.x + p3.x) * 0.5, mid_y);
            (pts, label, false)
        };

    RoutedEdge {
        screen_pts: pts_world.iter().map(|p| to_screen(p.x, p.y)).collect(),
        label_screen: to_screen(label_world.x, label_world.y),
        label: edge.label.clone(),
        tight_gap,
    }
}

fn paint_routed_edge_stroke(
    painter: &mut dyn Painter,
    cam: &CanvasSurfaceState,
    routed: &RoutedEdge,
    pal: &PaintPalette,
) {
    let stroke_w = (1.75 * cam.zoom).clamp(1.1, 3.0);
    for seg in routed.screen_pts.windows(2) {
        painter.stroke_line(seg[0], seg[1], pal.edge_stroke, stroke_w);
    }
    if routed.screen_pts.len() >= 2 {
        let prev = routed.screen_pts[routed.screen_pts.len() - 2];
        let tip = routed.screen_pts[routed.screen_pts.len() - 1];
        let arrow_sz = (8.0 * cam.zoom).clamp(5.0, 12.0);
        draw_arrowhead(painter, prev, tip, arrow_sz, pal.edge_stroke);
    }
}

fn paint_routed_edge_label(
    painter: &mut dyn Painter,
    cam: &CanvasSurfaceState,
    routed: &RoutedEdge,
    pal: &PaintPalette,
) {
    if routed.label.trim().is_empty() || cam.zoom < 0.45 {
        return;
    }
    let base_sz = if routed.tight_gap { 9.5 } else { 10.5 };
    let font_sz = (base_sz * cam.zoom).clamp(8.0, 14.0);
    let tw = measure_sans(painter, &routed.label, font_sz, 500);
    let pad_x = (if routed.tight_gap { 4.5 } else { 6.0 } * cam.zoom).clamp(3.5, 9.0);
    let pill_w = tw + pad_x * 2.0;
    let pill_h = (17.0 * cam.zoom).clamp(13.0, 23.0);
    let pill_rect = Rect::xywh(
        routed.label_screen.x - pill_w * 0.5,
        routed.label_screen.y - pill_h * 0.5,
        pill_w,
        pill_h,
    );
    let pill_r = (4.0 * cam.zoom).clamp(3.0, 6.0);
    painter.fill_round_rect(pill_rect, pill_r, pal.label_pill_bg);
    painter.stroke_round_rect(pill_rect, pill_r, pal.label_pill_border, 1.0);
    let lbl = TextLayout::single_run(
        &routed.label,
        "sans-serif",
        font_sz,
        pal.text_secondary.to_jian(),
        Point2D::ZERO,
    )
    .with_font_weight(500);
    painter.draw_text(
        &lbl,
        Point2D::new(
            pill_rect.origin.x + pad_x,
            pill_rect.origin.y + (pill_h - font_sz) * 0.5 - 1.0,
        ),
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_selection_and_connect_chrome(
    painter: &mut dyn Painter,
    nrect: Rect,
    radius: f32,
    cam: &CanvasSurfaceState,
    is_selected: bool,
    is_hovered: bool,
    is_connect_from: bool,
    active_corner: Option<u8>,
    pal: &PaintPalette,
) {
    let sel_blue = Color::rgb_u8(20, 86, 240); // #1456F0

    if is_hovered && !is_selected && !is_connect_from {
        let hpad = (1.5 * cam.zoom).clamp(1.0, 3.0);
        let hrect = Rect::xywh(
            nrect.origin.x - hpad,
            nrect.origin.y - hpad,
            nrect.size.x + hpad * 2.0,
            nrect.size.y + hpad * 2.0,
        );
        painter.stroke_round_rect(
            hrect,
            radius + hpad * 0.5,
            Color::rgba_u8(20, 86, 240, 0.48),
            1.5,
        );
    }

    if is_connect_from {
        let glow_pad = (5.0 * cam.zoom).clamp(3.0, 8.0);
        let glow_rect = Rect::xywh(
            nrect.origin.x - glow_pad,
            nrect.origin.y - glow_pad,
            nrect.size.x + glow_pad * 2.0,
            nrect.size.y + glow_pad * 2.0,
        );
        let connect_col = Color::rgb_u8(255, 136, 0); // #FF8800
        painter.stroke_round_rect(glow_rect, radius + glow_pad * 0.6, connect_col, 2.25);
    }

    if is_selected {
        let pad = (2.5 * cam.zoom).clamp(1.5, 4.0);
        let srect = Rect::xywh(
            nrect.origin.x - pad,
            nrect.origin.y - pad,
            nrect.size.x + pad * 2.0,
            nrect.size.y + pad * 2.0,
        );
        painter.stroke_round_rect(srect, radius + 2.0, sel_blue, 2.0);

        // 4 crisp corner resize handles around the selected node
        let base_hs = (8.0 * cam.zoom).clamp(6.0, 11.0);
        let corners = [
            Point2D::new(srect.origin.x, srect.origin.y),
            Point2D::new(srect.origin.x + srect.size.x, srect.origin.y),
            Point2D::new(srect.origin.x, srect.origin.y + srect.size.y),
            Point2D::new(
                srect.origin.x + srect.size.x,
                srect.origin.y + srect.size.y,
            ),
        ];
        for (idx, pt) in corners.into_iter().enumerate() {
            let is_active = active_corner == Some(idx as u8);
            if is_active {
                let halo_s = (base_hs + 8.0).clamp(14.0, 20.0);
                let halo_half = halo_s * 0.5;
                painter.fill_round_rect(
                    Rect::xywh(pt.x - halo_half, pt.y - halo_half, halo_s, halo_s),
                    4.0,
                    Color::rgba_u8(20, 86, 240, 0.22),
                );
                let active_hs = (base_hs + 3.0).clamp(10.0, 14.0);
                let active_half = active_hs * 0.5;
                let hrect = Rect::xywh(
                    pt.x - active_half,
                    pt.y - active_half,
                    active_hs,
                    active_hs,
                );
                painter.fill_round_rect(hrect, 2.5, sel_blue);
                painter.stroke_round_rect(hrect, 2.5, Color::WHITE, 1.8);
            } else {
                let half = base_hs * 0.5;
                let hrect = Rect::xywh(pt.x - half, pt.y - half, base_hs, base_hs);
                painter.fill_round_rect(hrect, 2.0, pal.card_bg);
                painter.stroke_round_rect(hrect, 2.0, sel_blue, 1.6);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_inline_caret(
    painter: &mut dyn Painter,
    raw_label: &str,
    rendered_label: &str,
    caret_byte: usize,
    text_origin: Point2D,
    font_size: f32,
    weight: u16,
    max_x: f32,
    caret_color: Color,
) {
    if !jian_ui::caret_blink_visible() {
        return;
    }
    let idx = clamp_char_boundary(raw_label, caret_byte);
    let prefix = if idx <= rendered_label.len() && rendered_label.is_char_boundary(idx) {
        &rendered_label[..idx]
    } else {
        rendered_label
    };
    let prefix_w = measure_sans(painter, prefix, font_size, weight);
    let caret_w = (font_size * 0.14).clamp(1.8, 2.5);
    let caret_h = (font_size * 1.15).round().max(12.0);
    let caret_y = text_origin.y + (font_size * 0.04);
    let cx = (text_origin.x + prefix_w + 0.5).min(max_x);
    painter.fill_round_rect(
        Rect::xywh(cx, caret_y, caret_w, caret_h),
        caret_w * 0.45,
        caret_color,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_board_node(
    painter: &mut dyn Painter,
    rect: Rect,
    cam: &CanvasSurfaceState,
    world_offset: Point2D,
    node: &BoardNode,
    is_selected: bool,
    is_hovered: bool,
    is_connect_from: bool,
    active_corner: Option<u8>,
    caret_byte: usize,
    pal: &PaintPalette,
) {
    let top_left =
        cam.world_to_screen(Point2D::new(node.x + world_offset.x, node.y + world_offset.y))
            + rect.origin;
    let w = node.w * cam.zoom;
    let h = node.h * cam.zoom;
    let nrect = Rect::xywh(top_left.x, top_left.y, w, h);
    let radius = (8.0 * cam.zoom).clamp(4.0, 14.0);
    let accent = hex_color(&node.color_hex, pal.accent);
    let sel_blue = Color::rgb_u8(20, 86, 240);

    // Soft drop shadow (skip for plain text annotation unless selected)
    if node.kind != "text" || is_selected {
        let shadow_rect = Rect::xywh(
            nrect.origin.x,
            nrect.origin.y + (3.0 * cam.zoom).clamp(1.5, 6.0),
            w,
            h,
        );
        painter.fill_drop_shadow(
            shadow_rect,
            radius,
            (10.0 * cam.zoom).clamp(4.0, 18.0),
            pal.shadow_color,
        );
    }

    if node.kind == "sticky" {
        let sticky_fill = if pal.is_dark {
            mix_color(accent, Color::rgb_u8(38, 35, 24), 0.72)
        } else {
            Color::rgb_u8(255, 243, 176) // #FFF3B0 warm sticky yellow
        };
        let sticky_border = if pal.is_dark {
            Color::rgb_u8(158, 132, 54)
        } else {
            Color::rgb_u8(230, 201, 99) // #E6C963
        };
        let fold_fill = if pal.is_dark {
            Color::rgb_u8(116, 98, 42)
        } else {
            Color::rgb_u8(240, 220, 122) // #F0DC7A
        };
        let sticky_fg = if pal.is_dark {
            Color::rgb_u8(245, 238, 210)
        } else {
            Color::rgb_u8(31, 35, 41)
        };

        painter.fill_round_rect(nrect, radius, sticky_fill);
        painter.stroke_round_rect(nrect, radius, sticky_border, 1.0);

        let fold = (14.0 * cam.zoom).clamp(8.0, 20.0);
        let br_x = nrect.origin.x + w;
        let br_y = nrect.origin.y + h;
        painter.fill_polygon(
            &[
                Point2D::new(br_x - fold, br_y),
                Point2D::new(br_x - fold, br_y - fold),
                Point2D::new(br_x, br_y - fold),
            ],
            fold_fill,
        );

        let title_sz = (12.5 * cam.zoom).clamp(9.5, 18.0);
        let pad_x = (12.0 * cam.zoom).clamp(7.0, 18.0);
        let label = truncate_to_width(painter, &node.label, title_sz, 600, w - pad_x * 2.0);
        let text_origin = Point2D::new(
            nrect.origin.x + pad_x,
            nrect.origin.y + (14.0 * cam.zoom).clamp(8.0, 20.0),
        );
        let tl = TextLayout::single_run(
            &label,
            "sans-serif",
            title_sz,
            sticky_fg.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(600);
        painter.draw_text(&tl, text_origin);
        if is_selected {
            paint_inline_caret(
                painter,
                &node.label,
                &label,
                caret_byte,
                text_origin,
                title_sz,
                600,
                nrect.origin.x + w - pad_x,
                sel_blue,
            );
        }
    } else if node.kind == "text" {
        let text_bg = if pal.is_dark {
            Color::rgba_u8(35, 38, 42, 0.82)
        } else {
            Color::rgba_u8(255, 255, 255, 0.88)
        };
        painter.fill_round_rect(nrect, radius, text_bg);
        painter.stroke_round_rect(nrect, radius, pal.card_border, 1.0);

        let pad_x = (10.0 * cam.zoom).clamp(6.0, 16.0);
        let title_sz = (13.0 * cam.zoom).clamp(9.5, 19.0);
        let label = truncate_to_width(painter, &node.label, title_sz, 500, w - pad_x * 2.0);
        let text_origin = Point2D::new(
            nrect.origin.x + pad_x,
            nrect.origin.y + (h - title_sz) * 0.5 - 1.0,
        );
        let tl = TextLayout::single_run(
            &label,
            "sans-serif",
            title_sz,
            pal.text_primary.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(500);
        painter.draw_text(&tl, text_origin);
        if is_selected {
            paint_inline_caret(
                painter,
                &node.label,
                &label,
                caret_byte,
                text_origin,
                title_sz,
                500,
                nrect.origin.x + w - pad_x,
                sel_blue,
            );
        }
    } else {
        // Rich architectural card with colored top accent bar
        painter.fill_round_rect(nrect, radius, pal.card_bg);
        let border_col = if node.kind == "core" {
            mix_color(accent, pal.card_border, 0.45)
        } else {
            pal.card_border
        };
        painter.stroke_round_rect(nrect, radius, border_col, 1.0);

        let bar_h = (4.0 * cam.zoom).clamp(2.5, 6.0);
        painter.fill_round_rect_per_corner(
            Rect::xywh(nrect.origin.x, nrect.origin.y, w, bar_h),
            [radius, radius, 0.0, 0.0],
            accent,
        );

        let pad_x = (12.0 * cam.zoom).clamp(7.0, 18.0);
        let title_sz = (13.0 * cam.zoom).clamp(9.5, 19.0);
        let title = truncate_to_width(painter, &node.label, title_sz, 600, w - pad_x * 2.0);
        let title_y = if h >= 52.0 * cam.zoom {
            nrect.origin.y + bar_h + (10.0 * cam.zoom).clamp(6.0, 16.0)
        } else {
            nrect.origin.y + (h - title_sz) * 0.5
        };
        let text_origin = Point2D::new(nrect.origin.x + pad_x, title_y);

        let tl = TextLayout::single_run(
            &title,
            "sans-serif",
            title_sz,
            pal.text_primary.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(600);
        painter.draw_text(&tl, text_origin);

        if is_selected {
            paint_inline_caret(
                painter,
                &node.label,
                &title,
                caret_byte,
                text_origin,
                title_sz,
                600,
                nrect.origin.x + w - pad_x,
                sel_blue,
            );
        }

        // Compact kind indicator below title when card has vertical room
        if h >= 50.0 * cam.zoom && cam.zoom >= 0.55 {
            let sub_sz = (10.0 * cam.zoom).clamp(8.0, 13.0);
            let badge_y = title_y + title_sz + (6.0 * cam.zoom).clamp(3.0, 9.0);
            if badge_y + sub_sz + 4.0 < nrect.origin.y + h {
                let dot_r = (3.0 * cam.zoom).clamp(2.0, 4.5);
                painter.fill_oval(
                    Rect::xywh(
                        nrect.origin.x + pad_x,
                        badge_y + (sub_sz - dot_r * 2.0) * 0.5 + 1.0,
                        dot_r * 2.0,
                        dot_r * 2.0,
                    ),
                    accent,
                );
                let kind_txt = kind_badge_label(&node.kind);
                let kl = TextLayout::single_run(
                    kind_txt,
                    "sans-serif",
                    sub_sz,
                    pal.text_muted.to_jian(),
                    Point2D::ZERO,
                )
                .with_font_weight(500);
                painter.draw_text(
                    &kl,
                    Point2D::new(
                        nrect.origin.x + pad_x + dot_r * 2.0 + 5.0 * cam.zoom,
                        badge_y,
                    ),
                );
            }
        }
    }

    // Subtle cardinal anchor handles when not overridden by selection corner handles
    if cam.zoom >= 0.55 && !is_selected {
        let hr = (2.8 * cam.zoom).clamp(2.0, 4.0);
        let handle_fill = pal.card_bg;
        let handle_stroke = mix_color(accent, pal.card_border, 0.3);
        let anchors = [
            Point2D::new(nrect.origin.x + w * 0.5, nrect.origin.y),
            Point2D::new(nrect.origin.x + w, nrect.origin.y + h * 0.5),
            Point2D::new(nrect.origin.x + w * 0.5, nrect.origin.y + h),
            Point2D::new(nrect.origin.x, nrect.origin.y + h * 0.5),
        ];
        for pt in anchors {
            let hrect = Rect::xywh(pt.x - hr, pt.y - hr, hr * 2.0, hr * 2.0);
            painter.fill_oval(hrect, handle_fill);
            painter.stroke_oval(hrect, handle_stroke, 1.15);
        }
    }

    paint_selection_and_connect_chrome(
        painter,
        nrect,
        radius,
        cam,
        is_selected,
        is_hovered,
        is_connect_from,
        active_corner,
        pal,
    );
}

// ── Live Interactive Mindmap Renderer (for view.board_mode_mindmap == true) ────────

#[allow(clippy::too_many_arguments)]
fn paint_live_mindmap_edge(
    painter: &mut dyn Painter,
    rect: Rect,
    cam: &CanvasSurfaceState,
    world_offset: Point2D,
    a: &BoardNode,
    b: &BoardNode,
    edge: &BoardEdge,
    pal: &PaintPalette,
) {
    let to_screen = |wx: f32, wy: f32| {
        cam.world_to_screen(Point2D::new(wx + world_offset.x, wy + world_offset.y)) + rect.origin
    };

    let branch_color = hex_color(&b.color_hex, pal.accent);
    let width = (2.25 * cam.zoom).clamp(1.3, 3.6);

    let (p0, p1, p2, p3, label_pt) = if b.x >= a.x + a.w - 16.0 {
        let s = to_screen(a.x + a.w, a.y + a.h * 0.5);
        let e = to_screen(b.x, b.y + b.h * 0.5);
        let dx = ((e.x - s.x).abs() * 0.48).max(28.0 * cam.zoom);
        let c1 = Point2D::new(s.x + dx, s.y);
        let c2 = Point2D::new(e.x - dx, e.y);
        (s, c1, c2, e, Point2D::new((s.x + e.x) * 0.5, (s.y + e.y) * 0.5))
    } else if a.x >= b.x + b.w - 16.0 {
        let s = to_screen(a.x, a.y + a.h * 0.5);
        let e = to_screen(b.x + b.w, b.y + b.h * 0.5);
        let dx = ((s.x - e.x).abs() * 0.48).max(28.0 * cam.zoom);
        let c1 = Point2D::new(s.x - dx, s.y);
        let c2 = Point2D::new(e.x + dx, e.y);
        (s, c1, c2, e, Point2D::new((s.x + e.x) * 0.5, (s.y + e.y) * 0.5))
    } else if b.y >= a.y + a.h - 12.0 {
        let s = to_screen(a.x + a.w * 0.5, a.y + a.h);
        let e = to_screen(b.x + b.w * 0.5, b.y);
        let dy = ((e.y - s.y).abs() * 0.48).max(22.0 * cam.zoom);
        let c1 = Point2D::new(s.x, s.y + dy);
        let c2 = Point2D::new(e.x, e.y - dy);
        (s, c1, c2, e, Point2D::new((s.x + e.x) * 0.5, (s.y + e.y) * 0.5))
    } else {
        let s = to_screen(a.x + a.w * 0.5, a.y);
        let e = to_screen(b.x + b.w * 0.5, b.y + b.h);
        let dy = ((s.y - e.y).abs() * 0.48).max(22.0 * cam.zoom);
        let c1 = Point2D::new(s.x, s.y - dy);
        let c2 = Point2D::new(e.x, e.y + dy);
        (s, c1, c2, e, Point2D::new((s.x + e.x) * 0.5, (s.y + e.y) * 0.5))
    };

    draw_cubic_bezier(painter, p0, p1, p2, p3, branch_color, width);

    // Subtle colored attachment dot on target pill
    let dot_r = (3.2 * cam.zoom).clamp(2.0, 4.8);
    painter.fill_oval(
        Rect::xywh(p3.x - dot_r, p3.y - dot_r, dot_r * 2.0, dot_r * 2.0),
        branch_color,
    );

    if !edge.label.trim().is_empty() && cam.zoom >= 0.5 {
        let font_sz = (9.5 * cam.zoom).clamp(8.0, 13.0);
        let tw = measure_sans(painter, &edge.label, font_sz, 500);
        let pad_x = (5.0 * cam.zoom).clamp(3.5, 8.0);
        let pill_w = tw + pad_x * 2.0;
        let pill_h = (16.0 * cam.zoom).clamp(13.0, 22.0);
        let pill_rect = Rect::xywh(
            label_pt.x - pill_w * 0.5,
            label_pt.y - pill_h * 0.5,
            pill_w,
            pill_h,
        );
        let pill_r = (8.0 * cam.zoom).clamp(5.0, 11.0);
        painter.fill_round_rect(pill_rect, pill_r, pal.label_pill_bg);
        painter.stroke_round_rect(
            pill_rect,
            pill_r,
            mix_color(branch_color, pal.label_pill_border, 0.55),
            1.0,
        );
        let lbl = TextLayout::single_run(
            &edge.label,
            "sans-serif",
            font_sz,
            pal.text_secondary.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(500);
        painter.draw_text(
            &lbl,
            Point2D::new(
                pill_rect.origin.x + pad_x,
                pill_rect.origin.y + (pill_h - font_sz) * 0.5 - 1.0,
            ),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_live_mindmap_node(
    painter: &mut dyn Painter,
    rect: Rect,
    cam: &CanvasSurfaceState,
    world_offset: Point2D,
    node: &BoardNode,
    is_root: bool,
    is_selected: bool,
    is_hovered: bool,
    is_connect_from: bool,
    active_corner: Option<u8>,
    caret_byte: usize,
    pal: &PaintPalette,
) {
    let top_left =
        cam.world_to_screen(Point2D::new(node.x + world_offset.x, node.y + world_offset.y))
            + rect.origin;
    let w = node.w * cam.zoom;
    let h = node.h * cam.zoom;
    let nrect = Rect::xywh(top_left.x, top_left.y, w, h);
    let accent = hex_color(&node.color_hex, pal.accent);
    let radius = if is_root {
        (12.0 * cam.zoom).clamp(6.0, 18.0)
    } else {
        (10.0 * cam.zoom).clamp(5.0, 15.0)
    };

    painter.fill_drop_shadow(
        Rect::xywh(
            nrect.origin.x,
            nrect.origin.y + (2.5 * cam.zoom).clamp(1.5, 5.0),
            w,
            h,
        ),
        radius,
        (9.0 * cam.zoom).clamp(4.0, 16.0),
        pal.shadow_color,
    );

    if is_root {
        painter.fill_round_rect(nrect, radius, accent);
        let pad_x = (14.0 * cam.zoom).clamp(8.0, 20.0);
        let fs = (14.0 * cam.zoom).clamp(10.0, 20.0);
        let title = truncate_to_width(painter, &node.label, fs, 700, w - pad_x * 2.0);
        let tw = measure_sans(painter, &title, fs, 700);
        let text_origin = Point2D::new(
            nrect.origin.x + (w - tw).max(pad_x) * 0.5,
            nrect.origin.y + (h - fs) * 0.5 - 1.0,
        );
        let tl = TextLayout::single_run(
            &title,
            "sans-serif",
            fs,
            Color::WHITE.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(700);
        painter.draw_text(&tl, text_origin);
        if is_selected {
            paint_inline_caret(
                painter,
                &node.label,
                &title,
                caret_byte,
                text_origin,
                fs,
                700,
                nrect.origin.x + w - pad_x,
                Color::WHITE,
            );
        }
    } else {
        let pill_bg = if pal.is_dark {
            mix_color(accent, Color::rgb_u8(28, 31, 36), 0.78)
        } else {
            mix_color(accent, Color::WHITE, 0.89)
        };
        let pill_border = mix_color(accent, pal.card_border, 0.32);
        painter.fill_round_rect(nrect, radius, pill_bg);
        painter.stroke_round_rect(nrect, radius, pill_border, 1.4);

        let pad_x = (12.0 * cam.zoom).clamp(7.0, 18.0);
        let dot_d = (8.0 * cam.zoom).clamp(5.0, 10.0);
        painter.fill_oval(
            Rect::xywh(
                nrect.origin.x + pad_x,
                nrect.origin.y + (h - dot_d) * 0.5,
                dot_d,
                dot_d,
            ),
            accent,
        );

        let text_x = nrect.origin.x + pad_x + dot_d + 8.0 * cam.zoom;
        let fs = (13.0 * cam.zoom).clamp(9.5, 19.0);
        let title = truncate_to_width(
            painter,
            &node.label,
            fs,
            600,
            nrect.origin.x + w - text_x - pad_x * 0.75,
        );
        let text_origin = Point2D::new(text_x, nrect.origin.y + (h - fs) * 0.5 - 1.0);
        let tl = TextLayout::single_run(
            &title,
            "sans-serif",
            fs,
            pal.text_primary.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(600);
        painter.draw_text(&tl, text_origin);
        if is_selected {
            paint_inline_caret(
                painter,
                &node.label,
                &title,
                caret_byte,
                text_origin,
                fs,
                600,
                nrect.origin.x + w - pad_x * 0.5,
                Color::rgb_u8(20, 86, 240),
            );
        }
    }

    paint_selection_and_connect_chrome(
        painter,
        nrect,
        radius,
        cam,
        is_selected,
        is_hovered,
        is_connect_from,
        active_corner,
        pal,
    );
}

// ── Companion Mindmap Preview Tree (shown below flowchart in Board mode) ───────────

struct MindBranch {
    title: String,
    accent: Color,
    children: Vec<String>,
}

fn build_mindmap_branches(board: &WhiteboardDoc) -> Vec<MindBranch> {
    let palette = [
        Color::rgb_u8(20, 86, 240),  // #1456F0 OpenLark Blue
        Color::rgb_u8(0, 180, 42),   // #00B42A Green
        Color::rgb_u8(124, 58, 237), // #7C3AED Purple
        Color::rgb_u8(255, 136, 0),  // #FF8800 Amber
        Color::rgb_u8(245, 74, 69),  // #F54A45 Red
    ];

    if board.nodes.is_empty() {
        return vec![
            MindBranch {
                title: "核心目标".to_string(),
                accent: palette[0],
                children: vec!["多端一致性".to_string(), "极速渲染".to_string()],
            },
            MindBranch {
                title: "关键模块".to_string(),
                accent: palette[1],
                children: vec!["协同文档".to_string(), "画板与导图".to_string()],
            },
            MindBranch {
                title: "交付里程碑".to_string(),
                accent: palette[2],
                children: vec!["内测验证".to_string(), "正式发布".to_string()],
            },
        ];
    }

    let mut branches = Vec::new();
    for (idx, node) in board.nodes.iter().take(5).enumerate() {
        let accent = hex_color(&node.color_hex, palette[idx % palette.len()]);
        let mut kids: Vec<String> = board
            .edges
            .iter()
            .filter(|e| e.from == node.id)
            .map(|e| {
                let target_lbl = board
                    .nodes
                    .iter()
                    .find(|n| n.id == e.to)
                    .map(|n| n.label.as_str())
                    .unwrap_or(e.to.as_str());
                if e.label.trim().is_empty() {
                    target_lbl.to_string()
                } else {
                    format!("{} ({})", e.label, target_lbl)
                }
            })
            .take(3)
            .collect();

        if kids.is_empty() {
            kids = match node.kind.as_str() {
                "target" => vec!["GPU 渲染管线".to_string(), "原生事件适配".to_string()],
                "backend" => vec!["实时协同同步".to_string(), "持久化存储".to_string()],
                "sticky" => vec!["待跟进事项".to_string()],
                _ => vec![kind_badge_label(&node.kind).to_string()],
            };
        }
        branches.push(MindBranch {
            title: node.label.clone(),
            accent,
            children: kids,
        });
    }
    branches
}

fn paint_companion_mindmap_preview(
    painter: &mut dyn Painter,
    rect: Rect,
    cam: &CanvasSurfaceState,
    origin_world: Point2D,
    root_title: &str,
    branches: &[MindBranch],
    pal: &PaintPalette,
) {
    let to_screen = |wx: f32, wy: f32| {
        cam.world_to_screen(Point2D::new(origin_world.x + wx, origin_world.y + wy)) + rect.origin
    };

    let shown_branches = if branches.len() > 3 {
        &branches[..3]
    } else {
        branches
    };

    let branch_gap = 14.0_f32;
    let leaf_h = 24.0_f32;
    let leaf_gap = 6.0_f32;
    let primary_h = 32.0_f32;
    let root_w = 172.0_f32;
    let root_h = 42.0_f32;
    let col1_x = root_w + 66.0;
    let primary_w = 174.0_f32;
    let col2_x = col1_x + primary_w + 54.0;
    let leaf_w = 172.0_f32;

    let mut branch_heights = Vec::with_capacity(shown_branches.len());
    let mut total_h = 0.0_f32;
    for (idx, b) in shown_branches.iter().enumerate() {
        let leaf_cnt = b.children.len().min(2);
        let leaves_total = if leaf_cnt == 0 {
            primary_h
        } else {
            (leaf_cnt as f32) * leaf_h + ((leaf_cnt - 1) as f32) * leaf_gap
        };
        let bh = leaves_total.max(primary_h);
        branch_heights.push((bh, leaf_cnt));
        total_h += bh;
        if idx > 0 {
            total_h += branch_gap;
        }
    }
    let total_h = total_h.max(root_h);

    let frame_pad_x = 24.0;
    let frame_pad_top = 38.0;
    let frame_pad_bot = 22.0;
    let frame_w = col2_x + leaf_w + frame_pad_x * 2.0;
    let frame_h = total_h + frame_pad_top + frame_pad_bot;
    let frame_tl = to_screen(-frame_pad_x, -frame_pad_top);
    let frame_rect = Rect::xywh(frame_tl.x, frame_tl.y, frame_w * cam.zoom, frame_h * cam.zoom);
    let frame_r = (12.0 * cam.zoom).clamp(6.0, 18.0);
    painter.fill_round_rect(frame_rect, frame_r, pal.frame_bg);
    painter.stroke_round_rect(frame_rect, frame_r, pal.frame_border, 1.0);

    if cam.zoom >= 0.45 {
        let fsz = (11.0 * cam.zoom).clamp(9.0, 14.0);
        let tl = TextLayout::single_run(
            "思维导图 · 主题分支预览（切换顶部「思维导图」进入可编辑树视图）",
            "sans-serif",
            fsz,
            pal.text_muted.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(600);
        painter.draw_text(
            &tl,
            Point2D::new(
                frame_rect.origin.x + (14.0 * cam.zoom).clamp(8.0, 20.0),
                frame_rect.origin.y + (11.0 * cam.zoom).clamp(6.0, 16.0),
            ),
        );
    }

    let root_y = (total_h - root_h) * 0.5;
    let root_anchor = to_screen(root_w, root_y + root_h * 0.5);

    let mut cursor_y = 0.0_f32;
    for (idx, branch) in shown_branches.iter().enumerate() {
        let (bh, leaf_cnt) = branch_heights[idx];
        let py = cursor_y + (bh - primary_h) * 0.5;
        let p_in = to_screen(col1_x, py + primary_h * 0.5);
        let p_out = to_screen(col1_x + primary_w, py + primary_h * 0.5);

        let ctrl_dx = (p_in.x - root_anchor.x) * 0.48;
        draw_cubic_bezier(
            painter,
            root_anchor,
            Point2D::new(root_anchor.x + ctrl_dx, root_anchor.y),
            Point2D::new(p_in.x - ctrl_dx, p_in.y),
            p_in,
            branch.accent,
            (2.2 * cam.zoom).clamp(1.3, 3.6),
        );

        let p_tl = to_screen(col1_x, py);
        let p_rect = Rect::xywh(p_tl.x, p_tl.y, primary_w * cam.zoom, primary_h * cam.zoom);
        let p_r = (8.0 * cam.zoom).clamp(4.0, 12.0);
        let p_bg = if pal.is_dark {
            mix_color(branch.accent, Color::rgb_u8(28, 31, 36), 0.80)
        } else {
            mix_color(branch.accent, Color::WHITE, 0.88)
        };
        let p_border = mix_color(branch.accent, pal.card_border, 0.35);

        painter.fill_drop_shadow(
            Rect::xywh(
                p_rect.origin.x,
                p_rect.origin.y + 2.0 * cam.zoom,
                p_rect.size.x,
                p_rect.size.y,
            ),
            p_r,
            (6.0 * cam.zoom).clamp(3.0, 12.0),
            pal.shadow_color,
        );
        painter.fill_round_rect(p_rect, p_r, p_bg);
        painter.stroke_round_rect(p_rect, p_r, p_border, 1.35);

        let dot_d = (7.0 * cam.zoom).clamp(4.0, 9.0);
        let pad_x = (10.0 * cam.zoom).clamp(6.0, 14.0);
        painter.fill_oval(
            Rect::xywh(
                p_rect.origin.x + pad_x,
                p_rect.origin.y + (p_rect.size.y - dot_d) * 0.5,
                dot_d,
                dot_d,
            ),
            branch.accent,
        );

        let p_fs = (12.0 * cam.zoom).clamp(9.0, 18.0);
        let p_text_x = p_rect.origin.x + pad_x + dot_d + 7.0 * cam.zoom;
        let p_label = truncate_to_width(
            painter,
            &branch.title,
            p_fs,
            600,
            p_rect.origin.x + p_rect.size.x - p_text_x - 8.0 * cam.zoom,
        );
        let p_tl_run = TextLayout::single_run(
            &p_label,
            "sans-serif",
            p_fs,
            pal.text_primary.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(600);
        painter.draw_text(
            &p_tl_run,
            Point2D::new(
                p_text_x,
                p_rect.origin.y + (p_rect.size.y - p_fs) * 0.5 - 1.0,
            ),
        );

        let leaves_total = if leaf_cnt == 0 {
            0.0
        } else {
            (leaf_cnt as f32) * leaf_h + ((leaf_cnt - 1) as f32) * leaf_gap
        };
        let mut ly = cursor_y + (bh - leaves_total) * 0.5;
        for child_label in branch.children.iter().take(leaf_cnt) {
            let l_in = to_screen(col2_x, ly + leaf_h * 0.5);
            let l_ctrl = (l_in.x - p_out.x) * 0.5;
            draw_cubic_bezier(
                painter,
                p_out,
                Point2D::new(p_out.x + l_ctrl, p_out.y),
                Point2D::new(l_in.x - l_ctrl, l_in.y),
                l_in,
                mix_color(branch.accent, pal.edge_stroke, 0.25),
                (1.6 * cam.zoom).clamp(1.0, 2.6),
            );

            let l_tl = to_screen(col2_x, ly);
            let l_rect = Rect::xywh(l_tl.x, l_tl.y, leaf_w * cam.zoom, leaf_h * cam.zoom);
            let l_r = (6.0 * cam.zoom).clamp(3.5, 10.0);
            painter.fill_round_rect(l_rect, l_r, pal.card_bg);
            painter.stroke_round_rect(l_rect, l_r, pal.card_border, 1.0);

            let l_fs = (11.0 * cam.zoom).clamp(8.5, 15.0);
            let l_pad = (10.0 * cam.zoom).clamp(6.0, 14.0);
            let l_txt = truncate_to_width(
                painter,
                child_label,
                l_fs,
                400,
                l_rect.size.x - l_pad * 2.0,
            );
            let l_run = TextLayout::single_run(
                &l_txt,
                "sans-serif",
                l_fs,
                pal.text_secondary.to_jian(),
                Point2D::ZERO,
            );
            painter.draw_text(
                &l_run,
                Point2D::new(
                    l_rect.origin.x + l_pad,
                    l_rect.origin.y + (l_rect.size.y - l_fs) * 0.5 - 1.0,
                ),
            );

            ly += leaf_h + leaf_gap;
        }

        cursor_y += bh + branch_gap;
    }

    let r_tl = to_screen(0.0, root_y);
    let r_rect = Rect::xywh(r_tl.x, r_tl.y, root_w * cam.zoom, root_h * cam.zoom);
    let r_rad = (10.0 * cam.zoom).clamp(5.0, 14.0);
    painter.fill_drop_shadow(
        Rect::xywh(
            r_rect.origin.x,
            r_rect.origin.y + 3.0 * cam.zoom,
            r_rect.size.x,
            r_rect.size.y,
        ),
        r_rad,
        (10.0 * cam.zoom).clamp(4.0, 18.0),
        pal.shadow_color,
    );
    painter.fill_round_rect(r_rect, r_rad, pal.accent);

    let r_fs = (13.0 * cam.zoom).clamp(10.0, 20.0);
    let r_pad = (14.0 * cam.zoom).clamp(8.0, 20.0);
    let r_txt = truncate_to_width(painter, root_title, r_fs, 700, r_rect.size.x - r_pad * 2.0);
    let r_tw = measure_sans(painter, &r_txt, r_fs, 700);
    let r_run = TextLayout::single_run(
        &r_txt,
        "sans-serif",
        r_fs,
        Color::WHITE.to_jian(),
        Point2D::ZERO,
    )
    .with_font_weight(700);
    painter.draw_text(
        &r_run,
        Point2D::new(
            r_rect.origin.x + (r_rect.size.x - r_tw).max(r_pad) * 0.5,
            r_rect.origin.y + (r_rect.size.y - r_fs) * 0.5 - 1.0,
        ),
    );
}

fn format_mermaid_source(board: &WhiteboardDoc, mindmap_mode: bool) -> String {
    if !mindmap_mode {
        let mut out = String::from("flowchart LR\n");
        for node in &board.nodes {
            let safe_label = node.label.replace('"', "'");
            out.push_str(&format!("  {}[\"{}\"]\n", node.id, safe_label));
        }
        if !board.edges.is_empty() {
            out.push('\n');
            for edge in &board.edges {
                if edge.label.trim().is_empty() {
                    out.push_str(&format!("  {} --> {}\n", edge.from, edge.to));
                } else {
                    out.push_str(&format!(
                        "  {} -->|{}| {}\n",
                        edge.from, edge.label, edge.to
                    ));
                }
            }
        }
        out
    } else {
        let mut out = String::from("mindmap\n");
        out.push_str(&format!("  root(({}))\n", board.title));
        for branch in build_mindmap_branches(board) {
            out.push_str(&format!("    {}\n", branch.title));
            for child in branch.children {
                out.push_str(&format!("      {}\n", child));
            }
        }
        out
    }
}

fn tool_hint_text(tool: &str, connect_from: Option<&str>) -> Option<&'static str> {
    match tool {
        "pan" => Some("抓手平移模式：拖动画布平移视角"),
        "sticky" => Some("便利贴工具：点击画布任意位置放置便利贴"),
        "rect" => Some("图形工具：点击画布任意位置放置流程节点"),
        "text" => Some("文本工具：点击画布任意位置插入文本批注"),
        "pen" => Some("自由画笔：在画布上拖动画出墨迹曲线"),
        "highlighter" => Some("荧光笔：在画布上拖动高亮重点区域"),
        "eraser" => Some("橡皮擦：点击或拖动擦除自由墨迹"),
        "connect" => {
            if connect_from.is_some() {
                Some("连线工具：请点击目标节点完成连线")
            } else {
                Some("连线工具：依次点击起点与目标节点创建连线")
            }
        }
        _ => None,
    }
}

// ── Public Whiteboard / Mindmap Entry Point ────────────────────────────────────────

pub fn render_whiteboard_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let board = view
        .snapshot
        .boards
        .iter()
        .find(|b| b.doc_id == view.active_board_doc_id)
        .or_else(|| view.snapshot.boards.first())
        .cloned();

    let Some(board) = board else {
        return v_flex()
            .id("whiteboard-empty")
            .size_full()
            .items_center()
            .justify_center()
            .bg(theme.canvas_bg)
            .child(
                text("暂无画板")
                    .size(14.0)
                    .color(theme.kit.text_secondary),
            );
    };

    let is_dark = matches!(
        view.theme_mode,
        ThemeMode::Dark | ThemeMode::HighContrastDark
    );
    let is_compact = profile.mode == LayoutMode::Compact;
    let mindmap_mode = view.board_mode_mindmap;
    let active_tool = view.board_active_tool.as_str();
    let selected_id = view.selected_board_node_id.clone();
    let connect_from_id = view.board_connect_from_id.clone();
    let edit_caret = view.board_edit_caret;
    let zoom_pct = (view.board_canvas.read(cx.app()).zoom * 100.0).round() as i32;

    let selected_node = selected_id
        .as_deref()
        .and_then(|sid| board.nodes.iter().find(|n| n.id == sid))
        .cloned();

    // Canvas & Floating Chrome Colors
    let canvas_bg = if is_dark {
        Color::rgb_u8(22, 24, 28) // #16181C
    } else {
        Color::rgb_u8(248, 249, 250) // #F8F9FA
    };
    let grid_dot = if is_dark {
        Color::rgb_u8(45, 50, 60) // #2D323C
    } else {
        Color::rgb_u8(216, 220, 227) // #D8DCE3
    };
    let float_bg = if is_dark {
        Color::rgb_u8(35, 38, 42) // #23262A
    } else {
        Color::WHITE
    };
    let float_border = if is_dark {
        Color::rgb_u8(60, 64, 67)
    } else {
        Color::rgb_u8(222, 224, 227) // #DEE0E3
    };
    let drawer_bg = if is_dark {
        Color::rgb_u8(26, 28, 31)
    } else {
        Color::WHITE
    };
    let code_bg = if is_dark {
        Color::rgb_u8(18, 20, 23)
    } else {
        Color::rgb_u8(245, 246, 247)
    };

    let pal = PaintPalette {
        is_dark,
        card_bg: if is_dark {
            Color::rgb_u8(35, 38, 42)
        } else {
            Color::WHITE
        },
        card_border: float_border,
        frame_bg: if is_dark {
            Color::rgba_u8(255, 255, 255, 0.025)
        } else {
            Color::rgba_u8(255, 255, 255, 0.58)
        },
        frame_border: if is_dark {
            Color::rgba_u8(255, 255, 255, 0.08)
        } else {
            Color::rgb_u8(226, 229, 235)
        },
        edge_stroke: if is_dark {
            Color::rgb_u8(126, 134, 148)
        } else {
            Color::rgb_u8(143, 149, 158) // #8F959E
        },
        label_pill_bg: if is_dark {
            Color::rgb_u8(31, 34, 39)
        } else {
            Color::WHITE
        },
        label_pill_border: if is_dark {
            Color::rgb_u8(62, 66, 74)
        } else {
            Color::rgb_u8(222, 224, 227)
        },
        text_primary: theme.kit.text_primary,
        text_secondary: theme.kit.text_secondary,
        text_muted: theme.kit.text_muted,
        shadow_color: if is_dark {
            Color::rgba_u8(0, 0, 0, 0.36)
        } else {
            Color::rgba_u8(31, 35, 41, 0.08)
        },
        accent: theme.kit.accent,
    };

    // ── 1. Edge-to-Edge Infinite Dot-Grid Canvas ───────────────────────────────────
    let board_for_paint = board.clone();
    let sel_for_paint = selected_id.clone();
    let conn_for_paint = connect_from_id.clone();
    let valid_hovered_handle = if active_tool == "select" {
        view.board_hovered_handle
            .as_ref()
            .filter(|(hid, _)| selected_id.as_deref() == Some(hid.as_str()))
            .cloned()
    } else {
        None
    };
    let valid_hovered_node = if matches!(active_tool, "select" | "connect") {
        view.board_hovered_node
            .as_ref()
            .filter(|nid| board.nodes.iter().any(|n| &n.id == *nid))
            .cloned()
    } else {
        None
    };
    let hovered_for_paint = valid_hovered_node.clone();
    let active_resize_corner = view
        .board_resizing_node
        .as_ref()
        .map(|r| (r.node_id.clone(), r.corner))
        .or_else(|| valid_hovered_handle.clone());
    let board_cursor = if let Some(ref drag) = view.board_resizing_node {
        match drag.corner {
            0 | 3 => CursorStyle::NwseResize,
            _ => CursorStyle::NeswResize,
        }
    } else if view.board_dragging_node.is_some() {
        CursorStyle::Grabbing
    } else if active_tool == "pan" {
        CursorStyle::Grab
    } else if matches!(
        active_tool,
        "sticky" | "rect" | "text" | "connect" | "pen" | "highlighter" | "eraser"
    ) {
        CursorStyle::Crosshair
    } else if let Some((_, corner)) = valid_hovered_handle {
        match corner {
            0 | 3 => CursorStyle::NwseResize,
            _ => CursorStyle::NeswResize,
        }
    } else if valid_hovered_node.is_some() {
        CursorStyle::Move
    } else {
        CursorStyle::Default
    };
    let mut canvas_theme = theme.kit;
    canvas_theme.background = canvas_bg;

    let swimlanes_for_paint = view.wb_extras.swimlanes.clone();
    let ink_for_paint = view.wb_extras.ink_strokes.clone();
    let votes_for_paint = view.wb_extras.votes.clone();

    let canvas = CanvasSurface::new(
        "whiteboard-gpu-canvas",
        view.board_canvas.clone(),
        move |painter, rect, cam| {
            record_canvas_rect(rect);
            paint_dot_grid(painter, rect, cam, grid_dot);

            let world_offset = BOARD_WORLD_OFFSET;

            // Paint swimlane containers behind nodes
            if !swimlanes_for_paint.is_empty() {
                wb_extras::paint_swimlanes(
                    painter,
                    rect,
                    cam,
                    world_offset,
                    &swimlanes_for_paint,
                    pal.is_dark,
                    pal.text_primary,
                );
            }

            // Compute bounding frame around active board nodes
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for node in &board_for_paint.nodes {
                min_x = min_x.min(node.x);
                min_y = min_y.min(node.y);
                max_x = max_x.max(node.x + node.w);
                max_y = max_y.max(node.y + node.h);
            }

            if !board_for_paint.nodes.is_empty() {
                let f_pad_x = 24.0;
                let f_pad_top = 36.0;
                let f_pad_bot = 24.0;
                let f_tl = cam.world_to_screen(Point2D::new(
                    min_x - f_pad_x + world_offset.x,
                    min_y - f_pad_top + world_offset.y,
                )) + rect.origin;
                let f_w = (max_x - min_x + f_pad_x * 2.0) * cam.zoom;
                let f_h = (max_y - min_y + f_pad_top + f_pad_bot) * cam.zoom;
                let f_rect = Rect::xywh(f_tl.x, f_tl.y, f_w, f_h);
                let f_r = (12.0 * cam.zoom).clamp(6.0, 18.0);
                painter.fill_round_rect(f_rect, f_r, pal.frame_bg);
                painter.stroke_round_rect(f_rect, f_r, pal.frame_border, 1.0);

                if cam.zoom >= 0.45 {
                    let fsz = (11.0 * cam.zoom).clamp(9.0, 14.0);
                    let frame_title = if mindmap_mode {
                        "思维导图 · 实时可编辑分支树（点击选中 · 拖动布局 · Tab 添加子分支）"
                    } else {
                        "流程图 · 系统架构画板（点击选中编辑 · 拖动节点 · 连线）"
                    };
                    let lbl = TextLayout::single_run(
                        frame_title,
                        "sans-serif",
                        fsz,
                        pal.text_muted.to_jian(),
                        Point2D::ZERO,
                    )
                    .with_font_weight(600);
                    painter.draw_text(
                        &lbl,
                        Point2D::new(
                            f_rect.origin.x + (14.0 * cam.zoom).clamp(8.0, 20.0),
                            f_rect.origin.y + (11.0 * cam.zoom).clamp(6.0, 16.0),
                        ),
                    );
                }
            }

            if mindmap_mode {
                // Live Mindmap Mode: render ALL real board.nodes & board.edges as curved Bezier topic pills
                for edge in &board_for_paint.edges {
                    let Some(a) = board_for_paint.nodes.iter().find(|n| n.id == edge.from) else {
                        continue;
                    };
                    let Some(b) = board_for_paint.nodes.iter().find(|n| n.id == edge.to) else {
                        continue;
                    };
                    paint_live_mindmap_edge(painter, rect, cam, world_offset, a, b, edge, &pal);
                }

                for node in &board_for_paint.nodes {
                    let has_incoming = board_for_paint.edges.iter().any(|e| e.to == node.id);
                    let is_root = !has_incoming;
                    let is_selected = sel_for_paint.as_deref() == Some(node.id.as_str());
                    let is_hovered = hovered_for_paint.as_deref() == Some(node.id.as_str());
                    let is_connect_from = conn_for_paint.as_deref() == Some(node.id.as_str());
                    let active_corner = active_resize_corner
                        .as_ref()
                        .filter(|(nid, _)| nid == &node.id)
                        .map(|(_, c)| *c);
                    paint_live_mindmap_node(
                        painter,
                        rect,
                        cam,
                        world_offset,
                        node,
                        is_root,
                        is_selected,
                        is_hovered,
                        is_connect_from,
                        active_corner,
                        edit_caret,
                        &pal,
                    );
                }
            } else {
                // Board / Flowchart Mode: 3-pass orthogonal connectors + rich cards + companion Mindmap preview
                let mut routed_edges = Vec::with_capacity(board_for_paint.edges.len());
                for edge in &board_for_paint.edges {
                    let Some(a) = board_for_paint.nodes.iter().find(|n| n.id == edge.from) else {
                        continue;
                    };
                    let Some(b) = board_for_paint.nodes.iter().find(|n| n.id == edge.to) else {
                        continue;
                    };
                    let routed = route_orthogonal_edge(rect, cam, world_offset, a, b, edge);
                    paint_routed_edge_stroke(painter, cam, &routed, &pal);
                    routed_edges.push(routed);
                }

                for node in &board_for_paint.nodes {
                    let is_selected = sel_for_paint.as_deref() == Some(node.id.as_str());
                    let is_hovered = hovered_for_paint.as_deref() == Some(node.id.as_str());
                    let is_connect_from = conn_for_paint.as_deref() == Some(node.id.as_str());
                    let active_corner = active_resize_corner
                        .as_ref()
                        .filter(|(nid, _)| nid == &node.id)
                        .map(|(_, c)| *c);
                    paint_board_node(
                        painter,
                        rect,
                        cam,
                        world_offset,
                        node,
                        is_selected,
                        is_hovered,
                        is_connect_from,
                        active_corner,
                        edit_caret,
                        &pal,
                    );
                }

                for routed in &routed_edges {
                    paint_routed_edge_label(painter, cam, routed, &pal);
                }

                // Companion Mindmap preview neatly below the flowchart nodes
                let mind_branches = build_mindmap_branches(&board_for_paint);
                let mind_origin_y = if max_y.is_finite() {
                    max_y + world_offset.y + 84.0
                } else {
                    136.0
                };
                let mind_origin_x = if min_x.is_finite() {
                    min_x + world_offset.x
                } else {
                    136.0
                };
                paint_companion_mindmap_preview(
                    painter,
                    rect,
                    cam,
                    Point2D::new(mind_origin_x, mind_origin_y),
                    &board_for_paint.title,
                    &mind_branches,
                    &pal,
                );
            }

            // Paint freehand ink strokes & brainstorm dot-vote badges on top
            if !ink_for_paint.is_empty() {
                wb_extras::paint_ink_strokes(painter, rect, cam, world_offset, &ink_for_paint);
            }
            if !votes_for_paint.is_empty() {
                wb_extras::paint_vote_badges(
                    painter,
                    rect,
                    cam,
                    world_offset,
                    &board_for_paint.nodes,
                    &votes_for_paint,
                );
            }
        },
    )
    .theme(canvas_theme);

    // ── 2. Direct Canvas Pointer & Keyboard Interaction Layer ──────────────────────
    let e_down = entity.clone();
    let e_move = entity.clone();
    let e_up = entity.clone();
    let e_key = entity.clone();
    let canvas_for_down = view.board_canvas.clone();
    let canvas_for_move = view.board_canvas.clone();
    let canvas_for_key = view.board_canvas.clone();

    let interaction_layer = div()
        .id("board-interaction-layer")
        .absolute()
        .top(0.0)
        .left(0.0)
        .right(0.0)
        .bottom(0.0)
        .cursor(board_cursor)
        .on_mouse_down(move |ev, win, app| {
            let cam = canvas_for_down.read(app).clone();
            let world = window_to_board_world(ev.position, &cam);
            e_down.update(app, |this, tcx| {
                let tool = this.board_active_tool.clone();
                if tool == "pan" {
                    // Fall through to CanvasSurface native pan drag
                    return false;
                }

                let doc_id = this.active_board_doc_id;

                // 1. Always hit-test the 4 corner resize handles of the selected node FIRST
                //    so dragging a corner handle resizes cleanly without ever deselecting!
                if tool == "select" {
                    if let Some(sel_id) = this.selected_board_node_id.clone() {
                        let sel_hit = this
                            .snapshot
                            .boards
                            .iter()
                            .find(|b| b.doc_id == doc_id)
                            .or_else(|| this.snapshot.boards.first())
                            .and_then(|b| b.nodes.iter().find(|n| n.id == sel_id))
                            .and_then(|node| {
                                hit_test_resize_corner(node, world, cam.zoom)
                                    .map(|corner| (corner, node.clone()))
                            });
                        if let Some((corner, node)) = sel_hit {
                            win.focus(&this.board_edit_focus);
                            RESIZE_UNDO_PUSHED.with(|f| f.set(false));
                            MOVE_UNDO_PUSHED.with(|f| f.set(false));
                            this.board_dragging_node = None;
                            this.board_hovered_handle = Some((node.id.clone(), corner));
                            this.board_resizing_node = Some(BoardResizeDrag {
                                node_id: node.id,
                                corner,
                                start_wx: world.x,
                                start_wy: world.y,
                                orig_x: node.x,
                                orig_y: node.y,
                                orig_w: node.w,
                                orig_h: node.h,
                            });
                            tcx.notify();
                            return true;
                        }
                    }
                }

                let hit_node = this
                    .snapshot
                    .boards
                    .iter()
                    .find(|b| b.doc_id == doc_id)
                    .or_else(|| this.snapshot.boards.first())
                    .and_then(|b| hit_test_board_node(&b.nodes, world))
                    .cloned();

                match tool.as_str() {
                    "pen" | "highlighter" => {
                        this.wb_begin_ink_stroke(world.x, world.y, tool == "highlighter");
                        tcx.notify();
                        true
                    }
                    "eraser" => {
                        this.wb_erase_ink_near(world.x, world.y, 18.0 / cam.zoom.max(0.25));
                        tcx.notify();
                        true
                    }
                    "sticky" | "rect" | "text" => {
                        let (kind, default_label, color_hex, w, h) = match tool.as_str() {
                            "sticky" => ("sticky", "新便利贴", "#FF8800", 168.0, 108.0),
                            "text" => ("text", "文本批注", "#1456F0", 160.0, 44.0),
                            _ => ("box", "新流程节点", "#1456F0", 170.0, 64.0),
                        };
                        let place_x = (world.x - w * 0.5).round();
                        let place_y = (world.y - h * 0.5).round();
                        this.add_board_node_at(
                            kind,
                            default_label,
                            color_hex,
                            place_x,
                            place_y,
                            None,
                            Some(win),
                            tcx,
                        );
                        this.board_active_tool = "select".to_string();
                        this.board_dragging_node = None;
                        this.board_resizing_node = None;
                        this.board_connect_from_id = None;
                        tcx.notify();
                        true
                    }
                    "connect" => {
                        if let Some(node) = hit_node {
                            if let Some(from_id) = this.board_connect_from_id.clone() {
                                if from_id != node.id {
                                    this.connect_board_nodes(&from_id, &node.id, "连接", tcx);
                                    this.select_board_node(Some(node.id), Some(win));
                                } else {
                                    this.board_connect_from_id = None;
                                }
                            } else {
                                this.board_connect_from_id = Some(node.id.clone());
                                this.select_board_node(Some(node.id), Some(win));
                            }
                        } else {
                            this.board_connect_from_id = None;
                        }
                        tcx.notify();
                        true
                    }
                    _ => {
                        // Select & drag mode (or dot-voting when brainstorm voting mode is active)
                        if let Some(node) = hit_node {
                            if this.wb_extras.voting_active {
                                this.wb_cast_vote(&node.id, tcx);
                                this.select_board_node(Some(node.id.clone()), Some(win));
                                tcx.notify();
                                return true;
                            }
                            let dx = world.x - node.x;
                            let dy = world.y - node.y;
                            this.select_board_node(Some(node.id.clone()), Some(win));
                            MOVE_UNDO_PUSHED.with(|f| f.set(false));
                            RESIZE_UNDO_PUSHED.with(|f| f.set(false));
                            this.board_resizing_node = None;
                            this.board_hovered_handle = None;
                            this.board_dragging_node = Some((node.id, dx, dy));
                            tcx.notify();
                            true
                        } else {
                            // Clicking empty canvas deselects and lets CanvasSurface pan on drag
                            let had_selection = this.selected_board_node_id.is_some()
                                || this.board_connect_from_id.is_some()
                                || this.board_dragging_node.is_some()
                                || this.board_resizing_node.is_some()
                                || this.board_hovered_handle.is_some()
                                || this.board_hovered_node.is_some();
                            this.select_board_node(None, Some(win));
                            this.board_connect_from_id = None;
                            this.board_dragging_node = None;
                            this.board_resizing_node = None;
                            this.board_hovered_handle = None;
                            this.board_hovered_node = None;
                            if had_selection {
                                tcx.notify();
                            }
                            false
                        }
                    }
                }
            })
        })
        .on_mouse_move(move |ev, _win, app| {
            let cam = canvas_for_move.read(app).clone();
            let world = window_to_board_world(ev.position, &cam);
            e_move.update(app, |this, tcx| {
                if this.wb_extras.active_ink_drawing {
                    this.wb_extend_ink_stroke(world.x, world.y);
                    tcx.notify();
                    return true;
                }
                if let Some(drag) = this.board_resizing_node.clone() {
                    const MIN_W: f32 = 110.0;
                    const MIN_H: f32 = 54.0;
                    let dx = world.x - drag.start_wx;
                    let dy = world.y - drag.start_wy;
                    let (new_x, new_y, new_w, new_h) = match drag.corner {
                        0 => {
                            // NW: anchor bottom-right
                            let right = drag.orig_x + drag.orig_w;
                            let bottom = drag.orig_y + drag.orig_h;
                            let nw = (drag.orig_w - dx).max(MIN_W);
                            let nh = (drag.orig_h - dy).max(MIN_H);
                            (right - nw, bottom - nh, nw, nh)
                        }
                        1 => {
                            // NE: anchor bottom-left
                            let bottom = drag.orig_y + drag.orig_h;
                            let nw = (drag.orig_w + dx).max(MIN_W);
                            let nh = (drag.orig_h - dy).max(MIN_H);
                            (drag.orig_x, bottom - nh, nw, nh)
                        }
                        2 => {
                            // SW: anchor top-right
                            let right = drag.orig_x + drag.orig_w;
                            let nw = (drag.orig_w - dx).max(MIN_W);
                            let nh = (drag.orig_h + dy).max(MIN_H);
                            (right - nw, drag.orig_y, nw, nh)
                        }
                        _ => {
                            // SE: anchor top-left
                            let nw = (drag.orig_w + dx).max(MIN_W);
                            let nh = (drag.orig_h + dy).max(MIN_H);
                            (drag.orig_x, drag.orig_y, nw, nh)
                        }
                    };
                    let rx = new_x.round();
                    let ry = new_y.round();
                    let rw = new_w.round();
                    let rh = new_h.round();
                    if (rx - drag.orig_x).abs() >= 0.5
                        || (ry - drag.orig_y).abs() >= 0.5
                        || (rw - drag.orig_w).abs() >= 0.5
                        || (rh - drag.orig_h).abs() >= 0.5
                    {
                        let already = RESIZE_UNDO_PUSHED.with(|f| f.replace(true));
                        if !already {
                            this.push_board_undo();
                        }
                        this.resize_board_node(&drag.node_id, rx, ry, rw, rh);
                        tcx.notify();
                    }
                    return true;
                }
                if let Some((nid, dx, dy)) = this.board_dragging_node.clone() {
                    let target_x = (world.x - dx).round();
                    let target_y = (world.y - dy).round();
                    let doc_id = this.active_board_doc_id;
                    let moved = this
                        .snapshot
                        .boards
                        .iter()
                        .find(|b| b.doc_id == doc_id)
                        .or_else(|| this.snapshot.boards.first())
                        .and_then(|b| b.nodes.iter().find(|n| n.id == nid))
                        .map(|n| (target_x - n.x).abs() >= 0.5 || (target_y - n.y).abs() >= 0.5)
                        .unwrap_or(false);
                    if moved {
                        let already = MOVE_UNDO_PUSHED.with(|f| f.replace(true));
                        if !already {
                            this.push_board_undo();
                        }
                        this.move_board_node_to(&nid, target_x, target_y);
                        tcx.notify();
                    }
                    return true;
                }

                // Hover hit-test for resize corner handles and board nodes
                let doc_id = this.active_board_doc_id;
                let active_board = this
                    .snapshot
                    .boards
                    .iter()
                    .find(|b| b.doc_id == doc_id)
                    .or_else(|| this.snapshot.boards.first());

                let next_handle = if this.board_active_tool == "select" {
                    this.selected_board_node_id.as_ref().and_then(|sel_id| {
                        active_board
                            .and_then(|b| b.nodes.iter().find(|n| &n.id == sel_id))
                            .and_then(|node| {
                                hit_test_resize_corner(node, world, cam.zoom)
                                    .map(|corner| (node.id.clone(), corner))
                            })
                    })
                } else {
                    None
                };

                let next_node = if next_handle.is_none()
                    && matches!(this.board_active_tool.as_str(), "select" | "connect")
                {
                    active_board
                        .and_then(|b| hit_test_board_node(&b.nodes, world))
                        .map(|n| n.id.clone())
                } else {
                    None
                };

                if this.board_hovered_handle != next_handle || this.board_hovered_node != next_node {
                    this.board_hovered_handle = next_handle;
                    this.board_hovered_node = next_node;
                    tcx.notify();
                }
                false
            })
        })
        .on_mouse_up(move |_ev, win, app| {
            MOVE_UNDO_PUSHED.with(|f| f.set(false));
            RESIZE_UNDO_PUSHED.with(|f| f.set(false));
            e_up.update(app, |this, tcx| {
                if this.wb_extras.active_ink_drawing {
                    this.wb_finish_ink_stroke();
                    tcx.notify();
                    return true;
                }
                if this.board_resizing_node.take().is_some() {
                    if this.selected_board_node_id.is_some() {
                        win.focus(&this.board_edit_focus);
                    }
                    tcx.notify();
                    return true;
                }
                if this.board_dragging_node.take().is_some() {
                    if this.selected_board_node_id.is_some() {
                        win.focus(&this.board_edit_focus);
                    }
                    tcx.notify();
                    true
                } else {
                    false
                }
            })
        });

    // ── 3. Floating Top-Left Board Title Pill + Mode Switcher + Undo/Redo ──────────
    let e_mode_board = entity.clone();
    let e_mode_mind = entity.clone();
    let e_undo = entity.clone();
    let e_redo = entity.clone();
    let can_undo = view.can_undo_active();
    let can_redo = view.can_redo_active();

    let mode_tab = |id: &'static str,
                    label: &'static str,
                    target_mindmap: bool,
                    ent: Entity<OpenLarkAppView>| {
        let active = mindmap_mode == target_mindmap;
        h_flex()
            .id(id)
            .h(26.0)
            .px(10.0)
            .items_center()
            .justify_center()
            .rounded(6.0)
            .cursor_pointer()
            .when(active, |d| d.bg(theme.active_bg))
            .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
            .on_click(move |_, _, app| {
                ent.update(app, |this, tcx| {
                    this.board_mode_mindmap = target_mindmap;
                    this.board_hovered_handle = None;
                    this.board_hovered_node = None;
                    tcx.notify();
                });
            })
            .child(
                text(label)
                    .size(12.0)
                    .weight(if active { 600 } else { 500 })
                    .color(if active {
                        theme.kit.accent
                    } else {
                        theme.kit.text_secondary
                    }),
            )
    };

    let undo_btn = h_flex()
        .id("board-undo-btn")
        .h(26.0)
        .px(if is_compact { 5.0 } else { 7.0 })
        .gap(4.0)
        .items_center()
        .justify_center()
        .rounded(6.0)
        .a11y_label("撤销")
        .when(can_undo, |d| {
            d.cursor_pointer().hover(|s| s.bg(theme.hover_bg))
        })
        .on_click(move |_, _, app| {
            e_undo.update(app, |this, tcx| {
                this.undo_active_module(tcx);
                this.board_hovered_handle = None;
                this.board_hovered_node = None;
                tcx.notify();
            });
        })
        .child(icon_undo(
            13.5,
            if can_undo {
                theme.kit.text_primary
            } else {
                theme.kit.text_muted
            },
        ))
        .when(!is_compact, |d| {
            d.child(
                text("撤销")
                    .size(11.5)
                    .weight(500)
                    .color(if can_undo {
                        theme.kit.text_primary
                    } else {
                        theme.kit.text_muted
                    }),
            )
        });

    let redo_btn = h_flex()
        .id("board-redo-btn")
        .h(26.0)
        .px(if is_compact { 5.0 } else { 7.0 })
        .gap(4.0)
        .items_center()
        .justify_center()
        .rounded(6.0)
        .a11y_label("重做")
        .when(can_redo, |d| {
            d.cursor_pointer().hover(|s| s.bg(theme.hover_bg))
        })
        .on_click(move |_, _, app| {
            e_redo.update(app, |this, tcx| {
                this.redo_active_module(tcx);
                this.board_hovered_handle = None;
                this.board_hovered_node = None;
                tcx.notify();
            });
        })
        .child(icon_redo(
            13.5,
            if can_redo {
                theme.kit.text_primary
            } else {
                theme.kit.text_muted
            },
        ))
        .when(!is_compact, |d| {
            d.child(
                text("重做")
                    .size(11.5)
                    .weight(500)
                    .color(if can_redo {
                        theme.kit.text_primary
                    } else {
                        theme.kit.text_muted
                    }),
            )
        });

    let title_pill = h_flex()
        .id("board-title-pill")
        .absolute()
        .left(14.0)
        .top(14.0)
        .h(38.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .bg(float_bg)
        .border_1()
        .border_color(float_border)
        .rounded(10.0)
        .shadow_md()
        .block_mouse()
        .child(icons::whiteboard_color(16.0))
        .child(
            text(board.title.clone())
                .size(13.0)
                .weight(600)
                .color(theme.kit.text_primary),
        )
        .when(!is_compact, |d| {
            d.child(div().w(1.0).h(14.0).bg(float_border)).child(
                text(format!(
                    "{} 节点 / {} 连线",
                    board.nodes.len(),
                    board.edges.len()
                ))
                .size(11.5)
                .color(theme.kit.text_secondary),
            )
        })
        .child(div().w(1.0).h(14.0).bg(float_border))
        .child(
            h_flex()
                .gap(2.0)
                .items_center()
                .child(mode_tab(
                    "board-mode-flowchart",
                    "画板",
                    false,
                    e_mode_board,
                ))
                .child(mode_tab(
                    "board-mode-mindmap",
                    "思维导图",
                    true,
                    e_mode_mind,
                )),
        )
        .child(div().w(1.0).h(14.0).bg(float_border))
        .child(
            h_flex()
                .gap(2.0)
                .items_center()
                .child(undo_btn)
                .child(redo_btn),
        );

    // ── 4. Floating Selected-Node Inspector Pill (bottom-left, clear of top title & zoom pill)
    let has_selected_inspector = selected_node.is_some();
    let selected_inspector = selected_node.map(|node| {
        let preview: String = if node.label.chars().count() > 10 {
            format!("{}...", node.label.chars().take(10).collect::<String>())
        } else if node.label.is_empty() {
            "未命名节点".to_string()
        } else {
            node.label.clone()
        };

        let swatches: &[(&'static str, &'static str)] = &[
            ("board-swatch-blue", "#1456F0"),
            ("board-swatch-green", "#00B42A"),
            ("board-swatch-purple", "#7C3AED"),
            ("board-swatch-amber", "#FF8800"),
            ("board-swatch-red", "#F54A45"),
        ];

        let mut swatch_row = h_flex().gap(4.0).items_center();
        for &(sid, hex) in swatches {
            let is_curr = node.color_hex.eq_ignore_ascii_case(hex);
            let e_col = entity.clone();
            let sw_color = hex_color(hex, theme.kit.accent);
            swatch_row = swatch_row.child(
                h_flex()
                    .id(sid)
                    .size(18.0)
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .when(is_curr, |d| {
                        d.border_1().border_color(theme.kit.text_primary)
                    })
                    .on_click(move |_, win, app| {
                        e_col.update(app, |this, tcx| {
                            this.set_selected_board_node_color(hex);
                            win.focus(&this.board_edit_focus);
                            tcx.notify();
                        });
                    })
                    .child(div().size(12.0).rounded_full().bg(sw_color)),
            );
        }

        let e_branch = entity.clone();
        let e_del = entity.clone();
        let parent_id = node.id.clone();
        let parent_x = node.x;
        let parent_y = node.y;
        let parent_w = node.w;
        let parent_color = node.color_hex.clone();
        let sibling_count = board.edges.iter().filter(|e| e.from == node.id).count();

        let show_hint = !view.show_board_mermaid && !is_compact;
        h_flex()
            .id("board-selected-inspector")
            .absolute()
            .left(70.0)
            .bottom(16.0)
            .h(36.0)
            .px(10.0)
            .gap(7.0)
            .items_center()
            .bg(float_bg)
            .border_1()
            .border_color(float_border)
            .rounded(10.0)
            .shadow_md()
            .block_mouse()
            .child(
                div()
                    .size(8.0)
                    .rounded_full()
                    .bg(hex_color(&node.color_hex, theme.kit.accent)),
            )
            .when_some(crate::workbench::references::shortcuts::board(view,theme,&entity,&node.id),|d,b|d.child(b))
            .child(
                text(preview)
                    .size(12.0)
                    .weight(600)
                    .color(theme.kit.text_primary),
            )
            .when(show_hint, |d| {
                d.child(
                    text("打字编辑 · Tab 子分支")
                        .size(11.0)
                        .color(theme.kit.text_muted),
                )
            })
            .child(div().w(1.0).h(14.0).bg(float_border))
            .child(swatch_row)
            .child(div().w(1.0).h(14.0).bg(float_border))
            .child(
                h_flex()
                    .id("board-add-branch-btn")
                    .h(26.0)
                    .px(7.0)
                    .gap(4.0)
                    .items_center()
                    .rounded(6.0)
                    .bg(theme.active_bg)
                    .cursor_pointer()
                    .on_click(move |_, win, app| {
                        let pid = parent_id.clone();
                        let pcol = parent_color.clone();
                        e_branch.update(app, |this, tcx| {
                            this.add_board_node_at(
                                "box",
                                "新分支主题",
                                &pcol,
                                parent_x + parent_w + 80.0,
                                parent_y + (sibling_count as f32) * 88.0,
                                Some(&pid),
                                Some(win),
                                tcx,
                            );
                            tcx.notify();
                        });
                    })
                    .child(icons::add(11.5, theme.kit.accent))
                    .child(
                        text("子分支")
                            .size(11.5)
                            .weight(600)
                            .color(theme.kit.accent),
                    ),
            )
            .child(
                h_flex()
                    .id("board-delete-node-btn")
                    .h(26.0)
                    .px(6.0)
                    .gap(3.0)
                    .items_center()
                    .rounded(6.0)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        e_del.update(app, |this, tcx| {
                            this.delete_selected_board_node(tcx);
                            this.board_hovered_handle = None;
                            this.board_hovered_node = None;
                            tcx.notify();
                        });
                    })
                    .child(icons::trash(12.5, theme.kit.destructive))
                    .child(
                        text("删除")
                            .size(11.5)
                            .weight(500)
                            .color(theme.kit.destructive),
                    ),
            )
    });

    // ── 5. Floating Left Vertical Tool Dock ────────────────────────────────────────
    type DockClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
    let dock_btn = |id: &'static str,
                    a11y_label: &'static str,
                    active: bool,
                    icon: SvgIcon,
                    on_click: DockClickHandler| {
        h_flex()
            .id(id)
            .size(34.0)
            .items_center()
            .justify_center()
            .rounded(7.0)
            .cursor_pointer()
            .a11y_label(a11y_label)
            .when(active, |d| d.bg(theme.active_bg))
            .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
            .on_click(move |ev, win, app| on_click(ev, win, app))
            .child(icon)
    };

    let dock_icon_color = |active: bool| {
        if active {
            theme.kit.accent
        } else {
            theme.kit.text_primary
        }
    };

    let e_select = entity.clone();
    let e_pan = entity.clone();
    let e_sticky = entity.clone();
    let e_shape = entity.clone();
    let e_conn = entity.clone();
    let e_text = entity.clone();
    let e_pen = entity.clone();
    let e_hl = entity.clone();
    let e_eraser = entity.clone();
    let e_quick_add = entity.clone();
    let e_mind_dock = entity.clone();
    let e_mmd = entity.clone();

    let left_tool_dock = v_flex()
        .id("board-left-tool-dock")
        .absolute()
        .left(14.0)
        .top(66.0)
        .p(4.0)
        .gap(2.0)
        .items_center()
        .bg(float_bg)
        .border_1()
        .border_color(float_border)
        .rounded(10.0)
        .shadow_md()
        .block_mouse()
        .child(dock_btn(
            "board-tool-select",
            "选择与拖动",
            active_tool == "select",
            icon_select(16.0, dock_icon_color(active_tool == "select")),
            Box::new(move |_, _, app| {
                e_select.update(app, |this, tcx| {
                    this.board_active_tool = "select".to_string();
                    this.board_connect_from_id = None;
                    this.board_hovered_handle = None;
                    this.board_hovered_node = None;
                    tcx.notify();
                });
            }),
        ))
        .child(dock_btn(
            "board-tool-pan",
            "抓手平移",
            active_tool == "pan",
            icon_pan(16.0, dock_icon_color(active_tool == "pan")),
            Box::new(move |_, _, app| {
                e_pan.update(app, |this, tcx| {
                    this.board_active_tool = "pan".to_string();
                    this.board_connect_from_id = None;
                    this.board_hovered_handle = None;
                    this.board_hovered_node = None;
                    tcx.notify();
                });
            }),
        ))
        .child(div().w(24.0).h(1.0).my(2.0).bg(float_border))
        .child(dock_btn(
            "board-tool-sticky",
            "便利贴工具",
            active_tool == "sticky",
            icon_sticky(16.0, dock_icon_color(active_tool == "sticky")),
            Box::new(move |_, _, app| {
                e_sticky.update(app, |this, tcx| {
                    this.board_active_tool = "sticky".to_string();
                    this.board_connect_from_id = None;
                    this.board_hovered_handle = None;
                    this.board_hovered_node = None;
                    tcx.notify();
                });
            }),
        ))
        .child(dock_btn(
            "board-tool-shape",
            "流程图形工具",
            active_tool == "rect",
            icon_shape(16.0, dock_icon_color(active_tool == "rect")),
            Box::new(move |_, _, app| {
                e_shape.update(app, |this, tcx| {
                    this.board_active_tool = "rect".to_string();
                    this.board_connect_from_id = None;
                    this.board_hovered_handle = None;
                    this.board_hovered_node = None;
                    tcx.notify();
                });
            }),
        ))
        .child(dock_btn(
            "board-tool-connector",
            "连接线工具",
            active_tool == "connect",
            icon_connector(16.0, dock_icon_color(active_tool == "connect")),
            Box::new(move |_, _, app| {
                e_conn.update(app, |this, tcx| {
                    this.board_active_tool = "connect".to_string();
                    this.board_connect_from_id = None;
                    this.board_hovered_handle = None;
                    this.board_hovered_node = None;
                    tcx.notify();
                });
            }),
        ))
        .child(dock_btn(
            "board-tool-text",
            "文本批注工具",
            active_tool == "text",
            icon_text_tool(16.0, dock_icon_color(active_tool == "text")),
            Box::new(move |_, _, app| {
                e_text.update(app, |this, tcx| {
                    this.board_active_tool = "text".to_string();
                    this.board_connect_from_id = None;
                    this.board_hovered_handle = None;
                    this.board_hovered_node = None;
                    tcx.notify();
                });
            }),
        ))
        .child(dock_btn(
            "board-tool-pen",
            "自由画笔工具",
            active_tool == "pen",
            icons::edit(16.0, dock_icon_color(active_tool == "pen")),
            Box::new(move |_, _, app| {
                e_pen.update(app, |this, tcx| {
                    this.board_active_tool = "pen".to_string();
                    this.board_connect_from_id = None;
                    tcx.notify();
                });
            }),
        ))
        .child(dock_btn(
            "board-tool-highlighter",
            "荧光笔工具",
            active_tool == "highlighter",
            icons::sparkles(15.5, dock_icon_color(active_tool == "highlighter")),
            Box::new(move |_, _, app| {
                e_hl.update(app, |this, tcx| {
                    this.board_active_tool = "highlighter".to_string();
                    this.board_connect_from_id = None;
                    tcx.notify();
                });
            }),
        ))
        .child(dock_btn(
            "board-tool-eraser",
            "墨迹橡皮擦",
            active_tool == "eraser",
            icons::close(15.0, dock_icon_color(active_tool == "eraser")),
            Box::new(move |_, _, app| {
                e_eraser.update(app, |this, tcx| {
                    this.board_active_tool = "eraser".to_string();
                    this.board_connect_from_id = None;
                    tcx.notify();
                });
            }),
        ))
        .child(dock_btn(
            "board-add-node",
            "快速添加节点",
            false,
            icons::add(15.0, theme.kit.accent),
            Box::new(move |_, win, app| {
                e_quick_add.update(app, |this, tcx| {
                    this.add_board_node(tcx);
                    if let Some(nid) = this.selected_board_node_id.clone() {
                        this.select_board_node(Some(nid), Some(win));
                    }
                    tcx.notify();
                });
            }),
        ))
        .child(dock_btn(
            "board-tool-mindmap",
            "切换思维导图",
            mindmap_mode,
            icon_mindmap(16.0, dock_icon_color(mindmap_mode)),
            Box::new(move |_, _, app| {
                e_mind_dock.update(app, |this, tcx| {
                    this.board_mode_mindmap = !this.board_mode_mindmap;
                    tcx.notify();
                });
            }),
        ))
        .child(div().w(24.0).h(1.0).my(2.0).bg(float_border))
        .child(dock_btn(
            "board-mermaid-btn",
            "Mermaid 源码视图",
            view.show_board_mermaid,
            icons::code(16.0, dock_icon_color(view.show_board_mermaid)),
            Box::new(move |_, _, app| {
                e_mmd.update(app, |this, tcx| {
                    this.show_board_mermaid = !this.show_board_mermaid;
                    tcx.notify();
                });
            }),
        ));

    // ── 6. Active Tool Hint Pill (bottom-left, stacks above inspector if selected) ─
    let tool_hint_bottom = if has_selected_inspector { 60.0 } else { 16.0 };
    let tool_hint_pill = tool_hint_text(active_tool, connect_from_id.as_deref()).map(|hint| {
        let e_back = entity.clone();
        h_flex()
            .id("board-tool-hint")
            .absolute()
            .left(70.0)
            .bottom(tool_hint_bottom)
            .h(32.0)
            .px(10.0)
            .gap(8.0)
            .items_center()
            .bg(float_bg)
            .border_1()
            .border_color(float_border)
            .rounded(8.0)
            .shadow_md()
            .block_mouse()
            .child(
                text(hint)
                    .size(11.5)
                    .color(theme.kit.text_secondary),
            )
            .child(
                h_flex()
                    .id("board-tool-reset-select")
                    .h(22.0)
                    .px(7.0)
                    .items_center()
                    .rounded(5.0)
                    .bg(theme.active_bg)
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_back.update(app, |this, tcx| {
                            this.board_active_tool = "select".to_string();
                            this.board_connect_from_id = None;
                            tcx.notify();
                        });
                    })
                    .child(
                        text("返回选择")
                            .size(11.0)
                            .weight(600)
                            .color(theme.kit.accent),
                    ),
            )
    });

    // ── 7. Floating Bottom-Right Zoom & Viewport Pill ──────────────────────────────
    let e_zoom_out = entity.clone();
    let e_zoom_in = entity.clone();
    let e_reset_pct = entity.clone();
    let e_reset_fit = entity.clone();
    let canvas_out = view.board_canvas.clone();
    let canvas_in = view.board_canvas.clone();
    let canvas_pct = view.board_canvas.clone();
    let canvas_fit = view.board_canvas.clone();

    let zoom_pill = h_flex()
        .id("board-zoom-pill")
        .absolute()
        .right(16.0)
        .bottom(16.0)
        .h(36.0)
        .px(4.0)
        .gap(2.0)
        .items_center()
        .bg(float_bg)
        .border_1()
        .border_color(float_border)
        .rounded(10.0)
        .shadow_md()
        .block_mouse()
        .child(
            h_flex()
                .id("board-zoom-out")
                .size(28.0)
                .items_center()
                .justify_center()
                .rounded(6.0)
                .cursor_pointer()
                .a11y_label("缩小画布")
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    canvas_out.update(app, |c, ccx| {
                        zoom_canvas_clamped(c, 1.0 / 1.15);
                        ccx.notify();
                    });
                    e_zoom_out.update(app, |_, tcx| tcx.notify());
                })
                .child(icon_minus(14.0, theme.kit.text_primary)),
        )
        .child(
            h_flex()
                .id("board-zoom-pct")
                .h(28.0)
                .px(8.0)
                .items_center()
                .justify_center()
                .rounded(6.0)
                .cursor_pointer()
                .a11y_label("重置为 100%")
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    canvas_pct.update(app, |c, ccx| {
                        c.zoom = 1.0;
                        ccx.notify();
                    });
                    e_reset_pct.update(app, |_, tcx| tcx.notify());
                })
                .child(
                    text(format!("{}%", zoom_pct.clamp(20, 300)))
                        .size(12.0)
                        .weight(500)
                        .color(theme.kit.text_primary),
                ),
        )
        .child(
            h_flex()
                .id("board-zoom-in")
                .size(28.0)
                .items_center()
                .justify_center()
                .rounded(6.0)
                .cursor_pointer()
                .a11y_label("放大画布")
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    canvas_in.update(app, |c, ccx| {
                        zoom_canvas_clamped(c, 1.15);
                        ccx.notify();
                    });
                    e_zoom_in.update(app, |_, tcx| tcx.notify());
                })
                .child(icons::add(13.0, theme.kit.text_primary)),
        )
        .child(div().w(1.0).h(16.0).mx(2.0).bg(float_border))
        .child(
            h_flex()
                .id("board-reset")
                .h(28.0)
                .px(8.0)
                .gap(5.0)
                .items_center()
                .justify_center()
                .rounded(6.0)
                .cursor_pointer()
                .a11y_label("适应画布")
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    let nodes_snap = e_reset_fit
                        .read(app)
                        .snapshot
                        .boards
                        .iter()
                        .find(|b| b.doc_id == e_reset_fit.read(app).active_board_doc_id)
                        .or_else(|| e_reset_fit.read(app).snapshot.boards.first())
                        .map(|b| b.nodes.clone())
                        .unwrap_or_default();
                    canvas_fit.update(app, |c, ccx| {
                        fit_board_viewport(c, &nodes_snap);
                        ccx.notify();
                    });
                    e_reset_fit.update(app, |_, tcx| tcx.notify());
                })
                .child(icon_fit_view(13.5, theme.kit.text_secondary))
                .child(
                    text("适应画布")
                        .size(12.0)
                        .weight(500)
                        .color(theme.kit.text_primary),
                ),
        );

    // ── Canvas Viewport with Interaction Layer & Floating Overlays ─────────────────
    let extras_top_bar = wb_extras::render_wb_extras_top_bar(
        view,
        float_bg,
        float_border,
        theme,
        entity.clone(),
    );
    let timer_bar = wb_extras::render_timer_bar(
        view,
        float_bg,
        float_border,
        theme,
        entity.clone(),
    );
    let export_preview = wb_extras::render_export_preview_card(
        view,
        float_bg,
        float_border,
        theme,
        entity.clone(),
    );
    let minimap_overlay = if !is_compact && view.wb_extras.minimap_visible {
        Some(wb_extras::render_minimap_overlay(
            view,
            &board,
            BOARD_WORLD_OFFSET,
            profile.viewport_width.max(640.0),
            profile.viewport_height.max(480.0),
            float_bg,
            float_border,
            is_dark,
            theme,
            entity.clone(),
            cx,
        ))
    } else {
        None
    };

    let canvas_stage = div()
        .id("whiteboard-stage")
        .relative()
        .flex_1()
        .h_full()
        .overflow_hidden()
        .bg(canvas_bg)
        .child(div().size_full().child(canvas))
        .child(interaction_layer)
        .child(title_pill)
        .when(!is_compact, |d| d.child(extras_top_bar))
        .when_some(timer_bar, |d, bar| d.child(bar))
        .when_some(export_preview, |d, card| d.child(card))
        .when_some(selected_inspector, |d, bar| d.child(bar))
        .child(left_tool_dock)
        .when_some(tool_hint_pill, |d, pill| d.child(pill))
        .when_some(minimap_overlay, |d, mm| d.child(mm))
        .child(zoom_pill);

    // ── 8. Collapsible Right Mermaid Source Drawer (300px) ─────────────────────────
    let mut root = h_flex()
        .id("whiteboard-view")
        .size_full()
        .overflow_hidden()
        .bg(canvas_bg)
        .track_focus(&view.board_edit_focus)
        .when(view.selected_board_node_id.is_some(), |d| {
            d.a11y_role(jian_ui::accesskit::Role::TextInput)
        })
        .on_key_down(move |ev, win, app| {
            let cmd = ev.keystroke.modifiers.contains(Modifiers::META)
                || ev.keystroke.modifiers.contains(Modifiers::CONTROL);
            if cmd {
                match ev.keystroke.key.as_str() {
                    "=" | "+" => {
                        canvas_for_key.update(app, |c, ccx| {
                            zoom_canvas_clamped(c, 1.15);
                            ccx.notify();
                        });
                        e_key.update(app, |_, tcx| tcx.notify());
                        return true;
                    }
                    "-" => {
                        canvas_for_key.update(app, |c, ccx| {
                            zoom_canvas_clamped(c, 1.0 / 1.15);
                            ccx.notify();
                        });
                        e_key.update(app, |_, tcx| tcx.notify());
                        return true;
                    }
                    "0" => {
                        let nodes_snap = e_key
                            .read(app)
                            .snapshot
                            .boards
                            .iter()
                            .find(|b| b.doc_id == e_key.read(app).active_board_doc_id)
                            .or_else(|| e_key.read(app).snapshot.boards.first())
                            .map(|b| b.nodes.clone())
                            .unwrap_or_default();
                        canvas_for_key.update(app, |c, ccx| {
                            fit_board_viewport(c, &nodes_snap);
                            ccx.notify();
                        });
                        e_key.update(app, |_, tcx| tcx.notify());
                        return true;
                    }
                    _ => {}
                }
            }
            e_key.update(app, |this, tcx| {
                if ev.keystroke.key == "escape" && this.board_active_tool != "select" {
                    this.board_active_tool = "select".to_string();
                    this.board_connect_from_id = None;
                    this.board_dragging_node = None;
                    this.board_resizing_node = None;
                    tcx.notify();
                    return true;
                }
                let handled = this.handle_board_key(
                    &ev.keystroke.key,
                    &ev.raw_key,
                    ev.keystroke.modifiers,
                    Some(win),
                    tcx,
                );
                if handled {
                    tcx.notify();
                }
                handled
            })
        })
        .child(canvas_stage);

    if let Some(outline_drawer) = wb_extras::render_outline_drawer(
        view,
        &board,
        drawer_bg,
        float_border,
        theme,
        entity.clone(),
    ) {
        root = root.child(outline_drawer);
    }

    if view.show_board_mermaid {
        let mermaid_src = format_mermaid_source(&board, mindmap_mode);
        let e_copy = entity.clone();
        let e_close = entity.clone();
        let e_drawer_add = entity.clone();

        let mut code_lines = v_flex()
            .w_full()
            .p(12.0)
            .gap(4.0)
            .bg(code_bg)
            .border_1()
            .border_color(float_border)
            .rounded(8.0);
        for (idx, line) in mermaid_src.lines().enumerate() {
            code_lines = code_lines.child(
                h_flex()
                    .w_full()
                    .gap(8.0)
                    .items_start()
                    .child(
                        text(format!("{:>2}", idx + 1))
                            .size(11.0)
                            .color(theme.kit.text_muted),
                    )
                    .child(
                        text(if line.is_empty() { " " } else { line })
                            .size(11.5)
                            .color(theme.kit.text_primary),
                    ),
            );
        }

        let drawer = v_flex()
            .id("board-mermaid-drawer")
            .w(300.0)
            .h_full()
            .flex_shrink_0()
            .bg(drawer_bg)
            .block_mouse()
            .child(
                h_flex()
                    .w_full()
                    .h(44.0)
                    .px(14.0)
                    .gap(8.0)
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .gap(7.0)
                            .items_center()
                            .child(icons::code(15.0, theme.kit.accent))
                            .child(
                                text("Mermaid 源码")
                                    .size(13.5)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(4.0)
                            .items_center()
                            .child(icons::icon_button(
                                "board-mermaid-copy",
                                icons::copy(14.0, theme.kit.text_secondary),
                                28.0,
                                theme.hover_bg,
                                move |_, _, app| {
                                    e_copy.update(app, |_, tcx| {
                                        tcx.notify();
                                    });
                                },
                            ))
                            .child(icons::icon_button(
                                "board-mermaid-close",
                                icons::close(14.0, theme.kit.text_secondary),
                                28.0,
                                theme.hover_bg,
                                move |_, _, app| {
                                    e_close.update(app, |this, tcx| {
                                        this.show_board_mermaid = false;
                                        tcx.notify();
                                    });
                                },
                            )),
                    ),
            )
            .child(div().w_full().h(1.0).bg(float_border))
            .child(
                v_flex()
                    .w_full()
                    .flex_1()
                    .p(12.0)
                    .gap(10.0)
                    .overflow_scroll()
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(
                                text(if mindmap_mode {
                                    "语法类型: mindmap"
                                } else {
                                    "语法类型: flowchart LR"
                                })
                                .size(11.5)
                                .color(theme.kit.text_secondary),
                            )
                            .child(
                                text(format!("v{}", board.revision))
                                    .size(11.0)
                                    .color(theme.kit.text_muted),
                            ),
                    )
                    .child(code_lines),
            )
            .child(div().w_full().h(1.0).bg(float_border))
            .child(
                h_flex()
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .items_center()
                    .justify_between()
                    .child(
                        text("OpenLark白板引擎实时同步")
                            .size(11.5)
                            .color(theme.kit.text_muted),
                    )
                    .child(
                        h_flex()
                            .id("board-drawer-add-node")
                            .h(28.0)
                            .px(10.0)
                            .gap(5.0)
                            .items_center()
                            .rounded(6.0)
                            .bg(theme.kit.accent)
                            .cursor_pointer()
                            .on_click(move |_, win, app| {
                                e_drawer_add.update(app, |this, tcx| {
                                    this.add_board_node(tcx);
                                    if let Some(nid) = this.selected_board_node_id.clone() {
                                        this.select_board_node(Some(nid), Some(win));
                                    }
                                    tcx.notify();
                                });
                            })
                            .child(icons::add(12.0, Color::WHITE))
                            .child(
                                text("添加节点")
                                    .size(12.0)
                                    .weight(500)
                                    .color(Color::WHITE),
                            ),
                    ),
            );

        root = root
            .child(div().w(1.0).h_full().bg(float_border))
            .child(drawer);
    }

    root
}
