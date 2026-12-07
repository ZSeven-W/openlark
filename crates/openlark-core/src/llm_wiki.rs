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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::model::{BoardEdge, BoardNode, DocContent, DocMeta, WhiteboardDoc};
use crate::noema::{
    contains_secret_material, distill_doc_to_candidates, fusion_recall, review_decide,
    submit_candidate, NoemaMemoryKind, NoemaMemoryState, NoemaRecallHit, NoemaRememberRequest,
    NoemaReviewAction, NoemaScope, NoemaSensitivity, NoemaSubmitOutcome,
};
use crate::sdk::BoardSdk;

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
            Self::Module => "#1456F0",
            Self::Concept => "#6347F5",
            Self::Symbol => "#00A870",
            Self::Route => "#FF8800",
            Self::CliCommand => "#0E94E8",
            Self::McpTool => "#9333EA",
            Self::Table => "#D97706",
            Self::EnvVar => "#646A73",
            Self::File => "#475569",
            Self::WikiPage => "#2563EB",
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
        let from_s = from.into();
        let to_s = to.into();
        if from_s == to_s {
            return;
        }
        if self
            .edges
            .iter()
            .any(|e| e.from == from_s && e.to == to_s && e.relation == relation)
        {
            return;
        }
        self.edges.push(KnowledgeGraphEdge {
            from: from_s,
            to: to_s,
            relation,
            label: label.into(),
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
        nodes.sort_by(|a, b| {
            a.kind
                .rank()
                .cmp(&b.kind.rank())
                .then_with(|| {
                    deg.get(b.id.as_str())
                        .copied()
                        .unwrap_or(0)
                        .cmp(&deg.get(a.id.as_str()).copied().unwrap_or(0))
                })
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

    pub fn to_whiteboard(&self, doc_id: u64, max_nodes: usize) -> WhiteboardDoc {
        let (nodes, edges) = self.select_render_subset(max_nodes);
        let mut lanes: BTreeMap<usize, Vec<&KnowledgeGraphNode>> = BTreeMap::new();
        for n in &nodes {
            let lane = match n.kind {
                KgNodeKind::Concept => 0,
                KgNodeKind::Module => 1,
                KgNodeKind::Symbol => 2,
                KgNodeKind::Route | KgNodeKind::CliCommand | KgNodeKind::McpTool => 3,
                KgNodeKind::Table | KgNodeKind::EnvVar => 4,
                KgNodeKind::WikiPage | KgNodeKind::File => 5,
            };
            lanes.entry(lane).or_default().push(*n);
        }
        let mut board_nodes = Vec::new();
        let mut id_map: HashMap<&str, String> = HashMap::new();
        for (col_idx, (_, lane_nodes)) in lanes.into_iter().enumerate() {
            for (row_idx, n) in lane_nodes.into_iter().enumerate() {
                let bid = format!("kg_{}_{}", col_idx, row_idx);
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
                    x: 48.0 + (col_idx as f32) * 250.0,
                    y: 48.0 + (row_idx as f32) * 88.0,
                    w: 196.0,
                    h: 56.0,
                    color_hex: n.kind.color_hex().to_string(),
                    kind: n.kind.board_kind().to_string(),
                });
            }
        }
        let mut board_edges = Vec::new();
        for e in edges {
            if let (Some(from_id), Some(to_id)) = (id_map.get(e.from.as_str()), id_map.get(e.to.as_str())) {
                board_edges.push(BoardEdge {
                    from: from_id.clone(),
                    to: to_id.clone(),
                    label: e.relation.as_str().to_string(),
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
        let wb = self.to_whiteboard(0, max_nodes);
        BoardSdk::from_whiteboard(wb).render_svg()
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

fn infer_language(rel_path: &str) -> &'static str {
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
        Some("kt") => "Kotlin",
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

// ---------------------------------------------------------------------------
// Local Codebase Reverse-Engineering Compiler
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct ExtractedModule {
    slug: String,
    title: String,
    crate_or_pkg_name: Option<String>,
    root_prefix: String,
    sources: Vec<LlmWikiSourceRef>,
    languages: BTreeMap<String, usize>,
    total_lines: usize,
    purpose_hints: Vec<String>,
    symbols: Vec<String>,
    http_routes: Vec<String>,
    cli_commands: Vec<String>,
    mcp_tools: Vec<String>,
    db_tables: Vec<String>,
    env_vars: Vec<String>,
    raw_imports: BTreeSet<String>,
    manifest_deps: BTreeSet<String>,
    concepts: BTreeSet<String>,
    resolved_deps: Vec<String>,
    exported_sym_names: Vec<(String, String, String)>,
}

#[derive(Debug, Default)]
struct RootMetadata {
    project_name: Option<String>,
    description: Option<String>,
    readme_headings: Vec<String>,
    readme_bullets: Vec<String>,
    stack_deps: Vec<String>,
    has_dockerfile: bool,
}

fn classify_module_key(rel_path: &str) -> (String, String, String) {
    let parts: Vec<&str> = rel_path.split('/').collect();
    if parts.len() >= 2 && matches!(parts[0], "crates" | "packages" | "apps" | "services") {
        let name = parts[1].to_string();
        return (
            normalize_slug(&name),
            name.clone(),
            format!("{}/{}/", parts[0], parts[1]),
        );
    }
    if parts.len() >= 3 && parts[0] == "src" {
        let name = parts[1].to_string();
        return (normalize_slug(&name), name.clone(), format!("src/{}/", parts[1]));
    }
    if parts.len() >= 2 {
        let name = parts[0].to_string();
        return (normalize_slug(&name), name.clone(), format!("{}/", parts[0]));
    }
    ("root".to_string(), "root".to_string(), "./".to_string())
}

fn extract_package_name_from_cargo(toml: &str) -> Option<String> {
    let mut in_package = false;
    for raw in toml.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if in_package && line.starts_with("name") {
            if let Some((_, val)) = line.split_once('=') {
                let clean = val.trim().trim_matches('"').trim_matches('\'');
                if !clean.is_empty() {
                    return Some(clean.to_string());
                }
            }
        }
    }
    None
}

fn extract_dep_names_from_cargo(toml: &str) -> Vec<String> {
    let mut deps = Vec::new();
    let mut in_deps = false;
    for raw in toml.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_deps = line.contains("dependencies");
            continue;
        }
        if !in_deps || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, _)) = line.split_once('=') {
            let k = key.trim().split('.').next().unwrap_or("").trim();
            if !k.is_empty() {
                deps.push(k.to_string());
            }
        }
    }
    deps
}

fn extract_package_json_meta(json_str: &str) -> (Option<String>, Option<String>, Vec<String>) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return (None, None, Vec::new());
    };
    let name = val.get("name").and_then(|v| v.as_str()).map(str::to_string);
    let desc = val
        .get("description")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let mut deps = Vec::new();
    for key in ["dependencies", "devDependencies"] {
        if let Some(obj) = val.get(key).and_then(|v| v.as_object()) {
            for k in obj.keys() {
                deps.push(k.clone());
            }
        }
    }
    (name, desc, deps)
}

fn detect_concepts_in_text(rel_path: &str, content: &str) -> Vec<&'static str> {
    let hay = format!("{rel_path} {content}").to_ascii_lowercase();
    let rules: &[(&str, &[&str])] = &[
        ("authentication-security", &["auth", "jwt", "session", "mfa", "passkey", "dlp", "secret", "password", "bearer"]),
        ("storage-persistence", &["sqlite", "rusqlite", "postgres", "migration", "create table", "persist", "backup", "restore"]),
        ("http-rest-api", &["axum", "router", ".route(", "statuscode", "json(", "http", "endpoint"]),
        ("realtime-collaboration", &["websocket", "crdt", "yrs", "presence", "collab", "broadcast"]),
        ("ai-rag-memory", &["noema", "rag", "recall", "distill", "hippocampus", "cortex", "llm", "pageindex", "rrf"]),
        ("mcp-agent-protocol", &["jsonrpc", "tools/list", "tools/call", "mcp", "tool"]),
        ("cli-tooling", &["clap", "subcommand", "parser", "command::", "stdin", "stdout"]),
        ("ui-rendering", &["wgpu", "shader", "layout", "theme", "window", "render_", "viewport"]),
        ("document-codecs", &["docx", "xlsx", "pptx", "ooxml", "markdown", "html", "svg", "mermaid"]),
    ];
    let mut hits = Vec::new();
    for (concept, keywords) in rules {
        if keywords.iter().any(|kw| hay.contains(kw)) {
            hits.push(*concept);
        }
    }
    hits
}

fn scan_code_patterns(rel_path: &str, lang: &str, content: &str, module: &mut ExtractedModule) {
    static RE_RUST_SYM: OnceLock<Regex> = OnceLock::new();
    static RE_TS_SYM: OnceLock<Regex> = OnceLock::new();
    static RE_PY_SYM: OnceLock<Regex> = OnceLock::new();
    static RE_GO_SYM: OnceLock<Regex> = OnceLock::new();
    static RE_RUST_USE: OnceLock<Regex> = OnceLock::new();
    static RE_ROUTE: OnceLock<Regex> = OnceLock::new();
    static RE_MCP: OnceLock<Regex> = OnceLock::new();
    static RE_SQL: OnceLock<Regex> = OnceLock::new();
    static RE_ENV: OnceLock<Regex> = OnceLock::new();
    static RE_CLAP: OnceLock<Regex> = OnceLock::new();

    let re_rust_sym = RE_RUST_SYM.get_or_init(|| {
        Regex::new(r"(?m)^\s*pub(?:\(crate\))?\s+(?:async\s+)?(struct|enum|trait|fn|mod)\s+([A-Za-z_][A-Za-z0-9_]*)")
            .unwrap()
    });
    let re_ts_sym = RE_TS_SYM.get_or_init(|| {
        Regex::new(r"(?m)^\s*export\s+(?:default\s+)?(?:async\s+)?(function|class|interface|type|const)\s+([A-Za-z_][A-Za-z0-9_]*)")
            .unwrap()
    });
    let re_py_sym = RE_PY_SYM.get_or_init(|| {
        Regex::new(r"(?m)^(?:async\s+)?(def|class)\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap()
    });
    let re_go_sym = RE_GO_SYM.get_or_init(|| {
        Regex::new(r"(?m)^(?:func|type)\s+(?:\([^)]+\)\s*)?([A-Z][A-Za-z0-9_]*)").unwrap()
    });
    let re_rust_use = RE_RUST_USE.get_or_init(|| {
        Regex::new(r"(?m)^\s*(?:pub\s+)?use\s+([a-zA-Z_][a-zA-Z0-9_]*)::").unwrap()
    });
    let re_route = RE_ROUTE.get_or_init(|| {
        Regex::new(r#"(?i)(?:\.route|app\.(?:get|post|put|patch|delete)|router\.(?:get|post|put|patch|delete)|@(?:app|router)\.(?:get|post|put|delete)|HandleFunc)\s*\(\s*["'](/[^"']+)["']"#)
            .unwrap()
    });
    let re_mcp = RE_MCP.get_or_init(|| {
        Regex::new(r#""name"\s*:\s*"([a-z][a-z0-9_]{2,})""#).unwrap()
    });
    let re_sql = RE_SQL.get_or_init(|| {
        Regex::new(r"(?i)CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?([a-zA-Z_][a-zA-Z0-9_]*)")
            .unwrap()
    });
    let re_env = RE_ENV.get_or_init(|| {
        Regex::new(r#"(?:env::var|var_os|getenv|process\.env\.|env\s*=\s*)[\("']*([A-Z][A-Z0-9_]{2,})"#)
            .unwrap()
    });
    let re_clap = RE_CLAP.get_or_init(|| {
        Regex::new(r"(?s)#\[derive\([^\]]*Subcommand[^\]]*\)\]\s*pub\s+enum\s+([A-Za-z0-9_]+)\s*\{([^}]*)\}")
            .unwrap()
    });

    let push_unique = |target: &mut Vec<String>, item: String, max_len: usize| {
        if target.len() < max_len && !target.contains(&item) {
            target.push(item);
        }
    };

    // Module-level doc comment hints
    for line in content.lines().take(12) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("//!")
            .or_else(|| trimmed.strip_prefix("///"))
            .or_else(|| trimmed.strip_prefix('#').filter(|_| lang == "Python"))
        {
            let clean = rest.trim();
            if clean.len() > 12 && !clean.starts_with('[') && module.purpose_hints.len() < 4 {
                module.purpose_hints.push(format!("`{rel_path}`: {clean}"));
            }
        }
    }

    match lang {
        "Rust" => {
            for cap in re_rust_sym.captures_iter(content) {
                let sym = format!("{} `{}` (`{rel_path}`)", &cap[1], &cap[2]);
                push_unique(&mut module.symbols, sym, 48);
                if module.exported_sym_names.len() < 32 {
                    module.exported_sym_names.push((
                        cap[2].to_string(),
                        cap[1].to_string(),
                        rel_path.to_string(),
                    ));
                }
            }
            for cap in re_rust_use.captures_iter(content) {
                let ident = cap[1].replace('_', "-");
                if !matches!(ident.as_str(), "std" | "core" | "alloc" | "crate" | "self" | "super") {
                    module.raw_imports.insert(ident);
                }
            }
            for cap in re_clap.captures_iter(content) {
                let enum_name = &cap[1];
                let body = &cap[2];
                for line in body.lines() {
                    let t = line.trim();
                    if t.starts_with(|c: char| c.is_ascii_uppercase()) {
                        let var = t
                            .split(['(', '{', ',', ' '])
                            .next()
                            .unwrap_or("")
                            .trim();
                        if !var.is_empty() {
                            push_unique(
                                &mut module.cli_commands,
                                format!("{enum_name}::{var}"),
                                40,
                            );
                        }
                    }
                }
            }
        }
        "TypeScript" | "TSX" | "JavaScript" | "JSX" => {
            for cap in re_ts_sym.captures_iter(content) {
                let sym = format!("{} `{}` (`{rel_path}`)", &cap[1], &cap[2]);
                push_unique(&mut module.symbols, sym, 48);
                if module.exported_sym_names.len() < 32 {
                    module.exported_sym_names.push((
                        cap[2].to_string(),
                        cap[1].to_string(),
                        rel_path.to_string(),
                    ));
                }
            }
        }
        "Python" => {
            for cap in re_py_sym.captures_iter(content) {
                let name = &cap[2];
                if !name.starts_with('_') {
                    let sym = format!("{} `{name}` (`{rel_path}`)", &cap[1]);
                    push_unique(&mut module.symbols, sym, 48);
                    if module.exported_sym_names.len() < 32 {
                        module.exported_sym_names.push((
                            name.to_string(),
                            cap[1].to_string(),
                            rel_path.to_string(),
                        ));
                    }
                }
            }
        }
        "Go" => {
            for cap in re_go_sym.captures_iter(content) {
                let sym = format!("`{}` (`{rel_path}`)", &cap[1]);
                push_unique(&mut module.symbols, sym, 48);
                if module.exported_sym_names.len() < 32 {
                    module.exported_sym_names.push((
                        cap[1].to_string(),
                        "export".to_string(),
                        rel_path.to_string(),
                    ));
                }
            }
        }
        _ => {}
    }

    for cap in re_route.captures_iter(content) {
        push_unique(&mut module.http_routes, cap[1].to_string(), 64);
    }
    if rel_path.contains("mcp") {
        for cap in re_mcp.captures_iter(content) {
            let name = cap[1].to_string();
            if name.contains('_') {
                push_unique(&mut module.mcp_tools, name, 48);
            }
        }
    }
    for cap in re_sql.captures_iter(content) {
        push_unique(&mut module.db_tables, cap[1].to_string(), 32);
    }
    for cap in re_env.captures_iter(content) {
        push_unique(&mut module.env_vars, cap[1].to_string(), 32);
    }

    for c in detect_concepts_in_text(rel_path, content) {
        module.concepts.insert(c.to_string());
    }
}

fn parse_root_readme(content: &str, meta: &mut RootMetadata) {
    for raw in content.lines() {
        let line = raw.trim();
        if let Some(h1) = line.strip_prefix("# ") {
            if meta.project_name.is_none() {
                meta.project_name = Some(h1.trim().to_string());
            }
        } else if let Some(h2) = line.strip_prefix("## ") {
            if meta.readme_headings.len() < 8 {
                meta.readme_headings.push(h2.trim().to_string());
            }
        } else if (line.starts_with("- ") || line.starts_with("* "))
            && meta.readme_bullets.len() < 8
            && line.len() > 14
            && !contains_secret_material(line)
        {
            meta.readme_bullets.push(line.trim_start_matches(['-', '*', ' ']).to_string());
        } else if meta.description.is_none()
            && line.len() > 20
            && !line.starts_with('#')
            && !line.starts_with("![")
            && !line.starts_with('[')
            && !line.starts_with("```")
        {
            meta.description = Some(line.to_string());
        }
    }
}

/// Compile a local repository's source files into a complete three-layer [`LlmWiki`]
/// (`overview`, `architecture`, `apis/surfaces`, `modules/*`, `concepts/*`, `index.md`,
/// `SCHEMA.md`, `log.md`) and distill key facts/decisions into [`NoemaMemoryState`].
pub fn reverse_engineer_codebase(
    files: &[CodebaseFileInput],
    opts: ReverseCodebaseOptions,
    noema: &mut NoemaMemoryState,
) -> ReverseCodebaseOutcome {
    let mut root_meta = RootMetadata::default();
    let mut modules: BTreeMap<String, ExtractedModule> = BTreeMap::new();
    let mut all_source_refs = Vec::new();
    let mut language_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_lines = 0usize;

    let mut sorted_files: Vec<&CodebaseFileInput> = files.iter().collect();
    sorted_files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));

    for file in &sorted_files {
        let rel = file.rel_path.trim_start_matches("./").replace('\\', "/");
        if rel.is_empty() {
            continue;
        }
        let lang = infer_language(&rel).to_string();
        let line_count = file.content.lines().count();
        total_lines += line_count;
        *language_counts.entry(lang.clone()).or_insert(0) += 1;

        let src_ref = LlmWikiSourceRef {
            path: rel.clone(),
            fingerprint: fingerprint_str(&file.content),
            language: lang.clone(),
            line_count,
            ingested_at: opts.now_label.clone(),
        };
        all_source_refs.push(src_ref.clone());

        if rel.eq_ignore_ascii_case("README.md") {
            parse_root_readme(&file.content, &mut root_meta);
        } else if rel == "Cargo.toml" {
            if let Some(pkg) = extract_package_name_from_cargo(&file.content) {
                root_meta.project_name.get_or_insert(pkg);
            }
            for dep in extract_dep_names_from_cargo(&file.content) {
                if root_meta.stack_deps.len() < 16 && !root_meta.stack_deps.contains(&dep) {
                    root_meta.stack_deps.push(dep);
                }
            }
        } else if rel == "package.json" {
            let (pkg, desc, deps) = extract_package_json_meta(&file.content);
            if root_meta.project_name.is_none() {
                root_meta.project_name = pkg;
            }
            if root_meta.description.is_none() {
                root_meta.description = desc;
            }
            for d in deps {
                if root_meta.stack_deps.len() < 16 && !root_meta.stack_deps.contains(&d) {
                    root_meta.stack_deps.push(d);
                }
            }
        } else if rel.ends_with("Dockerfile") {
            root_meta.has_dockerfile = true;
        }

        let (mod_slug, mod_title, mod_prefix) = classify_module_key(&rel);
        let entry = modules
            .entry(mod_slug.clone())
            .or_insert_with(|| ExtractedModule {
                slug: mod_slug.clone(),
                title: mod_title.clone(),
                root_prefix: mod_prefix,
                ..Default::default()
            });

        *entry.languages.entry(lang.clone()).or_insert(0) += 1;
        entry.total_lines += line_count;
        entry.sources.push(src_ref);

        if rel.ends_with("/Cargo.toml") {
            if let Some(name) = extract_package_name_from_cargo(&file.content) {
                entry.crate_or_pkg_name = Some(name);
            }
            for dep in extract_dep_names_from_cargo(&file.content) {
                entry.manifest_deps.insert(normalize_slug(&dep));
            }
        } else if rel.ends_with("/package.json") {
            let (name, _, deps) = extract_package_json_meta(&file.content);
            if let Some(n) = name {
                entry.crate_or_pkg_name = Some(n);
            }
            for dep in deps {
                entry.manifest_deps.insert(normalize_slug(&dep));
            }
        }

        scan_code_patterns(&rel, &lang, &file.content, entry);
    }

    // Build lookup from package/slug aliases -> canonical module slug for dependency edge resolution.
    let mut alias_to_slug: HashMap<String, String> = HashMap::new();
    for (slug, m) in &modules {
        alias_to_slug.insert(slug.clone(), slug.clone());
        alias_to_slug.insert(slug.replace('_', "-"), slug.clone());
        if let Some(pkg) = &m.crate_or_pkg_name {
            alias_to_slug.insert(normalize_slug(pkg), slug.clone());
        }
    }

    let mut concept_to_modules: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut total_symbols = 0usize;
    let mut total_routes = 0usize;

    let module_keys: Vec<String> = modules.keys().cloned().collect();
    for key in &module_keys {
        if let Some(m) = modules.get_mut(key) {
            total_symbols += m.symbols.len();
            total_routes += m.http_routes.len();
            let mut deps = BTreeSet::new();
            for raw in m.manifest_deps.iter().chain(m.raw_imports.iter()) {
                if let Some(target_slug) = alias_to_slug.get(raw) {
                    if target_slug != &m.slug {
                        deps.insert(target_slug.clone());
                    }
                }
            }
            m.resolved_deps = deps.into_iter().collect();
            for c in &m.concepts {
                concept_to_modules
                    .entry(c.clone())
                    .or_default()
                    .push(m.slug.clone());
            }
        }
    }

    // Retain concepts shared across >= 2 modules (or all if only 1 module exists).
    let active_concepts: BTreeMap<String, Vec<String>> = concept_to_modules
        .into_iter()
        .filter(|(_, mods)| mods.len() >= 2 || modules.len() <= 1)
        .collect();

    let wiki_title = if opts.name.trim().is_empty() {
        root_meta
            .project_name
            .clone()
            .unwrap_or_else(|| "Codebase Knowledge Wiki".to_string())
    } else {
        opts.name.clone()
    };
    let wiki_desc = root_meta.description.clone().unwrap_or_else(|| {
        format!(
            "Reverse-engineered LLM-Wiki covering {} source files and {} modules.",
            all_source_refs.len(),
            modules.len()
        )
    });

    let mut wiki = LlmWiki::new(wiki_title.clone(), wiki_desc.clone(), opts.repo_root.clone());
    for src in all_source_refs {
        wiki.upsert_source_ref(src);
    }

    // Build `apis/surfaces` page if HTTP routes, MCP tools, DB tables, CLI commands, or env vars exist.
    let mut all_routes: Vec<(String, String)> = Vec::new();
    let mut all_mcp: Vec<(String, String)> = Vec::new();
    let mut all_cli: Vec<(String, String)> = Vec::new();
    let mut all_tables: Vec<(String, String)> = Vec::new();
    let mut all_env: Vec<(String, String)> = Vec::new();

    for m in modules.values() {
        for r in &m.http_routes {
            all_routes.push((r.clone(), m.slug.clone()));
        }
        for t in &m.mcp_tools {
            all_mcp.push((t.clone(), m.slug.clone()));
        }
        for c in &m.cli_commands {
            all_cli.push((c.clone(), m.slug.clone()));
        }
        for tb in &m.db_tables {
            all_tables.push((tb.clone(), m.slug.clone()));
        }
        for e in &m.env_vars {
            all_env.push((e.clone(), m.slug.clone()));
        }
    }

    let has_surfaces = !all_routes.is_empty()
        || !all_mcp.is_empty()
        || !all_cli.is_empty()
        || !all_tables.is_empty()
        || !all_env.is_empty();

    if has_surfaces {
        let mut s_body = String::from("# APIs, CLI & Persistence Surfaces\n\nCross-module runtime interfaces discovered automatically from source files.\n\n");
        let mut s_links = vec!["overview".to_string(), "architecture".to_string()];

        if !all_routes.is_empty() {
            s_body.push_str("## HTTP / REST Routes\n\n");
            for (r, mslug) in all_routes.iter().take(80) {
                s_body.push_str(&format!("- `{r}` — [[modules/{mslug}]]\n"));
                let ml = format!("modules/{mslug}");
                if !s_links.contains(&ml) {
                    s_links.push(ml);
                }
            }
            s_body.push('\n');
        }
        if !all_cli.is_empty() {
            s_body.push_str("## CLI Subcommands\n\n");
            for (c, mslug) in all_cli.iter().take(60) {
                s_body.push_str(&format!("- `{c}` — [[modules/{mslug}]]\n"));
                let ml = format!("modules/{mslug}");
                if !s_links.contains(&ml) {
                    s_links.push(ml);
                }
            }
            s_body.push('\n');
        }
        if !all_mcp.is_empty() {
            s_body.push_str("## MCP Tools\n\n");
            for (t, mslug) in all_mcp.iter().take(60) {
                s_body.push_str(&format!("- `{t}` — [[modules/{mslug}]]\n"));
                let ml = format!("modules/{mslug}");
                if !s_links.contains(&ml) {
                    s_links.push(ml);
                }
            }
            s_body.push('\n');
        }
        if !all_tables.is_empty() {
            s_body.push_str("## Database Tables\n\n");
            for (tb, mslug) in all_tables.iter().take(40) {
                s_body.push_str(&format!("- `{tb}` — [[modules/{mslug}]]\n"));
            }
            s_body.push('\n');
        }
        if !all_env.is_empty() {
            s_body.push_str("## Environment Variables\n\n");
            for (ev, mslug) in all_env.iter().take(40) {
                s_body.push_str(&format!("- `{ev}` — [[modules/{mslug}]]\n"));
            }
            s_body.push('\n');
        }

        wiki.upsert_page(LlmWikiPage {
            slug: "apis/surfaces".to_string(),
            title: "APIs, CLI & Data Surfaces".to_string(),
            kind: LlmWikiPageKind::Api,
            summary: format!(
                "{} HTTP routes, {} CLI commands, {} MCP tools, {} SQL tables.",
                all_routes.len(),
                all_cli.len(),
                all_mcp.len(),
                all_tables.len()
            ),
            body_markdown: s_body,
            links: s_links,
            tags: vec!["api".to_string(), "cli".to_string(), "mcp".to_string()],
            sources: Vec::new(),
            updated_at: opts.now_label.clone(),
        });
    }

    // Build `concepts/<c>` pages
    for (concept, mod_slugs) in &active_concepts {
        let title = concept
            .split('-')
            .map(|w| {
                let mut ch = w.chars();
                match ch.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), ch.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let mut links = vec!["architecture".to_string()];
        let mut c_body = format!(
            "# Concept: {title}\n\nCross-cutting concern spanning {} module(s).\n\n## Participating Modules\n\n",
            mod_slugs.len()
        );
        for ms in mod_slugs {
            c_body.push_str(&format!("- [[modules/{ms}]]\n"));
            links.push(format!("modules/{ms}"));
        }
        wiki.upsert_page(LlmWikiPage {
            slug: format!("concepts/{concept}"),
            title,
            kind: LlmWikiPageKind::Concept,
            summary: format!("Cross-module concern shared across {} module(s).", mod_slugs.len()),
            body_markdown: c_body,
            links,
            tags: vec!["concept".to_string(), concept.clone()],
            sources: Vec::new(),
            updated_at: opts.now_label.clone(),
        });
    }

    // Build `modules/<slug>` pages
    for m in modules.values() {
        let mut m_links = vec!["overview".to_string(), "architecture".to_string()];
        let primary_lang = m
            .languages
            .iter()
            .max_by_key(|(_, cnt)| *cnt)
            .map(|(l, _)| l.clone())
            .unwrap_or_else(|| "Mixed".to_string());
        let mut m_body = format!(
            "# Module: `{}`\n\n- **Directory**: `{}`\n- **Primary Language**: {} ({} files, {} lines)\n",
            m.title,
            m.root_prefix,
            primary_lang,
            m.sources.len(),
            m.total_lines
        );
        if let Some(pkg) = &m.crate_or_pkg_name {
            m_body.push_str(&format!("- **Package / Crate**: `{pkg}`\n"));
        }

        if !m.purpose_hints.is_empty() {
            m_body.push_str("\n## Module Purpose & Doc Hints\n\n");
            for hint in &m.purpose_hints {
                m_body.push_str(&format!("- {hint}\n"));
            }
        }

        if !m.resolved_deps.is_empty() {
            m_body.push_str("\n## Internal Dependencies\n\n");
            for dep in &m.resolved_deps {
                m_body.push_str(&format!("- [[modules/{dep}]]\n"));
                m_links.push(format!("modules/{dep}"));
            }
        }

        let mod_concepts: Vec<String> = m
            .concepts
            .iter()
            .filter(|c| active_concepts.contains_key(*c))
            .cloned()
            .collect();
        if !mod_concepts.is_empty() {
            m_body.push_str("\n## Cross-Cutting Concepts\n\n");
            for c in mod_concepts {
                m_body.push_str(&format!("- [[concepts/{c}]]\n"));
                m_links.push(format!("concepts/{c}"));
            }
        }

        if !m.symbols.is_empty() {
            m_body.push_str("\n## Public API & Key Symbols\n\n");
            for sym in &m.symbols {
                m_body.push_str(&format!("- {sym}\n"));
            }
        }

        if !m.http_routes.is_empty() || !m.cli_commands.is_empty() || !m.mcp_tools.is_empty() {
            m_body.push_str("\n## Exposed Surfaces\n\nSee [[apis/surfaces]] for full cross-repo catalog:\n\n");
            if has_surfaces {
                m_links.push("apis/surfaces".to_string());
            }
            for r in m.http_routes.iter().take(20) {
                m_body.push_str(&format!("- Route: `{r}`\n"));
            }
            for c in m.cli_commands.iter().take(20) {
                m_body.push_str(&format!("- CLI: `{c}`\n"));
            }
            for t in m.mcp_tools.iter().take(20) {
                m_body.push_str(&format!("- MCP: `{t}`\n"));
            }
        }

        m_body.push_str("\n## Source Inventory\n\n");
        for src in &m.sources {
            m_body.push_str(&format!(
                "- `{}` ({}, {} lines)\n",
                src.path, src.language, src.line_count
            ));
        }

        wiki.upsert_page(LlmWikiPage {
            slug: format!("modules/{}", m.slug),
            title: format!("Module: {}", m.title),
            kind: LlmWikiPageKind::Module,
            summary: format!(
                "{} files ({primary_lang}, {} lines), {} symbols, {} deps.",
                m.sources.len(),
                m.total_lines,
                m.symbols.len(),
                m.resolved_deps.len()
            ),
            body_markdown: m_body,
            links: m_links,
            tags: vec![
                "module".to_string(),
                primary_lang.to_ascii_lowercase(),
                m.slug.clone(),
            ],
            sources: m.sources.clone(),
            updated_at: opts.now_label.clone(),
        });
    }

    // Build `architecture` page with Mermaid dependency flowchart
    let mut arch_body = format!(
        "# {wiki_title} — Architecture\n\nGenerated structural map across {} module(s).\n\n## Module Dependency Graph\n\n```mermaid\nflowchart LR\n",
        modules.len()
    );
    let mut arch_links = vec!["overview".to_string(), "graph/knowledge-graph".to_string()];
    if has_surfaces {
        arch_links.push("apis/surfaces".to_string());
    }
    let mut has_edges = false;
    for m in modules.values() {
        let safe_id = m.slug.replace('-', "_");
        arch_body.push_str(&format!("  {safe_id}[\"{}\"]\n", m.title));
        arch_links.push(format!("modules/{}", m.slug));
        for dep in &m.resolved_deps {
            let safe_dep = dep.replace('-', "_");
            arch_body.push_str(&format!("  {safe_id} --> {safe_dep}\n"));
            has_edges = true;
        }
    }
    if !has_edges && modules.len() > 1 {
        arch_body.push_str("  %% No explicit inter-module imports detected in scanned subset\n");
    }
    arch_body.push_str("```\n\n## Module Breakdown\n\n");
    for m in modules.values() {
        arch_body.push_str(&format!(
            "- [[modules/{}]] — {} files, {} symbols, deps: [{}]\n",
            m.slug,
            m.sources.len(),
            m.symbols.len(),
            m.resolved_deps
                .iter()
                .map(|d| format!("[[modules/{d}]]"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !active_concepts.is_empty() {
        arch_body.push_str("\n## Cross-Cutting Architectural Concerns\n\n");
        for c in active_concepts.keys() {
            arch_body.push_str(&format!("- [[concepts/{c}]]\n"));
            arch_links.push(format!("concepts/{c}"));
        }
    }
    if has_surfaces {
        arch_body.push_str("\n## Runtime Surfaces\n\n- [[apis/surfaces]]\n");
    }
    arch_body.push_str("\n## Knowledge Graph\n\n- [[graph/knowledge-graph]] — Full entity-relation graph across modules, symbols, routes, tables & concepts\n");
    wiki.upsert_page(LlmWikiPage {
        slug: "architecture".to_string(),
        title: format!("{wiki_title} Architecture"),
        kind: LlmWikiPageKind::Architecture,
        summary: format!(
            "Dependency graph and structural breakdown across {} modules.",
            modules.len()
        ),
        body_markdown: arch_body,
        links: arch_links,
        tags: vec!["architecture".to_string(), "mermaid".to_string()],
        sources: Vec::new(),
        updated_at: opts.now_label.clone(),
    });

    // Build `overview` page
    let mut ov_links = vec!["architecture".to_string(), "graph/knowledge-graph".to_string()];
    if has_surfaces {
        ov_links.push("apis/surfaces".to_string());
    }
    for slug in modules.keys() {
        ov_links.push(format!("modules/{slug}"));
    }
    for c in active_concepts.keys() {
        ov_links.push(format!("concepts/{c}"));
    }

    let lang_summary = language_counts
        .iter()
        .map(|(l, n)| format!("{l}: {n}"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut ov_body = format!(
        "# {wiki_title} — Overview\n\n{wiki_desc}\n\n## Repository Snapshot\n\n- **Files analyzed**: {} ({total_lines} lines)\n- **Languages**: {lang_summary}\n- **Modules**: {} · **Extracted public symbols**: {total_symbols} · **HTTP routes**: {total_routes}\n- **Container build**: {}\n\n## Core Navigation\n\n- [[architecture]] — Crate/module dependency graph & invariants\n- [[graph/knowledge-graph]] — Entity-relation Knowledge Graph (modules, symbols, routes, tables, concepts)\n",
        files.len(),
        modules.len(),
        if root_meta.has_dockerfile { "Dockerfile detected" } else { "No root Dockerfile" }
    );
    if has_surfaces {
        ov_body.push_str("- [[apis/surfaces]] — HTTP endpoints, CLI commands, MCP tools, DB tables & env config\n");
    }
    if !root_meta.stack_deps.is_empty() {
        ov_body.push_str(&format!(
            "\n## Declared Dependencies Sample\n\n{}\n",
            root_meta
                .stack_deps
                .iter()
                .map(|d| format!("- `{d}`"))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    if !root_meta.readme_bullets.is_empty() {
        ov_body.push_str("\n## Key README Highlights\n\n");
        for b in &root_meta.readme_bullets {
            ov_body.push_str(&format!("- {b}\n"));
        }
    }
    ov_body.push_str("\n## Modules\n\n");
    for m in modules.values() {
        ov_body.push_str(&format!(
            "- [[modules/{}]] — {} files, {} lines, {} symbols\n",
            m.slug,
            m.sources.len(),
            m.total_lines,
            m.symbols.len()
        ));
    }
    if !active_concepts.is_empty() {
        ov_body.push_str("\n## Concepts\n\n");
        for c in active_concepts.keys() {
            ov_body.push_str(&format!("- [[concepts/{c}]]\n"));
        }
    }

    wiki.upsert_page(LlmWikiPage {
        slug: "overview".to_string(),
        title: format!("{wiki_title} Overview"),
        kind: LlmWikiPageKind::Overview,
        summary: format!(
            "High-level knowledge map of {wiki_title} ({} files, {} modules).",
            files.len(),
            modules.len()
        ),
        body_markdown: ov_body,
        links: ov_links,
        tags: vec!["overview".to_string()],
        sources: Vec::new(),
        updated_at: opts.now_label.clone(),
    });

    // Distill reverse-engineered codebase facts into Noema memory (with secret-gate enforcement).
    let mut mem_requests: Vec<NoemaRememberRequest> = Vec::new();
    mem_requests.push(NoemaRememberRequest {
        text: format!(
            "Codebase `{wiki_title}` comprises {} modules ({} files, {} lines) with languages [{}].",
            modules.len(),
            files.len(),
            total_lines,
            lang_summary
        ),
        scope: NoemaScope::Project,
        kind: NoemaMemoryKind::Fact,
        sensitivity: NoemaSensitivity::Internal,
        tags: vec!["codebase".to_string(), "architecture".to_string()],
        entities: vec![wiki_title.clone()],
        source_doc_id: None,
        source_doc_title: Some("overview".to_string()),
        wiki_space_id: None,
        confidence: 0.94,
        importance: 0.85,
    });

    for m in modules.values().take(16) {
        let mut detail = format!(
            "Module `{}` (`{}`) has {} source files ({} lines)",
            m.title,
            m.root_prefix,
            m.sources.len(),
            m.total_lines
        );
        if !m.resolved_deps.is_empty() {
            detail.push_str(&format!(" and depends on [{}]", m.resolved_deps.join(", ")));
        }
        if !m.http_routes.is_empty() {
            detail.push_str(&format!(
                "; exposes {} HTTP routes (e.g. {})",
                m.http_routes.len(),
                m.http_routes
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        detail.push('.');
        mem_requests.push(NoemaRememberRequest {
            text: detail,
            scope: NoemaScope::Project,
            kind: NoemaMemoryKind::Decision,
            sensitivity: NoemaSensitivity::Internal,
            tags: vec!["module".to_string(), m.slug.clone()],
            entities: vec![m.title.clone()],
            source_doc_id: None,
            source_doc_title: Some(format!("modules/{}", m.slug)),
            wiki_space_id: None,
            confidence: 0.90,
            importance: 0.78,
        });
    }

    // Surface suspicious secret lines through the Noema secret gate so credentials are blocked & audited.
    for file in &sorted_files {
        for line in file.content.lines() {
            let t = line.trim();
            if t.len() > 8 && t.len() <= 220 && contains_secret_material(t) {
                mem_requests.push(NoemaRememberRequest {
                    text: t.to_string(),
                    scope: NoemaScope::Project,
                    kind: NoemaMemoryKind::Constraint,
                    sensitivity: NoemaSensitivity::Secret,
                    tags: vec!["secret-scan".to_string()],
                    entities: Vec::new(),
                    source_doc_id: None,
                    source_doc_title: Some(file.rel_path.clone()),
                    wiki_space_id: None,
                    confidence: 1.0,
                    importance: 0.9,
                });
                break;
            }
        }
    }

    let mut memories_queued = 0usize;
    let mut memories_auto_accepted = 0usize;
    let mut secrets_rejected = 0usize;

    for req in mem_requests {
        let outcome = submit_candidate(noema, req, "llm-wiki-reverse", &opts.now_label);
        match outcome {
            NoemaSubmitOutcome::Queued { candidate_id } => {
                if opts.auto_accept_memories {
                    if review_decide(
                        noema,
                        &candidate_id,
                        NoemaReviewAction::Accept,
                        "llm-wiki-reverse",
                        &opts.now_label,
                    )
                    .is_ok()
                    {
                        memories_auto_accepted += 1;
                    } else {
                        memories_queued += 1;
                    }
                } else {
                    memories_queued += 1;
                }
            }
            NoemaSubmitOutcome::AutoAccepted { .. } => memories_auto_accepted += 1,
            NoemaSubmitOutcome::RejectedSecret => secrets_rejected += 1,
            NoemaSubmitOutcome::DuplicatePending { .. }
            | NoemaSubmitOutcome::PolicyDenied { .. } => {}
        }
    }

    // Build Code Knowledge Graph (`wiki.knowledge_graph`) + `graph/knowledge-graph` compiled page
    let mut kg = CodeKnowledgeGraph::new(wiki_title.clone(), opts.repo_root.clone());
    let mut sym_index: HashMap<String, (String, String)> = HashMap::new();

    for c in active_concepts.keys() {
        kg.upsert_node(KnowledgeGraphNode {
            id: format!("concept:{c}"),
            label: c.clone(),
            kind: KgNodeKind::Concept,
            module: None,
            path: None,
            wiki_slug: Some(format!("concepts/{c}")),
            metadata: BTreeMap::new(),
        });
    }

    for m in modules.values() {
        let mod_id = format!("mod:{}", m.slug);
        let mut meta = BTreeMap::new();
        meta.insert("files".to_string(), m.sources.len().to_string());
        meta.insert("lines".to_string(), m.total_lines.to_string());
        kg.upsert_node(KnowledgeGraphNode {
            id: mod_id.clone(),
            label: m.title.clone(),
            kind: KgNodeKind::Module,
            module: Some(m.slug.clone()),
            path: Some(m.root_prefix.clone()),
            wiki_slug: Some(format!("modules/{}", m.slug)),
            metadata: meta,
        });

        for dep in &m.resolved_deps {
            kg.add_edge(
                mod_id.clone(),
                format!("mod:{dep}"),
                KgRelation::DependsOn,
                "depends_on",
            );
        }
        for c in &m.concepts {
            if active_concepts.contains_key(c) {
                kg.add_edge(
                    mod_id.clone(),
                    format!("concept:{c}"),
                    KgRelation::Implements,
                    "implements",
                );
            }
        }
        for (sym_name, sym_kind, sym_path) in m.exported_sym_names.iter().take(10) {
            let sym_id = format!("sym:{}:{sym_name}", m.slug);
            let mut smeta = BTreeMap::new();
            smeta.insert("symKind".to_string(), sym_kind.clone());
            kg.upsert_node(KnowledgeGraphNode {
                id: sym_id.clone(),
                label: sym_name.clone(),
                kind: KgNodeKind::Symbol,
                module: Some(m.slug.clone()),
                path: Some(sym_path.clone()),
                wiki_slug: Some(format!("modules/{}", m.slug)),
                metadata: smeta,
            });
            kg.add_edge(mod_id.clone(), sym_id.clone(), KgRelation::Contains, "exports");
            if sym_name.len() >= 4 && !sym_index.contains_key(sym_name) {
                sym_index.insert(sym_name.clone(), (m.slug.clone(), sym_id));
            }
        }
        for route in m.http_routes.iter().take(24) {
            let rid = format!("route:{route}");
            kg.upsert_node(KnowledgeGraphNode {
                id: rid.clone(),
                label: route.clone(),
                kind: KgNodeKind::Route,
                module: Some(m.slug.clone()),
                path: None,
                wiki_slug: Some("apis/surfaces".to_string()),
                metadata: BTreeMap::new(),
            });
            kg.add_edge(mod_id.clone(), rid, KgRelation::ExposesRoute, "exposes_route");
        }
        for cmd in m.cli_commands.iter().take(20) {
            let cid = format!("cli:{cmd}");
            kg.upsert_node(KnowledgeGraphNode {
                id: cid.clone(),
                label: cmd.clone(),
                kind: KgNodeKind::CliCommand,
                module: Some(m.slug.clone()),
                path: None,
                wiki_slug: Some("apis/surfaces".to_string()),
                metadata: BTreeMap::new(),
            });
            kg.add_edge(mod_id.clone(), cid, KgRelation::ExposesCli, "exposes_cli");
        }
        for tool in m.mcp_tools.iter().take(20) {
            let tid = format!("mcp:{tool}");
            kg.upsert_node(KnowledgeGraphNode {
                id: tid.clone(),
                label: tool.clone(),
                kind: KgNodeKind::McpTool,
                module: Some(m.slug.clone()),
                path: None,
                wiki_slug: Some("apis/surfaces".to_string()),
                metadata: BTreeMap::new(),
            });
            kg.add_edge(mod_id.clone(), tid, KgRelation::ExposesMcp, "exposes_mcp");
        }
        for table in m.db_tables.iter().take(16) {
            let tbid = format!("table:{table}");
            kg.upsert_node(KnowledgeGraphNode {
                id: tbid.clone(),
                label: table.clone(),
                kind: KgNodeKind::Table,
                module: Some(m.slug.clone()),
                path: None,
                wiki_slug: Some("apis/surfaces".to_string()),
                metadata: BTreeMap::new(),
            });
            kg.add_edge(
                mod_id.clone(),
                tbid,
                KgRelation::PersistsTable,
                "persists_table",
            );
        }
        for env_name in m.env_vars.iter().take(16) {
            let eid = format!("env:{env_name}");
            kg.upsert_node(KnowledgeGraphNode {
                id: eid.clone(),
                label: env_name.clone(),
                kind: KgNodeKind::EnvVar,
                module: Some(m.slug.clone()),
                path: None,
                wiki_slug: Some("apis/surfaces".to_string()),
                metadata: BTreeMap::new(),
            });
            kg.add_edge(mod_id.clone(), eid, KgRelation::ReadsEnv, "reads_env");
        }
    }

    // Cross-module symbol reference edges
    if !sym_index.is_empty() {
        static RE_IDENT: OnceLock<Regex> = OnceLock::new();
        let re_ident =
            RE_IDENT.get_or_init(|| Regex::new(r"\b[A-Za-z_][A-Za-z0-9_]{3,}\b").unwrap());
        let mut ref_counts: HashMap<String, usize> = HashMap::new();
        for file in &sorted_files {
            let rel = file.rel_path.trim_start_matches("./").replace('\\', "/");
            if rel.is_empty() {
                continue;
            }
            let (caller_slug, _, _) = classify_module_key(&rel);
            let count = ref_counts.entry(caller_slug.clone()).or_insert(0);
            if *count >= 24 {
                continue;
            }
            let mut seen_in_file = HashSet::new();
            for m in re_ident.find_iter(&file.content) {
                let ident = m.as_str();
                if let Some((owner_slug, sym_id)) = sym_index.get(ident) {
                    if owner_slug != &caller_slug && seen_in_file.insert(sym_id.clone()) {
                        kg.add_edge(
                            format!("mod:{caller_slug}"),
                            sym_id.clone(),
                            KgRelation::References,
                            "references",
                        );
                        *count += 1;
                        if *count >= 24 {
                            break;
                        }
                    }
                }
            }
        }
    }

    let kg_stats = kg.stats();
    let mut kg_body = format!(
        "# {wiki_title} — Code Knowledge Graph\n\nStructured entity-relation graph extracted from `{}` ({} nodes, {} edges).\n\n## Top Architectural Hubs\n\n",
        files.len(),
        kg_stats.total_nodes,
        kg_stats.total_edges
    );
    for hub in &kg_stats.top_hubs {
        kg_body.push_str(&format!(
            "- **{}** (`{}`, `{}`) — degree {} (in: {}, out: {})\n",
            hub.label,
            hub.kind.as_str(),
            hub.id,
            hub.degree,
            hub.in_degree,
            hub.out_degree
        ));
    }
    kg_body.push_str("\n## Clustered Entity-Relation Diagram\n\n```mermaid\n");
    kg_body.push_str(&kg.to_mermaid(60));
    kg_body.push_str("```\n");

    let mut kg_links = vec!["overview".to_string(), "architecture".to_string()];
    for slug in modules.keys() {
        kg_links.push(format!("modules/{slug}"));
    }
    wiki.upsert_page(LlmWikiPage {
        slug: "graph/knowledge-graph".to_string(),
        title: format!("{wiki_title} Knowledge Graph"),
        kind: LlmWikiPageKind::Architecture,
        summary: format!(
            "Code Knowledge Graph: {} entities and {} relations across modules, symbols, and surfaces.",
            kg_stats.total_nodes, kg_stats.total_edges
        ),
        body_markdown: kg_body,
        links: kg_links,
        tags: vec!["knowledge-graph".to_string(), "mermaid".to_string()],
        sources: Vec::new(),
        updated_at: opts.now_label.clone(),
    });
    let graph_nodes = kg.nodes.len();
    let graph_edges = kg.edges.len();
    wiki.knowledge_graph = kg;

    let page_list: Vec<String> = wiki.pages.iter().map(|p| p.slug.clone()).collect();
    wiki.append_log(
        "reverse-codebase",
        format!(
            "Reverse-engineered {} files into {} modules, {} wiki pages & Knowledge Graph ({} nodes, {} edges) (queued={}, auto={}, secrets_rejected={})",
            files.len(),
            modules.len(),
            wiki.pages.len(),
            graph_nodes,
            graph_edges,
            memories_queued,
            memories_auto_accepted,
            secrets_rejected
        ),
        page_list,
        opts.now_label,
    );

    ReverseCodebaseOutcome {
        wiki,
        files_analyzed: files.len(),
        modules_detected: modules.len(),
        symbols_extracted: total_symbols,
        routes_detected: total_routes,
        graph_nodes,
        graph_edges,
        memories_queued,
        memories_auto_accepted,
        secrets_rejected,
    }
}
