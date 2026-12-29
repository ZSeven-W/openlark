//! Bounded, interactive local graph. Detailed rows below expose long names,
//! accessible controls and source lines for all edges including clipped ones.
use super::graph_ink::{self as paint, Glyph, Tile};
use super::*;
use jian_ui::{LayoutId, Length, Painter, Style};
use std::rc::Rc;

struct Card {
    id: usize,
    at: Point2D,
    width: f32,
    title: String,
    kind: String,
    active: bool,
    glyph: Glyph,
    ink: Color,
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
    let limit = 80;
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
        kind: format!("{}  ·  L{}", ui.kind(n.kind), n.line),
        glyph: match n.kind {
            Kind::Test => Glyph::Test,
            Kind::Function | Kind::Implementation | Kind::Type | Kind::Symbol => Glyph::Code,
            _ => Glyph::Note,
        },
        ink: match n.kind {
            Kind::Test => ui.theme.status_done_fg,
            Kind::Function | Kind::Implementation | Kind::Type => ui.theme.kit.accent,
            _ => ui.theme.memory_accent,
        },
        active: id == ui.s.selected,
    }
}

/// An explanatory diagram for the empty state, never part of the index.
pub(super) fn guide(ui: &Ui<'_>) -> Div {
    let t = ui.theme;
    let w = ((ui.width - 48.) * 0.24).min(208.);
    let items = [
        (
            ui.tr("调用方", "Caller"),
            ui.tr("追溯入口", "Trace entry"),
            Glyph::Code,
            t.memory_accent,
        ),
        (
            ui.tr("目标函数", "Function"),
            ui.tr("定位源码", "Open source"),
            Glyph::Code,
            t.kit.accent,
        ),
        (
            ui.tr("回归测试", "Tests"),
            ui.tr("检查测试引用", "Inspect test links"),
            Glyph::Test,
            t.status_done_fg,
        ),
    ];
    let nodes = items
        .into_iter()
        .enumerate()
        .map(|(id, (title, kind, glyph, ink))| Card {
            id,
            title: title.into(),
            kind: kind.into(),
            glyph,
            ink,
            width: w,
            active: id == 1,
            at: Point2D::new(0.17 + id as f32 * 0.33, 62.),
        })
        .collect();
    let arrows = vec![
        Segment {
            a: 0,
            b: 1,
            guess: false,
        },
        Segment {
            a: 2,
            b: 1,
            guess: false,
        },
    ];
    div()
        .w_full()
        .h(124.)
        .overflow_hidden()
        .rounded(10.)
        .bg(t.surface_subtle)
        .child(Canvas {
            nodes: Rc::new(nodes),
            arrows,
            t,
            height: 124.,
        })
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
    let wide = ui.width >= 500.;
    let w = (ui.width * if wide { 0.255 } else { 0.425 }).min(230.);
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
    let count = (path.len() + 1).min(17);
    let cols = ((ui.width / 214.).floor() as usize).clamp(1, 5).min(count);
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
            ((ui.width - 36.) / cols as f32 - 38.).clamp(74., 222.),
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
        .bg(ui.theme.surface_card)
        .border_1()
        .border_color(ui.theme.kit.border)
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
        paint::grid(painter, bounds, t);
        for seg in &self.arrows {
            let a = &self.nodes[seg.a];
            let b = &self.nodes[seg.b];
            let ink = if seg.guess {
                t.status_rev_fg
            } else if a.active {
                b.ink
            } else {
                a.ink
            };
            paint::wire(
                painter,
                a.center(bounds),
                b.center(bounds),
                a.width / 2.,
                ink,
                seg.guess,
            );
        }
        for n in self.nodes.iter() {
            paint::tile(
                painter,
                t,
                n.center(bounds),
                n.width,
                Tile {
                    title: &n.title,
                    detail: &n.kind,
                    ink: n.ink,
                    selected: n.active,
                    glyph: n.glyph,
                },
            );
        }
    }
}
impl IntoElement for Canvas {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
