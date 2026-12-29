//! Pure-Rust REST, WebSocket, AI Workspace Q&A, Enterprise IAM, Pluggable Storage,
//! Background Scheduler, and MCP JSON-RPC 2.0 server replacing the Go API backend
//! for the multi-platform OpenLark suite.

pub mod ai_stream;
pub mod agent_hub;
pub mod collab_doc;
pub mod collab_hub;
pub mod db;
pub mod designs;
pub mod iam;
pub mod jobs;
pub mod mcp;
pub mod migration;
pub mod routes;
pub mod security;
pub mod state;
pub mod storage;
pub mod teams;

pub use db::{BackupManifest, TableManifest};
pub use jobs::spawn_background_jobs;
pub use routes::{build_router, export_backup, restore_backup};
pub use state::AppState;
