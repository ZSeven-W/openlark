//! Platform-neutral domain models, formula evaluator, Base engine, headless SDKs,
//! local RAG engine, responsive multi-platform layout helpers, seed data,
//! native HTTP client, and live WebSocket collaboration engine.

pub mod base_engine;
pub mod formula;
pub mod model;
pub mod rag;
pub mod responsive;
pub mod sdk;
pub mod seed;

#[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
pub mod client;
#[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
pub mod sync_client;

pub use model::*;
pub use responsive::{compute_layout_profile, LayoutMode, LayoutProfile};
