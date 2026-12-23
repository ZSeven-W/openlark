//! A knowledge graph prepared for drawing: positions, resolved edges and adjacency.

use std::collections::HashMap;

use openlark_core::graph_layout::{cluster_layout, is_hub, resolved_edges, GraphLayout};
use openlark_core::llm_wiki::{CodeKnowledgeGraph, KgNodeKind, KgRelation};

/// Legend and palette order. Neighboring entries stay apart for color-blind readers.
pub(super) const KINDS: [KgNodeKind; 10] = [
    KgNodeKind::Module,
    KgNodeKind::Route,
    KgNodeKind::WikiPage,
    KgNodeKind::Table,
    KgNodeKind::McpTool,
    KgNodeKind::EnvVar,
    KgNodeKind::Concept,
    KgNodeKind::CliCommand,
    KgNodeKind::Symbol,
    KgNodeKind::File,
];

#[derive(Debug, Clone, Copy)]
pub(super) struct SceneEdge {
    pub from: usize,
    pub to: usize,
    pub relation: KgRelation,
    pub weight: usize,
    /// Drawn all the time; the others only show around the selected or hovered node.
    pub structural: bool,
}

#[derive(Debug)]
pub struct GraphScene {
    pub(super) graph: CodeKnowledgeGraph,
    pub(super) layout: GraphLayout,
    pub(super) edges: Vec<SceneEdge>,
    /// Edge indexes touching each node.
    pub(super) touching: Vec<Vec<usize>>,
    /// Node indexes, most connected first: the order labels compete for room in.
    pub(super) by_degree: Vec<usize>,
    index: HashMap<String, usize>,
}

impl GraphScene {
    pub fn new(graph: CodeKnowledgeGraph) -> Self {
        let layout = cluster_layout(&graph);
        let mut touching = vec![Vec::new(); graph.nodes.len()];
        let edges: Vec<SceneEdge> = resolved_edges(&graph)
            .into_iter()
            .filter(|(a, b, _)| a != b)
            .enumerate()
            .map(|(at, (from, to, i))| {
                touching[from].push(at);
                touching[to].push(at);
                SceneEdge {
                    from,
                    to,
                    relation: graph.edges[i].relation,
                    weight: graph.edges[i].weight,
                    structural: is_hub(graph.nodes[from].kind) && is_hub(graph.nodes[to].kind),
                }
            })
            .collect();
        let mut by_degree: Vec<usize> = (0..graph.nodes.len()).collect();
        by_degree.sort_by_key(|&i| {
            let hub = is_hub(graph.nodes[i].kind);
            (std::cmp::Reverse((hub, touching[i].len())), i)
        });
        let index = graph
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.clone(), i))
            .collect();
        Self {
            graph,
            layout,
            edges,
            touching,
            by_degree,
            index,
        }
    }

    pub(super) fn find(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    pub(super) fn count(&self, kind: KgNodeKind) -> usize {
        self.graph.nodes.iter().filter(|n| n.kind == kind).count()
    }

    pub(super) fn other_end(&self, edge: usize, node: usize) -> usize {
        let e = &self.edges[edge];
        if e.from == node {
            e.to
        } else {
            e.from
        }
    }

    /// Nodes whose label or path contains `query` (lowercase); label prefixes come first.
    pub(super) fn search(&self, query: &str) -> Vec<usize> {
        let mut hits: Vec<(u8, usize)> = self
            .by_degree
            .iter()
            .filter_map(|&i| {
                let n = &self.graph.nodes[i];
                let label = n.label.to_lowercase();
                let rank = if label.starts_with(query) {
                    0
                } else if label.contains(query) {
                    1
                } else if n
                    .path
                    .as_deref()
                    .is_some_and(|p| p.to_lowercase().contains(query))
                {
                    2
                } else {
                    return None;
                };
                Some((rank, i))
            })
            .collect();
        hits.sort_by_key(|h| h.0);
        hits.into_iter().map(|h| h.1).collect()
    }
}
