//! Karpathy-inspired **LLM-Wiki** three-layer knowledge engine + local codebase
//! reverse-engineering compiler for OpenLark.
//!
//! Architecture:
//! 1. **Layer 1 (`raw/`)**: Immutable source provenance ([`LlmWikiSourceRef`] with FNV-1a
//!    fingerprints, language, and line counts). Sources are read/hashed, never mutated.
//! 2. **Layer 2 (`wiki/`)**: Interlinked Markdown knowledge pages ([`LlmWikiPage`]) with
//!    `[[wikilinks]]`, Mermaid architecture graphs, auto-computed backlinks, `index.md`
//!    (content-oriented catalog), and `log.md` (append-only chronological timeline).
//! 3. **Layer 3 (`SCHEMA.md` + `Noema`)**: Schema rules, `ingest` / `query` / `lint`
//!    maintenance operations, and distilled durable facts in [`NoemaMemoryState`].

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::model::{BoardEdge, BoardNode, DocContent, DocMeta, WhiteboardDoc};
use crate::noema::{
    distill_doc_to_candidates, fusion_recall, NoemaMemoryState, NoemaRecallHit,
};

pub use crate::llm_wiki_reverse::reverse_engineer_codebase;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmWikiPageKind {
    Overview,
    Architecture,
    Module,
    Concept,
    Api,
    Decision,
    SourceSummary,
    QueryNote,
}

impl LlmWikiPageKind {
    pub fn label_en(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Architecture => "Architecture",
            Self::Module => "Modules",
            Self::Concept => "Concepts",
            Self::Api => "APIs & Surfaces",
            Self::Decision => "Decisions",
            Self::SourceSummary => "Ingested Sources",
            Self::QueryNote => "Query Notes",
        }
    }

    pub fn sort_rank(self) -> u8 {
        match self {
            Self::Overview => 0,
            Self::Architecture => 1,
            Self::Api => 2,
            Self::Module => 3,
            Self::Concept => 4,
            Self::Decision => 5,
            Self::SourceSummary => 6,
            Self::QueryNote => 7,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmWikiSourceRef {
    pub path: String,
    pub fingerprint: String,
    pub language: String,
    pub line_count: usize,
    pub ingested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmWikiPage {
    pub slug: String,
    pub title: String,
    pub kind: LlmWikiPageKind,
    pub summary: String,
    pub body_markdown: String,
    #[serde(default)]
    pub links: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sources: Vec<LlmWikiSourceRef>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmWikiLogEntry {
    pub timestamp: String,
    pub operation: String,
    pub summary: String,
    #[serde(default)]
    pub affected_pages: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KgNodeKind {
    Module,
    Concept,
    Symbol,
    Route,
    CliCommand,
    McpTool,
    Table,
    EnvVar,
    File,
    WikiPage,
}

impl KgNodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Module => "module",
            Self::Concept => "concept",
            Self::Symbol => "symbol",
            Self::Route => "route",
            Self::CliCommand => "cli_command",
            Self::McpTool => "mcp_tool",
            Self::Table => "table",
            Self::EnvVar => "env_var",
            Self::File => "file",
            Self::WikiPage => "wiki_page",
        }
    }

    pub fn cluster_title(self) -> &'static str {
        match self {
            Self::Concept => "Concepts",
            Self::Module => "Modules",
            Self::Symbol => "Exported Symbols",
            Self::Route | Self::CliCommand | Self::McpTool => "APIs & Surfaces",
            Self::Table | Self::EnvVar => "Data & Config",
            Self::File => "Source Files",
            Self::WikiPage => "Wiki Pages",
        }
    }

    pub fn rank(self) -> usize {
        match self {
            Self::Module => 0,
            Self::Concept => 1,
            Self::Route => 2,
            Self::CliCommand => 3,
            Self::McpTool => 4,
            Self::Table => 5,
            Self::EnvVar => 6,
            Self::Symbol => 7,
            Self::WikiPage => 8,
            Self::File => 9,
        }
    }

    pub fn color_hex(self) -> &'static str {
        match self {
            Self::Module => "#257DE0",
            Self::Concept => "#6A4CE2",
            Self::Symbol => "#8A919C",
            Self::Route => "#F47230",
            Self::CliCommand => "#EC4647",
            Self::McpTool => "#EE7FAC",
            Self::Table => "#F2A600",
            Self::EnvVar => "#008A17",
            Self::File => "#5C6470",
            Self::WikiPage => "#00B894",
        }
    }

    pub fn dot_shape(self) -> &'static str {
        match self {
            Self::Module => "box",
            Self::Concept => "ellipse",
            Self::Symbol => "component",
            Self::Route | Self::CliCommand | Self::McpTool => "cds",
            Self::Table => "cylinder",
            Self::EnvVar => "note",
            Self::File => "tab",
            Self::WikiPage => "folder",
        }
    }

    pub fn board_kind(self) -> &'static str {
        match self {
            Self::Concept => "ellipse",
            Self::Route | Self::Table => "diamond",
            Self::WikiPage | Self::EnvVar => "sticky",
            _ => "rect",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KgRelation {
    DependsOn,
    Contains,
    References,
    Implements,
    ExposesRoute,
    ExposesCli,
    ExposesMcp,
    PersistsTable,
    ReadsEnv,
    DocumentedBy,
}

impl KgRelation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DependsOn => "depends_on",
            Self::Contains => "contains",
            Self::References => "references",
            Self::Implements => "implements",
            Self::ExposesRoute => "exposes_route",
            Self::ExposesCli => "exposes_cli",
            Self::ExposesMcp => "exposes_mcp",
            Self::PersistsTable => "persists_table",
            Self::ReadsEnv => "reads_env",
            Self::DocumentedBy => "documented_by",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeGraphNode {
    pub id: String,
    pub label: String,
    pub kind: KgNodeKind,
    #[serde(default)]
    pub module: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub wiki_slug: Option<String>,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeGraphEdge {
    pub from: String,
    pub to: String,
    pub relation: KgRelation,
    pub label: String,
    /// Number of files behind the relation; 0 when it is only declared.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub weight: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KgHubSummary {
    pub id: String,
    pub label: String,
    pub kind: KgNodeKind,
    pub in_degree: usize,
    pub out_degree: usize,
    pub degree: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeGraphStats {
    pub total_nodes: usize,
    pub total_edges: usize,
    pub nodes_by_kind: BTreeMap<String, usize>,
    pub edges_by_relation: BTreeMap<String, usize>,
    pub top_hubs: Vec<KgHubSummary>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeKnowledgeGraph {
    pub name: String,
    #[serde(default)]
    pub repo_root: Option<String>,
    #[serde(default)]
    pub nodes: Vec<KnowledgeGraphNode>,
    #[serde(default)]
    pub edges: Vec<KnowledgeGraphEdge>,
}

impl CodeKnowledgeGraph {
    pub fn new(name: impl Into<String>, repo_root: Option<String>) -> Self {
        Self {
            name: name.into(),
            repo_root,
            nodes: Vec::new(),
            edges: Vec::new(),
        }
    }

    pub fn upsert_node(&mut self, node: KnowledgeGraphNode) {
        if let Some(existing) = self.nodes.iter_mut().find(|n| n.id == node.id) {
            *existing = node;
        } else {
            self.nodes.push(node);
        }
    }

    pub fn add_edge(
        &mut self,
        from: impl Into<String>,
        to: impl Into<String>,
        relation: KgRelation,
        label: impl Into<String>,
    ) {
        self.add_weighted_edge(from, to, relation, label, 0);
    }

    /// Adds an edge backed by `weight` files; an existing edge keeps the larger weight.
    pub fn add_weighted_edge(
        &mut self,
        from: impl Into<String>,
        to: impl Into<String>,
        relation: KgRelation,
        label: impl Into<String>,
        weight: usize,
    ) {
        let from_s = from.into();
        let to_s = to.into();
        if from_s == to_s {
            return;
        }
        if let Some(e) = self
            .edges
            .iter_mut()
            .find(|e| e.from == from_s && e.to == to_s && e.relation == relation)
        {
            e.weight = e.weight.max(weight);
            return;
        }
        self.edges.push(KnowledgeGraphEdge {
            from: from_s,
            to: to_s,
            relation,
            label: label.into(),
            weight,
        });
    }

    pub fn resolve_node_id(&self, query: &str) -> Option<String> {
        let q = query.trim();
        if q.is_empty() {
            return None;
        }
        if let Some(n) = self.nodes.iter().find(|n| n.id == q) {
            return Some(n.id.clone());
        }
        let q_lower = q.to_ascii_lowercase();
        let suffix = format!(":{q_lower}");
        if let Some(n) = self
            .nodes
            .iter()
            .find(|n| n.id.to_ascii_lowercase().ends_with(&suffix))
        {
            return Some(n.id.clone());
        }
        let mut sorted: Vec<&KnowledgeGraphNode> = self.nodes.iter().collect();
        sorted.sort_by_key(|n| n.kind.rank());
        if let Some(n) = sorted
            .iter()
            .find(|n| n.label.to_ascii_lowercase() == q_lower)
        {
            return Some(n.id.clone());
        }
        sorted
            .iter()
            .find(|n| {
                n.id.to_ascii_lowercase().contains(&q_lower)
                    || n.label.to_ascii_lowercase().contains(&q_lower)
            })
            .map(|n| n.id.clone())
    }

    /// Reads the `graph/knowledge-graph.json` of a compiled wiki.
    pub fn from_json(raw: &str) -> Result<Self, String> {
        serde_json::from_str(raw).map_err(|e| e.to_string())
    }

    pub fn stats(&self) -> KnowledgeGraphStats {
        let mut nodes_by_kind = BTreeMap::new();
        let mut in_deg: HashMap<&str, usize> = HashMap::new();
        let mut out_deg: HashMap<&str, usize> = HashMap::new();
        for n in &self.nodes {
            *nodes_by_kind
                .entry(n.kind.as_str().to_string())
                .or_insert(0) += 1;
        }
        let mut edges_by_relation = BTreeMap::new();
        for e in &self.edges {
            *edges_by_relation
                .entry(e.relation.as_str().to_string())
                .or_insert(0) += 1;
            *out_deg.entry(e.from.as_str()).or_insert(0) += 1;
            *in_deg.entry(e.to.as_str()).or_insert(0) += 1;
        }
        let mut hubs: Vec<KgHubSummary> = self
            .nodes
            .iter()
            .map(|n| {
                let ind = in_deg.get(n.id.as_str()).copied().unwrap_or(0);
                let outd = out_deg.get(n.id.as_str()).copied().unwrap_or(0);
                KgHubSummary {
                    id: n.id.clone(),
                    label: n.label.clone(),
                    kind: n.kind,
                    in_degree: ind,
                    out_degree: outd,
                    degree: ind + outd,
                }
            })
            .collect();
        hubs.sort_by(|a, b| {
            b.degree
                .cmp(&a.degree)
                .then_with(|| a.kind.rank().cmp(&b.kind.rank()))
                .then_with(|| a.id.cmp(&b.id))
        });
        hubs.truncate(12);
        KnowledgeGraphStats {
            total_nodes: self.nodes.len(),
            total_edges: self.edges.len(),
            nodes_by_kind,
            edges_by_relation,
            top_hubs: hubs,
        }
    }

    pub fn ego_graph(&self, focus: &str, depth: usize) -> Self {
        let Some(root_id) = self.resolve_node_id(focus) else {
            return Self::new(
                format!("{} (focus not found: {focus})", self.name),
                self.repo_root.clone(),
            );
        };
        let max_depth = depth.clamp(1, 4);
        let mut visited: HashSet<String> = HashSet::new();
        let mut queue: VecDeque<(String, usize)> = VecDeque::new();
        visited.insert(root_id.clone());
        queue.push_back((root_id, 0));

        while let Some((cur, d)) = queue.pop_front() {
            if d >= max_depth {
                continue;
            }
            for e in &self.edges {
                if e.from == cur && visited.insert(e.to.clone()) {
                    queue.push_back((e.to.clone(), d + 1));
                }
                if e.to == cur && visited.insert(e.from.clone()) {
                    queue.push_back((e.from.clone(), d + 1));
                }
            }
        }

        let nodes = self
            .nodes
            .iter()
            .filter(|n| visited.contains(&n.id))
            .cloned()
            .collect();
        let edges = self
            .edges
            .iter()
            .filter(|e| visited.contains(&e.from) && visited.contains(&e.to))
            .cloned()
            .collect();
        Self {
            name: format!("{} [focus: {focus}, depth={max_depth}]", self.name),
            repo_root: self.repo_root.clone(),
            nodes,
            edges,
        }
    }

    pub fn shortest_path(&self, from: &str, to: &str) -> Option<Vec<KnowledgeGraphEdge>> {
        let start = self.resolve_node_id(from)?;
        let goal = self.resolve_node_id(to)?;
        if start == goal {
            return Some(Vec::new());
        }
        let mut visited: HashSet<String> = HashSet::new();
        let mut parent: HashMap<String, (String, KnowledgeGraphEdge)> = HashMap::new();
        let mut queue: VecDeque<String> = VecDeque::new();
        visited.insert(start.clone());
        queue.push_back(start.clone());

        let mut found = false;
        while let Some(cur) = queue.pop_front() {
            if cur == goal {
                found = true;
                break;
            }
            for e in &self.edges {
                if e.from == cur && visited.insert(e.to.clone()) {
                    parent.insert(e.to.clone(), (cur.clone(), e.clone()));
                    queue.push_back(e.to.clone());
                } else if e.to == cur && visited.insert(e.from.clone()) {
                    parent.insert(e.from.clone(), (cur.clone(), e.clone()));
                    queue.push_back(e.from.clone());
                }
            }
        }
        if !found {
            return None;
        }
        let mut path = Vec::new();
        let mut cur = goal;
        while cur != start {
            let (prev, edge) = parent.remove(&cur)?;
            path.push(edge);
            cur = prev;
        }
        path.reverse();
        Some(path)
    }

    fn select_render_subset(&self, max_nodes: usize) -> (Vec<&KnowledgeGraphNode>, Vec<&KnowledgeGraphEdge>) {
        let mut deg: HashMap<&str, usize> = HashMap::new();
        for e in &self.edges {
            *deg.entry(e.from.as_str()).or_insert(0) += 1;
            *deg.entry(e.to.as_str()).or_insert(0) += 1;
        }
        let mut nodes: Vec<&KnowledgeGraphNode> = self.nodes.iter().collect();
        // Hubs carry the structure; what is left of the budget goes to the best connected
        // entities rather than to whichever kind happens to sort first.
        let degree = |n: &KnowledgeGraphNode| deg.get(n.id.as_str()).copied().unwrap_or(0);
        let tier = |n: &KnowledgeGraphNode| match n.kind {
            KgNodeKind::Module => 0,
            KgNodeKind::Concept => 1,
            _ => 2,
        };
        nodes.sort_by(|a, b| {
            tier(a)
                .cmp(&tier(b))
                .then_with(|| degree(b).cmp(&degree(a)))
                .then_with(|| a.kind.rank().cmp(&b.kind.rank()))
                .then_with(|| a.id.cmp(&b.id))
        });
        nodes.truncate(max_nodes.max(1));
        let kept: HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
        let edges = self
            .edges
            .iter()
            .filter(|e| kept.contains(e.from.as_str()) && kept.contains(e.to.as_str()))
            .collect();
        (nodes, edges)
    }

    pub fn to_mermaid(&self, max_nodes: usize) -> String {
        let (nodes, edges) = self.select_render_subset(max_nodes);
        let mut id_map: HashMap<&str, String> = HashMap::new();
        let mut groups: BTreeMap<&str, Vec<(&KnowledgeGraphNode, String)>> = BTreeMap::new();
        for (idx, n) in nodes.iter().enumerate() {
            let mid = format!("kg_{idx}");
            id_map.insert(n.id.as_str(), mid.clone());
            groups.entry(n.kind.cluster_title()).or_default().push((*n, mid));
        }
        let mut out = String::from("flowchart LR\n");
        for (cluster, items) in groups {
            let cid = normalize_slug(cluster).replace(['/', '-'], "_");
            out.push_str(&format!("  subgraph {cid}[\"{cluster}\"]\n"));
            for (n, mid) in items {
                let safe_label = n.label.replace('"', "'").replace(['\n', '\r'], " ");
                out.push_str(&format!("    {mid}[\"{safe_label}\"]\n"));
            }
            out.push_str("  end\n");
        }
        for e in edges {
            if let (Some(a), Some(b)) = (id_map.get(e.from.as_str()), id_map.get(e.to.as_str())) {
                let safe_rel = e.relation.as_str();
                out.push_str(&format!("  {a} -->|{safe_rel}| {b}\n"));
            }
        }
        out
    }

    pub fn to_dot(&self, max_nodes: usize) -> String {
        let (nodes, edges) = self.select_render_subset(max_nodes);
        let mut id_map: HashMap<&str, String> = HashMap::new();
        let mut out = String::from("digraph CodeKnowledgeGraph {\n  rankdir=LR;\n  node [fontname=\"sans-serif\", fontsize=11];\n");
        for (idx, n) in nodes.iter().enumerate() {
            let did = format!("n{idx}");
            id_map.insert(n.id.as_str(), did.clone());
            let safe_label = n.label.replace('"', "\\\"");
            out.push_str(&format!(
                "  {did} [label=\"{safe_label}\", shape={}, color=\"{}\"];\n",
                n.kind.dot_shape(),
                n.kind.color_hex()
            ));
        }
        for e in edges {
            if let (Some(a), Some(b)) = (id_map.get(e.from.as_str()), id_map.get(e.to.as_str())) {
                out.push_str(&format!("  {a} -> {b} [label=\"{}\"];\n", e.relation.as_str()));
            }
        }
        out.push_str("}\n");
        out
    }

    /// The `max_nodes` most telling nodes and the edges between them.
    fn subset(&self, max_nodes: usize) -> Self {
        let (nodes, edges) = self.select_render_subset(max_nodes);
        Self {
            name: self.name.clone(),
            repo_root: self.repo_root.clone(),
            nodes: nodes.into_iter().cloned().collect(),
            edges: edges.into_iter().cloned().collect(),
        }
    }

    pub fn to_whiteboard(&self, doc_id: u64, max_nodes: usize) -> WhiteboardDoc {
        let subset = self.subset(max_nodes);
        let implied = crate::graph_layout::implied_dependencies(&subset);
        const ROW: f32 = 84.0;
        const MAX_ROWS: usize = 14;
        // A long column becomes several short ones, so the board stays readable at one zoom.
        let columns: Vec<Vec<usize>> = crate::graph_layout::layered_columns(&subset)
            .iter()
            .flat_map(|c| {
                let parts = c.len().div_ceil(MAX_ROWS).max(1);
                c.chunks(c.len().div_ceil(parts).max(1))
                    .map(<[usize]>::to_vec)
                    .collect::<Vec<_>>()
            })
            .collect();
        let tallest = columns.iter().map(Vec::len).max().unwrap_or(0);
        let mut board_nodes = Vec::new();
        let mut id_map: HashMap<&str, String> = HashMap::new();
        for (col, members) in columns.iter().enumerate() {
            let top = 48.0 + (tallest - members.len()) as f32 * ROW / 2.0;
            for (row, &i) in members.iter().enumerate() {
                let n = &subset.nodes[i];
                let bid = format!("kg_{col}_{row}");
                id_map.insert(n.id.as_str(), bid.clone());
                let short_label = if n.label.chars().count() > 26 {
                    let s: String = n.label.chars().take(24).collect();
                    format!("{s}..")
                } else {
                    n.label.clone()
                };
                board_nodes.push(BoardNode {
                    id: bid,
                    label: short_label,
                    x: 48.0 + (col as f32) * 280.0,
                    y: top + (row as f32) * ROW,
                    w: 196.0,
                    h: 52.0,
                    color_hex: board_tint(n.kind.color_hex()),
                    kind: n.kind.board_kind().to_string(),
                });
            }
        }
        let mut board_edges = Vec::new();
        for (i, e) in subset.edges.iter().enumerate() {
            if implied.contains(&i) {
                continue;
            }
            if let (Some(from_id), Some(to_id)) = (id_map.get(e.from.as_str()), id_map.get(e.to.as_str())) {
                // Shape and color already tell what a node is, so only the relations they
                // cannot tell apart are spelled out.
                let label = match e.relation {
                    KgRelation::References => e.relation.as_str(),
                    _ => "",
                };
                board_edges.push(BoardEdge {
                    from: from_id.clone(),
                    to: to_id.clone(),
                    label: label.to_string(),
                });
            }
        }
        WhiteboardDoc {
            doc_id,
            title: format!("{} — Code Knowledge Graph", self.name),
            revision: 1,
            nodes: board_nodes,
            edges: board_edges,
        }
    }

    pub fn to_svg(&self, max_nodes: usize) -> String {
        crate::graph_svg::render(&self.subset(max_nodes))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmWiki {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub repo_root: Option<String>,
    pub schema_markdown: String,
    #[serde(default)]
    pub sources: Vec<LlmWikiSourceRef>,
    #[serde(default)]
    pub pages: Vec<LlmWikiPage>,
    #[serde(default)]
    pub log: Vec<LlmWikiLogEntry>,
    #[serde(default)]
    pub knowledge_graph: CodeKnowledgeGraph,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmWikiLintSeverity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmWikiLintIssue {
    pub severity: LlmWikiLintSeverity,
    pub code: String,
    #[serde(default)]
    pub page_slug: Option<String>,
    pub message: String,
    #[serde(default)]
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmWikiLintReport {
    pub healthy: bool,
    pub total_pages: usize,
    pub total_sources: usize,
    pub total_links: usize,
    pub broken_links: usize,
    pub orphan_pages: usize,
    pub stale_sources: usize,
    pub issues: Vec<LlmWikiLintIssue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmWikiQueryResult {
    pub query: String,
    pub answer_markdown: String,
    #[serde(default)]
    pub matched_pages: Vec<String>,
    #[serde(default)]
    pub memory_hits: Vec<NoemaRecallHit>,
    #[serde(default)]
    pub filed_page_slug: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodebaseFileInput {
    pub rel_path: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReverseCodebaseOptions {
    pub name: String,
    #[serde(default)]
    pub repo_root: Option<String>,
    pub now_label: String,
    #[serde(default)]
    pub auto_accept_memories: bool,
}

impl Default for ReverseCodebaseOptions {
    fn default() -> Self {
        Self {
            name: "Codebase Knowledge Wiki".to_string(),
            repo_root: None,
            now_label: "CLI".to_string(),
            auto_accept_memories: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReverseCodebaseOutcome {
    pub wiki: LlmWiki,
    pub files_analyzed: usize,
    pub modules_detected: usize,
    pub symbols_extracted: usize,
    pub routes_detected: usize,
    pub graph_nodes: usize,
    pub graph_edges: usize,
    pub memories_queued: usize,
    pub memories_auto_accepted: usize,
    pub secrets_rejected: usize,
}

/// Compute a deterministic 64-bit FNV-1a hex fingerprint for source provenance checks.
pub fn fingerprint_str(input: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in input.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

pub fn default_schema_markdown(wiki_name: &str) -> String {
    format!(
        r#"# {wiki_name} — LLM-Wiki Schema (`SCHEMA.md`)

This wiki follows the **three-layer LLM-Wiki architecture** integrated with **Noema Memory**:

1. **Raw Sources (`raw/manifest.json`)**: Immutable source references (repository files, RFCs, docs) tracked by FNV-1a fingerprint. Never edit files under raw provenance.
2. **Compiled Wiki Pages (`overview.md`, `architecture.md`, `modules/`, `concepts/`, `apis/`, `sources/`, `qa/`)**: Interlinked Markdown articles maintained incrementally using `[[slug]]` wikilinks.
3. **Catalog & Log (`index.md`, `log.md`)**: `index.md` is the content-oriented entry point grouped by entity kind; `log.md` is an append-only timeline of `reverse-codebase`, `ingest`, `query`, `lint`, and `sync` events.

## Conventions
- Every page begins with YAML frontmatter (`slug`, `kind`, `tags`, `updated`).
- Cross-reference related modules, concepts, and surfaces using `[[slug]]`.
- When answering non-trivial questions (`openlark wiki query --file-back`), file synthesized answers back into `qa/` so knowledge compounds instead of evaporating in chat logs.
- Run `openlark wiki lint` periodically to catch broken links, orphaned articles, stale source fingerprints, and contradictory memories.
"#
    )
}

/// Normalize a slug segment (`lowercase`, `/` preserved for nested folders, safe ASCII + CJK).
pub fn normalize_slug(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_matches('/')
        .trim_end_matches(".md")
        .split('|')
        .next()
        .unwrap_or("")
        .trim();
    let mut out = String::with_capacity(trimmed.len());
    let mut prev_dash = false;
    for ch in trimmed.chars() {
        if ch == '/' {
            if !out.ends_with('/') && !out.is_empty() {
                out.push('/');
            }
            prev_dash = false;
        } else if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if ch.is_alphanumeric() && !ch.is_ascii() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() && !out.ends_with('/') {
            out.push('-');
            prev_dash = true;
        }
    }
    let clean = out.trim_matches('-').trim_matches('/').to_string();
    if clean.is_empty() {
        "untitled".to_string()
    } else {
        clean
    }
}

/// Extract normalized `[[wikilink]]` targets from Markdown text.
pub fn extract_wikilinks(markdown: &str) -> Vec<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\[\[([^\[\]\n]+)\]\]").expect("valid wikilink regex"));
    let mut seen = HashSet::new();
    let mut links = Vec::new();
    for cap in re.captures_iter(markdown) {
        let target_raw = cap[1].split('|').next().unwrap_or("").trim();
        let slug = normalize_slug(target_raw);
        if !slug.is_empty() && seen.insert(slug.clone()) {
            links.push(slug);
        }
    }
    links
}

/// Board labels are dark, so a node gets a light tint of its kind color.
fn board_tint(hex: &str) -> String {
    let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0x80) as f32;
    let mix = |c: f32| (255.0 - (255.0 - c) * 0.28).round() as u8;
    format!("#{:02X}{:02X}{:02X}", mix(channel(1)), mix(channel(3)), mix(channel(5)))
}

/// Ids in `/doc/42` style links.
fn linked_doc_ids(markdown: &str) -> Vec<u64> {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"/docs?/(\d+)\b").expect("valid doc link regex"))
        .captures_iter(markdown)
        .filter_map(|c| c[1].parse().ok())
        .collect()
}

pub fn infer_language(rel_path: &str) -> &'static str {
    let file_name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    if file_name.eq_ignore_ascii_case("Dockerfile") {
        return "Dockerfile";
    }
    if file_name.eq_ignore_ascii_case("Makefile") {
        return "Makefile";
    }
    match rel_path
        .rsplit('.')
        .next()
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("rs") => "Rust",
        Some("ts" | "mts" | "cts") => "TypeScript",
        Some("tsx") => "TSX",
        Some("js" | "mjs" | "cjs") => "JavaScript",
        Some("jsx") => "JSX",
        Some("py") => "Python",
        Some("go") => "Go",
        Some("sql") => "SQL",
        Some("toml") => "TOML",
        Some("json") => "JSON",
        Some("yaml" | "yml") => "YAML",
        Some("md" | "markdown") => "Markdown",
        Some("sh" | "zsh" | "bash") => "Shell",
        Some("html" | "htm") => "HTML",
        Some("css" | "scss") => "CSS",
        Some("java") => "Java",
        Some("kt" | "kts") => "Kotlin",
        Some("ets") => "ArkTS",
        Some("swift") => "Swift",
        Some("c" | "h") => "C",
        Some("cpp" | "cc" | "hpp") => "C++",
        _ => "Text",
    }
}

fn tokenize_query(text: &str) -> Vec<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"[A-Za-z0-9_./:-]{2,}|[\p{Han}]{2,}").expect("valid query token regex")
    });
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for m in re.find_iter(text) {
        let tok = m.as_str().to_ascii_lowercase();
        if seen.insert(tok.clone()) {
            out.push(tok);
        }
    }
    out
}

impl LlmWiki {
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        repo_root: Option<String>,
    ) -> Self {
        let title = name.into();
        let schema_markdown = default_schema_markdown(&title);
        Self {
            name: title.clone(),
            description: description.into(),
            repo_root: repo_root.clone(),
            schema_markdown,
            sources: Vec::new(),
            pages: Vec::new(),
            log: Vec::new(),
            knowledge_graph: CodeKnowledgeGraph::new(title, repo_root),
        }
    }

    pub fn find_page(&self, slug: &str) -> Option<&LlmWikiPage> {
        let norm = normalize_slug(slug);
        self.pages.iter().find(|p| p.slug == norm)
    }

    pub fn upsert_source_ref(&mut self, src: LlmWikiSourceRef) {
        if let Some(existing) = self.sources.iter_mut().find(|s| s.path == src.path) {
            *existing = src;
        } else {
            self.sources.push(src);
        }
    }

    pub fn upsert_page(&mut self, mut page: LlmWikiPage) {
        page.slug = normalize_slug(&page.slug);
        let extracted = extract_wikilinks(&page.body_markdown);
        let mut merged_links = Vec::new();
        let mut seen = HashSet::new();
        for l in page.links.into_iter().chain(extracted) {
            let norm = normalize_slug(&l);
            if norm != page.slug && !norm.is_empty() && seen.insert(norm.clone()) {
                merged_links.push(norm);
            }
        }
        page.links = merged_links;

        if let Some(existing) = self.pages.iter_mut().find(|p| p.slug == page.slug) {
            *existing = page;
        } else {
            self.pages.push(page);
        }
    }

    pub fn append_log(
        &mut self,
        operation: impl Into<String>,
        summary: impl Into<String>,
        affected_pages: Vec<String>,
        timestamp: impl Into<String>,
    ) {
        self.log.push(LlmWikiLogEntry {
            timestamp: timestamp.into(),
            operation: operation.into(),
            summary: summary.into(),
            affected_pages,
        });
        if self.log.len() > 250 {
            let drain_count = self.log.len() - 250;
            self.log.drain(0..drain_count);
        }
    }

    /// Compute incoming backlink slugs for `target_slug` from all other wiki pages.
    pub fn backlinks_for(&self, target_slug: &str) -> Vec<String> {
        let norm = normalize_slug(target_slug);
        let mut back: Vec<String> = self
            .pages
            .iter()
            .filter(|p| p.slug != norm && p.links.iter().any(|l| l == &norm))
            .map(|p| p.slug.clone())
            .collect();
        back.sort();
        back.dedup();
        back
    }

    /// Render a single compiled page with YAML frontmatter, body, Backlinks, and Sources.
    pub fn render_page_markdown(&self, page: &LlmWikiPage) -> String {
        let mut out = String::new();
        out.push_str("---\n");
        out.push_str(&format!("slug: {}\n", page.slug));
        out.push_str(&format!("title: \"{}\"\n", page.title.replace('"', "\\\"")));
        out.push_str(&format!("kind: {:?}\n", page.kind));
        out.push_str(&format!("updated: {}\n", page.updated_at));
        if !page.tags.is_empty() {
            out.push_str(&format!("tags: [{}]\n", page.tags.join(", ")));
        }
        out.push_str("---\n\n");
        out.push_str(page.body_markdown.trim_end());
        out.push('\n');

        let backlinks = self.backlinks_for(&page.slug);
        if !backlinks.is_empty() {
            out.push_str("\n## Backlinks\n\n");
            for b in backlinks {
                out.push_str(&format!("- [[{b}]]\n"));
            }
        }

        if !page.sources.is_empty() {
            out.push_str("\n## Raw Provenance\n\n");
            for s in &page.sources {
                out.push_str(&format!(
                    "- `{}` ({}, {} lines, sha-fnv `{}`)\n",
                    s.path, s.language, s.line_count, s.fingerprint
                ));
            }
        }
        out
    }

    /// Render the content-oriented LLM-Wiki `index.md` catalog grouped by page kind.
    pub fn render_index_md(&self) -> String {
        let mut out = format!("# {} — Index (`index.md`)\n\n", self.name);
        if !self.description.trim().is_empty() {
            out.push_str(&format!("{}\n\n", self.description.trim()));
        }
        out.push_str(&format!(
            "- **Compiled pages**: {} · **Tracked raw sources**: {} · **Log events**: {}\n",
            self.pages.len(),
            self.sources.len(),
            self.log.len()
        ));
        if let Some(root) = &self.repo_root {
            out.push_str(&format!("- **Repository root**: `{root}`\n"));
        }

        let mut sorted: Vec<&LlmWikiPage> = self.pages.iter().collect();
        sorted.sort_by(|a, b| {
            a.kind
                .sort_rank()
                .cmp(&b.kind.sort_rank())
                .then_with(|| a.slug.cmp(&b.slug))
        });

        let mut current_kind: Option<LlmWikiPageKind> = None;
        for page in sorted {
            if current_kind != Some(page.kind) {
                current_kind = Some(page.kind);
                out.push_str(&format!("\n## {}\n\n", page.kind.label_en()));
            }
            out.push_str(&format!(
                "- [[{}]] — {} _(sources: {})_\n",
                page.slug,
                page.summary.trim(),
                page.sources.len()
            ));
        }
        out
    }

    /// Render the append-only chronological `log.md`.
    pub fn render_log_md(&self) -> String {
        let mut out = format!("# {} — Operation Log (`log.md`)\n\n", self.name);
        if self.log.is_empty() {
            out.push_str("_No operations recorded yet._\n");
            return out;
        }
        for entry in &self.log {
            let pages = if entry.affected_pages.is_empty() {
                String::new()
            } else {
                format!(
                    " ({})",
                    entry
                        .affected_pages
                        .iter()
                        .map(|p| format!("[[{p}]]"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            out.push_str(&format!(
                "- ## [{}] {} | {}{}\n",
                entry.timestamp, entry.operation, entry.summary, pages
            ));
        }
        out
    }

    /// Ingest a single local/raw source into Layer 1 (`sources`), Layer 2 (`sources/<slug>`),
    /// cross-link matching module/concept pages, distill into Noema, and append `log.md`.
    pub fn ingest_source(
        &mut self,
        rel_path: &str,
        content: &str,
        title: Option<&str>,
        noema: &mut NoemaMemoryState,
        now_label: &str,
    ) -> LlmWikiPage {
        let src_ref = LlmWikiSourceRef {
            path: rel_path.to_string(),
            fingerprint: fingerprint_str(content),
            language: infer_language(rel_path).to_string(),
            line_count: content.lines().count(),
            ingested_at: now_label.to_string(),
        };
        self.upsert_source_ref(src_ref.clone());

        let page_title = title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                rel_path
                    .rsplit('/')
                    .next()
                    .unwrap_or(rel_path)
                    .to_string()
            });
        let slug = format!("sources/{}", normalize_slug(rel_path));

        let lower = content.to_ascii_lowercase();
        let mut related_slugs = Vec::new();
        for existing in &self.pages {
            if existing.slug == slug {
                continue;
            }
            let short_name = existing.slug.rsplit('/').next().unwrap_or(&existing.slug);
            if short_name.len() >= 3
                && (lower.contains(&short_name.to_ascii_lowercase())
                    || lower.contains(&existing.title.to_ascii_lowercase()))
            {
                related_slugs.push(existing.slug.clone());
            }
        }
        related_slugs.truncate(12);

        let excerpt_lines: Vec<String> = content
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("```"))
            .take(18)
            .map(|l| format!("- {l}"))
            .collect();
        let summary = format!(
            "Ingested `{rel_path}` ({}, {} lines).",
            src_ref.language, src_ref.line_count
        );

        let mut body = format!("# {page_title}\n\n{summary}\n");
        if !related_slugs.is_empty() {
            body.push_str("\n## Related Wiki Pages\n\n");
            for r in &related_slugs {
                body.push_str(&format!("- [[{r}]]\n"));
            }
        }
        if !excerpt_lines.is_empty() {
            body.push_str("\n## Key Extracted Content\n\n");
            body.push_str(&excerpt_lines.join("\n"));
            body.push('\n');
        }

        let distill = distill_doc_to_candidates(
            noema,
            0,
            &page_title,
            content,
            None,
            "llm-wiki-ingest",
            now_label,
        );
        body.push_str(&format!(
            "\n## Noema Distillation\n\n- Queued: {} · Auto-accepted: {} · Duplicates skipped: {} · Secrets rejected: {}\n",
            distill.queued,
            distill.auto_accepted,
            distill.duplicates_skipped,
            distill.secrets_rejected
        ));

        let page = LlmWikiPage {
            slug: slug.clone(),
            title: page_title,
            kind: LlmWikiPageKind::SourceSummary,
            summary,
            body_markdown: body,
            links: related_slugs.clone(),
            tags: vec![src_ref.language.to_ascii_lowercase(), "ingested".to_string()],
            sources: vec![src_ref],
            updated_at: now_label.to_string(),
        };
        self.upsert_page(page.clone());

        // Add forward links from `overview` and matched modules so ingested sources aren't orphans.
        let link_line = format!("\n- [[{slug}]] — ingested source `{rel_path}`\n");
        if let Some(ov) = self.pages.iter_mut().find(|p| p.slug == "overview") {
            if !ov.links.iter().any(|l| l == &slug) {
                ov.links.push(slug.clone());
                if !ov.body_markdown.contains("## Ingested Sources") {
                    ov.body_markdown.push_str("\n## Ingested Sources\n");
                }
                ov.body_markdown.push_str(&link_line);
            }
        }

        self.append_log(
            "ingest",
            format!("Ingested `{rel_path}` -> [[{slug}]]"),
            vec![slug.clone()],
            now_label,
        );

        self.find_page(&slug).cloned().unwrap_or(page)
    }

    /// Query the compiled LLM-Wiki (`index.md` + 1-hop `[[wikilink]]` expansion) alongside
    /// Noema 3-source RRF recall. If `file_back` is true, stores the synthesized answer as `qa/<slug>`.
    pub fn query(
        &mut self,
        question: &str,
        noema: &NoemaMemoryState,
        file_back: bool,
        now_label: &str,
    ) -> LlmWikiQueryResult {
        let tokens = tokenize_query(question);
        let mut scored: Vec<(i32, &LlmWikiPage)> = self
            .pages
            .iter()
            .map(|p| {
                let hay = format!(
                    "{} {} {} {} {}",
                    p.slug,
                    p.title,
                    p.summary,
                    p.tags.join(" "),
                    p.body_markdown
                )
                .to_ascii_lowercase();
                let mut score: i32 = 0;
                for tok in &tokens {
                    if p.slug.to_ascii_lowercase().contains(tok)
                        || p.title.to_ascii_lowercase().contains(tok)
                    {
                        score += 6;
                    } else if p.summary.to_ascii_lowercase().contains(tok) {
                        score += 3;
                    } else if hay.contains(tok) {
                        score += 1;
                    }
                }
                if p.kind == LlmWikiPageKind::Overview || p.kind == LlmWikiPageKind::Architecture {
                    score += 1;
                }
                (score, p)
            })
            .filter(|(s, _)| *s > 0)
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.slug.cmp(&b.1.slug)));

        let mut matched_slugs: Vec<String> =
            scored.iter().take(6).map(|(_, p)| p.slug.clone()).collect();
        // Expand 1-hop wikilink neighbors from top 2 pages.
        let mut neighbors = Vec::new();
        for (_, top) in scored.iter().take(2) {
            for link in &top.links {
                if !matched_slugs.contains(link)
                    && self.pages.iter().any(|p| p.slug == *link)
                    && !neighbors.contains(link)
                {
                    neighbors.push(link.clone());
                }
            }
        }
        matched_slugs.extend(neighbors.into_iter().take(4));

        let memory_pack = fusion_recall(noema, question, 1200, 6);

        let mut answer = format!("# Query: {question}\n\n");
        if matched_slugs.is_empty() && memory_pack.hits.is_empty() {
            answer.push_str("No matching wiki pages or Noema memories were found for this query.\n");
        } else {
            if !matched_slugs.is_empty() {
                answer.push_str("## Relevant Wiki Pages\n\n");
                for slug in &matched_slugs {
                    if let Some(p) = self.find_page(slug) {
                        answer.push_str(&format!("- [[{}]] (**{}**): {}\n", p.slug, p.title, p.summary));
                    }
                }
                answer.push('\n');
            }
            if !memory_pack.hits.is_empty() {
                answer.push_str("## Grounded Noema Memories\n\n");
                for hit in &memory_pack.hits {
                    answer.push_str(&format!(
                        "- `{}` (score {:.3}): {}\n",
                        hit.memory.id, hit.score, hit.memory.body
                    ));
                }
                answer.push('\n');
            }
        }

        let mut filed_page_slug = None;
        if file_back {
            let qa_slug = format!("qa/{}", normalize_slug(question));
            let qa_page = LlmWikiPage {
                slug: qa_slug.clone(),
                title: format!("Q&A: {question}"),
                kind: LlmWikiPageKind::QueryNote,
                summary: format!(
                    "Synthesized answer referencing {} wiki pages and {} Noema memories.",
                    matched_slugs.len(),
                    memory_pack.hits.len()
                ),
                body_markdown: answer.clone(),
                links: matched_slugs.clone(),
                tags: vec!["qa".to_string()],
                sources: Vec::new(),
                updated_at: now_label.to_string(),
            };
            self.upsert_page(qa_page);
            filed_page_slug = Some(qa_slug.clone());
            self.append_log(
                "query",
                format!("Answered & filed `{question}` -> [[{qa_slug}]]"),
                vec![qa_slug],
                now_label,
            );
        } else {
            self.append_log(
                "query",
                format!("Queried `{question}` ({} matched pages)", matched_slugs.len()),
                matched_slugs.clone(),
                now_label,
            );
        }

        LlmWikiQueryResult {
            query: question.to_string(),
            answer_markdown: answer,
            matched_pages: matched_slugs,
            memory_hits: memory_pack.hits,
            filed_page_slug,
        }
    }

    /// Run Karpathy LLM-Wiki health checks: broken `[[wikilinks]]`, orphan pages,
    /// stale/deleted raw source fingerprints, empty summaries, and Noema conflicts.
    pub fn lint(
        &mut self,
        current_fingerprints: Option<&HashMap<String, String>>,
        noema: Option<&NoemaMemoryState>,
        now_label: &str,
    ) -> LlmWikiLintReport {
        let page_slugs: HashSet<String> = self.pages.iter().map(|p| p.slug.clone()).collect();
        let mut incoming: HashMap<String, usize> = HashMap::new();
        let mut issues = Vec::new();
        let mut total_links = 0usize;
        let mut broken_links = 0usize;

        for page in &self.pages {
            if page.summary.trim().is_empty() || page.body_markdown.trim().is_empty() {
                issues.push(LlmWikiLintIssue {
                    severity: LlmWikiLintSeverity::Warning,
                    code: "empty_content".to_string(),
                    page_slug: Some(page.slug.clone()),
                    message: format!("Page `{}` has an empty summary or body.", page.slug),
                    suggestion: Some("Regenerate or enrich this page with source citations.".into()),
                });
            }

            let mut page_links = page.links.clone();
            for l in extract_wikilinks(&page.body_markdown) {
                if !page_links.contains(&l) {
                    page_links.push(l);
                }
            }
            for target in page_links {
                total_links += 1;
                if target == page.slug {
                    continue;
                }
                if !page_slugs.contains(&target) {
                    broken_links += 1;
                    issues.push(LlmWikiLintIssue {
                        severity: LlmWikiLintSeverity::Error,
                        code: "broken_wikilink".to_string(),
                        page_slug: Some(page.slug.clone()),
                        message: format!(
                            "Page `[[{}]]` references missing target `[[{}]]`.",
                            page.slug, target
                        ),
                        suggestion: Some(format!("Create page `{target}` or remove the broken link.")),
                    });
                } else {
                    *incoming.entry(target).or_insert(0) += 1;
                }
            }
        }

        let mut orphan_pages = 0usize;
        for page in &self.pages {
            if page.kind == LlmWikiPageKind::Overview
                || page.kind == LlmWikiPageKind::Architecture
                || page.kind == LlmWikiPageKind::QueryNote
            {
                continue;
            }
            if incoming.get(&page.slug).copied().unwrap_or(0) == 0 {
                orphan_pages += 1;
                issues.push(LlmWikiLintIssue {
                    severity: LlmWikiLintSeverity::Warning,
                    code: "orphan_page".to_string(),
                    page_slug: Some(page.slug.clone()),
                    message: format!("Page `[[{}]]` has zero incoming backlinks.", page.slug),
                    suggestion: Some("Link it from [[overview]] or a related concept page.".into()),
                });
            }
        }

        let mut stale_sources = 0usize;
        if let Some(fps) = current_fingerprints {
            for src in &self.sources {
                match fps.get(&src.path) {
                    None => {
                        stale_sources += 1;
                        issues.push(LlmWikiLintIssue {
                            severity: LlmWikiLintSeverity::Warning,
                            code: "missing_source".to_string(),
                            page_slug: None,
                            message: format!("Tracked raw source `{}` no longer exists on disk.", src.path),
                            suggestion: Some("Re-run `openlark wiki reverse` to prune stale files.".into()),
                        });
                    }
                    Some(actual_fp) if actual_fp != &src.fingerprint => {
                        stale_sources += 1;
                        issues.push(LlmWikiLintIssue {
                            severity: LlmWikiLintSeverity::Warning,
                            code: "stale_source".to_string(),
                            page_slug: None,
                            message: format!(
                                "Raw source `{}` changed since last ingest (recorded {}, current {}).",
                                src.path, src.fingerprint, actual_fp
                            ),
                            suggestion: Some(format!("Run `openlark wiki ingest {}` or `wiki reverse`.", src.path)),
                        });
                    }
                    Some(_) => {}
                }
            }
        }

        if let Some(mem_state) = noema {
            let conflicts = mem_state
                .pending_candidates()
                .into_iter()
                .filter(|c| c.conflict_with_id.is_some())
                .count();
            if conflicts > 0 {
                issues.push(LlmWikiLintIssue {
                    severity: LlmWikiLintSeverity::Info,
                    code: "noema_conflicts".to_string(),
                    page_slug: None,
                    message: format!(
                        "{conflicts} pending Noema candidate(s) supersede or conflict with existing Cortex memories."
                    ),
                    suggestion: Some("Review them in `openlark noema review-list` or Knowledge Base -> Hippocampus.".into()),
                });
            }
        }

        let healthy = broken_links == 0 && orphan_pages == 0 && stale_sources == 0;
        self.append_log(
            "lint",
            format!(
                "Lint checked {} pages, {} links (broken={broken_links}, orphans={orphan_pages}, stale={stale_sources})",
                self.pages.len(),
                total_links
            ),
            Vec::new(),
            now_label,
        );

        LlmWikiLintReport {
            healthy,
            total_pages: self.pages.len(),
            total_sources: self.sources.len(),
            total_links,
            broken_links,
            orphan_pages,
            stale_sources,
            issues,
        }
    }

    /// Project OpenLark's workspace docs + Noema memories into a live in-memory LLM-Wiki
    /// so the UI Knowledge Base Hub can display LLM-Wiki health & `SCHEMA.md` metrics.
    pub fn from_workspace_snapshot(
        docs: &[DocMeta],
        doc_contents: &[DocContent],
        noema: &NoemaMemoryState,
    ) -> Self {
        let mut wiki = Self::new(
            "OpenLark Workspace LLM-Wiki",
            "Live projection of Workspace Cloud Docs and Noema Cortex/Hippocampus memory.",
            None,
        );
        let active_docs: Vec<&DocMeta> = docs
            .iter()
            .filter(|d| !d.trashed && d.kind != "folder")
            .collect();
        let mut overview_links = Vec::new();
        let mut overview_lines = vec![
            "# Workspace LLM-Wiki Overview\n".to_string(),
            format!(
                "- **Cloud Docs**: {} · **Cortex Memories**: {} · **Pending Hippocampus**: {}\n",
                active_docs.len(),
                noema.active_memory_count(),
                noema.pending_candidate_count()
            ),
            "## Compiled Pages\n".to_string(),
        ];

        for doc in &active_docs {
            let slug = format!("sources/{}-{}", doc.id, normalize_slug(&doc.title));
            let content = doc_contents
                .iter()
                .find(|c| c.doc_id == doc.id)
                .map(|c| c.markdown.as_str())
                .unwrap_or("");
            let src_ref = LlmWikiSourceRef {
                path: format!("doc:{}:{}", doc.id, doc.title),
                fingerprint: fingerprint_str(content),
                language: doc.kind.clone(),
                line_count: content.lines().count(),
                ingested_at: doc.updated_at.clone(),
            };
            wiki.upsert_source_ref(src_ref.clone());
            overview_links.push(slug.clone());
            overview_lines.push(format!("- [[{slug}]] ({})", doc.title));
            wiki.upsert_page(LlmWikiPage {
                slug: slug.clone(),
                title: doc.title.clone(),
                kind: LlmWikiPageKind::SourceSummary,
                summary: format!("{} document in `{}`.", doc.kind, doc.location),
                body_markdown: format!("# {}\n\n{}", doc.title, content),
                links: vec!["overview".to_string()],
                tags: vec![doc.kind.clone()],
                sources: vec![src_ref],
                updated_at: doc.updated_at.clone(),
            });
            wiki.knowledge_graph.upsert_node(KnowledgeGraphNode {
                id: format!("page:{slug}"),
                label: doc.title.clone(),
                kind: KgNodeKind::WikiPage,
                module: Some(doc.location.clone()),
                path: Some(format!("doc:{}", doc.id)),
                wiki_slug: Some(slug),
                metadata: BTreeMap::new(),
            });
        }

        // `[[title]]` / `[[modules/core]]` / `/doc/42` in a document link it to another one.
        let mut by_slug: HashMap<String, u64> = HashMap::new();
        for d in &active_docs {
            by_slug.entry(normalize_slug(&d.title)).or_insert(d.id);
        }
        let page_ids: HashMap<u64, String> = active_docs
            .iter()
            .map(|d| (d.id, format!("page:sources/{}-{}", d.id, normalize_slug(&d.title))))
            .collect();
        for content in doc_contents {
            let Some(from) = page_ids.get(&content.doc_id) else {
                continue;
            };
            let wikilinks = extract_wikilinks(&content.markdown).into_iter().filter_map(|link| {
                let last = link.rsplit('/').next().unwrap_or(&link).to_string();
                [link.clone(), link.replace("modules/", "module-"), last]
                    .iter()
                    .find_map(|s| by_slug.get(s).copied())
            });
            for target in wikilinks.chain(linked_doc_ids(&content.markdown)) {
                if let Some(to) = page_ids.get(&target).filter(|to| *to != from) {
                    wiki.knowledge_graph
                        .add_edge(from.clone(), to.clone(), KgRelation::References, "links");
                }
            }
        }

        for mem in noema.active_memories() {
            for ent in &mem.entities {
                let ent_slug = normalize_slug(ent);
                let ent_id = format!("concept:{ent_slug}");
                wiki.knowledge_graph.upsert_node(KnowledgeGraphNode {
                    id: ent_id.clone(),
                    label: ent.clone(),
                    kind: KgNodeKind::Concept,
                    module: None,
                    path: None,
                    wiki_slug: None,
                    metadata: BTreeMap::new(),
                });
                if let Some(did) = mem.source_doc_id {
                    if let Some(doc) = active_docs.iter().find(|d| d.id == did) {
                        let page_id = format!("page:sources/{}-{}", doc.id, normalize_slug(&doc.title));
                        wiki.knowledge_graph.add_edge(
                            page_id,
                            ent_id.clone(),
                            KgRelation::References,
                            "mentions",
                        );
                    }
                }
            }
        }

        wiki.upsert_page(LlmWikiPage {
            slug: "overview".to_string(),
            title: "Workspace Overview".to_string(),
            kind: LlmWikiPageKind::Overview,
            summary: format!("Entry catalog covering {} workspace documents.", active_docs.len()),
            body_markdown: overview_lines.join("\n"),
            links: overview_links,
            tags: vec!["overview".to_string()],
            sources: Vec::new(),
            updated_at: "live".to_string(),
        });
        wiki
    }
}
