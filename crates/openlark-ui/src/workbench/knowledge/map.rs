//! Deterministic, bounded neighborhood. Text rows below remain available to
//! keyboard users and expose every relation, including nodes outside the map.
use super::*;
use crate::workbench::codegraph::graph_ink::{self as paint, Glyph, Tile};
use jian_ui::{LayoutId, Length, Painter, Style};
use openlark_core::knowledge::graph::Edge;
use std::rc::Rc;

struct Node {
    id: u64,
    label: String,
    detail: String,
    ink: Color,
    point: Point2D,
}
struct Diagram {
    nodes: Rc<Vec<Node>>,
    paths: Vec<(usize, usize, Color)>,
    height: f32,
    width: f32,
    theme: OpenLarkTheme,
}
fn center(node: &Node, bounds: Rect) -> Point2D {
    bounds.origin + node.point * bounds.size
}

pub(super) fn render(ui: &Frame<'_>, edges: &[&Edge]) -> Div {
    let wide = ui.width > 476.;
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
    let width = ((ui.width - 40.) * if wide { 0.258 } else { 0.415 }).clamp(60., 224.);
    let height = if wide {
        (n.div_ceil(2) as f32 * 72. + 32.).max(190.)
    } else {
        88. + n.div_ceil(2) as f32 * 72.
    };
    let left = n.div_ceil(2);
    let nodes = Rc::new(
        ids.into_iter()
            .enumerate()
            .map(|(i, (id, ink))| {
                let point = if n == 1 && wide {
                    Point2D::new(if i == 0 { 0.3 } else { 0.7 }, 0.5)
                } else if !wide {
                    if i == 0 {
                        Point2D::new(0.5, 40. / height)
                    } else {
                        Point2D::new(
                            if i.is_multiple_of(2) { 0.745 } else { 0.255 },
                            (116. + ((i - 1) / 2) as f32 * 72.) / height,
                        )
                    }
                } else if i == 0 {
                    Point2D::new(0.5, 0.5)
                } else {
                    let (x, row, count) = if i <= left {
                        (0.17, i - 1, left)
                    } else {
                        (0.83, i - 1 - left, n - left)
                    };
                    Point2D::new(x, (row as f32 + 0.5) / count as f32)
                };
                let title = &ui.index.pages[&id].meta.title;
                let degree = edges
                    .iter()
                    .filter(|edge| edge.from == id || edge.to == id)
                    .count();
                let kind = if i == 0 {
                    ui.l("当前笔记", "Current note")
                } else {
                    ui.l("关联", "Links")
                };
                Node {
                    id,
                    ink,
                    point,
                    label: short(title, 85),
                    detail: format!("{kind}  ·  {degree}"),
                }
            })
            .collect::<Vec<_>>(),
    );
    let mut paths = vec![];
    for e in edges {
        let pos = |id: u64| nodes.iter().position(|n| n.id == id);
        if let (Some(a), Some(b)) = (pos(e.from), pos(e.to)) {
            if a != b && !paths.iter().any(|&(x, y, _)| x == a && y == b) {
                paths.push((a, b, network::relation(ui, e.kind).1));
            }
        }
    }
    let targets = nodes.clone();
    let entity = ui.e.clone();
    div()
        .id("knowledge-diagram")
        .w_full()
        .h(height)
        .rounded(12.)
        .border_1()
        .border_color(ui.theme.kit.border)
        .overflow_hidden()
        .bg(ui.theme.surface_subtle)
        .cursor_pointer()
        .on_click(move |e, win, app| {
            let Some(bounds) = win.element_bounds(&"knowledge-diagram".into()) else {
                return;
            };
            let point = e.position;
            if let Some(found) = targets.iter().find(|n| {
                let d = (center(n, bounds) - point).abs();
                d.x <= width / 2. && d.y <= 26.
            }) {
                entity.update(app, |v, c| select(v, found.id, c));
            }
        })
        .child(Diagram {
            nodes,
            paths,
            height,
            width,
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
        paint::grid(painter, bounds, self.theme);
        for &(i, j, color) in &self.paths {
            paint::wire(
                painter,
                center(&self.nodes[i], bounds),
                center(&self.nodes[j], bounds),
                self.width / 2.,
                color,
                false,
            );
        }
        for (i, n) in self.nodes.iter().enumerate() {
            paint::tile(
                painter,
                self.theme,
                center(n, bounds),
                self.width,
                Tile {
                    title: &n.label,
                    detail: &n.detail,
                    ink: n.ink,
                    selected: i == 0,
                    glyph: Glyph::Note,
                },
            );
        }
    }
}
impl IntoElement for Diagram {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
