//! Deterministic, bounded neighborhood. Text rows below remain available to
//! keyboard users and expose every relation, including nodes outside the map.
use super::*;
use jian_ui::{LayoutId, Length, Painter, Style};
use jian_widgets::TextLayout;
use openlark_core::knowledge::graph::Edge;
use std::rc::Rc;

struct Node {
    id: u64,
    label: String,
    ink: Color,
    point: Point2D,
}
struct Diagram {
    nodes: Rc<Vec<Node>>,
    paths: Vec<(usize, usize, Color)>,
    height: f32,
    theme: OpenLarkTheme,
}
fn center(node: &Node, bounds: Rect) -> Point2D {
    bounds.origin + node.point * bounds.size
}

pub(super) fn render(ui: &Frame<'_>, edges: &[&Edge]) -> Div {
    let wide = ui.width > 440.;
    let cap = if wide { 10 } else { 6 };
    let mut ids = vec![(ui.id, ui.theme.kit.accent)];
    for e in edges {
        let ink = network::relation(ui, e.kind).1;
        for id in [e.from, e.to] {
            if ids.len() <= cap && !ids.iter().any(|(old, _)| *old == id) {
                ids.push((id, ink));
            }
        }
    }
    let n = ids.len() - 1;
    let height = if n > 6 { 300. } else { 218. };
    let left = n.div_ceil(2);
    let nodes = Rc::new(
        ids.into_iter()
            .enumerate()
            .map(|(i, (id, ink))| {
                let point = if i == 0 {
                    Point2D::new(0.5, 0.5)
                } else {
                    let (x, row, count) = if i <= left {
                        (0.18, i - 1, left)
                    } else {
                        (0.82, i - 1 - left, n - left)
                    };
                    Point2D::new(x, (row as f32 + 0.5) / count as f32)
                };
                let title = &ui.index.pages[&id].meta.title;
                let clipped = if wide {
                    ((ui.width - 80.) / 55.).clamp(5., 14.) as usize
                } else {
                    3
                };
                Node {
                    id,
                    ink,
                    point,
                    label: short(title, clipped),
                }
            })
            .collect::<Vec<_>>(),
    );
    let mut paths = vec![];
    for e in edges {
        let pos = |id: u64| nodes.iter().position(|n| n.id == id);
        if let (Some(a), Some(b)) = (pos(e.from), pos(e.to)) {
            paths.push((a, b, network::relation(ui, e.kind).1));
        }
    }
    let targets = nodes.clone();
    let entity = ui.e.clone();
    div()
        .id("knowledge-diagram")
        .w_full()
        .h(height)
        .rounded(10.)
        .overflow_hidden()
        .bg(ui.theme.canvas_bg)
        .cursor_pointer()
        .on_click(move |e, win, app| {
            let Some(bounds) = win.element_bounds(&"knowledge-diagram".into()) else {
                return;
            };
            let point = e.position;
            if let Some(found) = targets.iter().find(|n| {
                let d = (center(n, bounds) - point).abs();
                d.x < bounds.size.x * 0.145 && d.y < 23.
            }) {
                entity.update(app, |v, c| select(v, found.id, c));
            }
        })
        .child(Diagram {
            nodes,
            paths,
            height,
            theme: ui.theme,
        })
}

impl Element for Diagram {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&ElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            width: Length::Percent(1.),
            height: Length::Px(self.height),
            flex_shrink: 0.,
            ..Default::default()
        };
        (window.request_layout(style.to_taffy_style(), &[]), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&ElementId>,
        _: Rect,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
    fn paint(
        &mut self,
        _: Option<&ElementId>,
        bounds: Rect,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
        painter: &mut dyn Painter,
    ) {
        for &(i, j, color) in &self.paths {
            let a = center(&self.nodes[i], bounds);
            let b = center(&self.nodes[j], bounds);
            let mid = (a + b) / 2.;
            let dir = (b - a).normalize_or_zero();
            let n = Point2D::new(-dir.y, dir.x);
            painter.stroke_polyline(&[a, b], color.with_alpha(0.56), 1.5);
            painter.stroke_polyline(
                &[mid - dir * 5. + n * 3., mid, mid - dir * 5. - n * 3.],
                color,
                1.5,
            );
        }
        for (i, node) in self.nodes.iter().enumerate() {
            let c = center(node, bounds);
            let ink = if i == 0 {
                Color::WHITE
            } else {
                self.theme.kit.text_primary
            };
            let label = &node.label;
            let w = painter.measure_text_family_styled(label, 12., "sans-serif", 550, false);
            let rect = Rect::xywh(c.x - w / 2. - 10., c.y - 15., w + 20., 30.);
            painter.fill_round_rect(rect, 8., self.theme.kit.surface);
            painter.fill_round_rect(
                rect,
                8.,
                if i == 0 {
                    node.ink
                } else {
                    node.ink.with_alpha(0.15)
                },
            );
            let layout =
                TextLayout::single_run(label, "sans-serif", 12., ink.to_jian(), Point2D::ZERO)
                    .with_font_weight(550);
            painter.draw_text(&layout, Point2D::new(c.x - w / 2., c.y - 8.));
        }
    }
}
impl IntoElement for Diagram {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
