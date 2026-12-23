//! Paints the graph map and feeds pointer input back into the view.

use std::rc::Rc;

use jian_ui::prelude::*;
use jian_ui::{LayoutId, Length, MouseButton, Painter, Style};
use jian_widgets::TextLayout;

use openlark_core::graph_layout::is_hub;
use openlark_core::llm_wiki::{KgNodeKind, KgRelation};

use super::{is_dark, kind_color, GraphScene, CANVAS_KEY, MAX_ZOOM, MIN_ZOOM};
use crate::app_view::OpenLarkAppView;
use crate::theme::OpenLarkTheme;
use crate::views::op_canvas::{record_canvas_geometry, OpCanvasTransform};

const FONT: &str = "sans-serif";

/// Runtime surfaces are squares, so they differ from symbols by more than color.
pub(super) fn is_square(kind: KgNodeKind) -> bool {
    matches!(
        kind,
        KgNodeKind::Route
            | KgNodeKind::CliCommand
            | KgNodeKind::McpTool
            | KgNodeKind::Table
            | KgNodeKind::EnvVar
    )
}

pub(super) fn render(
    view: &OpenLarkAppView,
    scene: &Rc<GraphScene>,
    matches: Option<&[usize]>,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let st = &view.knowledge_graph;
    let n = scene.graph.nodes.len();
    let selected = st.selected.as_deref().and_then(|id| scene.find(id));
    let focus = st.hovered.filter(|&i| i < n).or(selected);
    // `None`: nothing to emphasize, everything is drawn at full strength.
    let lit = match (focus, matches) {
        (Some(f), _) => {
            let mut lit = vec![false; n];
            lit[f] = true;
            for &e in &scene.touching[f] {
                lit[scene.other_end(e, f)] = true;
            }
            Some(lit)
        }
        (None, Some(hits)) => {
            let mut lit = vec![false; n];
            hits.iter().for_each(|&i| lit[i] = true);
            Some(lit)
        }
        (None, None) => None,
    };
    let canvas = GraphCanvas {
        scene: scene.clone(),
        visible: scene
            .graph
            .nodes
            .iter()
            .map(|n| !st.hidden.contains(&n.kind))
            .collect(),
        lit,
        focus,
        selected,
        manual: st.manual,
        theme,
    };

    let dragging = st.drag.is_some_and(|d| d.moved);
    let cursor = match (dragging, st.hovered) {
        (true, _) => CursorStyle::Grabbing,
        (false, Some(_)) => CursorStyle::Pointer,
        (false, None) => CursorStyle::Grab,
    };
    let down = entity.clone();
    let wheel = entity.clone();
    let area = div()
        .id("kg-canvas")
        .relative()
        .size_full()
        .overflow_hidden()
        .cursor(cursor)
        .on_mouse_down(move |ev, win, app| {
            if ev.button != MouseButton::Left {
                return false;
            }
            win.blur();
            down.update(app, |v, cx| {
                let scene = v.graph_scene();
                let double = ev.click_count == 2;
                match v
                    .knowledge_graph
                    .hit(&scene, ev.position)
                    .filter(|_| double)
                {
                    Some(node) => v.knowledge_graph.focus(&scene, node),
                    None => v.knowledge_graph.pointer_down(ev.position),
                }
                cx.notify();
            });
            true
        })
        .on_scroll_wheel(move |ev, _, app| {
            let delta = Point2D::new(ev.delta_x, ev.delta_y);
            if !delta.is_finite() || delta == Point2D::ZERO {
                return false;
            }
            wheel.update(app, |v, cx| {
                if ev
                    .modifiers
                    .intersects(Modifiers::CONTROL | Modifiers::META)
                {
                    let factor = (ev.delta_y * 0.01).clamp(-0.5, 0.5).exp();
                    v.knowledge_graph.zoom_by(factor, Some(ev.position));
                } else {
                    v.knowledge_graph.pan_by(delta);
                }
                cx.notify();
            });
            true
        });
    let area = pointer_tracking(area, entity.clone()).child(canvas);
    if !dragging {
        return area;
    }
    // While panning, keep receiving the pointer outside the canvas and over its controls.
    let everywhere = div()
        .id("kg-drag-capture")
        .size_full()
        .cursor(CursorStyle::Grabbing)
        .block_mouse();
    area.child(
        deferred(pointer_tracking(everywhere, entity))
            .with_priority(100)
            .with_bounds(Rect::xywh(-10_000.0, -10_000.0, 30_000.0, 30_000.0)),
    )
}

fn pointer_tracking(area: Div, entity: Entity<OpenLarkAppView>) -> Div {
    let moved = entity.clone();
    area.on_mouse_move(move |ev, _, app| {
        moved.update(app, |v, cx| {
            let scene = v.graph_scene();
            let changed = v.knowledge_graph.pointer_move(&scene, ev.position);
            if changed {
                cx.notify();
            }
            changed
        })
    })
    .on_mouse_up(move |ev, _, app| {
        ev.button == MouseButton::Left
            && entity.update(app, |v, cx| {
                let scene = v.graph_scene();
                v.knowledge_graph.pointer_up(&scene, ev.position);
                cx.notify();
                true
            })
    })
}

struct GraphCanvas {
    scene: Rc<GraphScene>,
    visible: Vec<bool>,
    lit: Option<Vec<bool>>,
    focus: Option<usize>,
    selected: Option<usize>,
    manual: Option<OpCanvasTransform>,
    theme: OpenLarkTheme,
}

impl GraphCanvas {
    fn fit(&self, size: Point2D) -> OpCanvasTransform {
        let layout = &self.scene.layout;
        let (mut lo, mut hi) = (
            Point2D::new(f32::MAX, f32::MAX),
            Point2D::new(f32::MIN, f32::MIN),
        );
        let mut grow = |x: f32, y: f32, r: f32| {
            lo = Point2D::new(lo.x.min(x - r), lo.y.min(y - r));
            hi = Point2D::new(hi.x.max(x + r), hi.y.max(y + r));
        };
        for (p, _) in layout.nodes.iter().zip(&self.visible).filter(|(_, v)| **v) {
            grow(p.x, p.y, p.radius);
        }
        if lo.x > hi.x {
            return OpCanvasTransform {
                zoom: 1.0,
                pan: Point2D::ZERO,
            };
        }
        // Labels hang below and stick out sideways.
        let pad = Point2D::new(64.0, 44.0);
        let (w, h) = ((hi.x - lo.x).max(1.0), (hi.y - lo.y).max(1.0));
        let zoom = ((size.x - pad.x * 2.0) / w)
            .min((size.y - pad.y * 2.0) / h)
            .clamp(MIN_ZOOM, 1.5f32.min(MAX_ZOOM));
        OpCanvasTransform {
            zoom,
            pan: Point2D::new(
                (size.x - w * zoom) / 2.0 - lo.x * zoom,
                (size.y - h * zoom) / 2.0 - lo.y * zoom,
            ),
        }
    }

    /// Distance from a node to its label: a hub's label hangs below its whole cluster.
    fn label_offset(&self, i: usize) -> f32 {
        let own = self.scene.layout.nodes[i].radius;
        let clusters = &self.scene.layout.clusters;
        clusters
            .iter()
            .find(|c| c.hub == i && self.has_leaves(i))
            .map_or(own, |c| c.radius)
    }

    fn has_leaves(&self, hub: usize) -> bool {
        let nodes = &self.scene.layout.nodes;
        (0..nodes.len()).any(|i| nodes[i].hub == hub && i != hub && self.visible[i])
    }

    fn is_lit(&self, i: usize) -> bool {
        self.lit.as_ref().is_none_or(|l| l[i])
    }

    fn paint_edges(&self, painter: &mut dyn Painter, at: &dyn Fn(usize) -> Point2D, zoom: f32) {
        let dark = is_dark(self.theme);
        let idle = self.theme.kit.text_muted;
        let strength = if dark { 0.42 } else { 0.38 };
        for e in &self.scene.edges {
            if !e.structural || !self.visible[e.from] || !self.visible[e.to] {
                continue;
            }
            if self.focus.is_some_and(|f| f == e.from || f == e.to) {
                continue;
            }
            let color = match e.relation {
                KgRelation::Implements => kind_color(KgNodeKind::Concept, dark),
                _ => idle,
            };
            let alpha = if self.lit.is_some() { 0.10 } else { strength };
            let width = (0.8 + (e.weight as f32 + 1.0).log2() * 0.3) * zoom.clamp(0.7, 1.4);
            painter.stroke_polyline(&curve(at(e.from), at(e.to)), color.with_alpha(alpha), width);
        }
        let Some(f) = self.focus else { return };
        for &i in &self.scene.touching[f] {
            let e = self.scene.edges[i];
            if !self.visible[e.from] || !self.visible[e.to] {
                continue;
            }
            let other = self.scene.other_end(i, f);
            // The disc already says what a module contains.
            if self.scene.layout.nodes[other].hub == f {
                continue;
            }
            let color = kind_color(self.scene.graph.nodes[other].kind, dark);
            let points = curve(at(e.from), at(e.to));
            let width = (1.2 + (e.weight as f32 + 1.0).log2() * 0.35) * zoom.clamp(0.8, 1.4);
            if !e.structural && is_hub(self.scene.graph.nodes[f].kind) {
                // Each symbol a module uses: telling as a bundle, too many to stand out.
                painter.stroke_polyline(&points, color.with_alpha(0.28), 1.0);
                continue;
            }
            painter.stroke_polyline(&points, color.with_alpha(0.85), width);
            let tip = self.scene.layout.nodes[e.to].radius * zoom + 2.0;
            arrow_head(painter, &points, tip, color.with_alpha(0.95));
        }
    }

    fn paint_node(&self, painter: &mut dyn Painter, i: usize, c: Point2D, r: f32) {
        let kind = self.scene.graph.nodes[i].kind;
        let mut color = kind_color(kind, is_dark(self.theme));
        if !self.is_lit(i) {
            color = color.with_alpha(0.18);
        }
        let ring = if is_hub(kind) { 2.0 } else { 1.0 };
        if self.is_lit(i) && r > 2.5 {
            shape(painter, kind, c, r + ring, self.theme.canvas_bg);
        }
        shape(painter, kind, c, r, color);
        if self.selected == Some(i) {
            let accent = self.theme.kit.accent;
            let o = r + 5.0;
            painter.fill_round_rect(square(c, o + 3.0), o + 3.0, accent.with_alpha(0.16));
            painter.stroke_round_rect(square(c, o), o, accent, 2.0);
            shape(painter, kind, c, r, color);
        }
    }

    /// Labels in order of importance, each only where it does not cover an earlier one.
    fn paint_labels(
        &self,
        painter: &mut dyn Painter,
        bounds: Rect,
        at: &dyn Fn(usize) -> Point2D,
        zoom: f32,
    ) {
        let mut taken: Vec<Rect> = Vec::new();
        let hubs: Vec<(usize, Rect)> = (0..self.visible.len())
            .filter(|&i| {
                self.visible[i] && self.is_lit(i) && is_hub(self.scene.graph.nodes[i].kind)
            })
            .map(|i| (i, square(at(i), self.scene.layout.nodes[i].radius * zoom)))
            .collect();
        let first = self.focus.into_iter().chain(self.selected);
        let rest = self.scene.by_degree.iter().copied();
        for i in first.chain(rest.filter(|&i| Some(i) != self.focus && Some(i) != self.selected)) {
            let node = &self.scene.graph.nodes[i];
            let hub = is_hub(node.kind);
            let emphasized = self.lit.is_some() && self.is_lit(i);
            if !self.visible[i] || !self.is_lit(i) || !(hub || emphasized || zoom > 1.7) {
                continue;
            }
            let c = at(i);
            if !contains(bounds, c) {
                continue;
            }
            let size = if hub { 12.0 } else { 11.0 };
            let weight = if hub { 600 } else { 500 };
            let label = short(&node.label, 34);
            let w = painter.measure_text_family_styled(&label, size, FONT, weight, false);
            let y = c.y + self.label_offset(i) * zoom + 4.0;
            let rect = Rect::xywh(c.x - w / 2.0 - 4.0, y, w + 8.0, size + 5.0);
            let forced = Some(i) == self.focus;
            let covers_hub = || hubs.iter().any(|&(h, core)| h != i && overlap(core, rect));
            if !forced && (taken.iter().any(|t| overlap(*t, rect)) || covers_hub()) {
                continue;
            }
            taken.push(rect);
            painter.fill_round_rect(rect, 4.0, self.theme.canvas_bg.with_alpha(0.82));
            let ink = if hub || forced {
                self.theme.kit.text_primary
            } else {
                self.theme.kit.text_secondary
            };
            let layout = TextLayout::single_run(&label, FONT, size, ink.to_jian(), Point2D::ZERO)
                .with_font_weight(weight);
            painter.draw_text(&layout, Point2D::new(rect.origin.x + 4.0, y + 1.0));
        }
    }
}

impl Element for GraphCanvas {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("kg-map".into())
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
        let view = self.manual.unwrap_or_else(|| self.fit(bounds.size));
        record_canvas_geometry(CANVAS_KEY, bounds, view);
        let scene = self.scene.clone();
        let zoom = view.zoom;
        let at = |i: usize| {
            let p = scene.layout.nodes[i];
            view.doc_to_screen(bounds.origin, Point2D::new(p.x, p.y))
        };
        painter.save();
        painter.clip_rect(bounds);
        painter.fill_rect(bounds, self.theme.canvas_bg);
        let tint = kind_color(KgNodeKind::Module, is_dark(self.theme));
        for c in &scene.layout.clusters {
            // A disc nobody is left in would only look like a mistake.
            let occupied = self.has_leaves(c.hub);
            if !occupied || !self.visible[c.hub] {
                continue;
            }
            let r = c.radius * zoom;
            let disc = square(at(c.hub), r);
            painter.fill_round_rect(disc, r, tint.with_alpha(0.06));
            painter.stroke_round_rect(disc, r, tint.with_alpha(0.16), 1.0);
        }
        self.paint_edges(painter, &at, zoom);
        // Hubs last, so nothing covers them.
        for &i in scene.by_degree.iter().rev().filter(|&&i| self.visible[i]) {
            let r = (scene.layout.nodes[i].radius * zoom).max(1.2);
            let c = at(i);
            if contains(grown(bounds, r + 10.0), c) {
                self.paint_node(painter, i, c, r);
            }
        }
        self.paint_labels(painter, bounds, &at, zoom);
        painter.restore();
    }
}

impl IntoElement for GraphCanvas {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

fn shape(painter: &mut dyn Painter, kind: KgNodeKind, c: Point2D, r: f32, color: Color) {
    if kind == KgNodeKind::Concept {
        let r = r * 1.15;
        painter.fill_svg_path_in_rect("M12 0L24 12L12 24L0 12Z", square(c, r), color);
    } else if is_square(kind) {
        let r = r * 0.92;
        painter.fill_round_rect(square(c, r), r * 0.35, color);
    } else {
        painter.fill_round_rect(square(c, r), r, color);
    }
}

fn square(c: Point2D, r: f32) -> Rect {
    Rect::xywh(c.x - r, c.y - r, r * 2.0, r * 2.0)
}

fn grown(r: Rect, by: f32) -> Rect {
    Rect::xywh(
        r.origin.x - by,
        r.origin.y - by,
        r.size.x + by * 2.0,
        r.size.y + by * 2.0,
    )
}

fn contains(r: Rect, p: Point2D) -> bool {
    p.x >= r.origin.x
        && p.y >= r.origin.y
        && p.x <= r.origin.x + r.size.x
        && p.y <= r.origin.y + r.size.y
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.origin.x < b.origin.x + b.size.x
        && b.origin.x < a.origin.x + a.size.x
        && a.origin.y < b.origin.y + b.size.y
        && b.origin.y < a.origin.y + a.size.y
}

fn short(label: &str, max: usize) -> String {
    if label.chars().count() <= max {
        return label.to_string();
    }
    let mut s: String = label.chars().take(max - 1).collect();
    s.push('…');
    s
}

/// A slight arc, so edges in both directions between two nodes stay apart.
fn curve(a: Point2D, b: Point2D) -> Vec<Point2D> {
    const STEPS: usize = 14;
    let mid = (a + b) * 0.5 + Point2D::new(a.y - b.y, b.x - a.x) * 0.1;
    (0..=STEPS)
        .map(|i| {
            let t = i as f32 / STEPS as f32;
            a * ((1.0 - t) * (1.0 - t)) + mid * (2.0 * t * (1.0 - t)) + b * (t * t)
        })
        .collect()
}

/// An arrow head on `line`, stopping `gap` before its end.
fn arrow_head(painter: &mut dyn Painter, line: &[Point2D], gap: f32, color: Color) {
    let end = line[line.len() - 1];
    let from = line
        .iter()
        .rev()
        .copied()
        .find(|p| (*p - end).x.hypot((*p - end).y) > gap + 7.0);
    let Some(from) = from else { return };
    let d = end - from;
    let len = d.x.hypot(d.y);
    let u = d * (1.0 / len);
    let tip = end - u * gap;
    let side = Point2D::new(-u.y, u.x) * 3.6;
    let back = tip - u * 7.0;
    painter.stroke_polyline(&[back + side, tip, back - side], color, 1.6);
}
