//! Pure-Rust REST, WebSocket, AI Workspace Q&A, and MCP JSON-RPC 2.0 server
//! replacing the Go API backend for the multi-platform Jiange suite.

pub mod mcp;
pub mod routes;
pub mod state;

pub use routes::build_router;
pub use state::AppState;
