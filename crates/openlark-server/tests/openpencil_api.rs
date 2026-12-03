use std::path::PathBuf;

use futures_util::{SinkExt, StreamExt};
use openlark_core::model::*;
use openlark_core::openpencil::{
    create_starter_op_doc, extract_openpencil_blocks_from_markdown, DesignAiGenerateRequest,
    DesignAiGenerateResponse, DesignCodeResponse, DesignEmbedResponse, DesignLintResponse,
    DesignRecord, HarnessConfigUpdate, HarnessConfigView, OpDocument, OpNode, OpTemplateKind,
};
use openlark_server::{build_router, AppState};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as WsMsg;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

async fn spawn_test_server(allow_anonymous_demo: bool) -> (String, AppState) {
    let state = AppState::new_with_persistence(None, allow_anonymous_demo);
    let app = build_router(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), state)
}

#[tokio::test]
async fn designs_crud_validation_exports_versions_import_export_and_templates() {
    let (base, _state) = spawn_test_server(true).await;
    let client = reqwest::Client::new();

    // 1. List templates & create from template
    let tpl_resp: Value = client
        .get(format!("{base}/api/designs/templates"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let templates = tpl_resp["templates"].as_array().unwrap();
    assert_eq!(templates.len(), 5);

    let created_tpl: DesignRecord = client
        .post(format!("{base}/api/designs/from-template"))
        .json(&json!({
            "template": "ui-card",
            "title": "Q4 KPI Card"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(created_tpl.title, "Q4 KPI Card");
    assert_eq!(created_tpl.version, 1);

    // 2. Invalid .op JSON must return 400
    let bad_resp = client
        .post(format!("{base}/api/designs"))
        .json(&json!({
            "title": "Broken",
            "opJson": "{ not valid json"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_resp.status(), reqwest::StatusCode::BAD_REQUEST);

    let bad_import = client
        .post(format!("{base}/api/designs/import"))
        .body("not-json-at-all")
        .send()
        .await
        .unwrap();
    assert_eq!(bad_import.status(), reqwest::StatusCode::BAD_REQUEST);

    // 3. Create design via POST /api/designs
    let mut starter = create_starter_op_doc(OpTemplateKind::ArchitectureDiagram);
    starter.name = "Platform Architecture".to_string();
    let created: DesignRecord = client
        .post(format!("{base}/api/designs"))
        .json(&json!({
            "title": "Platform Architecture",
            "opJson": starter.to_op_json_pretty().unwrap(),
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(created.title, "Platform Architecture");
    assert_eq!(created.version, 1);

    // List designs contains both
    let list_val: Value = client
        .get(format!("{base}/api/designs"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list_val["designs"].as_array().unwrap().len(), 2);

    // 4. SVG, Code (all 4 targets + invalid target 400), Lint
    let svg_resp = client
        .get(format!("{base}/api/designs/{}/svg?page=0", created.id))
        .send()
        .await
        .unwrap();
    assert_eq!(svg_resp.status(), reqwest::StatusCode::OK);
    assert!(svg_resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("image/svg+xml"));
    let svg_body = svg_resp.text().await.unwrap();
    assert!(svg_body.contains("<svg") && svg_body.contains("</svg>"));

    for target in ["html", "react", "css", "arkts"] {
        let code_resp: DesignCodeResponse = client
            .get(format!(
                "{base}/api/designs/{}/code?target={target}&page=0",
                created.id
            ))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(code_resp.target, target);
        assert!(!code_resp.code.trim().is_empty());
    }

    let bad_target = client
        .get(format!(
            "{base}/api/designs/{}/code?target=cobol",
            created.id
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_target.status(), reqwest::StatusCode::BAD_REQUEST);

    let lint_resp: DesignLintResponse = client
        .get(format!("{base}/api/designs/{}/lint?page=0", created.id))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(lint_resp.design_id, created.id);
    assert_eq!(lint_resp.issue_count, lint_resp.issues.len());

    // 5. Update design -> version 2, then restore version 1 -> version 3
    let mut modified = OpDocument::from_op_json(&created.op_json).unwrap();
    assert!(modified.update_node_text(0, "arch-title", "Updated Architecture V2"));
    let updated: DesignRecord = client
        .put(format!("{base}/api/designs/{}", created.id))
        .json(&json!({
            "title": "Platform Architecture V2",
            "opJson": modified.to_op_json_pretty().unwrap(),
            "summary": "Renamed diagram heading",
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(updated.version, 2);
    assert!(updated.op_json.contains("Updated Architecture V2"));

    let versions_val: Value = client
        .get(format!("{base}/api/designs/{}/versions", created.id))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(versions_val["versions"].as_array().unwrap().len(), 2);

    let restored: DesignRecord = client
        .post(format!("{base}/api/designs/{}/restore/1", created.id))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(restored.version, 3);
    assert_eq!(restored.title, "Platform Architecture");
    assert!(restored.op_json.contains("OpenLark Multi-Tier Architecture"));

    // 6. Import real repo .op files (`design/find-replace.op` and `design/jiange.op`) & export with Content-Disposition
    let find_replace_raw = std::fs::read_to_string(repo_root().join("design/find-replace.op")).unwrap();
    let imported_fr: DesignRecord = client
        .post(format!("{base}/api/designs/import"))
        .body(find_replace_raw)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(imported_fr.version, 1);

    let export_resp = client
        .get(format!("{base}/api/designs/{}/export", imported_fr.id))
        .send()
        .await
        .unwrap();
    assert_eq!(export_resp.status(), reqwest::StatusCode::OK);
    let disp = export_resp
        .headers()
        .get("content-disposition")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(disp.contains("attachment") && disp.contains(".op\""));
    let exported_op = export_resp.text().await.unwrap();
    let reparsed = OpDocument::from_op_json(&exported_op).unwrap();
    assert_eq!(reparsed.total_node_count(), 34);

    let jiange_raw = std::fs::read_to_string(repo_root().join("design/jiange.op")).unwrap();
    let imported_jg: DesignRecord = client
        .post(format!("{base}/api/designs/import"))
        .body(jiange_raw)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let jg_doc = OpDocument::from_op_json(&imported_jg.op_json).unwrap();
    assert_eq!(jg_doc.total_node_count(), 498);

    // 7. Delete design
    let del = client
        .delete(format!("{base}/api/designs/{}", created_tpl.id))
        .send()
        .await
        .unwrap();
    assert_eq!(del.status(), reqwest::StatusCode::NO_CONTENT);

    let gone = client
        .get(format!("{base}/api/designs/{}", created_tpl.id))
        .send()
        .await
        .unwrap();
    assert_eq!(gone.status(), reqwest::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn designs_embed_backlinks_search_rag_dlp_audit_and_rbac() {
    let (base, _state) = spawn_test_server(false).await;
    let client = reqwest::Client::new();

    // Unauthenticated access rejected when anonymous demo disabled
    let unauth = client
        .get(format!("{base}/api/designs"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

    // Register primary owner account (demo password is only enabled when allow_anonymous_demo=true)
    let me: MeResponse = client
        .post(format!("{base}/api/auth/register"))
        .json(&AuthCredentials {
            email: "owner@openlark.dev".into(),
            password: "owner-strong-password-123".into(),
            name: Some("Design Owner".into()),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let owner_token = me.token.unwrap();

    // Create a design containing distinctive searchable text
    let mut op = create_starter_op_doc(OpTemplateKind::UiCard);
    op.name = "Quantum Telemetry Spec".to_string();
    assert!(op.update_node_text(0, "card-title", "Zephyr Quantum Telemetry"));
    let design: DesignRecord = client
        .post(format!("{base}/api/designs"))
        .bearer_auth(&owner_token)
        .json(&json!({
            "title": "Quantum Telemetry Spec",
            "opJson": op.to_op_json_pretty().unwrap(),
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    // Create a doc and embed the design
    let doc: DocMeta = client
        .post(format!("{base}/api/docs"))
        .bearer_auth(&owner_token)
        .json(&CreateDocRequest {
            title: "Telemetry PRD".into(),
            kind: "doc".into(),
            parent_id: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let embed: DesignEmbedResponse = client
        .post(format!("{base}/api/docs/{}/embed/openpencil", doc.id))
        .bearer_auth(&owner_token)
        .json(&json!({
            "designId": design.id,
            "opJson": design.op_json,
            "appendToDoc": true,
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(embed.doc_id, doc.id);
    assert_eq!(embed.design_id, Some(design.id));
    assert!(embed.svg.contains("<svg"));
    assert!(embed.markdown_block.starts_with("```openpencil\n"));

    // Verify backlinks include the doc
    let backlinks: Value = client
        .get(format!("{base}/api/designs/{}/backlinks", design.id))
        .bearer_auth(&owner_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let refs = backlinks["references"].as_array().unwrap();
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0]["id"].as_u64(), Some(doc.id));

    // Verify workspace search finds the design via its text node content
    let search: Value = client
        .get(format!("{base}/api/search?q=Zephyr"))
        .bearer_auth(&owner_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let design_hits = search["designs"].as_array().unwrap();
    assert!(design_hits
        .iter()
        .any(|d| d["id"].as_u64() == Some(design.id)));

    // Verify RAG ask-workspace includes the design citation
    let rag: WorkspaceAskResponse = client
        .post(format!("{base}/api/ai/ask-workspace"))
        .bearer_auth(&owner_token)
        .json(&WorkspaceAskRequest {
            question: "Zephyr Quantum Telemetry".into(),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(rag
        .citations
        .iter()
        .any(|c| c.source_type == "design" && c.source_id == design.id));

    // Verify DLP blocks sensitive secret-key inside design text node and logs audit event
    let mut dlp_doc = OpDocument::new("Leaky Design");
    let _ = dlp_doc.add_node(
        0,
        None,
        OpNode::text("t1", "Secret", "token=secret-key-999", 14.0, "#1F2329"),
    );
    let dlp_resp = client
        .post(format!("{base}/api/designs"))
        .bearer_auth(&owner_token)
        .json(&json!({
            "title": "Leaky Design",
            "opJson": dlp_doc.to_op_json_pretty().unwrap(),
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(dlp_resp.status(), reqwest::StatusCode::FORBIDDEN);

    let audit: Value = client
        .get(format!("{base}/api/audit-logs?limit=20"))
        .bearer_auth(&owner_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let logs = audit["logs"].as_array().unwrap();
    assert!(logs.iter().any(|l| l["action"] == "design.create"));
    assert!(logs
        .iter()
        .any(|l| l["action"] == "dlp.blocked" && l["resourceType"] == "design"));

    // Verify RBAC: second registered member cannot delete owner's design
    let member_me: MeResponse = client
        .post(format!("{base}/api/auth/register"))
        .json(&AuthCredentials {
            email: "member@openlark.dev".into(),
            password: "strong-password-123".into(),
            name: Some("Member User".into()),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let member_token = member_me.token.unwrap();
    let forbidden_del = client
        .delete(format!("{base}/api/designs/{}", design.id))
        .bearer_auth(&member_token)
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden_del.status(), reqwest::StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn builtin_harness_config_redaction_and_ai_generate_offline_and_mock_llm() {
    let (base, state) = spawn_test_server(true).await;
    let client = reqwest::Client::new();

    // 1. Default Harness config
    let default_cfg: HarnessConfigView = client
        .get(format!("{base}/api/ai/harness/config"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!default_cfg.has_api_key);
    assert!(default_cfg.api_key_masked.is_none());

    // 2. Create a design and run offline Built-in Harness generation
    let design: DesignRecord = client
        .post(format!("{base}/api/designs/from-template"))
        .json(&json!({ "template": "ui-card", "title": "Harness Target" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let initial_nodes = OpDocument::from_op_json(&design.op_json)
        .unwrap()
        .total_node_count();

    let gen_offline: DesignAiGenerateResponse = client
        .post(format!("{base}/api/designs/{}/ai-generate", design.id))
        .json(&DesignAiGenerateRequest {
            prompt: "Add a dark purple billing summary card".into(),
            page: Some(0),
            mode: Some("refine".into()),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(gen_offline.engine, "builtin-offline");
    assert_eq!(gen_offline.design.version, 2);
    assert!(gen_offline.svg.contains("<svg"));
    let refined_nodes = OpDocument::from_op_json(&gen_offline.design.op_json)
        .unwrap()
        .total_node_count();
    assert!(refined_nodes > initial_nodes);

    // 3. Spawn a mock OpenAI-compatible Built-in Harness endpoint and configure it via PUT /api/ai/harness/config
    let mock_doc = create_starter_op_doc(OpTemplateKind::MobileScreen);
    let mock_op_json = mock_doc.to_op_json_pretty().unwrap();
    let mock_app = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move || {
            let payload = mock_op_json.clone();
            async move {
                axum::Json(json!({
                    "choices": [{
                        "message": {
                            "content": format!("```openpencil\n{payload}\n```")
                        }
                    }]
                }))
            }
        }),
    );
    let mock_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = mock_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(mock_listener, mock_app).await;
    });

    let raw_secret = "sk-openlark-harness-test-9876543210";
    let saved_cfg: HarnessConfigView = client
        .put(format!("{base}/api/ai/harness/config"))
        .json(&HarnessConfigUpdate {
            base_url: format!("http://{mock_addr}/v1"),
            model: "openlark-design-v1".into(),
            api_key: Some(raw_secret.into()),
            temperature: Some(0.15),
            system_prompt: Some("Return clean OpenPencil JSON".into()),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(saved_cfg.has_api_key);
    assert_eq!(saved_cfg.api_key_masked.as_deref(), Some("sk-o...3210"));

    // Verify GET redacts raw key and DB stores AES-256-GCM sealed ciphertext (not plaintext)
    let raw_get_body = client
        .get(format!("{base}/api/ai/harness/config"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!raw_get_body.contains(raw_secret));
    let stored = state.db.get_harness_config(1).unwrap().unwrap();
    let enc = stored.api_key_enc.unwrap();
    assert!(enc.starts_with("v1:"));
    assert!(!enc.contains(raw_secret));

    // Trigger AI generate -> hits configured built-in Harness endpoint!
    let gen_live: DesignAiGenerateResponse = client
        .post(format!("{base}/api/designs/{}/ai-generate", design.id))
        .json(&DesignAiGenerateRequest {
            prompt: "Redesign as mobile inbox".into(),
            page: Some(0),
            mode: Some("replace".into()),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(gen_live.engine, "harness:openlark-design-v1");
    assert_eq!(gen_live.design.version, 3);
    assert!(gen_live.design.op_json.contains("OpenLark Inbox"));
}

#[tokio::test]
async fn server_mcp_design_tools_and_realtime_ws() {
    let (base, _state) = spawn_test_server(true).await;
    let client = reqwest::Client::new();

    // 1. Verify MCP tools/list includes all OpenPencil tools and omits openpencil_bridge_push
    let list_rpc: Value = client
        .post(format!("{base}/api/mcp"))
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tool_names: Vec<&str> = list_rpc["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for required in [
        "design_list",
        "design_get",
        "design_create",
        "design_update_node",
        "design_export_svg",
        "design_export_code",
        "design_lint",
        "design_ai_generate",
        "doc_insert_openpencil",
    ] {
        assert!(tool_names.contains(&required), "missing MCP tool {required}");
    }
    assert!(
        !tool_names.contains(&"openpencil_bridge_push"),
        "external bridge tool must be omitted"
    );

    // Helper to call an MCP tool and parse its JSON text payload
    async fn call_mcp(client: &reqwest::Client, base: &str, name: &str, args: Value) -> Value {
        let resp: Value = client
            .post(format!("{base}/api/mcp"))
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": name, "arguments": args }
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(
            resp.get("error").is_none(),
            "MCP tool {name} failed: {resp}"
        );
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        serde_json::from_str(text).unwrap()
    }

    // 2. design_create -> design_list -> design_get -> design_update_node -> svg/code/lint/ai_generate
    let created = call_mcp(
        &client,
        &base,
        "design_create",
        json!({ "template": "ui-card", "title": "MCP Card" }),
    )
    .await;
    let design_id = created["id"].as_u64().unwrap();

    let listed = call_mcp(&client, &base, "design_list", json!({})).await;
    assert!(listed["designs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["id"].as_u64() == Some(design_id)));

    let fetched = call_mcp(&client, &base, "design_get", json!({ "designId": design_id })).await;
    assert_eq!(fetched["title"], "MCP Card");

    let patched = call_mcp(
        &client,
        &base,
        "design_update_node",
        json!({
            "designId": design_id,
            "nodeId": "card-kpi",
            "text": "99,999",
            "fill": "#00B42A"
        }),
    )
    .await;
    assert_eq!(patched["version"].as_u64(), Some(2));
    assert!(patched["opJson"].as_str().unwrap().contains("99,999"));

    let svg_val = call_mcp(
        &client,
        &base,
        "design_export_svg",
        json!({ "designId": design_id }),
    )
    .await;
    assert!(svg_val["svg"].as_str().unwrap().contains("99,999"));

    let code_val = call_mcp(
        &client,
        &base,
        "design_export_code",
        json!({ "designId": design_id, "target": "react" }),
    )
    .await;
    assert!(code_val["code"].as_str().unwrap().contains("export function"));

    let lint_val = call_mcp(
        &client,
        &base,
        "design_lint",
        json!({ "designId": design_id }),
    )
    .await;
    assert!(lint_val["issues"].is_array());

    let ai_val = call_mcp(
        &client,
        &base,
        "design_ai_generate",
        json!({ "designId": design_id, "prompt": "Add green status footer" }),
    )
    .await;
    assert_eq!(ai_val["engine"], "builtin-offline");

    // 3. doc_insert_openpencil appends canonical ```openpencil fenced block & tracks backlinks
    let doc: DocMeta = client
        .post(format!("{base}/api/docs"))
        .json(&CreateDocRequest {
            title: "Design Review Doc".into(),
            kind: "doc".into(),
            parent_id: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let inserted = call_mcp(
        &client,
        &base,
        "doc_insert_openpencil",
        json!({ "docId": doc.id, "designId": design_id }),
    )
    .await;
    let md = inserted["markdown"].as_str().unwrap();
    assert!(md.contains("```openpencil\n"));
    let parsed_blocks = extract_openpencil_blocks_from_markdown(md);
    assert_eq!(parsed_blocks.len(), 1);
    assert_eq!(
        parsed_blocks[0]
            .extra
            .get("x-openlark-design-id")
            .and_then(Value::as_u64),
        Some(design_id)
    );

    let backlinks: Value = client
        .get(format!("{base}/api/designs/{design_id}/backlinks"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(backlinks["references"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"].as_u64() == Some(doc.id)));

    // 4. Realtime WebSocket broadcast on /api/designs/{id}/ws
    let ws_url = format!("{}/api/designs/{design_id}/ws", base.replace("http://", "ws://"));
    let (mut ws1, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
    let (mut ws2, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();

    // Both receive initial design_state
    let init1 = ws1.next().await.unwrap().unwrap();
    let init2 = ws2.next().await.unwrap().unwrap();
    assert!(init1.to_text().unwrap().contains("design_state"));
    assert!(init2.to_text().unwrap().contains("design_state"));

    // Client 1 sends a design_update; Client 2 receives design_updated with incremented version
    let mut updated_doc = create_starter_op_doc(OpTemplateKind::UiCard);
    updated_doc.name = "WS Synced Card".to_string();
    ws1.send(WsMsg::Text(
        json!({
            "type": "design_update",
            "title": "WS Synced Card",
            "opJson": updated_doc.to_op_json_pretty().unwrap(),
        })
        .to_string()
        .into(),
    ))
    .await
    .unwrap();

    let msg2 = ws2.next().await.unwrap().unwrap();
    let ev: Value = serde_json::from_str(msg2.to_text().unwrap()).unwrap();
    assert_eq!(ev["type"], "design_updated");
    assert_eq!(ev["title"], "WS Synced Card");
    assert!(ev["version"].as_u64().unwrap() >= 4);
}
