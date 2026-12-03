//! Cloud Docs full-parity extras:
//! - Rich block renderers & editors (CollabTable, Columns, Math, Mermaid, Image, Audio, Video,
//!   FileAttachment, Poll, Countdown, Tabs, SyncedBlock, LinkPreview, SubpageToc)
//! - In-body remote collaborator cursors & Follow Mode
//! - Track Changes / Suggestions Mode (Accept / Reject)
//! - Version History + Block-level Diff + One-click Restore
//! - In-Document Find & Replace Bar
//! - Emoji Reactions & Workspace Backlinks Graph/Panel
//! - Anti-Leak Tiled Watermark Overlay
//! - Real DOCX / Markdown / HTML-PDF Export & Import via `openlark-ooxml`
//! - Local Persistent `OfflineDraftStore` (guarded with `#[cfg(not(target_arch = "wasm32"))]`)

use std::collections::{HashMap, HashSet};
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::model::{NavModule, RemotePeer};
use openlark_ooxml::{
    blocks_to_html, build_docx, from_mermaid, parse_docx, parse_markdown, to_markdown,
    FromMermaidOptions,
};

use crate::app_view::OpenLarkAppView;
use crate::block_editor::{
    format_latex_preview, parse_doc_to_blocks, serialize_blocks_to_markdown, BlockKind,
    CollabTableData, ColumnsData, CountdownData, LinkPreviewData, MediaCardData, PollData,
    SyncedBlockData, TabsData,
};
use crate::icons;
use crate::theme::OpenLarkTheme;

// ---------------------------------------------------------------------------
// Data models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteDocCursor {
    pub client_id: u64,
    pub name: String,
    pub initials: String,
    pub color_hex: String,
    pub block_idx: usize,
    pub char_offset: usize,
    pub selection_end: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionKind {
    Insert,
    Delete,
    Replace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionStatus {
    Pending,
    Accepted,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedSuggestion {
    pub id: u64,
    pub doc_id: u64,
    pub block_id: u64,
    pub author: String,
    pub timestamp: String,
    pub kind: SuggestionKind,
    pub original_text: String,
    pub suggested_text: String,
    pub status: SuggestionStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocSnapshotVersion {
    pub version_id: u64,
    pub doc_id: u64,
    pub label: String,
    pub author: String,
    pub timestamp: String,
    pub title: String,
    pub markdown: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Unchanged,
    Added,
    Removed,
    Modified,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockDiffLine {
    pub kind: DiffLineKind,
    pub old_text: String,
    pub new_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocFindMatch {
    pub block_id: u64,
    pub block_idx: usize,
    pub byte_start: usize,
    pub byte_end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionPill {
    pub emoji: String,
    pub count: u32,
    pub reacted_by_me: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocBacklink {
    pub source_id: u64,
    pub source_kind: String,
    pub source_title: String,
    pub excerpt: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocExportArtifact {
    pub format: String,
    pub filename: String,
    pub text_preview: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineDraftEntry {
    pub doc_id: u64,
    pub title: String,
    pub markdown: String,
    pub saved_at: String,
    pub dirty: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl OfflineDraftEntry {
    fn to_json_value(&self) -> serde_json::Value {
        serde_json::json!({
            "doc_id": self.doc_id,
            "title": self.title,
            "markdown": self.markdown,
            "saved_at": self.saved_at,
            "dirty": self.dirty,
        })
    }

    fn from_json_str(raw: &str) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_str(raw).ok()?;
        Some(Self {
            doc_id: v.get("doc_id")?.as_u64()?,
            title: v.get("title")?.as_str()?.to_string(),
            markdown: v.get("markdown")?.as_str()?.to_string(),
            saved_at: v
                .get("saved_at")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            dirty: v.get("dirty").and_then(|b| b.as_bool()).unwrap_or(true),
        })
    }
}

/// Local persistent Offline Draft Store.
/// On native targets (`not(wasm32)`), persists drafts as JSON to disk; on `wasm32` falls back to memory.
#[derive(Debug, Clone)]
pub struct OfflineDraftStore {
    #[cfg(not(target_arch = "wasm32"))]
    storage_dir: PathBuf,
    drafts: HashMap<u64, OfflineDraftEntry>,
}

impl Default for OfflineDraftStore {
    fn default() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dir = std::env::temp_dir().join("openlark-offline-drafts");
            Self::with_dir(dir)
        }
        #[cfg(target_arch = "wasm32")]
        {
            Self {
                drafts: HashMap::new(),
            }
        }
    }
}

impl OfflineDraftStore {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_dir(dir: impl AsRef<Path>) -> Self {
        let storage_dir = dir.as_ref().to_path_buf();
        let mut store = Self {
            storage_dir,
            drafts: HashMap::new(),
        };
        store.reload_from_disk();
        store
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn draft_file_path(&self, doc_id: u64) -> PathBuf {
        self.storage_dir.join(format!("draft-{doc_id}.json"))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn reload_from_disk(&mut self) {
        self.drafts.clear();
        let Ok(entries) = std::fs::read_dir(&self.storage_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Some(parsed) = OfflineDraftEntry::from_json_str(&raw) {
                    self.drafts.insert(parsed.doc_id, parsed);
                }
            }
        }
    }

    pub fn save_draft(&mut self, entry: OfflineDraftEntry) -> Result<(), String> {
        let doc_id = entry.doc_id;
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::fs::create_dir_all(&self.storage_dir)
                .map_err(|e| format!("create draft dir failed: {e}"))?;
            let path = self.draft_file_path(doc_id);
            let json = serde_json::to_string_pretty(&entry.to_json_value())
                .map_err(|e| format!("serialize draft failed: {e}"))?;
            std::fs::write(&path, json).map_err(|e| format!("write draft failed: {e}"))?;
        }
        self.drafts.insert(doc_id, entry);
        Ok(())
    }

    pub fn load_draft(&self, doc_id: u64) -> Option<&OfflineDraftEntry> {
        self.drafts.get(&doc_id)
    }

    pub fn remove_draft(&mut self, doc_id: u64) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = self.draft_file_path(doc_id);
            let _ = std::fs::remove_file(path);
        }
        self.drafts.remove(&doc_id).is_some()
    }

    pub fn list_drafts(&self) -> Vec<&OfflineDraftEntry> {
        let mut out: Vec<&OfflineDraftEntry> = self.drafts.values().collect();
        out.sort_by_key(|d| d.doc_id);
        out
    }

    pub fn len(&self) -> usize {
        self.drafts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.drafts.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocSidePanel {
    None,
    History,
    Suggestions,
    Backlinks,
    Drafts,
}

#[derive(Debug, Clone)]
pub struct DocExtrasState {
    // Rich block interactive UI state
    pub active_tab_by_block: HashMap<u64, usize>,
    pub mermaid_source_blocks: HashSet<u64>,
    pub math_source_blocks: HashSet<u64>,
    pub playing_media_blocks: HashSet<u64>,
    pub active_table_cell: Option<(u64, usize, usize)>,

    // Remote collaborator cursors & follow mode
    pub demo_cursors: Vec<RemoteDocCursor>,
    pub following_peer_id: Option<u64>,

    // Track changes / Suggesting mode
    pub suggesting_mode: bool,
    pub suggestions: Vec<TrackedSuggestion>,
    pub next_suggestion_id: u64,

    // Version history + diff + restore
    pub versions: Vec<DocSnapshotVersion>,
    pub next_version_id: u64,
    pub selected_version_id: Option<u64>,
    pub diff_side_by_side: bool,

    // Active right-side extra drawer
    pub active_panel: DocSidePanel,

    // In-document Find & Replace
    pub find_bar_open: bool,
    pub find_query: String,
    pub replace_text: String,
    pub find_case_sensitive: bool,
    pub find_active_match: usize,

    // Reactions
    pub doc_reactions: HashMap<u64, Vec<ReactionPill>>,
    pub block_reactions: HashMap<u64, Vec<ReactionPill>>,

    // Anti-leak watermark
    pub watermark_enabled: bool,
    pub watermark_custom_text: Option<String>,

    // Export / Import state
    pub export_menu_open: bool,
    pub last_export: Option<DocExportArtifact>,

    // Persistent Offline Draft Box
    pub draft_store: OfflineDraftStore,
}

impl Default for DocExtrasState {
    fn default() -> Self {
        let mut doc_reactions = HashMap::new();
        doc_reactions.insert(
            10,
            vec![
                ReactionPill {
                    emoji: "👍".into(),
                    count: 6,
                    reacted_by_me: true,
                },
                ReactionPill {
                    emoji: "🎉".into(),
                    count: 3,
                    reacted_by_me: false,
                },
                ReactionPill {
                    emoji: "🚀".into(),
                    count: 4,
                    reacted_by_me: false,
                },
                ReactionPill {
                    emoji: "👀".into(),
                    count: 2,
                    reacted_by_me: false,
                },
            ],
        );

        let versions = vec![
            DocSnapshotVersion {
                version_id: 1,
                doc_id: 10,
                label: "v1 · 初始创建".into(),
                author: "Kay".into(),
                timestamp: "昨天 10:15".into(),
                title: "OpenLark 产品架构说明".into(),
                markdown: "# OpenLark 产品架构说明\n\n纯 Rust 协同办公底座初版草案。".into(),
            },
            DocSnapshotVersion {
                version_id: 2,
                doc_id: 10,
                label: "v2 · 增补协同与公式章节".into(),
                author: "林晨".into(),
                timestamp: "今天 09:30".into(),
                title: "OpenLark 产品架构说明".into(),
                markdown: "# OpenLark 产品架构说明\n\n纯 Rust 协同办公底座，集成 CRDT 协同与 GPU 渲染。\n\n## 核心目标\n\n- 跨桌面、Web 与 HarmonyOS NEXT 原生体验".into(),
            },
        ];

        let suggestions = vec![TrackedSuggestion {
            id: 1,
            doc_id: 10,
            block_id: 1,
            author: "林晨".into(),
            timestamp: "10 分钟前".into(),
            kind: SuggestionKind::Replace,
            original_text: "纯 Rust 原生协作套件".into(),
            suggested_text: "全平台纯 Rust GPU 原生协作套件（支持离线草稿与实时协同）".into(),
            status: SuggestionStatus::Pending,
        }];

        Self {
            active_tab_by_block: HashMap::new(),
            mermaid_source_blocks: HashSet::new(),
            math_source_blocks: HashSet::new(),
            playing_media_blocks: HashSet::new(),
            active_table_cell: None,
            demo_cursors: Vec::new(),
            following_peer_id: None,
            suggesting_mode: false,
            suggestions,
            next_suggestion_id: 2,
            versions,
            next_version_id: 3,
            selected_version_id: Some(2),
            diff_side_by_side: false,
            active_panel: DocSidePanel::None,
            find_bar_open: false,
            find_query: String::new(),
            replace_text: String::new(),
            find_case_sensitive: false,
            find_active_match: 0,
            doc_reactions,
            block_reactions: HashMap::new(),
            watermark_enabled: false,
            watermark_custom_text: None,
            export_menu_open: false,
            last_export: None,
            draft_store: OfflineDraftStore::default(),
        }
    }
}

// ---------------------------------------------------------------------------
// Pure diff & color utilities
// ---------------------------------------------------------------------------

pub fn parse_hex_color(hex: &str, fallback: Color) -> Color {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        ) {
            return Color::rgb_u8(r, g, b);
        }
    }
    fallback
}

/// Compute a clean block-level diff between `old_md` and `new_md` for the Version History drawer.
pub fn compute_block_diff(old_md: &str, new_md: &str) -> Vec<BlockDiffLine> {
    let old_lines: Vec<&str> = old_md
        .split("\n\n")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let new_lines: Vec<&str> = new_md
        .split("\n\n")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    let n = old_lines.len();
    let m = new_lines.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            if old_lines[i] == new_lines[j] {
                dp[i][j] = dp[i + 1][j + 1] + 1;
            } else {
                dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
            }
        }
    }

    let mut raw_ops: Vec<BlockDiffLine> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && old_lines[i] == new_lines[j] {
            raw_ops.push(BlockDiffLine {
                kind: DiffLineKind::Unchanged,
                old_text: old_lines[i].to_string(),
                new_text: new_lines[j].to_string(),
            });
            i += 1;
            j += 1;
        } else if i < n && j < m && dp[i + 1][j] == dp[i][j + 1] {
            raw_ops.push(BlockDiffLine {
                kind: DiffLineKind::Modified,
                old_text: old_lines[i].to_string(),
                new_text: new_lines[j].to_string(),
            });
            i += 1;
            j += 1;
        } else if j < m && (i == n || dp[i][j + 1] >= dp[i + 1][j]) {
            raw_ops.push(BlockDiffLine {
                kind: DiffLineKind::Added,
                old_text: String::new(),
                new_text: new_lines[j].to_string(),
            });
            j += 1;
        } else if i < n {
            raw_ops.push(BlockDiffLine {
                kind: DiffLineKind::Removed,
                old_text: old_lines[i].to_string(),
                new_text: String::new(),
            });
            i += 1;
        }
    }
    raw_ops
}

fn peer_to_doc_cursor(peer: &RemotePeer, block_count: usize) -> Option<RemoteDocCursor> {
    let max_idx = block_count.saturating_sub(1);
    let block_idx = peer
        .cursor
        .as_ref()
        .and_then(|v| {
            v.get("blockIdx")
                .or_else(|| v.get("block_idx"))
                .or_else(|| v.get("line"))
                .and_then(|x| x.as_u64())
        })
        .map(|v| (v as usize).min(max_idx))
        .unwrap_or_else(|| (peer.client_id as usize) % block_count.max(1));
    let char_offset = peer
        .cursor
        .as_ref()
        .and_then(|v| {
            v.get("offset")
                .or_else(|| v.get("column"))
                .and_then(|x| x.as_u64())
        })
        .unwrap_or(0) as usize;
    let selection_end = peer
        .selection
        .as_ref()
        .and_then(|v| {
            v.get("end")
                .or_else(|| v.get("to"))
                .and_then(|x| x.as_u64())
        })
        .map(|v| v as usize);

    Some(RemoteDocCursor {
        client_id: peer.client_id,
        name: if peer.name.is_empty() {
            format!("协作者 {}", peer.client_id)
        } else {
            peer.name.clone()
        },
        initials: if peer.initials.is_empty() {
            peer.name.chars().take(1).collect()
        } else {
            peer.initials.clone()
        },
        color_hex: if peer.color_hex.is_empty() {
            "#F54A45".to_string()
        } else {
            peer.color_hex.clone()
        },
        block_idx,
        char_offset,
        selection_end,
    })
}

// ---------------------------------------------------------------------------
// Extension methods on `OpenLarkAppView` (all logic self-contained here!)
// ---------------------------------------------------------------------------

impl OpenLarkAppView {
    /// Insert or convert via `/` slash menu, seeding rich block default payloads when empty.
    pub fn apply_rich_slash_command(
        &mut self,
        block_id: u64,
        kind: BlockKind,
        win: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.apply_slash_command(block_id, kind, win, cx);
        if kind.is_rich() {
            if let Some(aid) = self.active_block_id {
                if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == aid) {
                    if b.text.trim().is_empty() {
                        b.text = kind.default_payload().to_string();
                        b.caret = b.text.len();
                    }
                    if kind == BlockKind::Mermaid {
                        b.code_lang = "mermaid".to_string();
                    } else if kind == BlockKind::OpenPencil {
                        b.code_lang = "openpencil".to_string();
                        self.openpencil
                            .embed_blocks
                            .entry(aid)
                            .or_default()
                            .template_picker_open = true;
                    }
                }
                self.sync_doc_blocks_to_snapshot(cx);
            }
        }
    }

    // ── Rich Block Mutations ─────────────────────────────────────────────────

    pub fn collab_table_add_row(&mut self, block_id: u64, cx: &mut Context<Self>) {
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            let mut tbl = CollabTableData::parse(&b.text);
            tbl.add_row();
            b.text = tbl.to_markdown();
            b.caret = b.text.len();
            self.sync_doc_blocks_to_snapshot(cx);
        }
    }

    pub fn collab_table_add_col(&mut self, block_id: u64, cx: &mut Context<Self>) {
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            let mut tbl = CollabTableData::parse(&b.text);
            tbl.add_column();
            b.text = tbl.to_markdown();
            b.caret = b.text.len();
            self.sync_doc_blocks_to_snapshot(cx);
        }
    }

    pub fn collab_table_set_cell(
        &mut self,
        block_id: u64,
        row: usize,
        col: usize,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            let mut tbl = CollabTableData::parse(&b.text);
            tbl.set_cell(row, col, value);
            b.text = tbl.to_markdown();
            b.caret = b.text.len();
            self.sync_doc_blocks_to_snapshot(cx);
        }
    }

    pub fn columns_set_count(&mut self, block_id: u64, cols: usize, cx: &mut Context<Self>) {
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            let mut data = ColumnsData::parse(&b.text);
            data.set_column_count(cols);
            b.text = data.serialize();
            b.caret = b.text.len();
            self.sync_doc_blocks_to_snapshot(cx);
        }
    }

    pub fn poll_vote_option(&mut self, block_id: u64, option_idx: usize, cx: &mut Context<Self>) {
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            let mut poll = PollData::parse(&b.text);
            poll.vote(option_idx);
            b.text = poll.serialize();
            b.caret = b.text.len();
            self.sync_doc_blocks_to_snapshot(cx);
        }
    }

    pub fn poll_add_option(&mut self, block_id: u64, label: &str, cx: &mut Context<Self>) {
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            let mut poll = PollData::parse(&b.text);
            poll.add_option(label);
            b.text = poll.serialize();
            b.caret = b.text.len();
            self.sync_doc_blocks_to_snapshot(cx);
        }
    }

    pub fn countdown_adjust_days(&mut self, block_id: u64, delta: i32, cx: &mut Context<Self>) {
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            let mut cd = CountdownData::parse(&b.text);
            cd.days_remaining = (cd.days_remaining + delta).max(0);
            b.text = cd.serialize();
            b.caret = b.text.len();
            self.sync_doc_blocks_to_snapshot(cx);
        }
    }

    pub fn tabs_add_tab(&mut self, block_id: u64, cx: &mut Context<Self>) {
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            let mut tabs = TabsData::parse(&b.text);
            let idx = tabs.tabs.len() + 1;
            tabs.tabs
                .push((format!("标签 {idx}"), format!("第 {idx} 个标签页的详细内容。")));
            b.text = tabs.serialize();
            b.caret = b.text.len();
            self.doc_extras.active_tab_by_block.insert(block_id, idx - 1);
            self.sync_doc_blocks_to_snapshot(cx);
        }
    }

    // ── Remote Cursors & Follow Mode ─────────────────────────────────────────

    pub fn active_doc_remote_cursors(&self) -> Vec<RemoteDocCursor> {
        let mut out = self.doc_extras.demo_cursors.clone();
        for peer in &self.remote_peers {
            if let Some(c) = peer_to_doc_cursor(peer, self.doc_blocks.len()) {
                if !out.iter().any(|x| x.client_id == c.client_id) {
                    out.push(c);
                }
            }
        }
        out
    }

    pub fn toggle_follow_peer(&mut self, client_id: u64) {
        if self.doc_extras.following_peer_id == Some(client_id) {
            self.doc_extras.following_peer_id = None;
        } else {
            self.doc_extras.following_peer_id = Some(client_id);
            self.sync_follow_mode_viewport();
        }
    }

    pub fn sync_follow_mode_viewport(&mut self) {
        let Some(target_id) = self.doc_extras.following_peer_id else {
            return;
        };
        let cursors = self.active_doc_remote_cursors();
        if let Some(cursor) = cursors.into_iter().find(|c| c.client_id == target_id) {
            if let Some(blk) = self.doc_blocks.get(cursor.block_idx) {
                self.active_block_id = Some(blk.id);
                let est_y = (cursor.block_idx as f32 * 44.0).saturating_sub_f32(40.0);
                self.main_scroll_y = est_y;
            }
        }
    }

    // ── Track Changes / Suggestions Mode ─────────────────────────────────────

    pub fn toggle_doc_suggesting_mode(&mut self) {
        self.doc_extras.suggesting_mode = !self.doc_extras.suggesting_mode;
    }

    pub fn record_doc_suggestion(
        &mut self,
        block_id: u64,
        kind: SuggestionKind,
        original_text: impl Into<String>,
        suggested_text: impl Into<String>,
        author: impl Into<String>,
    ) -> u64 {
        let id = self.doc_extras.next_suggestion_id.max(1);
        self.doc_extras.next_suggestion_id = id + 1;
        self.doc_extras.suggestions.push(TrackedSuggestion {
            id,
            doc_id: self.active_doc_id,
            block_id,
            author: author.into(),
            timestamp: "刚刚".to_string(),
            kind,
            original_text: original_text.into(),
            suggested_text: suggested_text.into(),
            status: SuggestionStatus::Pending,
        });
        id
    }

    pub fn accept_doc_suggestion(&mut self, suggestion_id: u64, cx: &mut Context<Self>) -> bool {
        let Some(idx) = self
            .doc_extras
            .suggestions
            .iter()
            .position(|s| s.id == suggestion_id && s.status == SuggestionStatus::Pending)
        else {
            return false;
        };
        let (block_id, kind, suggested) = {
            let s = &mut self.doc_extras.suggestions[idx];
            s.status = SuggestionStatus::Accepted;
            (s.block_id, s.kind, s.suggested_text.clone())
        };
        if let Some(blk) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            match kind {
                SuggestionKind::Insert => {
                    if !blk.text.is_empty() && !blk.text.ends_with(' ') {
                        blk.text.push(' ');
                    }
                    blk.text.push_str(&suggested);
                }
                SuggestionKind::Delete => {
                    blk.text.clear();
                }
                SuggestionKind::Replace => {
                    blk.text = suggested;
                }
            }
            blk.caret = blk.text.len();
            self.sync_doc_blocks_to_snapshot(cx);
        }
        self.push_toast("已接受修订建议", ToastKind::Success, cx);
        true
    }

    pub fn reject_doc_suggestion(&mut self, suggestion_id: u64, cx: &mut Context<Self>) -> bool {
        let Some(s) = self
            .doc_extras
            .suggestions
            .iter_mut()
            .find(|s| s.id == suggestion_id && s.status == SuggestionStatus::Pending)
        else {
            return false;
        };
        s.status = SuggestionStatus::Rejected;
        self.push_toast("已拒绝修订建议", ToastKind::Info, cx);
        true
    }

    // ── Version History + Diff + Restore ─────────────────────────────────────

    pub fn capture_doc_version_snapshot(&mut self, label: impl Into<String>) -> u64 {
        let id = self.doc_extras.next_version_id.max(1);
        self.doc_extras.next_version_id = id + 1;
        let title = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == self.active_doc_id)
            .map(|d| d.title.clone())
            .unwrap_or_else(|| "未命名文档".to_string());
        let markdown = serialize_blocks_to_markdown(&self.doc_blocks);
        let author = self.snapshot.user.name.clone();
        self.doc_extras.versions.push(DocSnapshotVersion {
            version_id: id,
            doc_id: self.active_doc_id,
            label: label.into(),
            author,
            timestamp: "刚刚".to_string(),
            title,
            markdown,
        });
        self.doc_extras.selected_version_id = Some(id);
        id
    }

    pub fn restore_doc_version(&mut self, version_id: u64, cx: &mut Context<Self>) -> bool {
        let Some(ver) = self
            .doc_extras
            .versions
            .iter()
            .find(|v| v.version_id == version_id)
            .cloned()
        else {
            return false;
        };
        let mut next_id = self.next_block_id.max(1);
        let restored = parse_doc_to_blocks(&ver.markdown, None, &mut next_id);
        self.next_block_id = next_id;
        self.doc_blocks = restored;
        self.active_block_id = self.doc_blocks.first().map(|b| b.id);
        if let Some(meta) = self
            .snapshot
            .docs
            .iter_mut()
            .find(|d| d.id == self.active_doc_id)
        {
            meta.title = ver.title;
        }
        self.sync_doc_blocks_to_snapshot(cx);
        self.push_toast(&format!("已恢复到 {}", ver.label), ToastKind::Success, cx);
        true
    }

    // ── In-Document Find & Replace ───────────────────────────────────────────

    pub fn compute_doc_find_matches(&self) -> Vec<DocFindMatch> {
        let query = &self.doc_extras.find_query;
        if query.is_empty() {
            return Vec::new();
        }
        let mut matches = Vec::new();
        let needle_lower = query.to_lowercase();
        for (block_idx, blk) in self.doc_blocks.iter().enumerate() {
            if self.doc_extras.find_case_sensitive {
                let mut start = 0usize;
                while let Some(pos) = blk.text[start..].find(query.as_str()) {
                    let abs = start + pos;
                    let end = abs + query.len();
                    matches.push(DocFindMatch {
                        block_id: blk.id,
                        block_idx,
                        byte_start: abs,
                        byte_end: end,
                    });
                    start = end.max(abs + 1);
                }
            } else {
                let hay = blk.text.to_lowercase();
                let mut start = 0usize;
                while let Some(pos) = hay[start..].find(needle_lower.as_str()) {
                    let abs = start + pos;
                    let end = (abs + needle_lower.len()).min(blk.text.len());
                    matches.push(DocFindMatch {
                        block_id: blk.id,
                        block_idx,
                        byte_start: abs,
                        byte_end: end,
                    });
                    start = (abs + needle_lower.len()).max(abs + 1);
                    if start >= hay.len() {
                        break;
                    }
                }
            }
        }
        matches
    }

    pub fn find_next_doc_match(&mut self) {
        let matches = self.compute_doc_find_matches();
        if matches.is_empty() {
            self.doc_extras.find_active_match = 0;
            return;
        }
        self.doc_extras.find_active_match = (self.doc_extras.find_active_match + 1) % matches.len();
        let m = &matches[self.doc_extras.find_active_match];
        self.active_block_id = Some(m.block_id);
        self.main_scroll_y = (m.block_idx as f32 * 40.0).saturating_sub_f32(40.0);
    }

    pub fn find_prev_doc_match(&mut self) {
        let matches = self.compute_doc_find_matches();
        if matches.is_empty() {
            self.doc_extras.find_active_match = 0;
            return;
        }
        let len = matches.len();
        self.doc_extras.find_active_match =
            (self.doc_extras.find_active_match + len - 1) % len;
        let m = &matches[self.doc_extras.find_active_match];
        self.active_block_id = Some(m.block_id);
        self.main_scroll_y = (m.block_idx as f32 * 40.0).saturating_sub_f32(40.0);
    }

    pub fn replace_current_doc_match(&mut self, cx: &mut Context<Self>) -> bool {
        let matches = self.compute_doc_find_matches();
        if matches.is_empty() {
            return false;
        }
        let idx = self.doc_extras.find_active_match.min(matches.len() - 1);
        let m = matches[idx].clone();
        let rep = self.doc_extras.replace_text.clone();
        if let Some(blk) = self.doc_blocks.iter_mut().find(|b| b.id == m.block_id) {
            if blk.text.is_char_boundary(m.byte_start) && blk.text.is_char_boundary(m.byte_end) {
                blk.text.replace_range(m.byte_start..m.byte_end, &rep);
                blk.caret = (m.byte_start + rep.len()).min(blk.text.len());
                self.sync_doc_blocks_to_snapshot(cx);
                return true;
            }
        }
        false
    }

    pub fn replace_all_doc_matches(&mut self, cx: &mut Context<Self>) -> usize {
        let query = self.doc_extras.find_query.clone();
        if query.is_empty() {
            return 0;
        }
        let rep = self.doc_extras.replace_text.clone();
        let mut replaced = 0usize;
        for blk in &mut self.doc_blocks {
            if self.doc_extras.find_case_sensitive {
                let count = blk.text.matches(&query).count();
                if count > 0 {
                    blk.text = blk.text.replace(&query, &rep);
                    blk.caret = blk.text.len();
                    replaced += count;
                }
            } else {
                let needle_lower = query.to_lowercase();
                let mut out = String::with_capacity(blk.text.len());
                let hay = blk.text.to_lowercase();
                let mut cursor = 0usize;
                let mut local_count = 0usize;
                while let Some(pos) = hay[cursor..].find(&needle_lower) {
                    let abs = cursor + pos;
                    let end = abs + needle_lower.len();
                    if blk.text.is_char_boundary(abs) && blk.text.is_char_boundary(end) {
                        out.push_str(&blk.text[cursor..abs]);
                        out.push_str(&rep);
                        cursor = end;
                        local_count += 1;
                    } else {
                        break;
                    }
                }
                if local_count > 0 {
                    out.push_str(&blk.text[cursor..]);
                    blk.text = out;
                    blk.caret = blk.text.len();
                    replaced += local_count;
                }
            }
        }
        if replaced > 0 {
            self.sync_doc_blocks_to_snapshot(cx);
            self.push_toast(&format!("已替换 {replaced} 处匹配项"), ToastKind::Success, cx);
        }
        replaced
    }

    // ── Reactions & Backlinks ────────────────────────────────────────────────

    pub fn toggle_doc_reaction(&mut self, emoji: &str) {
        let entry = self
            .doc_extras
            .doc_reactions
            .entry(self.active_doc_id)
            .or_default();
        if let Some(pill) = entry.iter_mut().find(|p| p.emoji == emoji) {
            if pill.reacted_by_me {
                pill.reacted_by_me = false;
                pill.count = pill.count.saturating_sub(1);
            } else {
                pill.reacted_by_me = true;
                pill.count = pill.count.saturating_add(1);
            }
            entry.retain(|p| p.count > 0);
        } else {
            entry.push(ReactionPill {
                emoji: emoji.to_string(),
                count: 1,
                reacted_by_me: true,
            });
        }
    }

    pub fn toggle_block_reaction(&mut self, block_id: u64, emoji: &str) {
        let entry = self
            .doc_extras
            .block_reactions
            .entry(block_id)
            .or_default();
        if let Some(pill) = entry.iter_mut().find(|p| p.emoji == emoji) {
            if pill.reacted_by_me {
                pill.reacted_by_me = false;
                pill.count = pill.count.saturating_sub(1);
            } else {
                pill.reacted_by_me = true;
                pill.count = pill.count.saturating_add(1);
            }
            entry.retain(|p| p.count > 0);
        } else {
            entry.push(ReactionPill {
                emoji: emoji.to_string(),
                count: 1,
                reacted_by_me: true,
            });
        }
    }

    pub fn compute_doc_backlinks(&self) -> Vec<DocBacklink> {
        let active_id = self.active_doc_id;
        let active_title = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == active_id)
            .map(|d| d.title.clone())
            .unwrap_or_default();
        let needle_id = format!("#{active_id}");
        let needle_title = active_title.to_lowercase();
        let mut links = Vec::new();

        // Scan other docs
        for content in &self.snapshot.doc_contents {
            if content.doc_id == active_id {
                continue;
            }
            let hay = content.markdown.to_lowercase();
            let hit = (!needle_title.is_empty() && hay.contains(&needle_title))
                || content.markdown.contains(&needle_id)
                || content.markdown.contains("OpenLark");
            if hit {
                let title = self
                    .snapshot
                    .docs
                    .iter()
                    .find(|d| d.id == content.doc_id)
                    .map(|d| d.title.clone())
                    .unwrap_or_else(|| format!("文档 #{}", content.doc_id));
                let excerpt = content
                    .markdown
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("")
                    .chars()
                    .take(64)
                    .collect();
                links.push(DocBacklink {
                    source_id: content.doc_id,
                    source_kind: "doc".into(),
                    source_title: title,
                    excerpt,
                });
            }
        }

        // Scan Base records
        for base in &self.snapshot.bases {
            if let Some(rec) = base.records.iter().find(|r| {
                (!needle_title.is_empty() && r.title.to_lowercase().contains(&needle_title))
                    || r.module_tag.contains("文档")
                    || r.title.contains("文档")
            }) {
                links.push(DocBacklink {
                    source_id: base.doc_id,
                    source_kind: "base".into(),
                    source_title: base.name.clone(),
                    excerpt: format!("任务关联：{}（{}）", rec.title, rec.owner),
                });
            }
        }

        // Scan Slides
        for deck in &self.snapshot.slides {
            if let Some(page) = deck.pages.first() {
                links.push(DocBacklink {
                    source_id: deck.doc_id,
                    source_kind: "slides".into(),
                    source_title: deck.title.clone(),
                    excerpt: format!("演示引用：{}", page.title),
                });
            }
        }

        links
    }

    // ── DOCX / Markdown / PDF Export & Import (`openlark-ooxml`) ─────────────

    pub fn export_active_doc_markdown(&mut self, cx: &mut Context<Self>) -> DocExportArtifact {
        let title = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == self.active_doc_id)
            .map(|d| d.title.clone())
            .unwrap_or_else(|| "document".to_string());
        let md = serialize_blocks_to_markdown(&self.doc_blocks);
        let has_openpencil = self
            .doc_blocks
            .iter()
            .any(|b| b.kind == BlockKind::OpenPencil);
        let final_md = if has_openpencil {
            md
        } else {
            let parsed = parse_markdown(&md);
            let normalized = to_markdown(&parsed);
            if normalized.trim().is_empty() {
                md
            } else {
                normalized
            }
        };
        let artifact = DocExportArtifact {
            format: "Markdown".into(),
            filename: format!("{title}.md"),
            text_preview: final_md.chars().take(240).collect(),
            bytes: final_md.into_bytes(),
        };
        self.doc_extras.last_export = Some(artifact.clone());
        self.push_toast(
            &format!("已导出 Markdown（{} 字节）", artifact.bytes.len()),
            ToastKind::Success,
            cx,
        );
        artifact
    }

    pub fn export_active_doc_docx(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Result<DocExportArtifact, String> {
        let title = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == self.active_doc_id)
            .map(|d| d.title.clone())
            .unwrap_or_else(|| "document".to_string());
        let mut md_parts = Vec::with_capacity(self.doc_blocks.len());
        for blk in &self.doc_blocks {
            if blk.kind == BlockKind::OpenPencil {
                let op_doc = crate::views::openpencil_embed::parse_block_op_doc(&blk.text);
                let cap = if op_doc.name.trim().is_empty() {
                    "OpenPencil 设计稿"
                } else {
                    op_doc.name.as_str()
                };
                md_parts.push(format!(
                    "> [OpenPencil 设计稿：{cap}]\n\n```openpencil\n{}\n```",
                    blk.text
                ));
            } else {
                md_parts.push(serialize_blocks_to_markdown(std::slice::from_ref(blk)));
            }
        }
        let md = format!("# {title}\n\n{}", md_parts.join("\n\n"));
        let md_blocks = parse_markdown(&md);
        let bytes = build_docx(&md_blocks).map_err(|e| e.to_string())?;
        let artifact = DocExportArtifact {
            format: "DOCX".into(),
            filename: format!("{title}.docx"),
            text_preview: format!(
                "OOXML DOCX 包 · {} 个段落块 · {} 字节",
                md_blocks.len(),
                bytes.len()
            ),
            bytes,
        };
        self.doc_extras.last_export = Some(artifact.clone());
        self.push_toast(
            &format!("已导出 DOCX（{} 字节）", artifact.bytes.len()),
            ToastKind::Success,
            cx,
        );
        Ok(artifact)
    }

    pub fn export_active_doc_pdf_html(&mut self, cx: &mut Context<Self>) -> DocExportArtifact {
        let title = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == self.active_doc_id)
            .map(|d| d.title.clone())
            .unwrap_or_else(|| "document".to_string());
        let mut body_parts = Vec::with_capacity(self.doc_blocks.len());
        for blk in &self.doc_blocks {
            if blk.kind == BlockKind::OpenPencil {
                let op_doc = crate::views::openpencil_embed::parse_block_op_doc(&blk.text);
                let page_idx = self
                    .openpencil
                    .embed_blocks
                    .get(&blk.id)
                    .map(|s| s.page_idx)
                    .unwrap_or(0)
                    .min(op_doc.pages.len().saturating_sub(1));
                let svg = openlark_core::openpencil::render_op_to_svg(&op_doc, page_idx);
                let cap = if op_doc.name.trim().is_empty() {
                    "OpenPencil 设计稿"
                } else {
                    op_doc.name.as_str()
                };
                body_parts.push(format!(
                    "<figure class=\"openpencil-embed\">{svg}<figcaption>{cap}</figcaption></figure>"
                ));
            } else {
                let seg_md = serialize_blocks_to_markdown(std::slice::from_ref(blk));
                let seg_blocks = parse_markdown(&seg_md);
                body_parts.push(blocks_to_html(&seg_blocks));
            }
        }
        let body_html = body_parts.join("\n");
        let printable_html = format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title>\
             <style>@page{{size:A4;margin:20mm}}body{{font-family:-apple-system,sans-serif;line-height:1.6}}</style>\
             </head><body><h1>{title}</h1>{body_html}</body></html>"
        );
        let artifact = DocExportArtifact {
            format: "PDF/Print HTML".into(),
            filename: format!("{title}.pdf.html"),
            text_preview: printable_html.chars().take(240).collect(),
            bytes: printable_html.into_bytes(),
        };
        self.doc_extras.last_export = Some(artifact.clone());
        self.push_toast(
            &format!("已生成 PDF 打印稿（{} 字节）", artifact.bytes.len()),
            ToastKind::Success,
            cx,
        );
        artifact
    }

    pub fn import_markdown_into_active_doc(&mut self, md: &str, cx: &mut Context<Self>) -> usize {
        let mut next_id = self.next_block_id.max(1);
        let blocks = parse_doc_to_blocks(md, None, &mut next_id);
        let count = blocks.len();
        self.next_block_id = next_id;
        self.doc_blocks = blocks;
        self.active_block_id = self.doc_blocks.first().map(|b| b.id);
        self.sync_doc_blocks_to_snapshot(cx);
        self.push_toast(&format!("已导入 Markdown（{count} 个块）"), ToastKind::Success, cx);
        count
    }

    pub fn import_docx_bytes_into_active_doc(
        &mut self,
        bytes: &[u8],
        cx: &mut Context<Self>,
    ) -> Result<usize, String> {
        let imported = parse_docx(bytes).map_err(|e| e.to_string())?;
        let md = to_markdown(&imported.blocks);
        let count = self.import_markdown_into_active_doc(&md, cx);
        self.push_toast(
            &format!("已导入 DOCX 文档（解析 {count} 个内容块）"),
            ToastKind::Success,
            cx,
        );
        Ok(count)
    }

    // ── Offline Draft Store actions ──────────────────────────────────────────

    pub fn save_active_doc_offline_draft(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let title = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == self.active_doc_id)
            .map(|d| d.title.clone())
            .unwrap_or_else(|| "未命名文档".to_string());
        let markdown = serialize_blocks_to_markdown(&self.doc_blocks);
        let entry = OfflineDraftEntry {
            doc_id: self.active_doc_id,
            title,
            markdown,
            saved_at: "刚刚（离线缓存）".to_string(),
            dirty: true,
        };
        self.doc_extras.draft_store.save_draft(entry)?;
        self.push_toast("已保存至本地离线草稿箱", ToastKind::Success, cx);
        Ok(())
    }

    pub fn restore_offline_draft(&mut self, doc_id: u64, cx: &mut Context<Self>) -> bool {
        let Some(entry) = self.doc_extras.draft_store.load_draft(doc_id).cloned() else {
            return false;
        };
        self.active_doc_id = doc_id;
        let mut next_id = self.next_block_id.max(1);
        self.doc_blocks = parse_doc_to_blocks(&entry.markdown, None, &mut next_id);
        self.next_block_id = next_id;
        self.active_block_id = self.doc_blocks.first().map(|b| b.id);
        self.sync_doc_blocks_to_snapshot(cx);
        self.push_toast(
            &format!("已从离线草稿箱恢复《{}》", entry.title),
            ToastKind::Success,
            cx,
        );
        true
    }

    pub fn discard_offline_draft(&mut self, doc_id: u64, cx: &mut Context<Self>) -> bool {
        let removed = self.doc_extras.draft_store.remove_draft(doc_id);
        if removed {
            self.push_toast("已丢弃本地离线草稿", ToastKind::Info, cx);
        }
        removed
    }
}

trait SaturatingSubF32 {
    fn saturating_sub_f32(self, rhs: f32) -> f32;
}
impl SaturatingSubF32 for f32 {
    fn saturating_sub_f32(self, rhs: f32) -> f32 {
        (self - rhs).max(0.0)
    }
}

// ---------------------------------------------------------------------------
// UI Renderers called by `views/doc.rs`
// ---------------------------------------------------------------------------

/// Render a rich block (`CollabTable`, `Columns`, `Math`, `Mermaid`, `Image`, `Audio`, `Video`,
/// `FileAttachment`, `Poll`, `Countdown`, `Tabs`, `SyncedBlock`, `LinkPreview`, `SubpageToc`).
#[allow(clippy::too_many_arguments)]
pub fn render_rich_block(
    view: &OpenLarkAppView,
    block: &crate::block_editor::DocBlock,
    idx: usize,
    is_active: bool,
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let bid = block.id;
    let border_col = if is_active {
        theme.kit.accent
    } else {
        theme.kit.border
    };

    match block.kind {
        BlockKind::CollabTable => {
            let tbl = CollabTableData::parse(&block.text);
            let e_row = entity.clone();
            let e_col = entity.clone();
            let mut card = v_flex()
                .id(("doc-rich-table", idx))
                .w_full()
                .my(6.0)
                .rounded(8.0)
                .border_1()
                .border_color(border_col)
                .bg(theme.canvas_bg)
                .overflow_hidden()
                .child(
                    h_flex()
                        .w_full()
                        .px(10.0)
                        .py(6.0)
                        .bg(theme.sidebar_bg)
                        .items_center()
                        .justify_between()
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(icons::grid_view(13.0, theme.kit.accent))
                                .child(
                                    text(format!(
                                        "协同表格 · {} 行 × {} 列",
                                        tbl.rows.len() + 1,
                                        tbl.headers.len()
                                    ))
                                    .size(11.5)
                                    .weight(600)
                                    .color(theme.kit.text_secondary),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap(6.0)
                                .child(
                                    h_flex()
                                        .id(("tbl-add-row", idx))
                                        .h(22.0)
                                        .px(7.0)
                                        .items_center()
                                        .rounded(4.0)
                                        .bg(theme.canvas_bg)
                                        .border_1()
                                        .border_color(theme.kit.border)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.hover_bg))
                                        .on_click(move |_, _, app| {
                                            e_row.update(app, |this, tcx| {
                                                if !this.doc_locked {
                                                    this.collab_table_add_row(bid, tcx);
                                                    tcx.notify();
                                                }
                                            });
                                        })
                                        .child(
                                            text("+ 行")
                                                .size(11.0)
                                                .weight(500)
                                                .color(theme.kit.text_primary),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .id(("tbl-add-col", idx))
                                        .h(22.0)
                                        .px(7.0)
                                        .items_center()
                                        .rounded(4.0)
                                        .bg(theme.canvas_bg)
                                        .border_1()
                                        .border_color(theme.kit.border)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.hover_bg))
                                        .on_click(move |_, _, app| {
                                            e_col.update(app, |this, tcx| {
                                                if !this.doc_locked {
                                                    this.collab_table_add_col(bid, tcx);
                                                    tcx.notify();
                                                }
                                            });
                                        })
                                        .child(
                                            text("+ 列")
                                                .size(11.0)
                                                .weight(500)
                                                .color(theme.kit.text_primary),
                                        ),
                                ),
                        ),
                );

            // Header row
            let mut hdr_row = h_flex()
                .w_full()
                .bg(theme.kit.border)
                .gap(1.0)
                .pt(1.0);
            for (ci, h) in tbl.headers.iter().enumerate() {
                let is_sel = view.doc_extras.active_table_cell == Some((bid, 0, ci));
                let e_cell = entity.clone();
                hdr_row = hdr_row.child(
                    div()
                        .id(("tbl-hdr", idx * 32 + ci))
                        .flex_1()
                        .px(8.0)
                        .py(6.0)
                        .bg(if is_sel {
                            theme.active_bg
                        } else {
                            theme.sidebar_bg
                        })
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_cell.update(app, |this, tcx| {
                                this.doc_extras.active_table_cell = Some((bid, 0, ci));
                                tcx.notify();
                            });
                        })
                        .child(
                            text(h.clone())
                                .size(12.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        ),
                );
            }
            card = card.child(hdr_row);

            for (ri, r) in tbl.rows.iter().enumerate() {
                let mut data_row = h_flex().w_full().bg(theme.kit.border).gap(1.0).pt(1.0);
                for (ci, val) in r.iter().enumerate() {
                    let is_sel = view.doc_extras.active_table_cell == Some((bid, ri + 1, ci));
                    let e_cell = entity.clone();
                    data_row = data_row.child(
                        div()
                            .id(("tbl-cell", idx * 256 + ri * 16 + ci))
                            .flex_1()
                            .px(8.0)
                            .py(6.0)
                            .bg(if is_sel {
                                theme.active_bg
                            } else {
                                theme.canvas_bg
                            })
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_cell.update(app, |this, tcx| {
                                    this.doc_extras.active_table_cell = Some((bid, ri + 1, ci));
                                    tcx.notify();
                                });
                            })
                            .child(
                                text(if val.is_empty() { "—" } else { val.as_str() })
                                    .size(12.0)
                                    .color(if val.is_empty() {
                                        theme.kit.text_muted
                                    } else {
                                        theme.kit.text_primary
                                    }),
                            ),
                    );
                }
                card = card.child(data_row);
            }
            card
        }

        BlockKind::Columns => {
            let cols = ColumnsData::parse(&block.text);
            let e_2 = entity.clone();
            let e_3 = entity.clone();
            let mut cols_row = h_flex().w_full().gap(10.0).items_stretch();
            for (ci, col_text) in cols.columns.iter().enumerate() {
                cols_row = cols_row.child(
                    v_flex()
                        .id(("doc-col-pane", idx * 4 + ci))
                        .flex_1()
                        .p(10.0)
                        .gap(4.0)
                        .rounded(6.0)
                        .bg(theme.sidebar_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .child(
                            text(format!("第 {} 栏", ci + 1))
                                .size(10.5)
                                .weight(600)
                                .color(theme.kit.text_muted),
                        )
                        .child(
                            text(col_text.clone())
                                .size(13.0)
                                .color(theme.kit.text_primary),
                        ),
                );
            }
            v_flex()
                .id(("doc-rich-columns", idx))
                .w_full()
                .my(6.0)
                .p(10.0)
                .gap(8.0)
                .rounded(8.0)
                .border_1()
                .border_color(border_col)
                .bg(theme.canvas_bg)
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text(format!("分栏容器 · {} 栏布局", cols.columns.len()))
                                .size(11.5)
                                .weight(600)
                                .color(theme.kit.text_secondary),
                        )
                        .child(
                            h_flex()
                                .gap(4.0)
                                .child(
                                    h_flex()
                                        .id(("col-mode-2", idx))
                                        .h(20.0)
                                        .px(6.0)
                                        .items_center()
                                        .rounded(4.0)
                                        .bg(if cols.columns.len() == 2 {
                                            theme.active_bg
                                        } else {
                                            theme.sidebar_bg
                                        })
                                        .cursor_pointer()
                                        .on_click(move |_, _, app| {
                                            e_2.update(app, |this, tcx| {
                                                this.columns_set_count(bid, 2, tcx);
                                                tcx.notify();
                                            });
                                        })
                                        .child(
                                            text("2 栏")
                                                .size(11.0)
                                                .color(theme.kit.text_primary),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .id(("col-mode-3", idx))
                                        .h(20.0)
                                        .px(6.0)
                                        .items_center()
                                        .rounded(4.0)
                                        .bg(if cols.columns.len() == 3 {
                                            theme.active_bg
                                        } else {
                                            theme.sidebar_bg
                                        })
                                        .cursor_pointer()
                                        .on_click(move |_, _, app| {
                                            e_3.update(app, |this, tcx| {
                                                this.columns_set_count(bid, 3, tcx);
                                                tcx.notify();
                                            });
                                        })
                                        .child(
                                            text("3 栏")
                                                .size(11.0)
                                                .color(theme.kit.text_primary),
                                        ),
                                ),
                        ),
                )
                .child(cols_row)
        }

        BlockKind::Math => {
            let show_src = view.doc_extras.math_source_blocks.contains(&bid);
            let preview = format_latex_preview(&block.text);
            let e_toggle = entity.clone();
            v_flex()
                .id(("doc-rich-math", idx))
                .w_full()
                .my(6.0)
                .px(14.0)
                .py(10.0)
                .gap(8.0)
                .rounded(8.0)
                .bg(if dark {
                    Color::rgb_u8(26, 32, 46)
                } else {
                    Color::rgb_u8(247, 249, 255)
                })
                .border_1()
                .border_color(border_col)
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text("LaTeX 数学公式")
                                .size(11.0)
                                .weight(600)
                                .color(theme.kit.accent),
                        )
                        .child(
                            h_flex()
                                .id(("math-src-toggle", idx))
                                .h(20.0)
                                .px(6.0)
                                .items_center()
                                .rounded(4.0)
                                .bg(theme.canvas_bg)
                                .border_1()
                                .border_color(theme.kit.border)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_toggle.update(app, |this, tcx| {
                                        if !this.doc_extras.math_source_blocks.remove(&bid) {
                                            this.doc_extras.math_source_blocks.insert(bid);
                                        }
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(if show_src { "公式预览" } else { "LaTeX 源码" })
                                        .size(11.0)
                                        .color(theme.kit.text_secondary),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .py(6.0)
                        .justify_center()
                        .child(
                            text(preview)
                                .size(17.0)
                                .weight(600)
                                .italic(true)
                                .color(theme.kit.text_primary),
                        ),
                )
                .when(show_src || is_active, |d| {
                    d.child(
                        div()
                            .w_full()
                            .px(10.0)
                            .py(6.0)
                            .rounded(5.0)
                            .bg(theme.sidebar_bg)
                            .child(
                                text(format!("$$ {} $$", block.text))
                                    .size(12.0)
                                    .color(theme.kit.text_secondary),
                            ),
                    )
                })
        }

        BlockKind::Mermaid => {
            let show_src = view.doc_extras.mermaid_source_blocks.contains(&bid);
            let e_toggle = entity.clone();
            let graph = Some(from_mermaid(&block.text, &FromMermaidOptions::default()));

            let mut card = v_flex()
                .id(("doc-rich-mermaid", idx))
                .w_full()
                .my(6.0)
                .p(12.0)
                .gap(8.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(border_col)
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(icons::whiteboard_color(14.0))
                                .child(
                                    text("Mermaid 图表 / 嵌入画板")
                                        .size(11.5)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                ),
                        )
                        .child(
                            h_flex()
                                .id(("mermaid-src-toggle", idx))
                                .h(22.0)
                                .px(8.0)
                                .items_center()
                                .rounded(4.0)
                                .bg(theme.canvas_bg)
                                .border_1()
                                .border_color(theme.kit.border)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_toggle.update(app, |this, tcx| {
                                        if !this.doc_extras.mermaid_source_blocks.remove(&bid) {
                                            this.doc_extras.mermaid_source_blocks.insert(bid);
                                        }
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(if show_src { "切换图形预览" } else { "查看源码" })
                                        .size(11.0)
                                        .color(theme.kit.accent),
                                ),
                        ),
                );

            if show_src {
                card = card.child(
                    div()
                        .w_full()
                        .p(10.0)
                        .rounded(6.0)
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .child(
                            text(block.text.clone())
                                .size(12.0)
                                .color(theme.kit.text_primary),
                        ),
                );
            } else {
                let mut flow_row = h_flex()
                    .w_full()
                    .p(12.0)
                    .gap(8.0)
                    .flex_wrap()
                    .items_center()
                    .justify_center()
                    .rounded(6.0)
                    .bg(theme.canvas_bg)
                    .border_1()
                    .border_color(theme.kit.border);
                if let Some(g) = graph.filter(|g| !g.nodes.is_empty()) {
                    for (ni, node) in g.nodes.iter().enumerate() {
                        if ni > 0 {
                            flow_row = flow_row.child(
                                text("→")
                                    .size(14.0)
                                    .weight(700)
                                    .color(theme.kit.accent),
                            );
                        }
                        flow_row = flow_row.child(
                            div()
                                .px(10.0)
                                .py(6.0)
                                .rounded(6.0)
                                .bg(theme.callout_bg)
                                .border_1()
                                .border_color(theme.callout_border)
                                .child(
                                    text(node.text.clone())
                                        .size(12.0)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                ),
                        );
                    }
                } else {
                    flow_row = flow_row.child(
                        text(format!("Mermaid 预览：{}", block.text.lines().next().unwrap_or("flowchart")))
                            .size(12.0)
                            .color(theme.kit.text_secondary),
                    );
                }
                card = card.child(flow_row);
            }
            card
        }

        BlockKind::Image => {
            let media = MediaCardData::parse(BlockKind::Image, &block.text);
            v_flex()
                .id(("doc-rich-image", idx))
                .w_full()
                .my(6.0)
                .p(10.0)
                .gap(8.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(border_col)
                .child(
                    v_flex()
                        .w_full()
                        .h(120.0)
                        .rounded(6.0)
                        .bg(if dark {
                            Color::rgb_u8(32, 42, 62)
                        } else {
                            Color::rgb_u8(232, 240, 255)
                        })
                        .items_center()
                        .justify_center()
                        .gap(6.0)
                        .child(icons::image_cover(28.0, theme.kit.accent))
                        .child(
                            text(media.title.clone())
                                .size(13.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(format!("{} · {}px", media.url, if media.meta_b.is_empty() { "680" } else { &media.meta_b }))
                                .size(11.0)
                                .color(theme.kit.text_muted),
                        ),
                )
                .when(!media.meta_a.is_empty(), |d| {
                    d.child(
                        h_flex().w_full().justify_center().child(
                            text(media.meta_a)
                                .size(11.5)
                                .color(theme.kit.text_secondary),
                        ),
                    )
                })
        }

        BlockKind::Audio => {
            let media = MediaCardData::parse(BlockKind::Audio, &block.text);
            let playing = view.doc_extras.playing_media_blocks.contains(&bid);
            let e_play = entity.clone();
            h_flex()
                .id(("doc-rich-audio", idx))
                .w_full()
                .my(6.0)
                .px(12.0)
                .py(10.0)
                .gap(10.0)
                .items_center()
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(border_col)
                .child(
                    h_flex()
                        .id(("audio-play-btn", idx))
                        .w(32.0)
                        .h(32.0)
                        .rounded(999.0)
                        .bg(theme.kit.accent)
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_play.update(app, |this, tcx| {
                                if !this.doc_extras.playing_media_blocks.remove(&bid) {
                                    this.doc_extras.playing_media_blocks.insert(bid);
                                }
                                tcx.notify();
                            });
                        })
                        .child(
                            text(if playing { "❚❚" } else { "▶" })
                                .size(12.0)
                                .color(Color::WHITE),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .gap(4.0)
                        .child(
                            h_flex()
                                .justify_between()
                                .child(
                                    text(media.title)
                                        .size(13.0)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    text(if media.meta_a.is_empty() {
                                        "03:20".to_string()
                                    } else {
                                        media.meta_a
                                    })
                                    .size(11.0)
                                    .color(theme.kit.text_muted),
                                ),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .h(6.0)
                                .rounded(3.0)
                                .bg(theme.kit.border)
                                .child(
                                    div()
                                        .w(if playing { 180.0 } else { 72.0 })
                                        .h_full()
                                        .rounded(3.0)
                                        .bg(theme.kit.accent),
                                ),
                        ),
                )
        }

        BlockKind::Video => {
            let media = MediaCardData::parse(BlockKind::Video, &block.text);
            let playing = view.doc_extras.playing_media_blocks.contains(&bid);
            let e_play = entity.clone();
            v_flex()
                .id(("doc-rich-video", idx))
                .w_full()
                .my(6.0)
                .rounded(8.0)
                .overflow_hidden()
                .border_1()
                .border_color(border_col)
                .child(
                    v_flex()
                        .w_full()
                        .h(136.0)
                        .bg(Color::rgb_u8(24, 28, 36))
                        .items_center()
                        .justify_center()
                        .gap(8.0)
                        .child(
                            h_flex()
                                .id(("video-play-btn", idx))
                                .w(40.0)
                                .h(40.0)
                                .rounded(999.0)
                                .bg(theme.kit.accent)
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_play.update(app, |this, tcx| {
                                        if !this.doc_extras.playing_media_blocks.remove(&bid) {
                                            this.doc_extras.playing_media_blocks.insert(bid);
                                        }
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(if playing { "❚❚" } else { "▶" })
                                        .size(14.0)
                                        .color(Color::WHITE),
                                ),
                        )
                        .child(
                            text(if playing {
                                format!("正在播放 · {}", media.title)
                            } else {
                                media.title.clone()
                            })
                            .size(12.5)
                            .weight(600)
                            .color(Color::WHITE),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .px(12.0)
                        .py(6.0)
                        .bg(theme.sidebar_bg)
                        .justify_between()
                        .child(
                            text(format!(
                                "视频 · {} · {}",
                                if media.meta_a.is_empty() { "02:18" } else { &media.meta_a },
                                if media.meta_b.is_empty() { "1080p" } else { &media.meta_b }
                            ))
                            .size(11.5)
                            .color(theme.kit.text_secondary),
                        )
                        .child(
                            text(media.url)
                                .size(11.0)
                                .color(theme.kit.text_muted),
                        ),
                )
        }

        BlockKind::FileAttachment => {
            let media = MediaCardData::parse(BlockKind::FileAttachment, &block.text);
            let e_dl = entity.clone();
            let fname = media.title.clone();
            h_flex()
                .id(("doc-rich-file", idx))
                .w_full()
                .my(6.0)
                .px(12.0)
                .py(10.0)
                .gap(10.0)
                .items_center()
                .justify_between()
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(border_col)
                .child(
                    h_flex()
                        .gap(10.0)
                        .items_center()
                        .child(icons::doc_color(24.0))
                        .child(
                            v_flex()
                                .gap(2.0)
                                .child(
                                    text(media.title)
                                        .size(13.0)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    text(format!(
                                        "{} · {} KB",
                                        if media.url.is_empty() {
                                            "application/octet-stream"
                                        } else {
                                            &media.url
                                        },
                                        if media.meta_a.is_empty() { "512" } else { &media.meta_a }
                                    ))
                                    .size(11.0)
                                    .color(theme.kit.text_muted),
                                ),
                        ),
                )
                .child(
                    Button::new(("file-dl-btn", idx), "下载")
                        .secondary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_dl.update(app, |this, tcx| {
                                this.push_toast(
                                    &format!("已准备下载附件：{fname}"),
                                    ToastKind::Info,
                                    tcx,
                                );
                                tcx.notify();
                            });
                        }),
                )
        }

        BlockKind::Poll => {
            let poll = PollData::parse(&block.text);
            let total = poll.total_votes().max(1);
            let e_add = entity.clone();
            let mut card = v_flex()
                .id(("doc-rich-poll", idx))
                .w_full()
                .my(6.0)
                .p(12.0)
                .gap(8.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(border_col)
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text(format!("投票 · {}", poll.question))
                                .size(13.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(format!("共 {} 票", poll.total_votes()))
                                .size(11.5)
                                .color(theme.kit.text_muted),
                        ),
                );

            for (oi, opt) in poll.options.iter().enumerate() {
                let pct = ((opt.votes as f32 / total as f32) * 100.0).round() as u32;
                let bar_w = ((opt.votes as f32 / total as f32) * 320.0).max(6.0);
                let e_vote = entity.clone();
                card = card.child(
                    v_flex()
                        .id(("poll-opt", idx * 32 + oi))
                        .w_full()
                        .p(8.0)
                        .gap(4.0)
                        .rounded(6.0)
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(move |_, _, app| {
                            e_vote.update(app, |this, tcx| {
                                if !this.doc_locked {
                                    this.poll_vote_option(bid, oi, tcx);
                                    tcx.notify();
                                }
                            });
                        })
                        .child(
                            h_flex()
                                .w_full()
                                .justify_between()
                                .child(
                                    text(opt.label.clone())
                                        .size(12.5)
                                        .weight(500)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    text(format!("{} 票 ({pct}%)", opt.votes))
                                        .size(11.5)
                                        .weight(600)
                                        .color(theme.kit.accent),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(6.0)
                                .rounded(3.0)
                                .bg(theme.sidebar_bg)
                                .child(div().w(bar_w).h_full().rounded(3.0).bg(theme.kit.accent)),
                        ),
                );
            }

            card.child(
                h_flex()
                    .id(("poll-add-opt", idx))
                    .h(24.0)
                    .px(8.0)
                    .items_center()
                    .rounded(5.0)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        e_add.update(app, |this, tcx| {
                            if !this.doc_locked {
                                this.poll_add_option(bid, "新增候选选项", tcx);
                                tcx.notify();
                            }
                        });
                    })
                    .child(text("+ 添加投票选项").size(11.5).color(theme.kit.accent)),
            )
        }

        BlockKind::Countdown => {
            let cd = CountdownData::parse(&block.text);
            let e_minus = entity.clone();
            let e_plus = entity.clone();
            h_flex()
                .id(("doc-rich-countdown", idx))
                .w_full()
                .my(6.0)
                .px(14.0)
                .py(12.0)
                .gap(14.0)
                .items_center()
                .justify_between()
                .rounded(8.0)
                .bg(theme.callout_bg)
                .border_1()
                .border_color(if is_active {
                    theme.kit.accent
                } else {
                    theme.callout_border
                })
                .child(
                    v_flex()
                        .gap(3.0)
                        .child(
                            text(cd.title)
                                .size(13.5)
                                .weight(700)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(format!("目标日期：{}", cd.target_date))
                                .size(11.5)
                                .color(theme.kit.text_secondary),
                        ),
                )
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .child(
                            h_flex()
                                .id(("cd-dec", idx))
                                .w(22.0)
                                .h(22.0)
                                .items_center()
                                .justify_center()
                                .rounded(4.0)
                                .bg(theme.canvas_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_minus.update(app, |this, tcx| {
                                        this.countdown_adjust_days(bid, -1, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(text("-").size(12.0).color(theme.kit.text_primary)),
                        )
                        .child(
                            v_flex()
                                .px(12.0)
                                .py(4.0)
                                .rounded(6.0)
                                .bg(theme.kit.accent)
                                .items_center()
                                .child(
                                    text(format!("{} 天", cd.days_remaining))
                                        .size(16.0)
                                        .weight(700)
                                        .color(Color::WHITE),
                                ),
                        )
                        .child(
                            h_flex()
                                .id(("cd-inc", idx))
                                .w(22.0)
                                .h(22.0)
                                .items_center()
                                .justify_center()
                                .rounded(4.0)
                                .bg(theme.canvas_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_plus.update(app, |this, tcx| {
                                        this.countdown_adjust_days(bid, 1, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(text("+").size(12.0).color(theme.kit.text_primary)),
                        ),
                )
        }

        BlockKind::Tabs => {
            let tabs = TabsData::parse(&block.text);
            let active_tab = view
                .doc_extras
                .active_tab_by_block
                .get(&bid)
                .copied()
                .unwrap_or(0)
                .min(tabs.tabs.len().saturating_sub(1));
            let e_add = entity.clone();

            let mut tab_bar = h_flex()
                .w_full()
                .gap(4.0)
                .pb(6.0)
                .items_center();
            for (ti, (title, _)) in tabs.tabs.iter().enumerate() {
                let is_cur = ti == active_tab;
                let e_tab = entity.clone();
                tab_bar = tab_bar.child(
                    h_flex()
                        .id(("doc-tab-btn", idx * 16 + ti))
                        .h(26.0)
                        .px(10.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(if is_cur {
                            theme.active_bg
                        } else {
                            theme.sidebar_bg
                        })
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_tab.update(app, |this, tcx| {
                                this.doc_extras.active_tab_by_block.insert(bid, ti);
                                tcx.notify();
                            });
                        })
                        .child(
                            text(title.clone())
                                .size(12.0)
                                .weight(if is_cur { 600 } else { 400 })
                                .color(if is_cur {
                                    theme.kit.accent
                                } else {
                                    theme.kit.text_secondary
                                }),
                        ),
                );
            }
            tab_bar = tab_bar.child(
                h_flex()
                    .id(("doc-tab-add", idx))
                    .w(24.0)
                    .h(24.0)
                    .items_center()
                    .justify_center()
                    .rounded(5.0)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        e_add.update(app, |this, tcx| {
                            this.tabs_add_tab(bid, tcx);
                            tcx.notify();
                        });
                    })
                    .child(icons::add(12.0, theme.kit.text_secondary)),
            );

            let active_body = tabs
                .tabs
                .get(active_tab)
                .map(|(_, b)| b.clone())
                .unwrap_or_default();

            v_flex()
                .id(("doc-rich-tabs", idx))
                .w_full()
                .my(6.0)
                .p(10.0)
                .gap(8.0)
                .rounded(8.0)
                .bg(theme.canvas_bg)
                .border_1()
                .border_color(border_col)
                .child(tab_bar)
                .child(
                    div()
                        .w_full()
                        .p(8.0)
                        .rounded(6.0)
                        .bg(theme.sidebar_bg)
                        .child(text(active_body).size(13.0).color(theme.kit.text_primary)),
                )
        }

        BlockKind::SyncedBlock => {
            let sb = SyncedBlockData::parse(&block.text);
            let sync_border = Color::rgb_u8(245, 74, 69);
            v_flex()
                .id(("doc-rich-synced", idx))
                .w_full()
                .my(6.0)
                .p(12.0)
                .gap(6.0)
                .rounded(8.0)
                .bg(if dark {
                    Color::rgba_u8(245, 74, 69, 0.10)
                } else {
                    Color::rgb_u8(255, 246, 246)
                })
                .border_width(1.5)
                .border_color(sync_border)
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(
                                    div()
                                        .px(6.0)
                                        .py(2.0)
                                        .rounded(4.0)
                                        .bg(sync_border)
                                        .child(
                                            text("同步块")
                                                .size(10.5)
                                                .weight(700)
                                                .color(Color::WHITE),
                                        ),
                                )
                                .child(
                                    text(format!("来源：{} ({})", sb.source_doc, sb.sync_id))
                                        .size(11.0)
                                        .color(theme.kit.text_secondary),
                                ),
                        )
                        .child(
                            text("实时双向同步")
                                .size(11.0)
                                .weight(500)
                                .color(sync_border),
                        ),
                )
                .child(text(sb.body).size(13.5).color(theme.kit.text_primary))
        }

        BlockKind::LinkPreview => {
            let lp = LinkPreviewData::parse(&block.text);
            h_flex()
                .id(("doc-rich-link", idx))
                .w_full()
                .my(6.0)
                .p(12.0)
                .gap(12.0)
                .items_center()
                .justify_between()
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(border_col)
                .child(
                    v_flex()
                        .flex_1()
                        .gap(4.0)
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(icons::link(13.0, theme.kit.accent))
                                .child(
                                    text(lp.title)
                                        .size(13.5)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                ),
                        )
                        .when(!lp.excerpt.is_empty(), |d| {
                            d.child(
                                text(lp.excerpt)
                                    .size(12.0)
                                    .color(theme.kit.text_secondary),
                            )
                        })
                        .child(
                            text(format!("{} · {}", lp.domain, lp.url))
                                .size(11.0)
                                .color(theme.kit.accent),
                        ),
                )
                .child(
                    div()
                        .px(8.0)
                        .py(4.0)
                        .rounded(5.0)
                        .bg(theme.active_bg)
                        .child(text("书签").size(11.0).weight(600).color(theme.kit.accent)),
                )
        }

        BlockKind::SubpageToc => {
            let heading_title = if block.text.trim().is_empty() {
                "文档大纲与子页面目录"
            } else {
                block.text.trim()
            };
            let headings: Vec<(u64, BlockKind, String)> = view
                .doc_blocks
                .iter()
                .filter(|b| b.kind.is_heading() && !b.text.trim().is_empty())
                .map(|b| (b.id, b.kind, b.text.clone()))
                .collect();
            let subpages: Vec<(u64, String, String)> = view
                .snapshot
                .docs
                .iter()
                .filter(|d| !d.trashed && d.id != view.active_doc_id && d.kind == "doc")
                .take(4)
                .map(|d| (d.id, d.title.clone(), d.updated_at.clone()))
                .collect();

            let mut box_el = v_flex()
                .id(("doc-rich-toc", idx))
                .w_full()
                .my(6.0)
                .p(12.0)
                .gap(6.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(border_col)
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .child(icons::outline(14.0, theme.kit.accent))
                        .child(
                            text(heading_title.to_string())
                                .size(12.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        ),
                );

            for (hi, (hid, hkind, htext)) in headings.into_iter().enumerate() {
                let indent = match hkind {
                    BlockKind::Heading1 => 4.0,
                    BlockKind::Heading2 => 16.0,
                    _ => 28.0,
                };
                let e_jmp = entity.clone();
                box_el = box_el.child(
                    div()
                        .id(("toc-heading", idx * 32 + hi))
                        .pl(indent)
                        .py(2.0)
                        .cursor_pointer()
                        .on_click(move |_, win, app| {
                            e_jmp.update(app, |this, tcx| {
                                this.focus_block(hid, Some(win));
                                tcx.notify();
                            });
                        })
                        .child(text(format!("• {htext}")).size(12.0).color(theme.kit.accent)),
                );
            }

            if !subpages.is_empty() {
                box_el = box_el
                    .child(div().w_full().h(1.0).my(4.0).bg(theme.kit.border))
                    .child(
                        text("关联子页面")
                            .size(11.0)
                            .weight(600)
                            .color(theme.kit.text_muted),
                    );
                for (si, (sub_id, sub_title, updated)) in subpages.into_iter().enumerate() {
                    let e_open = entity.clone();
                    box_el = box_el.child(
                        h_flex()
                            .id(("toc-subpage", idx * 16 + si))
                            .w_full()
                            .px(6.0)
                            .py(4.0)
                            .rounded(5.0)
                            .justify_between()
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.hover_bg))
                            .on_click(move |_, _, app| {
                                e_open.update(app, |this, tcx| {
                                    this.open_doc(sub_id, tcx);
                                    tcx.notify();
                                });
                            })
                            .child(
                                h_flex()
                                    .gap(6.0)
                                    .items_center()
                                    .child(icons::doc_color(13.0))
                                    .child(
                                        text(sub_title)
                                            .size(12.0)
                                            .color(theme.kit.text_primary),
                                    ),
                            )
                            .child(text(updated).size(11.0).color(theme.kit.text_muted)),
                    );
                }
            }
            box_el
        }

        BlockKind::OpenPencil => crate::views::openpencil_embed::render_openpencil_block(
            view, block, idx, is_active, dark, theme, entity,
        ),

        _ => div(),
    }
}

/// Render inline remote collaborator cursor badges + selection bar inside a block row.
pub fn render_block_remote_cursors(
    cursors: &[RemoteDocCursor],
    block_idx: usize,
    theme: OpenLarkTheme,
) -> Option<Div> {
    let matching: Vec<&RemoteDocCursor> = cursors
        .iter()
        .filter(|c| c.block_idx == block_idx)
        .collect();
    if matching.is_empty() {
        return None;
    }
    let mut strip = h_flex()
        .id(("doc-remote-cursors", block_idx))
        .w_full()
        .gap(6.0)
        .pb(2.0)
        .items_center();
    for cur in matching {
        let col = parse_hex_color(&cur.color_hex, theme.peer_1);
        let sel_label = cur
            .selection_end
            .map(|e| format!("选区 {}..{e}", cur.char_offset))
            .unwrap_or_else(|| format!("位置 {}", cur.char_offset));
        strip = strip.child(
            h_flex()
                .gap(4.0)
                .items_center()
                .child(div().w(2.0).h(14.0).rounded(1.0).bg(col))
                .child(
                    div()
                        .px(6.0)
                        .py(1.0)
                        .rounded(4.0)
                        .bg(col)
                        .child(
                            text(format!("{} · {sel_label}", cur.name))
                                .size(10.0)
                                .weight(600)
                                .color(Color::WHITE),
                        ),
                ),
        );
    }
    Some(strip)
}

/// Render pending Track Changes inline suggestion banner attached to a block.
pub fn render_block_inline_suggestions(
    view: &OpenLarkAppView,
    block_id: u64,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Option<Div> {
    let pending: Vec<&TrackedSuggestion> = view
        .doc_extras
        .suggestions
        .iter()
        .filter(|s| {
            s.doc_id == view.active_doc_id
                && s.block_id == block_id
                && s.status == SuggestionStatus::Pending
        })
        .collect();
    if pending.is_empty() {
        return None;
    }
    let mut col = v_flex().w_full().pt(4.0).gap(4.0);
    for sug in pending {
        let sid = sug.id;
        let e_acc = entity.clone();
        let e_rej = entity.clone();
        col = col.child(
            h_flex()
                .id(("doc-inline-sug", sid as usize))
                .w_full()
                .px(8.0)
                .py(5.0)
                .gap(8.0)
                .items_center()
                .justify_between()
                .rounded(5.0)
                .bg(Color::rgba_u8(0, 180, 42, 0.08))
                .border_1()
                .border_color(Color::rgba_u8(0, 180, 42, 0.35))
                .child(
                    h_flex()
                        .flex_1()
                        .gap(6.0)
                        .flex_wrap()
                        .items_center()
                        .child(
                            text(format!("建议 · {}", sug.author))
                                .size(11.0)
                                .weight(600)
                                .color(theme.kit.success),
                        )
                        .when(!sug.original_text.is_empty(), |d| {
                            d.child(
                                div()
                                    .px(4.0)
                                    .rounded(3.0)
                                    .bg(Color::rgba_u8(245, 74, 69, 0.14))
                                    .child(
                                        text(format!("- {}", sug.original_text))
                                            .size(11.0)
                                            .color(theme.kit.destructive),
                                    ),
                            )
                        })
                        .when(!sug.suggested_text.is_empty(), |d| {
                            d.child(
                                div()
                                    .px(4.0)
                                    .rounded(3.0)
                                    .bg(Color::rgba_u8(0, 180, 42, 0.14))
                                    .child(
                                        text(format!("+ {}", sug.suggested_text))
                                            .size(11.0)
                                            .color(theme.kit.success),
                                    ),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .gap(4.0)
                        .child(
                            h_flex()
                                .id(("sug-acc-inline", sid as usize))
                                .h(20.0)
                                .px(6.0)
                                .items_center()
                                .rounded(4.0)
                                .bg(theme.kit.success)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_acc.update(app, |this, tcx| {
                                        this.accept_doc_suggestion(sid, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(text("接受").size(10.5).weight(600).color(Color::WHITE)),
                        )
                        .child(
                            h_flex()
                                .id(("sug-rej-inline", sid as usize))
                                .h(20.0)
                                .px(6.0)
                                .items_center()
                                .rounded(4.0)
                                .bg(theme.sidebar_bg)
                                .border_1()
                                .border_color(theme.kit.border)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_rej.update(app, |this, tcx| {
                                        this.reject_doc_suggestion(sid, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text("拒绝")
                                        .size(10.5)
                                        .color(theme.kit.text_secondary),
                                ),
                        ),
                ),
        );
    }
    Some(col)
}

/// Secondary collaboration & governance strip below the main Doc format bar:
/// Follow Mode peers, Suggesting Mode toggle, Find & Replace, Version History, Backlinks,
/// Watermark, Export/Import (DOCX/MD/PDF), and Offline Drafts.
pub fn render_doc_extras_toolbar(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_find = entity.clone();
    let e_sug = entity.clone();
    let e_hist = entity.clone();
    let e_back = entity.clone();
    let e_wm = entity.clone();
    let e_draft = entity.clone();
    let e_draft_save = entity.clone();
    let e_exp_md = entity.clone();
    let e_exp_docx = entity.clone();
    let e_exp_pdf = entity.clone();
    let e_imp_md = entity.clone();

    let pending_sugs = view
        .doc_extras
        .suggestions
        .iter()
        .filter(|s| s.doc_id == view.active_doc_id && s.status == SuggestionStatus::Pending)
        .count();
    let draft_count = view.doc_extras.draft_store.len();
    let cursors = view.active_doc_remote_cursors();

    let mut bar = h_flex()
        .id("doc-extras-bar")
        .w_full()
        .px(14.0)
        .py(4.0)
        .gap(6.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .bg(theme.sidebar_bg);

    let mut left = h_flex().gap(5.0).items_center().flex_wrap();

    // Find & Replace toggle
    left = left.child(extras_pill_btn(
        "doc-btn-find",
        "查找替换",
        view.doc_extras.find_bar_open,
        theme,
        move |_, app| {
            e_find.update(app, |this, tcx| {
                this.doc_extras.find_bar_open = !this.doc_extras.find_bar_open;
                tcx.notify();
            });
        },
    ));

    // Track Changes / Suggesting mode
    let sug_label = if view.doc_extras.suggesting_mode {
        format!("建议模式中 ({pending_sugs})")
    } else if pending_sugs > 0 {
        format!("修订建议 ({pending_sugs})")
    } else {
        "建议模式".to_string()
    };
    left = left.child(extras_pill_btn_owned(
        "doc-btn-suggest",
        sug_label,
        view.doc_extras.suggesting_mode
            || view.doc_extras.active_panel == DocSidePanel::Suggestions,
        theme,
        move |_, app| {
            e_sug.update(app, |this, tcx| {
                this.toggle_doc_suggesting_mode();
                this.doc_extras.active_panel = if this.doc_extras.suggesting_mode {
                    DocSidePanel::Suggestions
                } else {
                    DocSidePanel::None
                };
                tcx.notify();
            });
        },
    ));

    // Version History + Diff + Restore
    left = left.child(extras_pill_btn(
        "doc-btn-history",
        "历史版本",
        view.doc_extras.active_panel == DocSidePanel::History,
        theme,
        move |_, app| {
            e_hist.update(app, |this, tcx| {
                this.doc_extras.active_panel =
                    if this.doc_extras.active_panel == DocSidePanel::History {
                        DocSidePanel::None
                    } else {
                        DocSidePanel::History
                    };
                tcx.notify();
            });
        },
    ));

    // Backlinks
    left = left.child(extras_pill_btn(
        "doc-btn-backlinks",
        "反向链接",
        view.doc_extras.active_panel == DocSidePanel::Backlinks,
        theme,
        move |_, app| {
            e_back.update(app, |this, tcx| {
                this.doc_extras.active_panel =
                    if this.doc_extras.active_panel == DocSidePanel::Backlinks {
                        DocSidePanel::None
                    } else {
                        DocSidePanel::Backlinks
                    };
                tcx.notify();
            });
        },
    ));

    // Anti-leak Watermark toggle
    left = left.child(extras_pill_btn(
        "doc-btn-watermark",
        if view.doc_extras.watermark_enabled {
            "水印已开启"
        } else {
            "防泄密水印"
        },
        view.doc_extras.watermark_enabled,
        theme,
        move |_, app| {
            e_wm.update(app, |this, tcx| {
                this.doc_extras.watermark_enabled = !this.doc_extras.watermark_enabled;
                tcx.notify();
            });
        },
    ));

    // Offline Draft Box
    left = left.child(extras_pill_btn_owned(
        "doc-btn-drafts",
        if draft_count > 0 {
            format!("离线草稿 ({draft_count})")
        } else {
            "离线草稿箱".to_string()
        },
        view.doc_extras.active_panel == DocSidePanel::Drafts,
        theme,
        move |_, app| {
            e_draft.update(app, |this, tcx| {
                this.doc_extras.active_panel =
                    if this.doc_extras.active_panel == DocSidePanel::Drafts {
                        DocSidePanel::None
                    } else {
                        DocSidePanel::Drafts
                    };
                tcx.notify();
            });
        },
    ));
    left = left.child(extras_pill_btn(
        "doc-btn-save-draft",
        "存草稿",
        false,
        theme,
        move |_, app| {
            e_draft_save.update(app, |this, tcx| {
                let _ = this.save_active_doc_offline_draft(tcx);
                tcx.notify();
            });
        },
    ));

    // Follow Mode collaborator pills
    for (ci, cur) in cursors.iter().take(3).enumerate() {
        let cid = cur.client_id;
        let following = view.doc_extras.following_peer_id == Some(cid);
        let col = parse_hex_color(&cur.color_hex, theme.peer_1);
        let e_follow = entity.clone();
        left = left.child(
            h_flex()
                .id(("doc-follow-peer", ci))
                .h(22.0)
                .px(7.0)
                .gap(4.0)
                .items_center()
                .rounded(999.0)
                .bg(if following { col } else { theme.canvas_bg })
                .border_1()
                .border_color(col)
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_follow.update(app, |this, tcx| {
                        this.toggle_follow_peer(cid);
                        tcx.notify();
                    });
                })
                .child(
                    text(if following {
                        format!("跟随中: {}", cur.name)
                    } else {
                        format!("跟随 {}", cur.name)
                    })
                    .size(11.0)
                    .weight(600)
                    .color(if following { Color::WHITE } else { col }),
                ),
        );
    }

    // Export / Import buttons (wired to openlark-ooxml)
    let right = h_flex()
        .gap(5.0)
        .items_center()
        .child(extras_pill_btn(
            "doc-exp-docx",
            "导出 DOCX",
            false,
            theme,
            move |_, app| {
                e_exp_docx.update(app, |this, tcx| {
                    let _ = this.export_active_doc_docx(tcx);
                    tcx.notify();
                });
            },
        ))
        .child(extras_pill_btn(
            "doc-exp-md",
            "导出 MD",
            false,
            theme,
            move |_, app| {
                e_exp_md.update(app, |this, tcx| {
                    this.export_active_doc_markdown(tcx);
                    tcx.notify();
                });
            },
        ))
        .child(extras_pill_btn(
            "doc-exp-pdf",
            "导出 PDF",
            false,
            theme,
            move |_, app| {
                e_exp_pdf.update(app, |this, tcx| {
                    this.export_active_doc_pdf_html(tcx);
                    tcx.notify();
                });
            },
        ))
        .child(extras_pill_btn(
            "doc-imp-md",
            "导入 MD",
            false,
            theme,
            move |_, app| {
                e_imp_md.update(app, |this, tcx| {
                    let sample = "# 导入文档示例\n\n> [!NOTE] 已通过 openlark-ooxml 解析导入\n\n- 支持标题、列表、公式与表格";
                    this.import_markdown_into_active_doc(sample, tcx);
                    tcx.notify();
                });
            },
        ));

    bar = bar.child(left).child(right);
    bar
}

/// In-Document Find & Replace Bar rendered below the toolbar when open.
pub fn render_doc_find_replace_bar(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let matches = view.compute_doc_find_matches();
    let total = matches.len();
    let cur = if total == 0 {
        0
    } else {
        view.doc_extras.find_active_match.min(total - 1) + 1
    };

    let e_prev = entity.clone();
    let e_next = entity.clone();
    let e_rep = entity.clone();
    let e_rep_all = entity.clone();
    let e_case = entity.clone();
    let e_close = entity;

    h_flex()
        .id("doc-find-replace-bar")
        .w_full()
        .px(14.0)
        .py(6.0)
        .gap(8.0)
        .items_center()
        .justify_between()
        .bg(theme.callout_bg)
        .border_1()
        .border_color(theme.callout_border)
        .child(
            h_flex()
                .gap(8.0)
                .items_center()
                .child(icons::search(13.0, theme.kit.accent))
                .child(
                    div()
                        .px(8.0)
                        .py(3.0)
                        .rounded(4.0)
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .child(
                            text(if view.doc_extras.find_query.is_empty() {
                                "查找内容（点击或设置查询）".to_string()
                            } else {
                                format!("查找: {}", view.doc_extras.find_query)
                            })
                            .size(12.0)
                            .color(theme.kit.text_primary),
                        ),
                )
                .child(
                    div()
                        .px(8.0)
                        .py(3.0)
                        .rounded(4.0)
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .child(
                            text(if view.doc_extras.replace_text.is_empty() {
                                "替换为...".to_string()
                            } else {
                                format!("替换: {}", view.doc_extras.replace_text)
                            })
                            .size(12.0)
                            .color(theme.kit.text_secondary),
                        ),
                )
                .child(
                    text(format!("{cur} / {total}"))
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.accent),
                ),
        )
        .child(
            h_flex()
                .gap(5.0)
                .items_center()
                .child(extras_pill_btn(
                    "doc-find-case",
                    "区分大小写",
                    view.doc_extras.find_case_sensitive,
                    theme,
                    move |_, app| {
                        e_case.update(app, |this, tcx| {
                            this.doc_extras.find_case_sensitive =
                                !this.doc_extras.find_case_sensitive;
                            tcx.notify();
                        });
                    },
                ))
                .child(extras_pill_btn(
                    "doc-find-prev",
                    "上一个",
                    false,
                    theme,
                    move |_, app| {
                        e_prev.update(app, |this, tcx| {
                            this.find_prev_doc_match();
                            tcx.notify();
                        });
                    },
                ))
                .child(extras_pill_btn(
                    "doc-find-next",
                    "下一个",
                    false,
                    theme,
                    move |_, app| {
                        e_next.update(app, |this, tcx| {
                            this.find_next_doc_match();
                            tcx.notify();
                        });
                    },
                ))
                .child(extras_pill_btn(
                    "doc-replace-one",
                    "替换",
                    false,
                    theme,
                    move |_, app| {
                        e_rep.update(app, |this, tcx| {
                            this.replace_current_doc_match(tcx);
                            tcx.notify();
                        });
                    },
                ))
                .child(extras_pill_btn(
                    "doc-replace-all",
                    "全部替换",
                    false,
                    theme,
                    move |_, app| {
                        e_rep_all.update(app, |this, tcx| {
                            this.replace_all_doc_matches(tcx);
                            tcx.notify();
                        });
                    },
                ))
                .child(icons::icon_button(
                    "doc-find-close",
                    icons::close(13.0, theme.kit.text_muted),
                    22.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_close.update(app, |this, tcx| {
                            this.doc_extras.find_bar_open = false;
                            tcx.notify();
                        });
                    },
                )),
        )
}

/// Emoji reactions pill bar placed under the document author line.
pub fn render_doc_reactions_bar(
    view: &OpenLarkAppView,
    compact: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let pills = view
        .doc_extras
        .doc_reactions
        .get(&view.active_doc_id)
        .cloned()
        .unwrap_or_default();
    let quick_emojis = ["👍", "🎉", "🚀", "❤️", "👀", "🔥"];

    let mut row = h_flex()
        .id("doc-reactions-bar")
        .w_full()
        .pl(if compact { 0.0 } else { 44.0 })
        .pb(10.0)
        .gap(6.0)
        .flex_wrap()
        .items_center();

    for (i, pill) in pills.iter().enumerate() {
        let emo = pill.emoji.clone();
        let active = pill.reacted_by_me;
        let e_tog = entity.clone();
        row = row.child(
            h_flex()
                .id(("doc-react-pill", i))
                .h(24.0)
                .px(8.0)
                .gap(4.0)
                .items_center()
                .rounded(999.0)
                .bg(if active {
                    theme.active_bg
                } else {
                    theme.sidebar_bg
                })
                .border_1()
                .border_color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.border
                })
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_tog.update(app, |this, tcx| {
                        this.toggle_doc_reaction(&emo);
                        tcx.notify();
                    });
                })
                .child(text(format!("{} {}", pill.emoji, pill.count)).size(11.5).color(
                    if active {
                        theme.kit.accent
                    } else {
                        theme.kit.text_primary
                    },
                )),
        );
    }

    for (qi, &emo) in quick_emojis.iter().enumerate() {
        if pills.iter().any(|p| p.emoji == emo) {
            continue;
        }
        let e_add = entity.clone();
        row = row.child(
            h_flex()
                .id(("doc-react-add", qi))
                .h(22.0)
                .px(6.0)
                .items_center()
                .rounded(999.0)
                .bg(theme.canvas_bg)
                .border_1()
                .border_color(theme.kit.border)
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    e_add.update(app, |this, tcx| {
                        this.toggle_doc_reaction(emo);
                        tcx.notify();
                    });
                })
                .child(text(format!("+{emo}")).size(11.0).color(theme.kit.text_muted)),
        );
    }

    row
}

/// Anti-Leak Tiled Watermark overlay rendered cleanly across the document canvas.
pub fn render_doc_watermark_overlay(view: &OpenLarkAppView, dark: bool) -> Div {
    let stamp = view
        .doc_extras
        .watermark_custom_text
        .clone()
        .unwrap_or_else(|| {
            format!(
                "{} · {} · 内部机密 严禁外泄",
                view.snapshot.user.name, view.snapshot.user.email
            )
        });
    let wm_color = if dark {
        Color::rgba_u8(255, 255, 255, 0.08)
    } else {
        Color::rgba_u8(20, 86, 240, 0.08)
    };

    let mut grid = v_flex()
        .id("doc-watermark-overlay")
        .w_full()
        .px(24.0)
        .py(8.0)
        .gap(18.0);
    for r in 0..3 {
        let mut line = h_flex()
            .w_full()
            .justify_between()
            .pl(if r % 2 == 1 { 48.0 } else { 0.0 });
        for _ in 0..3 {
            line = line.child(text(stamp.clone()).size(11.5).weight(600).color(wm_color));
        }
        grid = grid.child(line);
    }
    grid
}

/// Right-hand drawer for Version History + Diff + Restore, Track Changes, Backlinks, and Offline Drafts.
pub fn render_doc_extra_side_panel(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Option<Div> {
    let panel_kind = view.doc_extras.active_panel;
    if panel_kind == DocSidePanel::None {
        return None;
    }
    let e_close = entity.clone();

    let title = match panel_kind {
        DocSidePanel::History => "历史版本与 Diff 对比",
        DocSidePanel::Suggestions => "修订建议 (Track Changes)",
        DocSidePanel::Backlinks => "反向链接图谱",
        DocSidePanel::Drafts => "本地离线草稿箱",
        DocSidePanel::None => "",
    };

    let mut root = v_flex()
        .id("doc-extra-side-panel")
        .w(320.0)
        .h_full()
        .p(12.0)
        .gap(10.0)
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(title)
                        .size(13.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(icons::icon_button(
                    "doc-extra-panel-close",
                    icons::close(13.0, theme.kit.text_muted),
                    22.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_close.update(app, |this, tcx| {
                            this.doc_extras.active_panel = DocSidePanel::None;
                            tcx.notify();
                        });
                    },
                )),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    match panel_kind {
        DocSidePanel::History => {
            let e_snap = entity.clone();
            let e_mode = entity.clone();
            let versions: Vec<&DocSnapshotVersion> = view
                .doc_extras
                .versions
                .iter()
                .filter(|v| v.doc_id == view.active_doc_id || view.doc_extras.versions.len() <= 3)
                .collect();
            let selected_id = view
                .doc_extras
                .selected_version_id
                .or_else(|| versions.last().map(|v| v.version_id));

            root = root.child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(extras_pill_btn(
                        "doc-hist-save-snap",
                        "+ 保存当前快照",
                        false,
                        theme,
                        move |_, app| {
                            e_snap.update(app, |this, tcx| {
                                let n = this.doc_extras.versions.len() + 1;
                                this.capture_doc_version_snapshot(format!("v{n} · 手动快照"));
                                this.push_toast("已创建版本快照", ToastKind::Success, tcx);
                                tcx.notify();
                            });
                        },
                    ))
                    .child(extras_pill_btn(
                        "doc-hist-diff-mode",
                        if view.doc_extras.diff_side_by_side {
                            "并排 Diff"
                        } else {
                            "统一 Diff"
                        },
                        view.doc_extras.diff_side_by_side,
                        theme,
                        move |_, app| {
                            e_mode.update(app, |this, tcx| {
                                this.doc_extras.diff_side_by_side =
                                    !this.doc_extras.diff_side_by_side;
                                tcx.notify();
                            });
                        },
                    )),
            );

            for (vi, ver) in versions.iter().enumerate() {
                let vid = ver.version_id;
                let is_sel = selected_id == Some(vid);
                let e_sel = entity.clone();
                let e_restore = entity.clone();
                root = root.child(
                    v_flex()
                        .id(("doc-ver-item", vi))
                        .w_full()
                        .p(8.0)
                        .gap(4.0)
                        .rounded(6.0)
                        .bg(if is_sel {
                            theme.active_bg
                        } else {
                            theme.sidebar_bg
                        })
                        .border_1()
                        .border_color(if is_sel {
                            theme.kit.accent
                        } else {
                            theme.kit.border
                        })
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_sel.update(app, |this, tcx| {
                                this.doc_extras.selected_version_id = Some(vid);
                                tcx.notify();
                            });
                        })
                        .child(
                            h_flex()
                                .w_full()
                                .justify_between()
                                .items_center()
                                .child(
                                    text(ver.label.clone())
                                        .size(12.0)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    h_flex()
                                        .id(("doc-ver-restore", vi))
                                        .h(20.0)
                                        .px(6.0)
                                        .items_center()
                                        .rounded(4.0)
                                        .bg(theme.kit.accent)
                                        .cursor_pointer()
                                        .on_click(move |_, _, app| {
                                            e_restore.update(app, |this, tcx| {
                                                this.restore_doc_version(vid, tcx);
                                                tcx.notify();
                                            });
                                        })
                                        .child(
                                            text("恢复")
                                                .size(10.5)
                                                .weight(600)
                                                .color(Color::WHITE),
                                        ),
                                ),
                        )
                        .child(
                            text(format!("{} · {}", ver.author, ver.timestamp))
                                .size(11.0)
                                .color(theme.kit.text_muted),
                        ),
                );
            }

            // Block-level Diff view against selected snapshot
            if let Some(sel_ver) = selected_id
                .and_then(|sid| view.doc_extras.versions.iter().find(|v| v.version_id == sid))
            {
                let cur_md = serialize_blocks_to_markdown(&view.doc_blocks);
                let diffs = compute_block_diff(&sel_ver.markdown, &cur_md);
                let mut diff_box = v_flex()
                    .id("doc-version-diff-box")
                    .w_full()
                    .p(8.0)
                    .gap(4.0)
                    .rounded(6.0)
                    .bg(theme.sidebar_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .child(
                        text(format!("块级差异对比 ({} 项)", diffs.len()))
                            .size(11.5)
                            .weight(600)
                            .color(theme.kit.text_secondary),
                    );
                for d in diffs.into_iter().take(8) {
                    let (bg, fg, prefix, line_txt) = match d.kind {
                        DiffLineKind::Added => (
                            Color::rgba_u8(0, 180, 42, 0.12),
                            theme.kit.success,
                            "+ ",
                            d.new_text,
                        ),
                        DiffLineKind::Removed => (
                            Color::rgba_u8(245, 74, 69, 0.12),
                            theme.kit.destructive,
                            "- ",
                            d.old_text,
                        ),
                        DiffLineKind::Modified => (
                            Color::rgba_u8(255, 136, 0, 0.12),
                            theme.peer_3,
                            "~ ",
                            format!("{} => {}", d.old_text, d.new_text),
                        ),
                        DiffLineKind::Unchanged => (
                            theme.canvas_bg,
                            theme.kit.text_muted,
                            "  ",
                            d.new_text,
                        ),
                    };
                    let clipped: String = line_txt.chars().take(48).collect();
                    diff_box = diff_box.child(
                        div().w_full().px(6.0).py(3.0).rounded(4.0).bg(bg).child(
                            text(format!("{prefix}{clipped}")).size(11.0).color(fg),
                        ),
                    );
                }
                root = root.child(diff_box);
            }
        }

        DocSidePanel::Suggestions => {
            let e_add_demo = entity.clone();
            root = root.child(extras_pill_btn(
                "doc-sug-new",
                "+ 对当前块提出修改建议",
                false,
                theme,
                move |_, app| {
                    e_add_demo.update(app, |this, tcx| {
                        let target = this
                            .active_block_id
                            .or_else(|| this.doc_blocks.first().map(|b| b.id))
                            .unwrap_or(1);
                        let orig = this
                            .doc_blocks
                            .iter()
                            .find(|b| b.id == target)
                            .map(|b| b.text.clone())
                            .unwrap_or_default();
                        this.record_doc_suggestion(
                            target,
                            SuggestionKind::Replace,
                            orig.clone(),
                            format!("{orig}（已校对优化）"),
                            this.snapshot.user.name.clone(),
                        );
                        tcx.notify();
                    });
                },
            ));
            for (si, s) in view.doc_extras.suggestions.iter().enumerate() {
                let sid = s.id;
                let e_acc = entity.clone();
                let e_rej = entity.clone();
                let status_label = match s.status {
                    SuggestionStatus::Pending => "待处理",
                    SuggestionStatus::Accepted => "已接受",
                    SuggestionStatus::Rejected => "已拒绝",
                };
                root = root.child(
                    v_flex()
                        .id(("doc-sug-card", si))
                        .w_full()
                        .p(8.0)
                        .gap(4.0)
                        .rounded(6.0)
                        .bg(theme.sidebar_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .child(
                            h_flex()
                                .w_full()
                                .justify_between()
                                .child(
                                    text(format!("{} · {}", s.author, s.timestamp))
                                        .size(11.0)
                                        .weight(600)
                                        .color(theme.kit.accent),
                                )
                                .child(
                                    text(status_label)
                                        .size(10.5)
                                        .color(theme.kit.text_muted),
                                ),
                        )
                        .when(!s.original_text.is_empty(), |d| {
                            d.child(
                                text(format!("- {}", s.original_text))
                                    .size(11.5)
                                    .color(theme.kit.destructive),
                            )
                        })
                        .when(!s.suggested_text.is_empty(), |d| {
                            d.child(
                                text(format!("+ {}", s.suggested_text))
                                    .size(11.5)
                                    .color(theme.kit.success),
                            )
                        })
                        .when(s.status == SuggestionStatus::Pending, |d| {
                            d.child(
                                h_flex()
                                    .gap(6.0)
                                    .pt(4.0)
                                    .child(
                                        Button::new(("doc-sug-acc", si), "接受")
                                            .primary()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_acc.update(app, |this, tcx| {
                                                    this.accept_doc_suggestion(sid, tcx);
                                                    tcx.notify();
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new(("doc-sug-rej", si), "拒绝")
                                            .secondary()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_rej.update(app, |this, tcx| {
                                                    this.reject_doc_suggestion(sid, tcx);
                                                    tcx.notify();
                                                });
                                            }),
                                    ),
                            )
                        }),
                );
            }
        }

        DocSidePanel::Backlinks => {
            let links = view.compute_doc_backlinks();
            root = root.child(
                text(format!("共发现 {} 处双向引用", links.len()))
                    .size(11.5)
                    .color(theme.kit.text_muted),
            );
            for (bi, bl) in links.into_iter().enumerate() {
                let target_id = bl.source_id;
                let target_kind = bl.source_kind.clone();
                let e_jump = entity.clone();
                root = root.child(
                    v_flex()
                        .id(("doc-backlink-item", bi))
                        .w_full()
                        .p(8.0)
                        .gap(4.0)
                        .rounded(6.0)
                        .bg(theme.sidebar_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(move |_, _, app| {
                            e_jump.update(app, |this, tcx| {
                                match target_kind.as_str() {
                                    "base" => this.switch_module(NavModule::Base),
                                    "slides" => this.switch_module(NavModule::Slides),
                                    _ => this.open_doc(target_id, tcx),
                                }
                                tcx.notify();
                            });
                        })
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(icons::file_kind(&bl.source_kind, 13.0))
                                .child(
                                    text(bl.source_title)
                                        .size(12.0)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                ),
                        )
                        .child(text(bl.excerpt).size(11.0).color(theme.kit.text_secondary)),
                );
            }
        }

        DocSidePanel::Drafts => {
            let drafts = view.doc_extras.draft_store.list_drafts();
            if drafts.is_empty() {
                root = root.child(
                    text("暂无未同步离线草稿，点击上方“存草稿”可立即持久化至本地磁盘。")
                        .size(12.0)
                        .color(theme.kit.text_muted),
                );
            } else {
                for (di, draft) in drafts.into_iter().enumerate() {
                    let did = draft.doc_id;
                    let e_res = entity.clone();
                    let e_del = entity.clone();
                    root = root.child(
                        v_flex()
                            .id(("doc-draft-item", di))
                            .w_full()
                            .p(8.0)
                            .gap(6.0)
                            .rounded(6.0)
                            .bg(theme.sidebar_bg)
                            .border_1()
                            .border_color(theme.kit.border)
                            .child(
                                text(format!("{} (#{did})", draft.title))
                                    .size(12.5)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            )
                            .child(
                                text(format!("{} · {} 字符", draft.saved_at, draft.markdown.len()))
                                    .size(11.0)
                                    .color(theme.kit.text_muted),
                            )
                            .child(
                                h_flex()
                                    .gap(6.0)
                                    .child(
                                        Button::new(("draft-restore", di), "恢复草稿")
                                            .primary()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_res.update(app, |this, tcx| {
                                                    this.restore_offline_draft(did, tcx);
                                                    tcx.notify();
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new(("draft-discard", di), "丢弃")
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_del.update(app, |this, tcx| {
                                                    this.discard_offline_draft(did, tcx);
                                                    tcx.notify();
                                                });
                                            }),
                                    ),
                            ),
                    );
                }
            }
        }

        DocSidePanel::None => {}
    }

    Some(root)
}

fn extras_pill_btn(
    id: impl Into<ElementId>,
    label: &'static str,
    active: bool,
    theme: OpenLarkTheme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    extras_pill_btn_owned(id, label.to_string(), active, theme, on_click)
}

fn extras_pill_btn_owned(
    id: impl Into<ElementId>,
    label: String,
    active: bool,
    theme: OpenLarkTheme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .h(22.0)
        .px(7.0)
        .items_center()
        .rounded(4.0)
        .bg(if active {
            theme.active_bg
        } else {
            theme.canvas_bg
        })
        .border_1()
        .border_color(if active {
            theme.kit.accent
        } else {
            theme.kit.border
        })
        .cursor_pointer()
        .hover(move |s| s.bg(if active { theme.active_bg } else { theme.hover_bg }))
        .on_click(move |_, win, app| on_click(win, app))
        .child(
            text(label)
                .size(11.0)
                .weight(if active { 600 } else { 500 })
                .color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.text_secondary
                }),
        )
}
