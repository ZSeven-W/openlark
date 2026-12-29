//! Disposable self-hosted project. No real accounts, secrets or live services.
use openlark_core::project::{add_item, add_note};
use openlark_server::{build_router, teams::allowed_docs, AppState};
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use tokio::net::TcpListener;

async fn send(client: &Client, base: &str, token: &str, op: Value, expected: StatusCode) -> Value {
    let response = client
        .post(format!("{base}/api/teams"))
        .bearer_auth(token)
        .json(&op)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), expected, "operation {:?}", op["op"]);
    if expected == StatusCode::OK {
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        response.json().await.unwrap()
    } else {
        Value::Null
    }
}

#[tokio::test]
async fn membership_requires_a_real_account_and_revocation_survives_legacy_paths() {
    let state = AppState::new_with_persistence(None, false);
    let guest = state
        .db
        .create_user("guest@example.test", "Same name", "!")
        .unwrap()
        .0;
    let other = state
        .db
        .create_user("other@example.test", "Same name", "!")
        .unwrap()
        .0;
    let (host, member, stranger, workspace, folder, doc, private, sheet) = {
        let mut store = state.inner.write().await;
        let uid = store.snapshot.user.id;
        let folder = add_item(&mut store.snapshot, None, "Team project", "folder");
        let doc = add_note(
            &mut store.snapshot,
            Some(folder),
            "Public",
            "Team-only phrase",
        );
        let private = add_note(&mut store.snapshot, None, "Not shared", "Private string");
        let sheet = add_item(&mut store.snapshot, Some(folder), "Table", "sheet");
        store.snapshot.sheets.push(openlark_core::SheetWorkbook {
            doc_id: sheet,
            title: "Internal metadata".into(),
            revision: 1,
            sheets: vec![],
        });
        let wid = store.snapshot.workspaces[0].id;
        (
            store.create_session(uid),
            store.create_session(guest.id),
            store.create_session(other.id),
            wid,
            folder,
            doc,
            private,
            sheet,
        )
    };
    state.persist().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = build_router(state.clone());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = Client::new();
    let ok = StatusCode::OK;
    let denied = StatusCode::FORBIDDEN;
    let list = send(&client, &base, &member, json!({"op":"list"}), ok).await;
    assert_eq!(list["account"], guest.id.to_string());
    let share = json!({"folder":folder,"role":"comment","days":7});
    let invite =
        json!({"op":"invite","member":list["account"],"workspace":workspace,"share":share});
    send(&client, &base, &stranger, invite.clone(), denied).await;
    let result = send(&client, &base, &host, invite, ok).await;
    let id = result["memberships"][0]["id"].as_str().unwrap();
    let accept = json!({"op":"accept","id":id,"generation":1});
    send(&client, &base, &stranger, accept.clone(), denied).await;
    let read = json!({"op":"read","id":id,"generation":1,"doc":doc});
    send(&client, &base, &member, read, denied).await;
    send(&client, &base, &member, accept, ok).await;
    let browse = json!({"op":"browse","id":id,"generation":2,"query":"phrase"});
    let entries = send(&client, &base, &member, browse, ok).await;
    assert_eq!(entries["entries"].as_array().unwrap().len(), 1);
    let visible = allowed_docs(
        &state,
        guest.id,
        &state.inner.read().await.snapshot,
        workspace,
    )
    .unwrap();
    assert!(visible.contains(&doc) && !visible.contains(&private));
    assert!(!visible.contains(&sheet));
    let shared = send(
        &client,
        &base,
        &member,
        json!({"op":"read","id":id,"generation":2,"doc":sheet}),
        ok,
    )
    .await;
    assert!(!shared.to_string().contains("Internal metadata"));
    let mut review = json!({"op":"comment","id":id,"generation":2,"doc":sheet,
        "review":shared["preview"]["review"],"revision":1,"body":"Check the totals"});
    let posted = send(&client, &base, &member, review.clone(), ok).await;
    assert_eq!(posted["preview"]["comments"][0]["body"], "Check the totals");
    send(&client, &base, &stranger, review.clone(), denied).await;
    let read = json!({"op":"read","id":id,"generation":2,"doc":doc});
    let result = send(&client, &base, &member, read.clone(), ok).await;
    assert_eq!(result["preview"]["text"], "Team-only phrase");
    let rev = result["preview"]["revision"].as_u64().unwrap();
    send(
        &client,
        &base,
        &member,
        json!({"op":"read","id":id,"generation":2,"doc":private}),
        denied,
    )
    .await;
    let mut update =
        json!({"op":"edit","id":id,"generation":2,"revision":rev,"doc":doc,"body":"review"});
    send(&client, &base, &member, update.clone(), denied).await;
    update["op"] = json!("comment");
    let result = send(&client, &base, &member, update, ok).await;
    assert_eq!(result["preview"]["comments"][0]["body"], "review");
    let change = json!({"op":"share","id":id,"generation":2,"share":{"folder":folder,"role":"edit","days":2,"offline":true}});
    send(&client, &base, &host, change, ok).await;
    send(&client, &base, &member, read, StatusCode::CONFLICT).await;
    let result = send(
        &client,
        &base,
        &member,
        json!({"op":"edit","id":id,"generation":3,"revision":rev+1,"doc":doc,"body":"Updated"}),
        ok,
    )
    .await;
    assert_eq!(result["preview"]["text"], "Updated");
    send(
        &client,
        &base,
        &host,
        json!({"op":"revoke","id":id,"generation":3}),
        ok,
    )
    .await;
    send(
        &client,
        &base,
        &member,
        json!({"op":"read","id":id,"generation":3,"doc":doc}),
        denied,
    )
    .await;
    review["generation"] = json!(3);
    send(&client, &base, &member, review, denied).await;
    assert!(allowed_docs(
        &state,
        guest.id,
        &state.inner.read().await.snapshot,
        workspace
    )
    .unwrap()
    .is_empty());
    let snapshot = client
        .get(format!("{base}/api/snapshot"))
        .bearer_auth(&member)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!snapshot.contains("Private string") && !snapshot.contains("Updated"));
    let content = client
        .get(format!("{base}/api/docs/{doc}/content"))
        .bearer_auth(&member)
        .send()
        .await
        .unwrap();
    assert_eq!(content.status(), denied);
    task.abort();
}

#[test]
fn restoring_before_the_first_invitation_keeps_the_workspace_protected() {
    let state = AppState::new_with_persistence(None, false);
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("before-invites.tar.gz");
    state.db.export_backup_to_path(&archive).unwrap();
    state.db.set_meta("team:protected:1", "1").unwrap();
    state.db.restore_backup_from_path(&archive).unwrap();
    assert_eq!(
        state.db.get_meta("team:protected:1").unwrap().as_deref(),
        Some("1")
    );
}

#[test]
fn full_sql_restore_does_not_restore_rollout_or_review_approval() {
    use openlark_core::hub::evolution::{read, Rollout, Stage};
    let state = AppState::new_with_persistence(None, false);
    let mut s = state.db.load_snapshot().unwrap();
    s.projects.insert(
        "hub:1:evolution".into(),
        json!({
            "lessons":[{"goal":"keep this","stage":"Enabled","verifiedBy":1}],
            "patches":[{"state":"Live","approved_by":1,"percent":100}]
        }),
    );
    state.db.persist_full_snapshot_internal(&s, None).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("old.tar.gz");
    state.db.export_backup_to_path(&archive).unwrap();
    state.db.restore_backup_from_path(&archive).unwrap();
    let restored = state.db.load_snapshot().unwrap();
    let ledger = read(&restored, 1);
    assert_eq!(ledger.lessons[0].stage, Stage::Candidate);
    assert_eq!(ledger.lessons[0].goal, "keep this");
    assert_eq!(ledger.patches[0].state, Rollout::Draft);
    assert!(ledger.patches[0].approved_by.is_none());
}
