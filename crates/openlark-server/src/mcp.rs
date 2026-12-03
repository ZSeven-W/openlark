use serde_json::{json, Value};

use openlark_core::formula::recalculate_worksheet;
use openlark_core::model::*;
use openlark_core::rag::ask_workspace_local;

use crate::state::AppState;

pub fn list_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "doc_read",
            "description": "Read a OpenLark Cloud Doc markdown content and metadata",
            "inputSchema": {
                "type": "object",
                "properties": { "docId": { "type": "integer" } },
                "required": ["docId"]
            }
        }),
        json!({
            "name": "doc_write",
            "description": "Update a OpenLark Cloud Doc markdown body",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "docId": { "type": "integer" },
                    "markdown": { "type": "string" }
                },
                "required": ["docId", "markdown"]
            }
        }),
        json!({
            "name": "sheet_set_cells",
            "description": "Patch cells in a spreadsheet and recalculate formulas",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "docId": { "type": "integer" },
                    "sheetId": { "type": "integer" },
                    "cells": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "a1": { "type": "string" },
                                "raw": { "type": "string" }
                            },
                            "required": ["a1", "raw"]
                        }
                    }
                },
                "required": ["docId", "cells"]
            }
        }),
        json!({
            "name": "base_add_record",
            "description": "Insert a new record into a OpenLark Base table",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "docId": { "type": "integer" },
                    "title": { "type": "string" },
                    "owner": { "type": "string" }
                },
                "required": ["docId", "title"]
            }
        }),
        json!({
            "name": "channel_send_message",
            "description": "Send a message into a OpenLark workspace channel",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "channelId": { "type": "integer" },
                    "content": { "type": "string" }
                },
                "required": ["channelId", "content"]
            }
        }),
        json!({
            "name": "workspace_search",
            "description": "Run local workspace RAG search across docs, sheets, and bases",
            "inputSchema": {
                "type": "object",
                "properties": { "question": { "type": "string" } },
                "required": ["question"]
            }
        }),
    ]
}

pub async fn call_tool(state: &AppState, name: &str, args: &Value) -> Result<Value, (u16, String)> {
    match name {
        "doc_read" => {
            let doc_id = args.get("docId").and_then(Value::as_u64).ok_or((400, "missing docId".into()))?;
            let guard = state.inner.read().await;
            let meta = guard
                .snapshot
                .docs
                .iter()
                .find(|d| d.id == doc_id)
                .ok_or((404, "doc not found".into()))?;
            let content = guard
                .snapshot
                .doc_contents
                .iter()
                .find(|c| c.doc_id == doc_id);
            Ok(json!({ "meta": meta, "content": content }))
        }
        "doc_write" => {
            let doc_id = args.get("docId").and_then(Value::as_u64).ok_or((400, "missing docId".into()))?;
            let markdown = args.get("markdown").and_then(Value::as_str).ok_or((400, "missing markdown".into()))?;
            let mut guard = state.inner.write().await;
            let entry = guard
                .snapshot
                .doc_contents
                .iter_mut()
                .find(|c| c.doc_id == doc_id)
                .ok_or((404, "doc content not found".into()))?;
            entry.markdown = markdown.to_string();
            entry.revision += 1;
            let updated = entry.clone();
            drop(guard);
            state.persist().await;
            let _ = state
                .collab_hub
                .sync_doc_from_markdown(doc_id, markdown, &state.db)
                .await;
            Ok(json!(updated))
        }
        "sheet_set_cells" => {
            let doc_id = args.get("docId").and_then(Value::as_u64).ok_or((400, "missing docId".into()))?;
            let sheet_id = args.get("sheetId").and_then(Value::as_u64).unwrap_or(1);
            let patches: Vec<SheetCellPatch> = serde_json::from_value(
                args.get("cells").cloned().unwrap_or(Value::Array(vec![])),
            )
            .map_err(|e| (400, format!("invalid cells: {e}")))?;

            let mut guard = state.inner.write().await;
            let wb = guard
                .snapshot
                .sheets
                .iter_mut()
                .find(|s| s.doc_id == doc_id)
                .ok_or((404, "sheet workbook not found".into()))?;
            let sheet_pos = wb
                .sheets
                .iter()
                .position(|w| w.id == sheet_id)
                .unwrap_or(0);
            let ws = wb
                .sheets
                .get_mut(sheet_pos)
                .ok_or((404, "worksheet not found".into()))?;
            let ws_id = ws.id;
            let mut coords = Vec::with_capacity(patches.len());
            for patch in patches {
                let Some((r, c)) = parse_a1(&patch.a1) else {
                    return Err((400, format!("invalid A1 ref: {}", patch.a1)));
                };
                ws.set_cell_raw(r, c, patch.raw);
                ws.rows = ws.rows.max(r + 1);
                ws.cols = ws.cols.max(c + 1);
                coords.push((r, c, patch.a1));
            }
            recalculate_worksheet(ws);
            wb.revision += 1;
            let deltas: Vec<CellDelta> = coords
                .into_iter()
                .map(|(r, c, a1)| {
                    let cell = ws.get_cell(r, c);
                    CellDelta {
                        sheet_id: ws_id,
                        row: r,
                        col: c,
                        a1,
                        raw: cell.map(|x| x.raw.clone()).unwrap_or_default(),
                        computed: cell.map(|x| x.computed.clone()).unwrap_or_default(),
                        author: Some("MCP".into()),
                    }
                })
                .collect();
            let out = wb.clone();
            drop(guard);
            state.persist().await;
            state
                .collab_hub
                .notify_sheet_cells(doc_id, out.revision, 0, ws_id, &deltas)
                .await;
            Ok(json!(out))
        }
        "base_add_record" => {
            let doc_id = args.get("docId").and_then(Value::as_u64).ok_or((400, "missing docId".into()))?;
            let title = args.get("title").and_then(Value::as_str).ok_or((400, "missing title".into()))?;
            let owner = args.get("owner").and_then(Value::as_str).unwrap_or("Kay");
            let mut guard = state.inner.write().await;
            let new_id = guard.alloc_id();
            let table = guard
                .snapshot
                .bases
                .iter_mut()
                .find(|b| b.doc_id == doc_id)
                .ok_or((404, "base table not found".into()))?;
            table.records.push(BaseRecord {
                id: new_id,
                title: title.to_string(),
                owner: owner.to_string(),
                status: BaseStatus::Todo,
                priority: "P1".to_string(),
                estimate_days: 2,
                progress: 10,
                due_date: "2026-12-10".to_string(),
                done: false,
                module_tag: "MCP".to_string(),
            });
            table.revision += 1;
            let out = table.clone();
            drop(guard);
            state.persist().await;
            state.collab_hub.notify_base_changed(doc_id, Some(doc_id)).await;
            Ok(json!(out))
        }
        "channel_send_message" => {
            let channel_id = args.get("channelId").and_then(Value::as_u64).ok_or((400, "missing channelId".into()))?;
            let content = args.get("content").and_then(Value::as_str).ok_or((400, "missing content".into()))?;
            let mut guard = state.inner.write().await;
            let msg_id = guard.alloc_id();
            let user_id = guard.snapshot.user.id;
            let user_name = guard.snapshot.user.name.clone();
            let initials = guard.snapshot.user.initials.clone();
            let ch = guard
                .snapshot
                .channels
                .iter_mut()
                .find(|c| c.id == channel_id)
                .ok_or((404, "channel not found".into()))?;
            ch.last_message_preview = format!("{user_name}: {content}");
            ch.updated_at = chrono::Local::now().format("%H:%M").to_string();
            let msg = ChatMessage {
                id: msg_id,
                channel_id,
                sender_id: user_id,
                sender_name: user_name,
                sender_initials: initials,
                content: content.to_string(),
                created_at: ch.updated_at.clone(),
                linked_doc_id: None,
            };
            guard.snapshot.messages.push(msg.clone());
            drop(guard);
            state.persist().await;
            state
                .broadcast_room(&format!("channel:{channel_id}"), json!({ "type": "message", "message": msg }))
                .await;
            Ok(json!(msg))
        }
        "workspace_search" => {
            let question = args.get("question").and_then(Value::as_str).unwrap_or("");
            let guard = state.inner.read().await;
            let res = ask_workspace_local(&guard.snapshot, question);
            Ok(json!(res))
        }
        _ => Err((404, format!("unknown tool: {name}"))),
    }
}

pub async fn handle_mcp_rpc(state: &AppState, body: Value) -> Value {
    let id = body.get("id").cloned().unwrap_or(Value::Null);
    let method = body.get("method").and_then(Value::as_str).unwrap_or("");
    match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2025-03-26",
                "serverInfo": { "name": "openlark-rust-server", "version": "0.1.0" },
                "capabilities": { "tools": {} }
            }
        }),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "tools": list_tools() }
        }),
        "tools/call" => {
            let params = body.get("params").cloned().unwrap_or(json!({}));
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call_tool(state, tool_name, &args).await {
                Ok(val) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": val.to_string() }]
                    }
                }),
                Err((code, msg)) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -(code as i64), "message": msg }
                }),
            }
        }
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("method not found: {method}") }
        }),
    }
}
