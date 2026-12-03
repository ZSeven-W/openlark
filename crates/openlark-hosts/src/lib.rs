//! Multi-platform host bridges (Web/WASM & Mobile iOS/Android/HarmonyOS C-ABI FFI)
//! driving the shared `openlark-ui` `OpenLarkAppView` via `jian-ui::WgpuWindowHost`.

use jian_platform::SafeAreaInsets;
use jian_ui::{Entity, WgpuWindowHost};
use openlark_ui::OpenLarkAppView;

#[cfg(not(target_arch = "wasm32"))]
pub mod mobile_ffi;
#[cfg(target_arch = "wasm32")]
pub mod web;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformProfile {
    Desktop,
    Ios,
    Android,
    HarmonyOs,
    Web,
}

/// Apply physical size, DPR, and safe-area insets to an active `WgpuWindowHost` + `OpenLarkAppView`.
pub fn apply_viewport_metrics(
    host: &mut WgpuWindowHost,
    view: &Entity<OpenLarkAppView>,
    width: u32,
    height: u32,
    dpr: f32,
    safe_area: SafeAreaInsets,
) {
    let _ = host.resize(width.max(1), height.max(1), dpr.max(0.25));
    host.update_entity(view, |v, vcx| {
        v.safe_area = safe_area;
        vcx.notify();
    });
}
