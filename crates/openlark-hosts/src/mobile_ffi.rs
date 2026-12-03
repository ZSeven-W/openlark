#![cfg(not(target_arch = "wasm32"))]

use std::ffi::{c_char, c_void, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::NonNull;

use jian_gpu::raw_window_handle::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, RawDisplayHandle, RawWindowHandle,
    UiKitDisplayHandle, UiKitWindowHandle,
};
use jian_gpu::{GpuConfig, PhysicalSize};
use jian_platform::SafeAreaInsets;
use jian_ui::{
    Color, DisplayMetrics, DisplaySafeArea, Entity, Modifiers, Point2D, ReservedRegion, TouchPhase,
    WgpuWindowHost,
};
use openlark_core::model::NavModule;
use openlark_ui::OpenLarkAppView;

pub struct OpenLarkMobileHandle {
    pub host: WgpuWindowHost,
    pub view: Entity<OpenLarkAppView>,
}

/// Create a mobile host instance (iOS / Android / HarmonyOS) with initial viewport & safe-area insets.
///
/// # Safety
/// No pointer preconditions. The returned handle must be released exactly once
/// with `openlark_mobile_destroy` and must not be used afterwards.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_create(
    width: u32,
    height: u32,
    dpr: f32,
    safe_top: f32,
    safe_bottom: f32,
) -> *mut OpenLarkMobileHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let mut cfg = GpuConfig::headless();
        cfg.desired_msaa_samples = 1;
        cfg.label = "openlark-mobile".to_string();
        let mut host = WgpuWindowHost::new_native(cfg, width.max(1), height.max(1), dpr.max(1.0))
            .unwrap_or_else(|_| {
                WgpuWindowHost::new_scene_only(width.max(1), height.max(1), dpr.max(1.0))
            });
        host.set_clear_color(Color::WHITE);
        let view = OpenLarkAppView::spawn(host.app_mut(), None);
        let init_safe = DisplaySafeArea::new(safe_top, 0.0, safe_bottom, 0.0);
        host.set_display_metrics(DisplayMetrics {
            safe_area: init_safe,
            corner_safe_area: init_safe,
            occlusion_rects: Vec::new(),
            division_rects: Vec::new(),
        });
        host.update_entity(&view, |v, vcx| {
            v.safe_area = SafeAreaInsets::new(safe_top, 0.0, safe_bottom, 0.0);
            vcx.notify();
        });
        host.mount_root_view(&view);
        Box::into_raw(Box::new(OpenLarkMobileHandle { host, view }))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Attach an iOS `UIView *` (backed by `CAMetalLayer`) to the mobile host.
///
/// # Safety
/// `handle` must be a valid pointer from `openlark_mobile_create`; `layer` (`UIView *`) must remain valid until detached.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_attach_metal_layer(
    handle: *mut OpenLarkMobileHandle,
    layer: *mut c_void,
    width: u32,
    height: u32,
    dpr: f32,
) -> i32 {
    if handle.is_null() || layer.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        let Some(nn) = NonNull::new(layer) else {
            return -1;
        };
        let wh = RawWindowHandle::UiKit(UiKitWindowHandle::new(nn));
        let dh = RawDisplayHandle::UiKit(UiKitDisplayHandle::new());
        match unsafe {
            h.host.attach_surface(
                wh,
                dh,
                PhysicalSize::new(width.max(1), height.max(1)),
                dpr.max(1.0),
            )
        } {
            Ok(()) => 0,
            Err(err) => {
                eprintln!("[openlark-mobile] attach_surface failed: {err}");
                -1
            }
        }
    }))
    .unwrap_or(-1)
}

/// Attach an Android `ANativeWindow *` or HarmonyOS `OHNativeWindow *` surface.
///
/// # Safety
/// `handle` and `native_window` must be valid non-null pointers.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_attach_native_window(
    handle: *mut OpenLarkMobileHandle,
    native_window: *mut c_void,
    width: u32,
    height: u32,
    dpr: f32,
    is_ohos: u32,
) -> i32 {
    if handle.is_null() || native_window.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        let size = PhysicalSize::new(width.max(1), height.max(1));
        if is_ohos != 0 {
            return match unsafe { h.host.attach_ohos_surface(native_window, size, dpr.max(1.0)) }
            {
                Ok(()) => 0,
                Err(err) => {
                    eprintln!("[openlark-mobile] attach_ohos_surface failed: {err}");
                    -1
                }
            };
        }
        let Some(nn) = NonNull::new(native_window) else {
            return -1;
        };
        let wh = RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(nn));
        let dh = RawDisplayHandle::Android(AndroidDisplayHandle::new());
        match unsafe { h.host.attach_surface(wh, dh, size, dpr.max(1.0)) } {
            Ok(()) => 0,
            Err(err) => {
                eprintln!("[openlark-mobile] attach_surface failed: {err}");
                -1
            }
        }
    }))
    .unwrap_or(-1)
}

/// Detach the active GPU swapchain surface (`CAMetalLayer`, `ANativeWindow`, or HarmonyOS
/// `OHNativeWindow`) while keeping the Rust `OpenLarkAppView`, CRDT/WS sync state, and
/// `WgpuWindowHost` alive across `OnSurfaceDestroyed` / background transitions.
///
/// A fresh native surface can later be re-attached via `openlark_mobile_attach_native_window`
/// or `openlark_mobile_attach_metal_layer`. Idempotent when no surface is attached.
///
/// # Safety
/// `handle` must be null or a valid pointer created by `openlark_mobile_create`.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_detach_surface(
    handle: *mut OpenLarkMobileHandle,
) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        h.host.detach_surface();
        0
    }))
    .unwrap_or(-1)
}

/// Resize the logical viewport (pixels + DPR) and update top/bottom safe-area insets.
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_resize(
    handle: *mut OpenLarkMobileHandle,
    width: u32,
    height: u32,
    dpr: f32,
    safe_top: f32,
    safe_bottom: f32,
) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        let mut metrics = h.host.window().display_metrics().clone();
        let updated_safe = DisplaySafeArea::new(
            safe_top,
            metrics.safe_area.right,
            safe_bottom,
            metrics.safe_area.left,
        );
        metrics.safe_area = updated_safe;
        let eff = metrics.effective_safe_area();
        h.host.set_display_metrics(metrics);
        crate::apply_viewport_metrics(
            &mut h.host,
            &h.view,
            width,
            height,
            dpr,
            SafeAreaInsets::new(eff.top, eff.right, eff.bottom, eff.left),
        );
        0
    }))
    .unwrap_or(-1)
}

unsafe fn read_rect_slice(ptr: *const f32, count: u32) -> Vec<ReservedRegion> {
    if ptr.is_null() || count == 0 {
        return Vec::new();
    }
    let len = (count as usize).min(32);
    let raw = unsafe { std::slice::from_raw_parts(ptr, len * 4) };
    raw.as_chunks::<4>()
        .0
        .iter()
        .map(|c| ReservedRegion::new(c[0], c[1], c[2], c[3]))
        .filter(|r| r.width > 0.0 && r.height > 0.0)
        .collect()
}

/// Update full 4-edge safe-area insets, curved-corner safe area, and hardware occlusion/division rects.
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
/// `occlusion_xywh` must be null or point to at least `4 * occlusion_count` readable, properly
/// aligned `f32`s (`[x, y, w, h]` per rect; at most 32 rects are read).
/// `division_xywh` must be null or point to at least `4 * division_count` readable, properly
/// aligned `f32`s (`[x, y, w, h]` per rect; at most 32 rects are read).
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_set_display_metrics(
    handle: *mut OpenLarkMobileHandle,
    safe_top: f32,
    safe_right: f32,
    safe_bottom: f32,
    safe_left: f32,
    corner_top: f32,
    corner_right: f32,
    corner_bottom: f32,
    corner_left: f32,
    occlusion_xywh: *const f32,
    occlusion_count: u32,
    division_xywh: *const f32,
    division_count: u32,
) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        let metrics = DisplayMetrics {
            safe_area: DisplaySafeArea::new(safe_top, safe_right, safe_bottom, safe_left),
            corner_safe_area: DisplaySafeArea::new(
                corner_top,
                corner_right,
                corner_bottom,
                corner_left,
            ),
            occlusion_rects: unsafe { read_rect_slice(occlusion_xywh, occlusion_count) },
            division_rects: unsafe { read_rect_slice(division_xywh, division_count) },
        };
        let eff = metrics.effective_safe_area();
        h.host.set_display_metrics(metrics);
        h.host.update_entity(&h.view, |v, vcx| {
            v.safe_area = SafeAreaInsets::new(eff.top, eff.right, eff.bottom, eff.left);
            vcx.notify();
        });
        0
    }))
    .unwrap_or(-1)
}

/// `phase`: 0 = Down, 1 = Move, 2 = Up, 3 = Cancelled.
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_pointer(
    handle: *mut OpenLarkMobileHandle,
    phase: u32,
    x: f32,
    y: f32,
) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        let pos = Point2D::new(x, y);
        let touch_phase = match phase {
            0 => TouchPhase::Began,
            1 => TouchPhase::Moved,
            2 => TouchPhase::Ended,
            _ => TouchPhase::Cancelled,
        };
        let handled = h.host.touch_event(touch_phase, pos);
        if handled { 1 } else { 0 }
    }))
    .unwrap_or(-1)
}

/// Dispatch a scroll / wheel delta at logical point `(x, y)`.
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_scroll(
    handle: *mut OpenLarkMobileHandle,
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        if h.host
            .scroll_wheel(Point2D::new(x, y), dx, dy, Modifiers::empty())
        {
            1
        } else {
            0
        }
    }))
    .unwrap_or(-1)
}

/// Dispatch a named key press (UTF-8 key name, e.g. `"Enter"`).
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
/// `key_utf8` must be null or point to a valid NUL-terminated C string that stays
/// alive for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_key(
    handle: *mut OpenLarkMobileHandle,
    key_utf8: *const c_char,
) -> i32 {
    if handle.is_null() || key_utf8.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        let Ok(s) = unsafe { CStr::from_ptr(key_utf8) }.to_str() else {
            return -1;
        };
        if h.host.key_down(s, Modifiers::empty(), false) {
            1
        } else {
            0
        }
    }))
    .unwrap_or(-1)
}

/// Insert committed UTF-8 text into the focused text input.
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
/// `text_utf8` must be null or point to a valid NUL-terminated C string that stays
/// alive for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_text_input(
    handle: *mut OpenLarkMobileHandle,
    text_utf8: *const c_char,
) -> i32 {
    if handle.is_null() || text_utf8.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        let Ok(s) = unsafe { CStr::from_ptr(text_utf8) }.to_str() else {
            return -1;
        };
        if h.host.text_input(s) {
            1
        } else {
            0
        }
    }))
    .unwrap_or(-1)
}

/// Dispatch a key press with modifier bitmask (`1=Shift`, `2=Control`, `4=Alt`, `8=Meta`).
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
/// `key_utf8` must be null or point to a valid NUL-terminated C string that stays
/// alive for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_key_event(
    handle: *mut OpenLarkMobileHandle,
    key_utf8: *const c_char,
    modifiers_mask: u32,
) -> i32 {
    if handle.is_null() || key_utf8.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        let Ok(s) = unsafe { CStr::from_ptr(key_utf8) }.to_str() else {
            return -1;
        };
        let mut mods = Modifiers::empty();
        if modifiers_mask & 1 != 0 {
            mods |= Modifiers::SHIFT;
        }
        if modifiers_mask & 2 != 0 {
            mods |= Modifiers::CONTROL;
        }
        if modifiers_mask & 4 != 0 {
            mods |= Modifiers::ALT;
        }
        if modifiers_mask & 8 != 0 {
            mods |= Modifiers::META;
        }
        if h.host.key_down(s, mods, false) {
            1
        } else {
            0
        }
    }))
    .unwrap_or(-1)
}

/// Returns `1` when the currently focused element accepts text input (`TextInput`,
/// `MultilineTextInput`, or `SearchBox`), or `0` otherwise.
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_wants_text_input(
    handle: *mut OpenLarkMobileHandle,
) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &*handle };
        if h.host.wants_text_input() { 1 } else { 0 }
    }))
    .unwrap_or(-1)
}

/// Writes `[x, y, width, height]` of the active text caret (in logical points) into `out_xywh`
/// and returns `1`, or returns `0` when no text cursor/entry is active (`-1` on null pointers).
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
/// `out_xywh` must be null or point to at least 4 writable, properly aligned `f32`s.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_ime_cursor_rect(
    handle: *mut OpenLarkMobileHandle,
    out_xywh: *mut f32,
) -> i32 {
    if handle.is_null() || out_xywh.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &*handle };
        let Some(r) = h.host.ime_cursor_rect() else {
            return 0;
        };
        let dst = unsafe { std::slice::from_raw_parts_mut(out_xywh, 4) };
        dst[0] = r.origin.x;
        dst[1] = r.origin.y;
        dst[2] = r.size.x;
        dst[3] = r.size.y;
        1
    }))
    .unwrap_or(-1)
}

/// Update active inline IME preedit / marked composition text (`NULL` or `""` clears).
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
/// `text_utf8` must be null or point to a valid NUL-terminated C string that stays
/// alive for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_set_preedit(
    handle: *mut OpenLarkMobileHandle,
    text_utf8: *const c_char,
) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        let pre = if text_utf8.is_null() {
            None
        } else {
            let Ok(s) = unsafe { CStr::from_ptr(text_utf8) }.to_str() else {
                return -1;
            };
            (!s.is_empty()).then(|| s.to_string())
        };
        h.host.set_ime_preedit(pre);
        0
    }))
    .unwrap_or(-1)
}

/// Switch the active OpenLark module by slug (e.g. `"docs"`, `"sheets"`).
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
/// `slug_utf8` must be null or point to a valid NUL-terminated C string that stays
/// alive for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_switch_module(
    handle: *mut OpenLarkMobileHandle,
    slug_utf8: *const c_char,
) -> i32 {
    if handle.is_null() || slug_utf8.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        let Ok(s) = unsafe { CStr::from_ptr(slug_utf8) }.to_str() else {
            return -1;
        };
        if let Some(m) = NavModule::from_slug(s) {
            h.host.update_entity(&h.view, |v, vcx| {
                v.switch_module(m);
                vcx.notify();
            });
            0
        } else {
            -1
        }
    }))
    .unwrap_or(-1)
}

/// Connect the mobile host to an OpenLark server URL for live sync.
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
/// `url_utf8` must be null or point to a valid NUL-terminated C string that stays
/// alive for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_connect_server(
    handle: *mut OpenLarkMobileHandle,
    url_utf8: *const c_char,
) -> i32 {
    if handle.is_null() || url_utf8.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        let Ok(url) = unsafe { CStr::from_ptr(url_utf8) }.to_str() else {
            return -1;
        };
        let mut connected = false;
        h.host.update_entity(&h.view, |v, vcx| {
            v.connect_server(url, vcx);
            connected = v.server_connected;
            vcx.notify();
        });
        if connected { 0 } else { -1 }
    }))
    .unwrap_or(-1)
}

/// Pump pending realtime sync messages into the view.
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_poll_sync(handle: *mut OpenLarkMobileHandle) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        let mut changed = false;
        h.host.update_entity(&h.view, |v, vcx| {
            changed = v.poll_remote_sync(vcx);
        });
        if changed { 1 } else { 0 }
    }))
    .unwrap_or(-1)
}

/// Lay out and render one frame to the attached surface.
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_render_frame(handle: *mut OpenLarkMobileHandle) -> i32 {
    if handle.is_null() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let h = unsafe { &mut *handle };
        h.host.update_entity(&h.view, |v, vcx| {
            v.poll_remote_sync(vcx);
        });
        if h.host.is_surface_attached() {
            match h.host.present_surface_frame(|| {}) {
                Ok(_) => 0,
                Err(err) => {
                    eprintln!("[openlark-mobile] present_surface_frame failed: {err}");
                    -1
                }
            }
        } else if h.host.render_scene().is_ok() {
            0
        } else {
            -1
        }
    }))
    .unwrap_or(-1)
}

/// Destroy a mobile host instance created by `openlark_mobile_create`.
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `openlark_mobile_create` that
/// has not yet been passed to `openlark_mobile_destroy`, and must not be used
/// concurrently from another thread.
/// After this call the pointer is dangling and must not be used again.
#[no_mangle]
pub unsafe extern "C" fn openlark_mobile_destroy(handle: *mut OpenLarkMobileHandle) {
    if !handle.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let mut boxed = unsafe { Box::from_raw(handle) };
            boxed.host.detach_surface();
        }));
    }
}
