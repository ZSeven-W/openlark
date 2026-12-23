use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

use crate::VERSION;

#[derive(Debug, Parser)]
#[command(
    name = "openlark",
    version = VERSION,
    about = "OpenLark — Pure-Rust AI-Native Office CLI & MCP Server"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Print CLI version and pure-Rust runtime metadata
    Version,

    /// Run the pure-Rust MCP JSON-RPC 2.0 server (stdio or Streamable HTTP)
    Mcp {
        #[arg(long, value_enum, default_value_t = McpTransport::Stdio)]
        transport: McpTransport,
        #[arg(long, default_value = "127.0.0.1:8787")]
        addr: String,
    },

    /// Inspect, query, patch, verify, or convert spreadsheets (.xlsx, .csv, .tsv)
    Sheet {
        #[arg(value_enum)]
        action: SheetAction,
        file: PathBuf,
        #[arg(long, value_enum, default_value_t = DetailLevel::Standard)]
        detail: DetailLevel,
        #[arg(long, default_value = "")]
        sheet: String,
        #[arg(long, default_value = "")]
        search: String,
        #[arg(long)]
        formulas: bool,
        #[arg(long)]
        errors: bool,
        #[arg(long, default_value = "[]")]
        ops: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        out: Option<PathBuf>,
    },

    /// Inspect, query, patch, verify, or convert documents (.docx, .md, .html, .txt)
    Doc {
        #[arg(value_enum)]
        action: DocAction,
        file: PathBuf,
        #[arg(long, value_enum, default_value_t = DetailLevel::Standard)]
        detail: DetailLevel,
        #[arg(long, default_value = "")]
        search: String,
        #[arg(long, visible_alias = "type", default_value = "")]
        block_type: String,
        #[arg(long, default_value = "[]")]
        ops: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        out: Option<PathBuf>,
    },

    /// Inspect, patch, verify, or render presentations (.pptx)
    Slides {
        #[arg(value_enum)]
        action: SlidesAction,
        file: PathBuf,
        #[arg(long, default_value_t = 0)]
        slide: usize,
        #[arg(long, default_value = "[]")]
        ops: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        out: Option<PathBuf>,
    },

    /// Inspect, verify, or render whiteboards and mind maps (.mmd, .xmind, .json)
    Board {
        #[arg(value_enum)]
        action: BoardAction,
        file: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },

    /// Create, lint, render, export, generate, push, or pull OpenPencil (.op) designs
    Design {
        #[command(subcommand)]
        action: DesignCommand,
    },

    /// Inspect, query, patch, or verify structured Base tables (.json, .csv)
    Base {
        #[arg(value_enum)]
        action: BaseAction,
        file: PathBuf,
        #[arg(long)]
        table: Option<u64>,
        #[arg(long, default_value = "")]
        search: String,
        #[arg(long, default_value = "[]")]
        ops: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        out: Option<PathBuf>,
    },

    /// Interact with a remote OpenLark HTTP server
    Remote {
        #[arg(value_enum)]
        action: RemoteAction,
        #[arg(long, env = "OPENLARK_SERVER")]
        server: Option<String>,
        #[arg(long, env = "OPENLARK_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value = "/api")]
        prefix: String,
        #[arg(long, default_value = "")]
        path: String,
        #[arg(long, default_value = "")]
        tool: String,
        #[arg(long, default_value = "{}")]
        args: String,
        #[arg(long, default_value = "")]
        body: String,
    },

    /// Run the embedded pure-Rust OpenLark HTTP/WebSocket server
    Server {
        #[arg(long, default_value = "127.0.0.1:8080")]
        addr: String,
        #[arg(long)]
        data_file: Option<PathBuf>,
    },

    /// Export full SQLite database and blobs into a SHA-256 verified .tar.gz backup
    Backup {
        #[arg(long)]
        data_file: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },

    /// Restore SQLite database and blobs from a SHA-256 verified .tar.gz backup
    Restore {
        #[arg(long)]
        data_file: PathBuf,
        #[arg(long)]
        archive: PathBuf,
    },

    /// Run the pure-Rust performance benchmark suite and verify RFC SLAs
    Bench,

    /// Authenticate, inspect session identity, and manage Personal Access Tokens
    Auth {
        #[command(subcommand)]
        action: AuthCommand,
    },

    /// Inspect workspace snapshots, create workspaces, and run full-text search
    Workspace {
        #[command(subcommand)]
        action: WorkspaceCommand,
    },

    /// Manage remote Cloud Docs, folders, comments, versions, shares, files, and exports
    Drive {
        #[command(subcommand)]
        action: DriveCommand,
    },

    /// List, create, inspect, or delete Wiki knowledge spaces on an OpenLark server
    Wiki {
        #[command(subcommand)]
        action: WikiCommand,
    },

    /// Manage Noema Cortex/Hippocampus memories, PageIndex catalog, RRF recall, and distillation (offline or server-backed)
    Noema {
        #[command(subcommand)]
        action: NoemaCommand,
    },

    /// Ask OpenLark AI Workspace Q&A grounded in docs and Noema memories
    Ai {
        #[command(subcommand)]
        action: AiCommand,
    },

    /// List team channels and send/read collaborative chat messages
    Chat {
        #[command(subcommand)]
        action: ChatCommand,
    },

    /// Apply collaborative remote mutations to Sheets, Bases, Slides, and Whiteboards
    Collab {
        #[command(subcommand)]
        action: CollabCommand,
    },

    /// Manage organization members, audit logs, and DLP policy checks
    Admin {
        #[command(subcommand)]
        action: AdminCommand,
    },
}

#[derive(Debug, Clone, Default, clap::Args)]
pub struct RemoteConnArgs {
    #[arg(long, env = "OPENLARK_SERVER")]
    pub server: Option<String>,
    #[arg(long, env = "OPENLARK_TOKEN")]
    pub token: Option<String>,
    #[arg(long, env = "OPENLARK_SESSION_FILE")]
    pub session_file: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
pub enum AuthCommand {
    /// Sign in with email + password and optionally persist session credentials
    Login {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        email: String,
        #[arg(long)]
        password: String,
        #[arg(long)]
        save: bool,
    },
    /// Register a new user account and optionally persist session credentials
    Register {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        email: String,
        #[arg(long)]
        password: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        save: bool,
    },
    /// Log out and clear any saved token in the session file
    Logout {
        #[command(flatten)]
        conn: RemoteConnArgs,
    },
    /// Show the authenticated user profile (/api/me)
    Me {
        #[command(flatten)]
        conn: RemoteConnArgs,
    },
    /// Create a scoped Personal Access Token (PAT)
    PatCreate {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "read,write")]
        scopes: String,
        #[arg(long)]
        expires_days: Option<u32>,
    },
    /// List active Personal Access Tokens
    PatList {
        #[command(flatten)]
        conn: RemoteConnArgs,
    },
    /// Revoke a Personal Access Token by ID
    PatRevoke {
        #[command(flatten)]
        conn: RemoteConnArgs,
        id: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum WorkspaceCommand {
    /// Fetch the full workspace snapshot (/api/snapshot)
    Snapshot {
        #[command(flatten)]
        conn: RemoteConnArgs,
    },
    /// Create a workspace (/api/workspaces)
    Create {
        #[command(flatten)]
        conn: RemoteConnArgs,
        name: String,
    },
    /// Search docs, messages, and records across the workspace (/api/search)
    Search {
        #[command(flatten)]
        conn: RemoteConnArgs,
        query: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum DriveCommand {
    /// List remote docs and files (/api/docs)
    List {
        #[command(flatten)]
        conn: RemoteConnArgs,
    },
    /// Fetch doc metadata (/api/docs/{doc_id})
    Get {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
    },
    /// Read doc markdown/rich content (/api/docs/{doc_id}/content)
    Read {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
    },
    /// Create a remote doc, sheet, base, slide, board, or folder
    Create {
        #[command(flatten)]
        conn: RemoteConnArgs,
        title: String,
        #[arg(long, default_value = "doc")]
        kind: String,
        #[arg(long)]
        parent_id: Option<u64>,
    },
    /// Save markdown content to a remote doc
    Save {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long)]
        markdown: Option<String>,
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Patch remote doc metadata with a JSON object
    Patch {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long)]
        json: String,
    },
    /// Duplicate a remote doc
    Duplicate {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
    },
    /// Star or unstar a remote doc
    Star {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long)]
        off: bool,
    },
    /// Pin or unpin a remote doc
    Pin {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long)]
        off: bool,
    },
    /// Move a remote doc to trash
    Trash {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
    },
    /// Restore a trashed remote doc
    Restore {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
    },
    /// Permanently delete a remote doc
    Delete {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
    },
    /// List comments on a remote doc
    Comments {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
    },
    /// Add a comment to a remote doc
    CommentAdd {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        body: String,
    },
    /// List version snapshots of a remote doc
    Versions {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
    },
    /// Create a named version snapshot for a remote doc
    VersionCreate {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long)]
        title: Option<String>,
    },
    /// Restore a remote doc to a specific version sequence
    VersionRestore {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        seq: u64,
    },
    /// Inspect share ACL entries for a remote doc
    Shares {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
    },
    /// Replace share ACL entries from a JSON array
    SharesSet {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long)]
        json: String,
    },
    /// Update public share-link settings for a remote doc
    LinkSet {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long)]
        enabled: bool,
        #[arg(long, default_value = "anyone")]
        access: String,
        #[arg(long, default_value = "view")]
        role: String,
    },
    /// Upload a local file attachment to a remote doc
    Upload {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        file: PathBuf,
        #[arg(long)]
        mime: Option<String>,
    },
    /// Export a remote doc (md, html, docx, xlsx, pptx, json, etc.)
    Export {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long, default_value = "md")]
        format: String,
        #[arg(short = 'o', long = "out")]
        out: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
pub enum WikiCommand {
    /// List wiki spaces (/api/wiki/spaces)
    List {
        #[command(flatten)]
        conn: RemoteConnArgs,
    },
    /// Create a wiki space (/api/wiki/spaces)
    Create {
        #[command(flatten)]
        conn: RemoteConnArgs,
        name: String,
        #[arg(long, default_value = "")]
        description: String,
    },
    /// Fetch a wiki space by ID
    Get {
        #[command(flatten)]
        conn: RemoteConnArgs,
        space_id: u64,
    },
    /// Delete a wiki space by ID
    Delete {
        #[command(flatten)]
        conn: RemoteConnArgs,
        space_id: u64,
    },
    /// Reverse-engineer a local codebase into an interlinked LLM-Wiki (SCHEMA.md, index.md, log.md, modules, concepts, APIs) + Noema memory
    #[command(visible_alias = "codebase")]
    Reverse {
        repo: PathBuf,
        #[arg(short = 'o', long = "out")]
        out: Option<PathBuf>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, default_value_t = crate::codebase_scan::DEFAULT_MAX_FILES)]
        max_files: usize,
        #[arg(long)]
        state_file: Option<PathBuf>,
        #[arg(long)]
        auto_accept: bool,
        #[arg(long)]
        push: bool,
        #[arg(long)]
        space_id: Option<u64>,
        #[command(flatten)]
        conn: RemoteConnArgs,
    },
    /// Ingest a source file into an existing LLM-Wiki directory (cross-link & distill to Noema)
    Ingest {
        path: PathBuf,
        #[arg(long, default_value = ".openlark-wiki")]
        wiki_dir: PathBuf,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        state_file: Option<PathBuf>,
    },
    /// Query a compiled LLM-Wiki + Noema memory store and optionally file the synthesis into qa/
    Query {
        question: String,
        #[arg(long, default_value = ".openlark-wiki")]
        wiki_dir: PathBuf,
        #[arg(long)]
        file_back: bool,
        #[arg(long)]
        state_file: Option<PathBuf>,
    },
    /// Run LLM-Wiki health checks (broken wikilinks, orphans, stale source hashes, Noema conflicts)
    Lint {
        #[arg(long, default_value = ".openlark-wiki")]
        wiki_dir: PathBuf,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        state_file: Option<PathBuf>,
    },
    /// Push a compiled local LLM-Wiki + Noema memories into an OpenLark server Wiki Space
    Push {
        #[arg(long, default_value = ".openlark-wiki")]
        wiki_dir: PathBuf,
        #[arg(long)]
        space_id: Option<u64>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        state_file: Option<PathBuf>,
        #[command(flatten)]
        conn: RemoteConnArgs,
    },
    /// Inspect, query (ego-graph / shortest path), or export the reverse-engineered Code Knowledge Graph
    #[command(visible_alias = "kg")]
    Graph {
        #[arg(long, default_value = ".openlark-wiki")]
        wiki_dir: PathBuf,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long, default_value = "summary")]
        format: String,
        #[arg(long)]
        focus: Option<String>,
        #[arg(long, default_value_t = 2)]
        depth: usize,
        #[arg(long)]
        path_from: Option<String>,
        #[arg(long)]
        path_to: Option<String>,
        #[arg(long, default_value_t = 80)]
        max_nodes: usize,
        #[arg(short = 'o', long = "out")]
        out: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
pub enum NoemaCommand {
    /// Show full Noema memory state (Cortex, Hippocampus queue, audit log, policy)
    State {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        state_file: Option<PathBuf>,
    },
    /// Submit a candidate memory through the secret gate into Hippocampus or Cortex
    Remember {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        state_file: Option<PathBuf>,
        text: String,
        #[arg(long, default_value = "fact")]
        kind: String,
        #[arg(long, default_value = "project")]
        scope: String,
        #[arg(long, default_value = "internal")]
        sensitivity: String,
        #[arg(long, default_value = "")]
        tags: String,
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        doc_title: Option<String>,
    },
    /// List pending Hippocampus review candidates
    ReviewList {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        state_file: Option<PathBuf>,
    },
    /// Decide on a pending Hippocampus candidate (accept, reject, edit, merge)
    Review {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        state_file: Option<PathBuf>,
        candidate_id: String,
        #[arg(long)]
        decision: String,
        #[arg(long)]
        body: Option<String>,
        #[arg(long)]
        target_id: Option<String>,
        #[arg(long, default_value = "")]
        reason: String,
    },
    /// Run 3-source Reciprocal Rank Fusion recall (BM25 + PageIndex + Graph)
    Recall {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        state_file: Option<PathBuf>,
        query: String,
        #[arg(long, default_value_t = 8)]
        limit: usize,
        #[arg(long, default_value_t = 1200)]
        budget_tokens: usize,
    },
    /// Build or fetch the Noema PageIndex LLM-Wiki catalog (JSON or index.md)
    Catalog {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        state_file: Option<PathBuf>,
        #[arg(long)]
        markdown: bool,
    },
    /// Distill a remote Cloud Doc (--doc-id) or local Markdown file (--file) into Noema memories
    Distill {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        state_file: Option<PathBuf>,
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long)]
        title: Option<String>,
    },
    /// Tombstone or permanently erase a Cortex memory record
    Forget {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        state_file: Option<PathBuf>,
        memory_id: String,
        #[arg(long)]
        hard: bool,
    },
    /// Change Noema write policy (review_required, auto_accept, read_only)
    Policy {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        state_file: Option<PathBuf>,
        policy: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum AiCommand {
    /// Ask the workspace AI Q&A assistant (/api/ai/ask-workspace)
    Ask {
        #[command(flatten)]
        conn: RemoteConnArgs,
        question: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ChatCommand {
    /// List chat channels (/api/channels)
    Channels {
        #[command(flatten)]
        conn: RemoteConnArgs,
    },
    /// Create a chat channel (/api/channels)
    CreateChannel {
        #[command(flatten)]
        conn: RemoteConnArgs,
        name: String,
    },
    /// List messages in a chat channel
    Messages {
        #[command(flatten)]
        conn: RemoteConnArgs,
        channel_id: u64,
    },
    /// Send a message to a chat channel
    Send {
        #[command(flatten)]
        conn: RemoteConnArgs,
        channel_id: u64,
        content: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum CollabCommand {
    /// Patch remote spreadsheet cells (/api/sheets/{doc_id}/cells)
    SheetPatch {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long)]
        sheet_id: u64,
        #[arg(long)]
        cells_json: String,
    },
    /// Add a record to a remote Base table
    BaseAdd {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "CLI")]
        owner: String,
        #[arg(long, default_value = "todo")]
        status: String,
        #[arg(long, default_value = "P1")]
        priority: String,
        #[arg(long, default_value_t = 0)]
        progress: u8,
        #[arg(long, default_value = "")]
        due: String,
        #[arg(long, default_value = "General")]
        tag: String,
    },
    /// Patch an existing remote Base record
    BasePatch {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        record_id: u64,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        progress: Option<u8>,
        #[arg(long)]
        done: Option<bool>,
    },
    /// Delete a remote Base record
    BaseDelete {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        record_id: u64,
    },
    /// Append a slide page to a remote presentation
    SlideAdd {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "")]
        subtitle: String,
        #[arg(long = "bullet")]
        bullets: Vec<String>,
    },
    /// Patch a slide page on a remote presentation with JSON
    SlidePatch {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        page_id: u64,
        #[arg(long)]
        json: String,
    },
    /// Add a node to a remote whiteboard
    BoardAddNode {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long)]
        id: String,
        #[arg(long)]
        label: String,
        #[arg(long, default_value_t = 80.0)]
        x: f32,
        #[arg(long, default_value_t = 80.0)]
        y: f32,
        #[arg(long, default_value_t = 180.0)]
        w: f32,
        #[arg(long, default_value_t = 72.0)]
        h: f32,
        #[arg(long, default_value = "#1456F0")]
        color: String,
        #[arg(long, default_value = "rect")]
        kind: String,
    },
    /// Patch a remote whiteboard with JSON
    BoardPatch {
        #[command(flatten)]
        conn: RemoteConnArgs,
        doc_id: u64,
        #[arg(long)]
        json: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum AdminCommand {
    /// List organization directory and members (/api/org)
    Members {
        #[command(flatten)]
        conn: RemoteConnArgs,
    },
    /// Invite a member to the organization (/api/org/members)
    MemberInvite {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        email: String,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "Member")]
        role: String,
        #[arg(long, default_value = "Product")]
        department: String,
    },
    /// Update an organization member role/department with JSON
    MemberUpdate {
        #[command(flatten)]
        conn: RemoteConnArgs,
        member_id: u64,
        #[arg(long)]
        json: String,
    },
    /// List governance audit logs (/api/audit-logs)
    Audit {
        #[command(flatten)]
        conn: RemoteConnArgs,
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Evaluate text against DLP rules (/api/dlp/check)
    DlpCheck {
        #[command(flatten)]
        conn: RemoteConnArgs,
        text: String,
        #[arg(long)]
        doc_id: Option<u64>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum McpTransport {
    Stdio,
    Http,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DetailLevel {
    Summary,
    Standard,
    Full,
}

impl DetailLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Standard => "standard",
            Self::Full => "full",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SheetAction {
    Inspect,
    Query,
    Patch,
    Verify,
    Convert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DocAction {
    Inspect,
    Query,
    Patch,
    Verify,
    Convert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SlidesAction {
    Inspect,
    Patch,
    Verify,
    Render,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum BoardAction {
    Inspect,
    Verify,
    Render,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum BaseAction {
    Inspect,
    Query,
    Patch,
    Verify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RemoteAction {
    Health,
    Tools,
    Call,
    Get,
    Post,
    Patch,
    Delete,
}

#[derive(Debug, Subcommand)]
pub enum DesignCommand {
    /// Create a new .op design from a built-in starter template (offline)
    New {
        #[arg(long, default_value = "ui-card")]
        template: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(short = 'o', long = "out")]
        out: Option<PathBuf>,
    },

    /// Run automated accessibility and design-system lint checks on a .op file (offline)
    Lint {
        file: PathBuf,
        #[arg(long, default_value_t = 0)]
        page: usize,
    },

    /// Render a .op file page to SVG (offline)
    Svg {
        file: PathBuf,
        #[arg(long, default_value_t = 0)]
        page: usize,
        #[arg(short = 'o', long = "out")]
        out: Option<PathBuf>,
    },

    /// Export a .op file page to HTML+Tailwind, React JSX, CSS variables, or ArkTS (offline)
    Code {
        file: PathBuf,
        #[arg(long, default_value = "html")]
        target: String,
        #[arg(long, default_value_t = 0)]
        page: usize,
        #[arg(short = 'o', long = "out")]
        out: Option<PathBuf>,
    },

    /// Ask a question about a .op design file's modules and layout via structured DSL analysis (offline)
    Ask {
        file: PathBuf,
        question: String,
        #[arg(long)]
        json: bool,
    },

    /// Generate or refine a .op design using OpenLark's Built-in AI Harness (offline or server-backed)
    Generate {
        prompt: String,
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(short = 'o', long = "out")]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 0)]
        page: usize,
        #[arg(long, default_value = "refine")]
        mode: String,
        #[arg(long, env = "OPENLARK_SERVER")]
        server: Option<String>,
        #[arg(long, env = "OPENLARK_TOKEN")]
        token: Option<String>,
        #[arg(long)]
        design_id: Option<u64>,
    },

    /// Upload a local .op file to an OpenLark server
    Push {
        file: PathBuf,
        #[arg(long, env = "OPENLARK_SERVER")]
        server: Option<String>,
        #[arg(long, env = "OPENLARK_TOKEN")]
        token: Option<String>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        id: Option<u64>,
    },

    /// Download a stored .op design from an OpenLark server by ID
    Pull {
        id: u64,
        #[arg(long, env = "OPENLARK_SERVER")]
        server: Option<String>,
        #[arg(long, env = "OPENLARK_TOKEN")]
        token: Option<String>,
        #[arg(short = 'o', long = "out")]
        out: Option<PathBuf>,
    },
}
