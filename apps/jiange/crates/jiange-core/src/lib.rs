//! Platform-neutral domain models, formula evaluator, local RAG engine,
//! responsive multi-platform layout helpers, seed data, and native HTTP client.

pub mod formula;
pub mod model;
pub mod rag;
pub mod responsive;
pub mod seed;

#[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
pub mod client;

pub use model::*;
pub use responsive::{compute_layout_profile, LayoutMode, LayoutProfile};
