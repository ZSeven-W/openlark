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

    /// Work with scoped knowledge, code graphs, research and remote evidence
    Hub {
        /// Hosted Agent service (cn = ol.zseven.cn, global = ol.zseven.tech)
        #[arg(long, value_enum, global = true)]
        region: Option<crate::hosted::Region>,
        #[command(subcommand)]
        action: crate::hub::HubCommand,
    },

    /// Run the pure-Rust MCP JSON-RPC 2.0 server (stdio or Streamable HTTP)
    Mcp {
        /// Hosted Agent service (cn = ol.zseven.cn, global = ol.zseven.tech)
        #[arg(long, value_enum, requires = "agent")]
        region: Option<crate::hosted::Region>,
        /// Connect an independently scoped remote Agent via stdio (OPENLARK_SERVER, OPENLARK_AGENT_TOKEN)
        #[arg(long, conflicts_with_all = ["hub_root", "addr"])]
        agent: bool,
        /// Expose only read-only local knowledge tools for this directory via stdio
        #[arg(long, value_name = "DIR", conflicts_with = "addr")]
        hub_root: Option<PathBuf>,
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
        /// Hosted Agent service (cn = ol.zseven.cn, global = ol.zseven.tech) for health checks
        #[arg(long, value_enum)]
        region: Option<crate::hosted::Region>,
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

mod workspace;
pub use workspace::*;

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
