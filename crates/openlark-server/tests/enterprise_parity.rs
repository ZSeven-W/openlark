#[path = "enterprise_parity/admin_access.rs"]
mod admin_access;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path as AxumPath, State as AxumState};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use base64::engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL};
use base64::Engine;
use chrono::{TimeZone, Utc};
use futures_util::{SinkExt, StreamExt};
use openlark_collab::{
    decode_server_msg, encode_client_msg, ClientMessage, Op, ServerMessage, SyncClient,
    SyncClientOptions, ROOT,
};
use openlark_core::model::*;
use openlark_server::iam::sign_hs256_jwt;
use openlark_server::storage::{
    redact_pg_url, sign_s3_v4, BlobStore, ClusterBus, PostgresNotifyBus, S3BlobStore, S3Config,
};
use openlark_server::{build_router, AppState};
use rusqlite::params;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::AUTHORIZATION;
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

async fn register_user(client: &reqwest::Client, base: &str, email: &str, pw: &str, name: &str) -> MeResponse {
    client
        .post(format!("{base}/api/auth/register"))
        .json(&AuthCredentials {
            email: email.into(),
            password: pw.into(),
            name: Some(name.into()),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn owner_session(state: &AppState) -> String {
    let mut store = state.inner.write().await;
    let uid = store.snapshot.user.id;
    assert_eq!(state.db.user_by_id(uid).unwrap().unwrap().role, "owner");
    store.create_session(uid)
}

fn grant_admin(state: &AppState, uid: u64) {
    let changed = state.db.with_conn(|conn| {
        conn.execute("UPDATE users SET role = 'admin' WHERE id = ?1", [uid as i64])
            .map_err(|e| e.to_string())
    }).unwrap();
    assert_eq!(changed, 1);
}

fn ws_req(url: &str, bearer: &str) -> tokio_tungstenite::tungstenite::http::Request<()> {
    let mut req = url.into_client_request().unwrap();
    req.headers_mut().insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {bearer}")).unwrap(),
    );
    req
}

/// Builds a minimal valid PNG containing an IHDR chunk, a `tEXt` chunk, and IEND.
fn build_png_with_text_chunk(key: &str, value: &str) -> Vec<u8> {
    fn append_chunk(buf: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
        buf.extend_from_slice(&(data.len() as u32).to_be_bytes());
        buf.extend_from_slice(tag);
        buf.extend_from_slice(data);
        buf.extend_from_slice(&0u32.to_be_bytes()); // CRC placeholder (not validated by metadata scanner)
    }
    let mut png = Vec::new();
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&320u32.to_be_bytes()); // width
    ihdr.extend_from_slice(&120u32.to_be_bytes()); // height
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    append_chunk(&mut png, b"IHDR", &ihdr);
    let mut text = Vec::new();
    text.extend_from_slice(key.as_bytes());
    text.push(0);
    text.extend_from_slice(value.as_bytes());
    append_chunk(&mut png, b"tEXt", &text);
    append_chunk(&mut png, b"IEND", &[]);
    png
}

// ===========================================================================
// 1. OIDC & SAML 2.0 SP End-to-End Tests
// ===========================================================================

#[tokio::test]
async fn enterprise_oidc_and_saml_sp_flows() {
    let state = AppState::new_with_persistence(None, false);
    let (base, _) = spawn_server(state.clone()).await;
    let client = reqwest::Client::builder().cookie_store(true).build().unwrap();

    let admin = register_user(&client, &base, "admin@corp.test", "AdminPass123!", "Admin").await;
    grant_admin(&state, admin.user.id);
    let admin_tok = admin.token.clone().unwrap();

    // --- OIDC Config ---
    let put_oidc: Value = client
        .put(format!("{base}/api/admin/iam/oidc"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "enabled": true,
            "providerName": "Okta Corp",
            "issuer": "https://idp.corp.test",
            "authorizationEndpoint": "https://idp.corp.test/oauth2/authorize",
            "tokenEndpoint": "https://idp.corp.test/oauth2/token",
            "clientId": "openlark-enterprise-client",
            "clientSecret": "super-secret-client-key",
            "hs256Secret": "oidc-hs256-signing-secret",
            "redirectUri": format!("{base}/api/auth/oidc/callback"),
            "scopes": "openid email profile",
            "autoProvision": true
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(put_oidc["enabled"], true);
    assert_eq!(put_oidc["hasClientSecret"], true);
    assert_eq!(put_oidc["hasHs256Secret"], true);
    assert!(put_oidc.get("clientSecret").is_none());

    // OIDC Authorize URL builder
    let authz: Value = client
        .get(format!("{base}/api/auth/oidc/authorize?format=json"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let state_val = authz["state"].as_str().unwrap().to_string();
    let nonce_val = authz["nonce"].as_str().unwrap().to_string();
    let auth_url = authz["authorizationUrl"].as_str().unwrap();
    assert!(auth_url.starts_with("https://idp.corp.test/oauth2/authorize?"));
    assert!(auth_url.contains("client_id=openlark-enterprise-client"));
    assert!(auth_url.contains(&format!("state={}", urlencoding::encode(&state_val))));
    assert!(auth_url.contains(&format!("nonce={}", urlencoding::encode(&nonce_val))));

    // Tampered signature must fail with 401
    let bad_jwt = sign_hs256_jwt(
        &json!({
            "iss": "https://idp.corp.test",
            "aud": "openlark-enterprise-client",
            "sub": "oidc-user-1",
            "email": "eve@corp.test",
            "name": "Eve",
            "nonce": nonce_val,
            "exp": Utc::now().timestamp() + 300
        }),
        b"wrong-secret",
    )
    .unwrap();
    let bad_resp = client
        .post(format!("{base}/api/auth/oidc/callback"))
        .json(&json!({ "code": "abc", "state": state_val, "id_token": bad_jwt }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_resp.status(), reqwest::StatusCode::UNAUTHORIZED);

    // State was single-use, so get a fresh state/nonce and submit valid HS256 JWT
    let authz2: Value = client
        .get(format!("{base}/api/auth/oidc/authorize?format=json"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let state2 = authz2["state"].as_str().unwrap().to_string();
    let nonce2 = authz2["nonce"].as_str().unwrap().to_string();
    let good_jwt = sign_hs256_jwt(
        &json!({
            "iss": "https://idp.corp.test",
            "aud": "openlark-enterprise-client",
            "sub": "oidc-user-42",
            "email": "oidc.alice@corp.test",
            "name": "OIDC Alice",
            "department": "Platform",
            "nonce": nonce2,
            "exp": Utc::now().timestamp() + 300
        }),
        b"oidc-hs256-signing-secret",
    )
    .unwrap();

    let cb_resp = client
        .post(format!("{base}/api/auth/oidc/callback"))
        .json(&json!({ "code": "valid-code", "state": state2, "id_token": good_jwt }))
        .send()
        .await
        .unwrap();
    assert_eq!(cb_resp.status(), reqwest::StatusCode::OK);
    assert!(cb_resp
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|c| c.contains("openlark_session=")));
    let cb_json: Value = cb_resp.json().await.unwrap();
    assert_eq!(cb_json["provider"], "oidc");
    assert_eq!(cb_json["user"]["email"], "oidc.alice@corp.test");
    let oidc_session = cb_json["token"].as_str().unwrap();
    let me_check: MeResponse = client
        .get(format!("{base}/api/me"))
        .bearer_auth(oidc_session)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me_check.user.email, "oidc.alice@corp.test");

    // --- SAML 2.0 SP ---
    let put_saml: Value = client
        .put(format!("{base}/api/admin/iam/saml"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "enabled": true,
            "entityId": "https://openlark.corp.test/saml/sp",
            "acsUrl": format!("{base}/api/auth/saml/acs"),
            "idpSsoUrl": "https://idp.corp.test/saml/sso",
            "idpEntityId": "https://idp.corp.test/saml/idp",
            "autoProvision": true
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(put_saml["enabled"], true);

    // SP Metadata XML
    let meta_resp = client
        .get(format!("{base}/api/auth/saml/metadata"))
        .send()
        .await
        .unwrap();
    assert_eq!(meta_resp.status(), reqwest::StatusCode::OK);
    let meta_xml = meta_resp.text().await.unwrap();
    assert!(meta_xml.contains("EntityDescriptor"));
    assert!(meta_xml.contains("https://openlark.corp.test/saml/sp"));
    assert!(meta_xml.contains("AssertionConsumerService"));

    // SAML Login AuthnRequest initiation
    let saml_login: Value = client
        .get(format!("{base}/api/auth/saml/login?format=json&RelayState=/docs"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(saml_login["redirectUrl"]
        .as_str()
        .unwrap()
        .contains("SAMLRequest="));
    assert!(saml_login["authnRequestXml"]
        .as_str()
        .unwrap()
        .contains("AuthnRequest"));

    // SAML ACS POST (form-urlencoded Base64 SAMLResponse)
    let saml_xml = r#"<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion">
      <saml:Issuer>https://idp.corp.test/saml/idp</saml:Issuer>
      <samlp:Status><samlp:StatusCode Value="urn:oasis:names:tc:SAML:2.0:status:Success"/></samlp:Status>
      <saml:Assertion>
        <saml:Subject><saml:NameID>saml.bob@corp.test</saml:NameID></saml:Subject>
        <saml:AttributeStatement>
          <saml:Attribute Name="displayName"><saml:AttributeValue>SAML Bob</saml:AttributeValue></saml:Attribute>
          <saml:Attribute Name="department"><saml:AttributeValue>Security</saml:AttributeValue></saml:Attribute>
        </saml:AttributeStatement>
      </saml:Assertion>
    </samlp:Response>"#;
    let saml_b64 = B64_STD.encode(saml_xml.as_bytes());
    let acs_resp = client
        .post(format!("{base}/api/auth/saml/acs"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(format!(
            "SAMLResponse={}&RelayState=%2Fworkspace",
            urlencoding::encode(&saml_b64)
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(acs_resp.status(), reqwest::StatusCode::OK);
    let acs_json: Value = acs_resp.json().await.unwrap();
    assert_eq!(acs_json["provider"], "saml");
    assert_eq!(acs_json["user"]["email"], "saml.bob@corp.test");
    assert_eq!(acs_json["user"]["name"], "SAML Bob");
    assert_eq!(acs_json["relayState"], "/workspace");
    assert!(acs_json["token"].as_str().is_some());
}

// ===========================================================================
// 2. SCIM 2.0 Users & Groups CRUD + Filter + Deactivation
// ===========================================================================

#[tokio::test]
async fn enterprise_scim_v2_users_and_groups_crud() {
    let state = AppState::new_with_persistence(None, false);
    let (base, _) = spawn_server(state.clone()).await;
    let client = reqwest::Client::new();

    let admin = register_user(&client, &base, "scimadmin@corp.test", "AdminPass123!", "Admin").await;
    grant_admin(&state, admin.user.id);
    let admin_tok = admin.token.unwrap();

    // Unauthenticated SCIM call must return 401 with SCIM Error schema
    let unauth = client.get(format!("{base}/scim/v2/Users")).send().await.unwrap();
    assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);
    let unauth_body: Value = unauth.json().await.unwrap();
    assert_eq!(
        unauth_body["schemas"][0],
        "urn:ietf:params:scim:api:messages:2.0:Error"
    );

    // Configure SCIM Bearer token
    let scim_cfg: Value = client
        .put(format!("{base}/api/admin/iam/scim"))
        .bearer_auth(&admin_tok)
        .json(&json!({ "enabled": true, "rotate": true }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let scim_tok = scim_cfg["token"].as_str().unwrap().to_string();
    assert!(scim_tok.starts_with("ol_scim_"));

    // ServiceProviderConfig & Schemas
    let spc: Value = client
        .get(format!("{base}/scim/v2/ServiceProviderConfig"))
        .bearer_auth(&scim_tok)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(spc["patch"]["supported"], true);
    assert_eq!(spc["filter"]["supported"], true);

    let schemas: Value = client
        .get(format!("{base}/scim/v2/Schemas"))
        .bearer_auth(&scim_tok)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(schemas["totalResults"], 2);

    // Create SCIM User
    let created_user: Value = client
        .post(format!("{base}/scim/v2/Users"))
        .bearer_auth(&scim_tok)
        .json(&json!({
            "schemas": ["urn:ietf:params:scim:schemas:core:2.0:User"],
            "externalId": "ext-u-101",
            "userName": "carol@corp.test",
            "displayName": "Carol Chen",
            "name": { "givenName": "Carol", "familyName": "Chen" },
            "emails": [{ "value": "carol@corp.test", "primary": true }],
            "active": true
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let uid = created_user["id"].as_str().unwrap().to_string();
    assert_eq!(created_user["userName"], "carol@corp.test");
    assert_eq!(created_user["active"], true);

    // Filter `userName eq "carol@corp.test"`
    let filtered: Value = client
        .get(format!(
            "{base}/scim/v2/Users?filter={}",
            urlencoding::encode(r#"userName eq "carol@corp.test""#)
        ))
        .bearer_auth(&scim_tok)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(filtered["totalResults"], 1);
    assert_eq!(filtered["Resources"][0]["id"], uid);

    // PATCH User: update displayName + email + deactivate
    let patched: Value = client
        .patch(format!("{base}/scim/v2/Users/{uid}"))
        .bearer_auth(&scim_tok)
        .json(&json!({
            "schemas": ["urn:ietf:params:scim:api:messages:2.0:PatchOp"],
            "Operations": [
                { "op": "replace", "path": "displayName", "value": "Carol C." },
                { "op": "replace", "path": "emails.value", "value": "carol.new@corp.test" },
                { "op": "replace", "path": "active", "value": false }
            ]
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(patched["displayName"], "Carol C.");
    assert_eq!(patched["emails"][0]["value"], "carol.new@corp.test");
    assert_eq!(patched["active"], false);

    // SCIM Groups CRUD + member add/remove
    let grp: Value = client
        .post(format!("{base}/scim/v2/Groups"))
        .bearer_auth(&scim_tok)
        .json(&json!({
            "displayName": "Engineering",
            "externalId": "ext-g-eng",
            "members": []
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let gid = grp["id"].as_str().unwrap().to_string();
    assert_eq!(grp["displayName"], "Engineering");

    // PATCH add member
    let grp_added: Value = client
        .patch(format!("{base}/scim/v2/Groups/{gid}"))
        .bearer_auth(&scim_tok)
        .json(&json!({
            "Operations": [
                { "op": "add", "path": "members", "value": [{ "value": uid, "display": "Carol C." }] }
            ]
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(grp_added["members"].as_array().unwrap().len(), 1);
    assert_eq!(grp_added["members"][0]["value"], uid);

    // PATCH remove member via RFC 7644 path filter
    let grp_removed: Value = client
        .patch(format!("{base}/scim/v2/Groups/{gid}"))
        .bearer_auth(&scim_tok)
        .json(&json!({
            "Operations": [
                { "op": "remove", "path": format!("members[value eq \"{uid}\"]") }
            ]
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(grp_removed["members"].as_array().unwrap().len(), 0);

    // DELETE Group and User
    let del_g = client
        .delete(format!("{base}/scim/v2/Groups/{gid}"))
        .bearer_auth(&scim_tok)
        .send()
        .await
        .unwrap();
    assert_eq!(del_g.status(), reqwest::StatusCode::NO_CONTENT);

    let del_u = client
        .delete(format!("{base}/scim/v2/Users/{uid}"))
        .bearer_auth(&scim_tok)
        .send()
        .await
        .unwrap();
    assert_eq!(del_u.status(), reqwest::StatusCode::NO_CONTENT);
}

// ===========================================================================
// 3. WebAuthn / Passkeys Register + Login + Clone Protection + Delete
// ===========================================================================

#[tokio::test]
async fn enterprise_webauthn_passkeys_lifecycle() {
    let state = AppState::new_with_persistence(None, false);
    let (base, _) = spawn_server(state).await;
    let client = reqwest::Client::new();

    let user = register_user(&client, &base, "passkey@corp.test", "PasskeyPw123!", "PK User").await;
    let tok = user.token.unwrap();

    // Register begin
    let reg_begin: Value = client
        .post(format!("{base}/api/auth/webauthn/register/begin"))
        .bearer_auth(&tok)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let chal_id = reg_begin["challengeId"].as_str().unwrap().to_string();
    let challenge = reg_begin["challenge"].as_str().unwrap().to_string();

    let client_data_create = B64_URL.encode(
        json!({
            "type": "webauthn.create",
            "challenge": challenge,
            "origin": base
        })
        .to_string(),
    );

    // Register finish
    let reg_finish = client
        .post(format!("{base}/api/auth/webauthn/register/finish"))
        .bearer_auth(&tok)
        .json(&json!({
            "challengeId": chal_id,
            "credentialId": "cred-yubikey-001",
            "publicKey": B64_STD.encode(b"mock-cose-es256-public-key-bytes"),
            "name": "MacBook Touch ID",
            "signCount": 1,
            "clientDataJSON": client_data_create,
            "transports": ["internal"]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(reg_finish.status(), reqwest::StatusCode::CREATED);

    // List credentials
    let listed: Value = client
        .get(format!("{base}/api/auth/webauthn/credentials"))
        .bearer_auth(&tok)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(listed["credentials"].as_array().unwrap().len(), 1);
    assert_eq!(listed["credentials"][0]["credentialId"], "cred-yubikey-001");

    // Login begin
    let login_begin: Value = client
        .post(format!("{base}/api/auth/webauthn/login/begin"))
        .json(&json!({ "email": "passkey@corp.test" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let l_chal_id = login_begin["challengeId"].as_str().unwrap().to_string();
    let l_challenge = login_begin["challenge"].as_str().unwrap().to_string();
    assert_eq!(
        login_begin["allowCredentials"][0]["id"],
        "cred-yubikey-001"
    );

    let client_data_get = B64_URL.encode(
        json!({
            "type": "webauthn.get",
            "challenge": l_challenge,
            "origin": base
        })
        .to_string(),
    );

    // Login finish with incremented signCount=2
    let login_finish = client
        .post(format!("{base}/api/auth/webauthn/login/finish"))
        .json(&json!({
            "challengeId": l_chal_id,
            "credentialId": "cred-yubikey-001",
            "signCount": 2,
            "clientDataJSON": client_data_get
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(login_finish.status(), reqwest::StatusCode::OK);
    let login_json: Value = login_finish.json().await.unwrap();
    assert_eq!(login_json["provider"], "webauthn");
    assert_eq!(login_json["signCount"], 2);
    assert!(login_json["token"].as_str().is_some());

    // Cloned authenticator check: signCount <= stored (2) must be rejected!
    let login_begin2: Value = client
        .post(format!("{base}/api/auth/webauthn/login/begin"))
        .json(&json!({ "email": "passkey@corp.test" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let cloned_resp = client
        .post(format!("{base}/api/auth/webauthn/login/finish"))
        .json(&json!({
            "challengeId": login_begin2["challengeId"],
            "credentialId": "cred-yubikey-001",
            "signCount": 2
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(cloned_resp.status(), reqwest::StatusCode::UNAUTHORIZED);

    // Delete credential
    let del = client
        .delete(format!("{base}/api/auth/webauthn/credentials/cred-yubikey-001"))
        .bearer_auth(&tok)
        .send()
        .await
        .unwrap();
    assert_eq!(del.status(), reqwest::StatusCode::NO_CONTENT);
}

// ===========================================================================
// 4. Directory Sync (LDAP / WeCom / DingTalk) & SMTP Password Reset
// ===========================================================================

#[tokio::test]
async fn enterprise_directory_sync_and_smtp_password_reset() {
    let state = AppState::new_with_persistence(None, false);
    let (base, _) = spawn_server(state.clone()).await;
    let client = reqwest::Client::new();

    let admin = register_user(&client, &base, "diradmin@corp.test", "AdminPass123!", "DirAdmin").await;
    grant_admin(&state, admin.user.id);
    let admin_tok = admin.token.unwrap();

    // --- Directory Sync ---
    let _cfg: Value = client
        .put(format!("{base}/api/admin/directory/config"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "enabled": true,
            "provider": "ldap",
            "ldapUrl": "ldap://ldap.corp.internal:389",
            "baseDn": "dc=corp,dc=test",
            "mockEntries": [
                { "email": "ldap.one@corp.test", "name": "LDAP One", "department": "Infra", "title": "SRE", "active": true },
                { "email": "ldap.two@corp.test", "name": "LDAP Two", "department": "Infra", "title": "Eng", "active": true }
            ],
            "mockGroups": [
                { "name": "Infra Team", "externalId": "ldap-grp-infra", "memberEmails": ["ldap.one@corp.test", "ldap.two@corp.test"] }
            ]
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    // Dry run first
    let dry_run: Value = client
        .post(format!("{base}/api/admin/directory/sync"))
        .bearer_auth(&admin_tok)
        .json(&json!({ "dryRun": true }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(dry_run["status"], "dry_run_ok");
    assert_eq!(dry_run["usersCreated"], 2);

    // Real sync
    let live_run: Value = client
        .post(format!("{base}/api/admin/directory/sync"))
        .bearer_auth(&admin_tok)
        .json(&json!({ "dryRun": false }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(live_run["status"], "completed");
    assert_eq!(live_run["usersCreated"], 2);
    assert_eq!(live_run["groupsSynced"], 1);

    // Second live sync updates existing users
    let second_run: Value = client
        .post(format!("{base}/api/admin/directory/sync"))
        .bearer_auth(&admin_tok)
        .json(&json!({ "dryRun": false }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(second_run["usersCreated"], 0);
    assert_eq!(second_run["usersUpdated"], 2);

    let runs: Value = client
        .get(format!("{base}/api/admin/directory/runs"))
        .bearer_auth(&admin_tok)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(runs["runs"].as_array().unwrap().len(), 3);

    // --- SMTP Password Reset with Mock Webhook Receiver ---
    let captured_tokens: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let hook_state = captured_tokens.clone();
    let hook_router = Router::new()
        .route(
            "/mail-hook",
            post(|AxumState(store): AxumState<Arc<Mutex<Vec<Value>>>>, Json(v): Json<Value>| async move {
                store.lock().await.push(v);
                StatusCode::OK
            }),
        )
        .with_state(hook_state);
    let hook_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hook_addr = hook_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(hook_listener, hook_router).await;
    });

    let _smtp_cfg: Value = client
        .put(format!("{base}/api/admin/smtp/config"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "enabled": true,
            "host": "smtp.corp.test",
            "port": 587,
            "fromEmail": "security@corp.test",
            "webhookUrl": format!("http://{hook_addr}/mail-hook"),
            "appBaseUrl": base,
            "resetTtlMinutes": 15
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    // Register target user & confirm session works
    let target = register_user(&client, &base, "resetme@corp.test", "OldPassword123!", "Reset User").await;
    let old_session = target.token.unwrap();
    assert_eq!(
        client
            .get(format!("{base}/api/me"))
            .bearer_auth(&old_session)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::OK
    );

    // Request password reset
    let forgot_resp = client
        .post(format!("{base}/api/auth/password/forgot"))
        .json(&json!({ "email": "resetme@corp.test" }))
        .send()
        .await
        .unwrap();
    assert_eq!(forgot_resp.status(), reqwest::StatusCode::OK);

    // Extract token delivered to webhook
    let reset_tok = {
        let items = captured_tokens.lock().await;
        assert_eq!(items.len(), 1);
        items[0]["token"].as_str().unwrap().to_string()
    };

    // Outbox also recorded delivery
    let outbox: Value = client
        .get(format!("{base}/api/admin/smtp/outbox"))
        .bearer_auth(&admin_tok)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(outbox["outbox"][0]["status"], "sent");
    assert!(outbox["outbox"][0].get("body").is_none());
    assert!(outbox["outbox"][0].get("error").is_none());
    assert!(!outbox.to_string().contains(&reset_tok));
    let stored = state.db.with_conn(|conn| {
        conn.query_row(
            "SELECT body = '' AND error IS NULL FROM smtp_outbox WHERE to_email = ?1",
            ["resetme@corp.test"],
            |r| r.get::<_, bool>(0),
        ).map_err(|e| e.to_string())
    }).unwrap();
    assert!(stored);
    let captured = captured_tokens.lock().await;
    assert!(captured[0]["body"].as_str().unwrap().contains(&reset_tok));
    assert!(captured[0]["resetUrl"].as_str().unwrap().ends_with(&reset_tok));
    drop(captured);

    // Complete password reset
    let reset_json: Value = client
        .post(format!("{base}/api/auth/password/reset"))
        .json(&json!({ "token": reset_tok, "newPassword": "BrandNewPassword456!" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(reset_json["ok"], true);
    assert!(reset_json["sessionsRevoked"].as_u64().unwrap() >= 1);

    // Old session must be revoked (401)!
    let old_me = client
        .get(format!("{base}/api/me"))
        .bearer_auth(&old_session)
        .send()
        .await
        .unwrap();
    assert_eq!(old_me.status(), reqwest::StatusCode::UNAUTHORIZED);

    // Reusing single-use token must fail (400)!
    let replay = client
        .post(format!("{base}/api/auth/password/reset"))
        .json(&json!({ "token": reset_tok, "newPassword": "AnotherPassword789!" }))
        .send()
        .await
        .unwrap();
    assert_eq!(replay.status(), reqwest::StatusCode::BAD_REQUEST);

    // Old password fails, new password succeeds
    let bad_login = client
        .post(format!("{base}/api/auth/login"))
        .json(&AuthCredentials {
            email: "resetme@corp.test".into(),
            password: "OldPassword123!".into(),
            name: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(bad_login.status(), reqwest::StatusCode::UNAUTHORIZED);

    let good_login = client
        .post(format!("{base}/api/auth/login"))
        .json(&AuthCredentials {
            email: "resetme@corp.test".into(),
            password: "BrandNewPassword456!".into(),
            name: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(good_login.status(), reqwest::StatusCode::OK);
}

// ===========================================================================
// 5. S3 SigV4 Signing, Mock S3 HTTP Roundtrip, Cluster Bus & Cluster Status
// ===========================================================================

#[tokio::test]
async fn enterprise_s3_sigv4_mock_roundtrip_and_cluster_status() {
    // Verify SigV4 deterministic signing properties
    let dt = Utc.with_ymd_and_hms(2026, 12, 3, 12, 0, 0).unwrap();
    let s1 = sign_s3_v4(
        "PUT",
        "minio.local:9000",
        "/openlark-blobs/doc_10/file.txt",
        &BTreeMap::new(),
        b"hello s3",
        "AKIA_TEST",
        "SECRET_TEST",
        "us-east-1",
        dt,
    );
    assert!(s1.authorization.starts_with(
        "AWS4-HMAC-SHA256 Credential=AKIA_TEST/20261203/us-east-1/s3/aws4_request, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature="
    ));
    assert_eq!(s1.signature.len(), 64);

    // Mock S3 HTTP server validating SigV4 headers on PUT / GET / DELETE
    let objects: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::new(Mutex::new(HashMap::new()));
    type MockS3Store = Arc<Mutex<HashMap<String, Vec<u8>>>>;
    let s3_router = Router::new()
        .route(
            "/{bucket}/{*key}",
            put(
                |AxumState(store): AxumState<MockS3Store>,
                 AxumPath((bucket, key)): AxumPath<(String, String)>,
                 headers: HeaderMap,
                 body: Bytes| async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    assert!(auth.starts_with("AWS4-HMAC-SHA256 Credential=MINIO_AK/"));
                    assert!(headers.contains_key("x-amz-date"));
                    assert!(headers.contains_key("x-amz-content-sha256"));
                    store.lock().await.insert(format!("{bucket}/{key}"), body.to_vec());
                    StatusCode::OK
                },
            )
            .get(
                |AxumState(store): AxumState<MockS3Store>,
                 AxumPath((bucket, key)): AxumPath<(String, String)>,
                 headers: HeaderMap| async move {
                    assert!(headers.contains_key("authorization"));
                    match store.lock().await.get(&format!("{bucket}/{key}")).cloned() {
                        Some(bytes) => (StatusCode::OK, bytes),
                        None => (StatusCode::NOT_FOUND, Vec::new()),
                    }
                },
            )
            .delete(
                |AxumState(store): AxumState<MockS3Store>,
                 AxumPath((bucket, key)): AxumPath<(String, String)>| async move {
                    store.lock().await.remove(&format!("{bucket}/{key}"));
                    StatusCode::NO_CONTENT
                },
            ),
        )
        .route("/{bucket}", get(|| async { StatusCode::OK }).head(|| async { StatusCode::OK }))
        .with_state(objects);

    let s3_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let s3_addr = s3_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(s3_listener, s3_router).await;
    });

    let s3_store = S3BlobStore::new(
        S3Config {
            endpoint: format!("http://{s3_addr}"),
            bucket: "openlark-test".into(),
            access_key: "MINIO_AK".into(),
            secret_key: "MINIO_SK".into(),
            region: "us-east-1".into(),
        },
        reqwest::Client::new(),
    );
    assert!(s3_store.check_ready().await);
    s3_store.put("doc_1/hello.txt", b"s3-sigv4-payload").await.unwrap();
    let fetched = s3_store.get("doc_1/hello.txt").await.unwrap().unwrap();
    assert_eq!(fetched, b"s3-sigv4-payload");
    s3_store.delete("doc_1/hello.txt").await.unwrap();
    assert!(s3_store.get("doc_1/hello.txt").await.unwrap().is_none());

    // PostgresNotifyBus framing & self-echo suppression
    let pg_bus = PostgresNotifyBus::new(
        "node-a".into(),
        "openlark_events".into(),
        "postgres://openlark:secret123@pg.internal:5432/openlark".into(),
    );
    assert_eq!(
        redact_pg_url(&pg_bus.pg_url),
        "postgres://openlark:****@pg.internal:5432/openlark"
    );
    let mut rx = pg_bus.subscribe();
    let local_ev = pg_bus.publish("doc:10", json!({ "seq": 5 }));
    let (ch, raw_payload) = pg_bus.build_notify_statement(&local_ev).unwrap();
    assert_eq!(ch, "openlark_events");
    // Same-node event is suppressed on ingest
    assert!(pg_bus.ingest_remote_notify(&raw_payload).unwrap().is_none());
    // Remote-node event is forwarded
    let remote_payload = json!({
        "originNode": "node-b",
        "channel": "openlark_events",
        "room": "doc:10",
        "payload": { "seq": 6 },
        "timestamp": Utc::now().to_rfc3339()
    })
    .to_string();
    let ingested = pg_bus.ingest_remote_notify(&remote_payload).unwrap().unwrap();
    assert_eq!(ingested.origin_node, "node-b");
    let _ = rx.try_recv();

    // Cluster status HTTP endpoint
    let state = AppState::new_memory();
    let owner = owner_session(&state).await;
    let (base, _) = spawn_server(state).await;
    let client = reqwest::Client::new();
    let status: Value = client
        .get(format!("{base}/api/admin/cluster/status"))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status["ok"], true);
    assert_eq!(status["sqliteReady"], true);
    assert_eq!(status["storageBackend"], "local_fs");
    assert!(status["nodeId"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(status["collabHub"].is_object());
}

// ===========================================================================
// 6. Background Jobs (Snapshots, Retention Sweeper, Base Automations)
// ===========================================================================

#[tokio::test]
async fn enterprise_background_jobs_snapshots_retention_and_automations() {
    let state = AppState::new_memory();
    let owner = owner_session(&state).await;
    let (base, _) = spawn_server(state.clone()).await;
    let client = reqwest::Client::new();

    // 1. Auto Snapshots: first run snapshots docs/sheets/bases; second run skips unchanged hashes!
    let snap1: Value = client
        .post(format!("{base}/api/admin/jobs/run/auto_snapshots"))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(snap1["jobName"], "auto_snapshots");
    assert!(snap1["itemsProcessed"].as_u64().unwrap() >= 1);
    assert!(snap1["details"]["docsSnapshotted"].as_u64().unwrap() >= 1);

    let snap2: Value = client
        .post(format!("{base}/api/admin/jobs/run/auto_snapshots"))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(snap2["itemsProcessed"], 0);
    assert!(snap2["details"]["docsSkippedUnchanged"].as_u64().unwrap() >= 1);

    // Edit doc 10 and re-run -> only doc 10 snapshots!
    let _ = client
        .put(format!("{base}/api/docs/10/content"))
        .json(&json!({ "markdown": "# Updated content for auto-snapshot verification" }))
        .send()
        .await
        .unwrap();
    let snap3: Value = client
        .post(format!("{base}/api/admin/jobs/run/auto_snapshots"))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(snap3["details"]["docsSnapshotted"], 1);

    // 2. Data Retention Sweeper
    let _ = client
        .put(format!("{base}/api/admin/retention/config"))
        .bearer_auth(&owner)
        .json(&json!({ "trashRetentionDays": 7, "auditLogRetentionDays": 30 }))
        .send()
        .await
        .unwrap();

    // Insert expired session, expired reset token, old audit log, and old trashed doc
    let old_ts = (Utc::now() - chrono::Duration::days(60)).to_rfc3339();
    let past_epoch = Utc::now().timestamp() - 3600;
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO sessions (token_hash, user_id, device, ip, user_agent, created_at, last_seen_at, expires_at)
                 VALUES ('expired_sess_hash', 1, 'test', '127.0.0.1', 'ua', ?1, ?1, ?2)",
                params![old_ts, past_epoch],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO password_reset_tokens (token_hash, user_id, email, expires_at, used, created_at)
                 VALUES ('expired_reset_hash', 1, 'kay@openlark.dev', ?1, 0, ?2)",
                params![past_epoch, old_ts],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO audit_logs (id, workspace_id, actor_id, actor_name, action, resource_type, resource_id, detail, ip, created_at)
                 VALUES (990001, 1, 1, 'Kay', 'old.event', 'doc', '10', 'ancient', '127.0.0.1', ?1)",
                params![old_ts],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO doc_meta (id, workspace_id, parent_id, title, icon, kind, creator_name, location, starred, pinned, trashed, deleted_at, created_at, updated_at)
                 VALUES (990002, 1, NULL, 'Expired Trash Doc', '📄', 'doc', 'Kay', 'Trash', 0, 0, 1, ?1, ?1, ?1)",
                params![old_ts],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })
        .unwrap();

    let sweep: Value = client
        .post(format!("{base}/api/admin/jobs/run/retention_sweeper"))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(sweep["jobName"], "retention_sweeper");
    assert!(sweep["details"]["expiredSessionsPurged"].as_u64().unwrap() >= 1);
    assert!(sweep["details"]["expiredTokensPurged"].as_u64().unwrap() >= 1);
    assert!(sweep["details"]["purgedAuditLogs"].as_u64().unwrap() >= 1);
    assert_eq!(sweep["details"]["purgedTrashDocs"], 1);

    // 3. Base Scheduled Automation Runner
    state
        .db
        .with_conn(|conn| {
            let rules = json!([{
                "id": "sched-daily-digest",
                "name": "Daily Todo Reminder",
                "enabled": true,
                "trigger": "schedule:daily",
                "filterStatus": "todo",
                "action": "notify"
            }])
            .to_string();
            conn.execute(
                "UPDATE bases SET automations_json = ?1 WHERE doc_id = 30",
                params![rules],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })
        .unwrap();

    let auto_run: Value = client
        .post(format!("{base}/api/admin/jobs/run/base_automations"))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(auto_run["jobName"], "base_automations");
    assert_eq!(auto_run["details"]["rulesExecuted"], 1);

    let auto_logs: Value = client
        .get(format!("{base}/api/admin/automations/logs"))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(auto_logs["logs"][0]["ruleId"], "sched-daily-digest");

    // Jobs status endpoint aggregates all runs
    let jobs_status: Value = client
        .get(format!("{base}/api/admin/jobs/status"))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(jobs_status["lastRuns"]["auto_snapshots"].is_object());
    assert!(jobs_status["lastRuns"]["retention_sweeper"].is_object());
    assert!(jobs_status["lastRuns"]["base_automations"].is_object());
}

// ===========================================================================
// 7. Pluggable OCR & AI SSE Token Streaming
// ===========================================================================

#[tokio::test]
async fn enterprise_ocr_and_ai_sse_streaming() {
    let state = AppState::new_memory();
    let (base, _) = spawn_server(state).await;
    let client = reqwest::Client::new();

    // --- OCR via base64 SVG ---
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><text x="10" y="20">Invoice #2026-8848 Total $12,500</text></svg>"#;
    let ocr1: Value = client
        .post(format!("{base}/api/ocr"))
        .json(&json!({
            "imageBase64": format!("data:image/svg+xml;base64,{}", B64_STD.encode(svg.as_bytes())),
            "provider": "deterministic_fallback"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ocr1["ok"], true);
    assert_eq!(ocr1["provider"], "deterministic_fallback");
    assert!(ocr1["text"].as_str().unwrap().contains("Invoice #2026-8848"));

    // --- OCR via uploaded PNG attachment with embedded tEXt chunk ---
    let png_bytes = build_png_with_text_chunk("Description", "OpenLark Q4 Revenue Snapshot");
    let uploaded: AttachmentMeta = client
        .post(format!("{base}/api/docs/10/files"))
        .header("content-type", "image/png")
        .header("x-filename", "receipt.png")
        .body(png_bytes)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let ocr2: Value = client
        .post(format!("{base}/api/ocr"))
        .json(&json!({
            "attachmentId": uploaded.id,
            "provider": "deterministic_fallback"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ocr2["ok"], true);
    assert_eq!(ocr2["mime"], "image/png");
    assert_eq!(ocr2["metadata"]["width"], 320);
    assert_eq!(ocr2["metadata"]["height"], 120);
    assert!(ocr2["text"]
        .as_str()
        .unwrap()
        .contains("OpenLark Q4 Revenue Snapshot"));

    // --- AI Workspace Ask SSE Token Streaming ---
    let sse_resp = client
        .post(format!("{base}/api/ai/workspace-ask/stream"))
        .json(&json!({ "question": "分析 Q4 营收表", "forceLocal": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(sse_resp.status(), reqwest::StatusCode::OK);
    let ct = sse_resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(ct.contains("text/event-stream"), "got content-type: {ct}");

    let sse_text = sse_resp.text().await.unwrap();
    let mut token_count = 0usize;
    let mut assembled = String::new();
    let mut saw_citations = false;
    let mut done_answer = String::new();
    for line in sse_text.lines() {
        if let Some(data) = line.strip_prefix("data:") {
            let payload = data.trim();
            if payload.is_empty() {
                continue;
            }
            let ev: Value = serde_json::from_str(payload).unwrap();
            match ev["type"].as_str().unwrap_or("") {
                "token" => {
                    token_count += 1;
                    assembled.push_str(ev["delta"].as_str().unwrap_or(""));
                }
                "citations" => saw_citations = true,
                "done" => {
                    done_answer = ev["answer"].as_str().unwrap_or("").to_string();
                }
                _ => {}
            }
        }
    }
    assert!(token_count >= 3, "expected multiple streamed token chunks, got {token_count}");
    assert!(saw_citations);
    assert!(!done_answer.is_empty());
    assert_eq!(assembled, done_answer);

    // --- AI Doc SSE Token Streaming ---
    let doc_sse = client
        .post(format!("{base}/api/ai/doc/stream"))
        .json(&json!({ "docId": 10, "prompt": "总结文档重点", "forceLocal": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(doc_sse.status(), reqwest::StatusCode::OK);
    let doc_sse_body = doc_sse.text().await.unwrap();
    assert!(doc_sse_body.contains("\"type\":\"token\""));
    assert!(doc_sse_body.contains("\"type\":\"done\""));
}

// ===========================================================================
// 8. CollabHub compaction keeps every tombstone (`spec/protocol.md` §11)
// ===========================================================================

#[tokio::test]
async fn enterprise_collab_hub_compaction_is_lossless() {
    let state = AppState::new_with_persistence(None, false);
    state.collab_hub.set_gc_tombstone_threshold(5);
    let (http_base, ws_base) = spawn_server(state.clone()).await;
    let client = reqwest::Client::new();

    let alice = register_user(&client, &http_base, "gc.alice@corp.test", "AlicePass123!", "Alice").await;
    let bob = register_user(&client, &http_base, "gc.bob@corp.test", "BobPass123!", "Bob").await;
    let tok_a = alice.token.unwrap();
    let tok_b = bob.token.unwrap();

    let created: DocMeta = client
        .post(format!("{http_base}/api/docs"))
        .bearer_auth(&tok_a)
        .json(&CreateDocRequest {
            title: "GC Barrier Test Doc".into(),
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

    // Connect Alice & Bob to `/api/sync?protocol=3`
    let (ws_a, _) = connect_async(ws_req(&format!("{ws_base}/api/sync?protocol=3"), &tok_a))
        .await
        .unwrap();
    let (mut sink_a, mut stream_a) = ws_a.split();
    let (ws_b, _) = connect_async(ws_req(&format!("{ws_base}/api/sync?protocol=3"), &tok_b))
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

    // Receive Welcomes
    let w_a = match stream_a.next().await.unwrap().unwrap() {
        Message::Binary(b) => b,
        _ => panic!("expected welcome A"),
    };
    sync_a.receive(&w_a).unwrap();
    let w_b = match stream_b.next().await.unwrap().unwrap() {
        Message::Binary(b) => b,
        _ => panic!("expected welcome B"),
    };
    sync_b.receive(&w_b).unwrap();

    let initial_live_chars = state
        .collab_hub
        .doc_room_gc_stats(doc_id)
        .await
        .unwrap()
        .live_chars;

    // Alice creates block + inserts "HELLO_TOMBSTONE" and deletes "_TOMBSTONE" (10 tombstones >= 5)
    let doc_a = sync_a.doc.as_mut().unwrap();
    let op_blk = doc_a.create_block("paragraph", ROOT, usize::MAX).unwrap();
    let Op::BCreate { id: blk_id, .. } = op_blk else {
        panic!("expected BCreate");
    };
    let op_ins = doc_a
        .insert_text(blk_id, 0, "HELLO_TOMBSTONE")
        .unwrap()
        .unwrap();
    let del_ops = doc_a.delete_text(blk_id, 5, 10).unwrap();
    let mut batch_ops = vec![op_blk, op_ins];
    batch_ops.extend(del_ops);
    sync_a.push(batch_ops).unwrap();
    for f in sync_a.take_outgoing() {
        sink_a.send(Message::Binary(f.into())).await.unwrap();
    }

    // Alice gets SAck; Bob gets SOps
    let ack_a = match stream_a.next().await.unwrap().unwrap() {
        Message::Binary(b) => b,
        _ => panic!("expected SAck"),
    };
    assert!(matches!(
        decode_server_msg(&ack_a).unwrap(),
        ServerMessage::SAck { .. }
    ));

    let sops_b = match stream_b.next().await.unwrap().unwrap() {
        Message::Binary(b) => b,
        _ => panic!("expected SOps for Bob"),
    };
    sync_b.receive(&sops_b).unwrap();

    let stats_before = state.collab_hub.doc_room_gc_stats(doc_id).await.unwrap();
    assert_eq!(stats_before.tombstones, 10);
    assert_eq!(stats_before.live_chars, initial_live_chars + 5);
    assert_eq!(stats_before.total_compactions, 0);

    // Everybody has seen the deletion, but an offline client may still refer to the
    // deleted characters, so compaction must not remove them.
    let ack_frame = encode_client_msg(&ClientMessage::Ack {
        seq: stats_before.head_seq,
    })
    .unwrap();
    sink_b.send(Message::Binary(ack_frame.into())).await.unwrap();
    let owner = owner_session(&state).await;
    let gc_job: Value = client
        .post(format!("{http_base}/api/admin/jobs/run/collab_gc?force=true"))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(gc_job["jobName"], "collab_gc");
    let stats = state.collab_hub.doc_room_gc_stats(doc_id).await.unwrap();
    assert_eq!(stats.total_compactions, 1);
    assert_eq!(stats.total_tombstones_pruned, 0);
    assert_eq!(stats.tombstones, 10);

    // The compacted snapshot was persisted in `doc_snapshots` with everything in it.
    let (snap_seq, snap_bytes) = state
        .db
        .load_latest_doc_snapshot(doc_id)
        .unwrap()
        .expect("a stored snapshot");
    assert_eq!(snap_seq, stats_before.head_seq);
    let mut restored_doc = openlark_collab::Doc::decode_state(&snap_bytes).unwrap();
    assert_eq!(restored_doc.tombstone_stats().tombstones, 10);
    assert_eq!(restored_doc.tombstone_stats().live_chars, initial_live_chars + 5);
    assert_eq!(restored_doc.text(blk_id).unwrap(), "HELLO");

    // The GC admin endpoint reports it.
    let gc_stats: Value = client
        .get(format!("{http_base}/api/admin/collab/gc-stats"))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(gc_stats["totalCompactions"].as_u64().unwrap() >= 1);
}
