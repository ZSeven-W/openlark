use serde_json::{json, Value};

use openlark_core::formula::recalculate_worksheet;
use openlark_core::model::*;
use openlark_core::openpencil::{
    create_starter_op_doc, export_op_code, extract_op_text_index, format_openpencil_markdown_block,
    lint_op_document, render_op_to_svg, DesignAiGenerateRequest, OpCodeTarget, OpDocument,
    OpTemplateKind,
};
use openlark_core::noema::{
    self, NoemaMemoryKind, NoemaPageIndex, NoemaRememberRequest, NoemaReviewAction, NoemaScope,
    NoemaSensitivity,
};
use openlark_core::rag::ask_workspace_local;

use crate::designs;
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
            "description": "Run local workspace RAG search across docs, sheets, bases, and OpenPencil designs",
            "inputSchema": {
                "type": "object",
                "properties": { "question": { "type": "string" } },
                "required": ["question"]
            }
        }),
        json!({
            "name": "design_list",
            "description": "List stored OpenPencil designs in the OpenLark workspace",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "design_get",
            "description": "Fetch a stored OpenPencil design record including its full .op JSON",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "designId": { "type": "integer" }
                },
                "required": ["designId"]
            }
        }),
        json!({
            "name": "design_create",
            "description": "Create a new OpenPencil design from a built-in starter template or raw .op JSON",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "template": {
                        "type": "string",
                        "enum": ["ui-card", "mobile-screen", "landing-hero", "architecture-diagram", "component-kit"]
                    },
                    "opJson": { "type": "string" },
                    "workspaceId": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "design_update_node",
            "description": "Mutate a node inside a stored OpenPencil design (text, fill, name, move, resize, visible, locked)",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "designId": { "type": "integer" },
                    "nodeId": { "type": "string" },
                    "page": { "type": "integer" },
                    "name": { "type": "string" },
                    "text": { "type": "string" },
                    "content": { "type": "string" },
                    "fill": { "type": "string" },
                    "dx": { "type": "number" },
                    "dy": { "type": "number" },
                    "width": { "type": "number" },
                    "height": { "type": "number" },
                    "visible": { "type": "boolean" },
                    "locked": { "type": "boolean" }
                },
                "required": ["designId", "nodeId"]
            }
        }),
        json!({
            "name": "design_export_svg",
            "description": "Render a stored OpenPencil design page to SVG",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "designId": { "type": "integer" },
                    "page": { "type": "integer" }
                },
                "required": ["designId"]
            }
        }),
        json!({
            "name": "design_export_code",
            "description": "Export a stored OpenPencil design page to HTML+Tailwind, React JSX, CSS variables, or ArkTS",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "designId": { "type": "integer" },
                    "target": {
                        "type": "string",
                        "enum": ["html", "react", "css", "arkts"]
                    },
                    "page": { "type": "integer" }
                },
                "required": ["designId", "target"]
            }
        }),
        json!({
            "name": "design_lint",
            "description": "Run automated accessibility and design-system lint checks on a stored OpenPencil design",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "designId": { "type": "integer" },
                    "page": { "type": "integer" }
                },
                "required": ["designId"]
            }
        }),
        json!({
            "name": "design_ai_generate",
            "description": "Generate or refine OpenPencil design nodes using OpenLark's Built-in AI Harness",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "designId": { "type": "integer" },
                    "prompt": { "type": "string" },
                    "page": { "type": "integer" },
                    "mode": { "type": "string", "enum": ["refine", "replace"] }
                },
                "required": ["designId", "prompt"]
            }
        }),
        json!({
            "name": "doc_insert_openpencil",
            "description": "Append a fenced ```openpencil block containing .op JSON to an OpenLark Cloud Doc",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "docId": { "type": "integer" },
                    "designId": { "type": "integer" },
                    "opJson": { "type": "string" },
                    "template": { "type": "string" },
                    "page": { "type": "integer" }
                },
                "required": ["docId"]
            }
        }),
        json!({
            "name": "noema_remember",
            "description": "Submit a candidate memory into OpenLark Noema Hippocampus/Cortex with secret-gate protection",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": { "type": "string" },
                    "kind": { "type": "string", "enum": ["preference", "decision", "constraint", "fact", "reference", "workflow", "warning", "error_fix"] },
                    "scope": { "type": "string", "enum": ["user", "project", "team", "org"] },
                    "sensitivity": { "type": "string", "enum": ["public", "internal", "confidential"] },
                    "tags": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["text"]
            }
        }),
        json!({
            "name": "noema_recall",
            "description": "Run 3-source RRF recall (BM25 + PageIndex + Multi-hop Graph) over Noema memories",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "budgetTokens": { "type": "integer" },
                    "limit": { "type": "integer" }
                },
                "required": ["query"]
            }
        }),
        json!({
            "name": "noema_review_list",
            "description": "List pending candidates waiting in the Noema Hippocampus review queue",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "noema_review_decide",
            "description": "Accept, reject, edit, or merge a pending Noema Hippocampus candidate",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "candidateId": { "type": "string" },
                    "action": { "type": "string", "enum": ["accept", "reject", "edit", "merge"] },
                    "body": { "type": "string" },
                    "targetMemoryId": { "type": "string" },
                    "reason": { "type": "string" }
                },
                "required": ["candidateId", "action"]
            }
        }),
        json!({
            "name": "noema_catalog",
            "description": "Return the Noema PageIndex LLM-Wiki catalog and index.md representation",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "noema_distill_doc",
            "description": "Distill a Cloud Doc into structured Noema memory candidates",
            "inputSchema": {
                "type": "object",
                "properties": { "docId": { "type": "integer" } },
                "required": ["docId"]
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
            designs::sync_doc_markdown_design_refs(state, doc_id, markdown);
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
            let mut res = {
                let guard = state.inner.read().await;
                ask_workspace_local(&guard.snapshot, question)
            };
            designs::augment_rag_with_designs(state, question, &mut res.citations, &mut res.answer);
            Ok(json!(res))
        }
        "design_list" => {
            let ws_id = args.get("workspaceId").and_then(Value::as_u64);
            let list = state
                .db
                .list_designs(ws_id)
                .map_err(|e| (500u16, e))?;
            Ok(json!({ "designs": list }))
        }
        "design_get" => {
            let design_id = args
                .get("designId")
                .and_then(Value::as_u64)
                .ok_or((400, "missing designId".into()))?;
            let rec = state
                .db
                .get_design(design_id)
                .map_err(|e| (500u16, e))?
                .ok_or((404, "design not found".into()))?;
            Ok(json!(rec))
        }
        "design_create" => {
            let ws_id = args.get("workspaceId").and_then(Value::as_u64).unwrap_or(1);
            let mut doc = if let Some(op_json) = args.get("opJson").and_then(Value::as_str) {
                OpDocument::from_op_json(op_json).map_err(|e| (400u16, e))?
            } else if let Some(doc_val) = args.get("document") {
                let s = serde_json::to_string(doc_val).map_err(|e| (400u16, e.to_string()))?;
                OpDocument::from_op_json(&s).map_err(|e| (400u16, e))?
            } else {
                let tpl = args
                    .get("template")
                    .and_then(Value::as_str)
                    .unwrap_or("ui-card");
                let kind = OpTemplateKind::from_str_loose(tpl)
                    .ok_or((400, format!("unknown template '{tpl}'")))?;
                create_starter_op_doc(kind)
            };
            let title = args
                .get("title")
                .and_then(Value::as_str)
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
            let op_json = doc.to_op_json_pretty().map_err(|e| (500u16, e))?;
            let text_index = extract_op_text_index(&doc);
            let (owner_id, author_name) = {
                let g = state.inner.read().await;
                (g.snapshot.user.id, g.snapshot.user.name.clone())
            };
            let rec = state
                .db
                .create_design(
                    ws_id,
                    owner_id,
                    &title,
                    &op_json,
                    &text_index,
                    doc.pages.len(),
                    doc.total_node_count(),
                    &author_name,
                    "Created via MCP design_create",
                )
                .map_err(|e| (500u16, e))?;
            Ok(json!(rec))
        }
        "design_update_node" => {
            let design_id = args
                .get("designId")
                .and_then(Value::as_u64)
                .ok_or((400, "missing designId".into()))?;
            let node_id = args
                .get("nodeId")
                .and_then(Value::as_str)
                .ok_or((400, "missing nodeId".into()))?;
            let page_idx = args.get("page").and_then(Value::as_u64).unwrap_or(0) as usize;
            let rec = state
                .db
                .get_design(design_id)
                .map_err(|e| (500u16, e))?
                .ok_or((404, "design not found".into()))?;
            let mut doc = OpDocument::from_op_json(&rec.op_json).map_err(|e| (500u16, e))?;
            if doc.find_node(page_idx, node_id).is_none() {
                return Err((404, format!("node '{node_id}' not found on page {page_idx}")));
            }
            if let Some(text) = args
                .get("text")
                .or_else(|| args.get("content"))
                .and_then(Value::as_str)
            {
                doc.update_node_text(page_idx, node_id, text);
            }
            if let Some(fill) = args.get("fill").and_then(Value::as_str) {
                doc.update_node_fill(page_idx, node_id, fill);
            }
            if args.get("dx").is_some() || args.get("dy").is_some() {
                let dx = args.get("dx").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let dy = args.get("dy").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                doc.move_node(page_idx, node_id, dx, dy);
            }
            if let (Some(w), Some(h)) = (
                args.get("width").and_then(Value::as_f64),
                args.get("height").and_then(Value::as_f64),
            ) {
                doc.resize_node(page_idx, node_id, w as f32, h as f32);
            }
            if let Some(node) = doc.find_node_mut(page_idx, node_id) {
                if let Some(name) = args.get("name").and_then(Value::as_str) {
                    node.name = Some(name.to_string());
                }
                if let Some(vis) = args.get("visible").and_then(Value::as_bool) {
                    node.visible = vis;
                }
                if let Some(locked) = args.get("locked").and_then(Value::as_bool) {
                    node.locked = locked;
                }
            }
            let op_json = doc.to_op_json_pretty().map_err(|e| (500u16, e))?;
            let text_index = extract_op_text_index(&doc);
            let author_name = {
                let g = state.inner.read().await;
                g.snapshot.user.name.clone()
            };
            let updated = state
                .db
                .update_design(
                    design_id,
                    &rec.title,
                    &op_json,
                    &text_index,
                    doc.pages.len(),
                    doc.total_node_count(),
                    &author_name,
                    &format!("Updated node '{node_id}' via MCP"),
                )
                .map_err(|e| (500u16, e))?
                .ok_or((404, "design not found".into()))?;
            Ok(json!(updated))
        }
        "design_export_svg" => {
            let design_id = args
                .get("designId")
                .and_then(Value::as_u64)
                .ok_or((400, "missing designId".into()))?;
            let page_idx = args.get("page").and_then(Value::as_u64).unwrap_or(0) as usize;
            let rec = state
                .db
                .get_design(design_id)
                .map_err(|e| (500u16, e))?
                .ok_or((404, "design not found".into()))?;
            let doc = OpDocument::from_op_json(&rec.op_json).map_err(|e| (500u16, e))?;
            if page_idx >= doc.pages.len() {
                return Err((400, format!("page {page_idx} out of bounds")));
            }
            let svg = render_op_to_svg(&doc, page_idx);
            Ok(json!({ "designId": design_id, "page": page_idx, "svg": svg }))
        }
        "design_export_code" => {
            let design_id = args
                .get("designId")
                .and_then(Value::as_u64)
                .ok_or((400, "missing designId".into()))?;
            let target_str = args
                .get("target")
                .and_then(Value::as_str)
                .unwrap_or("html");
            let target = OpCodeTarget::from_str_loose(target_str)
                .ok_or((400, format!("unsupported code target '{target_str}'")))?;
            let page_idx = args.get("page").and_then(Value::as_u64).unwrap_or(0) as usize;
            let rec = state
                .db
                .get_design(design_id)
                .map_err(|e| (500u16, e))?
                .ok_or((404, "design not found".into()))?;
            let doc = OpDocument::from_op_json(&rec.op_json).map_err(|e| (500u16, e))?;
            if page_idx >= doc.pages.len() {
                return Err((400, format!("page {page_idx} out of bounds")));
            }
            let code = export_op_code(&doc, page_idx, target);
            Ok(json!({
                "designId": design_id,
                "page": page_idx,
                "target": target.as_str(),
                "code": code,
            }))
        }
        "design_lint" => {
            let design_id = args
                .get("designId")
                .and_then(Value::as_u64)
                .ok_or((400, "missing designId".into()))?;
            let page_idx = args.get("page").and_then(Value::as_u64).unwrap_or(0) as usize;
            let rec = state
                .db
                .get_design(design_id)
                .map_err(|e| (500u16, e))?
                .ok_or((404, "design not found".into()))?;
            let doc = OpDocument::from_op_json(&rec.op_json).map_err(|e| (500u16, e))?;
            if page_idx >= doc.pages.len() {
                return Err((400, format!("page {page_idx} out of bounds")));
            }
            let issues = lint_op_document(&doc, page_idx);
            Ok(json!({
                "designId": design_id,
                "page": page_idx,
                "issueCount": issues.len(),
                "issues": issues,
            }))
        }
        "design_ai_generate" => {
            let design_id = args
                .get("designId")
                .and_then(Value::as_u64)
                .ok_or((400, "missing designId".into()))?;
            let prompt = args
                .get("prompt")
                .and_then(Value::as_str)
                .ok_or((400, "missing prompt".into()))?
                .to_string();
            let page = args.get("page").and_then(Value::as_u64).map(|p| p as usize);
            let mode = args.get("mode").and_then(Value::as_str).map(ToString::to_string);
            let actor = {
                let g = state.inner.read().await;
                g.snapshot.user.clone()
            };
            let resp = designs::ai_generate_design_internal(
                state,
                design_id,
                &DesignAiGenerateRequest { prompt, page, mode },
                &actor,
                "127.0.0.1",
            )
            .await
            .map_err(|(status, msg)| (status.as_u16(), msg))?;
            Ok(json!(resp))
        }
        "doc_insert_openpencil" => {
            let doc_id = args
                .get("docId")
                .and_then(Value::as_u64)
                .ok_or((400, "missing docId".into()))?;
            let explicit_design_id = args.get("designId").and_then(Value::as_u64);
            let mut op_doc = if let Some(op_json) = args.get("opJson").and_then(Value::as_str) {
                OpDocument::from_op_json(op_json).map_err(|e| (400u16, e))?
            } else if let Some(doc_val) = args.get("document") {
                let s = serde_json::to_string(doc_val).map_err(|e| (400u16, e.to_string()))?;
                OpDocument::from_op_json(&s).map_err(|e| (400u16, e))?
            } else if let Some(did) = explicit_design_id {
                let rec = state
                    .db
                    .get_design(did)
                    .map_err(|e| (500u16, e))?
                    .ok_or((404, "design not found".into()))?;
                OpDocument::from_op_json(&rec.op_json).map_err(|e| (500u16, e))?
            } else if let Some(tpl) = args.get("template").and_then(Value::as_str) {
                let kind = OpTemplateKind::from_str_loose(tpl)
                    .ok_or((400, format!("unknown template '{tpl}'")))?;
                create_starter_op_doc(kind)
            } else {
                return Err((
                    400,
                    "provide one of designId, opJson, document, or template".into(),
                ));
            };

            if let Some(did) = explicit_design_id {
                op_doc
                    .extra
                    .insert("x-openlark-design-id".to_string(), json!(did));
            }
            if let Some(page) = args.get("page").and_then(Value::as_u64) {
                op_doc.extra.insert("x-openlark-page".to_string(), json!(page));
            }

            let fenced_block =
                format_openpencil_markdown_block(&op_doc).map_err(|e| (500u16, e))?;
            let (updated, full_markdown) = {
                let mut guard = state.inner.write().await;
                let entry = guard
                    .snapshot
                    .doc_contents
                    .iter_mut()
                    .find(|c| c.doc_id == doc_id)
                    .ok_or((404, "doc content not found".into()))?;
                if !entry.markdown.is_empty() && !entry.markdown.ends_with('\n') {
                    entry.markdown.push('\n');
                }
                if !entry.markdown.is_empty() {
                    entry.markdown.push('\n');
                }
                entry.markdown.push_str(&fenced_block);
                entry.markdown.push('\n');
                entry.revision += 1;
                (entry.clone(), entry.markdown.clone())
            };
            state.persist().await;
            designs::sync_doc_markdown_design_refs(state, doc_id, &full_markdown);
            let _ = state
                .collab_hub
                .sync_doc_from_markdown(doc_id, &full_markdown, &state.db)
                .await;
            Ok(json!({
                "docId": doc_id,
                "designId": explicit_design_id,
                "revision": updated.revision,
                "markdown": updated.markdown,
                "block": fenced_block,
            }))
        }
        "noema_remember" => {
            let text = args
                .get("text")
                .and_then(Value::as_str)
                .ok_or((400, "missing text".into()))?;
            let kind: NoemaMemoryKind = args
                .get("kind")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or(NoemaMemoryKind::Fact);
            let scope: NoemaScope = args
                .get("scope")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or(NoemaScope::Project);
            let sensitivity: NoemaSensitivity = args
                .get("sensitivity")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or(NoemaSensitivity::Internal);
            let tags: Vec<String> = args
                .get("tags")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let req = NoemaRememberRequest {
                text: text.to_string(),
                scope,
                kind,
                sensitivity,
                tags,
                entities: Vec::new(),
                source_doc_id: None,
                source_doc_title: None,
                wiki_space_id: None,
                confidence: 0.92,
                importance: 0.72,
            };
            let outcome = {
                let mut guard = state.inner.write().await;
                let actor = guard.snapshot.user.name.clone();
                noema::submit_candidate(&mut guard.snapshot.noema, req, &actor, "刚刚")
            };
            state.persist().await;
            Ok(json!(outcome))
        }
        "noema_recall" => {
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .ok_or((400, "missing query".into()))?;
            let budget = args
                .get("budgetTokens")
                .and_then(Value::as_u64)
                .unwrap_or(1200) as usize;
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8) as usize;
            let pack = {
                let guard = state.inner.read().await;
                noema::fusion_recall(&guard.snapshot.noema, query, budget, limit)
            };
            Ok(json!(pack))
        }
        "noema_review_list" => {
            let guard = state.inner.read().await;
            let pending = guard.snapshot.noema.pending_candidates();
            Ok(json!({ "candidates": pending }))
        }
        "noema_review_decide" => {
            let cid = args
                .get("candidateId")
                .and_then(Value::as_str)
                .ok_or((400, "missing candidateId".into()))?;
            let action_str = args
                .get("action")
                .and_then(Value::as_str)
                .ok_or((400, "missing action".into()))?;
            let reason = args
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let action = match action_str {
                "accept" => NoemaReviewAction::Accept,
                "reject" => NoemaReviewAction::Reject { reason },
                "edit" => {
                    let body = args
                        .get("body")
                        .and_then(Value::as_str)
                        .ok_or((400, "missing body".into()))?
                        .to_string();
                    NoemaReviewAction::Edit { body, reason }
                }
                "merge" => {
                    let target_memory_id = args
                        .get("targetMemoryId")
                        .and_then(Value::as_str)
                        .ok_or((400, "missing targetMemoryId".into()))?
                        .to_string();
                    NoemaReviewAction::Merge {
                        target_memory_id,
                        reason,
                    }
                }
                other => return Err((400, format!("unknown review action: {other}"))),
            };
            let res = {
                let mut guard = state.inner.write().await;
                let actor = guard.snapshot.user.name.clone();
                noema::review_decide(&mut guard.snapshot.noema, cid, action, &actor, "刚刚")
            };
            match res {
                Ok(out) => {
                    state.persist().await;
                    Ok(json!(out))
                }
                Err(e) => Err((400, e)),
            }
        }
        "noema_catalog" => {
            let guard = state.inner.read().await;
            let cat = NoemaPageIndex::build(&guard.snapshot.noema.memories);
            Ok(json!({ "catalog": cat, "indexMarkdown": cat.to_markdown() }))
        }
        "noema_distill_doc" => {
            let doc_id = args
                .get("docId")
                .and_then(Value::as_u64)
                .ok_or((400, "missing docId".into()))?;
            let outcome = {
                let mut guard = state.inner.write().await;
                let title = guard
                    .snapshot
                    .docs
                    .iter()
                    .find(|d| d.id == doc_id)
                    .map(|d| d.title.clone())
                    .ok_or((404, "doc not found".into()))?;
                let md = guard
                    .snapshot
                    .doc_contents
                    .iter()
                    .find(|c| c.doc_id == doc_id)
                    .map(|c| c.markdown.clone())
                    .unwrap_or_default();
                let ws_id = guard.snapshot.wiki_spaces.first().map(|s| s.id);
                let actor = guard.snapshot.user.name.clone();
                noema::distill_doc_to_candidates(
                    &mut guard.snapshot.noema,
                    doc_id,
                    &title,
                    &md,
                    ws_id,
                    &actor,
                    "刚刚",
                )
            };
            state.persist().await;
            Ok(json!(outcome))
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
                "serverInfo": { "name": "openlark-rust-server", "version": env!("CARGO_PKG_VERSION") },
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
