//! Portable Noema Memory & LLM-Wiki Knowledge Engine for OpenLark.
//!
//! Mirrors `ZSeven-W/noema` (`noema-core`) concepts cleanly across all platforms
//! (including `wasm32-unknown-unknown`):
//! - **Hippocampus review queue** (`NoemaCandidate` inbox with `Accept` / `Reject` / `Edit` / `Merge`)
//! - **Cortex durable memories** (`NoemaMemoryRecord` with scope, sensitivity, entities, tags, links)
//! - **Secret & credential gate** (`contains_secret_material`) + **payload-free audit log**
//! - **PageIndex LLM-Wiki catalog** (`NoemaPageIndex`, `to_markdown()`)
//! - **3-source Reciprocal Rank Fusion recall** (BM25 Lexical + PageIndex + Multi-Hop Graph)
//! - **Document-to-memory distillation** (`distill_doc_to_candidates`)
//!
//! When built on native targets with `--features noema`, [`NativeNoemaBridge`]
//! additionally persists records and runs recall through `noema-core`'s real
//! `NoemaEngine` (`Markdown + JSON frontmatter` cortex & `hippocampus/*.jsonl`).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use regex::{Regex, RegexSet};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoemaScope {
    #[default]
    User,
    Project,
    Team,
    Org,
}

impl NoemaScope {
    pub const ALL: [Self; 4] = [Self::User, Self::Project, Self::Team, Self::Org];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::User => "个人",
            Self::Project => "项目",
            Self::Team => "团队",
            Self::Org => "组织",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::User => "User",
            Self::Project => "Project",
            Self::Team => "Team",
            Self::Org => "Org",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoemaLayer {
    #[default]
    Cortex,
    Deep,
    Tombstone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoemaMemoryKind {
    Preference,
    Decision,
    Constraint,
    #[default]
    Fact,
    Reference,
    Workflow,
    Warning,
    ErrorFix,
}

impl NoemaMemoryKind {
    pub const ALL: [Self; 8] = [
        Self::Decision,
        Self::Fact,
        Self::Constraint,
        Self::Workflow,
        Self::Preference,
        Self::Reference,
        Self::Warning,
        Self::ErrorFix,
    ];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Preference => "偏好",
            Self::Decision => "决策",
            Self::Constraint => "约束",
            Self::Fact => "事实",
            Self::Reference => "参考",
            Self::Workflow => "流程",
            Self::Warning => "警示",
            Self::ErrorFix => "排障",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::Preference => "Preference",
            Self::Decision => "Decision",
            Self::Constraint => "Constraint",
            Self::Fact => "Fact",
            Self::Reference => "Reference",
            Self::Workflow => "Workflow",
            Self::Warning => "Warning",
            Self::ErrorFix => "ErrorFix",
        }
    }

    pub fn badge_tone(self) -> &'static str {
        match self {
            Self::Decision => "accent",
            Self::Constraint | Self::Warning => "warning",
            Self::ErrorFix => "danger",
            Self::Workflow | Self::Preference => "memory",
            Self::Fact | Self::Reference => "success",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoemaSensitivity {
    Public,
    #[default]
    Internal,
    Confidential,
    Secret,
}

impl NoemaSensitivity {
    pub const SELECTABLE: [Self; 3] = [Self::Public, Self::Internal, Self::Confidential];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Public => "公开",
            Self::Internal => "内部",
            Self::Confidential => "机密",
            Self::Secret => "绝密",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::Public => "Public",
            Self::Internal => "Internal",
            Self::Confidential => "Confidential",
            Self::Secret => "Secret",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoemaWritePolicy {
    #[default]
    ReviewRequired,
    AutoAccept,
    ReadOnly,
}

impl NoemaWritePolicy {
    pub const ALL: [Self; 3] = [Self::ReviewRequired, Self::AutoAccept, Self::ReadOnly];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::ReviewRequired => "海马体审核",
            Self::AutoAccept => "低敏自动入库",
            Self::ReadOnly => "只读锁定",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::ReviewRequired => "Hippocampus Review",
            Self::AutoAccept => "Auto-Accept Safe",
            Self::ReadOnly => "Read-Only",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoemaCandidateStatus {
    #[default]
    Pending,
    Accepted,
    Rejected,
    Merged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoemaMemoryStatus {
    #[default]
    Active,
    Tombstoned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaMemoryLink {
    pub rel: String,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaMemoryRecord {
    pub id: String,
    pub body: String,
    pub scope: NoemaScope,
    pub layer: NoemaLayer,
    pub kind: NoemaMemoryKind,
    pub sensitivity: NoemaSensitivity,
    #[serde(default)]
    pub entities: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub links: Vec<NoemaMemoryLink>,
    #[serde(default)]
    pub source_doc_id: Option<u64>,
    #[serde(default)]
    pub source_doc_title: Option<String>,
    #[serde(default)]
    pub wiki_space_id: Option<u64>,
    pub confidence: f32,
    pub importance: f32,
    #[serde(default)]
    pub use_count: u32,
    pub status: NoemaMemoryStatus,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaCandidate {
    pub id: String,
    pub body: String,
    pub scope: NoemaScope,
    pub kind: NoemaMemoryKind,
    pub sensitivity: NoemaSensitivity,
    #[serde(default)]
    pub entities: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source_doc_id: Option<u64>,
    #[serde(default)]
    pub source_doc_title: Option<String>,
    #[serde(default)]
    pub wiki_space_id: Option<u64>,
    pub novelty: f32,
    pub confidence: f32,
    pub importance: f32,
    #[serde(default)]
    pub conflict_with_id: Option<String>,
    pub status: NoemaCandidateStatus,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaAuditEntry {
    pub id: u64,
    pub action: String,
    #[serde(default)]
    pub target_id: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    pub actor: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaMemoryState {
    pub write_policy: NoemaWritePolicy,
    pub auto_accept_max_sensitivity: NoemaSensitivity,
    #[serde(default)]
    pub store_path: String,
    #[serde(default)]
    pub native_engine_active: bool,
    #[serde(default)]
    pub memories: Vec<NoemaMemoryRecord>,
    #[serde(default)]
    pub candidates: Vec<NoemaCandidate>,
    #[serde(default)]
    pub audit_log: Vec<NoemaAuditEntry>,
    #[serde(default = "default_next_seq")]
    pub next_seq: u64,
}

fn default_next_seq() -> u64 {
    100
}

impl Default for NoemaMemoryState {
    fn default() -> Self {
        Self {
            write_policy: NoemaWritePolicy::ReviewRequired,
            auto_accept_max_sensitivity: NoemaSensitivity::Internal,
            store_path: "~/.agent-memory (OpenLark)".to_string(),
            native_engine_active: false,
            memories: Vec::new(),
            candidates: Vec::new(),
            audit_log: Vec::new(),
            next_seq: 100,
        }
    }
}

impl NoemaMemoryState {
    pub fn active_memories(&self) -> Vec<&NoemaMemoryRecord> {
        self.memories
            .iter()
            .filter(|m| m.status == NoemaMemoryStatus::Active)
            .collect()
    }

    pub fn pending_candidates(&self) -> Vec<&NoemaCandidate> {
        self.candidates
            .iter()
            .filter(|c| c.status == NoemaCandidateStatus::Pending)
            .collect()
    }

    pub fn active_memory_count(&self) -> usize {
        self.memories
            .iter()
            .filter(|m| m.status == NoemaMemoryStatus::Active)
            .count()
    }

    pub fn pending_candidate_count(&self) -> usize {
        self.candidates
            .iter()
            .filter(|c| c.status == NoemaCandidateStatus::Pending)
            .count()
    }

    fn alloc_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.saturating_add(1);
        self.next_seq
    }

    fn record_audit(
        &mut self,
        action: impl Into<String>,
        target_id: Option<String>,
        reason: Option<String>,
        actor: impl Into<String>,
        created_at: impl Into<String>,
    ) {
        let id = self.alloc_seq();
        self.audit_log.insert(
            0,
            NoemaAuditEntry {
                id,
                action: action.into(),
                target_id,
                reason,
                actor: actor.into(),
                created_at: created_at.into(),
            },
        );
        if self.audit_log.len() > 120 {
            self.audit_log.truncate(120);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaPageNode {
    pub title: String,
    pub summary: String,
    pub keywords: Vec<String>,
    pub memory_ids: Vec<String>,
    pub linked_doc_ids: Vec<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaPageIndex {
    pub pages: Vec<NoemaPageNode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaRecallHit {
    pub memory: NoemaMemoryRecord,
    pub score: f32,
    pub sources: Vec<String>,
    pub explanation: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaMemoryPack {
    pub query: String,
    pub total_memories: usize,
    pub used_tokens: usize,
    pub budget_tokens: usize,
    pub hits: Vec<NoemaRecallHit>,
    pub engine: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaRememberRequest {
    pub text: String,
    #[serde(default)]
    pub scope: NoemaScope,
    #[serde(default)]
    pub kind: NoemaMemoryKind,
    #[serde(default)]
    pub sensitivity: NoemaSensitivity,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub entities: Vec<String>,
    #[serde(default)]
    pub source_doc_id: Option<u64>,
    #[serde(default)]
    pub source_doc_title: Option<String>,
    #[serde(default)]
    pub wiki_space_id: Option<u64>,
    #[serde(default = "default_confidence")]
    pub confidence: f32,
    #[serde(default = "default_importance")]
    pub importance: f32,
}

fn default_confidence() -> f32 {
    0.92
}

fn default_importance() -> f32 {
    0.72
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "route")]
pub enum NoemaSubmitOutcome {
    Queued { candidate_id: String },
    DuplicatePending { candidate_id: String },
    AutoAccepted { memory_id: String },
    RejectedSecret,
    PolicyDenied { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "action")]
pub enum NoemaReviewAction {
    Accept,
    Reject {
        #[serde(default)]
        reason: String,
    },
    Edit {
        body: String,
        #[serde(default)]
        reason: String,
    },
    Merge {
        target_memory_id: String,
        #[serde(default)]
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "outcome")]
pub enum NoemaReviewOutcome {
    Accepted { memory_id: String },
    Rejected,
    Edited,
    Merged { target_memory_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaRecallRequest {
    pub query: String,
    #[serde(default = "default_budget")]
    pub budget_tokens: usize,
    #[serde(default = "default_limit")]
    pub limit: usize,
}

fn default_budget() -> usize {
    1200
}

fn default_limit() -> usize {
    8
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaDistillOutcome {
    pub doc_id: u64,
    pub doc_title: String,
    pub queued: usize,
    pub auto_accepted: usize,
    pub duplicates_skipped: usize,
    pub secrets_rejected: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoemaPolicyUpdateRequest {
    pub write_policy: NoemaWritePolicy,
}

// ---------------------------------------------------------------------------
// Secret & Credential Gate
// ---------------------------------------------------------------------------

/// Detect API keys, private keys, bearer tokens, JWTs, or literal secret assignments.
pub fn contains_secret_material(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("begin private key")
        || lower.contains("begin rsa private key")
        || lower.contains("begin openssh private key")
    {
        return true;
    }
    if lower.contains("bearer eyj") {
        return true;
    }
    contains_secret_token(trimmed) || secret_assignment().is_match(trimmed)
}

fn secret_assignment() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(api_key|apikey|secret_key|access_token|password|passwd)\s*[:=]\s*[^\s]{6,}",
        )
        .expect("valid secret assignment pattern")
    })
}

/// Recognizable credential formats (OpenAI, GitHub, AWS, JWT), independent of context.
pub fn contains_secret_token(text: &str) -> bool {
    static RE: OnceLock<RegexSet> = OnceLock::new();
    RE.get_or_init(|| {
        RegexSet::new([
            r"(?i)\bsk-[A-Za-z0-9_-]{16,}\b",
            r"(?i)\bgh[pousr]_[A-Za-z0-9]{16,}\b",
            r"\bAKIA[0-9A-Z]{16}\b",
            r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b",
        ])
        .expect("valid secret token patterns")
    })
    .is_match(text)
}

// ---------------------------------------------------------------------------
// Tokenization, Entity Propagation & Conflict Detection
// ---------------------------------------------------------------------------

pub fn tokenize_terms(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let lower = text.to_ascii_lowercase();
    for raw in lower.split(|c: char| {
        c.is_whitespace() || "，。？！、,.?!:;()（）[]{}【】《》\"'`~|•·+-/*=<>".contains(c)
    }) {
        let tok = raw.trim();
        if tok.is_empty() {
            continue;
        }
        if tok.is_ascii() {
            if tok.len() >= 2 {
                tokens.push(tok.to_string());
            }
        } else {
            let chars: Vec<char> = tok.chars().collect();
            if chars.len() >= 2 {
                tokens.push(tok.to_string());
                for w in chars.windows(2) {
                    tokens.push(w.iter().collect());
                }
            } else {
                tokens.push(tok.to_string());
            }
        }
    }
    tokens
}

/// Extract `#tags`, technical/named entities, and propagate known corpus entities.
pub fn extract_entities_and_tags(
    body: &str,
    caller_entities: &[String],
    caller_tags: &[String],
    known_entities: &[String],
) -> (Vec<String>, Vec<String>) {
    let mut tags: Vec<String> = Vec::new();
    let mut tag_seen = HashSet::new();
    for t in caller_tags {
        let clean = t.trim().trim_start_matches('#').to_string();
        if !clean.is_empty() && tag_seen.insert(clean.to_ascii_lowercase()) {
            tags.push(clean);
        }
    }
    if let Ok(re_tag) = Regex::new(r"#([A-Za-z0-9_\-\u4e00-\u9fa5]{2,32})") {
        for cap in re_tag.captures_iter(body) {
            if let Some(m) = cap.get(1) {
                let clean = m.as_str().to_string();
                if tag_seen.insert(clean.to_ascii_lowercase()) {
                    tags.push(clean);
                }
            }
        }
    }

    let mut entities: Vec<String> = Vec::new();
    let mut ent_seen = HashSet::new();
    let mut push_ent = |val: &str| {
        let clean = val.trim();
        if clean.len() >= 2 && ent_seen.insert(clean.to_ascii_lowercase()) {
            entities.push(clean.to_string());
        }
    };

    for e in caller_entities {
        push_ent(e);
    }

    let body_lower = body.to_ascii_lowercase();
    for known in known_entities {
        let k_low = known.to_ascii_lowercase();
        if !k_low.is_empty() && body_lower.contains(&k_low) {
            push_ent(known);
        }
    }

    // Recognized OpenLark & engineering domain entities
    const KNOWN_TECH: &[&str] = &[
        "OpenLark",
        "Noema",
        "CRDT",
        "Axum",
        "SQLite",
        "WebGPU",
        "WASM",
        "Jian UI",
        "OpenPencil",
        "PageIndex",
        "Hippocampus",
        "Cortex",
        "MCP",
        "SSE",
        "OIDC",
        "SAML",
        "SCIM",
        "Q4 营收",
        "P2 同步服务",
        "P3 块编辑器",
        "多维表格",
        "知识库",
    ];
    for term in KNOWN_TECH {
        if body_lower.contains(&term.to_ascii_lowercase()) {
            push_ent(term);
        }
    }

    if let Ok(re_cap) = Regex::new(r"\b([A-Z][A-Za-z0-9]{2,20})\b") {
        for cap in re_cap.captures_iter(body) {
            if let Some(m) = cap.get(1) {
                let word = m.as_str();
                if !matches!(
                    word,
                    "The" | "This" | "That" | "When" | "With" | "From" | "For" | "And" | "Not"
                ) {
                    push_ent(word);
                }
            }
        }
    }

    let _ = push_ent;
    if entities.is_empty() {
        if let Some(first_tag) = tags.first() {
            entities.push(first_tag.clone());
        }
    }
    entities.truncate(8);
    tags.truncate(8);
    (entities, tags)
}

fn token_jaccard(a: &str, b: &str) -> f32 {
    let sa: HashSet<String> = tokenize_terms(a).into_iter().collect();
    let sb: HashSet<String> = tokenize_terms(b).into_iter().collect();
    if sa.is_empty() || sb.is_empty() {
        return 0.0;
    }
    let inter = sa.intersection(&sb).count() as f32;
    let union = sa.union(&sb).count() as f32;
    if union <= 0.0 {
        0.0
    } else {
        inter / union
    }
}

fn has_opposing_polarity(a: &str, b: &str) -> bool {
    let negs = ["禁止", "不要", "不采用", "放弃", "移除", "禁用", "avoid", "never", "disable", "deprecated", "替换"];
    let pos = ["采用", "启用", "支持", "必须", "默认", "优先", "enable", "always", "prefer", "use"];
    let al = a.to_ascii_lowercase();
    let bl = b.to_ascii_lowercase();
    let a_neg = negs.iter().any(|w| al.contains(w));
    let b_neg = negs.iter().any(|w| bl.contains(w));
    let a_pos = pos.iter().any(|w| al.contains(w));
    let b_pos = pos.iter().any(|w| bl.contains(w));
    (a_neg && b_pos) || (b_neg && a_pos)
}

/// Detect whether a candidate conflicts with an existing active memory.
pub fn detect_conflict(
    body: &str,
    scope: NoemaScope,
    kind: NoemaMemoryKind,
    entities: &[String],
    active: &[&NoemaMemoryRecord],
) -> Option<String> {
    let ent_set: HashSet<String> = entities.iter().map(|e| e.to_ascii_lowercase()).collect();
    for mem in active {
        if mem.scope != scope || mem.kind != kind {
            continue;
        }
        let shares_entity = mem
            .entities
            .iter()
            .any(|e| ent_set.contains(&e.to_ascii_lowercase()));
        let sim = token_jaccard(body, &mem.body);
        if (shares_entity && has_opposing_polarity(body, &mem.body) && sim >= 0.16) || sim >= 0.72 {
            return Some(mem.id.clone());
        }
    }
    None
}

fn compute_novelty(body: &str, active: &[&NoemaMemoryRecord]) -> f32 {
    let max_sim = active
        .iter()
        .map(|m| token_jaccard(body, &m.body))
        .fold(0.0f32, f32::max);
    (1.0 - max_sim).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// Write, Review, Forget, Policy & Document Distillation
// ---------------------------------------------------------------------------

pub fn submit_candidate(
    state: &mut NoemaMemoryState,
    req: NoemaRememberRequest,
    actor: &str,
    now_label: &str,
) -> NoemaSubmitOutcome {
    let body = req.text.trim().to_string();
    if body.is_empty() {
        return NoemaSubmitOutcome::PolicyDenied {
            reason: "记忆内容不能为空".to_string(),
        };
    }

    if state.write_policy == NoemaWritePolicy::ReadOnly {
        return NoemaSubmitOutcome::PolicyDenied {
            reason: "当前策略为只读锁定，请切换策略后再写入".to_string(),
        };
    }

    if req.sensitivity == NoemaSensitivity::Secret || contains_secret_material(&body) {
        let seq = state.alloc_seq();
        let cand_id = format!("cand_{seq}");
        state.record_audit(
            "candidate_rejected_secret",
            Some(cand_id),
            Some("credential-shaped content blocked by secret gate".to_string()),
            actor,
            now_label,
        );
        return NoemaSubmitOutcome::RejectedSecret;
    }

    // Pending near-duplicate check
    for existing in state.pending_candidates() {
        if token_jaccard(&body, &existing.body) >= 0.85 {
            return NoemaSubmitOutcome::DuplicatePending {
                candidate_id: existing.id.clone(),
            };
        }
    }

    let known_entities: Vec<String> = state
        .memories
        .iter()
        .filter(|m| m.status == NoemaMemoryStatus::Active)
        .flat_map(|m| m.entities.iter().cloned())
        .collect();
    let (entities, tags) =
        extract_entities_and_tags(&body, &req.entities, &req.tags, &known_entities);

    let active = state.active_memories();
    let novelty = compute_novelty(&body, &active);
    let conflict_with_id = detect_conflict(&body, req.scope, req.kind, &entities, &active);

    let can_auto_accept = state.write_policy == NoemaWritePolicy::AutoAccept
        && req.sensitivity <= state.auto_accept_max_sensitivity
        && conflict_with_id.is_none()
        && novelty >= 0.35;

    let seq = state.alloc_seq();
    let cand_id = format!("cand_{seq}");

    if can_auto_accept {
        let mem_id = format!("mem_{seq}");
        let mut links = Vec::new();
        if let Some(doc_id) = req.source_doc_id {
            links.push(NoemaMemoryLink {
                rel: "derived_from_doc".to_string(),
                target: format!("doc:{doc_id}"),
            });
        }
        state.memories.insert(
            0,
            NoemaMemoryRecord {
                id: mem_id.clone(),
                body,
                scope: req.scope,
                layer: NoemaLayer::Cortex,
                kind: req.kind,
                sensitivity: req.sensitivity,
                entities,
                tags,
                links,
                source_doc_id: req.source_doc_id,
                source_doc_title: req.source_doc_title,
                wiki_space_id: req.wiki_space_id,
                confidence: req.confidence.clamp(0.1, 1.0),
                importance: req.importance.clamp(0.1, 1.0),
                use_count: 0,
                status: NoemaMemoryStatus::Active,
                created_at: now_label.to_string(),
                updated_at: now_label.to_string(),
                last_used_at: None,
            },
        );
        state.record_audit("candidate_auto_accepted", Some(mem_id.clone()), None, actor, now_label);
        NoemaSubmitOutcome::AutoAccepted { memory_id: mem_id }
    } else {
        state.candidates.insert(
            0,
            NoemaCandidate {
                id: cand_id.clone(),
                body,
                scope: req.scope,
                kind: req.kind,
                sensitivity: req.sensitivity,
                entities,
                tags,
                source_doc_id: req.source_doc_id,
                source_doc_title: req.source_doc_title,
                wiki_space_id: req.wiki_space_id,
                novelty,
                confidence: req.confidence.clamp(0.1, 1.0),
                importance: req.importance.clamp(0.1, 1.0),
                conflict_with_id,
                status: NoemaCandidateStatus::Pending,
                created_at: now_label.to_string(),
            },
        );
        state.record_audit("candidate_queued", Some(cand_id.clone()), None, actor, now_label);
        NoemaSubmitOutcome::Queued {
            candidate_id: cand_id,
        }
    }
}

pub fn review_decide(
    state: &mut NoemaMemoryState,
    candidate_id: &str,
    action: NoemaReviewAction,
    actor: &str,
    now_label: &str,
) -> Result<NoemaReviewOutcome, String> {
    let idx = state
        .candidates
        .iter()
        .position(|c| c.id == candidate_id && c.status == NoemaCandidateStatus::Pending)
        .ok_or_else(|| format!("candidate `{candidate_id}` not found or already decided"))?;

    match action {
        NoemaReviewAction::Accept => {
            let cand = state.candidates[idx].clone();
            state.candidates[idx].status = NoemaCandidateStatus::Accepted;
            let seq = state.alloc_seq();
            let mem_id = format!("mem_{seq}");
            let mut links = Vec::new();
            if let Some(doc_id) = cand.source_doc_id {
                links.push(NoemaMemoryLink {
                    rel: "derived_from_doc".to_string(),
                    target: format!("doc:{doc_id}"),
                });
            }
            if let Some(old_id) = &cand.conflict_with_id {
                if let Some(old_mem) = state
                    .memories
                    .iter_mut()
                    .find(|m| m.id == *old_id && m.status == NoemaMemoryStatus::Active)
                {
                    old_mem.status = NoemaMemoryStatus::Tombstoned;
                    old_mem.layer = NoemaLayer::Tombstone;
                    old_mem.updated_at = now_label.to_string();
                    links.push(NoemaMemoryLink {
                        rel: "supersedes".to_string(),
                        target: old_id.clone(),
                    });
                    state.record_audit(
                        "memory_tombstoned",
                        Some(old_id.clone()),
                        Some("superseded".to_string()),
                        actor,
                        now_label,
                    );
                }
            }
            state.memories.insert(
                0,
                NoemaMemoryRecord {
                    id: mem_id.clone(),
                    body: cand.body,
                    scope: cand.scope,
                    layer: NoemaLayer::Cortex,
                    kind: cand.kind,
                    sensitivity: cand.sensitivity,
                    entities: cand.entities,
                    tags: cand.tags,
                    links,
                    source_doc_id: cand.source_doc_id,
                    source_doc_title: cand.source_doc_title,
                    wiki_space_id: cand.wiki_space_id,
                    confidence: cand.confidence,
                    importance: cand.importance,
                    use_count: 0,
                    status: NoemaMemoryStatus::Active,
                    created_at: cand.created_at,
                    updated_at: now_label.to_string(),
                    last_used_at: None,
                },
            );
            state.record_audit(
                "candidate_accepted",
                Some(mem_id.clone()),
                None,
                actor,
                now_label,
            );
            Ok(NoemaReviewOutcome::Accepted { memory_id: mem_id })
        }
        NoemaReviewAction::Reject { reason } => {
            state.candidates[idx].status = NoemaCandidateStatus::Rejected;
            let why = if reason.trim().is_empty() {
                "manual_reject".to_string()
            } else {
                reason
            };
            state.record_audit(
                "candidate_rejected",
                Some(candidate_id.to_string()),
                Some(why),
                actor,
                now_label,
            );
            Ok(NoemaReviewOutcome::Rejected)
        }
        NoemaReviewAction::Edit { body, reason } => {
            let trimmed = body.trim().to_string();
            if trimmed.is_empty() {
                return Err("编辑后的记忆内容不能为空".to_string());
            }
            if contains_secret_material(&trimmed) {
                return Err("内容包含密钥/凭据特征，已由安全网关拦截".to_string());
            }
            let known: Vec<String> = state
                .memories
                .iter()
                .filter(|m| m.status == NoemaMemoryStatus::Active)
                .flat_map(|m| m.entities.iter().cloned())
                .collect();
            let existing_tags = state.candidates[idx].tags.clone();
            let (entities, tags) =
                extract_entities_and_tags(&trimmed, &[], &existing_tags, &known);
            let scope = state.candidates[idx].scope;
            let kind = state.candidates[idx].kind;
            let active = state.active_memories();
            let novelty = compute_novelty(&trimmed, &active);
            let conflict_with_id = detect_conflict(&trimmed, scope, kind, &entities, &active);
            let cand = &mut state.candidates[idx];
            cand.body = trimmed;
            cand.entities = entities;
            cand.tags = tags;
            cand.novelty = novelty;
            cand.conflict_with_id = conflict_with_id;
            state.record_audit(
                "candidate_edited",
                Some(candidate_id.to_string()),
                (!reason.trim().is_empty()).then_some(reason),
                actor,
                now_label,
            );
            Ok(NoemaReviewOutcome::Edited)
        }
        NoemaReviewAction::Merge {
            target_memory_id,
            reason,
        } => {
            let cand = state.candidates[idx].clone();
            let target = state
                .memories
                .iter_mut()
                .find(|m| m.id == target_memory_id && m.status == NoemaMemoryStatus::Active)
                .ok_or_else(|| format!("target memory `{target_memory_id}` not found"))?;
            if !target.body.contains(&cand.body) {
                if !target.body.ends_with(['。', '.', '!', '！']) {
                    target.body.push('；');
                } else {
                    target.body.push(' ');
                }
                target.body.push_str(&cand.body);
            }
            for e in cand.entities {
                if !target
                    .entities
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(&e))
                {
                    target.entities.push(e);
                }
            }
            for t in cand.tags {
                if !target.tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                    target.tags.push(t);
                }
            }
            target.updated_at = now_label.to_string();
            state.candidates[idx].status = NoemaCandidateStatus::Merged;
            state.record_audit(
                "candidate_merged",
                Some(target_memory_id.clone()),
                (!reason.trim().is_empty()).then_some(reason),
                actor,
                now_label,
            );
            Ok(NoemaReviewOutcome::Merged { target_memory_id })
        }
    }
}

pub fn forget_memory(
    state: &mut NoemaMemoryState,
    memory_id: &str,
    hard: bool,
    actor: &str,
    now_label: &str,
) -> Result<String, String> {
    let idx = state
        .memories
        .iter()
        .position(|m| m.id == memory_id)
        .ok_or_else(|| format!("memory `{memory_id}` not found"))?;
    let mode = if hard {
        state.memories.remove(idx);
        "hard-erased"
    } else {
        state.memories[idx].status = NoemaMemoryStatus::Tombstoned;
        state.memories[idx].layer = NoemaLayer::Tombstone;
        state.memories[idx].updated_at = now_label.to_string();
        "tombstoned"
    };
    state.record_audit(
        "memory_forgotten",
        Some(memory_id.to_string()),
        Some(mode.to_string()),
        actor,
        now_label,
    );
    Ok(mode.to_string())
}

pub fn set_write_policy(
    state: &mut NoemaMemoryState,
    policy: NoemaWritePolicy,
    actor: &str,
    now_label: &str,
) {
    state.write_policy = policy;
    state.record_audit(
        "policy_changed",
        None,
        Some(policy.label_en().to_string()),
        actor,
        now_label,
    );
}

fn classify_distilled_line(line: &str) -> NoemaMemoryKind {
    let lower = line.to_ascii_lowercase();
    if lower.contains("禁止")
        || lower.contains("必须")
        || lower.contains("constraint")
        || lower.contains("不做")
        || lower.contains("安全")
    {
        NoemaMemoryKind::Constraint
    } else if lower.contains("风险")
        || lower.contains("注意")
        || lower.contains("警告")
        || lower.contains("warning")
    {
        NoemaMemoryKind::Warning
    } else if lower.contains("流程")
        || lower.contains("步骤")
        || lower.contains("同步")
        || lower.contains("重连")
        || lower.contains("workflow")
    {
        NoemaMemoryKind::Workflow
    } else if lower.contains("决定")
        || lower.contains("架构")
        || lower.contains("设计")
        || lower.contains("采用")
        || lower.contains("协议")
    {
        NoemaMemoryKind::Decision
    } else {
        NoemaMemoryKind::Fact
    }
}

/// Distill a Cloud Doc's structured headings/callouts/bullets into Noema candidates.
pub fn distill_doc_to_candidates(
    state: &mut NoemaMemoryState,
    doc_id: u64,
    doc_title: &str,
    markdown: &str,
    wiki_space_id: Option<u64>,
    actor: &str,
    now_label: &str,
) -> NoemaDistillOutcome {
    let mut outcome = NoemaDistillOutcome {
        doc_id,
        doc_title: doc_title.to_string(),
        queued: 0,
        auto_accepted: 0,
        duplicates_skipped: 0,
        secrets_rejected: 0,
    };

    let mut segments: Vec<String> = Vec::new();
    let mut current_heading = String::new();
    for raw_line in markdown.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("```") {
            continue;
        }
        if let Some(h) = line
            .strip_prefix("### ")
            .or_else(|| line.strip_prefix("## "))
            .or_else(|| line.strip_prefix("# "))
        {
            current_heading = h.trim().to_string();
            continue;
        }
        let cleaned = line
            .trim_start_matches("- [ ] ")
            .trim_start_matches("- [x] ")
            .trim_start_matches("- ")
            .trim_start_matches("* ")
            .trim_start_matches("> ")
            .trim();
        if cleaned.chars().count() < 10 {
            continue;
        }
        let candidate_text = if current_heading.is_empty() {
            format!("《{doc_title}》：{cleaned}")
        } else {
            format!("《{doc_title} · {current_heading}》：{cleaned}")
        };
        segments.push(candidate_text);
        if segments.len() >= 6 {
            break;
        }
    }

    if segments.is_empty() && !markdown.trim().is_empty() {
        let summary: String = markdown.trim().chars().take(160).collect();
        segments.push(format!("《{doc_title}》：{summary}"));
    }

    for seg in segments {
        // Also skip if already virtually identical to an existing active Cortex memory
        let already_in_cortex = state
            .active_memories()
            .iter()
            .any(|m| token_jaccard(&seg, &m.body) >= 0.80);
        if already_in_cortex {
            outcome.duplicates_skipped += 1;
            continue;
        }

        let kind = classify_distilled_line(&seg);
        let res = submit_candidate(
            state,
            NoemaRememberRequest {
                text: seg,
                scope: NoemaScope::Project,
                kind,
                sensitivity: NoemaSensitivity::Internal,
                tags: vec!["文档沉淀".to_string()],
                entities: vec![doc_title.to_string()],
                source_doc_id: Some(doc_id),
                source_doc_title: Some(doc_title.to_string()),
                wiki_space_id,
                confidence: 0.90,
                importance: 0.78,
            },
            actor,
            now_label,
        );
        match res {
            NoemaSubmitOutcome::Queued { .. } => outcome.queued += 1,
            NoemaSubmitOutcome::AutoAccepted { .. } => outcome.auto_accepted += 1,
            NoemaSubmitOutcome::DuplicatePending { .. } => outcome.duplicates_skipped += 1,
            NoemaSubmitOutcome::RejectedSecret => outcome.secrets_rejected += 1,
            NoemaSubmitOutcome::PolicyDenied { .. } => {}
        }
    }

    state.record_audit(
        "doc_distilled",
        Some(format!("doc:{doc_id}")),
        Some(format!(
            "queued={} auto={} skipped={}",
            outcome.queued, outcome.auto_accepted, outcome.duplicates_skipped
        )),
        actor,
        now_label,
    );
    outcome
}

// ---------------------------------------------------------------------------
// PageIndex Catalog (LLM-Wiki index.md)
// ---------------------------------------------------------------------------

impl NoemaPageIndex {
    pub fn build(memories: &[NoemaMemoryRecord]) -> Self {
        let mut order: Vec<String> = Vec::new();
        let mut groups: HashMap<String, (String, Vec<String>, Vec<u64>)> = HashMap::new();

        for mem in memories {
            if mem.status != NoemaMemoryStatus::Active {
                continue;
            }
            let titles: Vec<String> = if !mem.entities.is_empty() {
                mem.entities
                    .iter()
                    .map(|e| e.trim().to_string())
                    .filter(|e| !e.is_empty())
                    .collect()
            } else if let Some(tag) = mem.tags.first() {
                vec![tag.clone()]
            } else {
                vec!["通用记忆".to_string()]
            };

            for title in titles {
                let key = title.to_ascii_lowercase();
                let entry = groups.entry(key.clone()).or_insert_with(|| {
                    order.push(key);
                    (title.clone(), Vec::new(), Vec::new())
                });
                if !entry.1.contains(&mem.id) {
                    entry.1.push(mem.id.clone());
                }
                if let Some(doc_id) = mem.source_doc_id {
                    if !entry.2.contains(&doc_id) {
                        entry.2.push(doc_id);
                    }
                }
            }
        }

        let by_id: HashMap<&str, &NoemaMemoryRecord> =
            memories.iter().map(|m| (m.id.as_str(), m)).collect();

        let pages = order
            .into_iter()
            .filter_map(|k| groups.remove(&k))
            .map(|(title, memory_ids, linked_doc_ids)| {
                let mut counts: HashMap<String, u32> = HashMap::new();
                for id in &memory_ids {
                    if let Some(mem) = by_id.get(id.as_str()) {
                        for tok in tokenize_terms(&mem.body) {
                            if !tok.eq_ignore_ascii_case(&title) {
                                *counts.entry(tok).or_insert(0) += 1;
                            }
                        }
                    }
                }
                let mut ranked: Vec<(String, u32)> = counts.into_iter().collect();
                ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                let keywords: Vec<String> =
                    ranked.into_iter().take(12).map(|(k, _)| k).collect();
                let summary = if keywords.is_empty() {
                    format!("{title}（{} 条记忆）", memory_ids.len())
                } else {
                    format!("{title}: {}", keywords.join(" · "))
                };
                NoemaPageNode {
                    title,
                    summary,
                    keywords,
                    memory_ids,
                    linked_doc_ids,
                }
            })
            .collect();

        Self { pages }
    }

    pub fn retrieve(&self, query: &str, limit: usize) -> Vec<String> {
        let q_terms: HashSet<String> = tokenize_terms(query).into_iter().collect();
        let q_lower = query.to_ascii_lowercase();
        if q_terms.is_empty() && q_lower.trim().is_empty() {
            return Vec::new();
        }
        let mut ranked: Vec<(usize, &NoemaPageNode)> = self
            .pages
            .iter()
            .filter_map(|page| {
                let title_terms: HashSet<String> =
                    tokenize_terms(&page.title).into_iter().collect();
                let mut overlap = q_terms
                    .iter()
                    .filter(|t| {
                        title_terms.contains(*t) || page.keywords.iter().any(|k| k == *t)
                    })
                    .count();
                if !q_lower.trim().is_empty()
                    && q_lower.contains(&page.title.to_ascii_lowercase())
                {
                    overlap += 3;
                }
                (overlap > 0).then_some((overlap, page))
            })
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));

        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for (_, page) in ranked {
            for id in &page.memory_ids {
                if seen.insert(id.clone()) {
                    out.push(id.clone());
                    if out.len() >= limit {
                        return out;
                    }
                }
            }
        }
        out
    }

    pub fn to_markdown(&self) -> String {
        let mut out = String::from("# Noema Memory Catalog (index.md)\n");
        for page in &self.pages {
            out.push_str(&format!(
                "\n## {} ({} memories)\n{}\n",
                page.title,
                page.memory_ids.len(),
                page.summary
            ));
            for id in &page.memory_ids {
                out.push_str(&format!("- `{id}`\n"));
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// 3-Source Reciprocal Rank Fusion Recall (BM25 + PageIndex + Multi-Hop Graph)
// ---------------------------------------------------------------------------

const RRF_K: f32 = 60.0;

pub fn fusion_recall(
    state: &NoemaMemoryState,
    query: &str,
    budget_tokens: usize,
    limit: usize,
) -> NoemaMemoryPack {
    let active: Vec<&NoemaMemoryRecord> = state.active_memories();
    let total_memories = active.len();
    let q = query.trim();
    if q.is_empty() || active.is_empty() || limit == 0 {
        return NoemaMemoryPack {
            query: q.to_string(),
            total_memories,
            used_tokens: 0,
            budget_tokens,
            hits: Vec::new(),
            engine: if state.native_engine_active {
                "noema-core+rrf".to_string()
            } else {
                "noema-rrf-v1".to_string()
            },
        };
    }

    let q_terms: Vec<String> = tokenize_terms(q);
    let q_set: HashSet<String> = q_terms.iter().cloned().collect();
    let q_lower = q.to_ascii_lowercase();

    // Source 1: BM25 Lexical + Entity/Tag/Importance scoring
    let mut doc_counts: Vec<(HashMap<String, u32>, f32)> = Vec::with_capacity(active.len());
    let mut df: HashMap<String, u32> = HashMap::new();
    let mut total_len = 0u64;
    for mem in &active {
        let mut counts: HashMap<String, u32> = HashMap::new();
        for tok in tokenize_terms(&mem.body) {
            *counts.entry(tok).or_insert(0) += 1;
        }
        let len: u32 = counts.values().sum();
        total_len += len as u64;
        for k in counts.keys() {
            *df.entry(k.clone()).or_insert(0) += 1;
        }
        doc_counts.push((counts, len as f32));
    }
    let n = active.len() as f32;
    let avgdl = if active.is_empty() {
        1.0
    } else {
        (total_len as f32 / n).max(1.0)
    };

    let mut lex_ranked: Vec<(usize, f32, Vec<String>)> = Vec::new();
    for (idx, (mem, (counts, doc_len))) in active.iter().zip(doc_counts.iter()).enumerate() {
        let mut bm25 = 0.0f32;
        let mut matched_terms = Vec::new();
        for term in &q_set {
            if let Some(&tf) = counts.get(term) {
                let d_freq = *df.get(term).unwrap_or(&0) as f32;
                let idf = ((n - d_freq + 0.5) / (d_freq + 0.5) + 1.0).ln();
                let denom = (tf as f32) + 1.2 * (1.0 - 0.75 + 0.75 * (*doc_len / avgdl));
                bm25 += idf * ((tf as f32) * 2.2) / denom;
                matched_terms.push(term.clone());
            }
        }
        let body_l = mem.body.to_ascii_lowercase();
        let exact_phrase = !q_lower.is_empty() && body_l.contains(&q_lower);
        let entity_hits: Vec<String> = mem
            .entities
            .iter()
            .filter(|e| {
                let el = e.to_ascii_lowercase();
                q_lower.contains(&el) || tokenize_terms(&el).iter().any(|t| q_set.contains(t))
            })
            .cloned()
            .collect();
        let tag_hits: Vec<String> = mem
            .tags
            .iter()
            .filter(|t| q_lower.contains(&t.to_ascii_lowercase()))
            .cloned()
            .collect();

        if bm25 > 0.0 || exact_phrase || !entity_hits.is_empty() || !tag_hits.is_empty() {
            let mut score = bm25 / (bm25 + 4.0);
            if exact_phrase {
                score += 0.35;
            }
            score += (entity_hits.len() as f32) * 0.25;
            score += (tag_hits.len() as f32) * 0.15;
            score += mem.importance * 0.10 + (mem.use_count.min(10) as f32) * 0.01;
            let mut exp = Vec::new();
            if bm25 > 0.0 {
                exp.push(format!("BM25({:.2})", bm25));
            }
            if !entity_hits.is_empty() {
                exp.push(format!("实体:{}", entity_hits.join(",")));
            }
            if !tag_hits.is_empty() {
                exp.push(format!("标签:{}", tag_hits.join(",")));
            }
            if exact_phrase {
                exp.push("短语直达".to_string());
            }
            lex_ranked.push((idx, score, exp));
        }
    }
    lex_ranked.sort_by(|a, b| b.1.total_cmp(&a.1));

    // Source 2: PageIndex catalog recall
    let catalog = NoemaPageIndex::build(&state.memories);
    let page_hits = catalog.retrieve(q, 16);

    // Source 3: 1-hop & 2-hop entity/link graph expansion from top lexical seeds
    let mut graph_ranked: Vec<(usize, f32, String)> = Vec::new();
    let seed_indices: Vec<usize> = lex_ranked.iter().take(3).map(|(i, _, _)| *i).collect();
    let mut visited: HashSet<usize> = seed_indices.iter().copied().collect();
    for seed_idx in seed_indices {
        let seed = active[seed_idx];
        let seed_ents: HashSet<String> = seed
            .entities
            .iter()
            .map(|e| e.to_ascii_lowercase())
            .collect();
        let seed_links: HashSet<String> =
            seed.links.iter().map(|l| l.target.clone()).collect();
        for (cand_idx, cand) in active.iter().enumerate() {
            if visited.contains(&cand_idx) {
                continue;
            }
            let shared_ent = cand
                .entities
                .iter()
                .find(|e| seed_ents.contains(&e.to_ascii_lowercase()))
                .cloned();
            let linked = seed_links.contains(&cand.id)
                || cand.links.iter().any(|l| l.target == seed.id);
            if shared_ent.is_some() || linked {
                visited.insert(cand_idx);
                let reason = if let Some(ent) = shared_ent {
                    format!("图谱关联:{}", ent)
                } else {
                    format!("显式链接:{}", seed.id)
                };
                graph_ranked.push((cand_idx, 0.5 + cand.importance * 0.2, reason));
            }
        }
    }
    graph_ranked.sort_by(|a, b| b.1.total_cmp(&a.1));

    // Combine via RRF
    struct Accum {
        score: f32,
        sources: Vec<String>,
        explanation: Vec<String>,
    }
    let mut accums: HashMap<usize, Accum> = HashMap::new();
    let id_to_idx: HashMap<&str, usize> = active
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id.as_str(), i))
        .collect();

    for (rank, (idx, _, exp)) in lex_ranked.iter().take(16).enumerate() {
        let vote = 1.0 / (RRF_K + (rank + 1) as f32);
        let entry = accums.entry(*idx).or_insert_with(|| Accum {
            score: 0.0,
            sources: Vec::new(),
            explanation: Vec::new(),
        });
        entry.score += vote;
        entry.sources.push("BM25".to_string());
        entry.explanation.extend(exp.clone());
    }

    for (rank, mem_id) in page_hits.iter().enumerate() {
        if let Some(&idx) = id_to_idx.get(mem_id.as_str()) {
            let vote = 1.0 / (RRF_K + (rank + 1) as f32);
            let entry = accums.entry(idx).or_insert_with(|| Accum {
                score: 0.0,
                sources: Vec::new(),
                explanation: Vec::new(),
            });
            entry.score += vote;
            if !entry.sources.contains(&"PageIndex".to_string()) {
                entry.sources.push("PageIndex".to_string());
                entry.explanation.push("PageIndex 主题页命中".to_string());
            }
        }
    }

    for (rank, (idx, _, reason)) in graph_ranked.iter().take(12).enumerate() {
        let vote = 1.0 / (RRF_K + (rank + 1) as f32);
        let entry = accums.entry(*idx).or_insert_with(|| Accum {
            score: 0.0,
            sources: Vec::new(),
            explanation: Vec::new(),
        });
        entry.score += vote;
        if !entry.sources.contains(&"Graph".to_string()) {
            entry.sources.push("Graph".to_string());
            entry.explanation.push(reason.clone());
        }
    }

    let mut ranked: Vec<(usize, Accum)> = accums.into_iter().collect();
    ranked.sort_by(|a, b| {
        b.1.score
            .total_cmp(&a.1.score)
            .then_with(|| active[a.0].id.cmp(&active[b.0].id))
    });

    let mut hits = Vec::new();
    let mut used_tokens = 0usize;
    for (idx, accum) in ranked {
        let mem = active[idx].clone();
        let est_tokens = (mem.body.chars().count() / 3).max(8);
        if !hits.is_empty() && used_tokens + est_tokens > budget_tokens {
            continue;
        }
        used_tokens += est_tokens;
        hits.push(NoemaRecallHit {
            memory: mem,
            score: accum.score,
            sources: accum.sources,
            explanation: accum.explanation,
        });
        if hits.len() >= limit {
            break;
        }
    }

    NoemaMemoryPack {
        query: q.to_string(),
        total_memories,
        used_tokens,
        budget_tokens,
        hits,
        engine: if state.native_engine_active {
            "noema-core+rrf".to_string()
        } else {
            "noema-rrf-v1".to_string()
        },
    }
}

// ---------------------------------------------------------------------------
// Native `noema-core` Engine Bridge (filesystem Markdown+frontmatter + JSONL)
// ---------------------------------------------------------------------------

#[cfg(all(feature = "noema", not(target_arch = "wasm32")))]
pub mod native {
    use std::path::{Path, PathBuf};

    use noema_core::api::{
        ForgetRequest, NoemaEngine, RecallRequest, RememberRequest, ReviewAction,
        ReviewDecisionRequest,
    };
    use noema_core::config::WritePolicy;
    use noema_core::memory::{MemoryKind, Scope};
    use noema_core::sensitivity::{Principal, SensitivityLevel};

    use super::{
        NoemaCandidate, NoemaCandidateStatus, NoemaLayer, NoemaMemoryKind, NoemaMemoryRecord,
        NoemaMemoryState, NoemaMemoryStatus, NoemaRememberRequest, NoemaReviewAction,
        NoemaScope, NoemaSensitivity, NoemaWritePolicy,
    };

    #[derive(Debug, Clone)]
    pub struct NativeNoemaBridge {
        pub engine: NoemaEngine,
        pub principal: Principal,
    }

    impl NativeNoemaBridge {
        pub fn open(root: impl AsRef<Path>, user_id: &str) -> Result<Self, String> {
            let engine = NoemaEngine::new(root.as_ref()).map_err(|e| e.to_string())?;
            let principal = Principal::personal(user_id, "openlark");
            engine
                .init_personal(&principal.user_id)
                .map_err(|e| e.to_string())?;
            Ok(Self { engine, principal })
        }

        pub fn root_path(&self) -> &PathBuf {
            &self.engine.root
        }

        pub fn sync_submit(&self, req: &NoemaRememberRequest) -> Result<String, String> {
            let res = self
                .engine
                .submit_candidate(RememberRequest {
                    principal: self.principal.clone(),
                    text: req.text.clone(),
                    scope: map_scope(req.scope),
                    project_path: None,
                    context_cwd: None,
                    code: None,
                    kind: map_kind(req.kind),
                    sensitivity: map_sensitivity(req.sensitivity),
                    tags: req.tags.clone(),
                    entities: req.entities.clone(),
                    confidence: req.confidence,
                    importance: req.importance,
                })
                .map_err(|e| e.to_string())?;
            Ok(format!("{res:?}"))
        }

        pub fn sync_review(&self, candidate_id: &str, action: &NoemaReviewAction) {
            let mapped = match action {
                NoemaReviewAction::Accept => ReviewAction::Accept,
                NoemaReviewAction::Reject { reason } => ReviewAction::Reject {
                    reason: reason.clone(),
                },
                NoemaReviewAction::Edit { body, reason } => ReviewAction::Edit {
                    body: body.clone(),
                    reason: reason.clone(),
                },
                NoemaReviewAction::Merge {
                    target_memory_id,
                    reason,
                } => ReviewAction::Merge {
                    target_memory_id: target_memory_id.clone(),
                    reason: reason.clone(),
                },
            };
            let _ = self.engine.review_decide(ReviewDecisionRequest {
                principal: self.principal.clone(),
                candidate_id: candidate_id.to_string(),
                action: mapped,
            });
        }

        pub fn sync_forget(&self, memory_id: &str, hard: bool) {
            let _ = self.engine.forget(ForgetRequest {
                principal: self.principal.clone(),
                memory_id: memory_id.to_string(),
                hard,
            });
        }

        pub fn sync_policy(&self, policy: NoemaWritePolicy) {
            let mapped = match policy {
                NoemaWritePolicy::ReviewRequired => WritePolicy::Review,
                NoemaWritePolicy::AutoAccept => WritePolicy::AutoSafe,
                NoemaWritePolicy::ReadOnly => WritePolicy::Manual,
            };
            let _ = self.engine.policy_set(noema_core::api::PolicySetRequest {
                principal: self.principal.clone(),
                write: Some(mapped),
            });
        }

        /// Query `noema-core`'s native `jieba-rs` + PageIndex + Graph `MemoryPack`.
        pub fn native_recall_summaries(
            &self,
            query: &str,
            budget_tokens: usize,
        ) -> Result<Vec<(String, String, String, f32)>, String> {
            let pack = self
                .engine
                .recall(RecallRequest {
                    principal: self.principal.clone(),
                    query: query.to_string(),
                    cwd: None,
                    budget_tokens,
                })
                .map_err(|e| e.to_string())?;
            Ok(pack
                .memories
                .into_iter()
                .map(|m| {
                    (
                        m.id.to_string(),
                        m.kind,
                        m.text.unwrap_or_default(),
                        m.score,
                    )
                })
                .collect())
        }

        /// Hydrate on-disk `noema-core` Cortex Markdown files & Hippocampus pending inbox into `NoemaMemoryState`.
        pub fn hydrate_into(&self, state: &mut NoemaMemoryState) {
            state.native_engine_active = true;
            state.store_path = self.engine.root.display().to_string();

            let cortex_dir = self
                .engine
                .paths
                .user_cortex_dir(&self.principal.tenant_id, &self.principal.user_id);
            if let Ok(entries) = std::fs::read_dir(&cortex_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|s| s.to_str()) != Some("md") {
                        continue;
                    }
                    if let Ok(rec) = noema_core::store::read_memory(&path) {
                        let id_str = rec.id.to_string();
                        if !state.memories.iter().any(|m| m.id == id_str) {
                            state.memories.push(NoemaMemoryRecord {
                                id: id_str,
                                body: rec.body,
                                scope: unmap_scope(rec.scope),
                                layer: NoemaLayer::Cortex,
                                kind: unmap_kind(&rec.kind),
                                sensitivity: unmap_sensitivity(rec.sensitivity),
                                entities: rec.entities,
                                tags: rec.tags,
                                links: Vec::new(),
                                source_doc_id: None,
                                source_doc_title: rec.source.uri,
                                wiki_space_id: None,
                                confidence: rec.confidence,
                                importance: rec.importance,
                                use_count: rec.use_count as u32,
                                status: if rec.status == noema_core::memory::MemoryStatus::Active {
                                    NoemaMemoryStatus::Active
                                } else {
                                    NoemaMemoryStatus::Tombstoned
                                },
                                created_at: "磁盘记忆".to_string(),
                                updated_at: "磁盘记忆".to_string(),
                                last_used_at: None,
                            });
                        }
                    }
                }
            }

            if let Ok(pending) = self.engine.review_list(&self.principal) {
                for cand in pending {
                    let cid = cand.id.to_string();
                    if !state.candidates.iter().any(|c| c.id == cid) {
                        state.candidates.push(NoemaCandidate {
                            id: cid,
                            body: cand.body,
                            scope: unmap_scope(cand.scope),
                            kind: unmap_kind(&cand.kind),
                            sensitivity: unmap_sensitivity(cand.sensitivity),
                            entities: cand.entities,
                            tags: cand.tags,
                            source_doc_id: None,
                            source_doc_title: cand.source.uri,
                            wiki_space_id: None,
                            novelty: cand.novelty,
                            confidence: cand.confidence,
                            importance: cand.importance,
                            conflict_with_id: None,
                            status: NoemaCandidateStatus::Pending,
                            created_at: "本地队列".to_string(),
                        });
                    }
                }
            }
        }
    }

    fn map_scope(s: NoemaScope) -> Scope {
        match s {
            NoemaScope::User => Scope::User,
            NoemaScope::Project => Scope::Project,
            NoemaScope::Team => Scope::Team,
            NoemaScope::Org => Scope::Org,
        }
    }

    fn unmap_scope(s: Scope) -> NoemaScope {
        match s {
            Scope::User => NoemaScope::User,
            Scope::Project => NoemaScope::Project,
            Scope::Team => NoemaScope::Team,
            Scope::Org => NoemaScope::Org,
        }
    }

    fn map_kind(k: NoemaMemoryKind) -> MemoryKind {
        match k {
            NoemaMemoryKind::Preference => MemoryKind::Preference,
            NoemaMemoryKind::Decision => MemoryKind::Decision,
            NoemaMemoryKind::Constraint => MemoryKind::Constraint,
            NoemaMemoryKind::Fact => MemoryKind::Fact,
            NoemaMemoryKind::Reference => MemoryKind::Reference,
            NoemaMemoryKind::Workflow => MemoryKind::Workflow,
            NoemaMemoryKind::Warning => MemoryKind::Warning,
            NoemaMemoryKind::ErrorFix => MemoryKind::ErrorFix,
        }
    }

    fn unmap_kind(k: &MemoryKind) -> NoemaMemoryKind {
        match k {
            MemoryKind::Preference => NoemaMemoryKind::Preference,
            MemoryKind::Decision => NoemaMemoryKind::Decision,
            MemoryKind::Constraint => NoemaMemoryKind::Constraint,
            MemoryKind::Fact => NoemaMemoryKind::Fact,
            MemoryKind::Reference => NoemaMemoryKind::Reference,
            MemoryKind::Workflow => NoemaMemoryKind::Workflow,
            MemoryKind::Warning => NoemaMemoryKind::Warning,
            MemoryKind::ErrorFix => NoemaMemoryKind::ErrorFix,
            MemoryKind::Other(_) => NoemaMemoryKind::Fact,
        }
    }

    fn map_sensitivity(s: NoemaSensitivity) -> SensitivityLevel {
        match s {
            NoemaSensitivity::Public => SensitivityLevel::Public,
            NoemaSensitivity::Internal => SensitivityLevel::Internal,
            NoemaSensitivity::Confidential => SensitivityLevel::Confidential,
            NoemaSensitivity::Secret => SensitivityLevel::Secret,
        }
    }

    fn unmap_sensitivity(s: SensitivityLevel) -> NoemaSensitivity {
        match s {
            SensitivityLevel::Public => NoemaSensitivity::Public,
            SensitivityLevel::Internal => NoemaSensitivity::Internal,
            SensitivityLevel::Confidential | SensitivityLevel::Restricted => {
                NoemaSensitivity::Confidential
            }
            SensitivityLevel::Secret => NoemaSensitivity::Secret,
        }
    }
}

#[cfg(all(feature = "noema", not(target_arch = "wasm32")))]
pub use native::NativeNoemaBridge;
