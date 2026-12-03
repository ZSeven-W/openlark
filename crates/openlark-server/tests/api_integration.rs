use openlark_core::model::*;
use openlark_server::{build_router, AppState};
use serde_json::{json, Value};
use tokio::net::TcpListener;

async fn spawn_test_server() -> String {
    let state = AppState::new_memory();
    let app = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn rest_api_end_to_end_crud_trash_formulas_ai_and_mcp() {
    let base = spawn_test_server().await;
    let client = reqwest::Client::new();

    // 1. Health check
    let health: Value = client
        .get(format!("{base}/healthz"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["ok"], true);
    assert_eq!(health["service"], "openlark-rust-server");

    // 2. Auth login + /api/me
    let me: MeResponse = client
        .post(format!("{base}/api/auth/login"))
        .json(&AuthCredentials {
            email: "kay@openlark.dev".into(),
            password: "demo".into(),
            name: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = me.token.clone().unwrap();
    let me_check: MeResponse = client
        .get(format!("{base}/api/me"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me_check.user.email, "kay@openlark.dev");

    // 3. Docs CRUD + content + pin + trash/restore
    let created: DocMeta = client
        .post(format!("{base}/api/docs"))
        .json(&CreateDocRequest {
            title: "Rust API 验证文档".into(),
            kind: "doc".into(),
            parent_id: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let updated_content: DocContent = client
        .put(format!("{base}/api/docs/{}/content", created.id))
        .json(&json!({ "markdown": "## 更新标题\n\n纯 Rust 后端写入成功。" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(updated_content.revision, 2);

    let trashed: DocMeta = client
        .post(format!("{base}/api/docs/{}/trash", created.id))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(trashed.trashed);

    let restored: DocMeta = client
        .post(format!("{base}/api/docs/{}/restore", created.id))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!restored.trashed);

    // 4. Sheet cell patch + formula recalc
    let patched_sheet: SheetWorkbook = client
        .post(format!("{base}/api/sheets/20/cells"))
        .json(&SheetCellsPatchRequest {
            sheet_id: 1,
            cells: vec![SheetCellPatch {
                a1: "B2".into(),
                raw: "200".into(),
            }],
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let d2 = patched_sheet.sheets[0].get_cell_by_a1("D2").unwrap();
    assert_eq!(d2.computed, "99800");

    // 5. Base record create + patch
    let base_table: BaseTable = client
        .post(format!("{base}/api/bases/30/records"))
        .json(&CreateBaseRecordRequest {
            title: "Rust 接口测试任务".into(),
            owner: "Kay".into(),
            status: BaseStatus::Todo,
            priority: "P0".into(),
            progress: 20,
            due_date: "2026-12-15".into(),
            module_tag: "测试".into(),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let new_rec = base_table.records.last().unwrap().id;
    let patched_base: BaseTable = client
        .patch(format!("{base}/api/bases/30/records/{new_rec}"))
        .json(&PatchBaseRecordRequest {
            status: Some(BaseStatus::Done),
            progress: Some(100),
            done: Some(true),
            title: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(patched_base.records.last().unwrap().status, BaseStatus::Done);

    // 6. Workspace AI Q&A
    let ai: WorkspaceAskResponse = client
        .post(format!("{base}/api/ai/ask-workspace"))
        .json(&WorkspaceAskRequest {
            question: "分析 Q4 营收表".into(),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!ai.answer.is_empty());

    // 7. MCP JSON-RPC tools/list & tools/call
    let mcp_list: Value = client
        .post(format!("{base}/api/mcp"))
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(mcp_list["result"]["tools"].as_array().unwrap().len() >= 6);

    let mcp_call: Value = client
        .post(format!("{base}/api/mcp"))
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "workspace_search",
                "arguments": { "question": "梳理需求池进度" }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(mcp_call["result"]["content"][0]["text"].is_string());
}
