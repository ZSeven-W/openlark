use std::collections::HashSet;
use std::convert::Infallible;
use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::header::{HeaderName, HeaderValue};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::stream;
use openlark_core::sdk::{dispatch_tool, list_local_tools};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::design::{list_design_mcp_tools, try_dispatch_design_mcp_tool};
use crate::error::CliResult;
use crate::llm_wiki_cmd::{list_wiki_mcp_tools, try_dispatch_wiki_mcp_tool};
use crate::noema_cmd::{list_noema_mcp_tools, try_dispatch_noema_mcp_tool};
use crate::VERSION;

pub const PROTOCOL_VERSION: &str = "2024-11-05";
pub const SERVER_NAME: &str = "openlark-mcp";

#[derive(Debug, Clone, Deserialize)]
pub struct RpcRequest {
    #[serde(default)]
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcResponse {
    pub jsonrpc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl RpcResponse {
    fn ok(id: Option<Value>, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    fn err(id: Option<Value>, code: i64, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(RpcError {
                code,
                message: message.into(),
            }),
        }
    }
}

#[derive(Debug, Default)]
struct SessionStore {
    next_session: u64,
    sessions: HashSet<String>,
}

/// Pure-Rust MCP JSON-RPC 2.0 server serving all 39 OpenLark local office, OpenPencil design, Noema memory, and LLM-Wiki / Knowledge Graph tools.
#[derive(Debug, Clone)]
pub struct McpServer {
    version: String,
    store: Arc<Mutex<SessionStore>>,
}

impl Default for McpServer {
    fn default() -> Self {
        Self::new(VERSION)
    }
}

impl McpServer {
    pub fn new(version: impl Into<String>) -> Self {
        let v = version.into();
        let version = if v.trim().is_empty() {
            VERSION.to_string()
        } else {
            v
        };
        Self {
            version,
            store: Arc::new(Mutex::new(SessionStore::default())),
        }
    }

    pub fn tools(&self) -> Vec<Value> {
        let mut tools = list_local_tools();
        tools.extend(list_design_mcp_tools());
        tools.extend(list_noema_mcp_tools());
        tools.extend(list_wiki_mcp_tools());
        tools
    }

    /// Process a single JSON-RPC 2.0 MCP request. Returns `None` for notifications.
    pub fn handle_request(&self, req: RpcRequest) -> Option<RpcResponse> {
        if req.method == "notifications/initialized" || req.method.starts_with("notifications/") {
            return None;
        }

        let resp = match req.method.as_str() {
            "initialize" => RpcResponse::ok(
                req.id,
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "version": self.version,
                    }
                }),
            ),
            "ping" => RpcResponse::ok(req.id, json!({})),
            "tools/list" => RpcResponse::ok(req.id, json!({ "tools": self.tools() })),
            "tools/call" => {
                let Some(params) = req.params else {
                    return Some(RpcResponse::err(req.id, -32602, "invalid params: missing params"));
                };
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return Some(RpcResponse::err(
                        req.id,
                        -32602,
                        "invalid params: missing tool name",
                    ));
                };
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                if !args.is_object() {
                    return Some(RpcResponse::err(
                        req.id,
                        -32602,
                        "invalid params: arguments must be an object",
                    ));
                }
                let outcome = try_dispatch_design_mcp_tool(name, &args)
                    .or_else(|| try_dispatch_noema_mcp_tool(name, &args))
                    .or_else(|| try_dispatch_wiki_mcp_tool(name, &args))
                    .unwrap_or_else(|| dispatch_tool(name, &args));
                match outcome {
                    Ok(val) => {
                        let text = serde_json::to_string_pretty(&val)
                            .unwrap_or_else(|_| val.to_string());
                        RpcResponse::ok(
                            req.id,
                            json!({
                                "content": [{ "type": "text", "text": text }]
                            }),
                        )
                    }
                    Err(err_msg) => RpcResponse::ok(
                        req.id,
                        json!({
                            "isError": true,
                            "content": [{ "type": "text", "text": err_msg }]
                        }),
                    ),
                }
            }
            other => RpcResponse::err(req.id, -32601, format!("method not found: {other}")),
        };
        Some(resp)
    }

    /// Run newline-delimited JSON-RPC 2.0 MCP loop on `reader` and `writer`.
    pub fn serve_stdio<R: BufRead, W: Write>(&self, reader: R, mut writer: W) -> CliResult<()> {
        for line_res in reader.lines() {
            let line = line_res?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let req: RpcRequest = match serde_json::from_str(trimmed) {
                Ok(r) => r,
                Err(err) => {
                    let err_resp =
                        RpcResponse::err(None, -32700, format!("parse error: {err}"));
                    serde_json::to_writer(&mut writer, &err_resp)?;
                    writer.write_all(b"\n")?;
                    writer.flush()?;
                    continue;
                }
            };
            if let Some(resp) = self.handle_request(req) {
                serde_json::to_writer(&mut writer, &resp)?;
                writer.write_all(b"\n")?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    pub fn ensure_session(&self, incoming: Option<&str>) -> String {
        let mut guard = self.store.lock().expect("mcp session lock");
        let trimmed = incoming.unwrap_or("").trim();
        let id = if trimmed.is_empty() {
            guard.next_session += 1;
            format!("openlark-mcp-session-{}", guard.next_session)
        } else {
            trimmed.to_string()
        };
        guard.sessions.insert(id.clone());
        id
    }

    pub fn delete_session(&self, session_id: Option<&str>) {
        let trimmed = session_id.unwrap_or("").trim();
        if trimmed.is_empty() {
            return;
        }
        let mut guard = self.store.lock().expect("mcp session lock");
        guard.sessions.remove(trimmed);
    }

    pub fn active_sessions(&self) -> usize {
        self.store.lock().expect("mcp session lock").sessions.len()
    }

    pub fn has_session(&self, session_id: &str) -> bool {
        self.store
            .lock()
            .expect("mcp session lock")
            .sessions
            .contains(session_id)
    }

    /// Build the Axum Router for Streamable HTTP MCP (`/healthz` and `/mcp`).
    pub fn router(&self) -> Router {
        Router::new()
            .route("/healthz", get(healthz_handler))
            .route(
                "/mcp",
                get(mcp_get)
                    .post(mcp_post)
                    .delete(mcp_delete)
                    .options(mcp_options),
            )
            .with_state(self.clone())
    }

    pub async fn serve_http(&self, addr: &str) -> CliResult<()> {
        let listener = tokio::net::TcpListener::bind(addr).await?;
        eprintln!("openlark mcp listening on http://{addr}/mcp");
        axum::serve(listener, self.router()).await?;
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
struct McpGetQuery {
    once: Option<String>,
}

fn apply_mcp_cors_headers(headers: &mut HeaderMap) {
    headers.insert(
        HeaderName::from_static("access-control-allow-origin"),
        HeaderValue::from_static("*"),
    );
    headers.insert(
        HeaderName::from_static("access-control-allow-methods"),
        HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
    );
    headers.insert(
        HeaderName::from_static("access-control-allow-headers"),
        HeaderValue::from_static("Content-Type, Mcp-Session-Id, Authorization"),
    );
    headers.insert(
        HeaderName::from_static("access-control-expose-headers"),
        HeaderValue::from_static("Mcp-Session-Id"),
    );
}

fn header_session_id(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("Mcp-Session-Id")
        .and_then(|v| v.to_str().ok())
}

fn set_session_header(headers: &mut HeaderMap, session_id: &str) {
    if let Ok(val) = HeaderValue::from_str(session_id) {
        headers.insert(HeaderName::from_static("mcp-session-id"), val);
    }
}

async fn healthz_handler() -> Json<Value> {
    Json(json!({ "ok": true, "service": SERVER_NAME }))
}

async fn mcp_options(State(srv): State<McpServer>, req_headers: HeaderMap) -> Response {
    let mut headers = HeaderMap::new();
    apply_mcp_cors_headers(&mut headers);
    if let Some(sid) = header_session_id(&req_headers) {
        if !sid.trim().is_empty() {
            let assigned = srv.ensure_session(Some(sid));
            set_session_header(&mut headers, &assigned);
        }
    }
    (StatusCode::NO_CONTENT, headers).into_response()
}

async fn mcp_post(
    State(srv): State<McpServer>,
    req_headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let session_id = srv.ensure_session(header_session_id(&req_headers));
    let mut headers = HeaderMap::new();
    apply_mcp_cors_headers(&mut headers);
    set_session_header(&mut headers, &session_id);

    let req: RpcRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(err) => {
            let err_resp = RpcResponse::err(None, -32700, format!("parse error: {err}"));
            return (StatusCode::BAD_REQUEST, headers, Json(err_resp)).into_response();
        }
    };

    match srv.handle_request(req) {
        None => (StatusCode::ACCEPTED, headers).into_response(),
        Some(resp) => (StatusCode::OK, headers, Json(resp)).into_response(),
    }
}

async fn mcp_get(
    State(srv): State<McpServer>,
    req_headers: HeaderMap,
    Query(query): Query<McpGetQuery>,
) -> Response {
    let session_id = srv.ensure_session(header_session_id(&req_headers));
    let mut headers = HeaderMap::new();
    apply_mcp_cors_headers(&mut headers);
    set_session_header(&mut headers, &session_id);
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    headers.insert(
        axum::http::header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache"),
    );

    let ready_frame = format!(
        "event: ready\ndata: {{\"protocolVersion\":{},\"server\":{}}}\n\n",
        serde_json::to_string(PROTOCOL_VERSION).unwrap_or_else(|_| "\"2024-11-05\"".into()),
        serde_json::to_string(SERVER_NAME).unwrap_or_else(|_| "\"openlark-mcp\"".into()),
    );

    if query.once.as_deref() == Some("1") {
        return (StatusCode::OK, headers, ready_frame).into_response();
    }

    let first = stream::once(async move { Ok::<_, Infallible>(ready_frame) });
    let tail = stream::pending::<Result<String, Infallible>>();
    let sse_stream = futures_util::StreamExt::chain(first, tail);
    (StatusCode::OK, headers, Body::from_stream(sse_stream)).into_response()
}

async fn mcp_delete(State(srv): State<McpServer>, req_headers: HeaderMap) -> Response {
    srv.delete_session(header_session_id(&req_headers));
    let mut headers = HeaderMap::new();
    apply_mcp_cors_headers(&mut headers);
    (StatusCode::NO_CONTENT, headers).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_handle_request_errors_and_sessions() {
        let srv = McpServer::new("");
        assert_eq!(srv.tools().len(), 39);

        // Notification returns None
        assert!(srv
            .handle_request(RpcRequest {
                jsonrpc: "2.0".into(),
                id: None,
                method: "notifications/progress".into(),
                params: None,
            })
            .is_none());

        // Unknown method -> -32601
        let unknown = srv
            .handle_request(RpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(1)),
                method: "bogus/method".into(),
                params: None,
            })
            .unwrap();
        assert_eq!(unknown.error.unwrap().code, -32601);

        // Missing params -> -32602
        let bad_params = srv
            .handle_request(RpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(2)),
                method: "tools/call".into(),
                params: None,
            })
            .unwrap();
        assert_eq!(bad_params.error.unwrap().code, -32602);

        // Unknown tool -> isError: true
        let tool_err = srv
            .handle_request(RpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(3)),
                method: "tools/call".into(),
                params: Some(json!({ "name": "missing_tool", "arguments": { "path": "a.csv" } })),
            })
            .unwrap();
        assert_eq!(tool_err.result.unwrap()["isError"], true);

        // Session lifecycle
        let sid = srv.ensure_session(None);
        assert_eq!(srv.active_sessions(), 1);
        assert!(srv.has_session(&sid));
        srv.delete_session(Some(&sid));
        assert_eq!(srv.active_sessions(), 0);
    }
}
