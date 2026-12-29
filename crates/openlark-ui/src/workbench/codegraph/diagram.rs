//! Bounded, interactive local graph. Detailed rows below expose long names,
//! accessible controls and source lines for all edges including clipped ones.
use super::*;
use jian_ui::{LayoutId, Length, Painter, Style};
use jian_widgets::TextLayout;
use std::rc::Rc;

struct Card {
    id: usize,
    at: Point2D,
    width: f32,
    title: String,
    kind: String,
    active: bool,
}
impl Card {
    fn center(&self, bounds: Rect) -> Point2D {
        bounds.origin + Point2D::new(self.at.x * bounds.size.x, self.at.y)
    }
}
struct Segment {
    a: usize,
    b: usize,
    guess: bool,
}
struct Canvas {
    nodes: Rc<Vec<Card>>,
    arrows: Vec<Segment>,
    t: OpenLarkTheme,
    height: f32,
}

fn card(ui: &Ui<'_>, id: usize, x: f32, y: f32, w: f32) -> Card {
    let n = &ui.graph.nodes[id];
    let limit = ((w - 20.) / 12.).max(3.) as usize;
    let name = if n.kind == Kind::File {
        n.label.rsplit('/').next().unwrap_or(&n.label)
    } else {
        &n.label
    };
    Card {
        id,
        at: Point2D::new(x, y),
        width: w,
        title: truncate(name, limit),
        kind: truncate(ui.kind(n.kind), limit + 3),
        active: id == ui.s.selected,
    }
}

pub(super) fn render(ui: &Ui<'_>, links: &[usize]) -> Div {
    let s = ui.s;
    let mut neighbors = Vec::new();
    for &id in links {
        let node = ui.graph.edges[id].other(s.selected);
        if !neighbors.contains(&node) && neighbors.len() < 6 {
            neighbors.push(node)
        }
    }
    let rows = neighbors.len().div_ceil(2).max(1);
    let wide = ui.width >= 550.;
    let w = (ui.width * if wide { 0.255 } else { 0.425 }).min(210.);
    let height = if wide {
        rows as f32 * 76. + 34.
    } else {
        90. + rows as f32 * 70.
    };
    let mut nodes = vec![card(
        ui,
        s.selected,
        0.5,
        if wide { height / 2. } else { 38. },
        w,
    )];
    for (i, &id) in neighbors.iter().enumerate() {
        let col = if wide { 0.17 } else { 0.255 };
        let y = if wide {
            55. + (i / 2) as f32 * 76.
        } else {
            117. + (i / 2) as f32 * 70.
        };
        nodes.push(card(
            ui,
            id,
            if i.is_multiple_of(2) { col } else { 1. - col },
            y,
            w,
        ));
    }
    canvas(ui, nodes, links, height)
}

pub(super) fn render_path(ui: &Ui<'_>, start: usize, path: &[usize]) -> Div {
    let cols = ((ui.width / 195.).floor() as usize).clamp(1, 5);
    let count = (path.len() + 1).min(17);
    let rows = count.div_ceil(cols);
    let mut nodes = Vec::new();
    let mut current = start;
    for i in 0..count {
        if i > 0 {
            current = ui.graph.edges[path[i - 1]].other(current)
        }
        let col = if (i / cols).is_multiple_of(2) {
            i % cols
        } else {
            cols - 1 - i % cols
        };
        nodes.push(card(
            ui,
            current,
            (col as f32 + 0.5) / cols as f32,
            42. + (i / cols) as f32 * 78.,
            (ui.width / cols as f32 - 50.).max(90.),
        ));
    }
    canvas(ui, nodes, path, rows as f32 * 78. + 10.)
}
fn canvas(ui: &Ui<'_>, nodes: Vec<Card>, links: &[usize], height: f32) -> Div {
    let mut arrows = Vec::new();
    for &index in links {
        let link = &ui.graph.edges[index];
        let coord = |id| nodes.iter().position(|n| n.id == id);
        if let (Some(a), Some(b)) = (coord(link.from), coord(link.to)) {
            if !arrows.iter().any(|x: &Segment| x.a == a && x.b == b) {
                arrows.push(Segment {
                    a,
                    b,
                    guess: link.inferred,
                });
            }
        }
    }
    let nodes = Rc::new(nodes);
    let targets = nodes.clone();
    let go = ui.e.clone();
    div()
        .id("cg-graph")
        .w_full()
        .h(height)
        .rounded(12.)
        .overflow_hidden()
        .bg(ui.theme.surface_subtle)
        .border_1()
        .border_color(ui.theme.border_subtle)
        .cursor_pointer()
        .on_click(move |event, window, app| {
            let Some(bounds) = window.element_bounds(&"cg-graph".into()) else {
                return;
            };
            if let Some(n) = targets.iter().find(|n| {
                let delta = (n.center(bounds) - event.position).abs();
                delta.x <= n.width / 2. && delta.y <= 26.
            }) {
                go.update(app, |v, c| {
                    select(v, n.id);
                    c.notify()
                });
            }
        })
        .child(Canvas {
            nodes,
            arrows,
            t: ui.theme,
            height,
        })
}

impl Element for Canvas {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&ElementId>,
        win: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            width: Length::Percent(1.),
            height: Length::Px(self.height),
            flex_shrink: 0.,
            ..Default::default()
        };
        (win.request_layout(style.to_taffy_style(), &[]), ())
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
        let t = self.t;
        for seg in &self.arrows {
            let from = self.nodes[seg.a].center(bounds);
            let to = self.nodes[seg.b].center(bounds);
            let dir = (to - from).normalize_or_zero();
            let normal = Point2D::new(-dir.y, dir.x);
            let mid = (from + to) * 0.5;
            let ink = if seg.guess { t.peer_3 } else { t.kit.accent };
            painter.stroke_polyline(&[from, to], ink.with_alpha(0.44), 1.55);
            painter.stroke_polyline(
                &[
                    mid - dir * 4. + normal * 3.,
                    mid + dir * 2.,
                    mid - dir * 4. - normal * 3.,
                ],
                ink,
                1.7,
            );
        }
        for n in self.nodes.iter() {
            let c = n.center(bounds);
            let x = c.x - n.width / 2.;
            let fill = if n.active {
                t.kit.accent
            } else {
                t.kit.surface
            };
            painter.fill_round_rect(
                Rect::xywh(x - 1., c.y - 25., n.width + 2., 52.),
                9.,
                if n.active { t.kit.accent } else { t.kit.border },
            );
            painter.fill_round_rect(Rect::xywh(x, c.y - 24., n.width, 50.), 8., fill);
            for (label, sz, y, ink, weight) in [
                (
                    &n.title,
                    13.,
                    -16.,
                    if n.active {
                        Color::WHITE
                    } else {
                        t.kit.text_primary
                    },
                    620,
                ),
                (
                    &n.kind,
                    11.,
                    2.,
                    if n.active {
                        Color::WHITE.with_alpha(0.84)
                    } else {
                        t.kit.text_secondary
                    },
                    450,
                ),
            ] {
                let w = painter.measure_text_family_styled(label, sz, "sans-serif", weight, false);
                let line =
                    TextLayout::single_run(label, "sans-serif", sz, ink.to_jian(), Point2D::ZERO)
                        .with_font_weight(weight);
                painter.draw_text(&line, Point2D::new(c.x - w / 2., c.y + y));
            }
        }
    }
}
impl IntoElement for Canvas {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
