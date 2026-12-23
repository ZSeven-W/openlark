//! OpenPencil scenes laid out by jian's engine and painted on the GPU.
//!
//! Layout and text shaping use the same engine as OP Studio, so a design opens
//! here with the boxes and line breaks it was drawn with. Everything that
//! needs node geometry (painting, hit-testing, dragging, the inspector) goes
//! through [`resolved_scene`] so they always agree.

mod family;
mod image;
mod layout;
mod paint;

pub(crate) use layout::line_width;
pub use layout::{resolved_scene, scene_svg};
pub use paint::ScenePainter;
