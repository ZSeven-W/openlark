//! Platform-neutral domain models, formula evaluator, Base engine, headless SDKs,
//! local RAG engine, responsive multi-platform layout helpers, seed data,
//! native HTTP client, and live WebSocket collaboration engine.

pub mod base_engine;
pub mod code_analysis;
pub mod doc_merge;
pub mod doc_session;
pub mod formula;
pub mod grid_write;
pub mod graph_layout;
mod graph_svg;
pub mod hosted;
pub mod hub;
#[path = "changes.rs"]
pub mod cloud_changes;
pub mod discovery;
pub mod delivery;
pub mod automation;
pub mod formats;
pub mod llm_wiki;
mod llm_wiki_reverse;
pub mod model;
pub mod noema;
pub mod openpencil;
pub mod continuity;
pub mod references;
pub mod project;
pub mod vault;
pub mod knowledge;
pub mod rag;
pub mod responsive;
pub mod sdk;
pub mod seed;

#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "native-http"),
    all(target_arch = "wasm32", feature = "wasm-http")
))]
mod sync_channel;

#[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
pub mod client;
#[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
pub mod sync_client;

#[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
pub mod wasm_client;
#[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
pub mod wasm_sync;
#[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
pub use wasm_sync as sync_client;

pub use model::*;
pub use responsive::{compute_layout_profile, LayoutMode, LayoutProfile};
