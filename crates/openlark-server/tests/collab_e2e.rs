use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use openlark_collab::{
    decode_server_msg, encode_client_msg, encode_ops, ClientMessage, Doc, Op, ServerMessage,
    SyncClient, SyncClientOptions, SyncMode, ROOT,
};
use openlark_core::model::*;
use openlark_ooxml::{build_docx, parse_docx, parse_markdown, read_xlsx};
use openlark_server::security::totp_code_at;
use openlark_server::{build_router, export_backup, restore_backup, AppState, BackupManifest};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{AUTHORIZATION, COOKIE};
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

async fn spawn_server(state: AppState) -> (String, String) {
    let app = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), format!("ws://{addr}"))
}

fn temp_dir_path(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "openlark-e2e-{label}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ws_req(url: &str, bearer: Option<&str>) -> tokio_tungstenite::tungstenite::http::Request<()> {
    let mut req = url.into_client_request().unwrap();
    if let Some(tok) = bearer {
        req.headers_mut().insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {tok}")).unwrap(),
        );
    }
    req
}

fn ws_req_cookie(url: &str, cookie: &str) -> tokio_tungstenite::tungstenite::http::Request<()> {
    let mut req = url.into_client_request().unwrap();
    req.headers_mut()
        .insert(COOKIE, HeaderValue::from_str(cookie).unwrap());
    req
}

#[tokio::test]
async fn binary_crdt_collab_convergence_presence_late_joiner_and_sqlite_restart() {
    let data_dir = temp_dir_path("crdt-restart");
    let state1 = AppState::new_with_persistence(Some(data_dir.clone()), false);
    let (http_base, ws_base) = spawn_server(state1.clone()).await;
    let client = reqwest::Client::new();

    // Unauthenticated access must fail when allow_anonymous_demo == false
    let unauth = client.get(format!("{http_base}/api/docs")).send().await.unwrap();
    assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

    // Register 2 distinct real users (no overwriting user 1)
    let u1: MeResponse = client
        .post(format!("{http_base}/api/auth/register"))
        .json(&AuthCredentials {
            email: "alice@example.com".into(),
            password: "AlicePassword123!".into(),
            name: Some("Alice".into()),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tok1 = u1.token.clone().unwrap();

    let u2: MeResponse = client
        .post(format!("{http_base}/api/auth/register"))
        .json(&AuthCredentials {
            email: "bob@example.com".into(),
            password: "BobPassword123!".into(),
            name: Some("Bob".into()),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tok2 = u2.token.clone().unwrap();
    assert_ne!(u1.user.id, u2.user.id);
    assert_ne!(u1.user.id, 1);

    // Create a shared collaborative document
    let created: DocMeta = client
        .post(format!("{http_base}/api/docs"))
        .bearer_auth(&tok1)
        .json(&CreateDocRequest {
            title: "CRDT Spec".into(),
            kind: "doc".into(),
            parent_id: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let doc_id = created.id;

    // Connect Client A and Client B to `/api/sync?protocol=3`
    let (ws_a, _) = connect_async(ws_req(&format!("{ws_base}/api/sync?protocol=3"), Some(&tok1)))
        .await
        .unwrap();
    let (mut sink_a, mut stream_a) = ws_a.split();
    let (ws_b, _) = connect_async(ws_req(&format!("{ws_base}/api/sync?protocol=3"), Some(&tok2)))
        .await
        .unwrap();
    let (mut sink_b, mut stream_b) = ws_b.split();

    let mut sync_a = SyncClient::new(doc_id, SyncClientOptions::default());
    let mut sync_b = SyncClient::new(doc_id, SyncClientOptions::default());
    sync_a.open().unwrap();
    sync_b.open().unwrap();
    for f in sync_a.take_outgoing() {
        sink_a.send(Message::Binary(f.into())).await.unwrap();
    }
    for f in sync_b.take_outgoing() {
        sink_b.send(Message::Binary(f.into())).await.unwrap();
    }

    // Receive Welcome for both
    let welcome_a = match stream_a.next().await.unwrap().unwrap() {
        Message::Binary(b) => b,
        _ => panic!("expected binary welcome A"),
    };
    sync_a.receive(&welcome_a).unwrap();
    assert_eq!(sync_a.sync_mode(), Some(SyncMode::Edit));

    let welcome_b = match stream_b.next().await.unwrap().unwrap() {
        Message::Binary(b) => b,
        _ => panic!("expected binary welcome B"),
    };
    sync_b.receive(&welcome_b).unwrap();
    assert_eq!(sync_b.sync_mode(), Some(SyncMode::Edit));

    // Presence (SAware) from A -> B (and verify A gets NO echo)
    sync_a
        .set_awareness(&json!({ "name": "Alice", "cursor": { "offset": 3 } }))
        .unwrap();
    for f in sync_a.take_outgoing() {
        sink_a.send(Message::Binary(f.into())).await.unwrap();
    }
    let b_aware = match tokio::time::timeout(
        std::time::Duration::from_secs(3),
        stream_b.next(),
    )
    .await
    .unwrap()
    .unwrap()
    .unwrap()
    {
        Message::Binary(b) => decode_server_msg(&b).unwrap(),
        _ => panic!("expected binary SAware"),
    };
    match b_aware {
        ServerMessage::SAware { client_id, state } => {
            assert_eq!(client_id, sync_a.client_id);
            assert!(state.contains("Alice"));
        }
        other => panic!("expected SAware, got {other:?}"),
    }

    // Client A authors a new paragraph + text and pushes Ops
    let doc_a = sync_a.doc.as_mut().unwrap();
    let op1 = doc_a.create_block("paragraph", ROOT, usize::MAX).unwrap();
    let Op::BCreate { id: blk_id, .. } = op1 else {
        panic!("expected BCreate");
    };
    let op2 = doc_a.insert_text(blk_id, 0, "Hello from Alice").unwrap().unwrap();
    sync_a.push([op1, op2]).unwrap();
    for f in sync_a.take_outgoing() {
        sink_a.send(Message::Binary(f.into())).await.unwrap();
    }

    // Client A receives SAck (and NOT SOps echo!)
    let msg_a1 = match stream_a.next().await.unwrap().unwrap() {
        Message::Binary(b) => b,
        _ => panic!("expected binary SAck"),
    };
    let decoded_a1 = decode_server_msg(&msg_a1).unwrap();
    assert!(matches!(decoded_a1, ServerMessage::SAck { count: 2, .. }));
    sync_a.receive(&msg_a1).unwrap();
    // Send fence generated by SyncClient
    for f in sync_a.take_outgoing() {
        sink_a.send(Message::Binary(f.into())).await.unwrap();
    }
    // Receive fence SAck (count = 0)
    let msg_a_fence = match stream_a.next().await.unwrap().unwrap() {
        Message::Binary(b) => b,
        _ => panic!("expected binary fence SAck"),
    };
    assert!(matches!(
        decode_server_msg(&msg_a_fence).unwrap(),
        ServerMessage::SAck { count: 0, .. }
    ));

    // Client B receives SOps (and NOT SAck)
    let msg_b1 = match stream_b.next().await.unwrap().unwrap() {
        Message::Binary(b) => b,
        _ => panic!("expected binary SOps"),
    };
    assert!(matches!(decode_server_msg(&msg_b1).unwrap(), ServerMessage::SOps { .. }));
    sync_b.receive(&msg_b1).unwrap();

    // Client B also inserts text into the same block -> A receives it and both converge!
    let op_b = sync_b
        .doc
        .as_mut()
        .unwrap()
        .insert_text(blk_id, "Hello from Alice".chars().count(), " & Bob")
        .unwrap()
        .unwrap();
    sync_b.push([op_b]).unwrap();
    for f in sync_b.take_outgoing() {
        sink_b.send(Message::Binary(f.into())).await.unwrap();
    }
    let msg_a2 = match stream_a.next().await.unwrap().unwrap() {
        Message::Binary(b) => b,
        _ => panic!("expected SOps from Bob"),
    };
    sync_a.receive(&msg_a2).unwrap();

    let txt_a = sync_a.doc.as_mut().unwrap().text(blk_id).unwrap();
    let txt_b = sync_b.doc.as_mut().unwrap().text(blk_id).unwrap();
    assert_eq!(txt_a, "Hello from Alice & Bob");
    assert_eq!(txt_b, "Hello from Alice & Bob");

    // Materialized markdown content on REST endpoint reflects CRDT edits
    let rest_content: DocContent = client
        .get(format!("{http_base}/api/docs/{doc_id}/content"))
        .bearer_auth(&tok1)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(rest_content.markdown.contains("Hello from Alice & Bob"));

    // Late joiner (v2 with last_seq = 0) catches up full state
    let (ws_c, _) = connect_async(ws_req(&format!("{ws_base}/api/sync?protocol=2"), Some(&tok1)))
        .await
        .unwrap();
    let (mut sink_c, mut stream_c) = ws_c.split();
    let hello_c = encode_client_msg(&ClientMessage::Hello {
        doc_id,
        client_id: 0,
        last_seq: 0,
        history_epoch: None,
    })
    .unwrap();
    sink_c.send(Message::Binary(hello_c.into())).await.unwrap();
    let welcome_c = match stream_c.next().await.unwrap().unwrap() {
        Message::Binary(b) => decode_server_msg(&b).unwrap(),
        _ => panic!("expected Welcome C"),
    };
    let ServerMessage::Welcome {
        snapshot: Some(snap_c),
        head_seq,
        ..
    } = welcome_c
    else {
        panic!("expected snapshot for late joiner");
    };
    assert!(head_seq >= 3);
    let mut doc_c = Doc::decode_state(&snap_c.state).unwrap();
    assert_eq!(doc_c.text(blk_id).unwrap(), "Hello from Alice & Bob");

    // Verify Read-Only View Mode (set Bob as "view" via shares)
    client
        .put(format!("{http_base}/api/docs/{doc_id}/shares"))
        .bearer_auth(&tok1)
        .json(&json!({
            "shares": [{
                "subjectType": "user",
                "subjectId": u2.user.id,
                "subjectName": "Bob",
                "email": "bob@example.com",
                "role": "view"
            }]
        }))
        .send()
        .await
        .unwrap();
    let (ws_view, _) = connect_async(ws_req(&format!("{ws_base}/api/sync?protocol=3"), Some(&tok2)))
        .await
        .unwrap();
    let (mut sink_v, mut stream_v) = ws_view.split();
    let hello_v = encode_client_msg(&ClientMessage::Hello {
        doc_id,
        client_id: 0,
        last_seq: 0,
        history_epoch: Some(1),
    })
    .unwrap();
    sink_v.send(Message::Binary(hello_v.into())).await.unwrap();
    let welcome_v = match stream_v.next().await.unwrap().unwrap() {
        Message::Binary(b) => decode_server_msg(&b).unwrap(),
        _ => panic!("expected view Welcome"),
    };
    assert!(matches!(
        welcome_v,
        ServerMessage::Welcome {
            mode: Some(SyncMode::View),
            snapshot: Some(_),
            ..
        }
    ));
    // Sending Ops as View must return read_only error (skip initial SAware frame if queued)
    let fake_batch = encode_ops(&[]).unwrap();
    let ops_v = encode_client_msg(&ClientMessage::Ops { batch: fake_batch }).unwrap();
    sink_v.send(Message::Binary(ops_v.into())).await.unwrap();
    let err_v = loop {
        match stream_v.next().await.unwrap().unwrap() {
            Message::Binary(b) => {
                let decoded = decode_server_msg(&b).unwrap();
                if matches!(decoded, ServerMessage::SAware { .. }) {
                    continue;
                }
                break decoded;
            }
            _ => panic!("expected binary frame"),
        }
    };
    assert!(matches!(
        err_v,
        ServerMessage::Error { ref code, .. } if code == "read_only"
    ));

    // Drop state1 & restart server from same SQLite data_dir!
    drop(sink_a);
    drop(sink_b);
    drop(sink_c);
    drop(sink_v);
    drop(state1);

    let state2 = AppState::new_with_persistence(Some(data_dir.clone()), false);
    let (http_base2, ws_base2) = spawn_server(state2.clone()).await;

    // Login Alice again against restarted server (PBKDF2 persisted in SQLite!)
    let login_res: LoginResponse = client
        .post(format!("{http_base2}/api/auth/login"))
        .json(&AuthCredentials {
            email: "alice@example.com".into(),
            password: "AlicePassword123!".into(),
            name: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tok1_restarted = login_res.token.unwrap();

    // Verify next_id remained monotonic (creating a new doc produces ID > doc_id)
    let created_after_restart: DocMeta = client
        .post(format!("{http_base2}/api/docs"))
        .bearer_auth(&tok1_restarted)
        .json(&CreateDocRequest {
            title: "Post-Restart Doc".into(),
            kind: "doc".into(),
            parent_id: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(created_after_restart.id > doc_id);

    // Connect to /api/sync on restarted server & confirm CRDT ops survived restart!
    let (ws_r, _) = connect_async(ws_req(
        &format!("{ws_base2}/api/sync?protocol=3"),
        Some(&tok1_restarted),
    ))
    .await
    .unwrap();
    let (mut sink_r, mut stream_r) = ws_r.split();
    let mut sync_r = SyncClient::new(doc_id, SyncClientOptions::default());
    sync_r.open().unwrap();
    for f in sync_r.take_outgoing() {
        sink_r.send(Message::Binary(f.into())).await.unwrap();
    }
    let welcome_r = match stream_r.next().await.unwrap().unwrap() {
        Message::Binary(b) => b,
        _ => panic!("expected welcome after restart"),
    };
    sync_r.receive(&welcome_r).unwrap();
    assert_eq!(
        sync_r.doc.as_mut().unwrap().text(blk_id).unwrap(),
        "Hello from Alice & Bob"
    );

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[tokio::test]
async fn sheet_slides_and_base_realtime_ws_hubs() {
    let state = AppState::new_memory();
    let (http_base, ws_base) = spawn_server(state).await;
    let client = reqwest::Client::new();

    // 1. Sheet WS: cursor awareness (no echo) + revision/cellDelta broadcast
    let (ws_s1, _) = connect_async(format!("{ws_base}/api/sheets/20/ws")).await.unwrap();
    let (mut s1_sink, mut s1_stream) = ws_s1.split();
    let (ws_s2, _) = connect_async(format!("{ws_base}/api/sheets/20/ws")).await.unwrap();
    let (_s2_sink, mut s2_stream) = ws_s2.split();

    s1_sink
        .send(Message::Text(
            json!({ "type": "cursor", "sheetId": 1, "a1": "B2" })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();

    let s2_cur: Value = match tokio::time::timeout(
        std::time::Duration::from_secs(2),
        s2_stream.next(),
    )
    .await
    .unwrap()
    .unwrap()
    .unwrap()
    {
        Message::Text(t) => serde_json::from_str(&t).unwrap(),
        _ => panic!("expected sheet cursor text"),
    };
    assert_eq!(s2_cur["type"], "cursor");
    assert_eq!(s2_cur["a1"], "B2");
    // Ensure s1 did NOT receive its own cursor echo
    assert!(tokio::time::timeout(
        std::time::Duration::from_millis(80),
        s1_stream.next()
    )
    .await
    .is_err());

    // Patch cell via REST -> both WS clients receive revision + cellDelta!
    let _patched: SheetWorkbook = client
        .post(format!("{http_base}/api/sheets/20/cells"))
        .json(&SheetCellsPatchRequest {
            sheet_id: 1,
            cells: vec![SheetCellPatch {
                a1: "B2".into(),
                raw: "350".into(),
            }],
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let s2_rev: Value = match s2_stream.next().await.unwrap().unwrap() {
        Message::Text(t) => serde_json::from_str(&t).unwrap(),
        _ => panic!("expected sheet revision"),
    };
    assert_eq!(s2_rev["type"], "revision");
    assert_eq!(s2_rev["cellDelta"][0]["a1"], "B2");
    assert_eq!(s2_rev["cellDelta"][0]["raw"], "350");

    // 2. Slides WS: presenter_sync laser pointer + live revision on slide page add
    let (ws_sl1, _) = connect_async(format!("{ws_base}/api/slides/40/ws")).await.unwrap();
    let (mut sl1_sink, _sl1_stream) = ws_sl1.split();
    let (ws_sl2, _) = connect_async(format!("{ws_base}/api/slides/40/ws")).await.unwrap();
    let (_sl2_sink, mut sl2_stream) = ws_sl2.split();

    sl1_sink
        .send(Message::Text(
            json!({
                "type": "presenter_sync",
                "active": true,
                "pageId": 1,
                "animStep": 2,
                "laserX": 0.42,
                "laserY": 0.77
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();

    let sl2_pres: Value = match sl2_stream.next().await.unwrap().unwrap() {
        Message::Text(t) => serde_json::from_str(&t).unwrap(),
        _ => panic!("expected presenter_sync"),
    };
    assert_eq!(sl2_pres["type"], "presenter_sync");
    assert_eq!(sl2_pres["active"], true);
    assert_eq!(sl2_pres["animStep"], 2);
    assert!((sl2_pres["laserX"].as_f64().unwrap() - 0.42).abs() < 1e-6);
    assert!((sl2_pres["laserY"].as_f64().unwrap() - 0.77).abs() < 1e-6);

    client
        .post(format!("{http_base}/api/slides/40/pages"))
        .json(&json!({ "title": "New Slide", "subtitle": "Sub", "bullets": ["A"] }))
        .send()
        .await
        .unwrap();
    let sl2_rev: Value = match sl2_stream.next().await.unwrap().unwrap() {
        Message::Text(t) => serde_json::from_str(&t).unwrap(),
        _ => panic!("expected slides revision"),
    };
    assert_eq!(sl2_rev["type"], "revision");

    // 3. Base WS: hello + live invalidation events on record mutation
    let (ws_b, _) = connect_async(format!("{ws_base}/api/bases/30/sync")).await.unwrap();
    let (_b_sink, mut b_stream) = ws_b.split();
    let b_hello: Value = match b_stream.next().await.unwrap().unwrap() {
        Message::Text(t) => serde_json::from_str(&t).unwrap(),
        _ => panic!("expected base hello"),
    };
    assert_eq!(b_hello["t"], "hello");

    client
        .post(format!("{http_base}/api/bases/30/records"))
        .json(&CreateBaseRecordRequest {
            title: "Realtime Base Task".into(),
            owner: "Kay".into(),
            status: BaseStatus::Todo,
            priority: "P0".into(),
            progress: 0,
            due_date: "2026-12-20".into(),
            module_tag: "Sync".into(),
        })
        .send()
        .await
        .unwrap();

    let b_ev: Value = match b_stream.next().await.unwrap().unwrap() {
        Message::Text(t) => serde_json::from_str(&t).unwrap(),
        _ => panic!("expected base events"),
    };
    assert_eq!(b_ev["t"], "events");
    assert_eq!(b_ev["events"][0]["body"]["kind"], "reload");
}

#[tokio::test]
async fn auth_mfa_pat_shares_versions_attachments_export_dlp_and_backup_restore() {
    let data_dir = temp_dir_path("full-features");
    let state = AppState::new_with_persistence(Some(data_dir.clone()), false);
    let (http_base, _ws_base) = spawn_server(state.clone()).await;
    let client = reqwest::Client::new();

    // 1. Register + Wrong password rejection + Security headers check
    let reg_resp = client
        .post(format!("{http_base}/api/auth/register"))
        .json(&AuthCredentials {
            email: "sec@example.com".into(),
            password: "StrongPassword!99".into(),
            name: Some("SecAdmin".into()),
        })
        .send()
        .await
        .unwrap();
    assert_eq!(reg_resp.status(), reqwest::StatusCode::CREATED);
    assert_eq!(
        reg_resp.headers().get("x-content-type-options").unwrap(),
        "nosniff"
    );
    assert_eq!(reg_resp.headers().get("x-frame-options").unwrap(), "DENY");
    assert!(reg_resp.headers().get("x-request-id").is_some());
    let reg: MeResponse = reg_resp.json().await.unwrap();
    let tok = reg.token.unwrap();

    let bad_login = client
        .post(format!("{http_base}/api/auth/login"))
        .json(&AuthCredentials {
            email: "sec@example.com".into(),
            password: "WrongPassword!".into(),
            name: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(bad_login.status(), reqwest::StatusCode::UNAUTHORIZED);

    // 2. PAT creation + read-only scope check
    let pat_ro: PatTokenInfo = client
        .post(format!("{http_base}/api/me/tokens"))
        .bearer_auth(&tok)
        .json(&json!({ "name": "ci-readonly", "scopes": ["read"] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ro_token = pat_ro.token.unwrap();
    assert!(ro_token.starts_with("ol_pat_"));
    let ro_get = client
        .get(format!("{http_base}/api/docs"))
        .bearer_auth(&ro_token)
        .send()
        .await
        .unwrap();
    assert_eq!(ro_get.status(), reqwest::StatusCode::OK);
    let ro_post = client
        .post(format!("{http_base}/api/docs"))
        .bearer_auth(&ro_token)
        .json(&CreateDocRequest {
            title: "Blocked".into(),
            kind: "doc".into(),
            parent_id: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(ro_post.status(), reqwest::StatusCode::FORBIDDEN);

    // 3. TOTP MFA setup + enable + challenge login
    let mfa_setup: MfaSetupInfo = client
        .post(format!("{http_base}/api/me/mfa/setup"))
        .bearer_auth(&tok)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mfa_setup.recovery_codes.len(), 8);
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let code = totp_code_at(&mfa_setup.secret, now_secs).unwrap();
    let mfa_en = client
        .post(format!("{http_base}/api/me/mfa/enable"))
        .bearer_auth(&tok)
        .json(&json!({ "code": code }))
        .send()
        .await
        .unwrap();
    assert_eq!(mfa_en.status(), reqwest::StatusCode::OK);

    let mfa_login: LoginResponse = client
        .post(format!("{http_base}/api/auth/login"))
        .json(&AuthCredentials {
            email: "sec@example.com".into(),
            password: "StrongPassword!99".into(),
            name: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(mfa_login.mfa_required);
    let chal = mfa_login.mfa_challenge_token.unwrap();
    let verified_login: LoginResponse = client
        .post(format!("{http_base}/api/auth/mfa/verify"))
        .json(&json!({ "mfaChallengeToken": chal, "code": mfa_setup.recovery_codes[0] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!verified_login.mfa_required);
    assert!(verified_login.token.is_some());

    // 4. Create doc, save versions, edit, restore version (verify historyEpoch bumps!)
    let doc: DocMeta = client
        .post(format!("{http_base}/api/docs"))
        .bearer_auth(&tok)
        .json(&CreateDocRequest {
            title: "Versioned Doc".into(),
            kind: "doc".into(),
            parent_id: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    client
        .put(format!("{http_base}/api/docs/{}/content", doc.id))
        .bearer_auth(&tok)
        .json(&json!({ "markdown": "# V1 Heading\n\nOriginal content." }))
        .send()
        .await
        .unwrap();
    let v1: DocVersionSummary = client
        .post(format!("{http_base}/api/docs/{}/named-version", doc.id))
        .bearer_auth(&tok)
        .json(&json!({ "title": "Release v1", "label": "v1.0" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    client
        .put(format!("{http_base}/api/docs/{}/content", doc.id))
        .bearer_auth(&tok)
        .json(&json!({ "markdown": "# Mutated V2" }))
        .send()
        .await
        .unwrap();
    let restore_resp = client
        .post(format!("{http_base}/api/docs/{}/versions/{}/restore", doc.id, v1.seq))
        .bearer_auth(&tok)
        .send()
        .await
        .unwrap();
    assert!(restore_resp.headers().get("x-history-epoch").is_some());
    let restored: DocContent = restore_resp.json().await.unwrap();
    assert!(restored.markdown.contains("Original content."));

    // 5. Public share link + password verification
    let link_info: ShareLinkInfo = client
        .put(format!("{http_base}/api/docs/{}/link", doc.id))
        .bearer_auth(&tok)
        .json(&ShareLinkInfo {
            enabled: true,
            token: "".into(),
            access: "public".into(),
            role: "view".into(),
            has_password: false,
            expires_at: None,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    client
        .put(format!("{http_base}/api/docs/{}/link-password", doc.id))
        .bearer_auth(&tok)
        .json(&json!({ "password": "ShareSecret42" }))
        .send()
        .await
        .unwrap();
    let locked = client
        .get(format!("{http_base}/api/public/{}", link_info.token))
        .send()
        .await
        .unwrap();
    assert_eq!(locked.status(), reqwest::StatusCode::FORBIDDEN);
    let unlocked = client
        .post(format!("{http_base}/api/public/{}/verify-password", link_info.token))
        .json(&json!({ "password": "ShareSecret42" }))
        .send()
        .await
        .unwrap();
    assert_eq!(unlocked.status(), reqwest::StatusCode::OK);
    let share_cookie = unlocked
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let pub_doc: Value = client
        .get(format!("{http_base}/api/public/{}", link_info.token))
        .header("cookie", share_cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(pub_doc["content"]["markdown"]
        .as_str()
        .unwrap()
        .contains("Original content."));

    // 6. Attachment upload (.docx) + full-text extraction + /api/search
    let docx_bytes = build_docx(&parse_markdown("# Architecture\n\nQuantumSearchToken99")).unwrap();
    let boundary = "----TestBoundary";
    let mut mp_body = Vec::new();
    mp_body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"arch.docx\"\r\nContent-Type: application/vnd.openxmlformats-officedocument.wordprocessingml.document\r\n\r\n"
        )
        .as_bytes(),
    );
    mp_body.extend_from_slice(&docx_bytes);
    mp_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let att: AttachmentMeta = client
        .post(format!("{http_base}/api/docs/{}/files", doc.id))
        .bearer_auth(&tok)
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(mp_body)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(att
        .extracted_text
        .as_deref()
        .unwrap_or("")
        .contains("QuantumSearchToken99"));

    let search_res: Value = client
        .get(format!("{http_base}/api/search?q=QuantumSearchToken99"))
        .bearer_auth(&tok)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!search_res["docs"].as_array().unwrap().is_empty());
    assert!(!search_res["attachments"].as_array().unwrap().is_empty());

    // 7. Export DOCX, XLSX, CSV
    let exp_docx = client
        .get(format!("{http_base}/api/docs/{}/export?format=docx", doc.id))
        .bearer_auth(&tok)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let parsed_docx = parse_docx(&exp_docx).unwrap();
    assert!(!parsed_docx.blocks.is_empty());

    let exp_xlsx = client
        .get(format!("{http_base}/api/sheets/20/export?format=xlsx"))
        .bearer_auth(&tok)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let parsed_xlsx = read_xlsx(&exp_xlsx).unwrap();
    assert!(!parsed_xlsx.workbook.sheets.is_empty());

    let exp_base_csv = client
        .get(format!("{http_base}/api/bases/30/export"))
        .bearer_auth(&tok)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(exp_base_csv.contains("title"));

    // 8. DLP check + Audit logs + Prometheus metrics
    let dlp: DlpCheckResult = client
        .post(format!("{http_base}/api/dlp/check"))
        .bearer_auth(&tok)
        .json(&json!({ "text": "leak AKIAIOSFODNN7EXAMPLE", "docId": doc.id }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(dlp.blocked);

    let audit_csv = client
        .get(format!("{http_base}/api/audit-logs/export"))
        .bearer_auth(&tok)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(audit_csv.contains("dlp.blocked"));

    let metrics_txt = client
        .get(format!("{http_base}/metrics"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(metrics_txt.contains("openlark_http_requests_total"));

    // 9. .tar.gz Backup Export + Tamper Verification + Restore into fresh DB
    let backup_path = data_dir.join("backup.tar.gz");
    let manifest: BackupManifest = export_backup(&state, &backup_path).unwrap();
    assert_eq!(manifest.version, 1);
    assert!(manifest.blob_count >= 1);

    let restore_dir = temp_dir_path("restored");
    let restored_state = AppState::new_with_persistence(Some(restore_dir.clone()), false);
    let restored_manifest = restore_backup(&restored_state, &backup_path).unwrap();
    assert_eq!(restored_manifest.tables.len(), manifest.tables.len());

    // Verify restored state contains the registered user, doc, and attachment blob!
    let guard = restored_state.inner.read().await;
    assert!(guard.snapshot.docs.iter().any(|d| d.id == doc.id));
    drop(guard);
    assert!(restored_state.db.user_by_email("sec@example.com").unwrap().is_some());
    let restored_att = restored_state.db.get_attachment(att.id).unwrap().unwrap();
    let restored_blob = restored_state
        .db
        .get_blob(&restored_att.blob_key)
        .unwrap()
        .unwrap();
    assert_eq!(restored_blob, docx_bytes);

    let _ = std::fs::remove_dir_all(&data_dir);
    let _ = std::fs::remove_dir_all(&restore_dir);
}

#[tokio::test]
async fn backup_restore_rejects_corrupted_checksum() {
    let dir = temp_dir_path("tamper-backup");
    let state = AppState::new_with_persistence(Some(dir.clone()), true);
    let backup_path = dir.join("good.tar.gz");
    let _ = export_backup(&state, &backup_path).unwrap();

    // Rewrite tar.gz with tampered table entry bytes
    let f = std::fs::File::open(&backup_path).unwrap();
    let gz = flate2::read::GzDecoder::new(f);
    let mut tar = tar::Archive::new(gz);
    let mut entries = Vec::new();
    for item in tar.entries().unwrap() {
        let mut e = item.unwrap();
        let p = e.path().unwrap().to_string_lossy().into_owned();
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut e, &mut buf).unwrap();
        if p == "tables/kv_meta.jsonl" {
            buf.extend_from_slice(b"tampered\n");
        }
        entries.push((p, buf));
    }

    let bad_path = dir.join("tampered.tar.gz");
    {
        let out = std::fs::File::create(&bad_path).unwrap();
        let enc = flate2::write::GzEncoder::new(out, flate2::Compression::default());
        let mut builder = tar::Builder::new(enc);
        for (p, b) in entries {
            let mut h = tar::Header::new_gnu();
            h.set_size(b.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            builder.append_data(&mut h, p, b.as_slice()).unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap();
    }

    let err = restore_backup(&state, &bad_path).unwrap_err();
    assert!(err.contains("checksum mismatch"), "unexpected error: {err}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn dummy_ws_cookie_auth_works() {
    let state = AppState::new_with_persistence(None, false);
    let (http_base, ws_base) = spawn_server(state).await;
    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{http_base}/api/auth/register"))
        .json(&AuthCredentials {
            email: "cookie@example.com".into(),
            password: "CookiePass123!".into(),
            name: Some("CookieUser".into()),
        })
        .send()
        .await
        .unwrap();
    let cookie_hdr = resp
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    let (ws, _) = connect_async(ws_req_cookie(
        &format!("{ws_base}/api/sync?protocol=3"),
        &cookie_hdr,
    ))
    .await
    .unwrap();
    let (mut sink, mut stream) = ws.split();
    let hello = encode_client_msg(&ClientMessage::Hello {
        doc_id: 10,
        client_id: 0,
        last_seq: 0,
        history_epoch: None,
    })
    .unwrap();
    sink.send(Message::Binary(hello.into())).await.unwrap();
    let welcome = match stream.next().await.unwrap().unwrap() {
        Message::Binary(b) => decode_server_msg(&b).unwrap(),
        _ => panic!("expected Welcome"),
    };
    assert!(matches!(welcome, ServerMessage::Welcome { .. }));
}
