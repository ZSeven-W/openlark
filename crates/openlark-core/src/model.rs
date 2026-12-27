use serde::{Deserialize, Serialize};

/// Top-level OpenLark navigation modules matching `apps/web` (`sidebar.tsx` + `app.tsx`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum NavModule {
    #[default]
    Home,
    Drive,
    Wiki,
    Ai,
    Recent,
    Favorites,
    Org,
    Trash,
    Doc,
    Sheet,
    Base,
    Slides,
    Whiteboard,
    Design,
}

impl NavModule {
    pub const SIDEBAR_PRIMARY: [NavModule; 9] = [
        NavModule::Home,
        NavModule::Drive,
        NavModule::Wiki,
        NavModule::Design,
        NavModule::Ai,
        NavModule::Recent,
        NavModule::Favorites,
        NavModule::Org,
        NavModule::Trash,
    ];

    pub const MOBILE_TABS: [NavModule; 4] = [
        NavModule::Home,
        NavModule::Drive,
        NavModule::Wiki,
        NavModule::Ai,
    ];

    pub const MOBILE_DRAWER_SECONDARY: [NavModule; 5] = [
        NavModule::Recent,
        NavModule::Favorites,
        NavModule::Org,
        NavModule::Trash,
        NavModule::Design,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "主页",
            Self::Drive => "云盘",
            Self::Wiki => "知识库",
            Self::Ai => "知识库 AI 问答",
            Self::Recent => "最近访问",
            Self::Favorites => "收藏",
            Self::Org => "组织架构",
            Self::Trash => "回收站",
            Self::Doc => "云文档",
            Self::Sheet => "电子表格",
            Self::Base => "多维表格",
            Self::Slides => "幻灯片",
            Self::Whiteboard => "画板",
            Self::Design => "设计稿",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Ai => "AI 问答",
            other => other.label(),
        }
    }

    pub fn short_glyph(self) -> &'static str {
        match self {
            Self::Home => "🏠",
            Self::Drive => "📁",
            Self::Wiki => "📖",
            Self::Ai => "✨",
            Self::Recent => "🕒",
            Self::Favorites => "☆",
            Self::Org => "🏢",
            Self::Trash => "×",
            Self::Doc => "📄",
            Self::Sheet => "📊",
            Self::Base => "📋",
            Self::Slides => "📑",
            Self::Whiteboard => "🧩",
            Self::Design => "✏",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Drive => "drive",
            Self::Wiki => "wiki",
            Self::Ai => "ai",
            Self::Recent => "recent",
            Self::Favorites => "favorites",
            Self::Org => "org",
            Self::Trash => "trash",
            Self::Doc => "doc",
            Self::Sheet => "sheet",
            Self::Base => "base",
            Self::Slides => "slides",
            Self::Whiteboard => "whiteboard",
            Self::Design => "design",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "home" => Some(Self::Home),
            "drive" => Some(Self::Drive),
            "wiki" => Some(Self::Wiki),
            "ai" | "assistant" => Some(Self::Ai),
            "recent" => Some(Self::Recent),
            "favorites" | "fav" => Some(Self::Favorites),
            "org" => Some(Self::Org),
            "trash" => Some(Self::Trash),
            "doc" | "docs" => Some(Self::Doc),
            "sheet" | "sheets" => Some(Self::Sheet),
            "base" | "bitable" => Some(Self::Base),
            "slides" | "ppt" => Some(Self::Slides),
            "whiteboard" | "board" => Some(Self::Whiteboard),
            "design" | "openpencil" | "op" => Some(Self::Design),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: u64,
    pub email: String,
    pub name: String,
    pub title: String,
    pub department: String,
    pub initials: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: u64,
    pub name: String,
    pub owner_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Collaborator {
    pub name: String,
    pub email: String,
    pub initials: String,
    pub role: String,
    pub color_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WikiSpace {
    pub id: u64,
    pub name: String,
    pub description: String,
    pub doc_count: u32,
    pub member_count: u32,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgMember {
    pub id: u64,
    pub name: String,
    pub email: String,
    pub department: String,
    pub title: String,
    pub role: String,
    pub mfa_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeResponse {
    pub user: User,
    pub workspaces: Vec<Workspace>,
    #[serde(default)]
    pub token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthCredentials {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelKind {
    Group,
    Direct,
    Bot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: u64,
    pub name: String,
    pub topic: String,
    pub kind: ChannelKind,
    pub unread: u32,
    pub member_count: u32,
    pub last_message_preview: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: u64,
    pub channel_id: u64,
    pub sender_id: u64,
    pub sender_name: String,
    pub sender_initials: String,
    pub content: String,
    pub created_at: String,
    #[serde(default)]
    pub linked_doc_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationItem {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub read: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocMeta {
    pub id: u64,
    pub workspace_id: u64,
    pub parent_id: Option<u64>,
    pub title: String,
    pub icon: String,
    pub kind: String,
    pub creator_name: String,
    pub location: String,
    pub starred: bool,
    pub pinned: bool,
    pub trashed: bool,
    #[serde(default)]
    pub deleted_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocComment {
    pub id: u64,
    pub author_name: String,
    pub body: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocContent {
    pub doc_id: u64,
    pub markdown: String,
    #[serde(default)]
    pub callout: Option<String>,
    pub revision: u64,
    pub comments: Vec<DocComment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetCell {
    pub a1: String,
    pub row: usize,
    pub col: usize,
    pub raw: String,
    pub computed: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Worksheet {
    pub id: u64,
    pub title: String,
    pub rows: usize,
    pub cols: usize,
    pub cells: Vec<SheetCell>,
}

impl Worksheet {
    pub fn get_cell(&self, row: usize, col: usize) -> Option<&SheetCell> {
        self.cells.iter().find(|c| c.row == row && c.col == col)
    }

    pub fn get_cell_by_a1(&self, a1: &str) -> Option<&SheetCell> {
        let target = a1.trim().to_ascii_uppercase();
        self.cells.iter().find(|c| c.a1 == target)
    }

    pub fn set_cell_raw(&mut self, row: usize, col: usize, raw: impl Into<String>) {
        let raw_str = raw.into();
        let a1 = format!("{}{}", col_index_to_letters(col), row + 1);
        if let Some(cell) = self.cells.iter_mut().find(|c| c.row == row && c.col == col) {
            cell.raw = raw_str;
        } else {
            self.cells.push(SheetCell {
                a1,
                row,
                col,
                raw: raw_str,
                computed: String::new(),
            });
        }
    }
}

pub fn col_index_to_letters(mut col: usize) -> String {
    let mut chars = Vec::new();
    loop {
        let rem = col % 26;
        chars.push((b'A' + rem as u8) as char);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    chars.into_iter().rev().collect()
}

pub fn parse_a1(a1: &str) -> Option<(usize, usize)> {
    let s = a1.trim().to_ascii_uppercase();
    let split_idx = s.find(|c: char| c.is_ascii_digit())?;
    let (col_part, row_part) = s.split_at(split_idx);
    if col_part.is_empty() || !col_part.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    let row_num: usize = row_part.parse().ok()?;
    if row_num == 0 {
        return None;
    }
    let mut col_idx = 0usize;
    for ch in col_part.chars() {
        col_idx = col_idx * 26 + ((ch as u8 - b'A') as usize + 1);
    }
    Some((row_num - 1, col_idx - 1))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetWorkbook {
    pub doc_id: u64,
    pub title: String,
    pub revision: u64,
    pub sheets: Vec<Worksheet>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BaseStatus {
    #[serde(rename = "待办")]
    Todo,
    #[serde(rename = "进行中")]
    InProgress,
    #[serde(rename = "评审中")]
    Review,
    #[serde(rename = "已完成")]
    Done,
}

impl BaseStatus {
    pub const ALL: [BaseStatus; 4] = [
        BaseStatus::Todo,
        BaseStatus::InProgress,
        BaseStatus::Review,
        BaseStatus::Done,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Todo => "待办",
            Self::InProgress => "进行中",
            Self::Review => "评审中",
            Self::Done => "已完成",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Todo => Self::InProgress,
            Self::InProgress => Self::Review,
            Self::Review => Self::Done,
            Self::Done => Self::Todo,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseRecord {
    pub id: u64,
    pub title: String,
    pub owner: String,
    pub status: BaseStatus,
    pub priority: String,
    pub estimate_days: u8,
    pub progress: u8,
    pub due_date: String,
    pub done: bool,
    pub module_tag: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseTable {
    pub doc_id: u64,
    pub name: String,
    pub revision: u64,
    pub records: Vec<BaseRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideElement {
    pub id: u64,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub accent_hex: String,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(default)]
    pub w: i32,
    #[serde(default)]
    pub h: i32,
    #[serde(default)]
    pub rows: Vec<Vec<String>>,
    #[serde(default)]
    pub bars: Vec<(String, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlidePage {
    pub id: u64,
    pub title: String,
    pub subtitle: String,
    pub bullets: Vec<String>,
    pub accent_hex: String,
    pub notes: String,
    #[serde(default)]
    pub elements: Vec<SlideElement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideDeck {
    pub doc_id: u64,
    pub title: String,
    pub revision: u64,
    pub pages: Vec<SlidePage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardNode {
    pub id: String,
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color_hex: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardEdge {
    pub from: String,
    pub to: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhiteboardDoc {
    pub doc_id: u64,
    pub title: String,
    pub revision: u64,
    pub nodes: Vec<BoardNode>,
    pub edges: Vec<BoardEdge>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiCitation {
    pub source_type: String,
    pub source_id: u64,
    pub title: String,
    pub snippet: String,
    #[serde(default)]
    pub score: Option<f32>,
    #[serde(default)]
    pub memory_id: Option<String>,
    #[serde(default)]
    pub explain: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiTurn {
    pub id: u64,
    pub role: String,
    pub content: String,
    pub citations: Vec<AiCitation>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceAskRequest {
    pub question: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceAskResponse {
    pub answer: String,
    pub citations: Vec<AiCitation>,
    pub engine: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSnapshot {
    /// Versioned, account-scoped project data. Local vault handles, drafts,
    /// authentication material and provider credentials never belong here.
    #[serde(default)]
    pub projects: std::collections::BTreeMap<String, serde_json::Value>,
    /// Last successful open, in Unix milliseconds. Older archives have no history.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub visits: std::collections::BTreeMap<u64,u64>,
    pub user: User,
    pub workspaces: Vec<Workspace>,
    pub collaborators: Vec<Collaborator>,
    pub wiki_spaces: Vec<WikiSpace>,
    pub org_members: Vec<OrgMember>,
    pub channels: Vec<Channel>,
    pub messages: Vec<ChatMessage>,
    pub notifications: Vec<NotificationItem>,
    pub docs: Vec<DocMeta>,
    pub doc_contents: Vec<DocContent>,
    pub sheets: Vec<SheetWorkbook>,
    pub bases: Vec<BaseTable>,
    pub slides: Vec<SlideDeck>,
    pub boards: Vec<WhiteboardDoc>,
    pub ai_turns: Vec<AiTurn>,
    #[serde(default)]
    pub attachments: Vec<AttachmentMeta>,
    #[serde(default)]
    pub noema: crate::noema::NoemaMemoryState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateDocRequest {
    pub title: String,
    pub kind: String,
    pub parent_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageRequest {
    pub content: String,
    #[serde(default)]
    pub linked_doc_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetCellPatch {
    pub a1: String,
    pub raw: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetCellsPatchRequest {
    pub sheet_id: u64,
    pub cells: Vec<SheetCellPatch>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBaseRecordRequest {
    pub title: String,
    pub owner: String,
    pub status: BaseStatus,
    pub priority: String,
    pub progress: u8,
    pub due_date: String,
    pub module_tag: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchBaseRecordRequest {
    pub status: Option<BaseStatus>,
    pub progress: Option<u8>,
    pub done: Option<bool>,
    pub title: Option<String>,
}

// ---------------------------------------------------------------------------
// Extended collaboration, governance, survey, version, and sync models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocVersionSummary {
    #[serde(default)]
    pub seq: u64,
    #[serde(default)]
    pub doc_id: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub author_name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocVersionDetail {
    #[serde(default)]
    pub seq: u64,
    #[serde(default)]
    pub doc_id: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub markdown: String,
    #[serde(default)]
    pub author_name: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub snapshot_base64: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocSuggestion {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub doc_id: u64,
    #[serde(default)]
    pub author_name: String,
    #[serde(default)]
    pub block_id: String,
    #[serde(default)]
    pub original_text: String,
    #[serde(default)]
    pub suggested_text: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedBlock {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub doc_id: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub markdown: String,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareEntry {
    #[serde(default)]
    pub subject_type: String,
    #[serde(default)]
    pub subject_id: u64,
    #[serde(default)]
    pub subject_name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareLinkInfo {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub access: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub has_password: bool,
    #[serde(default)]
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentMeta {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub doc_id: u64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub extracted_text: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveyQuestion {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveyDoc {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub doc_id: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub questions: Vec<SurveyQuestion>,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveySubmission {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub survey_id: u64,
    #[serde(default)]
    pub respondent: String,
    #[serde(default)]
    pub answers: serde_json::Value,
    #[serde(default)]
    pub submitted_at: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveyStats {
    #[serde(default)]
    pub survey_id: u64,
    #[serde(default)]
    pub total_responses: u64,
    #[serde(default)]
    pub completion_rate: f64,
    #[serde(default)]
    pub question_stats: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatTokenInfo {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub last_used_at: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub ip: String,
    #[serde(default)]
    pub user_agent: String,
    #[serde(default)]
    pub current: bool,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub last_seen_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MfaSetupInfo {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub secret: String,
    #[serde(default)]
    pub otpauth_url: String,
    #[serde(default)]
    pub recovery_codes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityPolicy {
    #[serde(default)]
    pub require_mfa: bool,
    #[serde(default)]
    pub password_min_length: u32,
    #[serde(default)]
    pub session_ttl_hours: u32,
    #[serde(default)]
    pub allowed_domains: Vec<String>,
    #[serde(default)]
    pub watermark_enabled: bool,
    #[serde(default)]
    pub dlp_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DlpCheckResult {
    #[serde(default)]
    pub allowed: bool,
    #[serde(default)]
    pub blocked: bool,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub matches: Vec<String>,
    #[serde(default)]
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditLogEntry {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub actor_id: u64,
    #[serde(default)]
    pub actor_name: String,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub resource_type: String,
    #[serde(default)]
    pub resource_id: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub ip: String,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookConfig {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub events: Vec<String>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub secret: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookDelivery {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub webhook_id: u64,
    #[serde(default)]
    pub event: String,
    #[serde(default)]
    pub status_code: u16,
    #[serde(default)]
    pub success: bool,
    #[serde(default)]
    pub latency_ms: u64,
    #[serde(default)]
    pub delivered_at: String,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationChannelConfig {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub events: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePeer {
    #[serde(default)]
    pub client_id: u64,
    #[serde(default)]
    pub user_id: Option<u64>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub initials: String,
    #[serde(default)]
    pub color_hex: String,
    #[serde(default)]
    pub cursor: Option<serde_json::Value>,
    #[serde(default)]
    pub selection: Option<serde_json::Value>,
    #[serde(default)]
    pub state: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CellDelta {
    #[serde(default)]
    pub sheet_id: u64,
    #[serde(default)]
    pub row: usize,
    #[serde(default)]
    pub col: usize,
    #[serde(default)]
    pub a1: String,
    #[serde(default)]
    pub raw: String,
    #[serde(default)]
    pub computed: String,
    #[serde(default)]
    pub author: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RemoteSyncEvent {
    DocConnected {
        doc_id: u64,
        client_id: u64,
        head_seq: u64,
        mode: String,
    },
    DocSnapshot {
        doc_id: u64,
        markdown: String,
        revision: u64,
        seq: u64,
    },
    DocUpdated {
        doc_id: u64,
        remote: bool,
        markdown: String,
        seq: u64,
    },
    DocPeers {
        doc_id: u64,
        peers: Vec<RemotePeer>,
    },
    DocStatus {
        doc_id: u64,
        status: String,
        caught_up: bool,
    },
    DocBlocked {
        doc_id: u64,
        reason: Option<String>,
    },
    DocError {
        doc_id: u64,
        code: String,
        message: String,
    },
    /// Without cells: something else about the workbook changed, reload it.
    SheetCellsPatched {
        doc_id: u64,
        sheet_id: u64,
        /// Workbook revision that contains these values.
        revision: u64,
        cells: Vec<CellDelta>,
    },
    SheetCursor {
        doc_id: u64,
        sheet_id: u64,
        peer: RemotePeer,
        a1: String,
    },
    SlidesCursor {
        doc_id: u64,
        slide_index: usize,
        peer: RemotePeer,
    },
    SlidesPresenter {
        doc_id: u64,
        slide_index: usize,
        presenting: bool,
        presenter: String,
    },
    BaseChanged {
        doc_id: u64,
        table_id: Option<u64>,
        payload: serde_json::Value,
    },
    RoomMessage {
        room: String,
        payload: serde_json::Value,
    },
    Disconnected {
        channel: String,
        reason: String,
    },
    Reconnecting {
        channel: String,
        attempt: u32,
        backoff_ms: u64,
    },
    /// Changes arrive on this channel from now on. Channels without replay (sheets,
    /// slides, bases) do not repeat earlier ones, so their data should be reloaded.
    ChannelLive {
        channel: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginResponse {
    pub user: User,
    #[serde(default)]
    pub workspaces: Vec<Workspace>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub mfa_required: bool,
    #[serde(default)]
    pub mfa_challenge_token: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
}
