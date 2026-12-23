#![cfg(all(target_arch = "wasm32", feature = "wasm-http"))]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use thiserror::Error;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{Headers, Request, RequestCredentials, RequestInit, RequestMode, Response};

use crate::grid_write::{GridState, GridWrite, GridWriteError};
use crate::model::*;
use crate::openpencil::{
    DesignAiGenerateRequest, DesignAiGenerateResponse, DesignCodeResponse, DesignEmbedResponse,
    DesignLintResponse, DesignRecord, DesignSummary, DesignTemplateInfo, DesignVersionSummary,
    HarnessConfigUpdate, HarnessConfigView,
};

#[derive(Debug, Error)]
pub enum WasmClientError {
    #[error("Browser fetch failed: {0}")]
    Js(String),
    #[error("JSON decode error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Server returned status {status}: {body}")]
    Api { status: u16, body: String },
}

pub type WasmClientResult<T> = Result<T, WasmClientError>;

fn js_err(v: JsValue) -> WasmClientError {
    if let Some(s) = v.as_string() {
        return WasmClientError::Js(s);
    }
    if let Ok(js_str) = js_sys::JSON::stringify(&v) {
        if let Some(s) = js_str.as_string() {
            if !s.is_empty() && s != "{}" {
                return WasmClientError::Js(s);
            }
        }
    }
    WasmClientError::Js(format!("{v:?}"))
}

/// Async browser `fetch()` HTTP client talking to `openlark-server`.
#[derive(Debug, Clone)]
pub struct OpenLarkHttpClient {
    base_url: String,
    bearer_token: Option<String>,
    include_credentials: bool,
}

impl OpenLarkHttpClient {
    pub fn new(base_url: impl Into<String>) -> WasmClientResult<Self> {
        let base_url = base_url.into().trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            return Err(WasmClientError::Js("empty server base_url".to_string()));
        }
        Ok(Self {
            base_url,
            bearer_token: None,
            include_credentials: true,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn bearer_token(&self) -> Option<&str> {
        self.bearer_token.as_deref()
    }

    pub fn set_bearer_token(&mut self, token: Option<String>) {
        self.bearer_token = token;
    }

    pub fn set_include_credentials(&mut self, include: bool) {
        self.include_credentials = include;
    }

    fn url(&self, path: &str) -> String {
        if path.starts_with('/') {
            format!("{}{}", self.base_url, path)
        } else {
            format!("{}/{}", self.base_url, path)
        }
    }

    async fn send_text(
        &self,
        method: &str,
        path: &str,
        body: Option<String>,
    ) -> WasmClientResult<String> {
        let window = web_sys::window()
            .ok_or_else(|| WasmClientError::Js("missing browser Window".to_string()))?;

        let headers = Headers::new().map_err(js_err)?;
        headers
            .set("Accept", "application/json")
            .map_err(js_err)?;
        if body.is_some() {
            headers
                .set("Content-Type", "application/json")
                .map_err(js_err)?;
        }
        if let Some(tok) = &self.bearer_token {
            headers
                .set("Authorization", &format!("Bearer {tok}"))
                .map_err(js_err)?;
        }

        let opts = RequestInit::new();
        opts.set_method(method);
        opts.set_mode(RequestMode::Cors);
        if self.include_credentials {
            opts.set_credentials(RequestCredentials::Include);
        }
        opts.set_headers(&headers.into());
        if let Some(body_str) = body {
            opts.set_body(&JsValue::from_str(&body_str));
        }

        let request = Request::new_with_str_and_init(&self.url(path), &opts).map_err(js_err)?;
        let resp_val = JsFuture::from(window.fetch_with_request(&request))
            .await
            .map_err(js_err)?;
        let resp: Response = resp_val.dyn_into().map_err(js_err)?;
        let status = resp.status();

        let text_promise = resp.text().map_err(js_err)?;
        let text_val = JsFuture::from(text_promise).await.map_err(js_err)?;
        let text = text_val.as_string().unwrap_or_default();

        if !resp.ok() {
            return Err(WasmClientError::Api { status, body: text });
        }
        Ok(text)
    }

    async fn send_json<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Option<String>,
    ) -> WasmClientResult<T> {
        let text = self.send_text(method, path, body).await?;
        if text.trim().is_empty() {
            return Ok(serde_json::from_str("null")?);
        }
        Ok(serde_json::from_str::<T>(&text)?)
    }

    async fn send_value(
        &self,
        method: &str,
        path: &str,
        body: Option<String>,
    ) -> WasmClientResult<Value> {
        let text = self.send_text(method, path, body).await?;
        if text.trim().is_empty() {
            return Ok(json!({ "ok": true }));
        }
        Ok(serde_json::from_str::<Value>(&text)?)
    }

    async fn get_json<T: DeserializeOwned>(&self, path: &str) -> WasmClientResult<T> {
        self.send_json("GET", path, None).await
    }

    async fn post_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> WasmClientResult<T> {
        let payload = serde_json::to_string(body)?;
        self.send_json("POST", path, Some(payload)).await
    }

    async fn put_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> WasmClientResult<T> {
        let payload = serde_json::to_string(body)?;
        self.send_json("PUT", path, Some(payload)).await
    }

    async fn patch_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> WasmClientResult<T> {
        let payload = serde_json::to_string(body)?;
        self.send_json("PATCH", path, Some(payload)).await
    }

    async fn delete_json<T: DeserializeOwned>(&self, path: &str) -> WasmClientResult<T> {
        self.send_json("DELETE", path, None).await
    }

    // -----------------------------------------------------------------------
    // Raw JSON helpers
    // -----------------------------------------------------------------------

    pub async fn get_raw(&self, path: &str) -> WasmClientResult<Value> {
        self.send_value("GET", path, None).await
    }

    pub async fn post_raw(&self, path: &str, body: &Value) -> WasmClientResult<Value> {
        let payload = serde_json::to_string(body)?;
        self.send_value("POST", path, Some(payload)).await
    }

    pub async fn put_raw(&self, path: &str, body: &Value) -> WasmClientResult<Value> {
        let payload = serde_json::to_string(body)?;
        self.send_value("PUT", path, Some(payload)).await
    }

    pub async fn patch_raw(&self, path: &str, body: &Value) -> WasmClientResult<Value> {
        let payload = serde_json::to_string(body)?;
        self.send_value("PATCH", path, Some(payload)).await
    }

    pub async fn delete_raw(&self, path: &str) -> WasmClientResult<Value> {
        self.send_value("DELETE", path, None).await
    }

    // -----------------------------------------------------------------------
    // Core Workspace, Auth, Docs, Sheets, Base, Slides, Boards & AI API
    // -----------------------------------------------------------------------

    pub async fn health(&self) -> WasmClientResult<Value> {
        self.get_json("/healthz").await
    }

    pub async fn login(&mut self, email: &str, password: &str) -> WasmClientResult<MeResponse> {
        let me: MeResponse = self
            .post_json(
                "/api/auth/login",
                &AuthCredentials {
                    email: email.to_string(),
                    password: password.to_string(),
                    name: None,
                },
            )
            .await?;
        if let Some(tok) = &me.token {
            self.bearer_token = Some(tok.clone());
        }
        Ok(me)
    }

    pub async fn register(
        &mut self,
        email: &str,
        password: &str,
        name: Option<&str>,
    ) -> WasmClientResult<MeResponse> {
        let me: MeResponse = self
            .post_json(
                "/api/auth/register",
                &AuthCredentials {
                    email: email.to_string(),
                    password: password.to_string(),
                    name: name.map(str::to_string),
                },
            )
            .await?;
        if let Some(tok) = &me.token {
            self.bearer_token = Some(tok.clone());
        }
        Ok(me)
    }

    pub async fn logout(&mut self) -> WasmClientResult<()> {
        let _ = self.post_raw("/api/auth/logout", &json!({})).await?;
        self.bearer_token = None;
        Ok(())
    }

    pub async fn me(&self) -> WasmClientResult<MeResponse> {
        self.get_json("/api/me").await
    }

    pub async fn snapshot(&self) -> WasmClientResult<WorkspaceSnapshot> {
        self.get_json("/api/snapshot").await
    }

    /// Bootstrap live workspace state: prefers `/api/snapshot` (openlark-server canonical)
    /// and falls back to `/api/workspace/bootstrap` if the server exposes the alternate route.
    pub async fn bootstrap(&self) -> WasmClientResult<WorkspaceSnapshot> {
        match self.snapshot().await {
            Ok(snap) => Ok(snap),
            Err(WasmClientError::Api { status: 404, .. }) => {
                self.get_json("/api/workspace/bootstrap").await
            }
            Err(err) => Err(err),
        }
    }

    pub async fn list_docs(&self) -> WasmClientResult<Vec<DocMeta>> {
        let val = self.get_raw("/api/docs").await?;
        extract_vec(val, &["docs", "items"])
    }

    pub async fn get_doc(&self, doc_id: u64) -> WasmClientResult<DocMeta> {
        self.get_json(&format!("/api/docs/{doc_id}")).await
    }

    pub async fn create_doc(&self, req: &CreateDocRequest) -> WasmClientResult<DocMeta> {
        self.post_json("/api/docs", req).await
    }

    pub async fn save_doc_content(
        &self,
        doc_id: u64,
        markdown: &str,
    ) -> WasmClientResult<DocContent> {
        #[derive(Serialize)]
        struct Body<'a> {
            markdown: &'a str,
        }
        self.put_json(&format!("/api/docs/{doc_id}/content"), &Body { markdown })
            .await
    }

    pub async fn patch_doc(&self, doc_id: u64, patch: &Value) -> WasmClientResult<DocMeta> {
        self.patch_json(&format!("/api/docs/{doc_id}"), patch).await
    }

    pub async fn delete_doc(&self, doc_id: u64) -> WasmClientResult<()> {
        let _ = self.delete_raw(&format!("/api/docs/{doc_id}")).await?;
        Ok(())
    }

    pub async fn duplicate_doc(&self, doc_id: u64) -> WasmClientResult<DocMeta> {
        self.post_json(&format!("/api/docs/{doc_id}/duplicate"), &json!({}))
            .await
    }

    pub async fn trash_doc(&self, doc_id: u64) -> WasmClientResult<DocMeta> {
        self.post_json(&format!("/api/docs/{doc_id}/trash"), &json!({}))
            .await
    }

    pub async fn restore_doc(&self, doc_id: u64) -> WasmClientResult<DocMeta> {
        self.post_json(&format!("/api/docs/{doc_id}/restore"), &json!({}))
            .await
    }

    pub async fn star_doc(&self, doc_id: u64, starred: bool) -> WasmClientResult<DocMeta> {
        if starred {
            self.put_json(&format!("/api/docs/{doc_id}/star"), &json!({}))
                .await
        } else {
            self.delete_json(&format!("/api/docs/{doc_id}/star")).await
        }
    }

    pub async fn pin_doc(&self, doc_id: u64, pinned: bool) -> WasmClientResult<DocMeta> {
        if pinned {
            self.put_json(&format!("/api/docs/{doc_id}/pin"), &json!({}))
                .await
        } else {
            self.delete_json(&format!("/api/docs/{doc_id}/pin")).await
        }
    }

    pub async fn list_comments(&self, doc_id: u64) -> WasmClientResult<Vec<DocComment>> {
        let val = self.get_raw(&format!("/api/docs/{doc_id}/comments")).await?;
        extract_vec(val, &["comments", "items"])
    }

    pub async fn add_comment(&self, doc_id: u64, body: &str) -> WasmClientResult<DocComment> {
        self.post_json(
            &format!("/api/docs/{doc_id}/comments"),
            &json!({ "body": body }),
        )
        .await
    }

    pub async fn update_share_link(
        &self,
        doc_id: u64,
        link: &ShareLinkInfo,
    ) -> WasmClientResult<ShareLinkInfo> {
        self.put_json(&format!("/api/docs/{doc_id}/link"), link)
            .await
    }

    pub async fn get_sheet(&self, doc_id: u64) -> WasmClientResult<SheetWorkbook> {
        self.get_json(&format!("/api/sheets/{doc_id}")).await
    }

    pub async fn create_worksheet(
        &self,
        doc_id: u64,
        title: &str,
    ) -> WasmClientResult<SheetWorkbook> {
        self.post_json(
            &format!("/api/sheets/{doc_id}/worksheets"),
            &serde_json::json!({ "title": title }),
        )
        .await
    }

    pub async fn get_base(&self, doc_id: u64) -> WasmClientResult<BaseTable> {
        self.get_json(&format!("/api/bases/{doc_id}")).await
    }

    pub async fn send_grid_write(&self, write: &GridWrite) -> Result<GridState, GridWriteError> {
        match write {
            GridWrite::Cells { doc_id, req } => {
                self.patch_sheet_cells(*doc_id, req).await.map(GridState::Sheet)
            }
            GridWrite::AddWorksheet { doc_id, title, .. } => {
                self.create_worksheet(*doc_id, title).await.map(GridState::Sheet)
            }
            GridWrite::AddRecord { doc_id, req, .. } => {
                self.create_base_record(*doc_id, req).await.map(GridState::Base)
            }
            GridWrite::PatchRecord {
                doc_id,
                record_id,
                req,
            } => self.patch_base_record(*doc_id, *record_id, req).await.map(GridState::Base),
            GridWrite::DeleteRecord { doc_id, record_id } => {
                self.delete_base_record(*doc_id, *record_id).await.map(GridState::Base)
            }
        }
        .map_err(|e| {
            let status = match &e {
                WasmClientError::Api { status, .. } => Some(*status),
                _ => None,
            };
            GridWriteError::new(status, e.to_string())
        })
    }

    pub async fn patch_sheet_cells(
        &self,
        doc_id: u64,
        req: &SheetCellsPatchRequest,
    ) -> WasmClientResult<SheetWorkbook> {
        self.post_json(&format!("/api/sheets/{doc_id}/cells"), req)
            .await
    }

    pub async fn create_base_record(
        &self,
        doc_id: u64,
        req: &CreateBaseRecordRequest,
    ) -> WasmClientResult<BaseTable> {
        self.post_json(&format!("/api/bases/{doc_id}/records"), req)
            .await
    }

    pub async fn patch_base_record(
        &self,
        doc_id: u64,
        record_id: u64,
        req: &PatchBaseRecordRequest,
    ) -> WasmClientResult<BaseTable> {
        self.patch_json(&format!("/api/bases/{doc_id}/records/{record_id}"), req)
            .await
    }

    pub async fn delete_base_record(
        &self,
        doc_id: u64,
        record_id: u64,
    ) -> WasmClientResult<BaseTable> {
        self.delete_json(&format!("/api/bases/{doc_id}/records/{record_id}"))
            .await
    }

    pub async fn add_slide_page(
        &self,
        doc_id: u64,
        title: &str,
        subtitle: &str,
        bullets: &[String],
    ) -> WasmClientResult<SlideDeck> {
        self.post_json(
            &format!("/api/slides/{doc_id}/pages"),
            &json!({
                "title": title,
                "subtitle": subtitle,
                "bullets": bullets,
            }),
        )
        .await
    }

    pub async fn patch_slide_page(
        &self,
        doc_id: u64,
        page_id: u64,
        patch: &Value,
    ) -> WasmClientResult<SlideDeck> {
        self.patch_json(&format!("/api/slides/{doc_id}/pages/{page_id}"), patch)
            .await
    }

    pub async fn add_board_node(
        &self,
        doc_id: u64,
        node: &BoardNode,
    ) -> WasmClientResult<WhiteboardDoc> {
        self.post_json(&format!("/api/boards/{doc_id}/nodes"), node)
            .await
    }

    pub async fn patch_board(
        &self,
        doc_id: u64,
        patch: &Value,
    ) -> WasmClientResult<WhiteboardDoc> {
        self.patch_json(&format!("/api/boards/{doc_id}"), patch)
            .await
    }

    pub async fn ask_workspace(&self, question: &str) -> WasmClientResult<WorkspaceAskResponse> {
        self.post_json(
            "/api/ai/ask-workspace",
            &WorkspaceAskRequest {
                question: question.to_string(),
            },
        )
        .await
    }

    pub async fn invite_org_member(
        &self,
        email: &str,
        name: &str,
        role: &str,
        department: &str,
    ) -> WasmClientResult<OrgMember> {
        self.post_json(
            "/api/org/members",
            &json!({
                "email": email,
                "name": name,
                "role": role,
                "department": department,
            }),
        )
        .await
    }

    pub async fn create_wiki_space(
        &self,
        name: &str,
        description: &str,
    ) -> WasmClientResult<WikiSpace> {
        self.post_json(
            "/api/wiki/spaces",
            &json!({ "name": name, "description": description }),
        )
        .await
    }

    pub async fn create_workspace(&self, name: &str) -> WasmClientResult<Workspace> {
        self.post_json("/api/workspaces", &json!({ "name": name }))
            .await
    }

    pub async fn send_message(
        &self,
        channel_id: u64,
        content: &str,
    ) -> WasmClientResult<ChatMessage> {
        self.post_json(
            &format!("/api/channels/{channel_id}/messages"),
            &SendMessageRequest {
                content: content.to_string(),
                linked_doc_id: None,
            },
        )
        .await
    }

    pub async fn search(&self, query: &str) -> WasmClientResult<Value> {
        let q = percent_encode_query(query);
        self.get_raw(&format!("/api/search?q={q}")).await
    }

    // -----------------------------------------------------------------------
    // OpenPencil Designs & Built-in AI Harness
    // -----------------------------------------------------------------------

    pub async fn list_designs(&self) -> WasmClientResult<Vec<DesignSummary>> {
        let val = self.get_raw("/api/designs").await?;
        extract_vec(val, &["designs", "items"])
    }

    pub async fn create_design(
        &self,
        title: &str,
        op_json: &str,
    ) -> WasmClientResult<DesignRecord> {
        self.post_json(
            "/api/designs",
            &json!({
                "title": title,
                "opJson": op_json,
            }),
        )
        .await
    }

    pub async fn get_design(&self, id: u64) -> WasmClientResult<DesignRecord> {
        self.get_json(&format!("/api/designs/{id}")).await
    }

    pub async fn update_design(
        &self,
        id: u64,
        title: Option<&str>,
        op_json: &str,
    ) -> WasmClientResult<DesignRecord> {
        self.put_json(
            &format!("/api/designs/{id}"),
            &json!({
                "title": title,
                "opJson": op_json,
            }),
        )
        .await
    }

    pub async fn delete_design(&self, id: u64) -> WasmClientResult<Value> {
        self.delete_raw(&format!("/api/designs/{id}")).await
    }

    pub async fn get_design_svg(&self, id: u64, page: usize) -> WasmClientResult<String> {
        self.send_text("GET", &format!("/api/designs/{id}/svg?page={page}"), None)
            .await
    }

    pub async fn get_design_code(
        &self,
        id: u64,
        target: &str,
        page: usize,
    ) -> WasmClientResult<DesignCodeResponse> {
        let t = percent_encode_query(target);
        self.get_json(&format!("/api/designs/{id}/code?target={t}&page={page}"))
            .await
    }

    pub async fn get_design_lint(
        &self,
        id: u64,
        page: usize,
    ) -> WasmClientResult<DesignLintResponse> {
        self.get_json(&format!("/api/designs/{id}/lint?page={page}"))
            .await
    }

    pub async fn list_design_versions(
        &self,
        id: u64,
    ) -> WasmClientResult<Vec<DesignVersionSummary>> {
        let val = self.get_raw(&format!("/api/designs/{id}/versions")).await?;
        extract_vec(val, &["versions", "items"])
    }

    pub async fn restore_design_version(
        &self,
        id: u64,
        version: u64,
    ) -> WasmClientResult<DesignRecord> {
        self.post_json(&format!("/api/designs/{id}/restore/{version}"), &json!({}))
            .await
    }

    pub async fn import_design_op(
        &self,
        op_json: &str,
        title: Option<&str>,
    ) -> WasmClientResult<DesignRecord> {
        self.post_json(
            "/api/designs/import",
            &json!({
                "title": title,
                "opJson": op_json,
            }),
        )
        .await
    }

    pub async fn export_design_op(&self, id: u64) -> WasmClientResult<String> {
        self.send_text("GET", &format!("/api/designs/{id}/export"), None)
            .await
    }

    pub async fn list_design_templates(&self) -> WasmClientResult<Vec<DesignTemplateInfo>> {
        let val = self.get_raw("/api/designs/templates").await?;
        extract_vec(val, &["templates", "items"])
    }

    pub async fn create_design_from_template(
        &self,
        template: &str,
        title: Option<&str>,
    ) -> WasmClientResult<DesignRecord> {
        self.post_json(
            "/api/designs/from-template",
            &json!({
                "template": template,
                "title": title,
            }),
        )
        .await
    }

    pub async fn embed_openpencil_in_doc(
        &self,
        doc_id: u64,
        op_json: &str,
        design_id: Option<u64>,
        page: Option<usize>,
    ) -> WasmClientResult<DesignEmbedResponse> {
        self.post_json(
            &format!("/api/docs/{doc_id}/embed/openpencil"),
            &json!({
                "opJson": op_json,
                "designId": design_id,
                "page": page,
            }),
        )
        .await
    }

    pub async fn get_design_backlinks(&self, id: u64) -> WasmClientResult<Vec<DocMeta>> {
        let val = self
            .get_raw(&format!("/api/designs/{id}/backlinks"))
            .await?;
        extract_vec(val, &["references", "backlinks", "docs"])
    }

    pub async fn get_harness_config(&self) -> WasmClientResult<HarnessConfigView> {
        self.get_json("/api/ai/harness/config").await
    }

    pub async fn put_harness_config(
        &self,
        req: &HarnessConfigUpdate,
    ) -> WasmClientResult<HarnessConfigView> {
        self.put_json("/api/ai/harness/config", req).await
    }

    pub async fn ai_generate_design(
        &self,
        id: u64,
        req: &DesignAiGenerateRequest,
    ) -> WasmClientResult<DesignAiGenerateResponse> {
        self.post_json(&format!("/api/designs/{id}/ai-generate"), req)
            .await
    }
}

fn extract_vec<T: DeserializeOwned>(val: Value, keys: &[&str]) -> WasmClientResult<Vec<T>> {
    if val.is_array() {
        return Ok(serde_json::from_value(val)?);
    }
    if let Value::Object(mut map) = val {
        for k in keys {
            if let Some(arr) = map.remove(*k) {
                return Ok(serde_json::from_value(arr)?);
            }
        }
    }
    Ok(Vec::new())
}

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Non-blocking async fetch command/event bridge for synchronous UI poll loops
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum WasmHttpEvent {
    BootstrapLoaded {
        url: String,
        snapshot: WorkspaceSnapshot,
    },
    BootstrapFailed {
        url: String,
        error: String,
    },
    SnapshotRefreshed(WorkspaceSnapshot),
    DocCreatedAndRefreshed {
        doc_id: u64,
        kind: String,
        snapshot: WorkspaceSnapshot,
    },
    DocSaved(DocContent),
    DocMetaUpdated(DocMeta),
    CommentAdded {
        doc_id: u64,
        comment: DocComment,
    },
    GridWriteDone {
        write: GridWrite,
        result: Result<GridState, GridWriteError>,
    },
    SheetUpdated(SheetWorkbook),
    BaseUpdated(BaseTable),
    SlidesUpdated(SlideDeck),
    BoardUpdated(WhiteboardDoc),
    AiAnswer {
        question: String,
        response: WorkspaceAskResponse,
    },
    AiFailed {
        question: String,
        error: String,
    },
    OrgMemberInvited(OrgMember),
    WikiSpaceCreated(WikiSpace),
    ShareLinkUpdated {
        doc_id: u64,
        info: ShareLinkInfo,
    },
    AuthLoggedIn(MeResponse),
    RequestFailed {
        op: String,
        error: String,
    },
}

/// Non-blocking bridge that dispatches `OpenLarkHttpClient` fetch futures via
/// `wasm_bindgen_futures::spawn_local` and queues completed results for synchronous
/// draining inside `OpenLarkAppView::poll_remote_sync`.
#[derive(Clone)]
pub struct WasmHttpBridge {
    client: OpenLarkHttpClient,
    events: Rc<RefCell<Vec<WasmHttpEvent>>>,
    in_flight: Rc<Cell<usize>>,
}

impl WasmHttpBridge {
    pub fn new(base_url: impl Into<String>) -> WasmClientResult<Self> {
        Ok(Self {
            client: OpenLarkHttpClient::new(base_url)?,
            events: Rc::new(RefCell::new(Vec::new())),
            in_flight: Rc::new(Cell::new(0)),
        })
    }

    pub fn client(&self) -> &OpenLarkHttpClient {
        &self.client
    }

    pub fn base_url(&self) -> &str {
        self.client.base_url()
    }

    pub fn set_base_url(&mut self, base_url: impl Into<String>) -> WasmClientResult<()> {
        let token = self.client.bearer_token().map(str::to_string);
        let mut next = OpenLarkHttpClient::new(base_url)?;
        next.set_bearer_token(token);
        self.client = next;
        Ok(())
    }

    pub fn set_bearer_token(&mut self, token: Option<String>) {
        self.client.set_bearer_token(token);
    }

    pub fn in_flight_count(&self) -> usize {
        self.in_flight.get()
    }

    pub fn poll_events(&self) -> Vec<WasmHttpEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }

    fn spawn_task<F>(&self, fut: F)
    where
        F: std::future::Future<Output = Option<WasmHttpEvent>> + 'static,
    {
        let events = Rc::clone(&self.events);
        let in_flight = Rc::clone(&self.in_flight);
        in_flight.set(in_flight.get() + 1);
        spawn_local(async move {
            let ev = fut.await;
            in_flight.set(in_flight.get().saturating_sub(1));
            if let Some(ev) = ev {
                events.borrow_mut().push(ev);
            }
        });
    }

    pub fn request_bootstrap(&self) {
        let client = self.client.clone();
        let url = client.base_url().to_string();
        self.spawn_task(async move {
            match client.bootstrap().await {
                Ok(snapshot) => Some(WasmHttpEvent::BootstrapLoaded { url, snapshot }),
                Err(e) => Some(WasmHttpEvent::BootstrapFailed {
                    url,
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn request_snapshot_refresh(&self) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.bootstrap().await {
                Ok(snap) => Some(WasmHttpEvent::SnapshotRefreshed(snap)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: "snapshot".to_string(),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn login(&self, email: String, password: String) {
        let mut client = self.client.clone();
        self.spawn_task(async move {
            match client.login(&email, &password).await {
                Ok(me) => Some(WasmHttpEvent::AuthLoggedIn(me)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: "login".to_string(),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn save_doc_content(&self, doc_id: u64, markdown: String) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.save_doc_content(doc_id, &markdown).await {
                Ok(content) => Some(WasmHttpEvent::DocSaved(content)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("save_doc:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn add_comment(&self, doc_id: u64, body: String) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.add_comment(doc_id, &body).await {
                Ok(comment) => Some(WasmHttpEvent::CommentAdded { doc_id, comment }),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("add_comment:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn star_doc(&self, doc_id: u64, starred: bool) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.star_doc(doc_id, starred).await {
                Ok(meta) => Some(WasmHttpEvent::DocMetaUpdated(meta)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("star_doc:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn pin_doc(&self, doc_id: u64, pinned: bool) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.pin_doc(doc_id, pinned).await {
                Ok(meta) => Some(WasmHttpEvent::DocMetaUpdated(meta)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("pin_doc:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn patch_doc(&self, doc_id: u64, patch: Value) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.patch_doc(doc_id, &patch).await {
                Ok(meta) => Some(WasmHttpEvent::DocMetaUpdated(meta)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("patch_doc:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn duplicate_doc_and_refresh(&self, doc_id: u64) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.duplicate_doc(doc_id).await {
                Ok(_) => match client.bootstrap().await {
                    Ok(snap) => Some(WasmHttpEvent::SnapshotRefreshed(snap)),
                    Err(e) => Some(WasmHttpEvent::RequestFailed {
                        op: format!("duplicate_refresh:{doc_id}"),
                        error: e.to_string(),
                    }),
                },
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("duplicate_doc:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn trash_doc(&self, doc_id: u64) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.trash_doc(doc_id).await {
                Ok(meta) => Some(WasmHttpEvent::DocMetaUpdated(meta)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("trash_doc:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn restore_doc(&self, doc_id: u64) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.restore_doc(doc_id).await {
                Ok(meta) => Some(WasmHttpEvent::DocMetaUpdated(meta)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("restore_doc:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn delete_doc(&self, doc_id: u64) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.delete_doc(doc_id).await {
                Ok(()) => None,
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("delete_doc:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    /// Answers with [`WasmHttpEvent::GridWriteDone`].
    pub fn send_grid_write(&self, write: GridWrite) {
        let client = self.client.clone();
        self.spawn_task(async move {
            let result = client.send_grid_write(&write).await;
            Some(WasmHttpEvent::GridWriteDone { write, result })
        });
    }

    pub fn refresh_sheet(&self, doc_id: u64) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.get_sheet(doc_id).await {
                Ok(wb) => Some(WasmHttpEvent::SheetUpdated(wb)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("refresh_sheet:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn refresh_base(&self, doc_id: u64) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.get_base(doc_id).await {
                Ok(table) => Some(WasmHttpEvent::BaseUpdated(table)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("refresh_base:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn ask_workspace(&self, question: String) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.ask_workspace(&question).await {
                Ok(response) => Some(WasmHttpEvent::AiAnswer { question, response }),
                Err(e) => Some(WasmHttpEvent::AiFailed {
                    question,
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn invite_org_member(
        &self,
        email: String,
        name: String,
        role: String,
        department: String,
    ) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.invite_org_member(&email, &name, &role, &department).await {
                Ok(member) => Some(WasmHttpEvent::OrgMemberInvited(member)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: "invite_org_member".to_string(),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn create_wiki_space(&self, name: String, description: String) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.create_wiki_space(&name, &description).await {
                Ok(ws) => Some(WasmHttpEvent::WikiSpaceCreated(ws)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: "create_wiki_space".to_string(),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn create_doc_and_refresh(
        &self,
        req: CreateDocRequest,
        initial_markdown: Option<String>,
    ) {
        let client = self.client.clone();
        let kind = req.kind.clone();
        self.spawn_task(async move {
            match client.create_doc(&req).await {
                Ok(meta) => {
                    let doc_id = meta.id;
                    if let Some(md) = initial_markdown {
                        let _ = client.save_doc_content(doc_id, &md).await;
                    }
                    match client.bootstrap().await {
                        Ok(snapshot) => Some(WasmHttpEvent::DocCreatedAndRefreshed {
                            doc_id,
                            kind,
                            snapshot,
                        }),
                        Err(e) => Some(WasmHttpEvent::RequestFailed {
                            op: format!("create_doc_refresh:{doc_id}"),
                            error: e.to_string(),
                        }),
                    }
                }
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: "create_doc".to_string(),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn update_share_link(&self, doc_id: u64, req: ShareLinkInfo) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.update_share_link(doc_id, &req).await {
                Ok(info) => Some(WasmHttpEvent::ShareLinkUpdated { doc_id, info }),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("update_share_link:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn add_slide_page(
        &self,
        doc_id: u64,
        title: String,
        subtitle: String,
        bullets: Vec<String>,
    ) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.add_slide_page(doc_id, &title, &subtitle, &bullets).await {
                Ok(deck) => Some(WasmHttpEvent::SlidesUpdated(deck)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("add_slide_page:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn patch_board(&self, doc_id: u64, patch: Value) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.patch_board(doc_id, &patch).await {
                Ok(board) => Some(WasmHttpEvent::BoardUpdated(board)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("patch_board:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }

    pub fn add_board_node(&self, doc_id: u64, node: BoardNode) {
        let client = self.client.clone();
        self.spawn_task(async move {
            match client.add_board_node(doc_id, &node).await {
                Ok(board) => Some(WasmHttpEvent::BoardUpdated(board)),
                Err(e) => Some(WasmHttpEvent::RequestFailed {
                    op: format!("add_board_node:{doc_id}"),
                    error: e.to_string(),
                }),
            }
        });
    }
}
