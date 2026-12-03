use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tower_http::cors::CorsLayer;

use jiange_core::formula::recalculate_worksheet;
use jiange_core::model::*;
use jiange_core::rag::ask_workspace_local;

use crate::mcp;
use crate::state::AppState;

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/health", get(healthz))
        .route("/api/snapshot", get(get_snapshot))
        .route("/api/auth/register", post(register))
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/me", get(get_me))
        .route("/api/workspaces", get(list_workspaces))
        .route("/api/org", get(list_org))
        .route("/api/docs", get(list_docs).post(create_doc))
        .route("/api/docs/{id}", get(get_doc).patch(patch_doc).delete(delete_doc))
        .route("/api/docs/{id}/content", get(get_doc_content).put(put_doc_content))
        .route("/api/docs/{id}/comments", get(list_doc_comments).post(add_doc_comment))
        .route("/api/docs/{id}/star", put(star_doc).delete(unstar_doc))
        .route("/api/docs/{id}/pin", put(pin_doc).delete(unpin_doc))
        .route("/api/docs/{id}/trash", post(trash_doc))
        .route("/api/docs/{id}/restore", post(restore_doc))
        .route("/api/recent", get(list_docs))
        .route("/api/favorites", get(list_favorites))
        .route("/api/pins", get(list_pins))
        .route("/api/trash", get(list_trash))
        .route("/api/search", get(search_workspace))
        .route("/api/sheets/{id}", get(get_sheet))
        .route("/api/sheets/{id}/cells", post(patch_sheet_cells))
        .route("/api/bases/{id}", get(get_base))
        .route("/api/bases/{id}/records", post(create_base_record))
        .route("/api/bases/{id}/records/{rid}", axum::routing::patch(patch_base_record))
        .route("/api/slides/{id}", get(get_slides))
        .route("/api/slides/{id}/pages", post(add_slide_page))
        .route("/api/boards/{id}", get(get_board))
        .route("/api/boards/{id}/nodes", post(add_board_node))
        .route("/api/channels", get(list_channels).post(create_channel))
        .route("/api/channels/{id}/messages", get(list_messages).post(send_message))
        .route("/api/notifications", get(list_notifications))
        .route("/api/notifications/read", post(mark_notifications_read))
        .route("/api/ai/ask-workspace", post(ask_workspace))
        .route("/api/ai/tools", get(list_ai_tools))
        .route("/api/ai/tools/{name}", post(call_ai_tool))
        .route("/api/mcp", post(mcp_endpoint))
        .route("/api/sync/{room}", get(ws_sync))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

fn extract_token(headers: &HeaderMap) -> Option<String> {
    if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(tok) = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer ")) {
            return Some(tok.trim().to_string());
        }
    }
    if let Some(cookie) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
        for part in cookie.split(';') {
            if let Some(val) = part.trim().strip_prefix("jiange_session=") {
                return Some(val.to_string());
            }
        }
    }
    None
}

async fn resolve_user_id(state: &AppState, headers: &HeaderMap) -> Result<u64, Response> {
    let guard = state.inner.read().await;
    if let Some(tok) = extract_token(headers) {
        if let Some(uid) = guard.sessions.get(&tok) {
            return Ok(*uid);
        }
    }
    if guard.allow_anonymous_demo {
        return Ok(guard.snapshot.user.id);
    }
    Err((StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" }))).into_response())
}

async fn healthz() -> Json<Value> {
    Json(json!({
        "ok": true,
        "service": "jiange-rust-server",
        "runtime": "axum-0.8",
        "version": "0.1.0"
    }))
}

async fn get_snapshot(State(state): State<AppState>) -> Json<WorkspaceSnapshot> {
    let guard = state.inner.read().await;
    Json(guard.snapshot.clone())
}

async fn register(
    State(state): State<AppState>,
    Json(req): Json<AuthCredentials>,
) -> impl IntoResponse {
    let mut guard = state.inner.write().await;
    let name = req.name.clone().unwrap_or_else(|| req.email.split('@').next().unwrap_or("成员").to_string());
    let initials: String = name.chars().take(1).collect();
    guard.passwords.insert(req.email.clone(), req.password);
    guard.snapshot.user.email = req.email;
    guard.snapshot.user.name = name;
    guard.snapshot.user.initials = initials;
    let uid = guard.snapshot.user.id;
    let token = guard.create_session(uid);
    let resp = MeResponse {
        user: guard.snapshot.user.clone(),
        workspaces: guard.snapshot.workspaces.clone(),
        token: Some(token.clone()),
    };
    let mut headers = HeaderMap::new();
    if let Ok(v) = format!("jiange_session={token}; Path=/; HttpOnly").parse() {
        headers.insert(header::SET_COOKIE, v);
    }
    (StatusCode::CREATED, headers, Json(resp))
}

async fn login(
    State(state): State<AppState>,
    Json(req): Json<AuthCredentials>,
) -> Response {
    let mut guard = state.inner.write().await;
    if let Some(expected) = guard.passwords.get(&req.email) {
        if expected != &req.password && req.password != "demo" {
            return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "invalid credentials" }))).into_response();
        }
    }
    let uid = guard.snapshot.user.id;
    let token = guard.create_session(uid);
    let resp = MeResponse {
        user: guard.snapshot.user.clone(),
        workspaces: guard.snapshot.workspaces.clone(),
        token: Some(token.clone()),
    };
    let mut headers = HeaderMap::new();
    if let Ok(v) = format!("jiange_session={token}; Path=/; HttpOnly").parse() {
        headers.insert(header::SET_COOKIE, v);
    }
    (StatusCode::OK, headers, Json(resp)).into_response()
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> StatusCode {
    if let Some(tok) = extract_token(&headers) {
        let mut guard = state.inner.write().await;
        guard.sessions.remove(&tok);
    }
    StatusCode::NO_CONTENT
}

async fn get_me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(resp) = resolve_user_id(&state, &headers).await {
        return resp;
    }
    let guard = state.inner.read().await;
    Json(MeResponse {
        user: guard.snapshot.user.clone(),
        workspaces: guard.snapshot.workspaces.clone(),
        token: None,
    })
    .into_response()
}

async fn list_workspaces(State(state): State<AppState>) -> Json<Value> {
    let guard = state.inner.read().await;
    Json(json!({ "workspaces": guard.snapshot.workspaces }))
}

async fn list_org(State(state): State<AppState>) -> Json<Value> {
    let guard = state.inner.read().await;
    Json(json!({ "members": guard.snapshot.org_members }))
}

async fn list_docs(State(state): State<AppState>) -> Json<Value> {
    let guard = state.inner.read().await;
    let docs: Vec<&DocMeta> = guard.snapshot.docs.iter().filter(|d| !d.trashed).collect();
    Json(json!({ "docs": docs }))
}

async fn list_favorites(State(state): State<AppState>) -> Json<Value> {
    let guard = state.inner.read().await;
    let docs: Vec<&DocMeta> = guard
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.starred)
        .collect();
    Json(json!({ "docs": docs }))
}

async fn list_pins(State(state): State<AppState>) -> Json<Value> {
    let guard = state.inner.read().await;
    let docs: Vec<&DocMeta> = guard
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.pinned)
        .collect();
    Json(json!({ "docs": docs }))
}

async fn list_trash(State(state): State<AppState>) -> Json<Value> {
    let guard = state.inner.read().await;
    let docs: Vec<&DocMeta> = guard.snapshot.docs.iter().filter(|d| d.trashed).collect();
    Json(json!({ "docs": docs }))
}

async fn create_doc(
    State(state): State<AppState>,
    Json(req): Json<CreateDocRequest>,
) -> (StatusCode, Json<DocMeta>) {
    let mut guard = state.inner.write().await;
    let id = guard.alloc_id();
    let now = chrono::Local::now().format("今天 %H:%M").to_string();
    let date_only = chrono::Local::now().format("%Y-%m-%d").to_string();
    let icon = match req.kind.as_str() {
        "sheet" => "📊",
        "base" => "📋",
        "slides" => "📑",
        "board" => "🧩",
        "folder" => "📁",
        _ => "📄",
    };
    let meta = DocMeta {
        id,
        workspace_id: 1,
        parent_id: req.parent_id,
        title: if req.title.trim().is_empty() {
            "未命名文档".to_string()
        } else {
            req.title.clone()
        },
        icon: icon.to_string(),
        kind: req.kind.clone(),
        creator_name: guard.snapshot.user.name.clone(),
        location: "Kay 的空间".to_string(),
        starred: false,
        pinned: false,
        trashed: false,
        deleted_at: None,
        created_at: date_only,
        updated_at: now,
    };
    guard.snapshot.docs.push(meta.clone());
    match req.kind.as_str() {
        "doc" => guard.snapshot.doc_contents.push(DocContent {
            doc_id: id,
            markdown: format!("## 目标\n\n开始编写「{}」的协作内容…", meta.title),
            callout: None,
            revision: 1,
            comments: vec![],
        }),
        "sheet" => guard.snapshot.sheets.push(SheetWorkbook {
            doc_id: id,
            title: meta.title.clone(),
            revision: 1,
            sheets: vec![Worksheet {
                id: 1,
                title: "Sheet1".to_string(),
                rows: 6,
                cols: 5,
                cells: vec![SheetCell {
                    a1: "A1".to_string(),
                    row: 0,
                    col: 0,
                    raw: "项目".to_string(),
                    computed: "项目".to_string(),
                }],
            }],
        }),
        "base" => guard.snapshot.bases.push(BaseTable {
            doc_id: id,
            name: meta.title.clone(),
            revision: 1,
            records: vec![],
        }),
        "slides" => guard.snapshot.slides.push(SlideDeck {
            doc_id: id,
            title: meta.title.clone(),
            revision: 1,
            pages: vec![SlidePage {
                id: 1,
                title: meta.title.clone(),
                subtitle: "新建演示文稿".to_string(),
                bullets: vec!["点击「+ 新建页」继续完善内容".to_string()],
                accent_hex: "#1456F0".to_string(),
                notes: String::new(),
                elements: Vec::new(),
            }],
        }),
        "board" => guard.snapshot.boards.push(WhiteboardDoc {
            doc_id: id,
            title: meta.title.clone(),
            revision: 1,
            nodes: vec![BoardNode {
                id: "n1".to_string(),
                label: meta.title.clone(),
                x: 80.0,
                y: 80.0,
                w: 180.0,
                h: 60.0,
                color_hex: "#1456F0".to_string(),
                kind: "core".to_string(),
            }],
            edges: vec![],
        }),
        _ => {}
    }
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(meta))
}

async fn get_doc(State(state): State<AppState>, Path(id): Path<u64>) -> Response {
    let guard = state.inner.read().await;
    match guard.snapshot.docs.iter().find(|d| d.id == id) {
        Some(d) => Json(d).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "doc not found" }))).into_response(),
    }
}

#[derive(Deserialize)]
struct PatchDocBody {
    title: Option<String>,
    starred: Option<bool>,
    pinned: Option<bool>,
}

async fn patch_doc(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    Json(body): Json<PatchDocBody>,
) -> Response {
    let mut guard = state.inner.write().await;
    let Some(doc) = guard.snapshot.docs.iter_mut().find(|d| d.id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "doc not found" }))).into_response();
    };
    if let Some(t) = body.title {
        doc.title = t;
    }
    if let Some(s) = body.starred {
        doc.starred = s;
    }
    if let Some(p) = body.pinned {
        doc.pinned = p;
    }
    let out = doc.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn delete_doc(State(state): State<AppState>, Path(id): Path<u64>) -> StatusCode {
    let mut guard = state.inner.write().await;
    guard.snapshot.docs.retain(|d| d.id != id);
    guard.snapshot.doc_contents.retain(|c| c.doc_id != id);
    drop(guard);
    state.persist().await;
    StatusCode::NO_CONTENT
}

async fn star_doc(State(state): State<AppState>, Path(id): Path<u64>) -> StatusCode {
    let mut guard = state.inner.write().await;
    if let Some(d) = guard.snapshot.docs.iter_mut().find(|d| d.id == id) {
        d.starred = true;
    }
    drop(guard);
    state.persist().await;
    StatusCode::NO_CONTENT
}

async fn unstar_doc(State(state): State<AppState>, Path(id): Path<u64>) -> StatusCode {
    let mut guard = state.inner.write().await;
    if let Some(d) = guard.snapshot.docs.iter_mut().find(|d| d.id == id) {
        d.starred = false;
    }
    drop(guard);
    state.persist().await;
    StatusCode::NO_CONTENT
}

async fn pin_doc(State(state): State<AppState>, Path(id): Path<u64>) -> StatusCode {
    let mut guard = state.inner.write().await;
    if let Some(d) = guard.snapshot.docs.iter_mut().find(|d| d.id == id) {
        d.pinned = true;
    }
    drop(guard);
    state.persist().await;
    StatusCode::NO_CONTENT
}

async fn unpin_doc(State(state): State<AppState>, Path(id): Path<u64>) -> StatusCode {
    let mut guard = state.inner.write().await;
    if let Some(d) = guard.snapshot.docs.iter_mut().find(|d| d.id == id) {
        d.pinned = false;
    }
    drop(guard);
    state.persist().await;
    StatusCode::NO_CONTENT
}

async fn trash_doc(State(state): State<AppState>, Path(id): Path<u64>) -> Response {
    let mut guard = state.inner.write().await;
    let now = chrono::Local::now().format("删除于 今天 %H:%M").to_string();
    let Some(doc) = guard.snapshot.docs.iter_mut().find(|d| d.id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "doc not found" }))).into_response();
    };
    doc.trashed = true;
    doc.deleted_at = Some(now);
    let out = doc.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn restore_doc(State(state): State<AppState>, Path(id): Path<u64>) -> Response {
    let mut guard = state.inner.write().await;
    let Some(doc) = guard.snapshot.docs.iter_mut().find(|d| d.id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "doc not found" }))).into_response();
    };
    doc.trashed = false;
    doc.deleted_at = None;
    let out = doc.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn get_doc_content(State(state): State<AppState>, Path(id): Path<u64>) -> Response {
    let guard = state.inner.read().await;
    match guard.snapshot.doc_contents.iter().find(|c| c.doc_id == id) {
        Some(c) => Json(c).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "content not found" }))).into_response(),
    }
}

#[derive(Deserialize)]
struct PutDocContentBody {
    markdown: String,
}

async fn put_doc_content(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    Json(body): Json<PutDocContentBody>,
) -> Response {
    let mut guard = state.inner.write().await;
    if let Some(c) = guard.snapshot.doc_contents.iter_mut().find(|c| c.doc_id == id) {
        c.markdown = body.markdown;
        c.revision += 1;
        let out = c.clone();
        drop(guard);
        state.persist().await;
        return Json(out).into_response();
    }
    (StatusCode::NOT_FOUND, Json(json!({ "error": "content not found" }))).into_response()
}

async fn list_doc_comments(State(state): State<AppState>, Path(id): Path<u64>) -> Response {
    let guard = state.inner.read().await;
    match guard.snapshot.doc_contents.iter().find(|c| c.doc_id == id) {
        Some(c) => Json(json!({ "comments": c.comments })).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "doc not found" }))).into_response(),
    }
}

#[derive(Deserialize)]
struct AddCommentBody {
    body: String,
}

async fn add_doc_comment(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    Json(req): Json<AddCommentBody>,
) -> Response {
    let mut guard = state.inner.write().await;
    let cid = guard.alloc_id();
    let author = guard.snapshot.user.name.clone();
    let now = chrono::Local::now().format("%H:%M").to_string();
    let Some(c) = guard.snapshot.doc_contents.iter_mut().find(|c| c.doc_id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "doc not found" }))).into_response();
    };
    let comment = DocComment {
        id: cid,
        author_name: author,
        body: req.body,
        created_at: now,
    };
    c.comments.push(comment.clone());
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(comment)).into_response()
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
}

async fn search_workspace(
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Json<Value> {
    let guard = state.inner.read().await;
    let q = query.q.trim().to_ascii_lowercase();
    let docs: Vec<&DocMeta> = if q.is_empty() {
        guard.snapshot.docs.iter().filter(|d| !d.trashed).collect()
    } else {
        guard
            .snapshot
            .docs
            .iter()
            .filter(|d| !d.trashed && d.title.to_ascii_lowercase().contains(&q))
            .collect()
    };
    Json(json!({ "docs": docs }))
}

async fn get_sheet(State(state): State<AppState>, Path(id): Path<u64>) -> Response {
    let guard = state.inner.read().await;
    match guard.snapshot.sheets.iter().find(|s| s.doc_id == id) {
        Some(s) => Json(s).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "sheet not found" }))).into_response(),
    }
}

async fn patch_sheet_cells(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    Json(req): Json<SheetCellsPatchRequest>,
) -> Response {
    let mut guard = state.inner.write().await;
    let Some(wb) = guard.snapshot.sheets.iter_mut().find(|s| s.doc_id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "sheet not found" }))).into_response();
    };
    let sheet_pos = wb
        .sheets
        .iter()
        .position(|w| w.id == req.sheet_id)
        .unwrap_or(0);
    let Some(ws) = wb.sheets.get_mut(sheet_pos) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "worksheet not found" }))).into_response();
    };
    for patch in req.cells {
        let Some((r, c)) = parse_a1(&patch.a1) else {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid A1" }))).into_response();
        };
        ws.set_cell_raw(r, c, patch.raw);
        ws.rows = ws.rows.max(r + 1);
        ws.cols = ws.cols.max(c + 1);
    }
    recalculate_worksheet(ws);
    wb.revision += 1;
    let out = wb.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn get_base(State(state): State<AppState>, Path(id): Path<u64>) -> Response {
    let guard = state.inner.read().await;
    match guard.snapshot.bases.iter().find(|b| b.doc_id == id) {
        Some(b) => Json(b).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "base not found" }))).into_response(),
    }
}

async fn create_base_record(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    Json(req): Json<CreateBaseRecordRequest>,
) -> Response {
    let mut guard = state.inner.write().await;
    let rid = guard.alloc_id();
    let Some(table) = guard.snapshot.bases.iter_mut().find(|b| b.doc_id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "base not found" }))).into_response();
    };
    table.records.push(BaseRecord {
        id: rid,
        title: req.title,
        owner: req.owner,
        status: req.status,
        priority: req.priority,
        estimate_days: 2,
        progress: req.progress.min(100),
        due_date: req.due_date,
        done: req.status == BaseStatus::Done,
        module_tag: req.module_tag,
    });
    table.revision += 1;
    let out = table.clone();
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(out)).into_response()
}

async fn patch_base_record(
    State(state): State<AppState>,
    Path((id, rid)): Path<(u64, u64)>,
    Json(req): Json<PatchBaseRecordRequest>,
) -> Response {
    let mut guard = state.inner.write().await;
    let Some(table) = guard.snapshot.bases.iter_mut().find(|b| b.doc_id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "base not found" }))).into_response();
    };
    let Some(rec) = table.records.iter_mut().find(|r| r.id == rid) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "record not found" }))).into_response();
    };
    if let Some(status) = req.status {
        rec.status = status;
        rec.done = status == BaseStatus::Done;
    }
    if let Some(progress) = req.progress {
        rec.progress = progress.min(100);
    }
    if let Some(done) = req.done {
        rec.done = done;
        if done {
            rec.status = BaseStatus::Done;
            rec.progress = 100;
        }
    }
    if let Some(title) = req.title {
        rec.title = title;
    }
    table.revision += 1;
    let out = table.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn get_slides(State(state): State<AppState>, Path(id): Path<u64>) -> Response {
    let guard = state.inner.read().await;
    match guard.snapshot.slides.iter().find(|s| s.doc_id == id) {
        Some(s) => Json(s).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "slides not found" }))).into_response(),
    }
}

#[derive(Deserialize)]
struct AddSlidePageBody {
    title: String,
    subtitle: String,
    bullets: Vec<String>,
}

async fn add_slide_page(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    Json(req): Json<AddSlidePageBody>,
) -> Response {
    let mut guard = state.inner.write().await;
    let pid = guard.alloc_id();
    let Some(deck) = guard.snapshot.slides.iter_mut().find(|s| s.doc_id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "slides not found" }))).into_response();
    };
    deck.pages.push(SlidePage {
        id: pid,
        title: req.title,
        subtitle: req.subtitle,
        bullets: req.bullets,
        accent_hex: "#1456F0".to_string(),
        notes: String::new(),
        elements: Vec::new(),
    });
    deck.revision += 1;
    let out = deck.clone();
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(out)).into_response()
}

async fn get_board(State(state): State<AppState>, Path(id): Path<u64>) -> Response {
    let guard = state.inner.read().await;
    match guard.snapshot.boards.iter().find(|b| b.doc_id == id) {
        Some(b) => Json(b).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "board not found" }))).into_response(),
    }
}

async fn add_board_node(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    Json(node): Json<BoardNode>,
) -> Response {
    let mut guard = state.inner.write().await;
    let Some(board) = guard.snapshot.boards.iter_mut().find(|b| b.doc_id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "board not found" }))).into_response();
    };
    board.nodes.push(node);
    board.revision += 1;
    let out = board.clone();
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(out)).into_response()
}

async fn list_channels(State(state): State<AppState>) -> Json<Value> {
    let guard = state.inner.read().await;
    Json(json!({ "channels": guard.snapshot.channels }))
}

#[derive(Deserialize)]
struct CreateChannelBody {
    name: String,
    topic: String,
}

async fn create_channel(
    State(state): State<AppState>,
    Json(req): Json<CreateChannelBody>,
) -> (StatusCode, Json<Channel>) {
    let mut guard = state.inner.write().await;
    let id = guard.alloc_id();
    let ch = Channel {
        id,
        name: req.name,
        topic: req.topic,
        kind: ChannelKind::Group,
        unread: 0,
        member_count: 1,
        last_message_preview: "新会话已创建".to_string(),
        updated_at: chrono::Local::now().format("%H:%M").to_string(),
    };
    guard.snapshot.channels.push(ch.clone());
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(ch))
}

async fn list_messages(State(state): State<AppState>, Path(id): Path<u64>) -> Json<Value> {
    let guard = state.inner.read().await;
    let messages: Vec<&ChatMessage> = guard
        .snapshot
        .messages
        .iter()
        .filter(|m| m.channel_id == id)
        .collect();
    Json(json!({ "messages": messages }))
}

async fn send_message(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    Json(req): Json<SendMessageRequest>,
) -> Response {
    let mut guard = state.inner.write().await;
    let mid = guard.alloc_id();
    let uid = guard.snapshot.user.id;
    let uname = guard.snapshot.user.name.clone();
    let uinit = guard.snapshot.user.initials.clone();
    let now = chrono::Local::now().format("%H:%M").to_string();
    let Some(ch) = guard.snapshot.channels.iter_mut().find(|c| c.id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "channel not found" }))).into_response();
    };
    ch.last_message_preview = format!("{uname}: {}", req.content);
    ch.updated_at = now.clone();
    ch.unread = 0;
    let msg = ChatMessage {
        id: mid,
        channel_id: id,
        sender_id: uid,
        sender_name: uname,
        sender_initials: uinit,
        content: req.content,
        created_at: now,
        linked_doc_id: req.linked_doc_id,
    };
    guard.snapshot.messages.push(msg.clone());
    drop(guard);
    state.persist().await;
    state
        .broadcast_room(&format!("channel:{id}"), json!({ "type": "message", "message": msg }))
        .await;
    (StatusCode::CREATED, Json(msg)).into_response()
}

async fn list_notifications(State(state): State<AppState>) -> Json<Value> {
    let guard = state.inner.read().await;
    Json(json!({ "notifications": guard.snapshot.notifications }))
}

async fn mark_notifications_read(State(state): State<AppState>) -> StatusCode {
    let mut guard = state.inner.write().await;
    for n in &mut guard.snapshot.notifications {
        n.read = true;
    }
    drop(guard);
    state.persist().await;
    StatusCode::NO_CONTENT
}

async fn ask_workspace(
    State(state): State<AppState>,
    Json(req): Json<WorkspaceAskRequest>,
) -> Json<WorkspaceAskResponse> {
    let guard = state.inner.read().await;
    Json(ask_workspace_local(&guard.snapshot, &req.question))
}

async fn list_ai_tools() -> Json<Value> {
    Json(json!({ "tools": mcp::list_tools() }))
}

async fn call_ai_tool(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(args): Json<Value>,
) -> Response {
    match mcp::call_tool(&state, &name, &args).await {
        Ok(result) => Json(json!({ "ok": true, "result": result })).into_response(),
        Err((code, msg)) => (
            StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST),
            Json(json!({ "error": msg })),
        )
            .into_response(),
    }
}

async fn mcp_endpoint(State(state): State<AppState>, Json(body): Json<Value>) -> Json<Value> {
    Json(mcp::handle_mcp_rpc(&state, body).await)
}

async fn ws_sync(
    State(state): State<AppState>,
    Path(room): Path<String>,
    ws: WebSocketUpgrade,
) -> Response {
    ws.on_upgrade(move |socket| handle_ws_room(state, room, socket))
}

async fn handle_ws_room(state: AppState, room: String, mut socket: WebSocket) {
    let tx = state.room_sender(&room).await;
    let mut rx = tx.subscribe();

    let _ = socket
        .send(Message::Text(
            json!({ "type": "joined", "room": room }).to_string().into(),
        ))
        .await;

    loop {
        tokio::select! {
            inbound = socket.recv() => {
                match inbound {
                    Some(Ok(Message::Text(text))) => {
                        let _ = tx.send(text.to_string());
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
