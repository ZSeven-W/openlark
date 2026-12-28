//! Multi-platform Pure-Rust OpenLark UI built on `jian-ui` + `jian-kit` + `jian-platform`,
//! aligned with OpenLark's visual design system (`#FFFFFF` canvas, `#F5F6F7` sidebar, `#1456F0` primary).

pub mod app_view;
mod evidence;
#[path = "sharing.rs"]
mod cloud_links;
pub mod block_editor;
pub mod caret_text;
pub mod doc_collab;
pub mod grid_collab;
mod grid_outbox;
pub mod i18n;
pub mod icons;
pub mod shell;
pub mod line_text;
pub mod text_wrap;
pub mod theme;
pub mod views;
pub mod workbench;
mod workspace_defaults;

pub use app_view::OpenLarkAppView;
pub use theme::OpenLarkTheme;
