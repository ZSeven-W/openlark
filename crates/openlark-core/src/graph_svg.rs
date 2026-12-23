//! Static SVG rendering of the clustered knowledge-graph map.

use std::fmt::Write;

use crate::graph_layout::{cluster_layout, is_hub, resolved_edges};
use crate::llm_wiki::{CodeKnowledgeGraph, KgNodeKind, KgRelation};

const PAD: f32 = 56.0;
const LEGEND_H: f32 = 44.0;

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn render(graph: &CodeKnowledgeGraph) -> String {
    let layout = cluster_layout(graph);
    let (mut x0, mut y0, mut x1, mut y1) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut grow = |x: f32, y: f32, rx: f32, ry: f32| {
        x0 = x0.min(x - rx);
        y0 = y0.min(y - ry);
        x1 = x1.max(x + rx);
        y1 = y1.max(y + ry);
    };
    for (n, p) in graph.nodes.iter().zip(&layout.nodes) {
        let half_label = if is_hub(n.kind) {
            n.label.chars().count() as f32 * 3.8
        } else {
            0.0
        };
        grow(p.x, p.y, p.radius.max(half_label), p.radius + 20.0);
    }
    for c in &layout.clusters {
        let p = layout.nodes[c.hub];
        grow(p.x, p.y, c.radius, c.radius + 20.0);
    }
    let (x, y) = (x0 - PAD, y0 - PAD);
    let (w, h) = (x1 - x0 + PAD * 2.0, y1 - y0 + PAD * 2.0 + LEGEND_H);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{x:.0} {y:.0} {w:.0} {h:.0}\" width=\"{w:.0}\" height=\"{h:.0}\" font-family=\"-apple-system,'Segoe UI','PingFang SC','Noto Sans SC',sans-serif\"><title>{}</title><rect x=\"{x:.0}\" y=\"{y:.0}\" width=\"{w:.0}\" height=\"{h:.0}\" fill=\"#ffffff\"/>",
        escape(&graph.name)
    );
    for c in &layout.clusters {
        let p = layout.nodes[c.hub];
        let _ = write!(
            out,
            "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{:.1}\" fill=\"#257DE0\" fill-opacity=\".05\" stroke=\"#257DE0\" stroke-opacity=\".16\"/>",
            p.x, p.y, c.radius
        );
    }
    for (a, b, i) in resolved_edges(graph) {
        let e = &graph.edges[i];
        let hubs = is_hub(graph.nodes[a].kind) && is_hub(graph.nodes[b].kind);
        // Ownership shows as the disc, and a module using a symbol also depends on its module.
        if a == b || !hubs {
            continue;
        }
        let (p, q) = (layout.nodes[a], layout.nodes[b]);
        let (mx, my) = ((p.x + q.x) / 2.0, (p.y + q.y) / 2.0);
        let (cx, cy) = (mx - (q.y - p.y) * 0.1, my + (q.x - p.x) * 0.1);
        let (color, opacity) = match e.relation {
            KgRelation::DependsOn => ("#5C6470", 0.45),
            KgRelation::Implements => ("#6A4CE2", 0.3),
            _ => ("#8A919C", 0.22),
        };
        let _ = write!(
            out,
            "<path d=\"M{:.1} {:.1}Q{cx:.1} {cy:.1} {:.1} {:.1}\" fill=\"none\" stroke=\"{color}\" stroke-opacity=\"{opacity}\" stroke-width=\"{:.1}\"/>",
            p.x, p.y, q.x, q.y,
            1.0 + (e.weight as f32 + 1.0).log2() * 0.35
        );
    }
    for (n, p) in graph.nodes.iter().zip(&layout.nodes) {
        let (r, color) = (p.radius, n.kind.color_hex());
        let _ = match n.kind {
            KgNodeKind::Concept => write!(
                out,
                "<path d=\"M{x:.1} {t:.1}L{e:.1} {y:.1}L{x:.1} {b:.1}L{w:.1} {y:.1}Z\" fill=\"{color}\" stroke=\"#fff\" stroke-width=\"2\">",
                x = p.x, y = p.y, t = p.y - r, b = p.y + r, e = p.x + r, w = p.x - r
            )
            .and_then(|_| write!(out, "<title>{}</title></path>", escape(&n.label))),
            _ => write!(
                out,
                "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{r:.1}\" fill=\"{color}\" stroke=\"#fff\" stroke-width=\"{}\"><title>{}</title></circle>",
                p.x, p.y,
                if is_hub(n.kind) { 2.0 } else { 0.8 },
                escape(&n.label)
            ),
        };
    }
    let below = |i: usize| {
        let cluster = layout.clusters.iter().find(|c| c.hub == i);
        cluster.map_or(layout.nodes[i].radius, |c| c.radius)
    };
    for (i, (n, p)) in graph.nodes.iter().zip(&layout.nodes).enumerate() {
        if !is_hub(n.kind) {
            continue;
        }
        let _ = write!(
            out,
            "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"12\" font-weight=\"600\" fill=\"#1F2329\" stroke=\"#fff\" stroke-width=\"3\" paint-order=\"stroke\">{}</text>",
            p.x,
            p.y + below(i) + 14.0,
            escape(&n.label)
        );
    }
    let mut kinds: Vec<KgNodeKind> = Vec::new();
    for n in &graph.nodes {
        if !kinds.contains(&n.kind) {
            kinds.push(n.kind);
        }
    }
    kinds.sort_by_key(|k| k.rank());
    let mut lx = x + PAD;
    let ly = y + h - LEGEND_H / 2.0;
    for k in kinds {
        let label = k.as_str().replace('_', " ");
        let _ = write!(
            out,
            "<circle cx=\"{lx:.0}\" cy=\"{ly:.0}\" r=\"5\" fill=\"{}\"/><text x=\"{:.0}\" y=\"{:.0}\" font-size=\"12\" fill=\"#646A73\">{label}</text>",
            k.color_hex(),
            lx + 10.0,
            ly + 4.0
        );
        lx += 34.0 + label.len() as f32 * 7.0;
    }
    out.push_str("</svg>");
    out
}
