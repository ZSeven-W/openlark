#![cfg(target_arch = "wasm32")]

use std::ffi::c_void;
use std::ptr::NonNull;

use jian_gpu::raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, WebCanvasWindowHandle, WebDisplayHandle,
};
use jian_gpu::{GpuConfig, PhysicalSize};
use jian_platform::SafeAreaInsets;
use jian_ui::{Color, Entity, Modifiers, MouseButton, Point2D, WgpuWindowHost};
use openlark_core::model::NavModule;
use openlark_ui::OpenLarkAppView;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlCanvasElement;

#[wasm_bindgen]
pub struct OpenLarkWebHost {
    host: WgpuWindowHost,
    view: Entity<OpenLarkAppView>,
    canvas: HtmlCanvasElement,
    dpr: f32,
}

#[wasm_bindgen]
pub async fn start_openlark_web(
    canvas_id: String,
    server_url: Option<String>,
) -> Result<OpenLarkWebHost, JsValue> {
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("missing window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("missing document"))?;
    let el = document
        .get_element_by_id(&canvas_id)
        .ok_or_else(|| JsValue::from_str("canvas element not found"))?;
    let canvas: HtmlCanvasElement = el
        .dyn_into::<HtmlCanvasElement>()
        .map_err(|_| JsValue::from_str("element is not an HtmlCanvasElement"))?;

    let dpr = window.device_pixel_ratio().max(1.0) as f32;
    let phys_w = canvas.width().max(320);
    let phys_h = canvas.height().max(480);

    let mut cfg = GpuConfig::default();
    cfg.label = "openlark-web".to_string();
    let mut host = match WgpuWindowHost::new_async(cfg, phys_w, phys_h, dpr).await {
        Ok(h) => h,
        Err(_) => WgpuWindowHost::new_scene_only(phys_w, phys_h, dpr),
    };
    host.set_clear_color(Color::WHITE);
    host.bind_keys(OpenLarkAppView::default_keybindings());

    let view = OpenLarkAppView::spawn(host.app_mut(), server_url);
    host.mount_root_view(&view);

    if host.is_gpu_ready() {
        let ptr = (&canvas as *const HtmlCanvasElement) as *mut c_void;
        if let Some(nn) = NonNull::new(ptr) {
            let wh = RawWindowHandle::WebCanvas(WebCanvasWindowHandle::new(nn));
            let dh = RawDisplayHandle::Web(WebDisplayHandle::new());
            let _ =
                unsafe { host.attach_surface(wh, dh, PhysicalSize::new(phys_w, phys_h), dpr) };
        }
    }

    Ok(OpenLarkWebHost {
        host,
        view,
        canvas,
        dpr,
    })
}

#[wasm_bindgen]
impl OpenLarkWebHost {
    pub fn resize(&mut self, css_width: f32, css_height: f32, dpr: f32) {
        self.dpr = dpr.max(1.0);
        let pw = (css_width * self.dpr).round().max(1.0) as u32;
        let ph = (css_height * self.dpr).round().max(1.0) as u32;
        self.canvas.set_width(pw);
        self.canvas.set_height(ph);
        crate::apply_viewport_metrics(
            &mut self.host,
            &self.view,
            pw,
            ph,
            self.dpr,
            SafeAreaInsets::default(),
        );
    }

    pub fn on_pointer_down(&mut self, x: f32, y: f32) {
        self.host
            .mouse_down(Point2D::new(x, y), MouseButton::Left, Modifiers::empty(), 1);
    }

    pub fn on_pointer_move(&mut self, x: f32, y: f32) {
        self.host
            .mouse_move(Point2D::new(x, y), Modifiers::empty());
    }

    pub fn on_pointer_up(&mut self, x: f32, y: f32) {
        self.host
            .mouse_up(Point2D::new(x, y), MouseButton::Left, Modifiers::empty());
    }

    pub fn on_wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) {
        self.host
            .scroll_wheel(Point2D::new(x, y), dx, dy, Modifiers::empty());
    }

    pub fn on_key_down(&mut self, key: String) {
        self.host.key_down(&key, Modifiers::empty(), false);
    }

    pub fn switch_module(&mut self, slug: String) {
        if let Some(m) = NavModule::from_slug(&slug) {
            self.host.update_entity(&self.view, |v, vcx| {
                v.switch_module(m);
                vcx.notify();
            });
        }
    }

    pub fn render_frame(&mut self) -> bool {
        if self.host.is_surface_attached() {
            self.host.present_surface_frame(|| {}).is_ok()
        } else {
            self.host.render_scene().is_ok()
        }
    }
}
