//! OpenPencil design storage, REST/WebSocket endpoints, Cloud Doc embedding & backlinks,
//! workspace search/RAG augmentation, and Built-in AI Harness configuration & generation.

use std::collections::HashSet;
use std::convert::Infallible;

use axum::{
    body::Bytes,
    extract::{
        ws::{Message, WebSocket},
        Path as AxumPath, Query, State, WebSocketUpgrade,
    },
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use openlark_core::model::{AiCitation, DocContent, DocMeta, User};
use openlark_core::openpencil::{
    create_starter_op_doc, export_op_code, extract_design_refs_from_markdown,
    extract_op_text_index, format_openpencil_markdown_block, generate_op_design_offline,
    lint_op_document, render_op_to_svg, DesignAiGenerateRequest, DesignAiGenerateResponse,
    DesignCodeResponse, DesignEmbedResponse, DesignLintResponse, DesignRecord, DesignTemplateInfo,
    HarnessConfigUpdate, HarnessConfigView, OpCodeTarget, OpDocument, OpTemplateKind,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::collab_doc::EditError;
use crate::db::StoredHarnessConfig;
use crate::routes::{client_ip_public, record_audit_public, require_auth_public};
use crate::security::{check_dlp, seal_secret, unseal_secret};
use crate::state::AppState;

const DEFAULT_HARNESS_BASE_URL: &str = "https://api.openai.com/v1";
const DEFAULT_HARNESS_MODEL: &str = "gpt-4o-mini";
const DEFAULT_HARNESS_SYSTEM_PROMPT: &str =
    "You are OpenLark's built-in OpenPencil design harness. Return ONLY valid OpenPencil (.op) JSON matching the OpDocument schema (version, name, variables, pages/children).";

fn err_resp(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "error": msg.into() }))).into_response()
}

fn user_role(state: &AppState, user_id: u64) -> String {
    state
        .db
        .user_by_id(user_id)
        .ok()
        .flatten()
        .map(|r| r.role)
        .unwrap_or_else(|| "member".to_string())
}

fn check_write_rbac(state: &AppState, user: &User) -> Option<Response> {
    let role = user_role(state, user.id).to_ascii_lowercase();
    if matches!(role.as_str(), "viewer" | "guest" | "readonly") {
        return Some(err_resp(
            StatusCode::FORBIDDEN,
            "insufficient role permissions to modify designs",
        ));
    }
    None
}

fn check_delete_rbac(state: &AppState, user: &User, owner_id: u64) -> Option<Response> {
    if let Some(r) = check_write_rbac(state, user) {
        return Some(r);
    }
    let role = user_role(state, user.id).to_ascii_lowercase();
    if user.id != owner_id && !matches!(role.as_str(), "owner" | "admin") {
        return Some(err_resp(
            StatusCode::FORBIDDEN,
            "only the design owner or workspace admin may delete this design",
        ));
    }
    None
}

async fn enforce_design_dlp(
    state: &AppState,
    ws_id: u64,
    actor: &User,
    resource_id: &str,
    text: &str,
    ip: &str,
) -> Option<Response> {
    let (policy, custom_rules) = state.db.get_security_policy(ws_id).unwrap_or_default();
    if !policy.dlp_enabled {
        return None;
    }
    let dlp = check_dlp(text, &custom_rules);
    if dlp.blocked {
        record_audit_public(
            state,
            ws_id,
            actor,
            "dlp.blocked",
            "design",
            resource_id,
            &dlp.summary,
            ip,
        )
        .await;
        return Some(
            (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "dlp_blocked", "dlp": dlp })),
            )
                .into_response(),
        );
    }
    None
}

fn parse_op_payload(
    op_json: Option<&str>,
    document: Option<&Value>,
) -> Result<(OpDocument, String), String> {
    if let Some(raw) = op_json {
        let doc = OpDocument::from_op_json(raw)?;
        let normalized = doc.to_op_json_pretty()?;
        return Ok((doc, normalized));
    }
    if let Some(val) = document {
        let raw = serde_json::to_string(val).map_err(|e| format!("serialize document: {e}"))?;
        let doc = OpDocument::from_op_json(&raw)?;
        let normalized = doc.to_op_json_pretty()?;
        return Ok((doc, normalized));
    }
    Err("missing opJson or document payload".to_string())
}

fn mask_api_key(raw: &str) -> String {
    let trimmed = raw.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "****".to_string();
    }
    let prefix: String = chars.iter().take(4).collect();
    let suffix: String = chars.iter().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("{prefix}...{suffix}")
}

fn sanitize_filename(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            out.push(ch);
        } else if ch.is_whitespace() {
            out.push('-');
        }
    }
    let cleaned = out.trim_matches(|c| c == '-' || c == '.');
    if cleaned.is_empty() {
        "design".to_string()
    } else {
        cleaned.to_string()
    }
}

fn extract_json_object_from_llm(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        return Some(trimmed);
    }
    // Strip ```json ... ``` or ```openpencil ... ``` fences
    for fence in ["```openpencil", "```json", "```"] {
        if let Some(start) = trimmed.find(fence) {
            let after = &trimmed[start + fence.len()..];
            let body = after.trim_start_matches(['\r', '\n']);
            if let Some(end) = body.find("```") {
                let candidate = body[..end].trim();
                if candidate.starts_with('{') && candidate.ends_with('}') {
                    return Some(candidate);
                }
            }
        }
    }
    let first = trimmed.find('{')?;
    let last = trimmed.rfind('}')?;
    if last > first {
        Some(&trimmed[first..=last])
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Query / Request Structs
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListDesignsQuery {
    #[serde(default)]
    pub workspace_id: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateDesignBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub op_json: Option<String>,
    #[serde(default)]
    pub document: Option<Value>,
    #[serde(default)]
    pub workspace_id: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDesignBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub op_json: Option<String>,
    #[serde(default)]
    pub document: Option<Value>,
    #[serde(default)]
    pub summary: Option<String>,
}

#[derive(Deserialize)]
pub struct PageQuery {
    #[serde(default)]
    pub page: usize,
}

#[derive(Deserialize)]
pub struct CodeQuery {
    #[serde(default = "default_code_target")]
    pub target: String,
    #[serde(default)]
    pub page: usize,
}

fn default_code_target() -> String {
    "html".to_string()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FromTemplateBody {
    pub template: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbedOpenPencilBody {
    #[serde(default)]
    pub op_json: Option<String>,
    #[serde(default)]
    pub document: Option<Value>,
    #[serde(default)]
    pub design_id: Option<u64>,
    #[serde(default)]
    pub page: Option<usize>,
    #[serde(default)]
    pub append_to_doc: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessQuery {
    #[serde(default)]
    pub workspace_id: Option<u64>,
}

// ---------------------------------------------------------------------------
// CRUD & Design Operations Handlers
// ---------------------------------------------------------------------------

pub async fn list_designs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<ListDesignsQuery>,
) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    match state.db.list_designs(q.workspace_id) {
        Ok(designs) => Json(json!({ "designs": designs })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn create_design(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateDesignBody>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Some(r) = check_write_rbac(&state, &ctx.user) {
        return r;
    }
    let (mut doc, _) = match parse_op_payload(body.op_json.as_deref(), body.document.as_ref()) {
        Ok(pair) => pair,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
    };
    let title = body
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            if doc.name.trim().is_empty() {
                "Untitled Design".to_string()
            } else {
                doc.name.clone()
            }
        });
    doc.name = title.clone();
    let op_json = match doc.to_op_json_pretty() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
    };

    let ws_id = body.workspace_id.unwrap_or(1);
    let text_index = extract_op_text_index(&doc);
    let ip = client_ip_public(&headers);
    if let Some(r) = enforce_design_dlp(&state, ws_id, &ctx.user, "new", &text_index, &ip).await {
        return r;
    }

    match state.db.create_design(
        ws_id,
        ctx.user.id,
        &title,
        &op_json,
        &text_index,
        doc.pages.len(),
        doc.total_node_count(),
        &ctx.user.name,
        "Initial version",
    ) {
        Ok(rec) => {
            record_audit_public(
                &state,
                ws_id,
                &ctx.user,
                "design.create",
                "design",
                &rec.id.to_string(),
                &format!("created design '{}'", rec.title),
                &ip,
            )
            .await;
            (StatusCode::CREATED, Json(rec)).into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn get_design(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    match state.db.get_design(id) {
        Ok(Some(rec)) => Json(rec).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn update_design(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<UpdateDesignBody>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "PUT").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Some(r) = check_write_rbac(&state, &ctx.user) {
        return r;
    }
    let existing = match state.db.get_design(id) {
        Ok(Some(rec)) => rec,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let (mut doc, _) = match parse_op_payload(body.op_json.as_deref(), body.document.as_ref()) {
        Ok(pair) => pair,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
    };
    let title = body
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            if doc.name.trim().is_empty() {
                existing.title.clone()
            } else {
                doc.name.clone()
            }
        });
    doc.name = title.clone();
    let op_json = match doc.to_op_json_pretty() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
    };

    let text_index = extract_op_text_index(&doc);
    let ip = client_ip_public(&headers);
    if let Some(r) = enforce_design_dlp(
        &state,
        existing.workspace_id,
        &ctx.user,
        &id.to_string(),
        &text_index,
        &ip,
    )
    .await
    {
        return r;
    }

    let summary = body
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Updated design");

    match state.db.update_design(
        id,
        &title,
        &op_json,
        &text_index,
        doc.pages.len(),
        doc.total_node_count(),
        &ctx.user.name,
        summary,
    ) {
        Ok(Some(rec)) => {
            record_audit_public(
                &state,
                rec.workspace_id,
                &ctx.user,
                "design.update",
                "design",
                &rec.id.to_string(),
                &format!("updated design '{}' to v{}", rec.title, rec.version),
                &ip,
            )
            .await;
            broadcast_design_update(&state, &rec, &ctx.user.name).await;
            Json(rec).into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn delete_design(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "DELETE").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let existing = match state.db.get_design(id) {
        Ok(Some(rec)) => rec,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if let Some(r) = check_delete_rbac(&state, &ctx.user, existing.owner_id) {
        return r;
    }
    let ip = client_ip_public(&headers);
    match state.db.delete_design(id) {
        Ok(true) => {
            record_audit_public(
                &state,
                existing.workspace_id,
                &ctx.user,
                "design.delete",
                "design",
                &id.to_string(),
                &format!("deleted design '{}'", existing.title),
                &ip,
            )
            .await;
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn get_design_svg(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Query(q): Query<PageQuery>,
) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let rec = match state.db.get_design(id) {
        Ok(Some(r)) => r,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let doc = match OpDocument::from_op_json(&rec.op_json) {
        Ok(d) => d,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if q.page >= doc.pages.len() {
        return err_resp(
            StatusCode::BAD_REQUEST,
            format!("page {} out of bounds (total pages: {})", q.page, doc.pages.len()),
        );
    }
    let svg = render_op_to_svg(&doc, q.page);
    ([(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")], svg).into_response()
}

pub async fn get_design_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Query(q): Query<CodeQuery>,
) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let Some(target) = OpCodeTarget::from_str_loose(&q.target) else {
        return err_resp(
            StatusCode::BAD_REQUEST,
            format!(
                "unsupported code target '{}'; expected one of: html, react, css, arkts",
                q.target
            ),
        );
    };
    let rec = match state.db.get_design(id) {
        Ok(Some(r)) => r,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let doc = match OpDocument::from_op_json(&rec.op_json) {
        Ok(d) => d,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if q.page >= doc.pages.len() {
        return err_resp(
            StatusCode::BAD_REQUEST,
            format!("page {} out of bounds (total pages: {})", q.page, doc.pages.len()),
        );
    }
    let code = export_op_code(&doc, q.page, target);
    Json(DesignCodeResponse {
        design_id: id,
        page: q.page,
        target: target.as_str().to_string(),
        code,
    })
    .into_response()
}

pub async fn get_design_lint(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Query(q): Query<PageQuery>,
) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let rec = match state.db.get_design(id) {
        Ok(Some(r)) => r,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let doc = match OpDocument::from_op_json(&rec.op_json) {
        Ok(d) => d,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if q.page >= doc.pages.len() {
        return err_resp(
            StatusCode::BAD_REQUEST,
            format!("page {} out of bounds (total pages: {})", q.page, doc.pages.len()),
        );
    }
    let issues = lint_op_document(&doc, q.page);
    Json(DesignLintResponse {
        design_id: id,
        page: q.page,
        issue_count: issues.len(),
        issues,
    })
    .into_response()
}

pub async fn list_design_versions(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    match state.db.get_design(id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    match state.db.list_design_versions(id) {
        Ok(versions) => Json(json!({ "versions": versions })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn restore_design_version(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, version)): AxumPath<(u64, u64)>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Some(r) = check_write_rbac(&state, &ctx.user) {
        return r;
    }
    let existing = match state.db.get_design(id) {
        Ok(Some(rec)) => rec,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let (title, op_json) = match state.db.get_design_version(id, version) {
        Ok(Some(pair)) => pair,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "design version not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let doc = match OpDocument::from_op_json(&op_json) {
        Ok(d) => d,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let text_index = extract_op_text_index(&doc);
    let ip = client_ip_public(&headers);
    match state.db.update_design(
        id,
        &title,
        &op_json,
        &text_index,
        doc.pages.len(),
        doc.total_node_count(),
        &ctx.user.name,
        &format!("Restored from version {version}"),
    ) {
        Ok(Some(rec)) => {
            record_audit_public(
                &state,
                existing.workspace_id,
                &ctx.user,
                "design.restore",
                "design",
                &rec.id.to_string(),
                &format!("restored design '{}' from v{version} to v{}", rec.title, rec.version),
                &ip,
            )
            .await;
            broadcast_design_update(&state, &rec, &ctx.user.name).await;
            Json(rec).into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn import_design(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Some(r) = check_write_rbac(&state, &ctx.user) {
        return r;
    }
    let raw_str = match std::str::from_utf8(&body) {
        Ok(s) if !s.trim().is_empty() => s.trim(),
        _ => return err_resp(StatusCode::BAD_REQUEST, "empty or non-UTF8 .op upload body"),
    };

    // Accept either a raw `.op` JSON document OR a wrapper `{ opJson?, document?, title?, workspaceId? }`.
    let (mut doc, explicit_title, ws_id) = match serde_json::from_str::<Value>(raw_str) {
        Ok(Value::Object(ref map)) if map.contains_key("opJson") || map.contains_key("document") => {
            let title = map
                .get("title")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let ws_id = map.get("workspaceId").and_then(Value::as_u64).unwrap_or(1);
            let op_str = map.get("opJson").and_then(Value::as_str);
            let doc_val = map.get("document");
            match parse_op_payload(op_str, doc_val) {
                Ok((d, _)) => (d, title, ws_id),
                Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
            }
        }
        _ => match OpDocument::from_op_json(raw_str) {
            Ok(d) => (d, None, 1),
            Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
        },
    };

    let title = explicit_title
        .or_else(|| {
            let trimmed = doc.name.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        })
        .unwrap_or_else(|| "Imported Design".to_string());
    doc.name = title.clone();
    let op_json = match doc.to_op_json_pretty() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
    };

    let text_index = extract_op_text_index(&doc);
    let ip = client_ip_public(&headers);
    if let Some(r) = enforce_design_dlp(&state, ws_id, &ctx.user, "import", &text_index, &ip).await {
        return r;
    }

    match state.db.create_design(
        ws_id,
        ctx.user.id,
        &title,
        &op_json,
        &text_index,
        doc.pages.len(),
        doc.total_node_count(),
        &ctx.user.name,
        "Imported from .op file",
    ) {
        Ok(rec) => {
            record_audit_public(
                &state,
                ws_id,
                &ctx.user,
                "design.import",
                "design",
                &rec.id.to_string(),
                &format!("imported design '{}'", rec.title),
                &ip,
            )
            .await;
            (StatusCode::CREATED, Json(rec)).into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn export_design(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let rec = match state.db.get_design(id) {
        Ok(Some(r)) => r,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let filename = format!("{}.op", sanitize_filename(&rec.title));
    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    if let Ok(disp) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        resp_headers.insert(header::CONTENT_DISPOSITION, disp);
    }
    (StatusCode::OK, resp_headers, rec.op_json).into_response()
}

pub async fn list_design_templates(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let templates: Vec<DesignTemplateInfo> = OpTemplateKind::all()
        .iter()
        .map(|&kind| {
            let doc = create_starter_op_doc(kind);
            DesignTemplateInfo {
                kind: kind.slug().to_string(),
                name: kind.title().to_string(),
                description: kind.description().to_string(),
                page_count: doc.pages.len(),
                node_count: doc.total_node_count(),
            }
        })
        .collect();
    Json(json!({ "templates": templates })).into_response()
}

pub async fn create_design_from_template(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<FromTemplateBody>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Some(r) = check_write_rbac(&state, &ctx.user) {
        return r;
    }
    let Some(kind) = OpTemplateKind::from_str_loose(&body.template) else {
        return err_resp(
            StatusCode::BAD_REQUEST,
            format!(
                "unknown template '{}'; available: ui-card, mobile-screen, landing-hero, architecture-diagram, component-kit",
                body.template
            ),
        );
    };
    let mut doc = create_starter_op_doc(kind);
    let title = body
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| doc.name.clone());
    doc.name = title.clone();
    let op_json = match doc.to_op_json_pretty() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let ws_id = body.workspace_id.unwrap_or(1);
    let text_index = extract_op_text_index(&doc);
    let ip = client_ip_public(&headers);
    match state.db.create_design(
        ws_id,
        ctx.user.id,
        &title,
        &op_json,
        &text_index,
        doc.pages.len(),
        doc.total_node_count(),
        &ctx.user.name,
        &format!("Created from template '{}'", kind.slug()),
    ) {
        Ok(rec) => {
            record_audit_public(
                &state,
                ws_id,
                &ctx.user,
                "design.create_from_template",
                "design",
                &rec.id.to_string(),
                &format!("created design '{}' from template '{}'", rec.title, kind.slug()),
                &ip,
            )
            .await;
            (StatusCode::CREATED, Json(rec)).into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ---------------------------------------------------------------------------
// Cloud Doc Embed & Backlinks
// ---------------------------------------------------------------------------

pub async fn embed_openpencil_in_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(doc_id): AxumPath<u64>,
    body: Bytes,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Some(r) = check_write_rbac(&state, &ctx.user) {
        return r;
    }

    // Verify doc exists
    {
        let guard = state.inner.read().await;
        if !guard.snapshot.docs.iter().any(|d| d.id == doc_id && !d.trashed) {
            return err_resp(StatusCode::NOT_FOUND, "doc not found");
        }
    }

    let raw_str = match std::str::from_utf8(&body) {
        Ok(s) if !s.trim().is_empty() => s.trim(),
        _ => return err_resp(StatusCode::BAD_REQUEST, "empty embed body"),
    };

    // Accept either `{ opJson?, document?, designId?, page?, appendToDoc? }` or raw `.op` JSON.
    let (mut doc, design_id, page_idx, append_to_doc) =
        match serde_json::from_str::<EmbedOpenPencilBody>(raw_str) {
            Ok(req) if req.op_json.is_some() || req.document.is_some() || req.design_id.is_some() => {
                let doc = if req.op_json.is_some() || req.document.is_some() {
                    match parse_op_payload(req.op_json.as_deref(), req.document.as_ref()) {
                        Ok((d, _)) => d,
                        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
                    }
                } else if let Some(did) = req.design_id {
                    match state.db.get_design(did) {
                        Ok(Some(rec)) => match OpDocument::from_op_json(&rec.op_json) {
                            Ok(d) => d,
                            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
                        },
                        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "design not found"),
                        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
                    }
                } else {
                    return err_resp(StatusCode::BAD_REQUEST, "missing opJson, document, or designId");
                };
                (doc, req.design_id, req.page.unwrap_or(0), req.append_to_doc)
            }
            _ => match OpDocument::from_op_json(raw_str) {
                Ok(d) => (d, None, 0, false),
                Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
            },
        };

    // Resolve referenced design_id from explicit field or `doc.extra["x-openlark-design-id"]`
    let resolved_design_id = design_id.or_else(|| {
        doc.extra.get("x-openlark-design-id").and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
        })
    });
    if let Some(did) = resolved_design_id {
        doc.extra
            .insert("x-openlark-design-id".to_string(), json!(did));
        let _ = state.db.link_design_to_doc(did, doc_id);
    }

    let safe_page = page_idx.min(doc.pages.len().saturating_sub(1));
    let svg = render_op_to_svg(&doc, safe_page);
    let markdown_block = match format_openpencil_markdown_block(&doc) {
        Ok(b) => b,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    if append_to_doc {
        let edited = append_doc_block(&state, doc_id, ctx.user.id, &markdown_block).await;
        match edited {
            Ok(_) => {}
            Err(EditError::Failed(e)) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
            Err(_) => return err_resp(StatusCode::NOT_FOUND, "doc content not found"),
        }
    }

    Json(DesignEmbedResponse {
        doc_id,
        design_id: resolved_design_id,
        name: if doc.name.trim().is_empty() {
            "Untitled Design".to_string()
        } else {
            doc.name.clone()
        },
        page: safe_page,
        page_count: doc.pages.len(),
        node_count: doc.total_node_count(),
        svg,
        markdown_block,
    })
    .into_response()
}

pub async fn get_design_backlinks(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    match state.db.get_design(id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }

    let mut ref_doc_ids: HashSet<u64> = state
        .db
        .list_design_backlink_doc_ids(id)
        .unwrap_or_default()
        .into_iter()
        .collect();

    let guard = state.inner.read().await;
    for content in &guard.snapshot.doc_contents {
        let refs = extract_design_refs_from_markdown(&content.markdown);
        if refs.contains(&id) {
            ref_doc_ids.insert(content.doc_id);
        }
    }

    let references: Vec<DocMeta> = guard
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && ref_doc_ids.contains(&d.id))
        .cloned()
        .collect();

    Json(json!({
        "designId": id,
        "references": references,
    }))
    .into_response()
}

/// Syncs `design_doc_refs` whenever a Cloud Doc's Markdown content is saved.
/// Adds a Markdown block at the end of a document.
pub(crate) async fn append_doc_block(
    state: &AppState,
    doc_id: u64,
    author_id: u64,
    block: &str,
) -> Result<DocContent, EditError<Infallible>> {
    state
        .collab_hub
        .edit_doc_markdown(doc_id, author_id, &state.db, &state.inner, |c| {
            let gap = match c.markdown.as_str() {
                "" => "",
                md if md.ends_with('\n') => "\n",
                _ => "\n\n",
            };
            Ok(format!("{}{gap}{block}\n", c.markdown))
        })
        .await
}

pub fn sync_doc_markdown_design_refs(state: &AppState, doc_id: u64, markdown: &str) {
    let refs = extract_design_refs_from_markdown(markdown);
    let _ = state.db.sync_doc_design_refs(doc_id, &refs);
}

// ---------------------------------------------------------------------------
// Workspace Search & RAG Helper for Designs
// ---------------------------------------------------------------------------

/// Appends matching stored designs as citations to a `WorkspaceAskResponse`.
pub fn augment_rag_with_designs(
    state: &AppState,
    question: &str,
    citations: &mut Vec<AiCitation>,
    answer: &mut String,
) {
    let q = question.trim();
    if q.is_empty() {
        return;
    }
    let terms: Vec<String> = q
        .to_ascii_lowercase()
        .split(|c: char| c.is_whitespace() || "，。？！、,.?!:;()（）[]{}".contains(c))
        .filter(|t| t.len() >= 2)
        .map(ToString::to_string)
        .collect();

    let all = state.db.search_designs("").unwrap_or_default();
    let mut matched = Vec::new();
    let q_low = q.to_ascii_lowercase();
    for (summary, text_index) in all {
        let hay = format!("{} {}", summary.title, text_index).to_ascii_lowercase();
        let hit = hay.contains(&q_low) || terms.iter().any(|t| hay.contains(t.as_str()));
        if hit {
            matched.push((summary, text_index));
        }
    }

    for (summary, text_index) in matched.into_iter().take(4) {
        let snippet: String = text_index.chars().take(160).collect();
        citations.push(AiCitation {
            source_type: "design".to_string(),
            source_id: summary.id,
            title: summary.title.clone(),
            snippet: snippet.clone(),
            score: None,
            memory_id: None,
            explain: Vec::new(),
        });
        if !answer.contains(&summary.title) {
            if !answer.is_empty() && !answer.ends_with('\n') {
                answer.push('\n');
            }
            answer.push_str(&format!("- [Design] {}: {}", summary.title, snippet));
        }
    }
}

// ---------------------------------------------------------------------------
// Built-in AI Harness Config & Design Generation
// ---------------------------------------------------------------------------

fn stored_to_harness_view(cfg: Option<StoredHarnessConfig>) -> HarnessConfigView {
    match cfg {
        Some(c) => HarnessConfigView {
            base_url: c.base_url,
            model: c.model,
            temperature: c.temperature,
            system_prompt: c.system_prompt,
            has_api_key: c.api_key_enc.is_some(),
            api_key_masked: c.api_key_masked,
            updated_at: Some(c.updated_at),
        },
        None => HarnessConfigView {
            base_url: DEFAULT_HARNESS_BASE_URL.to_string(),
            model: DEFAULT_HARNESS_MODEL.to_string(),
            temperature: 0.2,
            system_prompt: DEFAULT_HARNESS_SYSTEM_PROMPT.to_string(),
            has_api_key: false,
            api_key_masked: None,
            updated_at: None,
        },
    }
}

pub async fn get_harness_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HarnessQuery>,
) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let ws_id = q.workspace_id.unwrap_or(1);
    match state.db.get_harness_config(ws_id) {
        Ok(cfg) => Json(stored_to_harness_view(cfg)).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn put_harness_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HarnessQuery>,
    Json(req): Json<HarnessConfigUpdate>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "PUT").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Some(r) = check_write_rbac(&state, &ctx.user) {
        return r;
    }
    let ws_id = q.workspace_id.unwrap_or(1);
    let existing = state.db.get_harness_config(ws_id).ok().flatten();

    let base_url = if req.base_url.trim().is_empty() {
        DEFAULT_HARNESS_BASE_URL.to_string()
    } else {
        req.base_url.trim().trim_end_matches('/').to_string()
    };
    let model = if req.model.trim().is_empty() {
        DEFAULT_HARNESS_MODEL.to_string()
    } else {
        req.model.trim().to_string()
    };
    let temperature = req
        .temperature
        .or_else(|| existing.as_ref().map(|e| e.temperature))
        .unwrap_or(0.2)
        .clamp(0.0, 2.0);
    let system_prompt = req
        .system_prompt
        .or_else(|| existing.as_ref().map(|e| e.system_prompt.clone()))
        .unwrap_or_else(|| DEFAULT_HARNESS_SYSTEM_PROMPT.to_string());

    let (api_key_enc, api_key_masked) = match req.api_key {
        Some(raw) if raw.trim().is_empty() => (None, None),
        Some(raw) => {
            let trimmed = raw.trim();
            match seal_secret(&state.db.server_key, trimmed.as_bytes()) {
                Ok(enc) => (Some(enc), Some(mask_api_key(trimmed))),
                Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
            }
        }
        None => (
            existing.as_ref().and_then(|e| e.api_key_enc.clone()),
            existing.as_ref().and_then(|e| e.api_key_masked.clone()),
        ),
    };

    let stored = StoredHarnessConfig {
        workspace_id: ws_id,
        base_url,
        model,
        api_key_enc,
        api_key_masked,
        temperature,
        system_prompt,
        updated_by: ctx.user.id,
        updated_at: chrono::Utc::now().to_rfc3339(),
    };

    if let Err(e) = state.db.save_harness_config(&stored) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    let ip = client_ip_public(&headers);
    record_audit_public(
        &state,
        ws_id,
        &ctx.user,
        "ai_harness.config.update",
        "workspace",
        &ws_id.to_string(),
        &format!("updated built-in AI Harness config (model: {})", stored.model),
        &ip,
    )
    .await;

    Json(stored_to_harness_view(Some(stored))).into_response()
}

pub async fn ai_generate_design(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(req): Json<DesignAiGenerateRequest>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Some(r) = check_write_rbac(&state, &ctx.user) {
        return r;
    }
    let ip = client_ip_public(&headers);
    match ai_generate_design_internal(&state, id, &req, &ctx.user, &ip).await {
        Ok(resp) => Json(resp).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

/// Core Built-in Harness design generator shared by REST (`POST /api/designs/{id}/ai-generate`)
/// and Server MCP (`design_ai_generate`).
pub async fn ai_generate_design_internal(
    state: &AppState,
    id: u64,
    req: &DesignAiGenerateRequest,
    actor: &User,
    ip: &str,
) -> Result<DesignAiGenerateResponse, (StatusCode, String)> {
    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "prompt must not be empty".to_string()));
    }

    let existing = state
        .db
        .get_design(id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "design not found".to_string()))?;

    let current_doc = OpDocument::from_op_json(&existing.op_json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let page_idx = req
        .page
        .unwrap_or(0)
        .min(current_doc.pages.len().saturating_sub(1));
    let replace_mode = req
        .mode
        .as_deref()
        .is_some_and(|m| m.eq_ignore_ascii_case("replace"));

    // 1. Try the configured workspace Built-in Harness OpenAI-compatible API if an API key is sealed.
    let mut generated: Option<(OpDocument, String, String)> = None;
    if let Ok(Some(cfg)) = state.db.get_harness_config(existing.workspace_id) {
        if let Some(enc_key) = cfg.api_key_enc.as_deref() {
            if let Ok(raw_key) = unseal_secret(&state.db.server_key, enc_key) {
                let api_key = String::from_utf8_lossy(&raw_key).to_string();
                let sys = if cfg.system_prompt.trim().is_empty() {
                    DEFAULT_HARNESS_SYSTEM_PROMPT
                } else {
                    cfg.system_prompt.as_str()
                };
                let user_msg = if replace_mode {
                    format!("Create a complete OpenPencil (.op) JSON document for:\n{prompt}")
                } else {
                    format!(
                        "Refine the following OpenPencil (.op) JSON document according to the instruction.\nInstruction: {prompt}\n\nCurrent .op JSON:\n{}",
                        existing.op_json
                    )
                };
                let url = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
                if let Ok(resp) = state
                    .http_client
                    .post(&url)
                    .bearer_auth(&api_key)
                    .json(&json!({
                        "model": cfg.model,
                        "temperature": cfg.temperature,
                        "messages": [
                            { "role": "system", "content": sys },
                            { "role": "user", "content": user_msg }
                        ]
                    }))
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(val) = resp.json::<Value>().await {
                            if let Some(content) = val
                                .pointer("/choices/0/message/content")
                                .and_then(Value::as_str)
                            {
                                if let Some(json_slice) = extract_json_object_from_llm(content) {
                                    if let Ok(doc) = OpDocument::from_op_json(json_slice) {
                                        let summary = format!(
                                            "Generated via Built-in Harness ({}) — {} nodes",
                                            cfg.model,
                                            doc.total_node_count()
                                        );
                                        generated = Some((doc, format!("harness:{}", cfg.model), summary));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Deterministic pure-Rust offline Built-in Harness fallback
    let (mut next_doc, engine, summary) = match generated {
        Some(triple) => triple,
        None => {
            let base = if replace_mode { None } else { Some(&current_doc) };
            let (doc, sum) = generate_op_design_offline(base, prompt, page_idx);
            (doc, "builtin-offline".to_string(), sum)
        }
    };

    if next_doc.name.trim().is_empty() {
        next_doc.name = existing.title.clone();
    }
    let next_title = next_doc.name.clone();
    let op_json = next_doc
        .to_op_json_pretty()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let text_index = extract_op_text_index(&next_doc);

    let (policy, custom_rules) = state
        .db
        .get_security_policy(existing.workspace_id)
        .unwrap_or_default();
    if policy.dlp_enabled {
        let dlp = check_dlp(&text_index, &custom_rules);
        if dlp.blocked {
            record_audit_public(
                state,
                existing.workspace_id,
                actor,
                "dlp.blocked",
                "design",
                &id.to_string(),
                &dlp.summary,
                ip,
            )
            .await;
            return Err((StatusCode::FORBIDDEN, format!("dlp_blocked: {}", dlp.summary)));
        }
    }

    let updated = state
        .db
        .update_design(
            id,
            &next_title,
            &op_json,
            &text_index,
            next_doc.pages.len(),
            next_doc.total_node_count(),
            &actor.name,
            &format!("AI Harness ({engine}): {}", prompt.chars().take(60).collect::<String>()),
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "design not found".to_string()))?;

    record_audit_public(
        state,
        existing.workspace_id,
        actor,
        "design.ai_generate",
        "design",
        &id.to_string(),
        &format!("ai generated via {engine}: {summary}"),
        ip,
    )
    .await;

    broadcast_design_update(state, &updated, &actor.name).await;

    let safe_page = page_idx.min(next_doc.pages.len().saturating_sub(1));
    let svg = render_op_to_svg(&next_doc, safe_page);

    Ok(DesignAiGenerateResponse {
        design: updated,
        engine,
        summary,
        svg,
    })
}

// ---------------------------------------------------------------------------
// Real-time WebSocket Room (`/api/designs/{id}/ws`)
// ---------------------------------------------------------------------------

async fn broadcast_design_update(state: &AppState, rec: &DesignRecord, author: &str) {
    let room = format!("design:{}", rec.id);
    state
        .broadcast_room(
            &room,
            json!({
                "type": "design_updated",
                "designId": rec.id,
                "version": rec.version,
                "title": rec.title,
                "opJson": rec.op_json,
                "author": author,
                "updatedAt": rec.updated_at,
            }),
        )
        .await;
}

pub async fn ws_design_sync(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    ws: WebSocketUpgrade,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let initial = match state.db.get_design(id) {
        Ok(Some(rec)) => rec,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "design not found"),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    ws.on_upgrade(move |socket| handle_design_ws(state, initial, ctx.user, socket))
}

async fn handle_design_ws(
    state: AppState,
    initial: DesignRecord,
    user: User,
    mut socket: WebSocket,
) {
    let design_id = initial.id;
    let room = format!("design:{design_id}");
    let tx = state.room_sender(&room).await;
    let mut rx = tx.subscribe();

    let _ = socket
        .send(Message::Text(
            json!({
                "type": "design_state",
                "designId": design_id,
                "version": initial.version,
                "title": initial.title,
                "opJson": initial.op_json,
            })
            .to_string()
            .into(),
        ))
        .await;

    loop {
        tokio::select! {
            inbound = socket.recv() => {
                match inbound {
                    Some(Ok(Message::Text(text))) => {
                        let raw = text.to_string();
                        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                            let msg_type = val.get("type").and_then(Value::as_str).unwrap_or("");
                            if msg_type == "design_update" {
                                if let Some(op_json) = val.get("opJson").and_then(Value::as_str) {
                                    if let Ok(mut doc) = OpDocument::from_op_json(op_json) {
                                        let title = val
                                            .get("title")
                                            .and_then(Value::as_str)
                                            .filter(|s| !s.trim().is_empty())
                                            .map(ToString::to_string)
                                            .unwrap_or_else(|| {
                                                if doc.name.trim().is_empty() {
                                                    initial.title.clone()
                                                } else {
                                                    doc.name.clone()
                                                }
                                            });
                                        doc.name = title.clone();
                                        if let Ok(pretty) = doc.to_op_json_pretty() {
                                            let text_index = extract_op_text_index(&doc);
                                            if let Ok(Some(updated)) = state.db.update_design(
                                                design_id,
                                                &title,
                                                &pretty,
                                                &text_index,
                                                doc.pages.len(),
                                                doc.total_node_count(),
                                                &user.name,
                                                "Realtime collaborative update",
                                            ) {
                                                broadcast_design_update(&state, &updated, &user.name).await;
                                            }
                                        }
                                    }
                                }
                                continue;
                            }
                        }
                        let _ = tx.send(raw);
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
            outbound = rx.recv() => {
                if let Ok(msg) = outbound {
                    if socket.send(Message::Text(msg.into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    }
}
