#![cfg(target_arch = "wasm32")]

use std::ptr::NonNull;

use jian_gpu::raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, WebCanvasWindowHandle, WebDisplayHandle,
};
use jian_gpu::{GpuConfig, PhysicalSize};
use jian_platform::SafeAreaInsets;
use jian_ui::{Color, Entity, Modifiers, MouseButton, Point2D, WgpuWindowHost};
use openlark_core::model::{NavModule, WorkspaceSnapshot};
use openlark_ui::OpenLarkAppView;
use serde_json::json;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlCanvasElement;

#[wasm_bindgen]
pub struct OpenLarkWebHost {
    host: WgpuWindowHost,
    view: Entity<OpenLarkAppView>,
    baseline: WorkspaceSnapshot,
    pending: Option<WorkspaceSnapshot>,
    canvas: Box<HtmlCanvasElement>,
    dpr: f32,
}

// Browsers cannot enumerate the system fonts used by native Jian hosts.
#[wasm_bindgen]
pub fn register_openlark_font(bytes: Vec<u8>) -> Result<(), JsValue> {
    jian_text::register_imported_font(bytes)
        .map(|_| ())
        .map_err(|err| JsValue::from_str(&err.to_string()))
}

#[wasm_bindgen]
pub async fn start_openlark_web(
    canvas_id: String,
    origin: String,
    saved: Option<String>,
    account_name: String,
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

    let canvas = Box::new(canvas);
    let value: &JsValue = canvas.as_ref().as_ref();
    let wh = RawWindowHandle::WebCanvas(WebCanvasWindowHandle::new(NonNull::from(value).cast()));
    let dh = RawDisplayHandle::Web(WebDisplayHandle::new());
    let cfg = GpuConfig {
        label: "openlark-web".to_string(),
        ..GpuConfig::default()
    };
    // SAFETY: The boxed JS handle stays at a stable address until after the
    // host (the first field) drops its surface. The Web display owns no data.
    // Adapter selection needs the actual canvas for the WebGL2 fallback.
    let mut host = unsafe {
        WgpuWindowHost::new_with_raw_surface_async(
            cfg,
            wh,
            dh,
            PhysicalSize::new(phys_w, phys_h),
            dpr,
        )
        .await
    }
    .map_err(|err| JsValue::from_str(&err.to_string()))?;
    host.set_clear_color(Color::WHITE);
    host.bind_keys(OpenLarkAppView::default_keybindings());

    let saved = if let Some(text) = saved {
        Some(
            serde_json::from_str::<WorkspaceSnapshot>(&text)
                .map_err(|_| JsValue::from_str("invalid saved workspace"))?,
        )
    } else {
        None
    };
    let snapshot = openlark_core::hosted::workspace(
        saved,
        account_name,
        js_sys::Date::new_0().to_iso_string().into(),
    );
    let view = OpenLarkAppView::spawn_initial(host.app_mut(), Some(origin), Some(snapshot.clone()));
    host.mount_root_view(&view);

    Ok(OpenLarkWebHost {
        host,
        view,
        baseline: snapshot,
        pending: None,
        canvas,
        dpr,
    })
}

fn normalize_web_key(key: &str, mods: Modifiers) -> Option<String> {
    match key {
        "Enter" => Some("enter".to_string()),
        "Backspace" => Some("backspace".to_string()),
        "Delete" => Some("delete".to_string()),
        "Escape" => Some("escape".to_string()),
        "Tab" => Some("tab".to_string()),
        " " | "Spacebar" => Some(" ".to_string()),
        "Home" => Some("home".to_string()),
        "End" => Some("end".to_string()),
        "ArrowLeft" => Some("arrowleft".to_string()),
        "ArrowRight" => Some("arrowright".to_string()),
        "ArrowUp" => Some("arrowup".to_string()),
        "ArrowDown" => Some("arrowdown".to_string()),
        "Shift" | "Control" | "Alt" | "Meta" | "CapsLock" | "Dead" | "Process" | "Unidentified" => {
            None
        }
        other => {
            if mods.intersects(Modifiers::CONTROL | Modifiers::META | Modifiers::ALT)
                && other.chars().count() == 1
            {
                Some(other.to_ascii_lowercase())
            } else {
                Some(other.to_string())
            }
        }
    }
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
        self.host.mouse_move(Point2D::new(x, y), Modifiers::empty());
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
        if let Some(norm) = normalize_web_key(&key, Modifiers::empty()) {
            self.host.key_down(&norm, Modifiers::empty(), false);
        }
    }

    pub fn on_key_event(&mut self, key: String, shift: bool, ctrl: bool, alt: bool, meta: bool) {
        let mut mods = Modifiers::empty();
        if shift {
            mods |= Modifiers::SHIFT;
        }
        if ctrl {
            mods |= Modifiers::CONTROL;
        }
        if alt {
            mods |= Modifiers::ALT;
        }
        if meta {
            mods |= Modifiers::META;
        }
        if key.eq_ignore_ascii_case("escape") && self.host.read_entity(&self.view, |v|v.workbench.open){
            self.host.update_entity(&self.view, |v,c|v.close_project(c));
            return
        }
        if (ctrl||meta)&&shift&&(key.eq_ignore_ascii_case("p")||key.eq_ignore_ascii_case("j")){
            self.host.update_entity(&self.view,|v,c|{
                if key.eq_ignore_ascii_case("p"){v.go_project("palette",c)}
                else{openlark_ui::workbench::vault::capture(v,c)}
            });
            return
        }
        if let Some(norm) = normalize_web_key(&key, mods) {
            self.host.key_down(&norm, mods, false);
        }
    }

    pub fn on_text_input(&mut self, text: String) {
        if !text.is_empty() {
            let _ = self.host.text_input(&text);
        }
    }

    pub fn set_preedit(&mut self, text: String) {
        let pre = (!text.is_empty()).then_some(text);
        self.host.set_ime_preedit(pre);
    }

    pub fn wants_text_input(&self) -> bool {
        self.host.wants_text_input()
    }

    pub fn ime_cursor_rect(&self) -> Option<Vec<f32>> {
        let r = self.host.ime_cursor_rect()?;
        Some(vec![r.origin.x, r.origin.y, r.size.x, r.size.y])
    }

    pub fn project_quota(&mut self, used: f64, limit: f64) {
        self.host.update_entity(&self.view, |v, cx| {
            let valid = limit.is_finite() && limit > 0. && used.is_finite() && used >= 0.;
            v.hosted.used = if valid { used as u64 } else { 0 };
            v.hosted.limit = if valid { limit as u64 } else { 0 };
            v.workbench.remaining = valid.then(|| v.hosted.limit.saturating_sub(v.hosted.used));
            cx.notify();
        });
    }

    pub fn take_project(&mut self) -> Option<String> {
        self.host.update_entity(&self.view, |v, _| {
            let job = v.workbench.take()?;
            serde_json::to_string(&job).ok()
        })
    }

    pub fn finish_project(&mut self, id: f64, payload: &str) {
        let parsed = serde_json::from_str::<serde_json::Value>(payload);
        let result = match parsed {
            Ok(mut data) if data.get("ok").is_some() => Ok(data["ok"].take()),
            Ok(data) => Err(data["error"].as_str().unwrap_or("Invalid response").to_owned()),
            _ => Err("Invalid browser response".to_owned()),
        };
        self.host.update_entity(&self.view, |v,c|v.finish_project(id as u64, result, c));
    }

    pub fn project_drop(&mut self, payload: &str) {
        self.host.update_entity(&self.view, |v, c| {
            if v.workbench.busy {return}
            v.go_project("formats",c);
            let result=serde_json::from_str(payload).map_err(|_|"Invalid drop".into());
            openlark_ui::workbench::formats::finish(v,"drop",result,c)
        });
    }

    pub fn project_paste(&mut self, value:&str)->bool{
        let focus=self.host.window().focused();
        self.host.update_entity(&self.view,|v,c|{
            if v.workbench.paste(focus,value){c.notify();true}else{false}
        })
    }


    pub fn take_feedback(&mut self) -> Option<String> {
        self.host.update_entity(&self.view, |v, _| v.take_feedback())
    }

    pub fn finish_feedback(&mut self, status: u16) {
        self.host.update_entity(&self.view, |v, cx| v.finish_feedback(status, cx));
    }

    pub fn take_web_action(&mut self) -> Option<String> {
        self.host.update_entity(&self.view, |v, _| {
            if v.admin_extras.upload_drawer_open {
                v.admin_extras.upload_drawer_open = false;
                return Some("files".to_string());
            }
            v.web_action.take().map(str::to_string)
        })
    }

    pub fn poll_sync(&mut self) -> u32 {
        let mut count = 0u32;
        self.host.update_entity(&self.view, |v, vcx| {
            count = v.poll_remote_sync_count(vcx);
            if v.project_tick(vcx) {count=count.saturating_add(1)}
        });
        count
    }

    pub fn is_connected(&self) -> bool {
        self.host
            .read_entity(&self.view, |v| v.web_storage || v.server_connected)
    }

    pub fn sync_status(&self) -> String {
        self.host
            .read_entity(&self.view, |v| v.live_sync_status.clone())
    }

    pub fn dirty(&self)->bool{
        self.host.read_entity(&self.view,|v|v.snapshot!=self.baseline)
    }
    pub fn start_save(&mut self,revision:f64)->Result<String,JsValue>{
        let current=self.host.read_entity(&self.view,|v|v.snapshot.clone());
        let revision=revision as u64;
        let msg=if revision==0{
            serde_json::to_string(&json!({"revision":0,"snapshot":current}))
        }else{
            serde_json::to_string(&openlark_core::cloud_changes::Delta::between(revision,&self.baseline,&current))
        }.map_err(|_|JsValue::from_str("invalid change"))?;
        self.pending=Some(current);
        Ok(msg)
    }
    pub fn confirm_save(&mut self){
        if let Some(saved)=self.pending.take(){self.baseline=saved}
    }
    pub fn saved_json(&self)->Result<String,JsValue>{
        serde_json::to_string(&self.baseline).map_err(|_|JsValue::from_str("invalid baseline"))
    }
    pub fn rebase(&mut self,remote:&str)->i32{
        let Ok(server)=serde_json::from_str::<WorkspaceSnapshot>(remote) else{return -1};
        let count=self.host.update_entity(&self.view,|v,cx|v.integrate_cloud(&self.baseline,&server,cx));
        if let Some(n)=count{self.baseline=server;self.pending=None;n as i32}else{-1}
    }
    pub fn recover(&mut self,old:&str,edited:&str)->bool{
        let (Ok(base),Ok(local))=(serde_json::from_str::<WorkspaceSnapshot>(old),serde_json::from_str::<WorkspaceSnapshot>(edited)) else{return false};
        self.host.update_entity(&self.view,|v,cx|{
            let previous=std::mem::replace(&mut v.snapshot,local);
            if v.integrate_cloud(&base,&previous,cx).is_some(){true}else{v.snapshot=previous;false}
        })
    }
    pub fn save_status(&mut self,label:String){
        self.host.update_entity(&self.view,|v,cx|{v.live_sync_status=label;cx.notify()})
    }
    pub fn take_link(&mut self)->Option<String>{
        self.host.update_entity(&self.view,|v,_|v.take_link_action())
    }
    pub fn finish_link(&mut self,id:f64,response:&str){
        self.host.update_entity(&self.view,|v,cx|v.finish_link(id as u64,response,cx))
    }
    pub fn evidence(&mut self,id:f64,locator:&str){
        self.host.update_entity(&self.view,|v,cx|v.visit_evidence(id as u64,locator,cx))
    }
    pub fn workspace_json(&self) -> Result<String, JsValue> {
        self.host.read_entity(&self.view, |v| {
            serde_json::to_string(&v.snapshot)
                .map_err(|_| JsValue::from_str("could not serialize workspace"))
        })
    }

    pub fn export_active_json(&self) -> String {
        self.host.read_entity(&self.view, |v| {
            let payload = match v.active_module {
                NavModule::Doc => {
                    let meta = v.snapshot.docs.iter().find(|d| d.id == v.active_doc_id);
                    let content = v
                        .snapshot
                        .doc_contents
                        .iter()
                        .find(|c| c.doc_id == v.active_doc_id);
                    json!({
                        "module": "doc",
                        "docId": v.active_doc_id,
                        "meta": meta,
                        "content": content,
                    })
                }
                NavModule::Sheet => {
                    let wb = v
                        .snapshot
                        .sheets
                        .iter()
                        .find(|s| s.doc_id == v.active_sheet_doc_id);
                    json!({
                        "module": "sheet",
                        "docId": v.active_sheet_doc_id,
                        "activeTabIdx": v.active_sheet_tab_idx,
                        "workbook": wb,
                    })
                }
                NavModule::Base => {
                    let table = v
                        .snapshot
                        .bases
                        .iter()
                        .find(|b| b.doc_id == v.active_base_doc_id);
                    json!({
                        "module": "base",
                        "docId": v.active_base_doc_id,
                        "table": table,
                    })
                }
                NavModule::Slides => {
                    let deck = v
                        .snapshot
                        .slides
                        .iter()
                        .find(|s| s.doc_id == v.active_slides_doc_id);
                    json!({
                        "module": "slides",
                        "docId": v.active_slides_doc_id,
                        "activeSlideIdx": v.active_slide_idx,
                        "deck": deck,
                    })
                }
                NavModule::Whiteboard => {
                    let board = v
                        .snapshot
                        .boards
                        .iter()
                        .find(|b| b.doc_id == v.active_board_doc_id);
                    json!({
                        "module": "board",
                        "docId": v.active_board_doc_id,
                        "board": board,
                    })
                }
                other => json!({
                    "module": other.slug(),
                    "snapshot": v.snapshot,
                }),
            };

            let envelope = json!({
                "serverConnected": v.web_storage || v.server_connected,
                "serverUrl": v.server_url,
                "syncStatus": v.live_sync_status,
                "remotePeers": v.remote_peers,
                "active": payload,
            });
            serde_json::to_string_pretty(&envelope).unwrap_or_else(|_| "{}".to_string())
        })
    }

    /// Apply a selection made on the lightweight, authenticated Web home.
    /// Resolve IDs against the current snapshot, never against a row index.
    pub fn launch(&mut self, action: &str, value: &str) -> bool {
        use openlark_ui::{app_view::WikiTab, views::settings::SettingsPage};
        self.host.update_entity(&self.view, |v, cx| {
            match action {
                "open" | "share" | "rename" | "copy" => {
                    let Ok(id) = value.parse::<u64>() else {
                        return false;
                    };
                    if !v.snapshot.docs.iter().any(|d| d.id == id && !d.trashed) {
                        return false;
                    }
                    match action {
                        "rename" => v.open_rename_dialog(id, cx),
                        "copy" => v.duplicate_doc(id, cx),
                        _ => {
                            v.open_doc(id, cx);
                            v.share_drawer_open = action == "share";
                        }
                    }
                }
                "create"
                    if matches!(
                        value,
                        "doc" | "sheet" | "base" | "slides" | "board" | "folder"
                    ) =>
                {
                    v.create_new_item("", value, cx);
                    if value == "folder" {
                        v.switch_module(NavModule::Drive);
                    }
                }
                "module" => {
                    let Some(module) = NavModule::from_slug(value) else {
                        return false;
                    };
                    v.switch_module(module);
                }
                "projects" if value=="capture"=> openlark_ui::workbench::vault::capture(v,cx),
                "projects" => v.go_project(value,cx),
                "templates" => v.template_dialog_open = true,
                "ask" => v.workspace_ai_open = true,
                "theme" => v.cycle_theme(),
                "spaces" => v.account_menu_open = true,
                "memory" => {
                    v.wiki_tab = if v.snapshot.noema.pending_candidate_count() > 0 {
                        WikiTab::Hippocampus
                    } else {
                        WikiTab::Cortex
                    };
                    v.switch_module(NavModule::Wiki);
                }
                "settings" => v.open_settings(
                    match value {
                        "connection" => SettingsPage::Connection,
                        "account" => SettingsPage::Account,
                        _ => SettingsPage::General,
                    },
                    cx,
                ),
                _ => return false,
            }
            cx.notify();
            true
        })
    }

    /// The JS scheduler loads this view's render functions before presenting it.
    pub fn view_key(&self) -> String {
        self.host
            .read_entity(&self.view, |v| if v.workbench.open { "projects".to_owned() } else { v.active_module.slug().to_owned() })
    }

    pub fn language(&self) -> String {
        self.host.read_entity(&self.view, |v| v.admin_extras.locale.code().into())
    }

    pub fn set_language(&mut self,code:&str) {
        if let Some(locale)=openlark_ui::i18n::Locale::from_code(code){
            self.host.update_entity(&self.view, |v,cx|{ v.admin_extras.locale=locale;cx.notify() });
        }
    }

    #[cfg(feature = "ui-probes")]
    pub fn workbench_bounds(&self, name: &str) -> Option<Vec<f32>> {
        if !self.host.read_entity(&self.view, |v| v.workbench.open) {
            return None;
        }
        let rect = self.host.window().element_bounds(&name.to_owned().into())?;
        Some(vec![rect.origin.x, rect.origin.y, rect.size.x, rect.size.y])
    }

    /// CSS-pixel anchors for the profile and avatars, including compact layouts.
    pub fn web_anchor(&self, name: &str) -> Option<Vec<f32>> {
        if matches!(name, "cloudControls" | "signOut" | "settings" | "account" | "settingsHeader")
            && !self.host.read_entity(&self.view, |v| v.admin_extras.settings.is_some()) {
            return None;
        }
        let id = match name {
            "sidebar" => "sb-user-av",
            "header" => "hdr-peer-self",
            "settings" => "settings-avatar",
            "account" => "web-account-panel",
            "settingsHeader" => "settings-header",
            "cloudControls" => "web-cloud-controls",
            "signOut" => "settings-sign-out",
            _ => return None,
        };
        let rect = self.host.window().element_bounds(&id.into())?;
        Some(vec![rect.origin.x, rect.origin.y, rect.size.x, rect.size.y])
    }

    pub fn dark_mode(&self) -> bool {
        use jian_kit::ThemeMode;
        self.host.read_entity(&self.view, |v| {
            matches!(v.theme_mode, ThemeMode::Dark | ThemeMode::HighContrastDark)
        })
    }

    pub fn switch_module(&mut self, slug: String) {
        if slug == "projects" {
            self.host.update_entity(&self.view, |v, cx| v.go_project(v.workbench.section, cx));
        } else if let Some(m) = NavModule::from_slug(&slug) {
            self.host.update_entity(&self.view, |v, vcx| {
                v.close_project(vcx);
                v.switch_module(m);
                vcx.notify();
            });
        }
    }

    pub fn render_frame(&mut self) -> bool {
        self.host.update_entity(&self.view, |v, vcx| {
            v.poll_remote_sync(vcx);
        });
        if self.host.is_surface_attached() {
            self.host.present_surface_frame(|| {}).is_ok()
        } else {
            self.host.render_scene().is_ok()
        }
    }
}
