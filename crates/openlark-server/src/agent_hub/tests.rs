use super::*;
use openlark_core::project;

fn request(body: Value) -> OwnerRequest {
    OwnerRequest::parse(body).unwrap()
}
fn recall() -> Value {
    json!({"op":"recall","query":{"task":"eventGate","model":"offline"}})
}

#[tokio::test]
async fn isolated_server_denies_demo_and_cross_user_authority() {
    let app = AppState::new_memory();
    let owner = {
        let mut locked = app.inner.write().await;
        project::add_note(
            &mut locked.snapshot,
            None,
            "Contract",
            "eventGate is Friday",
        );
        locked.snapshot.user.id
    };
    let other = app
        .db
        .create_user("other@example.invalid", "Other", "!")
        .unwrap()
        .0
        .id;
    let data = json!({"op":"grant","workspace":1,"name":"Independent agent","mode":"auto","model":"offline"});
    let anon = manage(State(app.clone()), HeaderMap::new(), Json(data.clone())).await;
    assert_eq!(anon.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        owner_op(&app, other, request(data.clone())).await,
        Err(Fault::Denied)
    );
    let created = owner_op(&app, owner, request(data)).await.unwrap();
    let token = created["token"].as_str().unwrap();
    let id = created["grant"]["id"].as_str().unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    assert!(
        matches!(verified_credential(&app,&headers,"GET"),Err(r) if r.status()==StatusCode::FORBIDDEN)
    );
    let management = manage(
        State(app.clone()),
        headers.clone(),
        Json(json!({"op":"list","workspace":1})),
    )
    .await;
    assert_eq!(management.status(), StatusCode::FORBIDDEN);
    let response = call(State(app.clone()), headers.clone(), Json(recall())).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    let other_grants = list(&app, other, 1).unwrap();
    assert_eq!(other_grants["grants"], json!([]));
    let revoke = json!({"op":"revoke","id":id,"workspace":1});
    assert_eq!(
        owner_op(&app, other, request(revoke.clone())).await,
        Err(Fault::Denied)
    );
    let denied = invoke(
        &app,
        token,
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"doc_read","arguments":{"docId":10}}}),
    )
    .await
    .unwrap();
    assert_eq!(denied["result"]["isError"], true);
    let doc = invoke(&app, token, recall()).await.unwrap();
    assert_eq!(doc["status"], "ready");
    assert!(doc["evidence"][0]["snippet"]
        .as_str()
        .unwrap()
        .contains("Friday"));
    let owner_info = owner_op(
        &app,
        owner,
        request(json!({"workspace":1,"id":id,"op":"inspect"})),
    )
    .await
    .unwrap();
    assert!(!owner_info.to_string().contains(token));
    assert!(!owner_info.to_string().contains("Friday"));
    let old_record = lookup(&app, None, &sha256_hex(token.as_bytes())).unwrap();
    owner_op(&app, owner, request(revoke)).await.unwrap();
    assert_eq!(persist(&app, old_record), Err(Fault::Stale));
    assert_eq!(invoke(&app, token, recall()).await, Err(Fault::Denied));
}

#[test]
fn full_backup_omits_agent_and_team_grants_and_clears_destination() {
    let state = AppState::new_memory();
    let db = &state.db;
    db.with_conn(|conn| {
        conn.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS team_memberships (
               id TEXT PRIMARY KEY, owner INTEGER NOT NULL, member INTEGER NOT NULL,
               workspace INTEGER NOT NULL, generation INTEGER NOT NULL, payload TEXT NOT NULL);
             INSERT INTO team_memberships VALUES ('fixture',1,2,1,1,'{}');
             INSERT INTO ol_agent_grants(digest,owner,workspace,grant_id,serial,body,expires)
               VALUES ('fake',1,1,'fixture',1,'opaque',4000000000);",
        )
        .map_err(|e| e.to_string())
    })
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("backup.tar.gz");
    let manifest = db.export_backup_to_path(&file).unwrap();
    assert!(!manifest
        .tables
        .iter()
        .any(|t| matches!(t.name.as_str(), "ol_agent_grants" | "team_memberships")));
    assert!(manifest.tables.iter().any(|t| t.name == "kv_meta"));
    db.restore_backup_from_path(&file).unwrap();
    let count=db.with_conn(|conn|{
        conn.query_row("SELECT (SELECT COUNT(*) FROM ol_agent_grants)+(SELECT COUNT(*) FROM team_memberships)",
            [],|r|r.get::<_,u64>(0)).map_err(|e|e.to_string())
    }).unwrap();
    assert_eq!(count, 0);
}
