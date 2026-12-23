use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use thiserror::Error;

use crate::grid_write::{GridState, GridWrite, GridWriteError};
use crate::model::*;
use crate::openpencil::{
    DesignAiGenerateRequest, DesignAiGenerateResponse, DesignCodeResponse, DesignEmbedResponse,
    DesignLintResponse, DesignRecord, DesignSummary, DesignTemplateInfo, DesignVersionSummary,
    HarnessConfigUpdate, HarnessConfigView,
};

#[derive(Debug, Error)]
pub enum ClientError {
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("JSON decode error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Server returned status {status}: {body}")]
    Api { status: u16, body: String },
}

pub type ClientResult<T> = Result<T, ClientError>;

/// Blocking HTTP client talking to `openlark-server` (or Go server) API.
#[derive(Debug, Clone)]
pub struct OpenLarkHttpClient {
    base_url: String,
    client: Client,
    bearer_token: Option<String>,
}

impl OpenLarkHttpClient {
    pub fn new(base_url: impl Into<String>) -> ClientResult<Self> {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        let client = Client::builder()
            .cookie_store(true)
            .timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            base_url,
            client,
            bearer_token: None,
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

    fn url(&self, path: &str) -> String {
        if path.starts_with('/') {
            format!("{}{}", self.base_url, path)
        } else {
            format!("{}/{}", self.base_url, path)
        }
    }

    fn auth(&self, req: RequestBuilder) -> RequestBuilder {
        match &self.bearer_token {
            Some(tok) => req.bearer_auth(tok),
            None => req,
        }
    }

    fn send_json<T: DeserializeOwned>(&self, req: RequestBuilder) -> ClientResult<T> {
        let resp = self.auth(req).send()?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().unwrap_or_default();
            return Err(ClientError::Api {
                status: status.as_u16(),
                body,
            });
        }
        let text = resp.text()?;
        if text.trim().is_empty() {
            return Ok(serde_json::from_str("null")?);
        }
        Ok(serde_json::from_str::<T>(&text)?)
    }

    fn send_value(&self, req: RequestBuilder) -> ClientResult<Value> {
        let resp = self.auth(req).send()?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().unwrap_or_default();
            return Err(ClientError::Api {
                status: status.as_u16(),
                body,
            });
        }
        let text = resp.text()?;
        if text.trim().is_empty() {
            return Ok(json!({ "ok": true }));
        }
        Ok(serde_json::from_str::<Value>(&text)?)
    }

    fn get_json<T: DeserializeOwned>(&self, path: &str) -> ClientResult<T> {
        self.send_json(self.client.get(self.url(path)))
    }

    fn post_json<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> ClientResult<T> {
        self.send_json(self.client.post(self.url(path)).json(body))
    }

    fn put_json<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> ClientResult<T> {
        self.send_json(self.client.put(self.url(path)).json(body))
    }

    fn patch_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> ClientResult<T> {
        self.send_json(self.client.patch(self.url(path)).json(body))
    }

    fn delete_json<T: DeserializeOwned>(&self, path: &str) -> ClientResult<T> {
        self.send_json(self.client.delete(self.url(path)))
    }

    // -----------------------------------------------------------------------
    // Arbitrary raw JSON helpers for `openlark remote`
    // -----------------------------------------------------------------------

    pub fn get_raw(&self, path: &str) -> ClientResult<Value> {
        self.send_value(self.client.get(self.url(path)))
    }

    pub fn post_raw(&self, path: &str, body: &Value) -> ClientResult<Value> {
        self.send_value(self.client.post(self.url(path)).json(body))
    }

    pub fn put_raw(&self, path: &str, body: &Value) -> ClientResult<Value> {
        self.send_value(self.client.put(self.url(path)).json(body))
    }

    pub fn patch_raw(&self, path: &str, body: &Value) -> ClientResult<Value> {
        self.send_value(self.client.patch(self.url(path)).json(body))
    }

    pub fn delete_raw(&self, path: &str) -> ClientResult<Value> {
        self.send_value(self.client.delete(self.url(path)))
    }

    pub fn get_bytes(&self, path: &str) -> ClientResult<Vec<u8>> {
        let resp = self.auth(self.client.get(self.url(path))).send()?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().unwrap_or_default();
            return Err(ClientError::Api {
                status: status.as_u16(),
                body,
            });
        }
        Ok(resp.bytes()?.to_vec())
    }

    // -----------------------------------------------------------------------
    // Core existing API (100% backward compatible)
    // -----------------------------------------------------------------------

    pub fn health(&self) -> ClientResult<Value> {
        self.get_json("/healthz")
    }

    pub fn login(&mut self, email: &str, password: &str) -> ClientResult<MeResponse> {
        let me: MeResponse = self.post_json(
            "/api/auth/login",
            &AuthCredentials {
                email: email.to_string(),
                password: password.to_string(),
                name: None,
            },
        )?;
        if let Some(tok) = &me.token {
            self.bearer_token = Some(tok.clone());
        }
        Ok(me)
    }

    pub fn snapshot(&self) -> ClientResult<WorkspaceSnapshot> {
        self.get_json("/api/snapshot")
    }

    pub fn create_doc(&self, req: &CreateDocRequest) -> ClientResult<DocMeta> {
        self.post_json("/api/docs", req)
    }

    pub fn save_doc_content(&self, doc_id: u64, markdown: &str) -> ClientResult<DocContent> {
        #[derive(Serialize)]
        struct Body<'a> {
            markdown: &'a str,
        }
        self.put_json(&format!("/api/docs/{doc_id}/content"), &Body { markdown })
    }

    /// Saves an edit made to `base`, merged with whatever was stored since.
    pub fn save_doc_edit(
        &self,
        doc_id: u64,
        base: &str,
        markdown: &str,
    ) -> ClientResult<DocContent> {
        let path = format!("/api/docs/{doc_id}");
        for _ in 0..8 {
            let current: DocContent = self.get_json(&format!("{path}/content"))?;
            let theirs =
                crate::doc_merge::with_callout(&current.markdown, current.callout.as_deref());
            let merged = crate::doc_merge::merge_markdown(base, markdown, &theirs);
            let saved = self.post_raw(
                &format!("{path}/conditional-ops"),
                &json!({ "expectedRevision": current.revision, "markdown": merged }),
            );
            match saved {
                // Somebody saved in between: merge again.
                Err(ClientError::Api { status: 409, .. }) => continue,
                Err(e) => return Err(e),
                Ok(_) => return self.get_json(&format!("{path}/content")),
            }
        }
        Err(ClientError::Api {
            status: 409,
            body: "document keeps changing".into(),
        })
    }

    pub fn trash_doc(&self, doc_id: u64) -> ClientResult<DocMeta> {
        self.post_json(&format!("/api/docs/{doc_id}/trash"), &json!({}))
    }

    pub fn restore_doc(&self, doc_id: u64) -> ClientResult<DocMeta> {
        self.post_json(&format!("/api/docs/{doc_id}/restore"), &json!({}))
    }

    pub fn send_message(&self, channel_id: u64, content: &str) -> ClientResult<ChatMessage> {
        self.post_json(
            &format!("/api/channels/{channel_id}/messages"),
            &SendMessageRequest {
                content: content.to_string(),
                linked_doc_id: None,
            },
        )
    }

    pub fn get_sheet(&self, doc_id: u64) -> ClientResult<SheetWorkbook> {
        self.get_json(&format!("/api/sheets/{doc_id}"))
    }

    pub fn create_worksheet(&self, doc_id: u64, title: &str) -> ClientResult<SheetWorkbook> {
        self.post_json(
            &format!("/api/sheets/{doc_id}/worksheets"),
            &json!({ "title": title }),
        )
    }

    pub fn get_base(&self, doc_id: u64) -> ClientResult<BaseTable> {
        self.get_json(&format!("/api/bases/{doc_id}"))
    }

    pub fn patch_sheet_cells(
        &self,
        doc_id: u64,
        req: &SheetCellsPatchRequest,
    ) -> ClientResult<SheetWorkbook> {
        self.post_json(&format!("/api/sheets/{doc_id}/cells"), req)
    }

    pub fn create_base_record(
        &self,
        doc_id: u64,
        req: &CreateBaseRecordRequest,
    ) -> ClientResult<BaseTable> {
        self.post_json(&format!("/api/bases/{doc_id}/records"), req)
    }

    pub fn patch_base_record(
        &self,
        doc_id: u64,
        record_id: u64,
        req: &PatchBaseRecordRequest,
    ) -> ClientResult<BaseTable> {
        self.patch_json(&format!("/api/bases/{doc_id}/records/{record_id}"), req)
    }

    pub fn send_grid_write(&self, write: &GridWrite) -> Result<GridState, GridWriteError> {
        match write {
            GridWrite::Cells { doc_id, req } => {
                self.patch_sheet_cells(*doc_id, req).map(GridState::Sheet)
            }
            GridWrite::AddWorksheet { doc_id, title, .. } => {
                self.create_worksheet(*doc_id, title).map(GridState::Sheet)
            }
            GridWrite::AddRecord { doc_id, req, .. } => {
                self.create_base_record(*doc_id, req).map(GridState::Base)
            }
            GridWrite::PatchRecord {
                doc_id,
                record_id,
                req,
            } => self.patch_base_record(*doc_id, *record_id, req).map(GridState::Base),
            GridWrite::DeleteRecord { doc_id, record_id } => {
                self.delete_base_record(*doc_id, *record_id).map(GridState::Base)
            }
        }
        .map_err(|e| {
            let status = match &e {
                ClientError::Api { status, .. } => Some(*status),
                _ => None,
            };
            GridWriteError::new(status, e.to_string())
        })
    }

    pub fn ask_workspace(&self, question: &str) -> ClientResult<WorkspaceAskResponse> {
        self.post_json(
            "/api/ai/ask-workspace",
            &WorkspaceAskRequest {
                question: question.to_string(),
            },
        )
    }

    // -----------------------------------------------------------------------
    // Noema Memory & Knowledge Hub
    // -----------------------------------------------------------------------

    pub fn noema_state(&self) -> ClientResult<crate::noema::NoemaMemoryState> {
        self.get_json("/api/noema/state")
    }

    pub fn noema_remember(
        &self,
        req: &crate::noema::NoemaRememberRequest,
    ) -> ClientResult<crate::noema::NoemaSubmitOutcome> {
        self.post_json("/api/noema/remember", req)
    }

    pub fn noema_review(
        &self,
        candidate_id: &str,
        action: &crate::noema::NoemaReviewAction,
    ) -> ClientResult<crate::noema::NoemaReviewOutcome> {
        self.post_json(&format!("/api/noema/review/{candidate_id}"), action)
    }

    pub fn noema_recall(
        &self,
        req: &crate::noema::NoemaRecallRequest,
    ) -> ClientResult<crate::noema::NoemaMemoryPack> {
        self.post_json("/api/noema/recall", req)
    }

    pub fn noema_catalog(&self) -> ClientResult<crate::noema::NoemaPageIndex> {
        self.get_json("/api/noema/catalog")
    }

    pub fn noema_distill_doc(&self, doc_id: u64) -> ClientResult<crate::noema::NoemaDistillOutcome> {
        self.post_json(&format!("/api/noema/distill/{doc_id}"), &json!({}))
    }

    pub fn noema_forget(&self, memory_id: &str, hard: bool) -> ClientResult<Value> {
        self.post_json(
            &format!("/api/noema/forget/{memory_id}"),
            &json!({ "hard": hard }),
        )
    }

    pub fn noema_set_policy(
        &self,
        write_policy: crate::noema::NoemaWritePolicy,
    ) -> ClientResult<crate::noema::NoemaMemoryState> {
        self.put_json(
            "/api/noema/policy",
            &crate::noema::NoemaPolicyUpdateRequest { write_policy },
        )
    }

    // -----------------------------------------------------------------------
    // Extended Auth & PAT
    // -----------------------------------------------------------------------

    pub fn register(
        &mut self,
        email: &str,
        password: &str,
        name: Option<&str>,
    ) -> ClientResult<MeResponse> {
        let me: MeResponse = self.post_json(
            "/api/auth/register",
            &AuthCredentials {
                email: email.to_string(),
                password: password.to_string(),
                name: name.map(str::to_string),
            },
        )?;
        if let Some(tok) = &me.token {
            self.bearer_token = Some(tok.clone());
        }
        Ok(me)
    }

    pub fn logout(&mut self) -> ClientResult<()> {
        let _ = self.post_raw("/api/auth/logout", &json!({}))?;
        self.bearer_token = None;
        Ok(())
    }

    pub fn me(&self) -> ClientResult<MeResponse> {
        self.get_json("/api/me")
    }

    pub fn create_pat(
        &self,
        name: &str,
        scopes: &[String],
        expires_in_days: Option<u32>,
    ) -> ClientResult<PatTokenInfo> {
        self.post_json(
            "/api/auth/tokens",
            &json!({
                "name": name,
                "scopes": scopes,
                "expiresInDays": expires_in_days,
            }),
        )
    }

    // -----------------------------------------------------------------------
    // Docs, Comments, Versions, Shares, Files, Search
    // -----------------------------------------------------------------------

    pub fn list_docs(&self) -> ClientResult<Vec<DocMeta>> {
        let val = self.get_raw("/api/docs")?;
        extract_vec(val, &["docs", "items"])
    }

    pub fn get_doc(&self, doc_id: u64) -> ClientResult<DocMeta> {
        self.get_json(&format!("/api/docs/{doc_id}"))
    }

    pub fn patch_doc(&self, doc_id: u64, patch: &Value) -> ClientResult<DocMeta> {
        self.patch_json(&format!("/api/docs/{doc_id}"), patch)
    }

    pub fn delete_doc(&self, doc_id: u64) -> ClientResult<()> {
        let _ = self.delete_raw(&format!("/api/docs/{doc_id}"))?;
        Ok(())
    }

    pub fn duplicate_doc(&self, doc_id: u64) -> ClientResult<DocMeta> {
        self.post_json(&format!("/api/docs/{doc_id}/duplicate"), &json!({}))
    }

    pub fn star_doc(&self, doc_id: u64, starred: bool) -> ClientResult<DocMeta> {
        if starred {
            self.put_json(&format!("/api/docs/{doc_id}/star"), &json!({}))
        } else {
            self.delete_json(&format!("/api/docs/{doc_id}/star"))
        }
    }

    pub fn pin_doc(&self, doc_id: u64, pinned: bool) -> ClientResult<DocMeta> {
        if pinned {
            self.put_json(&format!("/api/docs/{doc_id}/pin"), &json!({}))
        } else {
            self.delete_json(&format!("/api/docs/{doc_id}/pin"))
        }
    }

    pub fn list_comments(&self, doc_id: u64) -> ClientResult<Vec<DocComment>> {
        let val = self.get_raw(&format!("/api/docs/{doc_id}/comments"))?;
        extract_vec(val, &["comments", "items"])
    }

    pub fn add_comment(&self, doc_id: u64, body: &str) -> ClientResult<DocComment> {
        self.post_json(&format!("/api/docs/{doc_id}/comments"), &json!({ "body": body }))
    }

    pub fn list_versions(&self, doc_id: u64) -> ClientResult<Vec<DocVersionSummary>> {
        let val = self.get_raw(&format!("/api/docs/{doc_id}/versions"))?;
        extract_vec(val, &["versions", "items"])
    }

    pub fn create_version(
        &self,
        doc_id: u64,
        title: Option<&str>,
    ) -> ClientResult<DocVersionSummary> {
        self.post_json(
            &format!("/api/docs/{doc_id}/versions"),
            &json!({ "title": title.unwrap_or("Saved Version") }),
        )
    }

    pub fn restore_version(&self, doc_id: u64, seq: u64) -> ClientResult<DocContent> {
        self.post_json(
            &format!("/api/docs/{doc_id}/versions/{seq}/restore"),
            &json!({}),
        )
    }

    pub fn get_shares(&self, doc_id: u64) -> ClientResult<Vec<ShareEntry>> {
        let val = self.get_raw(&format!("/api/docs/{doc_id}/shares"))?;
        extract_vec(val, &["shares", "entries", "items"])
    }

    pub fn update_shares(
        &self,
        doc_id: u64,
        shares: &[ShareEntry],
    ) -> ClientResult<Vec<ShareEntry>> {
        let val = self.put_raw(&format!("/api/docs/{doc_id}/shares"), &json!({ "shares": shares }))?;
        extract_vec(val, &["shares", "entries", "items"])
    }

    pub fn update_share_link(
        &self,
        doc_id: u64,
        link: &ShareLinkInfo,
    ) -> ClientResult<ShareLinkInfo> {
        self.put_json(&format!("/api/docs/{doc_id}/link"), link)
    }

    pub fn export_doc(&self, doc_id: u64, format: &str) -> ClientResult<Vec<u8>> {
        let enc_fmt = percent_encode_query(format);
        self.get_bytes(&format!("/api/docs/{doc_id}/export?format={enc_fmt}"))
    }

    pub fn upload_attachment(
        &self,
        doc_id: u64,
        filename: &str,
        mime: &str,
        bytes: &[u8],
    ) -> ClientResult<AttachmentMeta> {
        let boundary = "----OpenLarkMultipartBoundary7F4A9C";
        let safe_name = filename.replace('"', "_");
        let mut body = Vec::with_capacity(bytes.len() + 256);
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{safe_name}\"\r\nContent-Type: {mime}\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let req = self
            .client
            .post(self.url(&format!("/api/docs/{doc_id}/files")))
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body);
        self.send_json(req)
    }

    pub fn search(&self, query: &str) -> ClientResult<Value> {
        let q = percent_encode_query(query);
        self.get_raw(&format!("/api/search?q={q}"))
    }

    // -----------------------------------------------------------------------
    // Spaces, Workspaces, Org
    // -----------------------------------------------------------------------

    pub fn create_wiki_space(&self, name: &str, description: &str) -> ClientResult<WikiSpace> {
        self.post_json(
            "/api/wiki/spaces",
            &json!({ "name": name, "description": description }),
        )
    }

    pub fn create_workspace(&self, name: &str) -> ClientResult<Workspace> {
        self.post_json("/api/workspaces", &json!({ "name": name }))
    }

    pub fn invite_org_member(
        &self,
        email: &str,
        name: &str,
        role: &str,
        department: &str,
    ) -> ClientResult<OrgMember> {
        self.post_json(
            "/api/org/members",
            &json!({
                "email": email,
                "name": name,
                "role": role,
                "department": department,
            }),
        )
    }

    pub fn update_org_member(&self, member_id: u64, patch: &Value) -> ClientResult<OrgMember> {
        self.patch_json(&format!("/api/org/members/{member_id}"), patch)
    }

    // -----------------------------------------------------------------------
    // Slides, Boards, Base Delete
    // -----------------------------------------------------------------------

    pub fn add_slide_page(
        &self,
        doc_id: u64,
        title: &str,
        subtitle: &str,
        bullets: &[String],
    ) -> ClientResult<SlideDeck> {
        self.post_json(
            &format!("/api/slides/{doc_id}/pages"),
            &json!({
                "title": title,
                "subtitle": subtitle,
                "bullets": bullets,
            }),
        )
    }

    pub fn patch_slide_page(
        &self,
        doc_id: u64,
        page_id: u64,
        patch: &Value,
    ) -> ClientResult<SlideDeck> {
        self.patch_json(&format!("/api/slides/{doc_id}/pages/{page_id}"), patch)
    }

    pub fn add_board_node(&self, doc_id: u64, node: &BoardNode) -> ClientResult<WhiteboardDoc> {
        self.post_json(&format!("/api/boards/{doc_id}/nodes"), node)
    }

    pub fn patch_board(&self, doc_id: u64, patch: &Value) -> ClientResult<WhiteboardDoc> {
        self.patch_json(&format!("/api/boards/{doc_id}"), patch)
    }

    pub fn delete_base_record(&self, doc_id: u64, record_id: u64) -> ClientResult<BaseTable> {
        self.delete_json(&format!("/api/bases/{doc_id}/records/{record_id}"))
    }

    // -----------------------------------------------------------------------
    // Governance, Audit Logs, DLP
    // -----------------------------------------------------------------------

    pub fn list_audit_logs(&self, limit: Option<usize>) -> ClientResult<Vec<AuditLogEntry>> {
        let path = match limit {
            Some(l) => format!("/api/audit-logs?limit={l}"),
            None => "/api/audit-logs".to_string(),
        };
        let val = self.get_raw(&path)?;
        extract_vec(val, &["logs", "entries", "items"])
    }

    pub fn run_dlp_check(&self, text: &str, doc_id: Option<u64>) -> ClientResult<DlpCheckResult> {
        self.post_json(
            "/api/dlp/check",
            &json!({
                "text": text,
                "docId": doc_id,
            }),
        )
    }

    // -----------------------------------------------------------------------
    // AI & MCP
    // -----------------------------------------------------------------------

    pub fn mcp_call(&self, method: &str, params: Value) -> ClientResult<Value> {
        self.post_json(
            "/api/mcp",
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": method,
                "params": params,
            }),
        )
    }

    pub fn list_tools(&self) -> ClientResult<Vec<Value>> {
        let val = self.get_raw("/api/ai/tools")?;
        extract_vec(val, &["tools", "items"])
    }

    pub fn call_tool(&self, name: &str, args: Value) -> ClientResult<Value> {
        let enc = percent_encode_query(name);
        self.post_json(&format!("/api/ai/tools/{enc}"), &args)
    }

    // -----------------------------------------------------------------------
    // OpenPencil Designs & Built-in AI Harness
    // -----------------------------------------------------------------------

    fn get_text(&self, path: &str) -> ClientResult<String> {
        let resp = self.auth(self.client.get(self.url(path))).send()?;
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        if !status.is_success() {
            return Err(ClientError::Api {
                status: status.as_u16(),
                body,
            });
        }
        Ok(body)
    }

    pub fn list_designs(&self) -> ClientResult<Vec<DesignSummary>> {
        let val = self.get_raw("/api/designs")?;
        extract_vec(val, &["designs", "items"])
    }

    pub fn create_design(&self, title: &str, op_json: &str) -> ClientResult<DesignRecord> {
        self.post_json(
            "/api/designs",
            &json!({
                "title": title,
                "opJson": op_json,
            }),
        )
    }

    pub fn get_design(&self, id: u64) -> ClientResult<DesignRecord> {
        self.get_json(&format!("/api/designs/{id}"))
    }

    pub fn update_design(
        &self,
        id: u64,
        title: Option<&str>,
        op_json: &str,
    ) -> ClientResult<DesignRecord> {
        self.put_json(
            &format!("/api/designs/{id}"),
            &json!({
                "title": title,
                "opJson": op_json,
            }),
        )
    }

    pub fn delete_design(&self, id: u64) -> ClientResult<Value> {
        self.delete_raw(&format!("/api/designs/{id}"))
    }

    pub fn get_design_svg(&self, id: u64, page: usize) -> ClientResult<String> {
        self.get_text(&format!("/api/designs/{id}/svg?page={page}"))
    }

    pub fn get_design_code(
        &self,
        id: u64,
        target: &str,
        page: usize,
    ) -> ClientResult<DesignCodeResponse> {
        let t = percent_encode_query(target);
        self.get_json(&format!("/api/designs/{id}/code?target={t}&page={page}"))
    }

    pub fn get_design_lint(&self, id: u64, page: usize) -> ClientResult<DesignLintResponse> {
        self.get_json(&format!("/api/designs/{id}/lint?page={page}"))
    }

    pub fn list_design_versions(&self, id: u64) -> ClientResult<Vec<DesignVersionSummary>> {
        let val = self.get_raw(&format!("/api/designs/{id}/versions"))?;
        extract_vec(val, &["versions", "items"])
    }

    pub fn restore_design_version(&self, id: u64, version: u64) -> ClientResult<DesignRecord> {
        self.post_json(&format!("/api/designs/{id}/restore/{version}"), &json!({}))
    }

    pub fn import_design_op(
        &self,
        op_json: &str,
        title: Option<&str>,
    ) -> ClientResult<DesignRecord> {
        self.post_json(
            "/api/designs/import",
            &json!({
                "title": title,
                "opJson": op_json,
            }),
        )
    }

    pub fn export_design_op(&self, id: u64) -> ClientResult<String> {
        self.get_text(&format!("/api/designs/{id}/export"))
    }

    pub fn list_design_templates(&self) -> ClientResult<Vec<DesignTemplateInfo>> {
        let val = self.get_raw("/api/designs/templates")?;
        extract_vec(val, &["templates", "items"])
    }

    pub fn create_design_from_template(
        &self,
        template: &str,
        title: Option<&str>,
    ) -> ClientResult<DesignRecord> {
        self.post_json(
            "/api/designs/from-template",
            &json!({
                "template": template,
                "title": title,
            }),
        )
    }

    pub fn embed_openpencil_in_doc(
        &self,
        doc_id: u64,
        op_json: &str,
        design_id: Option<u64>,
        page: Option<usize>,
    ) -> ClientResult<DesignEmbedResponse> {
        self.post_json(
            &format!("/api/docs/{doc_id}/embed/openpencil"),
            &json!({
                "opJson": op_json,
                "designId": design_id,
                "page": page,
            }),
        )
    }

    pub fn get_design_backlinks(&self, id: u64) -> ClientResult<Vec<DocMeta>> {
        let val = self.get_raw(&format!("/api/designs/{id}/backlinks"))?;
        extract_vec(val, &["references", "backlinks", "docs"])
    }

    pub fn get_harness_config(&self) -> ClientResult<HarnessConfigView> {
        self.get_json("/api/ai/harness/config")
    }

    pub fn put_harness_config(
        &self,
        req: &HarnessConfigUpdate,
    ) -> ClientResult<HarnessConfigView> {
        self.put_json("/api/ai/harness/config", req)
    }

    pub fn ai_generate_design(
        &self,
        id: u64,
        req: &DesignAiGenerateRequest,
    ) -> ClientResult<DesignAiGenerateResponse> {
        self.post_json(&format!("/api/designs/{id}/ai-generate"), req)
    }
}

fn extract_vec<T: DeserializeOwned>(val: Value, keys: &[&str]) -> ClientResult<Vec<T>> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn http_client_raw_and_extended_endpoints_work() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let srv = std::thread::spawn(move || {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let body = if first_line.starts_with("POST /api/auth/login") {
                    r#"{"user":{"id":1,"email":"kay@openlark.dev","name":"Kay","title":"Arch","department":"Core","initials":"K","createdAt":"2026-12-03"},"workspaces":[{"id":1,"name":"Space","ownerId":1}],"token":"tok-123"}"#
                } else if first_line.starts_with("GET /api/docs") {
                    r#"{"docs":[{"id":7,"workspaceId":1,"parentId":null,"title":"Spec","icon":"📄","kind":"doc","creatorName":"Kay","location":"Root","starred":false,"pinned":false,"trashed":false,"deletedAt":null,"createdAt":"2026-12-03","updatedAt":"2026-12-03"}]}"#
                } else if first_line.starts_with("POST /api/dlp/check") {
                    r#"{"allowed":false,"blocked":true,"severity":"high","matches":["secret-key"],"summary":"1 match"}"#
                } else {
                    r#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });

        let mut client = OpenLarkHttpClient::new(format!("http://{addr}")).unwrap();
        let me = client.login("kay@openlark.dev", "pw").unwrap();
        assert_eq!(me.user.name, "Kay");
        assert_eq!(client.bearer_token(), Some("tok-123"));

        let docs = client.list_docs().unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].title, "Spec");

        let dlp = client.run_dlp_check("secret-key", Some(7)).unwrap();
        assert!(dlp.blocked);
        assert_eq!(dlp.matches, vec!["secret-key"]);

        let mcp = client.mcp_call("tools/list", json!({})).unwrap();
        assert_eq!(mcp["result"]["ok"], true);

        srv.join().unwrap();
    }
}
