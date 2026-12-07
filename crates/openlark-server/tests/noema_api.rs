use openlark_core::noema::{
    NoemaDistillOutcome, NoemaMemoryKind, NoemaMemoryPack, NoemaMemoryState, NoemaPageIndex,
    NoemaPolicyUpdateRequest, NoemaRecallRequest, NoemaRememberRequest, NoemaReviewAction,
    NoemaReviewOutcome, NoemaScope, NoemaSensitivity, NoemaSubmitOutcome, NoemaWritePolicy,
};
use openlark_server::{build_router, AppState};
use serde_json::{json, Value};
use tokio::net::TcpListener;

async fn spawn_test_server() -> (String, AppState) {
    let state = AppState::new_memory();
    let app = build_router(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), state)
}

#[tokio::test]
async fn noema_rest_endpoints_and_mcp_tools_end_to_end() {
    let (base, state) = spawn_test_server().await;
    let client = reqwest::Client::new();

    // 1. Fetch initial Noema state
    let st0: NoemaMemoryState = client
        .get(format!("{base}/api/noema/state"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(st0.active_memory_count() >= 5);
    assert!(st0.pending_candidate_count() >= 2);

    // 2. Submit secret -> rejected by secret gate
    let sec_out: NoemaSubmitOutcome = client
        .post(format!("{base}/api/noema/remember"))
        .json(&NoemaRememberRequest {
            text: "Deploy token ghp_1234567890abcdef1234567890abcd".into(),
            scope: NoemaScope::Project,
            kind: NoemaMemoryKind::Constraint,
            sensitivity: NoemaSensitivity::Internal,
            tags: vec![],
            entities: vec![],
            source_doc_id: None,
            source_doc_title: None,
            wiki_space_id: None,
            confidence: 0.9,
            importance: 0.8,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(sec_out, NoemaSubmitOutcome::RejectedSecret);

    // 3. Submit normal memory -> queued -> accept
    let sub_out: NoemaSubmitOutcome = client
        .post(format!("{base}/api/noema/remember"))
        .json(&NoemaRememberRequest {
            text: "OpenLark 服务端通过 noema_state 表持久化记忆图谱。".into(),
            scope: NoemaScope::Project,
            kind: NoemaMemoryKind::Decision,
            sensitivity: NoemaSensitivity::Internal,
            tags: vec!["持久化".into()],
            entities: vec!["OpenLark".into()],
            source_doc_id: Some(10),
            source_doc_title: Some("P2 同步服务设计".into()),
            wiki_space_id: Some(1),
            confidence: 0.95,
            importance: 0.85,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let NoemaSubmitOutcome::Queued { candidate_id } = sub_out else {
        panic!("expected Queued outcome");
    };

    let rev_out: NoemaReviewOutcome = client
        .post(format!("{base}/api/noema/review/{candidate_id}"))
        .json(&NoemaReviewAction::Accept)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(matches!(rev_out, NoemaReviewOutcome::Accepted { .. }));

    // 4. Distill doc 10
    let distill: NoemaDistillOutcome = client
        .post(format!("{base}/api/noema/distill/10"))
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(distill.doc_id, 10);

    // 5. Recall & Catalog
    let pack: NoemaMemoryPack = client
        .post(format!("{base}/api/noema/recall"))
        .json(&NoemaRecallRequest {
            query: "OpenLark 持久化".into(),
            budget_tokens: 1000,
            limit: 6,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!pack.hits.is_empty());

    let catalog: NoemaPageIndex = client
        .get(format!("{base}/api/noema/catalog"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!catalog.pages.is_empty());

    // 6. Change write policy + verify SQLite persistence reload
    let pol_state: NoemaMemoryState = client
        .put(format!("{base}/api/noema/policy"))
        .json(&NoemaPolicyUpdateRequest {
            write_policy: NoemaWritePolicy::AutoAccept,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(pol_state.write_policy, NoemaWritePolicy::AutoAccept);

    let reloaded = state.db.load_snapshot().unwrap();
    assert_eq!(reloaded.noema.write_policy, NoemaWritePolicy::AutoAccept);

    // 7. MCP tools check
    let mcp_list: Value = client
        .post(format!("{base}/api/mcp"))
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tools = mcp_list["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "noema_recall"));
    assert!(tools.iter().any(|t| t["name"] == "noema_catalog"));

    let mcp_recall: Value = client
        .post(format!("{base}/api/mcp"))
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "noema_recall",
                "arguments": { "query": "CRDT 水位线" }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(mcp_recall["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("CRDT"));
}
