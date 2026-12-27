//! Opt-in test for a disposable local MySQL schema. No external object store.
use super::*;
use axum::body::to_bytes;
use opendal::services::Memory;
use openlark_core::delivery::candidates;

async fn api(store: &Arc<Storage>, headers: &HeaderMap, request: Value) -> Result<Value> {
    let body = Bytes::from(json!({"action":"delivery","request":request}).to_string());
    Ok(
        workspace::command(State(store.clone()), headers.clone(), body)
            .await?
            .0,
    )
}
async fn public(store: &Arc<Storage>, key: &str, op: Value) -> Result<Bytes> {
    let body = Bytes::from(json!({"delivery":{"token":key,"operation":op}}).to_string());
    let response = links::access(State(store.clone()), body).await?;
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    Ok(to_bytes(response.into_body(), 512 * 1024).await.unwrap())
}
#[tokio::test]
#[ignore = "requires an isolated MySQL 8 instance on the loopback interface"]
async fn frozen_editions_and_review_permissions() {
    let cfg = Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        mysql_host: "127.0.0.1".into(),
        mysql_db: "openlark_delivery_test".into(),
        mysql_user: "delivery_test".into(),
        mysql_port: env::var("OPENLARK_TEST_MYSQL_PORT")
            .expect("test port")
            .parse()
            .unwrap(),
        mysql_password: env::var("OPENLARK_TEST_MYSQL_PASSWORD").expect("disposable test password"),
        mysql_ca: None,
        allow_non_tls_mysql: true,
        oss_endpoint: String::new(),
        oss_bucket: String::new(),
        oss_id: String::new(),
        oss_secret: String::new(),
        vault_key: String::new(),
        ticket_key: String::new(),
    };
    let db = db::Db::new(&cfg).unwrap();
    db.initialize().await.unwrap();
    db.initialize().await.unwrap();
    db.ready().await.unwrap();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let service = Arc::new(Storage {
        db,
        vault: vault::Vault::new(&rand::random::<Space>()).unwrap(),
        ticket_key: rand::random(),
        transfers: tokio::sync::Semaphore::new(4),
        oss: Operator::new(Memory::default()).unwrap(),
    });
    let space = rand::random::<Space>();
    let mut auth = HeaderMap::new();
    auth.insert(
        "x-openlark-ticket",
        ticket(&service.ticket_key, &space).parse().unwrap(),
    );
    let mut stranger = HeaderMap::new();
    stranger.insert(
        "x-openlark-ticket",
        ticket(&service.ticket_key, &rand::random())
            .parse()
            .unwrap(),
    );
    let mut ws = openlark_core::hosted::workspace(None, "Synthetic".into(), "2026".into());
    let a = openlark_core::project::add_note(&mut ws, None, "Public", "Original\nInternal");
    let b = openlark_core::project::add_note(&mut ws, None, "Memo", "Notes");
    let _ = workspace::save(&service, space, 0, ws.clone(), None)
        .await
        .unwrap();
    let before = service.db.usage(space).await.unwrap();
    let mut headers = auth.clone();
    headers.insert("x-openlark-name", "example.txt".parse().unwrap());
    let _ = files::upload(
        State(service.clone()),
        headers,
        Bytes::from_static(b"sample"),
    )
    .await
    .unwrap();
    let files = api(&service, &auth, json!({"op":"files"})).await.unwrap()["files"].clone();
    let legacy = links::create(&service, space, a, 1, false, 1, String::new())
        .await
        .unwrap()
        .0;
    let mut doc = candidates(&ws, a).unwrap();
    doc.fields.truncate(1);
    let content = json!({"title":"Edition 1","note":"v1","files":files,"materials":[doc,candidates(&ws,b).unwrap()]});
    let mut create = json!({"op":"publish","expected":0,"client":"Example","days":7,"downloads":true,"history":false,"content":content});
    assert!(matches!(
        api(&service, &HeaderMap::new(), create.clone()).await,
        Err(Error::Unauthorized)
    ));
    assert!(api(&service, &stranger, create.clone()).await.is_err());
    let created = api(&service, &auth, create.clone()).await.unwrap();
    let id = created["entry"]["id"].as_str().unwrap();
    let key = created["token"].as_str().unwrap();
    assert!(service.db.usage(space).await.unwrap() > before + 6);
    let quota = service.db.usage(space).await.unwrap();
    service.db.initialize().await.unwrap();
    service.db.ready().await.unwrap();
    assert_eq!(quota, service.db.usage(space).await.unwrap());
    assert_eq!(
        workspace::load(&service, space).await.unwrap(),
        (1, Some(ws.clone()))
    );
    assert_eq!(
        api(&service, &auth, json!({"op":"files"})).await.unwrap()["files"],
        files
    );
    let status = links::status(&service, space, a, legacy["token"].as_str())
        .await
        .unwrap()
        .0;
    assert_eq!(status["matches"], true);
    assert_eq!(
        api(&service, &auth, json!({"op":"list"})).await.unwrap()["entries"][0]["id"],
        id
    );
    let view = json!({"op":"view"});
    let page = public(&service, key, view.clone()).await.unwrap();
    let published = std::str::from_utf8(&page).unwrap();
    assert!(published.contains("Original") && published.contains("Memo"));
    for forbidden in [
        "Internal",
        "Synthetic",
        "Example",
        id,
        key,
        files[0]["id"].as_str().unwrap(),
    ] {
        assert!(!published.contains(forbidden));
    }
    ws.doc_contents
        .iter_mut()
        .find(|d| d.doc_id == a)
        .unwrap()
        .markdown = "Draft".into();
    let _ = workspace::save(&service, space, 1, ws.clone(), None)
        .await
        .unwrap();
    assert_eq!(public(&service, key, view.clone()).await.unwrap(), page);
    let download = json!({"op":"file","index":0,"version":1});
    assert_eq!(
        public(&service, key, download.clone())
            .await
            .unwrap()
            .as_ref(),
        b"sample"
    );
    let review = json!({"op":"review","version":1,"anchor":{"page":0,"field":0},"decision":"return","text":"Please update"});
    let receipt: Value =
        serde_json::from_slice(&public(&service, key, review.clone()).await.unwrap()).unwrap();
    let private = api(&service, &auth, json!({"op":"inspect","id":id}))
        .await
        .unwrap();
    assert_eq!(private["entry"]["pending"], 1);
    assert_eq!(private["record"]["feedback"][0]["text"], "Please update");
    assert!(api(&service, &stranger, json!({"op":"revoke","id":id}))
        .await
        .is_err());
    let list = api(&service, &stranger, json!({"op":"list"}))
        .await
        .unwrap();
    assert_eq!(list["entries"], json!([]));
    let resolved = api(
        &service,
        &auth,
        json!({"op":"resolve","id":id,"event":receipt["receipt"]}),
    )
    .await
    .unwrap();
    assert_eq!(resolved["entry"]["pending"], 0);
    create["id"] = json!(id);
    create["expected"] = json!(1);
    create["history"] = json!(true);
    assert!(matches!(
        api(&service, &auth, create.clone()).await,
        Err(Error::Conflict)
    ));
    create["content"]["materials"][0] = json!(candidates(&ws, a).unwrap());
    let updated = api(&service, &auth, create.clone()).await.unwrap();
    assert_eq!(updated["token"], key);
    assert!(matches!(
        api(&service, &auth, create.clone()).await,
        Err(Error::Conflict)
    ));
    let older = json!({"op":"view","version":1});
    assert!(public(&service, key, older.clone()).await.is_ok());
    assert!(public(&service, key, download.clone()).await.is_ok());
    let revoked = api(&service, &auth, json!({"op":"revoke","id":id}))
        .await
        .unwrap();
    assert!(revoked["token"].is_null());
    for action in [view, older, review, download] {
        assert!(matches!(
            public(&service, key, action).await,
            Err(Error::Missing)
        ));
    }
    let cleared = api(&service, &auth, json!({"op":"clear","id":id}))
        .await
        .unwrap();
    assert_eq!(
        cleared["record"]["editions"][0]["content"]["materials"],
        json!([])
    );
}
