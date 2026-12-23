//! Deterministic layouts for [`CodeKnowledgeGraph`].
//!
//! [`cluster_layout`] is the interactive map: modules, pages and concepts are placed by their
//! relations, and everything a module owns forms a disc around it. [`layered_columns`] orders
//! hubs left to right by dependency depth for static exports.

use std::collections::{HashMap, HashSet};

use crate::llm_wiki::{CodeKnowledgeGraph, KgNodeKind, KgRelation};

/// Turn between consecutive leaves of a cluster: the golden angle packs a disc evenly.
const GOLDEN_ANGLE: f32 = 2.399_963;
const LEAF_SPACING: f32 = 10.5;
const CLUSTER_GAP: f32 = 34.0;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PlacedNode {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    /// Index of the hub whose cluster this node belongs to (itself for hubs).
    pub hub: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cluster {
    /// Node index of the hub in the center.
    pub hub: usize,
    pub radius: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GraphLayout {
    /// Parallel to `graph.nodes`.
    pub nodes: Vec<PlacedNode>,
    pub clusters: Vec<Cluster>,
}

pub fn is_hub(kind: KgNodeKind) -> bool {
    matches!(
        kind,
        KgNodeKind::Module | KgNodeKind::Concept | KgNodeKind::WikiPage
    )
}

/// Edges as node indexes, skipping dangling ones: `(from, to, edge index)`.
pub fn resolved_edges(graph: &CodeKnowledgeGraph) -> Vec<(usize, usize, usize)> {
    let index: HashMap<&str, usize> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    graph
        .edges
        .iter()
        .enumerate()
        .filter_map(|(i, e)| Some((*index.get(e.from.as_str())?, *index.get(e.to.as_str())?, i)))
        .collect()
}

pub fn cluster_layout(graph: &CodeKnowledgeGraph) -> GraphLayout {
    let n = graph.nodes.len();
    let edges = resolved_edges(graph);
    let mut degree = vec![0usize; n];
    let mut owner: Vec<Option<usize>> = vec![None; n];
    for &(a, b, i) in &edges {
        degree[a] += 1;
        degree[b] += 1;
        let relation = graph.edges[i].relation;
        let owns = !matches!(
            relation,
            KgRelation::DependsOn | KgRelation::References | KgRelation::Implements
        );
        if owns && graph.nodes[a].kind == KgNodeKind::Module && !is_hub(graph.nodes[b].kind) {
            owner[b].get_or_insert(a);
        }
    }

    // A leaf nothing owns still has to be somewhere, so it stands on its own.
    let hubs: Vec<usize> = (0..n)
        .filter(|&i| is_hub(graph.nodes[i].kind) || owner[i].is_none())
        .collect();
    let mut leaves: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, o) in owner.iter().enumerate() {
        if let Some(o) = o {
            leaves.entry(*o).or_default().push(i);
        }
    }
    for list in leaves.values_mut() {
        list.sort_by(|&a, &b| {
            let (na, nb) = (&graph.nodes[a], &graph.nodes[b]);
            na.kind
                .rank()
                .cmp(&nb.kind.rank())
                .then(degree[b].cmp(&degree[a]))
                .then_with(|| na.label.cmp(&nb.label))
        });
    }

    let hub_radius: Vec<f32> = hubs
        .iter()
        .map(|&h| (9.0 + (degree[h] as f32).sqrt() * 1.5).min(26.0))
        .collect();
    let extent: Vec<f32> = hubs
        .iter()
        .zip(&hub_radius)
        .map(|(h, r)| match leaves.get(h) {
            Some(l) => leaf_distance(*r, l.len() - 1) + 9.0,
            None => *r,
        })
        .collect();
    let slot: HashMap<usize, usize> = hubs.iter().enumerate().map(|(s, &h)| (h, s)).collect();
    let mut links: HashMap<(usize, usize), f32> = HashMap::new();
    for &(a, b, i) in &edges {
        // A symbol reference pulls the modules on both ends together.
        let a = slot.get(&owner[a].unwrap_or(a)).copied();
        let b = slot.get(&owner[b].unwrap_or(b)).copied();
        if let (Some(a), Some(b)) = (a, b) {
            if a != b {
                let w = links.entry((a.min(b), a.max(b))).or_insert(0.0);
                *w += if graph.edges[i].relation == KgRelation::References {
                    0.15
                } else {
                    1.0
                };
            }
        }
    }
    let mut links: Vec<(usize, usize, f32)> =
        links.into_iter().map(|((a, b), w)| (a, b, w)).collect();
    links.sort_by_key(|l| (l.0, l.1));
    let label_width: Vec<f32> = hubs
        .iter()
        .map(|&h| {
            let units = |c: char| if c.is_ascii() { 7.2 } else { 12.5 };
            graph.nodes[h]
                .label
                .chars()
                .map(units)
                .sum::<f32>()
                .min(260.0)
                + 22.0
        })
        .collect();
    let centers = place_hubs(&extent, &label_width, &links);

    let mut nodes = vec![PlacedNode::default(); n];
    let mut clusters = Vec::new();
    for (s, &h) in hubs.iter().enumerate() {
        let (cx, cy) = centers[s];
        nodes[h] = PlacedNode {
            x: cx,
            y: cy,
            radius: hub_radius[s],
            hub: h,
        };
        let Some(list) = leaves.get(&h) else { continue };
        clusters.push(Cluster {
            hub: h,
            radius: extent[s],
        });
        for (i, &leaf) in list.iter().enumerate() {
            let d = leaf_distance(hub_radius[s], i);
            let angle = i as f32 * GOLDEN_ANGLE;
            nodes[leaf] = PlacedNode {
                x: cx + d * angle.cos(),
                y: cy + d * angle.sin(),
                radius: (3.0 + (degree[leaf].saturating_sub(1) as f32).sqrt() * 0.7).min(5.0),
                hub: h,
            };
        }
    }
    GraphLayout { nodes, clusters }
}

/// Distance of the `i`-th leaf from its hub; equal area per leaf outside the hub's own disc.
fn leaf_distance(hub_radius: f32, i: usize) -> f32 {
    let start = hub_radius + 9.0;
    (start * start + i as f32 * LEAF_SPACING * LEAF_SPACING).sqrt()
}

/// Force-directed placement of discs, followed by overlap removal.
///
/// Hubs without any relation have nothing to be placed by, so they line up in rows underneath.
fn place_hubs(extent: &[f32], label: &[f32], links: &[(usize, usize, f32)]) -> Vec<(f32, f32)> {
    let mut linked = vec![0usize; extent.len()];
    for &(a, b, _) in links {
        linked[a] += 1;
        linked[b] += 1;
    }
    let (joined, alone): (Vec<usize>, Vec<usize>) = (0..extent.len()).partition(|&i| linked[i] > 0);
    let inner: HashMap<usize, usize> = joined.iter().enumerate().map(|(s, &i)| (i, s)).collect();
    let placed = simulate(
        &joined.iter().map(|&i| extent[i]).collect::<Vec<_>>(),
        &joined.iter().map(|&i| linked[i]).collect::<Vec<_>>(),
        &links
            .iter()
            .map(|&(a, b, w)| (inner[&a], inner[&b], w))
            .collect::<Vec<_>>(),
    );
    let mut pos = vec![(0.0f32, 0.0f32); extent.len()];
    let (mut left, mut right, mut bottom) = (0.0f32, 0.0f32, 0.0f32);
    for (&i, &(x, y)) in joined.iter().zip(&placed) {
        pos[i] = (x, y);
        left = left.min(x - extent[i]);
        right = right.max(x + extent[i]);
        bottom = bottom.max(y + extent[i]);
    }
    // The label under a small hub is far wider than the hub itself.
    let need = |i: usize| (extent[i] * 2.0 + CLUSTER_GAP).max(label[i]);
    let total: f32 = alone.iter().map(|&i| need(i)).sum();
    let width = (right - left).max((total * 150.0 * 1.8).sqrt());
    let center = (left + right) / 2.0;
    let mut rest = &alone[..];
    let mut top = bottom
        + if joined.is_empty() {
            0.0
        } else {
            CLUSTER_GAP * 1.5
        };
    while !rest.is_empty() {
        let mut used = 0.0;
        let count = rest
            .iter()
            .take_while(|&&i| {
                used += need(i);
                used <= width
            })
            .count()
            .max(1);
        let (row, tail) = rest.split_at(count);
        let row_width: f32 = row.iter().map(|&i| need(i)).sum();
        let tallest = row.iter().map(|&i| extent[i]).fold(0.0, f32::max);
        let mut x = center - row_width / 2.0;
        for &i in row {
            pos[i] = (x + need(i) / 2.0, top + tallest);
            x += need(i);
        }
        top += tallest * 2.0 + CLUSTER_GAP * 1.4;
        rest = tail;
    }
    pos
}

fn simulate(extent: &[f32], linked: &[usize], links: &[(usize, usize, f32)]) -> Vec<(f32, f32)> {
    let n = extent.len();
    // Best connected hubs start in the middle.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(linked[i]), i));
    let mean = extent.iter().sum::<f32>() / n.max(1) as f32 + CLUSTER_GAP;
    let mut pos = vec![(0.0f32, 0.0f32); n];
    for (rank, &i) in order.iter().enumerate() {
        let d = mean * 1.5 * (rank as f32).sqrt();
        let a = rank as f32 * GOLDEN_ANGLE;
        pos[i] = (d * a.cos() * 1.3, d * a.sin());
    }

    const STEPS: usize = 320;
    for step in 0..STEPS {
        let heat = mean * 0.8 * (1.0 - step as f32 / STEPS as f32) + 0.5;
        let mut force = vec![(0.0f32, 0.0f32); n];
        for a in 0..n {
            for b in a + 1..n {
                let (dx, dy, d) = delta(pos[a], pos[b], a, b);
                let gap = (d - extent[a] - extent[b]).max(8.0);
                if gap > mean * 6.0 {
                    continue;
                }
                let f = (mean * mean * 0.9 / gap).min(mean * 4.0);
                push(&mut force, a, b, dx / d * f, dy / d * f);
            }
        }
        for &(a, b, w) in links {
            let (dx, dy, d) = delta(pos[a], pos[b], a, b);
            let gap = d - extent[a] - extent[b] - CLUSTER_GAP;
            // Otherwise a hub everything depends on would collapse the map onto itself.
            let share = (linked[a].min(linked[b]) as f32).sqrt();
            let f = -gap * w.min(3.0).sqrt() * 0.9 / share;
            push(&mut force, a, b, dx / d * f, dy / d * f);
        }
        for i in 0..n {
            // Screens are wider than tall: hold the map together harder vertically.
            let fx = force[i].0 - pos[i].0 * 0.05;
            let fy = force[i].1 - pos[i].1 * 0.32;
            let len = fx.hypot(fy).max(1e-3);
            let step = len.min(heat);
            pos[i].0 += fx / len * step;
            pos[i].1 += fy / len * step;
        }
    }
    for _ in 0..200 {
        let mut moved = false;
        for a in 0..n {
            for b in a + 1..n {
                let (dx, dy, d) = delta(pos[a], pos[b], a, b);
                let overlap = extent[a] + extent[b] + CLUSTER_GAP - d;
                if overlap > 0.5 {
                    push(
                        &mut pos,
                        a,
                        b,
                        dx / d * overlap * 0.5,
                        dy / d * overlap * 0.5,
                    );
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    pos
}

/// Vector from `b` to `a`; coincident points get an arbitrary but stable direction.
fn delta(pa: (f32, f32), pb: (f32, f32), a: usize, b: usize) -> (f32, f32, f32) {
    let (dx, dy) = (pa.0 - pb.0, pa.1 - pb.1);
    let d = dx.hypot(dy);
    if d > 0.01 {
        return (dx, dy, d);
    }
    let angle = (a * 31 + b * 17) as f32;
    (angle.cos(), angle.sin(), 1.0)
}

fn push(v: &mut [(f32, f32)], a: usize, b: usize, fx: f32, fy: f32) {
    v[a].0 += fx;
    v[a].1 += fy;
    v[b].0 -= fx;
    v[b].1 -= fy;
}

/// Dependency edges that follow from longer dependency chains (`a -> c` next to `a -> b -> c`).
/// Static drawings leave them out: the chain already shows them.
pub fn implied_dependencies(graph: &CodeKnowledgeGraph) -> HashSet<usize> {
    let deps: Vec<(usize, usize, usize)> = resolved_edges(graph)
        .into_iter()
        .filter(|(a, b, i)| a != b && graph.edges[*i].relation == KgRelation::DependsOn)
        .collect();
    let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(a, b, _) in &deps {
        next.entry(a).or_default().push(b);
    }
    let reach = |from: usize| {
        let mut seen = HashSet::new();
        let mut stack = vec![from];
        while let Some(i) = stack.pop() {
            for &j in next.get(&i).into_iter().flatten() {
                if seen.insert(j) {
                    stack.push(j);
                }
            }
        }
        seen
    };
    let reachable: HashMap<usize, HashSet<usize>> = next.keys().map(|&a| (a, reach(a))).collect();
    deps.iter()
        .filter(|&&(a, b, _)| {
            next[&a].iter().any(|&via| {
                // Members of a cycle reach each other, so nothing in it is implied.
                let from_via = reachable.get(&via);
                via != b
                    && from_via.is_some_and(|r| r.contains(&b) && !r.contains(&a))
                    && !reachable.get(&b).is_some_and(|r| r.contains(&via))
            })
        })
        .map(|&(_, _, i)| i)
        .collect()
}

/// Columns of node indexes for a left-to-right drawing: dependents first, what they build on to
/// the right, then one column per remaining kind. Rows follow their neighbors to limit crossings.
pub fn layered_columns(graph: &CodeKnowledgeGraph) -> Vec<Vec<usize>> {
    let edges = resolved_edges(graph);
    let n = graph.nodes.len();
    let is_module = |i: usize| graph.nodes[i].kind == KgNodeKind::Module;
    let deps: Vec<(usize, usize)> = edges
        .iter()
        .filter(|(a, b, i)| {
            graph.edges[*i].relation == KgRelation::DependsOn && is_module(*a) && is_module(*b)
        })
        .map(|&(a, b, _)| (a, b))
        .collect();
    let mut depth = vec![0usize; n];
    // Longest path; bounded so a dependency cycle cannot run away.
    let modules = (0..n).filter(|&i| is_module(i)).count();
    for _ in 0..modules.min(12) {
        for &(a, b) in &deps {
            depth[b] = depth[b].max((depth[a] + 1).min(11));
        }
    }
    let mut columns: Vec<Vec<usize>> = Vec::new();
    let mut slots: Vec<(usize, usize)> = (0..n)
        .map(|i| {
            let kind = graph.nodes[i].kind;
            let column = match kind {
                KgNodeKind::Module => depth[i],
                k => 100 + k.rank(),
            };
            (column, i)
        })
        .collect();
    slots.sort();
    let mut last = None;
    for (column, i) in slots {
        if last != Some(column) {
            columns.push(Vec::new());
            last = Some(column);
        }
        columns.last_mut().expect("pushed").push(i);
    }

    let mut neighbors = vec![Vec::new(); n];
    for &(a, b, _) in &edges {
        neighbors[a].push(b);
        neighbors[b].push(a);
    }
    let mut row = vec![0.0f32; n];
    let settle = |col: &[usize], row: &mut Vec<f32>| {
        for (r, &i) in col.iter().enumerate() {
            row[i] = r as f32 - col.len() as f32 / 2.0;
        }
    };
    for c in &columns {
        settle(c, &mut row);
    }
    for _ in 0..6 {
        for c in columns.iter_mut() {
            let mut keyed: Vec<(f32, usize)> = c
                .iter()
                .map(|&i| {
                    let near = &neighbors[i];
                    let mean = near.iter().map(|&j| row[j]).sum::<f32>() / near.len().max(1) as f32;
                    (if near.is_empty() { row[i] } else { mean }, i)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            *c = keyed.into_iter().map(|k| k.1).collect();
            settle(c, &mut row);
        }
    }
    columns
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm_wiki::KnowledgeGraphNode;

    fn graph() -> CodeKnowledgeGraph {
        let mut g = CodeKnowledgeGraph::new("t", None);
        let mut add = |id: String, kind| {
            g.upsert_node(KnowledgeGraphNode {
                label: id.clone(),
                id,
                kind,
                module: None,
                path: None,
                wiki_slug: None,
                metadata: Default::default(),
            })
        };
        for m in ["app", "core", "util", "lonely"] {
            add(format!("mod:{m}"), KgNodeKind::Module);
        }
        for i in 0..60 {
            add(format!("route:/{i}"), KgNodeKind::Route);
        }
        add("concept:x".into(), KgNodeKind::Concept);
        g.add_edge("mod:app", "mod:core", KgRelation::DependsOn, "");
        g.add_edge("mod:core", "mod:util", KgRelation::DependsOn, "");
        g.add_edge("mod:app", "mod:util", KgRelation::DependsOn, "");
        for i in 0..60 {
            g.add_edge(
                "mod:app",
                format!("route:/{i}"),
                KgRelation::ExposesRoute,
                "",
            );
        }
        g
    }

    #[test]
    fn clusters_never_overlap_and_contain_their_leaves() {
        let g = graph();
        let l = cluster_layout(&g);
        assert_eq!(l, cluster_layout(&g), "deterministic");
        let size = |hub: usize| {
            l.clusters
                .iter()
                .find(|c| c.hub == hub)
                .map_or(l.nodes[hub].radius, |c| c.radius)
        };
        let hubs: Vec<usize> = (0..g.nodes.len())
            .filter(|&i| l.nodes[i].hub == i)
            .collect();
        assert_eq!(hubs.len(), 5);
        for (k, &a) in hubs.iter().enumerate() {
            for &b in &hubs[k + 1..] {
                let d = (l.nodes[a].x - l.nodes[b].x).hypot(l.nodes[a].y - l.nodes[b].y);
                assert!(d >= size(a) + size(b), "{a} and {b} overlap");
            }
        }
        for p in &l.nodes {
            let h = l.nodes[p.hub];
            assert!((p.x - h.x).hypot(p.y - h.y) + p.radius <= size(p.hub) + 0.1);
            assert!(p.x.is_finite() && p.y.is_finite());
        }
    }

    #[test]
    fn columns_follow_dependency_depth() {
        let g = graph();
        let cols = layered_columns(&g);
        let column = |id: &str| {
            let i = g.nodes.iter().position(|n| n.id == id).unwrap();
            cols.iter().position(|c| c.contains(&i)).unwrap()
        };
        assert!(column("mod:app") < column("mod:core") && column("mod:core") < column("mod:util"));
        assert!(column("concept:x") > column("mod:util"));
        assert_eq!(cols.iter().map(Vec::len).sum::<usize>(), g.nodes.len());
    }

    #[test]
    fn only_shortcut_dependencies_are_implied() {
        let g = graph();
        let implied = implied_dependencies(&g);
        let ends: Vec<_> = implied
            .iter()
            .map(|&i| (&*g.edges[i].from, &*g.edges[i].to))
            .collect();
        assert_eq!(ends, [("mod:app", "mod:util")]);
    }

    #[test]
    fn cycles_and_empty_graphs_are_fine() {
        assert!(cluster_layout(&CodeKnowledgeGraph::new("e", None))
            .nodes
            .is_empty());
        let mut g = graph();
        g.add_edge("mod:util", "mod:app", KgRelation::DependsOn, "");
        assert!(layered_columns(&g).len() < 20);
    }
}
