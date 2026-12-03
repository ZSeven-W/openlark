//! Pure-Rust REST, WebSocket, AI Workspace Q&A, and MCP JSON-RPC 2.0 server
//! replacing the Go API backend for the multi-platform OpenLark suite.

pub mod collab_hub;
pub mod db;
pub mod mcp;
pub mod routes;
pub mod security;
pub mod state;

pub use db::{BackupManifest, TableManifest};
pub use routes::{build_router, export_backup, restore_backup};
pub use state::AppState;
