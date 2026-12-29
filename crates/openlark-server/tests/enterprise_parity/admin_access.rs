use super::{grant_admin, owner_session, register_user, spawn_server};
use openlark_core::model::OrgMember;
use openlark_server::{db::Db, security::sha256_hex, AppState};
use reqwest::{Client, Method, StatusCode};
use serde_json::{json, Value};
use tokio::{io::AsyncWriteExt, net::TcpListener};

const ADMIN_ENDPOINTS: &[(&str, &str)] = &[
    ("GET", "/api/admin/iam/oidc"),
    ("PUT", "/api/admin/iam/oidc"),
    ("GET", "/api/admin/iam/saml"),
    ("PUT", "/api/admin/iam/saml"),
    ("GET", "/api/admin/iam/scim"),
    ("PUT", "/api/admin/iam/scim"),
    ("GET", "/api/admin/directory/config"),
    ("PUT", "/api/admin/directory/config"),
    ("POST", "/api/admin/directory/sync"),
    ("GET", "/api/admin/directory/runs"),
    ("GET", "/api/admin/smtp/config"),
    ("PUT", "/api/admin/smtp/config"),
    ("GET", "/api/admin/smtp/outbox"),
    ("GET", "/api/admin/cluster/status"),
    ("GET", "/api/admin/jobs/status"),
    ("POST", "/api/admin/jobs/run/auto_snapshots"),
    ("GET", "/api/admin/retention/config"),
    ("PUT", "/api/admin/retention/config"),
    ("GET", "/api/admin/automations/logs"),
    ("GET", "/api/admin/collab/gc-stats"),
    ("POST", "/api/backup/export"),
    ("POST", "/api/backup/restore"),
];

#[tokio::test]
async fn instance_permissions_precede_parsing_and_ignore_workspace_ownership() {
    let state = AppState::new_with_persistence(None, false);
    let (base, _) = spawn_server(state.clone()).await;
    let client = Client::new();
    let account = register_user(
        &client,
        &base,
        "person@example.test",
        "Member-123!",
        "Admin",
    )
    .await;
    assert!(account
        .workspaces
        .iter()
        .any(|ws| ws.owner_id == account.user.id));
    let token = account.token.unwrap();
    for &(method, path) in ADMIN_ENDPOINTS {
        // Deliberately omit JSON so an unauthorized caller cannot reach
        // deserialization, let alone the handler or any of its side effects.
        let request = || {
            client.request(
                Method::from_bytes(method.as_bytes()).unwrap(),
                format!("{base}{path}"),
            )
        };
        let guest = request().send().await.unwrap();
        assert_eq!(
            guest.status(),
            StatusCode::UNAUTHORIZED,
            "guest {method} {path}"
        );
        let member = request().bearer_auth(&token).send().await.unwrap();
        assert_eq!(
            member.status(),
            StatusCode::FORBIDDEN,
            "member {method} {path}"
        );
    }
    let url = format!("{base}/api/admin/smtp/outbox");
    let cookie = format!("openlark_session={token}");
    assert_eq!(
        client
            .head(&url)
            .header("cookie", &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        client
            .get(format!("{base}/api/me"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    grant_admin(&state, account.user.id);
    assert_eq!(
        client
            .get(&url)
            .header("cookie", &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let pat: Value = client
        .post(format!("{base}/api/me/tokens"))
        .bearer_auth(&token)
        .json(&json!({"name": "test", "scopes": ["admin"]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let pat = pat["token"].as_str().unwrap();
    assert_eq!(
        client
            .get(&url)
            .bearer_auth(pat)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE users SET role='member' WHERE id=?1",
                [account.user.id as i64],
            )
            .map_err(|e| e.to_string())
        })
        .unwrap();
    for credential in [token.as_str(), pat] {
        assert_eq!(
            client
                .get(&url)
                .bearer_auth(credential)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
}

#[tokio::test]
async fn admin_endpoints_reject_demo_fallback_stale_sessions_and_limited_pats() {
    let state = AppState::new_memory();
    let owner = owner_session(&state).await;
    let (base, _) = spawn_server(state.clone()).await;
    let client = Client::new();
    let target = format!("{base}/api/admin/jobs/status");
    assert_eq!(
        client.get(&target).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let mint = |scope: &str| {
        client
            .post(format!("{base}/api/me/tokens"))
            .json(&json!({"name":"test", "scopes":[scope]}))
    };
    assert_eq!(
        mint("admin").send().await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    for (scope, status) in [
        ("read", StatusCode::FORBIDDEN),
        ("write", StatusCode::FORBIDDEN),
        ("admin", StatusCode::OK),
    ] {
        let pat: Value = mint(scope)
            .bearer_auth(&owner)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        let token = pat["token"].as_str().unwrap();
        assert_eq!(
            client
                .get(&target)
                .bearer_auth(token)
                .send()
                .await
                .unwrap()
                .status(),
            status
        );
        if scope != "admin" {
            assert_eq!(
                mint("admin")
                    .bearer_auth(token)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                StatusCode::FORBIDDEN
            );
        }
    }
    state
        .db
        .delete_session(&sha256_hex(owner.as_bytes()))
        .unwrap();
    assert_eq!(
        client
            .get(&target)
            .bearer_auth(&owner)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[test]
fn directory_roles_are_not_instance_roles() {
    let db = Db::open_memory().unwrap();
    let mut workspace = db.load_snapshot().unwrap();
    let email = "team-admin@example.test";
    workspace.org_members.push(OrgMember {
        id: db.alloc_id().unwrap(),
        email: email.into(),
        name: "Team".into(),
        title: String::new(),
        department: String::new(),
        role: "admin".into(),
        mfa_enabled: false,
    });
    db.persist_full_snapshot_internal(&workspace, Some("!"))
        .unwrap();
    assert_eq!(db.user_by_email(email).unwrap().unwrap().role, "member");
}

fn seed_legacy_mail(db: &Db) {
    db.with_conn(|conn| {
        conn.execute_batch(
            "INSERT INTO smtp_outbox (to_email, subject, body, transport, status, error, created_at)
             VALUES ('mail@example.test', 'Reset your OpenLark password', 'legacy private content',
                     'smtp', 'failed', 'legacy diagnostic', 'old');
             INSERT INTO password_reset_tokens
             VALUES ('legacy-hash', 1, 'mail@example.test', 4000000000, 0, 'old');",
        )
        .map_err(|e| e.to_string())
    })
    .unwrap();
}

fn assert_legacy_mail_removed(db: &Db) {
    let safe = db
        .with_conn(|conn| {
            conn.query_row(
                "SELECT body = '' AND error IS NULL AND used = 1
             FROM smtp_outbox JOIN password_reset_tokens ON to_email = email
             WHERE token_hash = 'legacy-hash'",
                [],
                |r| r.get::<_, bool>(0),
            )
            .map_err(|e| e.to_string())
        })
        .unwrap();
    assert!(safe);
}

#[test]
fn opening_or_restoring_legacy_database_retires_old_links_but_restart_preserves_new_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Db::open_path(tmp.path()).unwrap();
    seed_legacy_mail(&db);
    let archive = tmp.path().join("old.tar.gz");
    db.export_backup_to_path(&archive).unwrap();
    drop(db);
    let db = Db::open_path(tmp.path()).unwrap();
    assert_legacy_mail_removed(&db);
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO password_reset_tokens
             VALUES ('new-hash', 1, 'mail@example.test', 4000000000, 0, 'new')",
            [],
        )
        .map_err(|e| e.to_string())
    })
    .unwrap();
    drop(db);
    let db = Db::open_path(tmp.path()).unwrap();
    assert!(db
        .with_conn(|conn| conn
            .query_row(
                "SELECT used = 0 FROM password_reset_tokens WHERE token_hash='new-hash'",
                [],
                |r| r.get::<_, bool>(0)
            )
            .map_err(|e| e.to_string()))
        .unwrap());

    let restored = Db::open_memory().unwrap();
    restored.restore_backup_from_path(&archive).unwrap();
    assert_legacy_mail_removed(&restored);
}

#[tokio::test]
async fn outbox_hides_legacy_bodies_and_errors_even_before_scrubbing() {
    let state = AppState::new_with_persistence(None, false);
    let owner = owner_session(&state).await;
    seed_legacy_mail(&state.db);
    let (base, _) = spawn_server(state).await;
    let json: Value = Client::new()
        .get(format!("{base}/api/admin/smtp/outbox"))
        .bearer_auth(owner)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let row = &json["outbox"][0];
    assert_eq!(row["status"], "failed");
    assert!(row.get("body").is_none() && row.get("error").is_none());
    assert!(!json.to_string().contains("legacy"));
}

#[tokio::test]
async fn unavailable_delivery_does_not_leave_a_usable_reset_or_a_message_body() {
    let state = AppState::new_with_persistence(None, false);
    let (base, _) = spawn_server(state.clone()).await;
    let client = Client::new();
    let email = "testdelivery@example.test";
    register_user(&client, &base, email, "LocalPass123!", "Delivery").await;
    let url = format!("{base}/api/auth/password/forgot");
    let unknown: Value = client
        .post(&url)
        .json(&json!({"email":"unknown@example.test"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let relay = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = relay.local_addr().unwrap().port();
    let connection = tokio::spawn(async move {
        let (mut stream, _) = relay.accept().await.unwrap();
        stream
            .write_all(b"550 private diagnostic\r\n")
            .await
            .unwrap();
    });
    for (config, status) in [
        (json!({"enabled":false}), "disabled"),
        (json!({"enabled":true,"webhookUrl":"invalid-url"}), "failed"),
        (
            json!({"enabled":true,"host":"127.0.0.1","port":port}),
            "failed",
        ),
    ] {
        state
            .db
            .set_iam_config("smtp", &config.to_string())
            .unwrap();
        let resp: Value = client
            .post(&url)
            .json(&json!({"email":email}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(resp, unknown);
        let row = state
            .db
            .with_conn(|conn| {
                conn.query_row(
                    "SELECT status, body = '' AND error IS NULL,
                        (SELECT count(*) FROM password_reset_tokens WHERE used = 0)
                 FROM smtp_outbox ORDER BY id DESC LIMIT 1",
                    [],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, bool>(1)?,
                            r.get::<_, i64>(2)?,
                        ))
                    },
                )
                .map_err(|e| e.to_string())
            })
            .unwrap();
        assert_eq!(row, (status.into(), true, 0));
    }
    tokio::time::timeout(std::time::Duration::from_secs(3), connection)
        .await
        .unwrap()
        .unwrap();
}
